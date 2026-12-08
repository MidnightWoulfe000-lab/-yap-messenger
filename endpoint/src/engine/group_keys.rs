//! Group sending keys and group text messages (group encryption 3.4, 3.6 and 5a).
//!
//! Built here: the `YGH1` hand-over and `YGM1` text layouts, a libsignal sender-key store kept
//! in the snapshot, a member's own key generations, installing another member's key from a
//! hand-over, the group address label, the outer layer (from `yap-core`), and sending and
//! receiving one group text message with the receiver's checks.
//!
//! **Not built, and not guessed at:** the carriage of a hand-over (the group's pairwise session
//! and inbox key, 3.2 and 3.11: needs the catch-up bundle exchange), acknowledgement
//! sending, resends and the per-hour hand-over cap, key changes on a removal and the 8-generation
//! and 24-hour retention of old generations. The operations take and return the plain `YGH1`
//! bytes; whoever carries them must encrypt them to the recipient with a pairwise session.
use super::*;
use async_trait::async_trait;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use uuid::Uuid;
use yap_core::outer;
use yap_groups::{GroupId, Identity, MemberKey};

type HmacSha256 = Hmac<Sha256>;

const YGH1: &[u8; 4] = b"YGH1";
/// Version 2 of the hand-over (profile backup specification 10.2): `YGH1`'s fields plus the
/// sender's device epoch and the hash of the effective `MemberReturn` it is bound to.
const YGH2: &[u8; 4] = b"YGH2";
const YGM1: &[u8; 4] = b"YGM1";
const KIND_HANDOVER_JUSTIFIED: u8 = 1;
const KIND_HANDOVER_WEEKLY: u8 = 2;
const KIND_TEXT: u8 = 1;
const KIND_ATTACHMENT: u8 = 2;
const KIND_EVENT: u8 = 3;
const KIND_EXTRAS: u8 = 4;
const KIND_REACTION: u8 = 5;
const MAX_SKDM: usize = 256;
pub(super) const MAX_HEADS: usize = 16;
/// A piece older than 32 days, or more than 2 days ahead, is refused (group 3.4).
const MAX_AGE_MS: u64 = 32 * 86_400_000;
pub(super) const MAX_FUTURE_MS: u64 = 2 * 86_400_000;
const CHAT_MAX: usize = 200;
/// An older generation is kept this long after a newer one replaces it, and at most this many
/// generations are kept (group 3.6, "Keeping old keys"). A period ends at exactly start + period.
const RETENTION_MS: u64 = 86_400_000;
const MAX_GENERATIONS: usize = 8;

/// `libsignal`'s sender-key records, one per (member, distribution ID), in the snapshot.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SenderKeys(pub(super) BTreeMap<String, Bytes>);

#[async_trait(?Send)]
impl SenderKeyStore for SenderKeys {
    async fn store_sender_key(
        &mut self,
        sender: &ProtocolAddress,
        distribution_id: Uuid,
        record: &SenderKeyRecord,
    ) -> std::result::Result<(), SignalProtocolError> {
        self.0.insert(
            format!("{}:{distribution_id}", sender.name()),
            Bytes(record.serialize()?),
        );
        Ok(())
    }
    async fn load_sender_key(
        &mut self,
        sender: &ProtocolAddress,
        distribution_id: Uuid,
    ) -> std::result::Result<Option<SenderKeyRecord>, SignalProtocolError> {
        self.0
            .get(&format!("{}:{distribution_id}", sender.name()))
            .map(|b| SenderKeyRecord::deserialize(&b.0))
            .transpose()
    }
}

/// A member's own current sending key for one group.
#[derive(Clone, Serialize, Deserialize)]
pub struct OwnKey {
    pub generation: u32,
    pub dist: [u8; 16],
    pub label_key: Bytes,
    /// This generation's current inbox key: the same for every recipient of its hand-overs.
    #[serde(default)]
    pub inbox: Bytes,
    /// The governance events (returns of other members) this generation answers, kept with the
    /// generation so that every later send of it, to a session made later, a retry or after a
    /// restart, names them again (specification 10.2, v1.6). Never rebuilt empty.
    #[serde(default)]
    pub answered: Vec<Bytes>,
}

/// What this phone holds of another member's key for one generation.
#[derive(Clone, Serialize, Deserialize)]
pub struct PeerKey {
    pub generation: u32,
    pub dist: [u8; 16],
    pub label_key: Bytes,
    pub installed: u64,
    /// The removal proposals the hand-over of this generation answered (it replaced the one
    /// before it, which therefore covers them).
    #[serde(default)]
    pub answered: Vec<Bytes>,
    /// The sender's device epoch and the hash of the `MemberReturn` this generation is bound to
    /// (profile backup specification 10.2). A key made before any return has epoch 0 and no hash.
    /// Every record is read as the triple `(epoch, return hash, generation)`.
    #[serde(default)]
    pub epoch: u64,
    #[serde(default)]
    pub ret: Bytes,
}

impl PeerKey {
    /// The return hash this key is bound to, all zeros for none.
    pub fn ret_hash(&self) -> [u8; 32] {
        self.ret.0.as_slice().try_into().unwrap_or([0; 32])
    }
}

/// A hand-over held until the `MemberReturn` it names arrives (specification 10.2): at most 24
/// hours and at most 4 per member.
#[derive(Clone, Serialize, Deserialize)]
pub struct HeldForReturn {
    pub group: String,
    pub member: String,
    pub ret: Bytes,
    pub raw: Bytes,
    pub at: u64,
}

/// One group text message, mine or received.
#[derive(Clone, Serialize, Deserialize)]
pub struct GroupMessage {
    pub id: String,
    pub mine: bool,
    pub sender: String,
    pub text: String,
    pub created: u64,
    /// The outbox ID of the envelope a sent message went out in (empty for a received one).
    #[serde(default)]
    pub envelope: String,
    /// When a nearby phone or the relay accepted it. Groups have no delivery receipts.
    #[serde(default)]
    pub acknowledged_at: Option<u64>,
    /// Hops left in the envelope when it arrived (received messages): as reported, not proven.
    #[serde(default)]
    pub hops_left: Option<u8>,
    /// A received message the person has not opened the group to read yet.
    #[serde(default)]
    pub unread: bool,
    /// Set for an attachment message (`YGM1` kind 2); the bytes live in the attachment store.
    #[serde(default)]
    pub attachment: Option<AttachmentInfo>,
    /// The message this one answers and the sender's copy of what it said (`YGM1` kind 4).
    #[serde(default)]
    pub reply_to: Option<String>,
    #[serde(default)]
    pub reply_quote: Option<String>,
    /// Marked "Forwarded" by the sender (`YGM1` kind 4).
    #[serde(default)]
    pub forwarded: bool,
    /// One reaction per member (`YGM1` kind 5 applies them; "me" is this phone).
    #[serde(default)]
    pub reactions: Vec<crate::extras::Reacted>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct KeyStore {
    pub(super) sender_keys: SenderKeys,
    /// Own key per group.
    pub(super) own: BTreeMap<String, OwnKey>,
    /// Others' keys: "group:member hex" -> installed generations, newest last.
    pub(super) peers: BTreeMap<String, Vec<PeerKey>>,
    pub(super) chats: BTreeMap<String, Vec<GroupMessage>>,
    /// High-water marks of accepted hand-overs, per member **and per return hash**:
    /// "group:member:return hex" -> (epoch, generation). Never reset to admit a lower generation.
    #[serde(default)]
    pub(super) marks: BTreeMap<String, (u64, u32)>,
    /// The effective return hash (hex) last applied for each member: "group:member".
    #[serde(default)]
    pub(super) applied: BTreeMap<String, String>,
    /// When this phone last rotated its own key because of a member's return: "group:member".
    #[serde(default)]
    pub(super) rotated_at: BTreeMap<String, u64>,
    /// Groups where a member's return has been applied and this phone's own key still has to
    /// change (at most once an hour per member, folded into one change).
    #[serde(default)]
    pub(super) rotation_due: std::collections::BTreeSet<String>,
    /// Hand-overs waiting for the return they name.
    #[serde(default)]
    pub(super) held_for_return: Vec<HeldForReturn>,
    /// Hand-overs this phone sent, as "group:member:epoch:return hex:generation". An
    /// acknowledgement names one of these triples or is ignored.
    #[serde(default)]
    pub(super) sent_triples: std::collections::BTreeSet<String>,
    /// Returns this phone authored that still have to go to one member over their session, as
    /// (group, member key in hex, the signed event).
    #[serde(default)]
    pub(super) return_outbox: Vec<(String, String, Bytes)>,
    /// The returns of this phone's own member that other members have shown they applied: entries
    /// "group:member:term:return", all in hex, where the term is the member's membership term when
    /// they showed it (specification 10.3.4). Only the showings are stored. The old fallback keys
    /// and who is still outstanding for each are worked out from the signed log and these.
    #[serde(default)]
    pub(super) shown: std::collections::BTreeSet<String>,
    /// Test hook, never saved: fail right after a showing is recorded, so a test can show that
    /// the whole step is rolled back and then ends in the same state when it is repeated.
    #[serde(skip)]
    pub(super) crash_after_showing: bool,
    /// Test hook, never saved: v1.5's rule, which let a returning group accept only answers.
    #[serde(skip)]
    pub(super) answers_only_while_returning: bool,
    /// Test hook, never saved: address the answer to a first payload to the newest current inbox
    /// only (stage 3's behaviour before the routing fix), with no fallback copy.
    #[serde(skip)]
    pub(super) answer_to_current_only: bool,
    /// Test hook, never saved: a restore that does not install the saved key as the old fallback.
    #[serde(skip)]
    pub(super) no_saved_key: bool,
    /// Test hook, never saved: v1.4's fixed seven-day deletion of the old key.
    #[serde(skip)]
    pub(super) seven_day_deletion: bool,
    /// When this phone's own return joined its log (working time), read by the seven-day control.
    #[serde(skip)]
    pub(super) returned_at: u64,
    /// Test hook, never saved: a set-up the phone cannot read is not treated as a hint.
    #[serde(skip)]
    pub(super) suppress_hint: bool,
    /// Test hook, never saved: the phone's own key change after a return names nothing (stage 3's
    /// behaviour before the answered list was stored with the generation).
    #[serde(skip)]
    pub(super) rotation_names_nothing: bool,
    /// Test hook, never saved: when set, a change of effective return does not drop the old
    /// return's records, so a test can show that the lookups are excluded by the key itself.
    #[serde(skip)]
    pub(super) suppress_cleanup: bool,
}

fn member_name(m: &MemberKey) -> String {
    bytes::hex(&m.0)
}

fn sender_address(m: &MemberKey) -> ProtocolAddress {
    ProtocolAddress::new(member_name(m), DeviceId::new(1).unwrap())
}

/// `HMAC-SHA256(labelKey, "Yap group label v1" 0x00 group hour)[0..16]` (group 3.4).
pub fn group_label(label_key: &[u8; 32], group: &[u8; 16], hour: u64) -> [u8; 16] {
    let mut mac = HmacSha256::new_from_slice(label_key).expect("HMAC takes any key length");
    mac.update(b"Yap group label v1");
    mac.update(&[0]);
    mac.update(group);
    mac.update(&hour.to_be_bytes());
    mac.finalize().into_bytes()[..16].try_into().unwrap()
}

fn outer_key(
    label_key: &[u8; 32],
    group: &[u8; 16],
    sender: &[u8; 32],
    created_ms: u64,
) -> [u8; 32] {
    outer::derive_key(
        label_key,
        &outer::info(
            outer::KIND_GROUP,
            group,
            sender,
            &[0; 32],
            outer::hour_of(created_ms),
        ),
    )
}

// ------------------------------------------------------------------ YGH1

/// The hand-over body (group 5a): group, recipient, generation, hour created, events answered
/// (none for the weekly kind), distribution ID, label key, new inbox key, distribution message.
pub struct Handover {
    pub group: [u8; 16],
    pub recipient: [u8; 32],
    pub generation: u32,
    pub hour_ms: u64,
    pub dist: [u8; 16],
    pub label_key: [u8; 32],
    pub inbox_key: [u8; 32],
    pub skdm: Vec<u8>,
    pub creation: u64,
    /// The governance events (removal proposals) this key change answers; none for a weekly one.
    pub answered: Vec<[u8; 32]>,
    /// The sender's device epoch and the hash of its effective `MemberReturn`; epoch 0 and 32
    /// zero bytes for a member with no return. Written only by a `YGH2`; a `YGH1` reads as this.
    pub epoch: u64,
    pub ret: [u8; 32],
}

impl Handover {
    /// Version 1 when there is no return to name, version 2 otherwise. Where the two new fields
    /// sit is this build's choice (right after the generation); the specification gives their
    /// sizes and that they are inside the authenticated body, not their position.
    pub fn encode(&self) -> Result<Vec<u8>> {
        ensure!(
            !self.skdm.is_empty() && self.skdm.len() <= MAX_SKDM,
            "distribution message size"
        );
        ensure!(
            self.ret != [0; 32] || self.epoch == 0,
            "no return hash means epoch 0"
        );
        let v2 = self.ret != [0; 32];
        let mut v = if v2 { YGH2.to_vec() } else { YGH1.to_vec() };
        v.extend_from_slice(&self.creation.to_be_bytes());
        v.push(if self.answered.is_empty() {
            KIND_HANDOVER_WEEKLY
        } else {
            KIND_HANDOVER_JUSTIFIED
        });
        v.extend_from_slice(&self.group);
        v.extend_from_slice(&self.recipient);
        v.extend_from_slice(&self.generation.to_be_bytes());
        if v2 {
            v.extend_from_slice(&self.epoch.to_be_bytes());
            v.extend_from_slice(&self.ret);
        }
        v.extend_from_slice(&self.hour_ms.to_be_bytes());
        ensure!(self.answered.len() <= MAX_HEADS, "too many events answered");
        v.push(self.answered.len() as u8);
        for h in &self.answered {
            v.extend_from_slice(h);
        }
        v.extend_from_slice(&self.dist);
        v.extend_from_slice(&self.label_key);
        v.extend_from_slice(&self.inbox_key);
        v.extend_from_slice(&(self.skdm.len() as u16).to_be_bytes());
        v.extend_from_slice(&self.skdm);
        Ok(v)
    }

    pub fn decode(b: &[u8]) -> Result<Self> {
        let mut r = Rd(b);
        let tag = r.take(4)?;
        ensure!(tag == YGH1 || tag == YGH2, "not a hand-over");
        let v2 = tag == YGH2;
        let creation = u64::from_be_bytes(r.take(8)?.try_into()?);
        let kind = r.take(1)?[0];
        ensure!(matches!(kind, 1..=3), "unknown hand-over kind");
        let group = r.take(16)?.try_into()?;
        let recipient = r.take(32)?.try_into()?;
        let generation = u32::from_be_bytes(r.take(4)?.try_into()?);
        // A `YGH1` is epoch 0 with a zero return hash. A `YGH2` always names a return.
        let (epoch, ret): (u64, [u8; 32]) = if v2 {
            let epoch = u64::from_be_bytes(r.take(8)?.try_into()?);
            let ret: [u8; 32] = r.take(32)?.try_into()?;
            ensure!(ret != [0; 32], "a YGH2 names a return");
            (epoch, ret)
        } else {
            (0, [0; 32])
        };
        let hour_ms = u64::from_be_bytes(r.take(8)?.try_into()?);
        let answered = r.take(1)?[0] as usize;
        ensure!(answered <= MAX_HEADS, "too many events answered");
        ensure!(
            kind == 1 || answered == 0,
            "events answered on a non-justified hand-over"
        );
        let mut hashes = Vec::new();
        for _ in 0..answered {
            hashes.push(r.take(32)?.try_into()?);
        }
        let dist = r.take(16)?.try_into()?;
        let label_key = r.take(32)?.try_into()?;
        let inbox_key = r.take(32)?.try_into()?;
        let n = u16::from_be_bytes(r.take(2)?.try_into()?) as usize;
        ensure!(n > 0 && n <= MAX_SKDM, "distribution message size");
        let skdm = r.take(n)?.to_vec();
        ensure!(r.0.is_empty(), "trailing bytes");
        Ok(Self {
            group,
            recipient,
            generation,
            hour_ms,
            dist,
            label_key,
            inbox_key,
            skdm,
            creation,
            answered: hashes,
            epoch,
            ret,
        })
    }
}

struct Rd<'a>(&'a [u8]);
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(self.0.len() >= n, "truncated");
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
}

// ------------------------------------------------------------------ YGM1

struct Ygm {
    creation: u64,
    kind: u8,
    group: [u8; 16],
    sender: [u8; 32],
    id: [u8; 16],
    dist: [u8; 16],
    heads: Vec<[u8; 32]>,
    payload: Vec<u8>,
}

impl Ygm {
    fn encode(&self) -> Vec<u8> {
        let mut v = YGM1.to_vec();
        v.extend_from_slice(&self.creation.to_be_bytes());
        v.push(self.kind);
        v.extend_from_slice(&self.group);
        v.extend_from_slice(&self.sender);
        v.extend_from_slice(&self.id);
        v.extend_from_slice(&self.dist);
        v.push(self.heads.len() as u8);
        for h in &self.heads {
            v.extend_from_slice(h);
        }
        v.extend_from_slice(&self.payload);
        v
    }
    fn decode(b: &[u8]) -> Result<Self> {
        let mut r = Rd(b);
        ensure!(r.take(4)? == YGM1, "not a group message");
        let creation = u64::from_be_bytes(r.take(8)?.try_into()?);
        let kind = r.take(1)?[0];
        let group = r.take(16)?.try_into()?;
        let sender = r.take(32)?.try_into()?;
        let id = r.take(16)?.try_into()?;
        let dist = r.take(16)?.try_into()?;
        let count = r.take(1)?[0] as usize;
        ensure!(count <= MAX_HEADS, "too many log heads");
        let mut heads = Vec::new();
        for _ in 0..count {
            heads.push(r.take(32)?.try_into()?);
        }
        Ok(Self {
            creation,
            kind,
            group,
            sender,
            id,
            dist,
            heads,
            payload: r.0.to_vec(),
        })
    }
}

/// Kind 1 payload: the `YEP1` text body: a 4-byte length, 1 to 4,096 bytes of UTF-8, nothing more.
fn text_body(text: &str) -> Result<Vec<u8>> {
    ensure!(
        !text.is_empty() && text.len() <= 4096,
        "messages must be 1–4096 UTF-8 bytes"
    );
    let mut v = (text.len() as u32).to_be_bytes().to_vec();
    v.extend_from_slice(text.as_bytes());
    Ok(v)
}

fn read_text(payload: &[u8]) -> Result<String> {
    ensure!(payload.len() >= 4, "truncated text");
    let n = u32::from_be_bytes(payload[..4].try_into()?) as usize;
    ensure!(
        (1..=4096).contains(&n) && payload.len() == 4 + n,
        "text length does not match"
    );
    Ok(String::from_utf8(payload[4..].to_vec())?)
}

// ------------------------------------------------------------------ engine operations

impl State {
    pub(super) fn group_me(&self) -> Result<(Identity, MemberKey)> {
        let id = Identity::from_key_pair(self.crypto.identity.pair()?);
        let key = id.key();
        Ok((id, key))
    }

    pub(super) fn active_member_of(&self, group: &str, who: &MemberKey) -> Result<bool> {
        let gid = GroupId(
            bytes::decode(group, 16)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("group id"))?,
        );
        Ok(self
            .groups
            .state_of(&gid)?
            .is_some_and(|s| s.is_active(who)))
    }

    /// Makes this phone's next sending key generation for `group` and returns the plain `YGH1`
    /// bytes for `recipient` (a member key, hex). The caller encrypts and carries it.
    pub(in crate::engine) async fn group_key_new(
        &mut self,
        group: &str,
        recipient: &str,
        rotate: bool,
        answered: &[[u8; 32]],
        now: u64,
    ) -> Result<Value> {
        let (_, me) = self.group_me()?;
        ensure!(
            self.active_member_of(group, &me)?,
            "only a member makes a group key"
        );
        let recipient: [u8; 32] = hex_to_32(recipient)?;
        ensure!(
            self.active_member_of(group, &MemberKey(recipient))? && recipient != me.0,
            "the recipient is not another member"
        );
        let gid: [u8; 16] = bytes::decode(group, 16)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("group id"))?;
        let mut rng = OsRng.unwrap_err();
        // A new generation replaces the sending key: new distribution ID, label key and chain.
        let next = match self.groups.keys.own.get(group) {
            Some(k) if rotate => Some(k.generation.saturating_add(1)),
            Some(_) => None,
            None => Some(1),
        };
        let own = match next
            .is_none()
            .then(|| self.groups.keys.own.get(group).cloned())
            .flatten()
        {
            Some(k) => k,
            None => {
                let mut dist = [0u8; 16];
                rand::Rng::fill(&mut rng, &mut dist);
                let mut label_key = [0u8; 32];
                rand::Rng::fill(&mut rng, &mut label_key);
                let mut inbox = [0u8; 32];
                rand::Rng::fill(&mut rng, &mut inbox);
                // The list of returns this generation answers is made with it and kept with it.
                let k = OwnKey {
                    generation: next.unwrap_or(1),
                    dist,
                    label_key: Bytes(label_key.to_vec()),
                    inbox: Bytes(inbox.to_vec()),
                    answered: answered.iter().map(|h| Bytes(h.to_vec())).collect(),
                };
                self.groups.keys.own.insert(group.to_owned(), k.clone());
                k
            }
        };
        let skdm = create_sender_key_distribution_message(
            &sender_address(&me),
            Uuid::from_bytes(own.dist),
            &mut self.groups.keys.sender_keys,
            &mut rng,
        )
        .await?;
        let inbox: [u8; 32] = if own.inbox.0.len() == 32 {
            own.inbox.0.as_slice().try_into()?
        } else {
            let mut fresh = [0u8; 32];
            rand::Rng::fill(&mut rng, &mut fresh);
            fresh
        };
        // A member who has returned names the return their hand-overs are bound to.
        let (epoch, ret) = self.own_return_ref(group)?;
        let handover = Handover {
            group: gid,
            recipient,
            generation: own.generation,
            hour_ms: now / outer::HOUR_MS * outer::HOUR_MS,
            dist: own.dist,
            label_key: own.label_key.0.as_slice().try_into()?,
            inbox_key: inbox,
            skdm: skdm.serialized().to_vec(),
            creation: now,
            // Every send of a generation names what it was made to answer, never an empty list.
            answered: own
                .answered
                .iter()
                .filter_map(|h| <[u8; 32]>::try_from(h.0.as_slice()).ok())
                .collect(),
            epoch,
            ret,
        };
        Ok(json!({"handover": bytes::encode(&handover.encode()?), "generation": own.generation}))
    }

    /// Installs another member's key from the plain `YGH1` bytes the caller decrypted. Only a
    /// newer generation from an active member, addressed to this phone, is taken.
    pub(in crate::engine) async fn group_key_install(
        &mut self,
        sender_hex: &str,
        raw: &[u8],
        now: u64,
    ) -> Result<Value> {
        let (_, me) = self.group_me()?;
        let sender = MemberKey(hex_to_32(sender_hex)?);
        let h = Handover::decode(raw)?;
        ensure!(h.recipient == me.0, "hand-over is for someone else");
        ensure!(
            h.creation <= now.saturating_add(MAX_FUTURE_MS)
                && now < h.creation.saturating_add(MAX_AGE_MS),
            "hand-over is too old or from the future"
        );
        let group = bytes::encode(&h.group);
        ensure!(
            self.active_member_of(&group, &sender)? && sender != me,
            "the sender is not another member"
        );
        let slot = format!("{group}:{}", member_name(&sender));
        // Bound to the selected return (specification 10.2): refuse what names a return that is
        // not the sender's effective one, hold what names one this phone has not seen, and only
        // then compare generations, under the return's own high-water mark.
        let log = self.groups.log(&group)?;
        let state = log.state().map_err(|e| anyhow::anyhow!("{e:?}"))?;
        match yap_groups::generations::judge_handover(&log, &state, &sender, h.epoch, &h.ret) {
            yap_groups::generations::Verdict::Accept => {}
            yap_groups::generations::Verdict::Hold { ret } => {
                self.hold_for_return(&group, &sender, ret, raw, now);
                self.gt(format!(
                    "key install from {}: names a return not seen yet, held",
                    super::pair_ops::h4(&sender.0)
                ));
                return Ok(json!({"installed": false, "held": true}));
            }
            yap_groups::generations::Verdict::Refuse(why) => {
                self.gt(format!(
                    "key install from {}: refused ({why:?})",
                    super::pair_ops::h4(&sender.0)
                ));
                return Ok(json!({"installed": false, "refused": format!("{why:?}")}));
            }
        }
        let mark_key = format!("{slot}:{}", bytes::hex(&h.ret));
        let held = self.groups.keys.peers.get(&slot);
        let same_return = |k: &PeerKey| k.epoch == h.epoch && k.ret_hash() == h.ret;
        if held.is_some_and(|v| {
            v.iter()
                .any(|k| same_return(k) && k.generation >= h.generation)
        }) || self
            .groups
            .keys
            .marks
            .get(&mark_key)
            .is_some_and(|m| *m >= (h.epoch, h.generation))
        {
            // At or below a generation already held under this return: dropped, no state change.
            self.gt(format!(
                "key install from {}: generation {} not newer than the one held",
                super::pair_ops::h4(&sender.0),
                h.generation
            ));
            return Ok(json!({"installed": false}));
        }
        let skdm = SenderKeyDistributionMessage::try_from(h.skdm.as_slice())?;
        ensure!(
            skdm.distribution_id()?.as_bytes() == &h.dist,
            "distribution ID differs from the key"
        );
        process_sender_key_distribution_message(
            &sender_address(&sender),
            &skdm,
            &mut self.groups.keys.sender_keys,
        )
        .await?;
        let list = self.groups.keys.peers.entry(slot).or_default();
        list.push(PeerKey {
            generation: h.generation,
            dist: h.dist,
            label_key: Bytes(h.label_key.to_vec()),
            installed: now,
            answered: h.answered.iter().map(|x| Bytes(x.to_vec())).collect(),
            epoch: h.epoch,
            ret: Bytes(h.ret.to_vec()),
        });
        self.groups
            .keys
            .marks
            .insert(mark_key, (h.epoch, h.generation));
        // The hand-over is installed: only now may it show that the sender applied a return of
        // mine (specification 10.3.4). It is the same step as the install, so a failure after it
        // takes both back.
        self.record_showing(&group, &sender, &h.answered)?;
        self.gt(format!(
            "key installed from {} in group {}: generation {}",
            super::pair_ops::h4(&sender.0),
            super::pair_ops::h4(&h.group),
            h.generation
        ));
        Ok(json!({"installed": true, "generation": h.generation}))
    }

    /// Sends one group text message as a class-2 envelope through the normal outbox.
    pub(in crate::engine) async fn group_send(
        &mut self,
        group: &str,
        text: &str,
        now: u64,
    ) -> Result<Value> {
        let sent = self
            .group_send_kind(group, KIND_TEXT, text_body(text)?, now)
            .await?;
        let (_, me) = self.group_me()?;
        self.push_chat(
            group,
            GroupMessage {
                id: sent["message"].as_str().unwrap_or_default().to_owned(),
                mine: true,
                sender: member_name(&me),
                text: text.to_owned(),
                created: now,
                envelope: sent["envelope"].as_str().unwrap_or_default().to_owned(),
                acknowledged_at: None,
                hops_left: None,
                unread: false,
                attachment: None,
                reply_to: None,
                reply_quote: None,
                forwarded: false,
                reactions: Vec::new(),
            },
        );
        Ok(sent)
    }

    /// Sends group text with a reply and/or the forwarded mark (`YGM1` kind 4).
    pub(in crate::engine) async fn group_send_extras(
        &mut self,
        group: &str,
        text: &str,
        reply_to: Option<&str>,
        quote: &str,
        forwarded: bool,
        now: u64,
    ) -> Result<Value> {
        let reply = match reply_to {
            Some(t) => Some(crate::extras::Reply {
                target: bytes::unhex(t)?
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("reply target"))?,
                quote: quote.to_owned(),
            }),
            None => None,
        };
        let payload = crate::extras::encode_extras(&crate::extras::Extras {
            forwarded,
            reply,
            text: text.to_owned(),
        })?;
        let sent = self
            .group_send_kind(group, KIND_EXTRAS, payload, now)
            .await?;
        let (_, me) = self.group_me()?;
        self.push_chat(
            group,
            GroupMessage {
                id: sent["message"].as_str().unwrap_or_default().to_owned(),
                mine: true,
                sender: member_name(&me),
                text: text.to_owned(),
                created: now,
                envelope: sent["envelope"].as_str().unwrap_or_default().to_owned(),
                acknowledged_at: None,
                hops_left: None,
                unread: false,
                attachment: None,
                reply_to: reply_to.map(str::to_owned),
                reply_quote: reply_to.map(|_| quote.to_owned()),
                forwarded,
                reactions: Vec::new(),
            },
        );
        Ok(sent)
    }

    /// Sends a reaction to a group message (`YGM1` kind 5); an empty emoji takes mine away.
    pub(in crate::engine) async fn group_react(
        &mut self,
        group: &str,
        target: &str,
        emoji: &str,
        now: u64,
    ) -> Result<Value> {
        let t: [u8; 16] = bytes::unhex(target)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("reaction target"))?;
        let payload = crate::extras::encode_reaction(&t, emoji)?;
        ensure!(
            self.groups
                .keys
                .chats
                .get(group)
                .is_some_and(|c| c.iter().any(|x| x.id == target)),
            "that message is not in this group"
        );
        let sent = self
            .group_send_kind(group, KIND_REACTION, payload, now)
            .await?;
        if let Some(m) = self
            .groups
            .keys
            .chats
            .get_mut(group)
            .and_then(|c| c.iter_mut().find(|x| x.id == target))
        {
            crate::extras::apply_reaction(&mut m.reactions, "me", emoji, now);
        }
        Ok(sent)
    }

    /// Reactions that arrived before the group message `id`, for it to start with.
    fn take_group_pending(
        &mut self,
        group: &str,
        id: &str,
        now: u64,
    ) -> Vec<crate::extras::Reacted> {
        let mut out = Vec::new();
        for p in crate::extras::take_pending(&mut self.pending_reactions, group, id, now) {
            crate::extras::apply_reaction(&mut out, &p.who, &p.emoji, p.at);
        }
        out
    }

    /// Sends a group attachment: its manifest as `YGM1` kind 2 and each piece as its own class-2
    /// envelope under the sender's group label key (group encryption 5a: a piece has no libsignal
    /// layer; the manifest's hash authenticates it). The host has already encrypted and stored the file.
    pub(in crate::engine) async fn group_send_attachment(
        &mut self,
        group: &str,
        manifest: &[u8],
        pieces: &[Vec<u8>],
        now: u64,
    ) -> Result<Value> {
        let m = Yam1::decode(manifest)
            .map_err(|e| anyhow::anyhow!("invalid attachment manifest: {e:?}"))?;
        ensure!(m.equations_hold(), "invalid attachment manifest");
        ensure!(
            m.class == CLASS_SMALL && !pieces.is_empty() && pieces.len() <= 5,
            "an attachment is 1 to 5 pieces"
        );
        let mut total = 0u64;
        for raw in pieces {
            let piece = Piece::decode(raw, OuterKind::Group, false)
                .map_err(|e| anyhow::anyhow!("invalid attachment piece: {e:?}"))?;
            ensure!(
                piece.id == m.id && piece.check_manifest(&m).is_ok(),
                "piece does not match its manifest"
            );
            total += piece.bytes.len() as u64;
        }
        ensure!(total == m.encrypted_size, "pieces do not cover the file");
        ensure!(
            self.outbox.len() + 1 + pieces.len() <= 512
                && self.text_count() + 1 + pieces.len() <= 448,
            "outgoing storage full; retry later"
        );
        let sent = self
            .group_send_kind(group, KIND_ATTACHMENT, manifest.to_vec(), now)
            .await?;
        let (_, me) = self.group_me()?;
        self.push_chat(
            group,
            GroupMessage {
                id: sent["message"].as_str().unwrap_or_default().to_owned(),
                mine: true,
                sender: member_name(&me),
                text: attachment_label(&m),
                created: now,
                envelope: sent["envelope"].as_str().unwrap_or_default().to_owned(),
                acknowledged_at: None,
                hops_left: None,
                attachment: Some(attachment_info(&m)),
                unread: false,
                reply_to: None,
                reply_quote: None,
                forwarded: false,
                reactions: Vec::new(),
            },
        );
        for raw in pieces {
            self.group_queue_piece(group, raw, now)?;
        }
        Ok(sent)
    }

    /// One attachment piece as a class-2 envelope: the outer layer's piece content type over the
    /// piece's own bytes (without its leading content-type byte, which the outer layer adds).
    fn group_queue_piece(&mut self, group: &str, raw: &[u8], now: u64) -> Result<()> {
        let (_, me) = self.group_me()?;
        let own = self
            .groups
            .keys
            .own
            .get(group)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("this group has no sending key yet"))?;
        let gid: [u8; 16] = bytes::decode(group, 16)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("group id"))?;
        let label_key: [u8; 32] = own.label_key.0.as_slice().try_into()?;
        let mut rng = OsRng.unwrap_err();
        let mut nonce = [0u8; outer::NONCE_BYTES];
        rand::Rng::fill(&mut rng, &mut nonce);
        let key = outer_key(&label_key, &gid, &me.0, now);
        let sealed = outer::seal(&key, &nonce, &[], outer::CT_PIECE, &raw[1..]);
        let header = Header {
            class: yap_core::envelope::CLASS_MANY,
            copies: yap_core::envelope::MAX_COPIES_MANY,
            id: pairing::random_token(),
            destination: group_label(&label_key, &gid, outer::hour_of(now)),
            sender_hint: pairing::random_token(),
            created_ms: now,
            expires_ms: now
                .checked_add(MAX_LIFETIME_MS)
                .ok_or_else(|| anyhow::anyhow!("clock overflow"))?,
            hops: yap_core::envelope::MAX_HOPS,
        };
        let envelope = Envelope::new(header, sealed)
            .map_err(|_| anyhow::anyhow!("group piece exceeds the envelope bound"))?;
        self.queue(group, envelope, 6, now)
    }

    /// Sends a signed governance event to the group as `YGM1` kind 3 (the payload is the event).
    pub(in crate::engine) async fn group_send_event(
        &mut self,
        group: &str,
        event: &[u8],
        now: u64,
    ) -> Result<Value> {
        let parsed = yap_groups::Event::decode(event).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        ensure!(
            bytes::encode(&parsed.group.0) == group,
            "the event belongs to another group"
        );
        self.group_send_kind(group, KIND_EVENT, event.to_vec(), now)
            .await
    }

    /// Sends one group message of `kind` with `payload` (the kind's own layout).
    async fn group_send_kind(
        &mut self,
        group: &str,
        kind: u8,
        payload: Vec<u8>,
        now: u64,
    ) -> Result<Value> {
        let (_, me) = self.group_me()?;
        ensure!(
            self.active_member_of(group, &me)?,
            "you are not a member of this group"
        );
        let own = self
            .groups
            .keys
            .own
            .get(group)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("this group has no sending key yet"))?;
        ensure!(
            self.outbox.len() < 512 && self.text_count() < 448,
            "outgoing storage full; retry later"
        );
        let gid: [u8; 16] = bytes::decode(group, 16)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("group id"))?;
        let log = self.groups.log(group)?;
        let mut heads = log.heads();
        heads.truncate(MAX_HEADS);
        let mut id = [0u8; 16];
        let mut rng = OsRng.unwrap_err();
        rand::Rng::fill(&mut rng, &mut id);
        let plain = Ygm {
            creation: now,
            kind,
            group: gid,
            sender: me.0,
            id,
            dist: own.dist,
            heads,
            payload,
        }
        .encode();
        let skm = group_encrypt(
            &mut self.groups.keys.sender_keys,
            &sender_address(&me),
            Uuid::from_bytes(own.dist),
            &plain,
            &mut rng,
        )
        .await?;
        let label_key: [u8; 32] = own.label_key.0.as_slice().try_into()?;
        let mut nonce = [0u8; outer::NONCE_BYTES];
        rand::Rng::fill(&mut rng, &mut nonce);
        let key = outer_key(&label_key, &gid, &me.0, now);
        let sealed = outer::seal(&key, &nonce, &[], outer::CT_MESSAGE, skm.serialized());
        let envelope_id = pairing::random_token();
        let header = Header {
            class: yap_core::envelope::CLASS_MANY,
            copies: yap_core::envelope::MAX_COPIES_MANY,
            id: envelope_id,
            destination: group_label(&label_key, &gid, outer::hour_of(now)),
            sender_hint: pairing::random_token(),
            created_ms: now,
            expires_ms: now
                .checked_add(MAX_LIFETIME_MS)
                .ok_or_else(|| anyhow::anyhow!("clock overflow"))?,
            hops: yap_core::envelope::MAX_HOPS,
        };
        let envelope = Envelope::new(header, sealed)
            .map_err(|_| anyhow::anyhow!("group message exceeds the envelope bound"))?;
        // The group's id stands in for the contact: it ties the row to the group and the
        // ordinary outbox rules (limits, resend, acknowledgement) apply unchanged.
        self.gt(format!(
            "group message queued: kind {kind} group {} generation {} id {} ({} bytes)",
            super::pair_ops::h4(&gid),
            own.generation,
            super::pair_ops::h4(&id),
            envelope.ciphertext().len()
        ));
        self.queue(group, envelope, 1, now)?;
        Ok(json!({"message": bytes::hex(&id), "envelope": bytes::hex(&envelope_id)}))
    }

    /// The generations of `member`'s key held for `group`, oldest first (for tests and the view).
    pub fn group_key_generations(&self, group: &str, member_hex: &str) -> Vec<u32> {
        self.groups
            .keys
            .peers
            .get(&format!("{group}:{member_hex}"))
            .map(|l| l.iter().map(|k| k.generation).collect())
            .unwrap_or_default()
    }

    /// A removed member's keys go at once: their label entries, sender keys and generations.
    pub(in crate::engine) fn drop_removed_keys(&mut self, group: &str) -> Result<()> {
        let Some(gid) = bytes::decode(group, 16)
            .ok()
            .and_then(|b| <[u8; 16]>::try_from(b).ok())
        else {
            return Ok(());
        };
        let Some(state) = self.groups.state_of(&GroupId(gid))? else {
            return Ok(());
        };
        let prefix = format!("{group}:");
        let gone: Vec<String> = self
            .groups
            .keys
            .peers
            .keys()
            .filter(|slot| slot.starts_with(&prefix))
            .filter(|slot| {
                hex_to_32(&slot[prefix.len()..])
                    .map(|m| !state.is_active(&MemberKey(m)))
                    .unwrap_or(true)
            })
            .cloned()
            .collect();
        for slot in gone {
            let member = slot[prefix.len()..].to_owned();
            self.groups.keys.peers.remove(&slot);
            // Their returns, marks and held hand-overs go with them: a later stay starts afresh.
            self.groups.keys.applied.remove(&slot);
            self.groups.keys.rotated_at.remove(&slot);
            self.groups
                .keys
                .marks
                .retain(|k, _| !k.starts_with(&format!("{slot}:")));
            self.groups
                .keys
                .held_for_return
                .retain(|h| !(h.group == group && h.member == member));
            // They start from nothing if they come back: no inbox key of theirs, nothing handed.
            self.groups.pieces.theirs.remove(&slot);
            self.groups.pieces.handed.remove(&slot);
            self.groups
                .keys
                .sender_keys
                .0
                .retain(|k, _| !k.starts_with(&format!("{member}:")));
        }
        Ok(())
    }

    /// Old generations: kept 24 hours after the next one was installed (gone at exactly that
    /// time) and no more than 8 in all; their sender-key records go with them.
    pub(in crate::engine) fn prune_group_keys(&mut self, now: u64) {
        let mut dead: Vec<(String, [u8; 16])> = Vec::new();
        for (slot, list) in self.groups.keys.peers.iter_mut() {
            let member = slot
                .split_once(':')
                .map(|(_, m)| m.to_owned())
                .unwrap_or_default();
            list.sort_by_key(|k| k.generation);
            let installed: Vec<u64> = list.iter().map(|k| k.installed).collect();
            let mut keep = Vec::new();
            for (i, k) in list.iter().enumerate() {
                let superseded = installed.get(i + 1).copied();
                if superseded.is_some_and(|t| now >= t.saturating_add(RETENTION_MS)) {
                    dead.push((member.clone(), k.dist));
                } else {
                    keep.push(k.clone());
                }
            }
            while keep.len() > MAX_GENERATIONS {
                let k = keep.remove(0);
                dead.push((member.clone(), k.dist));
            }
            *list = keep;
        }
        for (member, dist) in dead {
            self.groups
                .keys
                .sender_keys
                .0
                .remove(&format!("{member}:{}", Uuid::from_bytes(dist)));
        }
        self.groups.keys.peers.retain(|_, l| !l.is_empty());
    }

    fn push_chat(&mut self, group: &str, m: GroupMessage) {
        let chat = self.groups.keys.chats.entry(group.to_owned()).or_default();
        chat.push(m);
        if chat.len() > CHAT_MAX {
            chat.remove(0);
        }
    }

    /// Every held key whose group label, for some hour in the 27-hour window, equals `label`.
    fn label_matches(
        &self,
        label: &[u8; 16],
        now: u64,
    ) -> Result<Vec<(String, MemberKey, PeerKey, u64)>> {
        let this_hour = outer::hour_of(now);
        let mut found: Vec<(String, MemberKey, PeerKey, u64)> = Vec::new();
        for (slot, keys) in &self.groups.keys.peers {
            let (group, member_hex) = slot.split_once(':').unwrap();
            let gid: [u8; 16] = bytes::decode(group, 16)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("group id"))?;
            for k in keys {
                let lk: [u8; 32] = k.label_key.0.as_slice().try_into()?;
                for hour in this_hour.saturating_sub(25)..=this_hour + 1 {
                    if &group_label(&lk, &gid, hour) == label {
                        // A label resolves to one triple, and a lookup that finds one is then
                        // validated, not trusted: the key must be bound to the member's
                        // effective return now (specification 10.2).
                        if !self.peer_key_is_current(group, &MemberKey(hex_to_32(member_hex)?), k) {
                            continue;
                        }
                        found.push((
                            group.to_owned(),
                            MemberKey(hex_to_32(member_hex)?),
                            k.clone(),
                            hour,
                        ));
                    }
                }
            }
        }
        Ok(found)
    }

    /// Does this class-2 envelope carry a label of a group this phone holds a key for? The host
    /// asks before it tells the carrier the envelope is for this phone.
    pub fn group_label_known(&self, raw: &[u8], now: u64) -> Result<Value> {
        let Ok(envelope) = Envelope::decode(raw) else {
            return Ok(json!({"known": false}));
        };
        let header = envelope.header();
        if header.class == yap_core::envelope::CLASS_ONE {
            // A piece addressed by label to one of my groups' members (not my contact route).
            // Or a message to one of my contacts, addressed by the hour's rotating label.
            let known = !self.incoming_matches(&header, now).is_empty()
                || (header.destination != self.route
                    && !self.piece_matches(&header.destination, now)?.is_empty());
            return Ok(json!({"known": known}));
        }
        if header.class != yap_core::envelope::CLASS_MANY {
            return Ok(json!({"known": false}));
        }
        let found = self.label_matches(&header.destination, now)?;
        Ok(json!({"known": !found.is_empty() && found.len() <= 4}))
    }

    /// A class-2 envelope arrived. Finds the sender by label over every active member's held
    /// generations (27 hours), opens the outer layer, decrypts and applies the checks. Anything
    /// that fails changes nothing and is reported as dropped.
    pub(in crate::engine) async fn group_receive(
        &mut self,
        envelope: &Envelope,
        now: u64,
    ) -> Result<Value> {
        let header = envelope.header();
        ensure!(
            header.expires_ms > now && header.created_ms <= now.saturating_add(MAX_FUTURE_MS),
            "envelope expired or future-dated"
        );
        let (_, me) = self.group_me()?;
        let found = self.label_matches(&header.destination, now)?;
        self.gt(format!(
            "group message received: label {}, {} bytes, {} key match(es)",
            super::pair_ops::h4(&header.destination),
            envelope.ciphertext().len(),
            found.len()
        ));
        ensure!(
            !found.is_empty() && found.len() <= 4,
            "no matching group label"
        );
        for (group, sender, key, _hour) in found {
            let gid: [u8; 16] = bytes::decode(&group, 16)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("group id"))?;
            let lk: [u8; 32] = key.label_key.0.as_slice().try_into()?;
            let okey = outer_key(&lk, &gid, &sender.0, header.created_ms);
            let Ok((content_type, skm)) =
                outer::open(&okey, &[], outer::KIND_GROUP, false, envelope.ciphertext())
            else {
                self.gt(format!(
                    "group message: key of {} did not open the outer layer",
                    super::pair_ops::h4(&sender.0)
                ));
                continue;
            };
            if content_type == outer::CT_PIECE {
                // An attachment piece: no libsignal layer; the manifest's hash decides its worth.
                ensure!(
                    sender != me && self.active_member_of(&group, &sender)?,
                    "the sender is not an active member"
                );
                ensure!(
                    group_label(&lk, &gid, outer::hour_of(header.created_ms)) == header.destination,
                    "label does not match the creation time"
                );
                ensure!(
                    self.covering_removals(&group, &sender, &key).is_none(),
                    "no pieces are accepted under a replaced generation"
                );
                let mut raw = vec![outer::CT_PIECE];
                raw.extend_from_slice(&skm);
                let piece = Piece::decode(&raw, OuterKind::Group, false)
                    .map_err(|e| anyhow::anyhow!("invalid attachment piece: {e:?}"))?;
                return Ok(json!({"group": group, "duplicate": false,
                    "attachment": {"type":"piece","contact":group,"id":bytes::hex(&piece.id),
                    "offset":piece.offset,"total":piece.total,"bytes":bytes::encode(&piece.bytes)}}));
            }
            // Decrypt on a copy of the sender-key store so a refused message advances nothing.
            let mut keys = self.groups.keys.sender_keys.clone();
            let plain = match group_decrypt(&skm, &mut keys, &sender_address(&sender)).await {
                Ok(p) => p,
                Err(e) => {
                    self.gt(format!(
                        "group message: sender-key decrypt from {} generation {} failed: {e}",
                        super::pair_ops::h4(&sender.0),
                        key.generation
                    ));
                    continue;
                }
            };
            let m = Ygm::decode(&plain)?;
            self.gt(format!(
                "group message decrypted from {}: kind {} generation {}",
                super::pair_ops::h4(&sender.0),
                m.kind,
                key.generation
            ));
            ensure!(
                m.group == gid && m.sender == sender.0 && m.dist == key.dist,
                "header does not match how the message was received"
            );
            ensure!(
                m.creation == header.created_ms
                    && m.creation <= now.saturating_add(MAX_FUTURE_MS)
                    && now < m.creation.saturating_add(MAX_AGE_MS),
                "creation time out of range"
            );
            ensure!(
                group_label(&lk, &gid, outer::hour_of(m.creation)) == header.destination,
                "label does not match the creation time"
            );
            ensure!(
                sender != me && self.active_member_of(&group, &sender)?,
                "the sender is not an active member"
            );
            if let Some(cover) = self.covering_removals(&group, &sender, &key) {
                // A key change that answered removals replaced this generation: only that
                // removal's evidence is accepted under it.
                ensure!(
                    m.kind == KIND_EVENT,
                    "only removal evidence is accepted under a replaced generation"
                );
                self.groups.keys.sender_keys = keys;
                return self
                    .old_generation_evidence(
                        &group,
                        &sender,
                        key.generation,
                        cover,
                        &m.payload,
                        now,
                    )
                    .await;
            }
            if m.kind == KIND_EVENT {
                // One signed governance event: the log's own rules decide what it is worth.
                self.groups.keys.sender_keys = keys;
                let taken = self.group_event(&m.payload, now)?;
                ensure!(
                    bytes::encode(&gid) == taken["group"].as_str().unwrap_or(&group)
                        || taken["parked"] == true,
                    "event is for another group"
                );
                return Ok(json!({"group": group, "event": true}));
            }
            if m.kind == KIND_ATTACHMENT {
                let y = Yam1::decode(&m.payload)
                    .map_err(|e| anyhow::anyhow!("invalid attachment manifest: {e:?}"))?;
                ensure!(y.equations_hold(), "invalid attachment manifest");
                let id = bytes::hex(&m.id);
                if self
                    .groups
                    .keys
                    .chats
                    .get(&group)
                    .is_some_and(|c| c.iter().any(|x| x.id == id))
                {
                    return Ok(json!({"duplicate": true}));
                }
                self.groups.keys.sender_keys = keys;
                let attach_reactions = self.take_group_pending(&group, &id, now);
                self.push_chat(
                    &group,
                    GroupMessage {
                        id: id.clone(),
                        mine: false,
                        sender: member_name(&sender),
                        text: attachment_label(&y),
                        created: m.creation,
                        envelope: String::new(),
                        acknowledged_at: None,
                        hops_left: Some(header.hops),
                        attachment: Some(attachment_info(&y)),
                        unread: true,
                        reply_to: None,
                        reply_quote: None,
                        forwarded: false,
                        reactions: attach_reactions,
                    },
                );
                return Ok(json!({"group": group, "duplicate": false,
                    "attachment": {"type":"manifest","contact":group,"id":bytes::hex(&y.id),
                    "kind":y.kind,"plaintext":y.plaintext_size,"encrypted":y.encrypted_size,
                    "segments":y.segments,"manifest":bytes::encode(&m.payload),
                    "message":id,"created":m.creation}}));
            }
            if m.kind == KIND_REACTION {
                let r = crate::extras::decode_reaction(&m.payload)?;
                self.groups.keys.sender_keys = keys;
                let target = bytes::hex(&r.target);
                let who = member_name(&sender);
                let applied = self
                    .groups
                    .keys
                    .chats
                    .get_mut(&group)
                    .and_then(|c| c.iter_mut().find(|x| x.id == target));
                if let Some(msg) = applied {
                    let before = msg
                        .reactions
                        .iter()
                        .find(|x| x.who == who)
                        .map(|x| x.emoji.clone());
                    crate::extras::apply_reaction(&mut msg.reactions, &who, &r.emoji, m.creation);
                    let after = msg
                        .reactions
                        .iter()
                        .find(|x| x.who == who)
                        .map(|x| x.emoji.clone());
                    let notify = before != after && after.is_some() && msg.mine;
                    return Ok(json!({"group": group, "duplicate": false, "reaction":
                        {"type":"reaction","chat":group,"target":target,"emoji":r.emoji,"applied":true,"notify":notify}}));
                }
                crate::extras::hold_pending(
                    &mut self.pending_reactions,
                    crate::extras::Pending {
                        chat: group.clone(),
                        target: target.clone(),
                        who,
                        emoji: r.emoji.clone(),
                        at: m.creation,
                        received: now,
                    },
                    now,
                );
                return Ok(json!({"group": group, "duplicate": false, "reaction":
                    {"type":"reaction","chat":group,"target":target,"emoji":r.emoji,"applied":false,"notify":false}}));
            }
            ensure!(
                m.kind == KIND_TEXT || m.kind == KIND_EXTRAS,
                "only group text, attachments, reactions and events are handled"
            );
            let (text, extras) = if m.kind == KIND_EXTRAS {
                let e = crate::extras::decode_extras(&m.payload)?;
                (e.text.clone(), Some(e))
            } else {
                (read_text(&m.payload)?, None)
            };
            let id = bytes::hex(&m.id);
            if self
                .groups
                .keys
                .chats
                .get(&group)
                .is_some_and(|c| c.iter().any(|x| x.id == id))
            {
                return Ok(json!({"duplicate": true}));
            }
            self.groups.keys.sender_keys = keys;
            let reactions = self.take_group_pending(&group, &id, now);
            self.push_chat(
                &group,
                GroupMessage {
                    id,
                    mine: false,
                    sender: member_name(&sender),
                    text,
                    created: m.creation,
                    envelope: String::new(),
                    acknowledged_at: None,
                    hops_left: Some(header.hops),
                    unread: true,
                    attachment: None,
                    reply_to: extras
                        .as_ref()
                        .and_then(|e| e.reply.as_ref().map(|r| bytes::hex(&r.target))),
                    reply_quote: extras
                        .as_ref()
                        .and_then(|e| e.reply.as_ref().map(|r| r.quote.clone())),
                    forwarded: extras.as_ref().is_some_and(|e| e.forwarded),
                    reactions,
                },
            );
            return Ok(json!({"group": group, "duplicate": false}));
        }
        self.gt("group message: no held key opened it".into());
        bail!("no key opened the message")
    }

    /// A carrier accepted the envelope this group message went out in.
    pub(in crate::engine) fn group_message_accepted(&mut self, envelope: &str, now: u64) {
        for chat in self.groups.keys.chats.values_mut() {
            for m in chat.iter_mut() {
                if m.mine && m.envelope == envelope && m.acknowledged_at.is_none() {
                    m.acknowledged_at = Some(now);
                }
            }
        }
    }

    /// Deletes one message from this phone's copy of a group chat. Nothing is sent.
    /// Returns `None` if there was no such message, else the ids of the attachment files it held.
    pub(in crate::engine) fn group_delete_message(
        &mut self,
        group: &str,
        id: &str,
    ) -> Option<Vec<String>> {
        let chat = self.groups.keys.chats.get_mut(group)?;
        let at = chat.iter().position(|m| m.id == id)?;
        let gone = chat.remove(at);
        Some(gone.attachment.into_iter().map(|a| a.id).collect())
    }

    /// Empties this phone's copy of a group chat. Nothing is sent and the group is untouched.
    /// Returns the ids of the attachment files the messages held.
    pub(in crate::engine) fn group_clear_chat(&mut self, group: &str) -> Vec<String> {
        self.groups
            .keys
            .chats
            .remove(group)
            .into_iter()
            .flatten()
            .filter_map(|m| m.attachment.map(|a| a.id))
            .collect()
    }

    /// Marks every message of a group as read.
    pub(in crate::engine) fn group_mark_read(&mut self, group: &str) {
        if let Some(chat) = self.groups.keys.chats.get_mut(group) {
            chat.iter_mut().for_each(|m| m.unread = false);
        }
    }

    pub(in crate::engine) fn group_unread_view(&self) -> Value {
        json!(
            self.groups
                .keys
                .chats
                .iter()
                .map(|(g, c)| (g.clone(), json!(c.iter().filter(|m| m.unread).count())))
                .collect::<serde_json::Map<_, _>>()
        )
    }

    pub(in crate::engine) fn group_chats_view(&self) -> Value {
        json!(
            self.groups
                .keys
                .chats
                .iter()
                .map(|(g, c)| (g.clone(), json!(c)))
                .collect::<serde_json::Map<_, _>>()
        )
    }
}

pub(super) fn hex_to_32(text: &str) -> Result<[u8; 32]> {
    ensure!(
        text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()),
        "member key must be 64 hex characters"
    );
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16)?;
    }
    Ok(out)
}
