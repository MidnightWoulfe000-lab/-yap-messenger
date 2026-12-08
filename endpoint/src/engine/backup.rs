//! Profile backup, restore and the new phone notice, inside the engine (stage 2 of
//! `docs/proposals/profile-backup-spec-v1.md`, version 1.3). Android Keystore wrapping, the
//! backup agent, files and screens are not here (stages 4 and 5); this is the engine's side.
//!
//! # Engine operations (JSON, through `transact` and so through the vault and the native bridge)
//!
//! * `backup_key_set` `{"code": "<recovery code text>"}` -> `{"ok": true}`. Parses the code
//!   (canonicalising it first and checking the check group), derives the root key (spec 5.3.1,
//!   option 1) and keeps **the root, never the code** in the engine state, which the host stores
//!   under Android Keystore. Replaces any earlier root. `Err` text: "That code ..." from the code.
//! * `backup_key_clear` `{}` -> `{}`. Deletes the root (turning the mode off).
//! * `backup_export` `{"name": str, "photo": b64url?, "verified": [contact id hex], "pair_secrets": bool?
//!   (default true), "sealed": bool?, "settings": {"pins": [Ref], "archived": [Ref], "mutes": [{"chat": Ref,
//!   "until": u64 | null}], "tabs": [{"name": str, "chats": [Ref]}]}}` where `Ref` is
//!   `{"kind": "friend" | "group", "id": str}` (a friend's contact ID in hex, a group's engine ID)
//!   -> `{"body": b64url}` (the padded `YBK1` body, for Easy) or, with `sealed: true`,
//!   `{"container": b64url}` (a `YBS1` container sealed under the stored root with a fresh salt and
//!   nonce; refused if no root is held), and in both cases `"backup_id"` (hex), `"counter"`,
//!   `"epoch"`, `"friends"`, `"groups"`, `"skipped_groups"` (names of groups left out because no
//!   rendezvous member could be written), `"size"`. The backup counter rises by one in the same
//!   committed snapshot. Refuses with "Backup too large." above 2,097,152 bytes.
//! * `backup_restore`, **only on an empty store** (no stored state; the vault calls it with none):
//!   `{"body": b64url}` (Easy) or `{"container": b64url, "code": str}` (Strict, a place) ->
//!   `{"epoch", "name", "hide_names", "friends": [{"id", "name", "verified", "needs_scan"}],
//!   "groups": [{"id", "name", "own_name"}], "settings": {...as above...}, "dropped_refs", "counter"}`.
//!   The vault also takes `"_meta"` (the profile name and photo) out of the answer and stores them
//!   in the same transaction. With state present the call is refused ("This phone already has a
//!   Yap identity."). Nothing is sent before the commit; the notices are queued in the same
//!   transaction. The backup setting after a restore is Off (no root is kept).
//! * `backup_status` `{}` -> the same object as `view().backup`.
//! * `backup_tick` `{}` -> `{"sent": n, "expired": n, "held_applied": n}`: notice retries (an hour,
//!   then daily, to 30 days after `created`), the 30-day deadline, the 24-hour fallback, held future
//!   notices and tombstones. Also run by `group_tick`.
//! * `receive` handles content type `0x04` messages (kinds 1 to 3 of `YNP1`) for contacts and for
//!   restored friends. A refused message is `{"dropped": reason}` with its attempt charge kept.
//!
//! While `moved` is set (a valid higher-epoch notice reached this phone, spec 11.3) every
//! operation except `init`, `view` and `backup_status` is refused with "moved".
//!
//! **Not built here, and why** (report): the libsignal session that a friend opens to a notice's
//! bundle, the bootstrap that follows it and the move of a restored friend into an ordinary
//! contact. The spec says "existing bootstrap rules", and those are tied to the `YPB1` pairing
//! bundle. Accepting a notice therefore records an [`SessionRequest`] and stops there.
use super::*;
use crate::backup::{
    body::{self, Body, ChatRef},
    code::RecoveryCode,
    epoch::{self, Seen as SeenEpoch, Verdict},
    exchange::{Budget, DAY_MS, Effect, Event, Exchange, HOUR_MS, LIFE_MS, OwnNotice, Phase},
    notice::{self, Notice, Reply},
    seal::{self, KeySource},
};
use crate::labels;
use libsignal_protocol::GenericSignedPreKey;
use yap_groups::MemberKey;

/// Control kinds in the outbox (not data, so custody removes them).
const KIND_NOTICE: u8 = 9;
const KIND_REPLY: u8 = 10;
const KIND_SUPERSEDED: u8 = 11;

const NOTICE_PER_DAY: u32 = 4;
const REPLY_PER_DAY: u32 = 4;
const SUPERSEDED_PER_DAY: u32 = 4;
const TRIALS_PER_HOUR: u32 = 8;
const HELD_MAX: usize = 2;
const HELD_LIFE_MS: u64 = 30 * DAY_MS;
const TOMBSTONE_MS: u64 = 30 * DAY_MS;
const RESTORED_MAX: usize = 64;

/// A friend recreated from a backup. There is no session, hint or outgoing ciphertext. It becomes
/// an ordinary contact only after the session exchange of section 9.4 (not built in stage 2).
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct RestoredFriend {
    identity: Bytes,
    name: String,
    verified: bool,
    paired_at: u64,
    /// Weekly pair secrets, stepped forward from the backup's week (rotating address labels).
    secrets: BTreeMap<u64, Bytes>,
    /// The friend's hint for messages to them, from a valid kind 2.
    hint: Option<Bytes>,
}

impl RestoredFriend {
    fn identity33(&self) -> Option<[u8; 33]> {
        self.identity.0.as_slice().try_into().ok()
    }
    fn secret_at(&self, week: u64) -> Option<[u8; 32]> {
        labels::secret_for(&self.secrets, week)
    }
}

/// A group in the `returning` phase: what the backup said, and how far the rejoin has got
/// (specification 10.3). Nothing is sent for it until the first tick after the restore commits.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct ReturnRecord {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) own_name: String,
    /// The fallback inbox key the group's log gave this person at the saved heads (specification
    /// 3.3 and 10.3.1). The old phone's members still address answers to it, so it is the group's
    /// **old fallback inbox** while the group is `returning`. 32 bytes, never all zero.
    #[serde(default)]
    pub(super) own_fallback: Bytes,
    pub(super) heads: Vec<Bytes>,
    /// Rendezvous members: (33-byte identity key, catch-up bundle, fallback inbox key).
    pub(super) rendezvous: Vec<(Bytes, Bytes, Bytes)>,
    /// When step 2 started (working time); 0 while nothing has been sent.
    #[serde(default)]
    pub(super) started: u64,
    /// Rendezvous members (member key, hex) that have answered the catch-up.
    #[serde(default)]
    pub(super) answered: Vec<String>,
    /// This phone's own signed `MemberReturn`, made when step 2 starts. It is sent to a member
    /// only after that member has answered (step 4) and joins this phone's log once the full log
    /// has arrived.
    #[serde(default)]
    pub(super) own_return: Option<Bytes>,
    /// Members the return has been sent to, as member keys in hex.
    #[serde(default)]
    pub(super) return_sent: Vec<String>,
    /// Rendezvous members (hex) whose catch-up has been opened, or that could not be (a bundle
    /// that does not verify). A burst of groups is opened over several ticks.
    #[serde(default)]
    pub(super) opened: Vec<String>,
    /// What the screen says: "waiting" (waiting for members), "may_have_changed" (7 days with no
    /// answer: "This group may have changed. Ask a member."), "in_person" (every saved rendezvous
    /// address has stopped working: an in-person recovery, no promise of an automatic return).
    #[serde(default)]
    pub(super) status: String,
}

impl ReturnRecord {
    /// The member key (32 bytes) and the saved inbox key of a rendezvous member.
    pub(super) fn rendezvous_members(&self) -> Vec<([u8; 32], Vec<u8>, [u8; 32])> {
        self.rendezvous
            .iter()
            .filter_map(|(identity, bundle, inbox)| {
                let member: [u8; 32] = identity.0.get(1..33)?.try_into().ok()?;
                Some((
                    member,
                    bundle.0.clone(),
                    inbox.0.as_slice().try_into().ok()?,
                ))
            })
            .collect()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct NoticeMaterial {
    bytes: Bytes,
    bundle_id: u32,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Tombstone {
    epoch: u64,
    at: u64,
    notice: Bytes,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SeenRecord {
    epoch: u64,
    digest: Bytes,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Held {
    bytes: Bytes,
    received: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Conflict {
    epoch: u64,
    at: u64,
}

/// What a friend must do next for an accepted notice: open a session to its bundle and send the
/// bootstrap, tagged with the notice digest. Recorded, not carried out (see the module header).
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SessionRequest {
    tag: Bytes,
    token: Bytes,
    hint: Bytes,
    /// The hint this phone gave the new phone in its kind 2 reply.
    reply_hint: Bytes,
    bundle: Bytes,
    created: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct BackupState {
    /// The device epoch (0 for a first phone).
    epoch: u64,
    /// The backup counter: rises by one at every backup written.
    counter: u64,
    /// `(epoch, at)` of the notice that moved this identity to another phone (spec 11.3).
    moved: Option<(u64, u64)>,
    /// The retained root key (spec 5.3.1, option 1). Never the code.
    root: Option<Bytes>,
    restored: BTreeMap<String, RestoredFriend>,
    returning: BTreeMap<String, ReturnRecord>,
    exchanges: BTreeMap<String, Exchange>,
    notices: BTreeMap<String, NoticeMaterial>,
    previous: BTreeMap<String, NoticeMaterial>,
    replies: BTreeMap<String, Bytes>,
    seen: BTreeMap<String, SeenRecord>,
    held: BTreeMap<String, Vec<Held>>,
    tombstones: BTreeMap<String, Tombstone>,
    conflicts: BTreeMap<String, Conflict>,
    sessions: BTreeMap<String, SessionRequest>,
    budget: Budget,
}

impl BackupState {
    /// Whether this group is one the phone is still rejoining after a restore.
    pub(super) fn is_returning(&self, group: &str) -> bool {
        self.returning.contains_key(group)
    }

    pub(super) fn returning_record(&self, group: &str) -> Option<&ReturnRecord> {
        self.returning.get(group)
    }

    pub(super) fn returning_mut(&mut self, group: &str) -> Option<&mut ReturnRecord> {
        self.returning.get_mut(group)
    }

    pub(super) fn returning_ids(&self) -> Vec<String> {
        self.returning.keys().cloned().collect()
    }

    pub(super) fn drop_returning(&mut self, group: &str) {
        self.returning.remove(group);
    }

    pub(super) fn device_epoch(&self) -> u64 {
        self.epoch
    }

    pub(super) fn budget_kept(&self) -> Budget {
        self.budget.clone()
    }

    pub(super) fn set_budget(&mut self, budget: Budget) {
        self.budget = budget;
    }

    /// A friend whose old session was retired by a notice and whose new one is not made yet.
    pub(super) fn reconnecting(&self, id: &str) -> bool {
        self.exchanges
            .get(id)
            .is_some_and(|e| matches!(e.phase, Phase::Bootstrapping | Phase::AwaitingBootstrap))
    }

    pub(super) fn needs_scan(&self, id: &str) -> bool {
        self.exchanges
            .get(id)
            .is_some_and(|e| e.phase == Phase::NeedsScan)
    }

    pub(super) fn is_restored(&self, id: &str) -> bool {
        self.restored.contains_key(id)
    }

    pub(super) fn is_moved(&self) -> bool {
        self.moved.is_some()
    }

    pub(super) fn step_restored_secrets(&mut self, now: u64) -> usize {
        let mut failed = 0;
        for r in self.restored.values_mut() {
            if labels::advance(&mut r.secrets, now).is_err() {
                failed += 1;
            }
        }
        failed
    }

    fn own33(crypto: &CryptoStore) -> Option<[u8; 33]> {
        crypto
            .identity
            .pair()
            .ok()?
            .identity_key()
            .serialize()
            .as_ref()
            .try_into()
            .ok()
    }

    /// Restored friends whose incoming label for this envelope's hour is its destination.
    pub(super) fn restored_matches(
        &self,
        crypto: &CryptoStore,
        header: &Header,
        week: u64,
        hour: u64,
    ) -> Vec<(String, [u8; 32])> {
        let Some(mine) = Self::own33(crypto) else {
            return vec![];
        };
        let mut out = vec![];
        for (id, r) in &self.restored {
            let (Some(theirs), Some(secret)) = (r.identity33(), r.secret_at(week)) else {
                continue;
            };
            let key = labels::label_key(&secret);
            if labels::tag(&key, labels::direction(&theirs, &mine), hour) == header.destination {
                out.push((id.clone(), key));
            }
        }
        out
    }

    pub(super) fn restored_labels(
        &self,
        crypto: &CryptoStore,
        first: u64,
        last: u64,
    ) -> Vec<(String, u64)> {
        let Some(mine) = Self::own33(crypto) else {
            return vec![];
        };
        let mut out = vec![];
        for r in self.restored.values() {
            let Some(theirs) = r.identity33() else {
                continue;
            };
            for hour in first..=last {
                let week = labels::week_of(hour.saturating_mul(yap_core::outer::HOUR_MS));
                let Some(secret) = r.secret_at(week) else {
                    continue;
                };
                let key = labels::label_key(&secret);
                let tag = labels::tag(&key, labels::direction(&theirs, &mine), hour);
                out.push((crate::bytes::hex(&tag), hour));
            }
        }
        out
    }

    /// The body of a content-type-`0x04` message from a restored friend, if it opens.
    pub(super) fn open_restored(
        &self,
        crypto: &CryptoStore,
        id: &str,
        label_key: &[u8; 32],
        envelope: &Envelope,
    ) -> Option<Vec<u8>> {
        let header = envelope.header();
        let mine = Self::own33(crypto)?;
        let theirs = self.restored.get(id)?.identity33()?;
        let key = super::labelled::outer_key(label_key, &theirs, &mine, header.created_ms);
        notice::open_outer(&key, &header.binding(), envelope.ciphertext())
    }

    fn tombstone_live(&self, id: &str, now: u64) -> bool {
        self.tombstones
            .get(id)
            .is_some_and(|t| now < t.at.saturating_add(TOMBSTONE_MS))
    }

    fn view(&self) -> Value {
        let restored: Vec<Value> = self
            .restored
            .iter()
            .map(|(id, r)| {
                let ex = self.exchanges.get(id);
                json!({"id": id, "name": r.name, "verified": r.verified,
                    "phase": ex.map_or("normal", |e| phase_name(e.phase)),
                    "needs_scan": ex.is_some_and(|e| e.phase == Phase::NeedsScan),
                    "hint_set": r.hint.is_some()})
            })
            .collect();
        // Honest wording for the screen (specification 10.3, steps 7 and 8): "Waiting for
        // members" until someone answers, "This group may have changed. Ask a member." after 7
        // days with no answer, and an in-person recovery when every saved rendezvous member's
        // address has stopped working. Only what this phone knows.
        let returning: Vec<Value> = self
            .returning
            .iter()
            .map(|(id, g)| {
                json!({"group": id, "name": g.name, "description": g.description,
                    "phase": "returning", "status": g.status, "own_name": g.own_name,
                    "started": g.started, "answered": g.answered.len(),
                    "rendezvous": g.rendezvous.len()})
            })
            .collect();
        json!({
            "epoch": self.epoch,
            "counter": self.counter,
            "moved": self.moved.map(|(epoch, at)| json!({"epoch": epoch, "at": at})),
            "key_held": self.root.is_some(),
            "restored": restored,
            "returning": returning,
            "conflicts": self.conflicts.iter().map(|(id, c)| json!({"contact": id, "epoch": c.epoch, "at": c.at})).collect::<Vec<_>>(),
            "sessions_pending": self.sessions.keys().collect::<Vec<_>>(),
        })
    }
}

fn phase_name(p: Phase) -> &'static str {
    match p {
        Phase::Normal => "normal",
        Phase::NoticeSent => "notice_sent",
        Phase::AwaitingBootstrap => "awaiting_bootstrap",
        Phase::Bootstrapping => "bootstrapping",
        Phase::Ready => "ready",
        Phase::NeedsScan => "needs_scan",
    }
}

/// The label, label key, own identity and the friend's identity for a message made at some time.
type LabelTo = (Token, [u8; 32], [u8; 33], [u8; 33]);

/// A friend as the notice code sees one: a contact, or a friend restored from a backup.
struct Peer {
    identity: [u8; 33],
    paired_at: u64,
}

fn parse_ref(v: &Value) -> Result<ChatRef> {
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("chat reference needs an id"))?;
    match v.get("kind").and_then(Value::as_str) {
        Some("friend") => {
            Ok(ChatRef::Friend(bytes::unhex(id)?.try_into().map_err(
                |_| anyhow::anyhow!("a friend reference is 32 bytes"),
            )?))
        }
        Some("group") => {
            Ok(ChatRef::Group(bytes::decode(id, 16)?.try_into().map_err(
                |_| anyhow::anyhow!("a group reference is 16 bytes"),
            )?))
        }
        _ => bail!("unknown chat reference kind"),
    }
}

fn ref_json(c: &ChatRef) -> Value {
    match c {
        ChatRef::Friend(id) => json!({"kind": "friend", "id": bytes::hex(id)}),
        ChatRef::Group(id) => json!({"kind": "group", "id": bytes::encode(id)}),
    }
}

fn refs(args: &Value, key: &str) -> Result<Vec<ChatRef>> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().map(parse_ref).collect::<Result<Vec<_>>>())
        .unwrap_or_else(|| Ok(vec![]))
}

fn clean_text(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars().filter(|c| !c.is_control()) {
        if out.len() + c.len_utf8() > max {
            break;
        }
        out.push(c);
    }
    out
}

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    OsRng
        .try_fill_bytes(&mut out)
        .expect("the operating system provides randomness");
    out
}

impl State {
    fn own33(&self) -> Result<[u8; 33]> {
        Ok(self
            .crypto
            .identity
            .pair()?
            .identity_key()
            .serialize()
            .as_ref()
            .try_into()?)
    }

    /// Gives `moved` its effect: nothing but a view is allowed (spec 11.3).
    pub(super) fn ensure_not_moved(&self, op: &str) -> Result<()> {
        ensure!(
            !self.backup.is_moved() || matches!(op, "init" | "view" | "backup_status"),
            "moved"
        );
        Ok(())
    }

    /// The backup part of the host view.
    pub(super) fn backup_view(&self) -> Value {
        self.backup.view()
    }

    fn peer(&self, id: &str) -> Option<Peer> {
        if let Some(c) = self.contacts.get(id)
            && !c.hidden
            && c.ready
            && c.remote_confirmation.is_some()
            && !c.phase.starts_with("Pairing expired")
        {
            let identity = PublicBundle::decode(&c.remote.0).ok()?.identity;
            return Some(Peer {
                identity: identity.try_into().ok()?,
                paired_at: c.created,
            });
        }
        let r = self.backup.restored.get(id)?;
        Some(Peer {
            identity: r.identity33()?,
            paired_at: r.paired_at,
        })
    }

    // ----------------------------------------------------------------------------------------
    // Keys

    pub(super) fn backup_key_set(&mut self, code: &str) -> Result<Value> {
        let code = RecoveryCode::parse(code).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.backup.root = Some(Bytes(code.root().to_vec()));
        Ok(json!({"ok": true}))
    }

    pub(super) fn backup_key_clear(&mut self) -> Value {
        self.backup.root = None;
        json!({})
    }

    // ----------------------------------------------------------------------------------------
    // Export

    pub(super) fn backup_export(&mut self, args: &Value, now: u64) -> Result<Value> {
        let sealed = args.get("sealed").and_then(Value::as_bool).unwrap_or(false);
        let root: Option<[u8; 32]> = match (&self.backup.root, sealed) {
            (Some(r), true) => Some(
                r.0.as_slice()
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("stored backup key is damaged"))?,
            ),
            (None, true) => bail!("No backup key is set. Turn Strict on first."),
            _ => None,
        };
        let pair = self.crypto.identity.pair()?;
        let identity_public: [u8; 33] = pair.identity_key().serialize().as_ref().try_into()?;
        let identity_private: [u8; 32] = pair.private_key().serialize().as_slice().try_into()?;
        let pair_secrets = args
            .get("pair_secrets")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let verified: Vec<String> = args
            .get("verified")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let photo = match args.get("photo").and_then(Value::as_str) {
            Some(p) => bytes::decode(p, body::PHOTO_MAX)?,
            None => vec![],
        };

        // Friends: real contacts only (never a hidden group-join record, never one mid-pairing).
        let mut friends = Vec::new();
        for (id, c) in &self.contacts {
            if c.hidden || !c.ready {
                continue;
            }
            let identity: [u8; 33] = PublicBundle::decode(&c.remote.0)?
                .identity
                .try_into()
                .map_err(|_| anyhow::anyhow!("identity key"))?;
            let pair = if pair_secrets {
                let (week, secret) = match c.secrets.iter().next_back() {
                    Some((w, s)) => (*w, s.0.as_slice().try_into()?),
                    None => (c.week, c.pair_secret.0.as_slice().try_into()?),
                };
                Some(body::PairSecret { secret, week })
            } else {
                None
            };
            friends.push(body::Friend {
                identity,
                name: clean_text(&c.name, body::NAME_MAX).trim().to_owned(),
                verified: verified.iter().any(|v| v == id),
                paired_at: c.created,
                pair,
            });
        }
        // A restored phone's friends that have not yet become contacts are still friends: the
        // next backup keeps them (with the newest pair secret each holds).
        for (id, r) in &self.backup.restored {
            let Some(identity) = r.identity33() else {
                continue;
            };
            let pair = if pair_secrets {
                let Some((week, secret)) = r.secrets.iter().next_back() else {
                    continue;
                };
                Some(body::PairSecret {
                    secret: secret.0.as_slice().try_into()?,
                    week: *week,
                })
            } else {
                None
            };
            friends.push(body::Friend {
                identity,
                name: clean_text(&r.name, body::NAME_MAX).trim().to_owned(),
                verified: r.verified || verified.iter().any(|v| v == id),
                paired_at: r.paired_at,
                pair,
            });
        }
        for f in &mut friends {
            if f.name.is_empty() {
                f.name = "Yap user".into();
            }
        }
        friends.sort_by_key(|f| f.identity);

        // Groups: one rejoin record for each group this person is an active member of.
        let me = self.me()?;
        let mut groups = Vec::new();
        let mut skipped = Vec::new();
        let mut opted_out = Vec::new();
        for gid in self.groups.groups.keys() {
            let id16: [u8; 16] = bytes::decode(gid, 16)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("group id"))?;
            let log = self.groups.log(gid)?;
            let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
            if !state.is_active(&me) || self.backup.is_returning(gid) {
                continue;
            }
            // `BackupPolicy` (specification 10.5): a group whose admins (or members, in a
            // collective) said "members can't back up this group" is left out, and so is removed
            // from the next backup written. An honest phone follows the rule; it cannot erase an
            // earlier backup.
            if !state.members_may_back_up() {
                opted_out.push(
                    state
                        .info
                        .as_ref()
                        .map_or_else(String::new, |i| i.name.clone()),
                );
                continue;
            }
            let Some(info) = state.info.clone() else {
                continue;
            };
            // The key the record saves is the one the log gives this person **at the saved
            // heads** (specification 3.3, v1.5). The phone's own record of the key it holds must
            // equal it, or the group is left out: a record may never carry a key members do not use.
            let mut heads = log.heads();
            heads.truncate(body::HEADS_MAX);
            let held: Option<[u8; 32]> = self
                .groups
                .inboxes
                .get(gid)
                .and_then(|k| <[u8; 32]>::try_from(k.0.as_slice()).ok());
            let given = log
                .state_at_heads(&heads)
                .ok()
                .and_then(|then| Self::join_data_in(&log, &then, &me, true))
                .map(|(_, key)| key);
            let own_fallback = match (held, given) {
                (Some(h), Some(g)) if h == g && h != [0u8; 32] => h,
                _ => {
                    skipped.push(info.name.clone());
                    continue;
                }
            };
            let mut rendezvous = Vec::new();
            let mut members: Vec<MemberKey> = state
                .members
                .keys()
                .filter(|m| state.is_active(m) && **m != me)
                .copied()
                .collect();
            members.sort();
            // Members known to have shown this phone's latest return come first (specification
            // 3.3, v1.6): a preference in choosing, not an exclusion. The sort is stable.
            let showed = self.members_that_showed_latest_return(gid, &state, &me);
            members.sort_by_key(|m| !showed.contains(m));
            for m in members {
                if rendezvous.len() >= body::RENDEZVOUS_MAX {
                    break;
                }
                let Some((bundle, inbox)) = Self::member_join_data(&log, &m) else {
                    continue;
                };
                let member = body::identity_key_of(&m.0);
                if crate::ygk1::Ygk1::decode_on(&bundle, crate::ygk1::Route::JoinRequest)
                    .ok()
                    .is_none_or(|b| b.identity != member)
                {
                    continue;
                }
                rendezvous.push(body::Rendezvous {
                    member,
                    bundle,
                    inbox,
                });
            }
            if rendezvous.is_empty() {
                skipped.push(info.name.clone());
                continue;
            }
            groups.push(body::GroupRecord {
                id: id16,
                name: clean_text(&info.name, body::NAME_MAX),
                description: info
                    .description
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .take(body::DESCRIPTION_MAX)
                    .collect::<String>(),
                own_name: clean_text(
                    self.groups.my_names.get(gid).map_or("", String::as_str),
                    body::NAME_MAX,
                ),
                own_fallback,
                heads,
                rendezvous,
            });
        }
        groups.sort_by_key(|g| g.id);

        let settings = args.get("settings").cloned().unwrap_or(Value::Null);
        let mutes = settings
            .get("mutes")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|m| {
                        let chat = parse_ref(m.get("chat").unwrap_or(&Value::Null))?;
                        let until = m
                            .get("until")
                            .and_then(Value::as_u64)
                            .unwrap_or(body::MUTE_ALWAYS);
                        Ok((chat, until))
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .unwrap_or_else(|| Ok(vec![]))?;
        let tabs = settings
            .get("tabs")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|t| {
                        Ok(body::Tab {
                            name: t
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned(),
                            chats: refs(t, "chats")?,
                        })
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .unwrap_or_else(|| Ok(vec![]))?;

        let counter = self
            .backup
            .counter
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("backup counter exhausted"))?;
        let backup_id = random::<16>();
        let (n_friends, n_groups) = (friends.len(), groups.len());
        let b = Body {
            pair_secrets,
            created_ms: now,
            counter,
            epoch: self.backup.epoch,
            backup_id,
            identity_public,
            identity_private,
            name: clean_text(
                args.get("name").and_then(Value::as_str).unwrap_or(""),
                body::NAME_MAX,
            ),
            photo,
            hide_names: self.groups.hide_names,
            friends,
            groups,
            pins: refs(&settings, "pins")?,
            archived: refs(&settings, "archived")?,
            mutes,
            tabs,
        };
        let padded = b.encode().map_err(|e| anyhow::anyhow!("{e}"))?;
        self.backup.counter = counter;
        let mut out = json!({
            "backup_id": bytes::hex(&backup_id), "counter": counter, "epoch": self.backup.epoch,
            "friends": n_friends, "groups": n_groups, "skipped_groups": skipped,
            "opted_out_groups": opted_out,
            "size": padded.len(), "body_sha256": bytes::hex(&Self::backup_digest(&padded)),
        });
        if let Some(root) = root {
            let container =
                seal::seal_with_root(&root, &padded).map_err(|e| anyhow::anyhow!("{e}"))?;
            out["size"] = json!(container.len());
            out["container"] = json!(bytes::encode(&container));
        } else {
            out["body"] = json!(bytes::encode(&padded));
        }
        Ok(out)
    }

    /// The read-back of section 6.3: opens `container` with the stored root and says whether it is
    /// the content intended (backup ID, counter and the digest of the padded body), not merely
    /// some valid container: validity proves authenticity, not freshness.
    pub(super) fn backup_verify(&self, args: &Value) -> Result<Value> {
        let root: [u8; 32] = self
            .backup
            .root
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No backup key is set."))?
            .0
            .as_slice()
            .try_into()
            .map_err(|_| anyhow::anyhow!("stored backup key is damaged"))?;
        let container = bytes::decode(
            args.get("container")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("missing container"))?,
            seal::CONTAINER_MAX,
        )?;
        let padded = match seal::open(KeySource::Root(&root), &container) {
            Ok(p) => p,
            Err(_) => return Ok(json!({"matches": false, "opens": false})),
        };
        let parsed = Body::decode(&padded).map_err(|e| anyhow::anyhow!("{e}"))?;
        let want_id = args.get("backup_id").and_then(Value::as_str);
        let want_counter = args.get("counter").and_then(Value::as_u64);
        let want_digest = args.get("body_sha256").and_then(Value::as_str);
        let id = bytes::hex(&parsed.body.backup_id);
        let digest = bytes::hex(&Self::backup_digest(&padded));
        let matches = want_id == Some(id.as_str())
            && want_counter == Some(parsed.body.counter)
            && want_digest.is_none_or(|d| d == digest);
        Ok(json!({"matches": matches, "opens": true, "backup_id": id,
            "counter": parsed.body.counter, "body_sha256": digest}))
    }

    // ----------------------------------------------------------------------------------------
    // Restore

    /// Builds a new state from a backup, for an **empty** store. The caller (`transact`) passes
    /// `None` for the stored state and refuses everything else. Nothing is sent: the notices are
    /// queued in the outbox, and the host commits the whole state once.
    pub(super) async fn backup_restore(args: &Value, now: u64) -> Result<(State, Value)> {
        let parsed = if let Some(c) = args.get("container").and_then(Value::as_str) {
            let container = bytes::decode(c, seal::CONTAINER_MAX)?;
            let code = RecoveryCode::parse(args.get("code").and_then(Value::as_str).unwrap_or(""))
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            let padded = seal::open(KeySource::Code(&code), &container)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            Body::decode(&padded)
        } else {
            let padded = bytes::decode(
                args.get("body")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow::anyhow!("missing body"))?,
                body::BODY_MAX,
            )?;
            Body::decode(&padded)
        }
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        let b = &parsed.body;
        // Check the clock: a backup made more than two days ahead of this phone is refused, and
        // the clock is never used to set an epoch from a wrong time.
        ensure!(
            b.created_ms <= now.saturating_add(body::AHEAD_MS),
            "Check your clock"
        );
        let new_epoch = epoch::restored(b.epoch, now).map_err(|e| anyhow::anyhow!("{e}"))?;

        let id_pair = IdentityKeyPair::new(
            IdentityKey::decode(&b.identity_public)?,
            PrivateKey::deserialize(&b.identity_private)?,
        );
        let mut state = State::new(now).await?;
        // No invitation, link, QR or findable address is made by a restore (spec 7.1, item 3).
        state.offers.clear();
        state.current_offer = None;
        state.crypto = CryptoStore {
            identity: crate::store::IdentityStore::restored(&id_pair),
            ..CryptoStore::default()
        };
        state.profile = b.name.clone();
        state.groups.hide_names = b.hide_names;
        state.backup.epoch = new_epoch;
        state.backup.counter = b.counter;

        let this_week = labels::week_of(now);
        for f in &b.friends {
            let id = pairing::contact_id(&f.identity);
            let mut secrets = BTreeMap::new();
            if let Some(p) = &f.pair {
                ensure!(p.week <= this_week, "Check your clock");
                secrets.insert(p.week, Bytes(p.secret.to_vec()));
                labels::advance(&mut secrets, now).map_err(|_| {
                    anyhow::anyhow!("Check your clock: this backup's pair secrets are too old")
                })?;
            }
            state.backup.restored.insert(
                id.clone(),
                RestoredFriend {
                    identity: Bytes(f.identity.to_vec()),
                    name: f.name.clone(),
                    verified: f.verified,
                    paired_at: f.paired_at,
                    secrets,
                    hint: None,
                },
            );
        }
        ensure!(
            state.backup.restored.len() <= RESTORED_MAX,
            "too many friends"
        );
        for g in &b.groups {
            state.backup.returning.insert(
                bytes::encode(&g.id),
                ReturnRecord {
                    name: g.name.clone(),
                    description: g.description.clone(),
                    own_name: g.own_name.clone(),
                    own_fallback: Bytes(g.own_fallback.to_vec()),
                    heads: g.heads.iter().map(|h| Bytes(h.to_vec())).collect(),
                    rendezvous: g
                        .rendezvous
                        .iter()
                        .map(|r| {
                            (
                                Bytes(r.member.to_vec()),
                                Bytes(r.bundle.clone()),
                                Bytes(r.inbox.to_vec()),
                            )
                        })
                        .collect(),
                    started: 0,
                    answered: Vec::new(),
                    own_return: None,
                    return_sent: Vec::new(),
                    opened: Vec::new(),
                    status: "waiting".into(),
                },
            );
        }
        // Notices, in the same transaction as everything else.
        let ids: Vec<String> = state.backup.restored.keys().cloned().collect();
        for id in &ids {
            if state.backup.restored[id].secrets.is_empty() {
                // No pair secret in the backup: the friend comes back only by scanning again.
                state.backup.exchanges.insert(
                    id.clone(),
                    Exchange {
                        phase: Phase::NeedsScan,
                        ..Exchange::default()
                    },
                );
                continue;
            }
            state.make_own_notice(id, now)?;
            state.send_notice(id, now)?;
        }
        let friends: Vec<Value> = b
            .friends
            .iter()
            .map(|f| {
                let id = pairing::contact_id(&f.identity);
                json!({"id": id, "name": f.name, "verified": f.verified,
                    "needs_scan": f.pair.is_none()})
            })
            .collect();
        let data = json!({
            "epoch": new_epoch, "name": b.name, "hide_names": b.hide_names,
            "friends": friends,
            "groups": b.groups.iter().map(|g| json!({"id": bytes::encode(&g.id), "name": g.name, "own_name": g.own_name})).collect::<Vec<_>>(),
            "settings": {
                "pins": b.pins.iter().map(ref_json).collect::<Vec<_>>(),
                "archived": b.archived.iter().map(ref_json).collect::<Vec<_>>(),
                "mutes": b.mutes.iter().map(|(c, u)| json!({"chat": ref_json(c), "until": if *u == body::MUTE_ALWAYS { Value::Null } else { json!(u) }})).collect::<Vec<_>>(),
                "tabs": b.tabs.iter().map(|t| json!({"name": t.name, "chats": t.chats.iter().map(ref_json).collect::<Vec<_>>()})).collect::<Vec<_>>(),
            },
            "dropped_refs": parsed.dropped_refs, "counter": b.counter,
            "_meta": {"name": b.name, "photo": if b.photo.is_empty() { Value::Null } else { json!(bytes::encode(&b.photo)) }},
        });
        Ok((state, data))
    }

    // ----------------------------------------------------------------------------------------
    // Notices: making and sending

    /// This phone's own notice for a restored friend: a new purpose-3 bundle, a fresh hint, signed
    /// by the restored identity.
    fn make_own_notice(&mut self, id: &str, now: u64) -> Result<()> {
        let theirs = self
            .backup
            .restored
            .get(id)
            .and_then(RestoredFriend::identity33)
            .ok_or_else(|| anyhow::anyhow!("restored friend missing"))?;
        let pair = self.crypto.identity.pair()?;
        let bundle_id = self.next_key;
        self.next_key = self
            .next_key
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("prekey identifiers exhausted"))?;
        let (bundle, signed, kyber) =
            notice::create_bundle(&pair, bundle_id, self.crypto.identity.registration(), now)
                .map_err(|e| anyhow::anyhow!("bundle: {e:?}"))?;
        self.crypto
            .signed
            .0
            .insert(bundle_id, Bytes(signed.serialize()?));
        self.crypto
            .pq
            .0
            .insert(bundle_id, Bytes(kyber.serialize()?));
        let n = Notice::sign(
            &pair,
            self.backup.epoch,
            now,
            theirs,
            random::<16>(),
            bundle.encode(),
            self.route,
        );
        let raw = n.encode();
        let own = OwnNotice {
            digest: n.digest(),
            epoch: n.epoch,
            created: now,
            keys_held: true,
            sent: 0,
            last_sent: 0,
        };
        let ex = self.backup.exchanges.entry(id.to_owned()).or_default();
        let effects = ex.apply(Event::OwnNotice { notice: own });
        if let Some(old) = self.backup.notices.insert(
            id.to_owned(),
            NoticeMaterial {
                bytes: Bytes(raw),
                bundle_id,
            },
        ) && effects.contains(&Effect::DeletePreviousBundleKeys)
        {
            self.drop_bundle(old.bundle_id);
        } else if let Some(old) = self.backup.previous.remove(id) {
            self.drop_bundle(old.bundle_id);
        }
        Ok(())
    }

    fn drop_bundle(&mut self, id: u32) {
        self.crypto.signed.0.remove(&id);
        self.crypto.pq.0.remove(&id);
    }

    /// The label, label key and both identities for a message to `id` made at `now`.
    fn label_to(&self, id: &str, now: u64) -> Result<LabelTo> {
        let mine = self.own33()?;
        if let Some(c) = self.contacts.get(id) {
            let (tag, key) = c.outgoing_label(now)?;
            let (m, t) = c.identities()?;
            return Ok((tag, key, m, t));
        }
        let r = self
            .backup
            .restored
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("friend not found"))?;
        let theirs = r
            .identity33()
            .ok_or_else(|| anyhow::anyhow!("identity key"))?;
        let secret = r
            .secret_at(labels::week_of(now))
            .ok_or_else(|| anyhow::anyhow!("This friend needs pairing again"))?;
        let key = labels::label_key(&secret);
        let tag = labels::tag(
            &key,
            labels::direction(&mine, &theirs),
            yap_core::outer::hour_of(now),
        );
        Ok((tag, key, mine, theirs))
    }

    /// One envelope of a `YNP1` message to `id`: the label and outer key of the week this envelope
    /// is sent in (spec 9.1), content type `0x04`.
    fn notice_envelope(&self, id: &str, plain: &[u8], now: u64) -> Result<Envelope> {
        let (tag, label_key, mine, theirs) = self.label_to(id, now)?;
        let header = Header {
            class: 1,
            copies: 96,
            id: pairing::random_token(),
            destination: tag,
            sender_hint: pairing::random_token(),
            created_ms: now,
            expires_ms: now
                .checked_add(MAX_LIFETIME_MS)
                .ok_or_else(|| anyhow::anyhow!("clock overflow"))?,
            hops: 8,
        };
        let key = super::labelled::outer_key(&label_key, &mine, &theirs, now);
        let cipher = notice::seal_outer(&key, &header.binding(), plain);
        Envelope::new(header, cipher)
            .map_err(|_| anyhow::anyhow!("notice exceeds the envelope bound"))
    }

    /// Puts the stored notice for `id` on the wire as a fresh envelope (the same signed bytes, a
    /// new wrapper under the current week) and counts it. Any earlier unsent copy is replaced.
    fn send_notice(&mut self, id: &str, now: u64) -> Result<()> {
        let raw = self
            .backup
            .notices
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("no notice for this friend"))?
            .bytes
            .0
            .clone();
        let envelope = self.notice_envelope(id, &raw, now)?;
        self.outbox
            .retain(|_, p| !(p.contact == id && p.kind == KIND_NOTICE));
        self.queue(id, envelope, KIND_NOTICE, now)?;
        if let Some(ex) = self.backup.exchanges.get_mut(id) {
            ex.notice_sent(now);
        }
        Ok(())
    }

    fn send_plain(&mut self, id: &str, plain: &[u8], kind: u8, now: u64) -> Result<()> {
        let envelope = self.notice_envelope(id, plain, now)?;
        self.queue(id, envelope, kind, now)
    }

    // ----------------------------------------------------------------------------------------
    // Notices: receiving

    /// A content-type-`0x04` message that authenticated under the pair secret of friend `id`.
    /// A refusal is `{"dropped": ...}` and keeps the attempt charge it took (spec 9.3 step 7, B2);
    /// nothing else changes on a refusal.
    pub(super) fn receive_new_phone(
        &mut self,
        envelope: &Envelope,
        id: &str,
        body: &[u8],
        now: u64,
    ) -> Result<Value> {
        let custody = bytes::encode(&envelope.relay_key());
        let Some(peer) = self.peer(id) else {
            return Ok(json!({"dropped": "no such friend"}));
        };
        let outcome = match notice::kind_of(body) {
            Some(1) => self.notice_in(id, &peer, body, now, true)?,
            Some(2) => self.reply_in(id, &peer, body, now)?,
            Some(3) => self.superseded_in(id, &peer, body, now)?,
            _ => return Ok(json!({"dropped": "not a new phone message"})),
        };
        Ok(match outcome {
            Err(why) => json!({"dropped": why}),
            Ok(summary) => {
                json!({"custody": custody, "duplicate": false, "attachment": Value::Null, "backup": summary})
            }
        })
    }

    /// Kind 1, a friend's phone checking a notice (spec 9.3). `charge` is false when a held
    /// notice is checked again later: that is not a new attempt by anyone.
    fn notice_in(
        &mut self,
        id: &str,
        peer: &Peer,
        raw: &[u8],
        now: u64,
        charge: bool,
    ) -> Result<std::result::Result<Value, &'static str>> {
        // Step 2: exact length, tag and kind.
        let Ok(n) = Notice::decode(raw) else {
            return Ok(Err("not a notice"));
        };
        // Step 7 runs here, before steps 5 and 6, as a separate durable, non-refundable charge.
        if charge
            && !self
                .backup
                .budget
                .charge(&format!("{id}:notice:day"), DAY_MS, NOTICE_PER_DAY, now)
        {
            return Ok(Err("too many new phone notices from this friend today"));
        }
        // Step 3.
        if n.recipient != self.own33()? {
            return Ok(Err("this notice is for someone else"));
        }
        // Step 4: the time window, the pairing time, and the epoch rule.
        if n.created.saturating_add(notice::WINDOW_MS) < now
            || n.created > now.saturating_add(notice::AHEAD_MS)
            || n.created < peer.paired_at
        {
            return Ok(Err("this notice is out of date"));
        }
        let digest = n.digest();
        let seen = self.backup.seen.get(id).map(|s| SeenEpoch {
            epoch: s.epoch,
            digest: s.digest.0.as_slice().try_into().unwrap_or([0; 32]),
        });
        let verdict = epoch::judge(n.epoch, &digest, seen.as_ref(), now / 1000);
        match verdict {
            Verdict::Zero | Verdict::Lower => {
                return Ok(Err("this notice is older than one already seen"));
            }
            Verdict::Repeat => {
                let ex = self.backup.exchanges.entry(id.to_owned()).or_default();
                let fx = ex.apply(Event::RepeatNotice { now });
                if fx.contains(&Effect::ResendReply)
                    && let Some(cached) = self.backup.replies.get(id).cloned()
                {
                    self.send_plain(id, &cached.0, KIND_REPLY, now)?;
                }
                return Ok(Ok(json!({"notice": "repeat", "contact": id})));
            }
            _ => {}
        }
        // Steps 5 and 6: the signature under the stored identity key, then the bundle.
        if n.verify(&peer.identity).is_err() {
            return Ok(Err("this notice is not signed by this friend"));
        }
        if n.checked_bundle(&peer.identity).is_err() {
            return Ok(Err("this notice's bundle is not valid"));
        }
        match verdict {
            Verdict::Conflict => {
                // Authenticated first, and only then recorded: nothing is applied.
                self.backup.conflicts.insert(
                    id.to_owned(),
                    Conflict {
                        epoch: n.epoch,
                        at: now,
                    },
                );
                return Ok(Ok(
                    json!({"notice": "conflict", "contact": id, "epoch": n.epoch}),
                ));
            }
            Verdict::Future => {
                let held = self.backup.held.entry(id.to_owned()).or_default();
                if !held.iter().any(|h| h.bytes.0 == raw) {
                    held.push(Held {
                        bytes: Bytes(raw.to_vec()),
                        received: now,
                    });
                    // At most two, the highest epochs kept.
                    held.sort_by_key(|h| {
                        std::cmp::Reverse(Notice::decode(&h.bytes.0).map(|n| n.epoch).unwrap_or(0))
                    });
                    held.truncate(HELD_MAX);
                }
                return Ok(Ok(json!({"notice": "held", "contact": id})));
            }
            _ => {}
        }
        self.accept_notice(id, peer, &n, now)?;
        Ok(Ok(
            json!({"notice": "accepted", "contact": id, "epoch": n.epoch}),
        ))
    }

    /// Everything a valid, newer notice does, in one transaction (the caller commits the state).
    fn accept_notice(&mut self, id: &str, peer: &Peer, n: &Notice, now: u64) -> Result<()> {
        let digest = n.digest();
        // The hint this phone gives the new phone for its messages (spec 9.2, kind 2).
        let reply_hint = random::<16>();
        let mine_smaller = self.own33()?.as_slice() < peer.identity.as_slice();
        let effects = self
            .backup
            .exchanges
            .entry(id.to_owned())
            .or_default()
            .apply(Event::Notice {
                digest,
                epoch: n.epoch,
                hint: n.hint,
                created: n.created,
                mine_smaller,
                now,
            });
        self.backup.seen.insert(
            id.to_owned(),
            SeenRecord {
                epoch: n.epoch,
                digest: Bytes(digest.to_vec()),
            },
        );
        self.backup.conflicts.remove(id);
        self.backup.held.remove(id);
        self.backup.tombstones.insert(
            id.to_owned(),
            Tombstone {
                epoch: n.epoch,
                at: now,
                notice: Bytes(n.encode()),
            },
        );
        for effect in effects {
            match effect {
                Effect::RetireOlderSessions => self.retire_sessions_keep_contact(id),
                Effect::DiscardEarlierExchange => {
                    self.retire_sessions_keep_contact(id);
                    self.backup.sessions.remove(id);
                    self.backup.replies.remove(id);
                }
                Effect::SendReply => {
                    let pair = self.crypto.identity.pair()?;
                    let reply = Reply::sign(&pair, n.epoch, digest, reply_hint, now);
                    let raw = reply.encode();
                    self.backup
                        .replies
                        .insert(id.to_owned(), Bytes(raw.clone()));
                    self.send_plain(id, &raw, KIND_REPLY, now)?;
                }
                Effect::OpenSession { tag } => {
                    // Recorded, not carried out: see the module header.
                    self.backup.sessions.insert(
                        id.to_owned(),
                        SessionRequest {
                            tag: Bytes(tag.to_vec()),
                            token: Bytes(n.token.to_vec()),
                            hint: Bytes(n.hint.to_vec()),
                            reply_hint: Bytes(reply_hint.to_vec()),
                            bundle: Bytes(n.bundle.clone()),
                            created: n.created,
                        },
                    );
                }
                _ => {}
            }
        }
        // A request is kept only for a notice whose session this phone is to open.
        let opens = self
            .backup
            .exchanges
            .get(id)
            .is_some_and(|e| e.phase == Phase::Bootstrapping);
        if !opens {
            self.backup.sessions.remove(id);
        }
        Ok(())
    }

    /// The retirement effects of section 9.4, and only those: the old session is removed (the
    /// pin and the contact stay), the contact's outgoing ciphertext is cancelled, affected history
    /// is marked unconfirmed and the old pairing control records go. Unlike `retire`, the friend is
    /// kept.
    fn retire_sessions_keep_contact(&mut self, id: &str) {
        self.crypto.sessions.0.remove(id);
        self.outbox
            .retain(|_, p| p.contact != id || p.kind == KIND_REPLY || p.kind == KIND_NOTICE);
        self.bootstraps
            .retain(|k, _| !k.starts_with(&format!("{id}:")));
        self.controls
            .retain(|k, _| !k.starts_with(&format!("{id}:")));
        self.retry_windows.remove(id);
        for m in &mut self.messages {
            if m.contact == id && m.mine && m.receipt_at.is_none() {
                m.status = "Session retired · unconfirmed".into();
            }
        }
        // The contact stays as it is (ready, with its pairing record): only what is shown changes.
        // Sending is refused while the friend is reconnecting (`encrypt` asks `reconnecting`).
        if let Some(c) = self.contacts.get_mut(id) {
            c.phase = "Waiting to reconnect".into();
        }
    }

    /// Kind 2, a restored phone checking a friend's reply (spec 9.2 and rows 4 to 4d).
    fn reply_in(
        &mut self,
        id: &str,
        peer: &Peer,
        raw: &[u8],
        now: u64,
    ) -> Result<std::result::Result<Value, &'static str>> {
        // At most 4 reply attempts per contact per day, charged before the signature check.
        if !self
            .backup
            .budget
            .charge(&format!("{id}:reply:day"), DAY_MS, REPLY_PER_DAY, now)
        {
            return Ok(Err("too many replies from this friend today"));
        }
        let Ok(reply) = Reply::decode(raw) else {
            return Ok(Err("not a reply"));
        };
        if reply.verify(&peer.identity).is_err() {
            return Ok(Err("this reply is not signed by this friend"));
        }
        let Some(ex) = self.backup.exchanges.get_mut(id) else {
            return Ok(Err("no outstanding notice"));
        };
        let Some(own) = ex.own_notice.clone() else {
            return Ok(Err("no outstanding notice"));
        };
        if reply.epoch != own.epoch
            || reply.digest != own.digest
            || reply.created < own.created
            || reply.created > own.created.saturating_add(LIFE_MS)
        {
            return Ok(Err("this reply is not for the notice outstanding"));
        }
        let effects = ex.apply(Event::Kind2 {
            digest: reply.digest,
            hint: reply.hint,
        });
        for effect in effects {
            match effect {
                Effect::InstallHint(h) => {
                    if let Some(r) = self.backup.restored.get_mut(id) {
                        r.hint = Some(Bytes(h.to_vec()));
                    }
                }
                Effect::StopNoticeRetries => self
                    .outbox
                    .retain(|_, p| !(p.contact == id && p.kind == KIND_NOTICE)),
                Effect::DeletePreviousBundleKeys => {
                    if let Some(old) = self.backup.previous.remove(id) {
                        self.drop_bundle(old.bundle_id);
                    }
                }
                _ => {}
            }
        }
        Ok(Ok(json!({"reply": "valid", "contact": id})))
    }

    /// Kind 3, the old phone checking a "superseded" message (spec 11.2, item 2).
    fn superseded_in(
        &mut self,
        id: &str,
        peer: &Peer,
        raw: &[u8],
        now: u64,
    ) -> Result<std::result::Result<Value, &'static str>> {
        if !self
            .backup
            .budget
            .charge(&format!("{id}:k3:day"), DAY_MS, SUPERSEDED_PER_DAY, now)
        {
            return Ok(Err("too many superseded messages from this friend today"));
        }
        let Ok(inner) = notice::unwrap_superseded(raw) else {
            return Ok(Err("not a superseded message"));
        };
        let Ok(n) = Notice::decode(inner) else {
            return Ok(Err("not a notice"));
        };
        let me = self.own33()?;
        // The recipient is the contact that wrapped it; the signature is this phone's own.
        if n.recipient != peer.identity {
            return Ok(Err("the notice names someone else"));
        }
        if n.verify(&me).is_err() {
            return Ok(Err("the notice is not signed by this identity"));
        }
        if n.checked_bundle(&me).is_err() {
            return Ok(Err("the notice's bundle is not valid"));
        }
        if n.created.saturating_add(notice::WINDOW_MS) < now
            || n.created > now.saturating_add(notice::AHEAD_MS)
        {
            return Ok(Err("the notice is out of date"));
        }
        if n.epoch <= self.backup.epoch {
            return Ok(Err("the notice is not newer than this phone"));
        }
        self.backup.moved = Some((n.epoch, now));
        Ok(Ok(json!({"moved": true, "epoch": n.epoch})))
    }

    /// A message from a contact that a live tombstone says is on a new phone: the one current
    /// session is tried, never a new one. A failure counts as obsolete traffic and may send one
    /// kind 3 (spec 11.2, item 1).
    pub(super) async fn receive_after_outer(
        &mut self,
        envelope: &Envelope,
        id: String,
        contact: Contact,
        cipher: &[u8],
        now: u64,
    ) -> Result<Value> {
        if !self.backup.tombstone_live(&id, now) {
            return self
                .receive_from(envelope, id, contact, cipher, true, now)
                .await;
        }
        // Charged before the work. Beyond the limit the message is dropped without inner work.
        if !self
            .backup
            .budget
            .charge(&format!("{id}:trial:hour"), HOUR_MS, TRIALS_PER_HOUR, now)
        {
            return Ok(json!({"dropped": "obsolete traffic from an old phone"}));
        }
        let before = self.clone();
        let budget = self.backup.budget.clone();
        // A bootstrap-type message would build a session: never from obsolete traffic.
        let result = if cipher.first() == Some(&3) {
            Err(anyhow::anyhow!("no session is made from this message"))
        } else {
            self.receive_from(envelope, id.clone(), contact, cipher, true, now)
                .await
        };
        match result {
            Ok(v) => Ok(v),
            Err(_) => {
                *self = before;
                self.backup.budget = budget;
                self.obsolete_traffic(&id, now)?;
                Ok(json!({"dropped": "obsolete traffic from an old phone"}))
            }
        }
    }

    fn obsolete_traffic(&mut self, id: &str, now: u64) -> Result<()> {
        if !self
            .backup
            .budget
            .charge(&format!("{id}:k3send:day"), DAY_MS, 1, now)
        {
            return Ok(());
        }
        let Some(t) = self.backup.tombstones.get(id).cloned() else {
            return Ok(());
        };
        let plain = notice::superseded(&t.notice.0).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        self.send_plain(id, &plain, KIND_SUPERSEDED, now)
    }

    // ----------------------------------------------------------------------------------------
    // Ticking

    /// Notice retries, deadlines, the fallback timer, held notices and clean-up.
    pub(super) async fn backup_tick(&mut self, now: u64) -> Result<Value> {
        let (mut sent, mut expired, mut held_applied) = (0, 0, 0);
        let ids: Vec<String> = self.backup.exchanges.keys().cloned().collect();
        for id in &ids {
            if self
                .backup
                .exchanges
                .get(id)
                .is_some_and(|e| e.notice_due(now))
            {
                self.send_notice(id, now)?;
                sent += 1;
            }
            let ex = self.backup.exchanges.get_mut(id).expect("listed above");
            let mut effects = ex.apply(Event::Deadline { now });
            effects.extend(ex.apply(Event::FallbackDue { now }));
            for effect in effects {
                match effect {
                    Effect::DeleteBundleKeys => {
                        if let Some(m) = self.backup.notices.get(id) {
                            let bundle = m.bundle_id;
                            self.drop_bundle(bundle);
                        }
                        self.outbox
                            .retain(|_, p| !(p.contact == *id && p.kind == KIND_NOTICE));
                        expired += 1;
                    }
                    Effect::DeletePreviousBundleKeys => {
                        if let Some(old) = self.backup.previous.remove(id) {
                            self.drop_bundle(old.bundle_id);
                        }
                    }
                    Effect::OpenSession { tag } => {
                        let reply_hint = self
                            .backup
                            .replies
                            .get(id)
                            .and_then(|r| Reply::decode(&r.0).ok())
                            .map(|r| r.hint)
                            .unwrap_or_default();
                        if let Some(n) = self
                            .backup
                            .tombstones
                            .get(id)
                            .and_then(|t| Notice::decode(&t.notice.0).ok())
                        {
                            self.backup.sessions.insert(
                                id.clone(),
                                SessionRequest {
                                    tag: Bytes(tag.to_vec()),
                                    token: Bytes(n.token.to_vec()),
                                    hint: Bytes(n.hint.to_vec()),
                                    reply_hint: Bytes(reply_hint.to_vec()),
                                    bundle: Bytes(n.bundle),
                                    created: n.created,
                                },
                            );
                        }
                    }
                    _ => {}
                }
            }
            // A notice's bundle keys are held for at most 30 days after `created`, whatever the state.
            if let Some(own) = self
                .backup
                .exchanges
                .get_mut(id)
                .and_then(|e| e.own_notice.as_mut())
                && own.keys_held
                && now >= own.created.saturating_add(LIFE_MS)
            {
                own.keys_held = false;
                if let Some(m) = self.backup.notices.get(id) {
                    let bundle = m.bundle_id;
                    self.drop_bundle(bundle);
                }
            }
        }
        // Held future notices: applied through the full checks once their epoch is in range.
        let held_ids: Vec<String> = self.backup.held.keys().cloned().collect();
        for id in held_ids {
            let items = self.backup.held.remove(&id).unwrap_or_default();
            let mut keep = vec![];
            for h in items {
                if now >= h.received.saturating_add(HELD_LIFE_MS) {
                    continue;
                }
                let Some(peer) = self.peer(&id) else {
                    continue;
                };
                let in_range = Notice::decode(&h.bytes.0)
                    .is_ok_and(|n| n.epoch <= (now / 1000).saturating_add(epoch::AHEAD_S));
                if !in_range {
                    keep.push(h);
                    continue;
                }
                if let Ok(Ok(v)) = self.notice_in(&id, &peer, &h.bytes.0, now, false)
                    && v["notice"] == "accepted"
                {
                    held_applied += 1;
                }
            }
            if !keep.is_empty() {
                self.backup.held.entry(id).or_default().extend(keep);
            }
        }
        self.backup
            .tombstones
            .retain(|_, t| now < t.at.saturating_add(TOMBSTONE_MS));
        self.backup.budget.prune(now);
        Ok(json!({"sent": sent, "expired": expired, "held_applied": held_applied}))
    }

    /// Re-pairing in person replaces the contact and clears the exchange (spec 8, row 19).
    pub(super) fn backup_scanned(&mut self, id: &str) {
        if let Some(ex) = self.backup.exchanges.get_mut(id) {
            let fx = ex.apply(Event::Scanned);
            debug_assert!(fx.contains(&Effect::ClearAll));
        }
        if let Some(m) = self.backup.notices.remove(id) {
            self.drop_bundle(m.bundle_id);
        }
        if let Some(m) = self.backup.previous.remove(id) {
            self.drop_bundle(m.bundle_id);
        }
        self.backup.restored.remove(id);
        self.backup.exchanges.remove(id);
        self.backup.seen.remove(id);
        self.backup.held.remove(id);
        self.backup.conflicts.remove(id);
        self.backup.sessions.remove(id);
        self.backup.replies.remove(id);
        self.backup.tombstones.remove(id);
        self.outbox
            .retain(|_, p| !(p.contact == id && matches!(p.kind, KIND_NOTICE | KIND_REPLY)));
    }

    /// SHA-256 of a backup body, for a read-back check by the host (spec 6.3): the body's digest
    /// is what "the intended content" is compared with.
    pub fn backup_digest(body: &[u8]) -> [u8; 32] {
        body::digest(body)
    }
}
