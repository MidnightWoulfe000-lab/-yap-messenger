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
use yap_groups::{Event, GroupId, Identity, Log, MemberKey};

/// Most parked events (their parents have not arrived) across all groups.
const PARKED_MAX: usize = 256;
/// Most groups one phone holds.
const GROUPS_MAX: usize = 64;
/// Most waiting entries.
const WAITING_MAX: usize = 16;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct GroupRecord {
    /// Accepted events in the order they were inserted; replaying them rebuilds the log.
    events: Vec<Bytes>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Waiting {
    /// When the join request was sent (working time).
    since: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct GroupStore {
    groups: BTreeMap<String, GroupRecord>,
    parked: Vec<(String, Bytes)>,
    waiting: BTreeMap<String, Waiting>,
}

fn group_id(text: &str) -> Result<GroupId> {
    let raw = bytes::decode(text, 16)?;
    ensure!(raw.len() == 16, "group id must be 16 bytes");
    Ok(GroupId(raw.try_into().unwrap()))
}

impl GroupStore {
    fn log(&self, id: &str) -> Result<Log> {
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

    /// Group IDs this phone is an active member of, with their derived state.
    fn summary(&self, me: &MemberKey) -> Vec<Value> {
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
                    "events": log.len(),
                    "heads": log.heads().len(),
                }))
            })
            .collect()
    }
}

impl State {
    fn me(&self) -> Result<MemberKey> {
        Ok(Identity::from_key_pair(self.crypto.identity.pair()?).key())
    }

    /// The group part of the host view: groups, parked count and the waiting entries.
    pub(super) fn groups_view(&self) -> Result<Value> {
        let me = self.me()?;
        let waiting = self
            .groups
            .waiting
            .iter()
            .map(|(id, w)| json!({"group": id, "since": w.since}))
            .collect::<Vec<_>>();
        Ok(json!({
            "list": self.groups.summary(&me),
            "parked": self.groups.parked.len(),
            "waiting": waiting,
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
            Ok(_) => {}
            Err(yap_groups::Error::MissingParents(_)) => {
                ensure!(
                    self.groups.parked.len() < PARKED_MAX,
                    "too many events waiting for their parents"
                );
                if !self.groups.parked.iter().any(|(_, b)| b.0 == raw) {
                    self.groups.parked.push((id, Bytes(raw.to_vec())));
                }
                return Ok(json!({"parked": true}));
            }
            Err(e) => bail!("group event refused: {e:?}"),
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
        if member {
            self.groups.waiting.remove(&id);
        }
        let _ = now;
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
            .or_insert(Waiting { since: now });
        Ok(json!({}))
    }

    /// The person removes a waiting entry. A real group chat is never removed this way.
    pub(super) fn group_waiting_remove(&mut self, group: &str) -> Result<Value> {
        self.groups.waiting.remove(group);
        Ok(json!({}))
    }
}
