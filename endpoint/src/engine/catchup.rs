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
use crate::pieces::{self, InboxKeys, Ygc1};
use crate::store::{Records, Sessions};
use crate::ygk1::{Route, Ygk1};
use async_trait::async_trait;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use yap_core::outer;
use yap_groups::{Body, GroupId, Log, MemberKey};

const YGH1: &[u8; 4] = b"YGH1";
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
    theirs: BTreeMap<String, InboxKeys>,
    /// Used set-up base keys: (bundle id, member hex, base key).
    used: BTreeSet<(u32, String, Vec<u8>)>,
    /// Sessions I opened and have not yet seen a reply on, keyed "group:member".
    requested: BTreeMap<String, Requested>,
    /// Sessions I accepted: I owe a hand-over after the other side's first reply.
    owed: BTreeSet<String>,
    served: BTreeMap<String, Served>,
    /// Removal proposals (hex) whose key change this phone has already made.
    pub(super) handled: BTreeSet<String>,
    /// Evidence pieces held until their bundle can be judged together: (group, event bytes, when).
    pub(super) held: Vec<(String, Bytes, u64)>,
    /// Rate windows: key -> (window start, count).
    rate: BTreeMap<String, (u64, u32)>,
}

fn session_name(group: &str, member: &str) -> String {
    format!("{group}:{member}")
}

fn address_of(group: &str, member: &str) -> ProtocolAddress {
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
}

impl State {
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
    fn member_join_data(log: &Log, member: &MemberKey) -> Option<(Vec<u8>, [u8; 32])> {
        let state = log.state().ok()?;
        let m = state.members.get(member)?;
        let admitted = log.get(&m.joined_at)?;
        match &admitted.body {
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
        let inbox = {
            let log = self.groups.log(group)?;
            let fallback = Self::member_join_data(&log, member)
                .map(|(_, f)| f)
                .ok_or_else(|| anyhow::anyhow!("no join data for that member"))?;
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
        let setup = Ygc1 {
            kind: 1,
            bundle: self.own_monthly_bundle(group, now)?,
            heads,
        }
        .encode()?;
        let address = address_of(group, member_hex);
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
        self.queue_piece(group, &member, &cipher, true, now)?;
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
    fn piece_matches(&self, label: &[u8; 16], now: u64) -> Result<Vec<PieceMatch>> {
        let me = self.me()?;
        let hour = outer::hour_of(now);
        let mut found = Vec::new();
        for group in self.groups.groups.keys() {
            let mut keys = Vec::new();
            if let Some(f) = self.groups.inboxes.get(group)
                && let Ok(k) = <[u8; 32]>::try_from(f.0.as_slice())
            {
                keys.push(k);
            }
            if let Some(m) = self.groups.pieces.mine.get(group) {
                keys.extend(m.candidates());
            }
            if keys.is_empty() {
                continue;
            }
            let Some(state) = self.groups.state_of(&GroupId(Self::gid_of(group)?))? else {
                continue;
            };
            for member in state.active_members() {
                if member == me {
                    continue;
                }
                for h in hour.saturating_sub(pieces::HOURS_BEFORE)..=hour + pieces::HOURS_AFTER {
                    for key in &keys {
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
        let found = self.piece_matches(&header.destination, now)?;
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
                continue;
            };
            // Step 2: the cheap check, the sender is an active member.
            if !self.active_member_of(&group, &sender)? {
                continue;
            }
            return self.handle_piece(&group, &sender, &inner, now).await;
        }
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
                    self.queue_piece(group, sender, &saved.reply.0, false, now)?;
                    if let Some(s) = self.groups.pieces.served.get_mut(&slot) {
                        s.last_resent = now;
                    }
                    return Ok(json!({"resent_saved_reply": true}));
                }
                return Ok(json!({"duplicate": true}));
            }
        }
        let first = *cipher
            .first()
            .ok_or_else(|| anyhow::anyhow!("empty piece"))?;
        let is_setup = first == 3;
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
        let plain = message_decrypt(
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
        .await?;
        self.groups.pieces.sessions = sessions;
        self.crypto.identity = identity;
        self.groups.pieces.used = used;
        let body = if plain.starts_with(b"YGC1") {
            Body3::Ygc1(Ygc1::decode(&plain)?)
        } else if plain.starts_with(YGH1) {
            Body3::Handover(plain)
        } else {
            bail!("unknown piece body")
        };
        match body {
            Body3::Ygc1(y) => {
                self.handle_ygc1(group, sender, y, cipher, digest, now)
                    .await
            }
            Body3::Handover(raw) => {
                let installed = self.group_key_install(&member_hex, &raw, now).await?;
                if let Ok(h) = super::group_keys::Handover::decode(&raw) {
                    let theirs = self
                        .groups
                        .pieces
                        .theirs
                        .entry(slot.clone())
                        .or_insert_with(|| InboxKeys::new([0; 32]));
                    theirs.install(h.generation, h.inbox_key, now);
                }
                // Their first message after my reply: now my hand-over goes.
                if self.groups.pieces.owed.remove(&slot) {
                    self.send_handover(group, sender, now).await?;
                }
                Ok(json!({"handover": installed}))
            }
        }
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
                self.queue_piece(group, sender, &out, false, now)?;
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
                Ok(json!({"answered": true}))
            }
            _ => {
                // R handles S's reply: the session is settled, and R's hand-over goes now.
                ensure!(
                    self.groups.pieces.requested.remove(&slot).is_some(),
                    "no catch-up was waiting for this reply"
                );
                self.send_handover(group, sender, now).await?;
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
        Ok(())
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
            "used": p.used.iter().filter(|(_, m, _)| m == member_hex).count(),
        })
    }
}
