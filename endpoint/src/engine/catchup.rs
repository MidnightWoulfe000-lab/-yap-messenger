//! Catch-up and hand-over carriage over pairwise group sessions (group encryption §3.11, §3.6).
//!
//! What this carries: a member opens a libsignal session to another member's catch-up bundle
//! (the purpose-1 `YGK1` in that member's signed join request), sends `YGC1` kind 1 under the
//! other's fallback inbox key; the other replies with `YGC1` kind 2; each then sends its own
//! `YGH1` hand-over over the session, only after the other side's reply (owner decision, 29
//! November 2026: "a group key hand-over is sent only after the receiver's first reply").
//!
//! Rules kept from the gate 2 experiments, with their tests re-run here: a used set-up base key is
//! recorded durably and a repeat is refused; at most 256 catch-up set-ups per member; the charge
//! (4 set-up attempts a day per member, 64 an hour in all) is taken before libsignal runs and is
//! never refunded; a saved catch-up record answers an exact repeat from the record, at most
//! once an hour; the member with the smaller identity key wins when both sides open a session at
//! once; step 2 is resent at most hourly for 7 days.
//!
//! Not built here: piece acknowledgements (`YGA1`), the `YGR1` resynchronisation, the "chosen
//! session" rule, and the sender-key "recovery" hand-over kinds.
use super::group_keys::{MAX_FUTURE_MS, MAX_HEADS, hex_to_32};
use super::groups::StoredBundle;
use super::*;
use crate::pieces::{self, InboxKeys, Ygc1, Ygr1Reply};
use crate::store::{Records, Sessions};
use crate::ygk1::{Route, Ygk1};
use async_trait::async_trait;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use yap_core::outer;
use yap_groups::{Body, Log, MemberKey};

const YGH1: &[u8; 4] = b"YGH1";
const YGH2: &[u8; 4] = b"YGH2";
/// Most hand-overs held for a log that has not arrived, and how long (the parent-wait bound).
const HELD_HANDOVERS_MAX: usize = 64;
const HELD_HANDOVER_MS: u64 = 30 * DAY_MS;
/// Most catch-up set-ups kept per member (the replay list's cap).
const CATCHUP_REPLAYS_MAX: usize = 256;
const SETUP_PER_MEMBER_PER_DAY: u32 = 4;
const SETUP_PER_HOUR: u32 = 64;
const ANSWERS_PER_MEMBER_PER_HOUR: u32 = 1;
const ANSWERS_PER_HOUR: u32 = 10;
const DAY_MS: u64 = 86_400_000;
const HOUR_MS: u64 = 3_600_000;
const RECORD_KEEP_MS: u64 = 7 * DAY_MS;
const RESEND_MS: u64 = HOUR_MS;

/// A step 2 piece kept so a restart carries on the same retry.
#[derive(Clone, Serialize, Deserialize)]
pub struct Requested {
    /// The exact libsignal set-up ciphertext (type byte first).
    setup: Bytes,
    first: u64,
    last_sent: u64,
    retries: u32,
}

/// The saved catch-up record: what S sent back when it accepted R's set-up.
#[derive(Clone, Serialize, Deserialize)]
pub struct Served {
    digest: Bytes,
    reply: Bytes,
    deadline: u64,
    last_resent: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Pieces {
    /// Pairwise sessions, keyed "group:member".
    sessions: Sessions,
    /// My own inbox keys per group (the fallback is `GroupStore.inboxes`).
    mine: BTreeMap<String, InboxKeys>,
    /// What I know of another member's inbox keys, keyed "group:member".
    pub(super) theirs: BTreeMap<String, InboxKeys>,
    /// Used set-up base keys: (bundle id, member hex, base key).
    used: BTreeSet<(u32, String, Vec<u8>)>,
    /// Sessions I opened and have not yet seen a reply on, keyed "group:member".
    requested: BTreeMap<String, Requested>,
    /// Sessions I accepted: I owe a hand-over after the other side's first reply.
    owed: BTreeSet<String>,
    served: BTreeMap<String, Served>,
    /// Hand-overs that arrived before the log made their sender a member: (group, member, bytes, when).
    #[serde(default)]
    pub(super) held_handovers: Vec<(String, String, Bytes, u64)>,
    /// The log heads each peer sent in its `YGC1`, keyed "group:member".
    pub(super) peer_heads: BTreeMap<String, Vec<Bytes>>,
    /// The generation of my own key last handed to a member, keyed "group:member".
    pub(super) handed: BTreeMap<String, u32>,
    /// Sessions on which the other side has answered (a reply, a hand-over or log from them was
    /// opened): only then does my hand-over go ("sent only after the receiver's first reply").
    pub(super) confirmed: BTreeSet<String>,
    /// Sessions that came from a pairing (a join), keyed "group:member": the sponsor welcomes them.
    pub(super) pairing: BTreeSet<String>,
    /// Events this phone authored and has sent to the group, by hash (hex).
    pub(super) announced: BTreeSet<String>,
    /// Members this phone has welcomed as their sponsor: "group:member:joined_at hex".
    pub(super) welcomed: BTreeSet<String>,
    /// Removal proposals (hex) whose key change this phone has already made.
    pub(super) handled: BTreeSet<String>,
    /// Evidence pieces held until their bundle can be judged together: (group, event bytes, when).
    pub(super) held: Vec<(String, Bytes, u64)>,
    /// Rate windows: key -> (window start, count).
    rate: BTreeMap<String, (u64, u32)>,
}

impl Pieces {
    /// Forgets a catch-up this phone opened toward a member's earlier phone, which can no longer
    /// answer it: the member's return replaced the bundle it was opened to. Only the pending
    /// request goes; a session the member opened to this phone is never touched here.
    pub(super) fn drop_request(&mut self, slot: &str) {
        self.requested.remove(slot);
    }

    /// Whether any catch-up for `group` is still waiting for its reply.
    pub(super) fn has_request_for_group(&self, group: &str) -> bool {
        let prefix = format!("{group}:");
        self.requested.keys().any(|k| k.starts_with(&prefix))
    }

    /// The rate counters (set-up allowances, answer limits): kept when a refusal rolls back.
    pub(super) fn charges(&self) -> BTreeMap<String, (u64, u32)> {
        self.rate.clone()
    }

    pub(super) fn set_charges(&mut self, rate: BTreeMap<String, (u64, u32)>) {
        self.rate = rate;
    }

    /// What a rejoin starts again: handed-over generations, my inbox keys, welcome records.
    /// Everything this phone holds for `group` in the pieces store (a local leave).
    pub(super) fn forget_group_all(&mut self, group: &str) {
        self.forget_group(group);
        let prefix = format!("{group}:");
        self.sessions
            .0
            .retain(|k, _| !k.starts_with(&format!("g:{prefix}")));
        self.theirs.retain(|k, _| !k.starts_with(&prefix));
        self.requested.retain(|k, _| !k.starts_with(&prefix));
        self.served.retain(|k, _| !k.starts_with(&prefix));
        self.pairing.retain(|k| !k.starts_with(&prefix));
        self.confirmed.retain(|k| !k.starts_with(&prefix));
        self.peer_heads.retain(|k, _| !k.starts_with(&prefix));
        self.held.retain(|(g, ..)| g != group);
        self.handled.clear();
    }

    pub(super) fn forget_group(&mut self, group: &str) {
        let prefix = format!("{group}:");
        self.handed.retain(|k, _| !k.starts_with(&prefix));
        self.owed.retain(|k| !k.starts_with(&prefix));
        self.welcomed.retain(|k| !k.starts_with(&prefix));
        self.mine.remove(group);
    }
}

fn session_name(group: &str, member: &str) -> String {
    format!("{group}:{member}")
}

pub(super) fn address_of(group: &str, member: &str) -> ProtocolAddress {
    crate::pairing::address(&format!("g:{}", session_name(group, member)))
}

/// libsignal's identity key bytes for a member key (Curve25519 type byte, then the 32 bytes).
fn identity_of(member: &[u8; 32]) -> Result<IdentityKey> {
    let mut v = vec![0x05];
    v.extend_from_slice(member);
    Ok(IdentityKey::decode(&v)?)
}

/// The Kyber store for group bundles: pre-keys are never deleted when used (catch-up keys are
/// last-resort keys), and a set-up base key is recorded and a repeat refused.
struct GroupKyber<'a> {
    records: BTreeMap<u32, Bytes>,
    member: String,
    used: &'a mut BTreeSet<(u32, String, Vec<u8>)>,
    catchup: BTreeSet<u32>,
}

#[async_trait(?Send)]
impl KyberPreKeyStore for GroupKyber<'_> {
    async fn get_kyber_pre_key(
        &self,
        id: KyberPreKeyId,
    ) -> std::result::Result<KyberPreKeyRecord, SignalProtocolError> {
        KyberPreKeyRecord::deserialize(
            &self
                .records
                .get(&u32::from(id))
                .ok_or(SignalProtocolError::InvalidKyberPreKeyId)?
                .0,
        )
    }
    async fn save_kyber_pre_key(
        &mut self,
        id: KyberPreKeyId,
        record: &KyberPreKeyRecord,
    ) -> std::result::Result<(), SignalProtocolError> {
        self.records.insert(id.into(), Bytes(record.serialize()?));
        Ok(())
    }
    async fn mark_kyber_pre_key_used(
        &mut self,
        id: KyberPreKeyId,
        _: SignedPreKeyId,
        base_key: &PublicKey,
    ) -> std::result::Result<(), SignalProtocolError> {
        let bundle = u32::from(id);
        let row = (bundle, self.member.clone(), base_key.serialize().to_vec());
        if self.used.contains(&row) {
            return Err(SignalProtocolError::InvalidState(
                "mark_kyber_pre_key_used",
                "reused base key".into(),
            ));
        }
        if self.catchup.contains(&bundle)
            && self
                .used
                .iter()
                .filter(|(b, m, _)| self.catchup.contains(b) && *m == self.member)
                .count()
                >= CATCHUP_REPLAYS_MAX
        {
            return Err(SignalProtocolError::InvalidState(
                "mark_kyber_pre_key_used",
                "catch-up replay list is full for this member".into(),
            ));
        }
        self.used.insert(row);
        Ok(())
    }
}

/// A label match: group, claimed sender, the inbox key that matched and its hour.
type PieceMatch = (String, MemberKey, [u8; 32], u64);

/// What a decrypted piece was.
enum Body3 {
    Ygc1(Ygc1),
    Handover(Vec<u8>),
    Log(Ygr1Reply),
}

impl State {
    /// One line of the group trace (host tag `YapGroup`): short hashes and counts only, never
    /// keys, names, text or full IDs.
    pub(in crate::engine) fn gt(&self, line: String) {
        if let Ok(me) = self.local_id() {
            super::pair_ops::trace(&me, format!("group: {line}"));
        }
    }

    fn gid_of(group: &str) -> Result<[u8; 16]> {
        bytes::decode(group, 16)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("group id"))
    }

    fn charge(&mut self, key: &str, window_ms: u64, limit: u32, now: u64) -> bool {
        let slot = self
            .groups
            .pieces
            .rate
            .entry(key.to_owned())
            .or_insert((now, 0));
        if now >= slot.0.saturating_add(window_ms) {
            *slot = (now, 0);
        }
        if slot.1 >= limit {
            return false;
        }
        slot.1 += 1;
        true
    }

    /// The catch-up bundle and fallback inbox key `member` signed into the log when they joined
    /// (the request their admitting proposal carried, or their founder entry).
    pub(super) fn member_join_data(log: &Log, member: &MemberKey) -> Option<(Vec<u8>, [u8; 32])> {
        let state = log.state().ok()?;
        Self::join_data_in(log, &state, member, true)
    }

    /// As [`member_join_data`], in a given resolved `state` (the state at the saved heads, for the
    /// backup writer). With `use_returns` false it gives what the **admission** itself gave, never
    /// a return's: the oldest of a member's fallback keys in their current term.
    pub(super) fn join_data_in(
        log: &Log,
        state: &yap_groups::GroupState,
        member: &MemberKey,
        use_returns: bool,
    ) -> Option<(Vec<u8>, [u8; 32])> {
        // A member who has returned (specification 10.2) replaced their address material: the
        // bundle and fallback inbox key of their effective return, never an earlier term's.
        if use_returns && let Some((_, r)) = state.effective_return(member) {
            return Some((r.catch_up_bundle.clone(), r.fallback_inbox_key));
        }
        let m = state.members.get(member)?;
        let admitted = log.get(&m.joined_at)?;
        match &admitted.body {
            // A normal group's admin adds a member directly: the request is in the event itself.
            Body::AdminAdd { request } if request.candidate == *member => {
                Some((request.catch_up_bundle.clone(), request.fallback_inbox_key))
            }
            Body::Admit { proposal, .. } => match &log.get(proposal)?.body {
                Body::Propose { request } => {
                    Some((request.catch_up_bundle.clone(), request.fallback_inbox_key))
                }
                _ => None,
            },
            Body::Genesis {
                second,
                author_bundle,
                author_fallback,
                ..
            } => {
                if second.candidate == *member {
                    Some((second.catch_up_bundle.clone(), second.fallback_inbox_key))
                } else if admitted.author == *member {
                    Some((author_bundle.clone(), *author_fallback))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// My own current monthly bundle (purpose 2), made on first use.
    fn own_monthly_bundle(&mut self, group: &str, now: u64) -> Result<Vec<u8>> {
        if let Some((_, b)) = self
            .groups
            .bundles
            .iter()
            .find(|(_, b)| b.group == group && b.purpose == 2)
        {
            return Ok(b.public.0.clone());
        }
        let pair = self.crypto.identity.pair()?;
        let bundle_id = self.groups.next_bundle.max(1);
        self.groups.next_bundle = bundle_id + 1;
        let (bundle, signed, kyber) = Ygk1::create(
            &pair,
            2,
            bundle_id,
            self.crypto.identity.registration(),
            now,
        )
        .map_err(|e| anyhow::anyhow!("bundle: {e:?}"))?;
        let public = bundle.encode();
        self.groups.bundles.insert(
            bundle_id,
            StoredBundle {
                group: group.to_owned(),
                purpose: 2,
                signed: Bytes(signed.serialize()?),
                kyber: Bytes(kyber.serialize()?),
                created: now,
                public: Bytes(public.clone()),
            },
        );
        Ok(public)
    }

    /// Wraps a libsignal ciphertext (type byte first) for `member` and queues it as a class 1
    /// envelope to the piece label. Catch-up pieces go to the fallback inbox; others to the
    /// newest current inbox the sender knows.
    fn queue_piece(
        &mut self,
        group: &str,
        member: &MemberKey,
        ciphertext: &[u8],
        fallback_only: bool,
        now: u64,
    ) -> Result<()> {
        let gid = Self::gid_of(group)?;
        let me = self.me()?;
        let slot = session_name(group, &bytes::hex(&member.0));
        // Until the other side's first message after my answer has arrived (the slot is `owed`),
        // nothing I queue to them may go to a current inbox: they may be a restored phone that
        // cannot know one. Every path that can queue before they have applied my side of things
        // (the answer, its replay and retry, a log piece, a hand-over) is covered here, in the one
        // place all of them pass through (specification 10.3.1, v1.6, check B4).
        let fallback_only = fallback_only
            || (self.groups.pieces.owed.contains(&slot)
                && !self.groups.keys.answer_to_current_only);
        let inbox = {
            let log = self.groups.log(group)?;
            // A group being rejoined after a restore has no log yet: its rendezvous members'
            // fallback inbox keys come from the backup's rejoin record, and those win over
            // anything a partial log says until the group is rejoined.
            let saved = self
                .backup
                .returning_record(group)
                .and_then(|r| {
                    r.rendezvous_members()
                        .into_iter()
                        .find(|(m, ..)| *m == member.0)
                })
                .map(|(_, _, inbox)| inbox);
            let fallback = match saved {
                Some(inbox) => inbox,
                None => Self::member_join_data(&log, member)
                    .map(|(_, f)| f)
                    .ok_or_else(|| anyhow::anyhow!("no join data for that member"))?,
            };
            match self.groups.pieces.theirs.get(&slot) {
                Some(k) if !fallback_only => *k.ordinary(),
                _ => fallback,
            }
        };
        let hour = outer::hour_of(now);
        let mut nonce = [0u8; outer::NONCE_BYTES];
        rand::Rng::fill(&mut OsRng.unwrap_err(), &mut nonce);
        let (label, wrapped) =
            pieces::wrap_piece(&inbox, &gid, &me.0, &member.0, hour, &nonce, ciphertext);
        let header = Header {
            class: 1,
            copies: 96,
            id: pairing::random_token(),
            destination: label,
            sender_hint: pairing::random_token(),
            created_ms: now,
            expires_ms: now
                .checked_add(MAX_LIFETIME_MS)
                .ok_or_else(|| anyhow::anyhow!("clock overflow"))?,
            hops: 8,
        };
        let envelope = Envelope::new(header, wrapped)
            .map_err(|_| anyhow::anyhow!("piece exceeds the envelope bound"))?;
        self.gt(format!(
            "piece queued to member {} in group {}: label {}, {} bytes, inbox {}",
            super::pair_ops::h4(&member.0),
            super::pair_ops::h4(&gid),
            super::pair_ops::h4(&label),
            envelope.ciphertext().len(),
            if fallback_only {
                "fallback (catch-up)"
            } else {
                "newest known"
            }
        ));
        self.queue(group, envelope, 1, now)
    }

    /// Step 2: open a provisional session to `member`'s catch-up bundle and send my current
    /// signed bundle and log heads.
    pub(in crate::engine) async fn group_catchup_open(
        &mut self,
        group: &str,
        member_hex: &str,
        now: u64,
    ) -> Result<Value> {
        let member = MemberKey(hex_to_32(member_hex)?);
        let me = self.me()?;
        ensure!(member != me, "not with myself");
        ensure!(
            self.active_member_of(group, &me)? && self.active_member_of(group, &member)?,
            "both must be active members"
        );
        let slot = session_name(group, member_hex);
        ensure!(
            !self.groups.pieces.requested.contains_key(&slot),
            "a catch-up is already waiting for its reply"
        );
        let log = self.groups.log(group)?;
        let (bundle_bytes, _) = Self::member_join_data(&log, &member)
            .ok_or_else(|| anyhow::anyhow!("no catch-up bundle in the log for that member"))?;
        let bundle = Ygk1::decode_on(&bundle_bytes, Route::JoinRequest)
            .map_err(|e| anyhow::anyhow!("catch-up bundle: {e:?}"))?;
        ensure!(
            bundle.identity[1..] == member.0,
            "bundle is not that member's"
        );
        let mut heads = log.heads();
        heads.truncate(MAX_HEADS);
        self.catchup_session(group, &member, &bundle, heads, now)
            .await
    }

    /// Opens a provisional session to `bundle` (a member's catch-up bundle) and queues my first
    /// payload, exactly `YGC1` kind 1: my current signed bundle and my log heads.
    async fn catchup_session(
        &mut self,
        group: &str,
        member: &MemberKey,
        bundle: &Ygk1,
        heads: Vec<[u8; 32]>,
        now: u64,
    ) -> Result<Value> {
        let member_hex = bytes::hex(&member.0);
        let slot = session_name(group, &member_hex);
        let head_count = heads.len();
        let setup = Ygc1 {
            kind: 1,
            bundle: self.own_monthly_bundle(group, now)?,
            heads,
        }
        .encode()?;
        let address = address_of(group, &member_hex);
        self.crypto
            .identity
            .pin(&address, &identity_of(&member.0)?)?;
        let remote = PreKeyBundle::new(
            bundle.registration_id,
            DeviceId::new(1)?,
            None,
            bundle.spk_id.into(),
            PublicKey::deserialize(&bundle.spk)?,
            bundle.spk_sig.to_vec(),
            bundle.kyber_id.into(),
            kem::PublicKey::deserialize(&bundle.kyber)?,
            bundle.kyber_sig.to_vec(),
            IdentityKey::decode(&bundle.identity)?,
        )?;
        let local = pairing::address(&self.local_id()?);
        let mut sessions = self.groups.pieces.sessions.clone();
        let mut identity = self.crypto.identity.clone();
        let mut rng = OsRng.unwrap_err();
        process_prekey_bundle(
            &address,
            &local,
            &mut sessions,
            &mut identity,
            &remote,
            UNIX_EPOCH + Duration::from_millis(now),
            &mut rng,
        )
        .await?;
        let message = message_encrypt(
            &setup,
            &address,
            &local,
            &mut sessions,
            &mut identity,
            UNIX_EPOCH + Duration::from_millis(now),
            &mut rng,
        )
        .await?;
        let mut cipher = vec![message.message_type() as u8];
        cipher.extend_from_slice(message.serialize());
        self.gt(format!(
            "catch-up open: YGC1 kind 1 to member {} (their catch-up bundle id {}, my heads {})",
            super::pair_ops::h4(&member.0),
            bundle.bundle_id,
            head_count
        ));
        self.queue_piece(group, member, &cipher, true, now)?;
        self.groups.pieces.sessions = sessions;
        self.crypto.identity = identity;
        self.groups.pieces.requested.insert(
            slot,
            Requested {
                setup: Bytes(cipher),
                first: now,
                last_sent: now,
                retries: 0,
            },
        );
        Ok(json!({"opened": true}))
    }

    /// Whether `who` is a rendezvous member saved for a group this phone is rejoining.
    pub(super) fn is_returning_rendezvous(&self, group: &str, who: &MemberKey) -> bool {
        self.backup
            .returning_record(group)
            .is_some_and(|r| r.rendezvous_members().iter().any(|(m, ..)| *m == who.0))
    }

    /// Step 2 of a rejoin (specification 10.3): a fresh session to one rendezvous member's saved
    /// catch-up bundle, and a catch-up piece to that member's saved fallback inbox that holds
    /// **exactly the permitted first payload and nothing more**: this phone's current bundle and
    /// its log heads. A phone that has just been restored has no log, so it has no heads to
    /// offer, and says so; the answering member then sends the whole log.
    pub(in crate::engine) async fn group_return_open(
        &mut self,
        group: &str,
        member: &MemberKey,
        bundle_bytes: &[u8],
        now: u64,
    ) -> Result<Value> {
        ensure!(*member != self.me()?, "not with myself");
        ensure!(
            !self
                .groups
                .pieces
                .requested
                .contains_key(&session_name(group, &bytes::hex(&member.0))),
            "a catch-up is already waiting for its reply"
        );
        let bundle = Ygk1::decode_on(bundle_bytes, Route::JoinRequest)
            .map_err(|e| anyhow::anyhow!("catch-up bundle: {e:?}"))?;
        ensure!(
            bundle.identity[1..] == member.0,
            "bundle is not that member's"
        );
        self.catchup_session(group, member, &bundle, Vec::new(), now)
            .await
    }

    /// Resends step 2 at most once an hour until a reply arrives or 7 days pass.
    pub(in crate::engine) fn group_catchup_tick(&mut self, now: u64) -> Result<Value> {
        let due: Vec<String> = self
            .groups
            .pieces
            .requested
            .iter()
            .filter(|(_, r)| now >= r.first.saturating_add(RECORD_KEEP_MS))
            .map(|(k, _)| k.clone())
            .collect();
        let mut gave_up = Vec::new();
        for k in due {
            self.groups.pieces.requested.remove(&k);
            gave_up.push(k);
        }
        let again: Vec<(String, Vec<u8>)> = self
            .groups
            .pieces
            .requested
            .iter()
            .filter(|(_, r)| now >= r.last_sent.saturating_add(RESEND_MS))
            .map(|(k, r)| (k.clone(), r.setup.0.clone()))
            .collect();
        let mut resent = 0;
        for (k, cipher) in again {
            let Some((group, member)) = k.split_once(':') else {
                continue;
            };
            let member = MemberKey(hex_to_32(member)?);
            self.queue_piece(group, &member, &cipher, true, now)?;
            if let Some(r) = self.groups.pieces.requested.get_mut(&k) {
                r.last_sent = now;
                r.retries += 1;
            }
            resent += 1;
        }
        Ok(json!({"resent": resent, "gave_up": gave_up}))
    }

    /// Finds the pieces for me: the labels I can compute over my groups, active members, the hour
    /// window and my inbox keys.
    pub(super) fn piece_matches(&self, label: &[u8; 16], now: u64) -> Result<Vec<PieceMatch>> {
        let me = self.me()?;
        let hour = outer::hour_of(now);
        let mut found = Vec::new();
        let mut names: Vec<String> = self.groups.groups.keys().cloned().collect();
        names.extend(
            self.groups
                .waiting
                .keys()
                .filter(|g| !self.groups.groups.contains_key(*g))
                .cloned(),
        );
        for g in self.backup.returning_ids() {
            if !names.contains(&g) {
                names.push(g);
            }
        }
        for group in names.iter() {
            let mut keys = Vec::new();
            if let Some(f) = self.groups.inboxes.get(group)
                && let Ok(k) = <[u8; 32]>::try_from(f.0.as_slice())
            {
                keys.push(k);
            }
            if let Some(m) = self.groups.pieces.mine.get(group) {
                keys.extend(m.candidates());
            }
            // The key the backup saved is the group's old fallback inbox while it is `returning`:
            // the members that have not heard of the return still address their answers to it.
            let saved: Option<[u8; 32]> = self
                .backup
                .returning_record(group)
                .filter(|_| !self.groups.keys.no_saved_key)
                .and_then(|r| <[u8; 32]>::try_from(r.own_fallback.0.as_slice()).ok());
            if keys.is_empty() && saved.is_none() {
                continue;
            }
            // With no log yet, a joiner can only expect pieces from its sponsor, and a phone
            // rejoining after a restore only from the rendezvous members its backup named. Once
            // the full log has come: every active member, and for each old key of this phone the
            // members still outstanding for it (specification 10.3.1 and 10.3.4).
            let returning: Option<Vec<MemberKey>> = self.backup.returning_record(group).map(|r| {
                r.rendezvous_members()
                    .into_iter()
                    .map(|(m, ..)| MemberKey(m))
                    .collect()
            });
            let mut old: Vec<super::old_keys::OldKey> = Vec::new();
            let members: Vec<MemberKey> = match returning {
                Some(m) => m,
                None if self.groups.groups.contains_key(group) => {
                    let log = self.groups.log(group)?;
                    let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
                    old = self.old_key_table(group, &log, &state, now);
                    state.active_members()
                }
                None => self
                    .groups
                    .waiting
                    .get(group)
                    .and_then(|w| w.sponsor.as_ref())
                    .and_then(|s| <[u8; 32]>::try_from(s.0.as_slice()).ok())
                    .map(|k| vec![MemberKey(k)])
                    .unwrap_or_default(),
            };
            for member in members {
                if member == me {
                    continue;
                }
                let mut member_keys = keys.clone();
                member_keys.extend(saved);
                member_keys.extend(
                    old.iter()
                        .filter(|o| o.outstanding.contains(&member))
                        .map(|o| o.key),
                );
                for h in hour.saturating_sub(pieces::HOURS_BEFORE)..=hour + pieces::HOURS_AFTER {
                    for key in &member_keys {
                        if &pieces::piece_label(key, &member.0, h) == label {
                            found.push((group.clone(), member, *key, h));
                        }
                    }
                }
            }
        }
        Ok(found)
    }

    /// A class 1 envelope that is not for my contact route: maybe a group piece.
    pub(in crate::engine) async fn group_piece_receive(
        &mut self,
        envelope: &Envelope,
        now: u64,
    ) -> Result<Value> {
        let header = envelope.header();
        ensure!(
            header.expires_ms > now && header.created_ms <= now.saturating_add(MAX_FUTURE_MS),
            "envelope expired or future-dated"
        );
        // Too old at exactly creation + 32 days (owner-approved, 29 November 2026).
        ensure!(
            now < header.created_ms.saturating_add(32 * DAY_MS),
            "piece is too old"
        );
        let found = self.piece_matches(&header.destination, now)?;
        self.gt(format!(
            "piece received: label {}, {} bytes, {} label match(es)",
            super::pair_ops::h4(&header.destination),
            envelope.ciphertext().len(),
            found.len()
        ));
        ensure!(
            !found.is_empty() && found.len() <= 4,
            "no matching piece label"
        );
        let me = self.me()?;
        for (group, sender, key, hour) in found {
            let gid = Self::gid_of(&group)?;
            // Step 1: the outer layer opens (proves knowledge of the inbox key).
            let Some(inner) = pieces::open_piece(
                &key,
                &gid,
                &sender.0,
                &me.0,
                &header.destination,
                hour,
                envelope.ciphertext(),
            ) else {
                self.gt(format!(
                    "piece: inbox key for member {} did not open the outer layer",
                    super::pair_ops::h4(&sender.0)
                ));
                continue;
            };
            // Step 2: the cheap check, the sender is an active member. A joiner who has no log
            // yet accepts only the sponsor it just paired with.
            if !self.is_returning_rendezvous(&group, &sender)
                && !self.active_member_of(&group, &sender)?
                && !self.is_sponsor_of_waiting(&group, &sender)
            {
                self.gt(format!(
                    "piece: sender {} is not an active member of group {} (and not the sponsor of a waiting entry)",
                    super::pair_ops::h4(&sender.0),
                    super::pair_ops::h4(&gid)
                ));
                continue;
            }
            return self.handle_piece(&group, &sender, &inner, now).await;
        }
        self.gt(
            "piece: no candidate inbox key opened it, or the sender is not an active member".into(),
        );
        bail!("no piece opened")
    }

    async fn handle_piece(
        &mut self,
        group: &str,
        sender: &MemberKey,
        cipher: &[u8],
        now: u64,
    ) -> Result<Value> {
        let member_hex = bytes::hex(&sender.0);
        let slot = session_name(group, &member_hex);
        let digest: [u8; 32] = Sha256::digest(cipher).into();
        // Step 3: a saved catch-up record answers an exact repeat first, before any allowance,
        // replay list or libsignal, and at most once an hour.
        if let Some(saved) = self.groups.pieces.served.get(&slot).cloned() {
            if now >= saved.deadline {
                self.groups.pieces.served.remove(&slot);
            } else if saved.digest.0 == digest {
                if now >= saved.last_resent.saturating_add(HOUR_MS) {
                    // An exact repeat of a first payload is answered to the fallback inbox too.
                    self.queue_piece(
                        group,
                        sender,
                        &saved.reply.0,
                        !self.groups.keys.answer_to_current_only,
                        now,
                    )?;
                    if let Some(s) = self.groups.pieces.served.get_mut(&slot) {
                        s.last_resent = now;
                    }
                    self.gt(format!(
                        "catch-up repeat from {}: saved reply sent again",
                        super::pair_ops::h4(&sender.0)
                    ));
                    return Ok(json!({"resent_saved_reply": true}));
                }
                return Ok(json!({"duplicate": true}));
            }
        }
        let first = *cipher
            .first()
            .ok_or_else(|| anyhow::anyhow!("empty piece"))?;
        let is_setup = first == 3;
        // While the group is `returning` only a saved rendezvous member, on a session this phone
        // opened to them, may be heard (specification 10.3.4, v1.6): no pre-key set-up, which would
        // be a session the phone did not open, and nothing from anyone else. What is read from
        // such a session is limited again after decryption. Refused before any charge or work.
        if self.backup.is_returning(group) {
            ensure!(
                !is_setup,
                "a set-up is not accepted while the group is returning"
            );
            ensure!(
                self.is_returning_rendezvous(group, sender)
                    && self
                        .backup
                        .returning_record(group)
                        .is_some_and(|r| r.opened.contains(&member_hex)),
                "only a session this phone opened to a saved rendezvous member is heard"
            );
        }
        // Steps 4 and 5: the charge is taken before libsignal runs and is never refunded.
        if is_setup {
            ensure!(
                self.charge(
                    &format!("setup:{member_hex}"),
                    DAY_MS,
                    SETUP_PER_MEMBER_PER_DAY,
                    now
                ),
                "set-up allowance used up"
            );
            ensure!(
                self.charge("setup:all", HOUR_MS, SETUP_PER_HOUR, now),
                "phone-wide set-up limit reached"
            );
        }
        // Both sides opened a session at once: the smaller identity key wins.
        let provisional = self.groups.pieces.requested.contains_key(&slot);
        let me = self.me()?;
        if is_setup && provisional && me.0 < sender.0 {
            // My own provisional session wins; commit nothing from the incoming one.
            self.gt(format!(
                "catch-up from {}: both opened; the smaller identity (this phone) keeps its own session",
                super::pair_ops::h4(&sender.0)
            ));
            return Ok(json!({"kept_own_session": true}));
        }
        let message = if first == 3 {
            CiphertextMessage::PreKeySignalMessage(PreKeySignalMessage::try_from(&cipher[1..])?)
        } else {
            CiphertextMessage::SignalMessage(SignalMessage::try_from(&cipher[1..])?)
        };
        let address = address_of(group, &member_hex);
        self.crypto
            .identity
            .pin(&address, &identity_of(&sender.0)?)?;
        // Decrypt on copies so a refusal changes nothing (the charge above stays).
        let mut sessions = self.groups.pieces.sessions.clone();
        let mut identity = self.crypto.identity.clone();
        let mut used = self.groups.pieces.used.clone();
        let mut signed = Records::default();
        let mut kyber = BTreeMap::new();
        let mut catchup = BTreeSet::new();
        for (id, b) in &self.groups.bundles {
            if b.group != group {
                continue;
            }
            signed.0.insert(*id, b.signed.clone());
            kyber.insert(*id, b.kyber.clone());
            if b.purpose == 1 {
                catchup.insert(*id);
            }
        }
        let mut store = GroupKyber {
            records: kyber,
            member: member_hex.clone(),
            used: &mut used,
            catchup,
        };
        let local = pairing::address(&self.local_id()?);
        let decrypted = message_decrypt(
            &message,
            &address,
            &local,
            &mut sessions,
            &mut identity,
            &mut Records::default(),
            &signed,
            &mut store,
            &mut OsRng.unwrap_err(),
        )
        .await;
        let plain = match decrypted {
            Ok(plain) => plain,
            Err(e) => {
                // Group encryption 3.11 step 1: a set-up that cannot be authenticated, from an
                // active member whose piece did open under an inbox key I hold, is only a hint that
                // the member may need catching up. Nothing from it is kept. I open a catch-up to
                // their bundle, as for any member whose sessions are gone, under the set-up
                // allowance already charged above.
                if is_setup
                    && !self.backup.is_returning(group)
                    && !self.groups.keys.suppress_hint
                    && *sender != me
                    && self.active_member_of(group, sender)?
                {
                    return self.unreadable_setup_is_a_hint(group, sender, now).await;
                }
                return Err(e.into());
            }
        };
        self.gt(format!(
            "piece decrypted from {} in group {}: {} bytes, session type {}",
            super::pair_ops::h4(&sender.0),
            super::pair_ops::h4(&Self::gid_of(group).unwrap_or([0; 16])),
            plain.len(),
            first
        ));
        self.groups.pieces.sessions = sessions;
        self.crypto.identity = identity;
        self.groups.pieces.used = used;
        let body = if plain.starts_with(b"YGC1") {
            Body3::Ygc1(Ygc1::decode(&plain)?)
        } else if plain.starts_with(b"YGR1") {
            Body3::Log(Ygr1Reply::decode(&plain)?)
        } else if plain.starts_with(YGH1) || plain.starts_with(YGH2) {
            Body3::Handover(plain)
        } else if plain.starts_with(b"YGF1") {
            // A friend request, accept or contact bootstrap between the two of us.
            ensure!(
                !self.backup.is_returning(group),
                "not read while the group is returning"
            );
            self.groups.pieces.confirmed.insert(slot.clone());
            return self.friend_piece(group, sender, &plain, now).await;
        } else {
            bail!("unknown piece body")
        };
        if self.backup.is_returning(group) {
            // The two kinds a returning group reads: the member's answer (`YGC1` kind 2) and the
            // authenticated full-log replies (`YGR1` kind 3) the log needs. A first payload and
            // anything else is refused. (The control switch restores v1.5's "answers only".)
            let allowed = match &body {
                Body3::Ygc1(y) => y.kind == 2,
                Body3::Log(_) => !self.groups.keys.answers_only_while_returning,
                // A hand-over is held, never applied, until the group is promoted.
                Body3::Handover(_) => true,
            };
            ensure!(allowed, "not read while the group is returning");
        }
        if !matches!(&body, Body3::Ygc1(y) if y.kind == 1) {
            self.groups.pieces.confirmed.insert(slot.clone());
        }
        match body {
            Body3::Ygc1(y) => {
                self.handle_ygc1(group, sender, y, cipher, digest, now)
                    .await
            }
            Body3::Log(reply) => {
                ensure!(
                    reply.group == Self::gid_of(group)? && reply.sender == sender.0,
                    "log reply does not match the piece it came in"
                );
                let mut taken = 0;
                let mut brought_return = false;
                for e in &reply.events {
                    if self.group_event(e, now).is_ok() {
                        taken += 1;
                        brought_return |= yap_groups::Event::decode(e).is_ok_and(|ev| {
                            ev.author == *sender
                                && matches!(ev.body, yap_groups::Body::MemberReturn { .. })
                        });
                    }
                }
                // The sender's own `MemberReturn` is their first message after my answer: now my
                // log and my hand-over go, as for a hand-over that arrives first.
                if brought_return && self.groups.pieces.owed.remove(&slot) {
                    let heads: Vec<[u8; 32]> = self
                        .groups
                        .pieces
                        .peer_heads
                        .remove(&slot)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|b| b.0.as_slice().try_into().ok())
                        .collect();
                    Box::pin(self.send_missing_log(group, sender, &heads, now)).await?;
                    Box::pin(self.send_handover(group, sender, now)).await?;
                }
                self.gt(format!(
                    "log received from {}: {} of {} event(s) taken",
                    super::pair_ops::h4(&sender.0),
                    taken,
                    reply.events.len()
                ));
                Ok(json!({"log_events": taken}))
            }

            Body3::Handover(raw) => {
                // The log that makes this sender a member may still be on its way (the joiner gets
                // the hand-over and the log in either order). The session step is already
                // committed, so the hand-over is held, not dropped, and applied after the log.
                if self.backup.is_returning(group)
                    || !self.active_member_of(group, sender)?
                    || *sender == self.me()?
                {
                    let held = &mut self.groups.pieces.held_handovers;
                    if held.len() < HELD_HANDOVERS_MAX
                        && !held
                            .iter()
                            .any(|(g, m, r, _)| g == group && *m == member_hex && r.0 == raw)
                    {
                        held.push((group.to_owned(), member_hex.clone(), Bytes(raw), now));
                    }
                    self.gt(format!(
                        "hand-over from {} held: the log does not show them as a member yet",
                        super::pair_ops::h4(&sender.0)
                    ));
                    return Ok(json!({"held": true}));
                }
                Box::pin(self.apply_handover(group, sender, raw, now)).await
            }
        }
    }

    /// A pre-key set-up that could not be authenticated, from an active member (group encryption
    /// 3.11 step 1; profile backup specification 10.3.4, the day-8 trace). It creates nothing and
    /// reads nothing. It is only a hint that the member may need catching up, so I open a catch-up
    /// to their bundle with my real heads, to their fallback inbox, as for a member whose sessions
    /// are gone. The set-up allowance was charged before libsignal ran; a catch-up already waiting
    /// is not started a second time. If it cannot be opened nothing changes.
    async fn unreadable_setup_is_a_hint(
        &mut self,
        group: &str,
        sender: &MemberKey,
        now: u64,
    ) -> Result<Value> {
        let hex = bytes::hex(&sender.0);
        if self
            .groups
            .pieces
            .requested
            .contains_key(&session_name(group, &hex))
        {
            return Ok(json!({"hint": true, "opened": false}));
        }
        let before = self.clone();
        let opened = self.group_catchup_open(group, &hex, now).await.is_ok();
        if !opened {
            let charges = self.groups.pieces.charges();
            *self = before;
            self.groups.pieces.set_charges(charges);
        }
        self.gt(format!(
            "piece from {} could not be read: treated as a hint, catch-up {}",
            super::pair_ops::h4(&sender.0),
            if opened { "opened" } else { "not opened" }
        ));
        Ok(json!({"hint": true, "opened": opened}))
    }

    /// Takes a hand-over from a member: installs the key and the inbox, and sends mine back when it
    /// has not gone yet.
    pub(in crate::engine) async fn apply_handover(
        &mut self,
        group: &str,
        sender: &MemberKey,
        raw: Vec<u8>,
        now: u64,
    ) -> Result<Value> {
        let member_hex = bytes::hex(&sender.0);
        let slot = session_name(group, &member_hex);
        let installed = Box::pin(self.group_key_install(&member_hex, &raw, now)).await?;
        // A hand-over that names a return which is not the effective one is refused with no
        // effect, and one that names a return not seen yet is held: neither starts anything.
        if installed.get("refused").is_some() || installed["held"] == json!(true) {
            return Ok(json!({"handover": installed}));
        }
        self.gt(format!(
            "hand-over received from {}: {}",
            super::pair_ops::h4(&sender.0),
            installed
        ));
        if let Ok(h) = super::group_keys::Handover::decode(&raw) {
            let theirs = self
                .groups
                .pieces
                .theirs
                .entry(slot.clone())
                .or_insert_with(|| InboxKeys::new([0; 32]));
            theirs.install(h.generation, h.inbox_key, now);
        }
        // They handed theirs over: mine goes too, if it has not gone yet.
        if self.has_group_session(group, &member_hex)
            && !self.groups.pieces.handed.contains_key(&slot)
            && !self.groups.pieces.owed.contains(&slot)
        {
            self.send_handover(group, sender, now).await?;
        }
        // Their first message after my reply: now my hand-over goes.
        if self.groups.pieces.owed.remove(&slot) {
            let heads: Vec<[u8; 32]> = self
                .groups
                .pieces
                .peer_heads
                .remove(&slot)
                .unwrap_or_default()
                .iter()
                .filter_map(|b| b.0.as_slice().try_into().ok())
                .collect();
            self.send_missing_log(group, sender, &heads, now).await?;
            self.send_handover(group, sender, now).await?;
        }
        Ok(json!({"handover": installed}))
    }

    /// Applies the hand-overs that waited for the log, once it shows their senders as members, and
    /// drops the ones that waited the whole parent-wait bound (30 days, local storage 5).
    pub(in crate::engine) async fn group_retry_held(&mut self, now: u64) -> Result<Value> {
        self.groups
            .pieces
            .held_handovers
            .retain(|(_, _, _, at)| now < at.saturating_add(HELD_HANDOVER_MS));
        let waiting = self.groups.pieces.held_handovers.clone();
        let mut applied = 0;
        for (group, member, raw, at) in waiting {
            let Ok(key) = hex_to_32(&member) else {
                continue;
            };
            let sender = MemberKey(key);
            // Held until the group has been promoted: nothing is applied while it is `returning`.
            if self.backup.is_returning(&group) || !self.active_member_of(&group, &sender)? {
                continue;
            }
            self.groups
                .pieces
                .held_handovers
                .retain(|(g, m, r, a)| !(g == &group && m == &member && r.0 == raw.0 && *a == at));
            if self
                .apply_handover(&group, &sender, raw.0, now)
                .await
                .is_ok()
            {
                applied += 1;
            }
        }
        if applied > 0 {
            self.gt(format!("{applied} held hand-over(s) applied after the log"));
        }
        Ok(json!({"applied": applied}))
    }

    async fn handle_ygc1(
        &mut self,
        group: &str,
        sender: &MemberKey,
        y: Ygc1,
        cipher: &[u8],
        digest: [u8; 32],
        now: u64,
    ) -> Result<Value> {
        let member_hex = bytes::hex(&sender.0);
        let slot = session_name(group, &member_hex);
        // The bundle must be the sender's own, of purpose 2.
        let bundle = Ygk1::decode_on(&y.bundle, Route::Ygc1)
            .map_err(|e| anyhow::anyhow!("catch-up bundle: {e:?}"))?;
        ensure!(
            bundle.identity[1..] == sender.0,
            "bundle is not the sender's"
        );
        match y.kind {
            1 => {
                // S accepts R's set-up: one answer per claimed sender an hour, ten in all.
                ensure!(
                    self.charge(
                        &format!("answer:{member_hex}"),
                        HOUR_MS,
                        ANSWERS_PER_MEMBER_PER_HOUR,
                        now
                    ) && self.charge("answer:all", HOUR_MS, ANSWERS_PER_HOUR, now),
                    "answer limit reached"
                );
                self.groups.pieces.requested.remove(&slot);
                self.groups.pieces.peer_heads.insert(
                    slot.clone(),
                    y.heads.iter().map(|h| Bytes(h.to_vec())).collect(),
                );
                let log = self.groups.log(group)?;
                let mut heads = log.heads();
                heads.truncate(MAX_HEADS);
                let reply = Ygc1 {
                    kind: 2,
                    bundle: self.own_monthly_bundle(group, now)?,
                    heads,
                }
                .encode()?;
                let address = address_of(group, &member_hex);
                let local = pairing::address(&self.local_id()?);
                let mut sessions = self.groups.pieces.sessions.clone();
                let mut identity = self.crypto.identity.clone();
                let message = message_encrypt(
                    &reply,
                    &address,
                    &local,
                    &mut sessions,
                    &mut identity,
                    UNIX_EPOCH + Duration::from_millis(now),
                    &mut OsRng.unwrap_err(),
                )
                .await?;
                let mut out = vec![message.message_type() as u8];
                out.extend_from_slice(message.serialize());
                // The answer goes only to the fallback inbox of the member who sent the first
                // payload, as the member's log gives it, with no copy to a current inbox.
                self.queue_piece(
                    group,
                    sender,
                    &out,
                    !self.groups.keys.answer_to_current_only,
                    now,
                )?;
                self.groups.pieces.sessions = sessions;
                self.crypto.identity = identity;
                self.groups.pieces.served.insert(
                    slot.clone(),
                    Served {
                        digest: Bytes(digest.to_vec()),
                        reply: Bytes(out),
                        deadline: now.saturating_add(RECORD_KEEP_MS),
                        last_resent: now,
                    },
                );
                let _ = cipher;
                self.groups.pieces.owed.insert(slot);
                self.gt(format!(
                    "catch-up answered: YGC1 kind 2 to {} (their bundle and {} head(s) read)",
                    super::pair_ops::h4(&sender.0),
                    y.heads.len()
                ));
                Ok(json!({"answered": true}))
            }
            _ => {
                // R handles S's reply: the session is settled, and R's hand-over goes now.
                ensure!(
                    self.groups.pieces.requested.remove(&slot).is_some(),
                    "no catch-up was waiting for this reply"
                );
                if self.backup.is_returning(group) {
                    // A phone rejoining after a restore has no log and no key to hand over yet.
                    // The answer settles the session; now its `MemberReturn` goes over it as an
                    // ordinary log piece (specification 10.3, step 4).
                    return Box::pin(self.return_answered(group, sender, now)).await;
                }
                self.send_missing_log(group, sender, &y.heads, now).await?;
                self.send_handover(group, sender, now).await?;
                self.gt(format!(
                    "catch-up settled with {}: log and hand-over sent",
                    super::pair_ops::h4(&sender.0)
                ));
                Ok(json!({"settled": true}))
            }
        }
    }

    /// Makes my sending key for the group (the first time) and sends its hand-over to `member`
    /// over their session.
    async fn send_handover(&mut self, group: &str, member: &MemberKey, now: u64) -> Result<()> {
        self.send_handover_with(group, member, false, &[], now)
            .await
    }

    /// As [`send_handover`], and with `rotate` it first makes the next generation; `answered`
    /// names the removal proposals the key change answers.
    pub(in crate::engine) async fn send_handover_with(
        &mut self,
        group: &str,
        member: &MemberKey,
        rotate: bool,
        answered: &[[u8; 32]],
        now: u64,
    ) -> Result<()> {
        let member_hex = bytes::hex(&member.0);
        let made = self
            .group_key_new(group, &member_hex, rotate, answered, now)
            .await?;
        let generation = made["generation"].as_u64().unwrap_or(0) as u32;
        let slot = session_name(group, &member_hex);
        if self
            .groups
            .pieces
            .handed
            .get(&slot)
            .is_some_and(|g| *g >= generation)
        {
            return Ok(());
        }
        let handover = bytes::decode(made["handover"].as_str().unwrap_or(""), 4096)?;
        // My new inbox key for this hand-over is mine from now on.
        if let Ok(h) = super::group_keys::Handover::decode(&handover) {
            self.groups
                .pieces
                .mine
                .entry(group.to_owned())
                .or_insert_with(|| InboxKeys::new([0; 32]))
                .install(h.generation, h.inbox_key, now);
        }
        let address = address_of(group, &member_hex);
        let local = pairing::address(&self.local_id()?);
        let mut sessions = self.groups.pieces.sessions.clone();
        let mut identity = self.crypto.identity.clone();
        let message = message_encrypt(
            &handover,
            &address,
            &local,
            &mut sessions,
            &mut identity,
            UNIX_EPOCH + Duration::from_millis(now),
            &mut OsRng.unwrap_err(),
        )
        .await?;
        let mut out = vec![message.message_type() as u8];
        out.extend_from_slice(message.serialize());
        self.queue_piece(group, member, &out, false, now)?;
        self.groups.pieces.sessions = sessions;
        self.crypto.identity = identity;
        self.gt(format!(
            "hand-over sent to {}: generation {generation}",
            super::pair_ops::h4(&member.0)
        ));
        self.note_sent_triple(group, &member_hex, generation);
        self.groups.pieces.handed.insert(slot, generation);
        Ok(())
    }

    fn is_sponsor_of_waiting(&self, group: &str, who: &MemberKey) -> bool {
        self.groups
            .waiting
            .get(group)
            .and_then(|w| w.sponsor.as_ref())
            .is_some_and(|s| s.0 == who.0)
    }

    /// Sends `member` the log events they do not have, judged from the heads they sent: every
    /// event that is not one of their heads or an ancestor of one, parents first, in replies of
    /// at most 16 events.
    pub(in crate::engine) async fn send_missing_log(
        &mut self,
        group: &str,
        member: &MemberKey,
        their_heads: &[[u8; 32]],
        now: u64,
    ) -> Result<usize> {
        let log = self.groups.log(group)?;
        let mut known = std::collections::HashSet::new();
        for h in their_heads {
            if log.contains(h) {
                known.insert(*h);
                known.extend(log.ancestors(h));
            }
        }
        let mut missing: Vec<_> = log
            .events()
            .into_iter()
            .filter(|e| !known.contains(&e.hash()))
            .map(|e| (log.ancestors(&e.hash()).len(), e.encode()))
            .collect();
        missing.sort();
        let gid = Self::gid_of(group)?;
        let me = self.me()?;
        let mut sent = 0;
        let mut chunk: Vec<Vec<u8>> = Vec::new();
        let mut size = 0usize;
        let mut batches = Vec::new();
        for (_, e) in missing {
            if !chunk.is_empty()
                && (chunk.len() == pieces::YGR1_EVENTS_MAX || size + e.len() > 12_000)
            {
                batches.push(std::mem::take(&mut chunk));
                size = 0;
            }
            size += e.len();
            chunk.push(e);
            sent += 1;
        }
        if !chunk.is_empty() {
            batches.push(chunk);
        }
        for events in batches {
            let body = Ygr1Reply {
                group: gid,
                sender: me.0,
                events,
            }
            .encode()?;
            self.queue_session_message(group, member, &body, now)
                .await?;
        }
        self.gt(format!(
            "log sent to {}: {sent} event(s)",
            super::pair_ops::h4(&member.0)
        ));
        Ok(sent)
    }

    /// Encrypts `plain` over the session with `member` and queues it as a piece.
    pub(in crate::engine) async fn queue_session_message(
        &mut self,
        group: &str,
        member: &MemberKey,
        plain: &[u8],
        now: u64,
    ) -> Result<()> {
        let address = address_of(group, &bytes::hex(&member.0));
        let local = pairing::address(&self.local_id()?);
        let mut sessions = self.groups.pieces.sessions.clone();
        let mut identity = self.crypto.identity.clone();
        let message = message_encrypt(
            plain,
            &address,
            &local,
            &mut sessions,
            &mut identity,
            UNIX_EPOCH + Duration::from_millis(now),
            &mut OsRng.unwrap_err(),
        )
        .await?;
        let mut out = vec![message.message_type() as u8];
        out.extend_from_slice(message.serialize());
        self.queue_piece(group, member, &out, false, now)?;
        self.groups.pieces.sessions = sessions;
        self.crypto.identity = identity;
        Ok(())
    }

    /// The pairing session of an accepted join becomes the pairwise session of the group: the
    /// same libsignal record, now kept under the group and member (group encryption 3.3).
    pub(in crate::engine) fn move_pairing_session(
        &mut self,
        contact_id: &str,
        group: &str,
        member: &[u8; 32],
    ) -> Result<()> {
        let hex = bytes::hex(member);
        if let Some(record) = self.crypto.sessions.0.get(contact_id).cloned() {
            let address = address_of(group, &hex);
            self.crypto.identity.pin(&address, &identity_of(member)?)?;
            self.groups
                .pieces
                .sessions
                .0
                .insert(address.name().to_owned(), record);
            self.groups.pieces.pairing.insert(session_name(group, &hex));
            self.groups
                .pieces
                .confirmed
                .insert(session_name(group, &hex));
            // A fresh pairing is a fresh start with that member (a rejoin makes new inbox keys,
            // and they need my current generation again).
            self.groups.pieces.theirs.remove(&session_name(group, &hex));
            self.groups.pieces.handed.remove(&session_name(group, &hex));
            // As their sponsor, welcome them again: the person came back in person on a new
            // phone, and the first welcome went to the old one.
            self.groups
                .pieces
                .welcomed
                .retain(|t| !t.starts_with(&format!("{group}:{hex}:")));
        }
        Ok(())
    }

    /// Sends the governance events this phone authored but has not yet sent to the group (for
    /// example the proposal its join job published), once it holds a sending key.
    pub(in crate::engine) async fn group_announce(&mut self, now: u64) -> Result<Value> {
        let me = self.me()?;
        let groups: Vec<String> = self.settled_groups();
        let mut sent = 0;
        for group in groups {
            if !self.groups.keys.own.contains_key(&group) {
                continue;
            }
            let log = self.groups.log(&group)?;
            let mine: Vec<(String, Vec<u8>)> = log
                .events()
                .into_iter()
                .filter(|e| e.author == me)
                .map(|e| (bytes::hex(&e.hash()), e.encode()))
                .filter(|(h, _)| !self.groups.pieces.announced.contains(h))
                .collect();
            for (hash, event) in mine {
                self.group_send_event(&group, &event, now).await?;
                self.groups.pieces.announced.insert(hash);
                sent += 1;
            }
        }
        Ok(json!({"announced": sent}))
    }

    /// As the sponsor of a member this phone has not welcomed yet: send them the whole log and
    /// my hand-over over the moved pairing session.
    pub(in crate::engine) async fn group_welcome(&mut self, now: u64) -> Result<Value> {
        let me = self.me()?;
        let groups: Vec<String> = self.settled_groups();
        let mut welcomed = Vec::new();
        for group in groups {
            let log = self.groups.log(&group)?;
            let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
            if !state.is_active(&me) {
                continue;
            }
            for (member, m) in &state.members {
                let hex = bytes::hex(&member.0);
                if *member == me
                    || !state.is_active(member)
                    || !self
                        .groups
                        .pieces
                        .pairing
                        .contains(&session_name(&group, &hex))
                {
                    continue;
                }
                let tag = format!("{group}:{hex}:{}", bytes::hex(&m.joined_at));
                if self.groups.pieces.welcomed.contains(&tag)
                    || !self.has_group_session(&group, &hex)
                {
                    continue;
                }
                self.send_missing_log(&group, member, &[], now).await?;
                self.send_handover(&group, member, now).await?;
                self.groups.pieces.welcomed.insert(tag);
                welcomed.push(hex);
            }
        }
        Ok(json!({"welcomed": welcomed}))
    }

    /// Hands my current generation to every active member that has answered on our session and
    /// has not had it yet (the weekly or recovery case, and a member who came back).
    pub(in crate::engine) async fn group_distribute(&mut self, now: u64) -> Result<Value> {
        let me = self.me()?;
        let groups: Vec<String> = self.settled_groups();
        let mut sent = Vec::new();
        for group in groups {
            let state = self
                .groups
                .log(&group)?
                .state()
                .map_err(|e| anyhow::anyhow!("{e:?}"))?;
            if !state.is_active(&me) {
                continue;
            }
            for member in state.active_members() {
                let hex = bytes::hex(&member.0);
                let slot = session_name(&group, &hex);
                if member == me
                    || !self.groups.pieces.confirmed.contains(&slot)
                    || !self.has_group_session(&group, &hex)
                {
                    continue;
                }
                let current = self.groups.keys.own.get(&group).map(|k| k.generation);
                if current.is_some_and(|g| {
                    self.groups
                        .pieces
                        .handed
                        .get(&slot)
                        .is_some_and(|h| *h >= g)
                }) {
                    continue;
                }
                self.send_handover(&group, &member, now).await?;
                sent.push(hex);
            }
        }
        Ok(json!({"handed_over": sent}))
    }

    /// Opens a catch-up session to every active member this phone has no session with yet.
    pub(in crate::engine) async fn group_connect(&mut self, now: u64) -> Result<Value> {
        let me = self.me()?;
        let groups: Vec<String> = self.settled_groups();
        let mut opened = Vec::new();
        for group in groups {
            let log = self.groups.log(&group)?;
            let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
            if !state.is_active(&me) {
                continue;
            }
            for member in state.active_members() {
                let hex = bytes::hex(&member.0);
                if member == me
                    || self.has_group_session(&group, &hex)
                    || self
                        .groups
                        .pieces
                        .requested
                        .contains_key(&session_name(&group, &hex))
                    || Self::member_join_data(&log, &member).is_none()
                {
                    continue;
                }
                if self.group_catchup_open(&group, &hex, now).await.is_ok() {
                    opened.push(hex);
                }
            }
        }
        Ok(json!({"opened": opened}))
    }

    /// Whether a pairwise session to `member` exists for `group`.
    pub(in crate::engine) fn has_group_session(&self, group: &str, member_hex: &str) -> bool {
        self.groups
            .pieces
            .sessions
            .0
            .contains_key(address_of(group, member_hex).name())
    }

    /// For the view and tests: the generations of my own pieces' state.
    pub fn group_piece_state(&self, group: &str, member_hex: &str) -> Value {
        let slot = session_name(group, member_hex);
        let p = &self.groups.pieces;
        json!({
            "requested": p.requested.contains_key(&slot),
            "owed": p.owed.contains(&slot),
            "served": p.served.contains_key(&slot),
            "session": self.has_group_session(group, member_hex),
            "used": p.used.iter().filter(|(_, m, _)| m == member_hex).count(),
        })
    }
}
