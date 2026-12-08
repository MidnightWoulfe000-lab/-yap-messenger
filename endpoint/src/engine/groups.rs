//! Group state inside the endpoint snapshot (stage 7, part 2).
//!
//! What lives here: each group's signed governance events, in the order they were accepted, so
//! the `groups/` crate's log can be rebuilt exactly after a restart; events whose parents have
//! not arrived yet (parked, bounded); and the joiner's "Waiting to be let in" entries.
//!
//! What does not: group keys, sender-key sessions, hand-overs, the completion table, the vote
//! log's retained generations and group message delivery. Those need the pairwise libsignal
//! group sessions and the wire (see `stage7b.md`). Nothing here invents policy: every accept or
//! refuse decision is the `groups/` crate's own.
use super::*;
use crate::ygk1::Ygk1;
use anyhow::Context;
use libsignal_protocol::GenericSignedPreKey;
use rand::{Rng, TryRngCore, rngs::OsRng};
use yap_groups::{Event, GroupId, Identity, JoinRequest, Log, MemberKey};

/// Completion evidence for a join job is kept this long after its deadline (24 hours).
pub(crate) const EVIDENCE_MS: u64 = 86_400_000;

/// Most parked events (their parents have not arrived) across all groups.
const PARKED_MAX: usize = 256;
/// Most groups one phone holds.
const GROUPS_MAX: usize = 64;
/// Most unused group bundles kept at once.
const BUNDLES_MAX: usize = 32;
/// Most waiting entries.
const WAITING_MAX: usize = 16;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct GroupRecord {
    /// Accepted events, parents first; replaying them rebuilds the log. Kept in the typed
    /// `group_log` table, not in the snapshot: the vault fills this in after loading the state and
    /// writes new events in the same transaction as the snapshot.
    #[serde(skip)]
    pub(super) events: Vec<Bytes>,
}

/// Removal votes still open, for the group screen: who is the target, how many have voted and
/// how many are needed.
fn open_removals(state: &yap_groups::state::GroupState, me: &MemberKey) -> Vec<Value> {
    state
        .revocations
        .iter()
        .filter(|(_, r)| !r.carried && state.is_active(&r.target))
        .map(|(h, r)| {
            json!({
                "proposal": bytes::hex(h),
                "target": bytes::hex(&r.target.0),
                "supporters": r.supporters.len(),
                "threshold": r.threshold,
                "voted": r.supporters.contains(me),
            })
        })
        .collect()
}

fn role_of(state: &yap_groups::state::GroupState, m: &MemberKey) -> &'static str {
    if state.is_super_admin(m) {
        "superadmin"
    } else if state.is_admin(m) {
        "admin"
    } else {
        "member"
    }
}

fn settings_view(s: &yap_groups::Settings) -> Value {
    json!({
        "independent_approval": s.independent_approval,
        "group_revoking": s.group_revoking,
        "group_scramble": s.group_scramble,
        "rejection_review": s.rejection_review,
        "minutes": s.objection_window_ms() / 60_000,
    })
}

/// A collective's open votes on new settings: what they would change, and who has backed them.
fn open_settings_votes(state: &yap_groups::state::GroupState, me: &MemberKey) -> Vec<Value> {
    state
        .settings_votes
        .iter()
        .filter(|(_, v)| !v.carried && v.settings != state.settings)
        .map(|(h, v)| {
            json!({
                "proposal": bytes::hex(h),
                "settings": settings_view(&v.settings),
                "supporters": v.supporters.iter().filter(|m| state.is_active(m)).count(),
                "threshold": v.threshold,
                "voted": v.supporters.contains(me),
                "can_vote": v.electorate.contains(me),
            })
        })
        .collect()
}

/// Join proposals still waiting for an admission: the candidate is not a member now, and the
/// proposal belongs to this absence (a proposal from an earlier one cannot be reused).
fn open_requests(state: &yap_groups::state::GroupState, me: &MemberKey) -> Vec<Value> {
    use yap_groups::state::MemberStatus;
    state
        .join_proposals
        .iter()
        .filter(|(_, p)| {
            let current = match state.members.get(&p.candidate).map(|m| &m.status) {
                Some(MemberStatus::Active) => return false,
                Some(MemberStatus::Revoked { revocation }) => Some(*revocation),
                None => None,
            };
            p.candidate_revoked_by == current
        })
        .map(|(h, p)| {
            json!({
                "proposal": bytes::hex(h),
                "candidate": bytes::hex(&p.candidate.0),
                "sponsor": bytes::hex(&p.sponsor.0),
                "approvals": state.eligible_approvals(p),
                "approved_by_me": p.approvals.contains(me),
                "mine": p.sponsor == *me,
            })
        })
        .collect()
}

/// One row of the typed `join_requests` table (storage schema 2.11a).
pub struct JoinRow {
    pub group: Vec<u8>,
    pub candidate: Vec<u8>,
    pub attempt: Vec<u8>,
    /// The verified request's exact bytes while pending; empty once published or cancelled.
    pub request: Vec<u8>,
    /// 0 pending, 1 published, 2 cancelled.
    pub state: i64,
    pub deadline: u64,
    pub evidence_until: u64,
}

fn split_key(key: &str) -> Option<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let mut parts = key.split(':');
    let (g, c, a) = (parts.next()?, parts.next()?, parts.next().unwrap_or(""));
    Some((
        bytes::unhex(g).ok()?,
        bytes::unhex(c).ok()?,
        bytes::unhex(a).ok()?,
    ))
}

/// One row of the typed `group_log` table.
pub struct LogRow {
    pub group: [u8; 16],
    pub hash: [u8; 32],
    pub event: Vec<u8>,
    pub valid: bool,
    pub depth: u32,
    pub active_before: u32,
    pub by_super: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Waiting {
    /// When the join request was sent (working time).
    since: u64,
    /// The member key of the sponsor this phone paired with: until the log arrives, the only
    /// sender a joiner accepts group pieces from.
    #[serde(default)]
    pub(super) sponsor: Option<Bytes>,
}

/// The private half of a bundle this phone published, kept to answer a first message from it.
#[derive(Clone, Serialize, Deserialize)]
pub struct StoredBundle {
    pub(super) group: String,
    pub(super) purpose: u8,
    pub(super) signed: Bytes,
    pub(super) kyber: Bytes,
    pub(super) created: u64,
    /// The public `YGK1` bytes, to send again.
    #[serde(default)]
    pub(super) public: Bytes,
}

/// A join request accepted on the pairing link, waiting to be published as a proposal.
#[derive(Clone, Serialize, Deserialize)]
pub struct JoinJob {
    pub group: String,
    pub request: Bytes,
    pub deadline: u64,
}

/// What became of a job; refuses a late copy of the same request until `keep_until`.
#[derive(Clone, Serialize, Deserialize)]
pub struct JobEvidence {
    pub published: bool,
    pub keep_until: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct GroupStore {
    pub(super) keys: super::group_keys::KeyStore,
    /// Pending join jobs and their evidence: kept in the typed `join_requests` table (the vault
    /// fills these in after loading the state and writes them in the snapshot's transaction).
    #[serde(skip)]
    pub(super) jobs: BTreeMap<String, JoinJob>,
    #[serde(skip)]
    pub(super) evidence: BTreeMap<String, JobEvidence>,
    pub(super) bundles: BTreeMap<u32, StoredBundle>,
    pub(super) next_bundle: u32,
    /// Fallback inbox key per group this phone asked to join (32 random bytes).
    pub(super) inboxes: BTreeMap<String, Bytes>,
    pub(super) groups: BTreeMap<String, GroupRecord>,
    parked: Vec<(String, Bytes)>,
    pub(super) waiting: BTreeMap<String, Waiting>,
    /// Pairwise group sessions, inbox keys, catch-up records (see `catchup.rs`).
    pub(super) pieces: super::catchup::Pieces,
    /// Groups this phone is making: settings chosen, second founder not yet joined.
    #[serde(default)]
    pub(super) creating: BTreeMap<String, super::authoring::Creating>,
    /// The first name, description and photo of a group being made: authored as its first
    /// event once the founding event is in the log.
    #[serde(default)]
    pub(super) pending_info: BTreeMap<String, Value>,
    /// Group pictures this phone holds, by hash (group mechanics 2a).
    #[serde(default)]
    pub(super) photos: BTreeMap<String, super::group_info::StoredPhoto>,
    /// When this phone first saw each info change (a group event carries no time of its own), so
    /// the chat can put the line where it happened for this phone.
    #[serde(default)]
    pub(super) info_seen: BTreeMap<String, u64>,
    /// "Hide my real name in groups" (Enhanced security; owner decision, 1 December 2026).
    #[serde(default)]
    pub(super) hide_names: bool,
    /// The name this phone uses in each group when it is not the profile name.
    #[serde(default)]
    pub(super) my_names: BTreeMap<String, String>,
}

fn group_id(text: &str) -> Result<GroupId> {
    let raw = bytes::decode(text, 16)?;
    ensure!(raw.len() == 16, "group id must be 16 bytes");
    Ok(GroupId(raw.try_into().unwrap()))
}

impl GroupStore {
    pub(super) fn state_of(&self, id: &GroupId) -> Result<Option<yap_groups::state::GroupState>> {
        let key = bytes::encode(&id.0);
        if !self.groups.contains_key(&key) {
            return Ok(None);
        }
        Ok(Some(
            self.log(&key)?
                .state()
                .map_err(|e| anyhow::anyhow!("{e:?}"))?,
        ))
    }

    pub(super) fn evidence_for(&self, key: &str) -> Option<&JobEvidence> {
        self.evidence.get(key)
    }

    /// Appends an event the local log already accepted.
    pub(super) fn push_event(&mut self, group: &str, event: Vec<u8>) {
        self.groups
            .entry(group.to_owned())
            .or_default()
            .events
            .push(Bytes(event));
    }

    pub(super) fn log(&self, id: &str) -> Result<Log> {
        let mut log = Log::new(group_id(id)?);
        if let Some(record) = self.groups.get(id) {
            for raw in &record.events {
                let event = Event::decode(&raw.0).map_err(|e| anyhow::anyhow!("{e:?}"))?;
                log.insert(event)
                    .map_err(|e| anyhow::anyhow!("stored group event refused: {e:?}"))?;
            }
        }
        Ok(log)
    }

    /// The rows of the typed `group_log` table for every group: group, event hash, event bytes,
    /// valid, depth, members active before, by the SuperAdmin.
    pub fn log_rows(&self) -> Result<Vec<LogRow>> {
        let mut rows = Vec::new();
        for (id, record) in &self.groups {
            let log = self.log(id)?;
            for raw in &record.events {
                let event = Event::decode(&raw.0).map_err(|e| anyhow::anyhow!("{e:?}"))?;
                let hash = event.hash();
                let (depth, active_before, by_super) = log
                    .stored_facts(&hash)
                    .context("stored event is missing from its log")?;
                rows.push(LogRow {
                    group: group_id(id)?.0,
                    hash,
                    event: raw.0.clone(),
                    valid: log.is_valid(&hash) == Some(true),
                    depth,
                    active_before,
                    by_super,
                });
            }
        }
        Ok(rows)
    }

    pub fn join_rows(&self) -> Vec<JoinRow> {
        let mut rows = Vec::new();
        for (key, job) in &self.jobs {
            if let Some((group, candidate, attempt)) = split_key(key) {
                rows.push(JoinRow {
                    group,
                    candidate,
                    attempt,
                    request: job.request.0.clone(),
                    state: 0,
                    deadline: job.deadline,
                    evidence_until: job.deadline.saturating_add(EVIDENCE_MS),
                });
            }
        }
        for (key, ev) in &self.evidence {
            if let Some((group, candidate, attempt)) = split_key(key) {
                rows.push(JoinRow {
                    group,
                    candidate,
                    attempt,
                    request: Vec::new(),
                    state: if ev.published { 1 } else { 2 },
                    deadline: ev.keep_until.saturating_sub(EVIDENCE_MS),
                    evidence_until: ev.keep_until,
                });
            }
        }
        rows
    }

    pub fn hydrate_joins(&mut self, rows: Vec<JoinRow>) {
        self.jobs.clear();
        self.evidence.clear();
        for r in rows {
            let key = format!(
                "{}:{}:{}",
                bytes::hex(&r.group),
                bytes::hex(&r.candidate),
                bytes::hex(&r.attempt)
            );
            if r.state == 0 {
                self.jobs.insert(
                    key,
                    JoinJob {
                        group: bytes::encode(&r.group),
                        request: Bytes(r.request),
                        deadline: r.deadline,
                    },
                );
            } else {
                self.evidence.insert(
                    key,
                    JobEvidence {
                        published: r.state == 1,
                        keep_until: r.evidence_until,
                    },
                );
            }
        }
    }

    /// Puts the events read from the `group_log` table back, in the order given (parents first).
    pub fn hydrate(&mut self, events: Vec<([u8; 16], Vec<u8>)>) {
        for record in self.groups.values_mut() {
            record.events.clear();
        }
        for (group, event) in events {
            if let Some(record) = self.groups.get_mut(&bytes::encode(&group)) {
                record.events.push(Bytes(event));
            }
        }
    }

    /// Group IDs this phone is an active member of, with their derived state.
    fn summary(&self, me: &MemberKey, friends: &BTreeMap<MemberKey, String>) -> Vec<Value> {
        self.groups
            .keys()
            .filter_map(|id| {
                let log = self.log(id).ok()?;
                let state = log.state().ok()?;
                Some(json!({
                    "id": id,
                    "members": state.active_count(),
                    "member": state.is_active(me),
                    "collective": state.uses_rejection_review(),
                    "info": info_view(self, &state, me, &Names::of(&log, &state, me, friends)),
                    "my_name": self.my_names.get(id),
                    "people": people(&log, &state, me, friends),
                    "can_edit_info": state.is_active(me)
                        && (state.group_type() == yap_groups::GroupType::Collective
                            || state.is_admin(me)),
                    "settings": settings_view(&state.settings),
                    // "Members can't back up this group" (profile backup specification 10.5).
                    "members_may_back_up": state.members_may_back_up(),
                    "can_set_backup_policy": state.is_active(me)
                        && (state.group_type() == yap_groups::GroupType::Collective
                            || state.is_admin(me)),
                    "backup_policy_changes": state.policy_changes.iter().rev().take(20).rev()
                        .map(|c| json!({"event": bytes::hex(&c.event), "author": bytes::hex(&c.author.0),
                            "members_may_back_up": c.members_may_back_up}))
                        .collect::<Vec<_>>(),
                    // Each active member's effective return, as this phone resolves it.
                    "returns": state.active_members().iter().filter_map(|m| {
                        state.effective_return(m).map(|(hash, r)| json!({
                            "member": bytes::hex(&m.0), "epoch": r.epoch, "event": bytes::hex(&hash)}))
                    }).collect::<Vec<_>>(),
                    "my_role": role_of(&state, me),
                    "can_change_settings": state.is_super_admin(me),
                    "can_turn_on_collective": state.is_super_admin(me)
                        && !state.settings.rejection_review
                        && state.active_count() >= 2,
                    "can_vote_settings": state.is_active(me)
                        && state.group_type() == yap_groups::GroupType::Collective,
                    "settings_votes": open_settings_votes(&state, me),
                    "events": log.len(),
                    // Members this phone's sending key has been handed to: only they can read what
                    // this phone sends, so the group picture is sent again as this list grows.
                    "handed_to": state.active_members().iter().map(|m| bytes::hex(&m.0))
                        .filter(|m| self.pieces.handed.contains_key(&format!("{id}:{m}")))
                        .collect::<Vec<_>>(),
                    "keys": state.active_members().iter().map(|m| bytes::hex(&m.0)).collect::<Vec<_>>(),
                    "me": bytes::hex(&me.0),
                    "heads": log.heads().len(),
                    "window_ms": state.settings.objection_window_ms(),
                    "removals": open_removals(&state, me),
                    "requests": open_requests(&state, me),
                }))
            })
            .collect()
    }
}

impl State {
    /// Rows for the typed `group_log` table (see the vault).
    pub fn group_log_rows(&self) -> Result<Vec<LogRow>> {
        self.groups.log_rows()
    }

    pub fn join_rows(&self) -> Vec<JoinRow> {
        self.groups.join_rows()
    }

    pub fn hydrate_joins(&mut self, rows: Vec<JoinRow>) {
        self.groups.hydrate_joins(rows);
    }

    /// Fills the groups' events in from the typed table after loading the snapshot.
    pub fn hydrate_group_log(&mut self, events: Vec<([u8; 16], Vec<u8>)>) {
        self.groups.hydrate(events);
    }

    /// What a restart does, without a database: the snapshot comes back from its bytes and the
    /// group events from the `group_log` rows (the vault reads them from the table).
    pub fn reloaded(&self) -> Result<State> {
        let rows = self.group_log_rows()?;
        let rows_joins = self.join_rows();
        let mut state: State = serde_json::from_slice(&serde_json::to_vec(self)?)?;
        let mut events: Vec<_> = rows
            .iter()
            .map(|r| (r.depth, r.group, r.hash, r.event.clone()))
            .collect();
        events.sort_by_key(|(depth, group, hash, _)| (*group, *depth, *hash));
        state.hydrate_group_log(events.into_iter().map(|(_, g, _, e)| (g, e)).collect());
        state.hydrate_joins(rows_joins);
        Ok(state)
    }

    pub(super) fn me(&self) -> Result<MemberKey> {
        Ok(Identity::from_key_pair(self.crypto.identity.pair()?).key())
    }

    /// The group part of the host view: groups, parked count and the waiting entries.
    pub(super) fn groups_view(&self) -> Result<Value> {
        let me = self.me()?;
        let friends = self.friend_names();
        let waiting = self
            .groups
            .waiting
            .iter()
            .map(|(id, w)| json!({"group": id, "since": w.since}))
            .collect::<Vec<_>>();
        // A group still being rejoined shows in the backup part of the view, not as a group.
        let list: Vec<Value> = self
            .groups
            .summary(&me, &friends)
            .into_iter()
            .filter(|g| {
                !g["id"]
                    .as_str()
                    .is_some_and(|id| self.backup.is_returning(id))
            })
            .collect();
        Ok(json!({
            "list": list,
            "hide_names": self.groups.hide_names,
            "parked": self.groups.parked.len(),
            "joins": self.group_joins_view(),
            "chats": self.named_chats(&friends),
            "unread": self.group_unread_view(),
            "waiting": waiting,
            "friend_requests": self.friend_requests_view(),
        }))
    }

    /// Inserts one signed governance event received from anywhere (a hand-over, a relay, the
    /// pairing link). Out-of-order events are parked until their parents arrive.
    pub(super) fn group_event(&mut self, raw: &[u8], now: u64) -> Result<Value> {
        let event = Event::decode(raw).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let id = bytes::encode(&event.group.0);
        let known = self.groups.groups.contains_key(&id);
        if !known {
            ensure!(
                self.groups.groups.len() < GROUPS_MAX,
                "too many groups on this phone"
            );
        }
        // Work on a copy so a refused event leaves nothing behind.
        let mut log = self.groups.log(&id)?;
        match log.insert(event.clone()) {
            Ok(h) => self.gt(format!(
                "event {} accepted into group {} (valid {})",
                super::pair_ops::h4(&h),
                super::pair_ops::h4(&event.group.0),
                log.is_valid(&h) == Some(true)
            )),
            Err(yap_groups::Error::MissingParents(_)) => {
                ensure!(
                    self.groups.parked.len() < PARKED_MAX,
                    "too many events waiting for their parents"
                );
                if !self.groups.parked.iter().any(|(_, b)| b.0 == raw) {
                    self.groups.parked.push((id, Bytes(raw.to_vec())));
                }
                self.gt(format!(
                    "event {} parked: its parents are not here yet",
                    super::pair_ops::h4(&event.hash())
                ));
                return Ok(json!({"parked": true}));
            }
            Err(e) => {
                self.gt(format!(
                    "event {} refused: {e:?}",
                    super::pair_ops::h4(&event.hash())
                ));
                bail!("group event refused: {e:?}")
            }
        }
        let mut accepted = vec![Bytes(raw.to_vec())];
        // Parked events may now fit; repeat until nothing more does.
        loop {
            let mut progressed = false;
            let mut still = Vec::new();
            for (gid, parked) in std::mem::take(&mut self.groups.parked) {
                if gid == id {
                    let ev = Event::decode(&parked.0).map_err(|e| anyhow::anyhow!("{e:?}"))?;
                    match log.insert(ev) {
                        Ok(_) => {
                            accepted.push(parked);
                            progressed = true;
                            continue;
                        }
                        Err(yap_groups::Error::MissingParents(_)) => {}
                        // A parked event that is bad is dropped; it never entered the log.
                        Err(_) => continue,
                    }
                }
                still.push((gid, parked));
            }
            self.groups.parked = still;
            if !progressed {
                break;
            }
        }
        self.groups
            .groups
            .entry(id.clone())
            .or_default()
            .events
            .extend(accepted);
        // The group arrived through the ordinary route: the waiting entry becomes the chat.
        let me = self.me()?;
        let member = log.state().map(|s| s.is_active(&me)).unwrap_or(false);
        if member && let Some(waited) = self.groups.waiting.remove(&id) {
            self.gt(format!(
                "group {} arrived: \"Waiting to be let in\" became the group",
                super::pair_ops::h4(&event.group.0)
            ));
            // A restored identity that was already a member (the in-person route of profile
            // backup specification 10.5) announces its new address material.
            let sponsor = waited
                .sponsor
                .as_ref()
                .and_then(|s| <[u8; 32]>::try_from(s.0.as_slice()).ok());
            self.author_return_after_waiting(&id, &log, sponsor);
        }
        self.drop_removed_keys(&id)?;
        // A member's return changes who they are to this phone at once (specification 10.2).
        self.group_returns_apply(&id, now);
        Ok(json!({"group": id, "member": member, "events": log.len()}))
    }

    /// The join request went out: show "Waiting to be let in" in the chat list.
    pub(super) fn group_waiting_add(&mut self, group: &str, now: u64) -> Result<Value> {
        group_id(group)?;
        ensure!(
            self.groups.waiting.len() < WAITING_MAX || self.groups.waiting.contains_key(group),
            "too many groups are waiting"
        );
        self.groups
            .waiting
            .entry(group.to_owned())
            .or_insert(Waiting {
                since: now,
                sponsor: None,
            });
        Ok(json!({}))
    }

    /// Remembers who sponsors a waiting entry (the paired peer's member key).
    pub(super) fn group_waiting_sponsor(&mut self, group: &str, sponsor: [u8; 32]) {
        if let Some(w) = self.groups.waiting.get_mut(group) {
            w.sponsor = Some(Bytes(sponsor.to_vec()));
        }
    }

    /// Takes a group off this phone only: its log, keys, sessions and chat. Nothing is sent: the
    /// governance rules have no leave event, so the other members still list this person.
    pub(super) fn group_leave_local(&mut self, group: &str) -> Result<Value> {
        group_id(group)?;
        let prefix = format!("{group}:");
        self.groups.groups.remove(group);
        self.groups.waiting.remove(group);
        self.groups.creating.remove(group);
        self.groups.inboxes.remove(group);
        self.groups.parked.retain(|(g, _)| g != group);
        self.groups.bundles.retain(|_, b| b.group != group);
        self.groups.keys.own.remove(group);
        self.groups.keys.chats.remove(group);
        let peers: Vec<String> = self
            .groups
            .keys
            .peers
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        for slot in peers {
            if let Some((_, member)) = slot.split_once(':') {
                self.groups
                    .keys
                    .sender_keys
                    .0
                    .retain(|k, _| !k.starts_with(&format!("{member}:")));
            }
            self.groups.keys.peers.remove(&slot);
        }
        self.groups.pieces.forget_group_all(group);
        self.groups.jobs.retain(|_, j| j.group != group);
        // A group left while it was still being rejoined, and what was kept for returns.
        self.backup.drop_returning(group);
        self.groups
            .keys
            .applied
            .retain(|k, _| !k.starts_with(&prefix));
        self.groups
            .keys
            .marks
            .retain(|k, _| !k.starts_with(&prefix));
        self.groups
            .keys
            .rotated_at
            .retain(|k, _| !k.starts_with(&prefix));
        self.groups
            .keys
            .rotation_due
            .retain(|k| !k.starts_with(&prefix));
        self.groups
            .keys
            .held_for_return
            .retain(|h| h.group != group);
        self.groups
            .keys
            .sent_triples
            .retain(|k| !k.starts_with(&prefix));
        self.groups.keys.return_outbox.retain(|(g, ..)| g != group);
        Ok(json!({}))
    }

    /// The person removes a waiting entry. A real group chat is never removed this way.
    pub(super) fn group_waiting_remove(&mut self, group: &str) -> Result<Value> {
        self.groups.waiting.remove(group);
        Ok(json!({}))
    }

    /// Builds the signed request to join `group`: a fresh purpose-1 bundle, a fresh fallback
    /// inbox key, and the candidate's signature over both. The private pre-keys stay here.
    pub(super) fn group_join_request(&mut self, group: &str, now: u64) -> Result<Value> {
        let gid = group_id(group)?;
        ensure!(
            self.groups.bundles.len() < BUNDLES_MAX,
            "too many unused group bundles"
        );
        // A new request starts this phone's part of the group again: no sending key, no record of
        // having handed one over, no inbox keys (a rejoining member makes new ones).
        self.groups.keys.own.remove(group);
        self.groups.pieces.forget_group(group);
        let pair = self.crypto.identity.pair()?;
        let bundle_id = self.groups.next_bundle.max(1);
        self.groups.next_bundle = bundle_id + 1;
        let (bundle, signed, kyber) = Ygk1::create(
            &pair,
            1,
            bundle_id,
            self.crypto.identity.registration(),
            now,
        )
        .map_err(|e| anyhow::anyhow!("bundle: {e:?}"))?;
        let mut fallback = [0u8; 32];
        OsRng.unwrap_err().fill(&mut fallback);
        let identity = Identity::from_key_pair(pair);
        let request = JoinRequest::sign(&identity, gid, bundle.encode(), fallback)
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        self.groups.bundles.insert(
            bundle_id,
            StoredBundle {
                group: group.to_owned(),
                purpose: 1,
                signed: Bytes(signed.serialize()?),
                kyber: Bytes(kyber.serialize()?),
                created: now,
                public: Bytes(bundle.encode()),
            },
        );
        self.groups
            .inboxes
            .insert(group.to_owned(), Bytes(fallback.to_vec()));
        Ok(json!({"request": bytes::encode(&request.to_bytes()), "bundle_id": bundle_id}))
    }
}

/// The name, description, photo and change lines of a group, for the host. Only what the log says:
/// no invented name; `name` is null until the first info arrives.
fn info_view(
    store: &GroupStore,
    state: &yap_groups::state::GroupState,
    me: &MemberKey,
    names: &Names,
) -> Value {
    let Some(info) = &state.info else {
        return json!({"name": null, "description": "", "photo": null, "changes": []});
    };
    let photo = info.photo.map(|p| {
        json!({
            "hash": bytes::encode(&p.hash),
            "size": p.size,
            "have": store.photos.contains_key(&bytes::hex(&p.hash)),
        })
    });
    let changes: Vec<Value> = state
        .info_changes
        .iter()
        .rev()
        .take(50)
        .rev()
        .map(|c| {
            json!({
                "event": bytes::hex(&c.event),
                "at": store.info_seen.get(&bytes::hex(&c.event)).copied().unwrap_or(0),
                "author": bytes::hex(&c.author.0),
                "author_name": names.of_member(&c.author),
                "mine": c.author == *me,
                "name": c.name,
                "description": c.description,
                "photo_changed": c.photo_changed,
            })
        })
        .collect();
    json!({
        "name": info.name,
        "description": info.description,
        "photo": photo,
        "by": bytes::hex(&info.author.0),
        "changes": changes,
    })
}

/// The name to show for each member of one group, worked out the same way on every phone:
/// "You" for this phone; the name of a paired friend; the name the member announced; otherwise
/// "Member N", N being the order of admission. Never a key.
pub(super) struct Names {
    shown: BTreeMap<MemberKey, String>,
}

impl Names {
    pub(super) fn of(
        log: &Log,
        state: &yap_groups::state::GroupState,
        me: &MemberKey,
        friends: &BTreeMap<MemberKey, String>,
    ) -> Names {
        // Order of admission: how deep the member's joining event is, then the key, among
        // everyone who has ever been a member, so a number never moves when people join or go.
        let mut order: Vec<(u64, MemberKey)> = state
            .members
            .iter()
            .map(|(m, v)| (log.depth_of(&v.joined_at).unwrap_or(u64::MAX), *m))
            .collect();
        order.sort();
        let shown = order
            .iter()
            .enumerate()
            .map(|(i, (_, m))| {
                let text = if m == me {
                    "You".to_owned()
                } else if let Some(n) = friends.get(m) {
                    n.clone()
                } else if let Some(n) = state.names.get(m) {
                    n.clone()
                } else {
                    format!("Member {}", i + 1)
                };
                (*m, text)
            })
            .collect();
        Names { shown }
    }

    /// Anyone who is not (or never was) a member of the group gets a neutral label, never a key.
    pub(super) fn of_member(&self, m: &MemberKey) -> String {
        self.shown
            .get(m)
            .cloned()
            .unwrap_or_else(|| "Former member".to_owned())
    }
}

/// Every current member with the name to show, the role and whether it is this phone: this
/// phone first, then by order of admission.
fn people(
    log: &Log,
    state: &yap_groups::state::GroupState,
    me: &MemberKey,
    friends: &BTreeMap<MemberKey, String>,
) -> Vec<Value> {
    let names = Names::of(log, state, me, friends);
    let mut list: Vec<(bool, u64, MemberKey)> = state
        .active_members()
        .into_iter()
        .map(|m| {
            let depth = state
                .members
                .get(&m)
                .and_then(|v| log.depth_of(&v.joined_at))
                .unwrap_or(u64::MAX);
            (m != *me, depth, m)
        })
        .collect();
    list.sort();
    list.into_iter()
        .map(|(_, _, m)| {
            // The crate's own rules for `SetAdmin`: an admin makes an admin; only the
            // SuperAdmin removes one; nobody changes the SuperAdmin's role.
            let ordinary = m != *me && !state.is_super_admin(&m);
            let can_make_admin = ordinary && state.is_admin(me) && !state.is_admin(&m);
            let can_remove_admin = ordinary && state.is_super_admin(me) && state.is_admin(&m);
            json!({"key": bytes::hex(&m.0), "name": names.of_member(&m), "role": role_of(state, &m), "me": m == *me,
                "can_make_admin": can_make_admin, "can_remove_admin": can_remove_admin,
                "friend": friends.contains_key(&m)})
        })
        .collect()
}

impl State {
    /// The names of paired friends, by member key (the contact's identity key without its first
    /// byte). A friend's own name for them beats the name they announce in a group.
    pub fn friend_names(&self) -> BTreeMap<MemberKey, String> {
        self.contacts
            .values()
            .filter(|c| !c.hidden && c.ready)
            .filter_map(|c| {
                let identity = PublicBundle::decode(&c.remote.0).ok()?.identity;
                let key: [u8; 32] = identity.get(1..33)?.try_into().ok()?;
                Some((MemberKey(key), c.name.clone()))
            })
            .collect()
    }

    /// The group chats with each message's sender named the way the group's members are.
    fn named_chats(&self, friends: &BTreeMap<MemberKey, String>) -> Value {
        let me = match self.me() {
            Ok(m) => m,
            Err(_) => return self.group_chats_view(),
        };
        let mut chats = self.group_chats_view();
        let Some(map) = chats.as_object_mut() else {
            return chats;
        };
        for (group, messages) in map.iter_mut() {
            let Ok(log) = self.groups.log(group) else {
                continue;
            };
            let Ok(state) = log.state() else { continue };
            let names = Names::of(&log, &state, &me, friends);
            if let Some(list) = messages.as_array_mut() {
                // The group's picture travels as an attachment but is not a chat message.
                list.retain(|m| m["attachment"]["name"] != super::GROUP_PHOTO_NAME);
                for m in list {
                    let key = m["sender"]
                        .as_str()
                        .and_then(|h| super::group_keys::hex_to_32(h).ok());
                    m["sender_name"] = match key {
                        Some(k) => json!(names.of_member(&MemberKey(k))),
                        None => json!("Former member"),
                    };
                }
            }
        }
        chats
    }
}
