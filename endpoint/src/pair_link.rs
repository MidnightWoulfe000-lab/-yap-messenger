//! Gate 4 (B8) state machines for `docs/proposals/encrypted-pairing.md` sections 2-3:
//! the `PAIR_DATA` application messages `01`-`05` and their phase table, the
//! `Yap pairing confirm v2` signed bytes, the starting-week rule, `PAIR_FIND`
//! dispatch with its bounds, queue hand-off and the saved resume state.
//!
//! `PAIR_DATA` types `06` and `07` (group join, stage 7) are carried here too.
//! Moved from `experiments/noise-pairing/src/pair.rs` (gate 4) in integration stage 2.
//!
//! Test code only: not linked into the app, not reviewed. The signature itself is
//! libsignal's identity signing and is NOT run here, only the bytes it would sign.
//! Where the proposal is silent the code does not choose; see README "Open questions".

use sha2::{Digest, Sha256};

// ---------------------------------------------------------------- application messages

pub const BUNDLE_LEN: usize = 1_883;
pub const NAME_MAX: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    /// `01`
    Bundle { bundle: Vec<u8>, name: String },
    /// `02`
    Secret { secret: [u8; 32], week: u64 },
    /// `03`: the `YPC1` record, 101 bytes: tag `YPC1`, signer identity (33), signature (64)
    /// (matches `endpoint/src/pairing.rs`, approved answer Q4).
    Confirm {
        identity: [u8; 33],
        signature: [u8; 64],
    },
    /// `04`: the exact cached kind 03 bytes.
    Bootstrap(Vec<u8>),
    /// `05`: the exact cached kind 04 bytes.
    BootstrapReply(Vec<u8>),
    /// `06` group invitation: one serialised libsignal message (type byte 2 or 3, then library
    /// bytes); the 2-byte length covers all of it.
    Invitation(Vec<u8>),
    /// `07` join request, same nesting.
    JoinRequest(Vec<u8>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum BadMsg {
    Empty,
    UnknownType(u8),
    Truncated,
    Trailing,
    BundleLength,
    NameTooLong,
    NameNotUtf8,
    /// A `03` whose record does not start with `YPC1`.
    ConfirmTag,
    /// A `04` or `05` with a zero length (approved answer Q5).
    EmptyBootstrap,
    /// A `06`/`07` whose libsignal message is empty.
    EmptyMessage,
    /// A `06`/`07` whose first byte is not the libsignal message type 2 or 3.
    LibsignalType(u8),
    /// Encode side only: a body that cannot carry a 2-byte length.
    TooLong,
}

fn put_len(v: &mut Vec<u8>, n: usize) -> Result<(), BadMsg> {
    v.extend_from_slice(&u16::try_from(n).map_err(|_| BadMsg::TooLong)?.to_be_bytes());
    Ok(())
}

impl Msg {
    pub fn type_byte(&self) -> u8 {
        match self {
            Msg::Bundle { .. } => 0x01,
            Msg::Secret { .. } => 0x02,
            Msg::Confirm { .. } => 0x03,
            Msg::Bootstrap(_) => 0x04,
            Msg::BootstrapReply(_) => 0x05,
            Msg::Invitation(_) => 0x06,
            Msg::JoinRequest(_) => 0x07,
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, BadMsg> {
        let mut v = vec![self.type_byte()];
        match self {
            Msg::Bundle { bundle, name } => {
                if bundle.len() != BUNDLE_LEN {
                    return Err(BadMsg::BundleLength);
                }
                if name.len() > NAME_MAX {
                    return Err(BadMsg::NameTooLong);
                }
                put_len(&mut v, bundle.len())?;
                v.extend_from_slice(bundle);
                put_len(&mut v, name.len())?;
                v.extend_from_slice(name.as_bytes());
            }
            Msg::Secret { secret, week } => {
                v.extend_from_slice(secret);
                v.extend_from_slice(&week.to_be_bytes());
            }
            Msg::Confirm {
                identity,
                signature,
            } => {
                v.extend_from_slice(b"YPC1");
                v.extend_from_slice(identity);
                v.extend_from_slice(signature);
            }
            Msg::Bootstrap(b) | Msg::BootstrapReply(b) => {
                if b.is_empty() {
                    return Err(BadMsg::EmptyBootstrap);
                }
                put_len(&mut v, b.len())?;
                v.extend_from_slice(b);
            }
            Msg::Invitation(b) | Msg::JoinRequest(b) => {
                check_libsignal(b)?;
                put_len(&mut v, b.len())?;
                v.extend_from_slice(b);
            }
        }
        // One Noise transport message carries one application message.
        if v.len() > crate::noise_link::MAX_TRANSPORT_PLAINTEXT {
            return Err(BadMsg::TooLong);
        }
        Ok(v)
    }

    pub fn decode(b: &[u8]) -> Result<Msg, BadMsg> {
        let (&t, rest) = b.split_first().ok_or(BadMsg::Empty)?;
        let mut r = Rd(rest);
        let m = match t {
            0x01 => {
                let bl = r.u16()? as usize;
                if bl != BUNDLE_LEN {
                    return Err(BadMsg::BundleLength);
                }
                let bundle = r.take(bl)?.to_vec();
                let nl = r.u16()? as usize;
                if nl > NAME_MAX {
                    return Err(BadMsg::NameTooLong);
                }
                let name = std::str::from_utf8(r.take(nl)?)
                    .map_err(|_| BadMsg::NameNotUtf8)?
                    .to_string();
                Msg::Bundle { bundle, name }
            }
            0x02 => Msg::Secret {
                secret: r.take(32)?.try_into().unwrap(),
                week: u64::from_be_bytes(r.take(8)?.try_into().unwrap()),
            },
            0x03 => {
                if r.take(4)? != b"YPC1" {
                    return Err(BadMsg::ConfirmTag);
                }
                Msg::Confirm {
                    identity: r.take(33)?.try_into().unwrap(),
                    signature: r.take(64)?.try_into().unwrap(),
                }
            }
            0x06 | 0x07 => {
                let n = r.u16()? as usize;
                let body = r.take(n)?.to_vec();
                check_libsignal(&body)?;
                if t == 0x06 {
                    Msg::Invitation(body)
                } else {
                    Msg::JoinRequest(body)
                }
            }
            0x04 | 0x05 => {
                let n = r.u16()? as usize;
                if n == 0 {
                    return Err(BadMsg::EmptyBootstrap);
                }
                let body = r.take(n)?.to_vec();
                if t == 0x04 {
                    Msg::Bootstrap(body)
                } else {
                    Msg::BootstrapReply(body)
                }
            }
            other => return Err(BadMsg::UnknownType(other)),
        };
        if !r.0.is_empty() {
            return Err(BadMsg::Trailing);
        }
        Ok(m)
    }
}

/// The existing ciphertext form of the endpoint contract: first byte the libsignal message
/// type (`2` established, `3` prekey); anything else, or nothing, is refused.
fn check_libsignal(b: &[u8]) -> Result<(), BadMsg> {
    match b.first() {
        None => Err(BadMsg::EmptyMessage),
        Some(2) | Some(3) => Ok(()),
        Some(&other) => Err(BadMsg::LibsignalType(other)),
    }
}

struct Rd<'a>(&'a [u8]);
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], BadMsg> {
        if self.0.len() < n {
            return Err(BadMsg::Truncated);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u16(&mut self) -> Result<u16, BadMsg> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
}

// ---------------------------------------------------------------- phase table

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Initiator,
    Responder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// The original handshake link: all of `01`-`05` in their phases.
    Original,
    /// A resumed link: only an exact repeat of `03`, then `04` and `05`.
    Resumed,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Accepted,
    /// An exact repeat of something already accepted: changes nothing.
    Repeat,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Abort {
    WrongRole(u8),
    OutOfPhase(u8),
    Duplicate(u8),
    /// A repeat that is not byte-identical to what was accepted.
    DifferentRepeat(u8),
    /// `06`/`07` in an attempt that is not a group join.
    NotGroupJoin(u8),
    /// The YGJ1 kind inside does not match the Noise type (06 holds kind 2, 07 kind 1).
    WrongYgj(u8),
    Dead,
}

/// A refusal that leaves the attempt alive (the text says "refused", not "aborts").
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A second `06`, or a `07`, for a group other than the bound one (only after binding).
    ChangedGroup,
    /// A second `07` that is not the same request.
    DifferentRequest,
    /// The `JoinRequest` candidate key is not the paired peer's identity.
    CandidateNotPeer,
}

#[derive(Debug, PartialEq, Eq)]
pub enum GroupError {
    Abort(Abort),
    Refused(Refusal),
}

/// Group-join state of one attempt, saved with it (approved text: encrypted-pairing section 3,
/// "Group join over this link"). The role comes from who showed the group QR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupJoin {
    pub inviter: bool,
    /// The paired peer's 33-byte identity key (the `JoinRequest` candidate must equal it
    /// without the leading `0x05`).
    pub peer_identity: [u8; 33],
    /// The inviter knows the group from QR time; the joiner is "not yet bound" until the
    /// first accepted `06`.
    pub bound: Option<[u8; 16]>,
    /// Inviter: a `06` was sent. (Joiner: unused.)
    pub invited_sent: bool,
    /// Inviter: the accepted `07` request bytes (the signed `JoinRequest`).
    pub request: Option<Vec<u8>>,
}

/// What one phone has received and sent. The proposal's rule for any mismatch is
/// "aborts the attempt", so after the first `Err` this is dead.
#[derive(Clone, Debug)]
pub struct Phase {
    role: Role,
    link: Link,
    dead: bool,
    got_bundle: Option<Vec<u8>>,
    got_secret: Option<Vec<u8>>,
    got_confirm: Option<Vec<u8>>,
    got_bootstrap: Option<Vec<u8>>,
    got_reply: Option<Vec<u8>>,
    sent_bundle: bool,
    sent_secret: bool,
    sent_confirm: bool,
    sent_bootstrap: bool,
    /// Both confirmations valid (set by `confirmed()` after the signatures are checked).
    confirmed: bool,
    group: Option<GroupJoin>,
    /// Initiator: `05` received. Responder: `05` sent. (Bootstrap complete.)
    boot_done: bool,
}

impl Phase {
    pub fn new(role: Role, link: Link) -> Phase {
        Phase {
            role,
            link,
            dead: false,
            got_bundle: None,
            got_secret: None,
            got_confirm: None,
            got_bootstrap: None,
            got_reply: None,
            sent_bundle: false,
            sent_secret: false,
            sent_confirm: false,
            sent_bootstrap: false,
            confirmed: false,
            group: None,
            boot_done: false,
        }
    }

    /// A resumed attempt starts already Confirmed (it is only resumed from Confirmed on).
    /// `peer_confirmation` is the peer's `03` saved before the restart (approved answer Q10):
    /// after a restart only an exact repeat of it is accepted.
    pub fn resumed(role: Role, peer_confirmation: &Msg) -> Phase {
        let mut p = Phase::new(role, Link::Resumed);
        assert!(matches!(peer_confirmation, Msg::Confirm { .. }));
        p.got_confirm = Some(
            peer_confirmation
                .encode()
                .expect("a saved confirmation encodes"),
        );
        p.confirmed = true;
        p.sent_confirm = true;
        p.sent_bundle = true;
        p.sent_secret = role == Role::Initiator;
        p
    }

    /// Mark this attempt as a group join (set at QR time, or restored from saved state).
    pub fn with_group_join(mut self, g: GroupJoin) -> Phase {
        self.group = Some(g);
        self
    }

    pub fn group_join(&self) -> Option<&GroupJoin> {
        self.group.as_ref()
    }

    /// A phone restored after Ready has completed its bootstrap already.
    pub fn with_bootstrap_done(mut self) -> Phase {
        self.boot_done = true;
        self
    }

    pub fn is_dead(&self) -> bool {
        self.dead
    }

    pub fn confirmed(&self) -> bool {
        self.confirmed
    }

    /// Record that this phone sent a message (the sender's own phase checks).
    pub fn sent(&mut self, m: &Msg) -> Result<(), Abort> {
        let t = m.type_byte();
        let bad = match m {
            Msg::Bundle { .. } => self.sent_bundle || self.link == Link::Resumed,
            // Initiator only, once, after it has received the responder's `01`.
            Msg::Secret { .. } => {
                self.role != Role::Initiator || self.sent_secret || self.got_bundle.is_none()
            }
            Msg::Confirm { .. } => {
                !(self.sent_bundle && self.got_bundle.is_some())
                    || self.sent_confirm
                    || (self.role == Role::Responder && self.got_secret.is_none())
            }
            Msg::Bootstrap(_) => self.role != Role::Initiator || !self.confirmed,
            Msg::BootstrapReply(_) => self.role != Role::Responder || self.got_bootstrap.is_none(),
            // 06: the inviter of a group join, after the bootstrap completed, for its own group.
            Msg::Invitation(_) => {
                !self.boot_done || !matches!(&self.group, Some(g) if g.inviter && g.bound.is_some())
            }
            // 07: the joiner, after it accepted a 06 (so it is bound).
            Msg::JoinRequest(_) => {
                !self.boot_done
                    || !matches!(&self.group, Some(g) if !g.inviter && g.bound.is_some())
            }
        };
        if bad {
            self.dead = true;
            return Err(Abort::OutOfPhase(t));
        }
        match m {
            Msg::Bundle { .. } => self.sent_bundle = true,
            Msg::Secret { .. } => self.sent_secret = true,
            Msg::Confirm { .. } => self.sent_confirm = true,
            Msg::Bootstrap(_) => self.sent_bootstrap = true,
            Msg::BootstrapReply(_) => self.boot_done = true,
            Msg::Invitation(_) => {
                if let Some(g) = self.group.as_mut() {
                    g.invited_sent = true;
                }
            }
            Msg::JoinRequest(_) => {}
        }
        Ok(())
    }

    /// The caller has checked both signatures; Confirmed is reached.
    pub fn mark_confirmed(&mut self) -> Result<(), Abort> {
        if self.got_confirm.is_none() || !self.sent_confirm {
            self.dead = true;
            return Err(Abort::OutOfPhase(0x03));
        }
        self.confirmed = true;
        Ok(())
    }

    /// Receive one decoded application message.
    pub fn receive(&mut self, m: &Msg) -> Result<Outcome, Abort> {
        if self.dead {
            return Err(Abort::Dead);
        }
        let r = self.receive_inner(m);
        if r.is_err() {
            self.dead = true;
        }
        r
    }

    fn receive_inner(&mut self, m: &Msg) -> Result<Outcome, Abort> {
        let t = m.type_byte();
        if matches!(t, 0x06 | 0x07) {
            // These carry a libsignal message; use `receive_group` with its decrypted plaintext.
            return Err(Abort::OutOfPhase(t));
        }
        let bytes = m.encode().map_err(|_| Abort::OutOfPhase(t))?;
        // Role: a responder never sends 02 or 04, an initiator never sends 05.
        match (self.role, t) {
            (Role::Initiator, 0x02) | (Role::Initiator, 0x04) | (Role::Responder, 0x05) => {
                return Err(Abort::WrongRole(t));
            }
            _ => {}
        }
        // On a resumed link only 03 (exact repeat), 04 and 05 are accepted.
        if self.link == Link::Resumed && !matches!(t, 0x03..=0x05) {
            return Err(Abort::OutOfPhase(t));
        }
        let slot_ready = match t {
            // 01: first thing, once per side.
            0x01 => {
                self.got_bundle.is_none() && self.got_secret.is_none() && self.got_confirm.is_none()
            }
            // 02: after 01 (the initiator sends it after receiving the responder's 01).
            0x02 => self.got_bundle.is_some(),
            // 03: after both 01 and 02 (the initiator has sent the secret; the responder has received it).
            0x03 => {
                self.got_bundle.is_some()
                    && match self.role {
                        Role::Initiator => self.sent_secret,
                        Role::Responder => self.got_secret.is_some(),
                    }
            }
            // 04: after Confirmed.
            0x04 => self.confirmed,
            // 05: after the responder accepted 04, which the initiator knows once it sent 04.
            0x05 => self.confirmed && self.sent_bootstrap,
            _ => unreachable!(),
        };
        let slot = match t {
            0x01 => &mut self.got_bundle,
            0x02 => &mut self.got_secret,
            0x03 => &mut self.got_confirm,
            0x04 => &mut self.got_bootstrap,
            _ => &mut self.got_reply,
        };
        if let Some(old) = slot {
            // Only 03, 04, 05 may repeat, and only as exact repeats.
            return if matches!(t, 0x03..=0x05) {
                if *old == bytes {
                    Ok(Outcome::Repeat)
                } else {
                    Err(Abort::DifferentRepeat(t))
                }
            } else {
                Err(Abort::Duplicate(t))
            };
        }
        if !slot_ready {
            return Err(Abort::OutOfPhase(t));
        }
        *slot = Some(bytes);
        if t == 0x05 && self.role == Role::Initiator {
            self.boot_done = true;
        }
        Ok(Outcome::Accepted)
    }

    /// Receive a `06` or `07` whose libsignal message has been decrypted to `plaintext` (the
    /// YGJ1 bytes, directly). `candidate` is the `JoinRequest`'s candidate member key (for `07`),
    /// which the caller reads from the signed request. Aborts kill the attempt; refusals do not.
    pub fn receive_group(
        &mut self,
        m: &Msg,
        plaintext: &Ygj1,
        candidate: Option<&[u8; 32]>,
    ) -> Result<Outcome, GroupError> {
        if self.dead {
            return Err(GroupError::Abort(Abort::Dead));
        }
        match self.receive_group_inner(m, plaintext, candidate) {
            Err(GroupError::Abort(a)) => {
                self.dead = true;
                Err(GroupError::Abort(a))
            }
            other => other,
        }
    }

    fn receive_group_inner(
        &mut self,
        m: &Msg,
        pt: &Ygj1,
        candidate: Option<&[u8; 32]>,
    ) -> Result<Outcome, GroupError> {
        use GroupError::{Abort as A, Refused as R};
        let t = m.type_byte();
        let (is06, body) = match m {
            Msg::Invitation(b) => (true, b),
            Msg::JoinRequest(b) => (false, b),
            _ => return Err(A(Abort::OutOfPhase(t))),
        };
        check_libsignal(body).map_err(|_| A(Abort::OutOfPhase(t)))?;
        let Some(g) = self.group.as_mut() else {
            return Err(A(Abort::NotGroupJoin(t)));
        };
        // 06 goes inviter -> joiner, 07 joiner -> inviter.
        if (is06 && g.inviter) || (!is06 && !g.inviter) {
            return Err(A(Abort::WrongRole(t)));
        }
        if !self.boot_done {
            return Err(A(Abort::OutOfPhase(t))); // only after 04/05 completed in this attempt
        }
        if (is06 && pt.kind != 2) || (!is06 && pt.kind != 1) {
            return Err(A(Abort::WrongYgj(t)));
        }
        if is06 {
            // Joiner. The first accepted 06 binds the group; only then is a different group refused.
            return match g.bound {
                None => {
                    g.bound = Some(pt.group);
                    Ok(Outcome::Accepted)
                }
                Some(b) if b == pt.group => Ok(Outcome::Repeat), // a fresh encryption of the same invitation
                Some(_) => Err(R(Refusal::ChangedGroup)),
            };
        }
        // 07, inviter. A 07 before the 06 was sent aborts.
        let Some(bound) = g.bound else {
            return Err(A(Abort::OutOfPhase(t)));
        };
        if !g.invited_sent {
            return Err(A(Abort::OutOfPhase(t)));
        }
        if pt.group != bound {
            return Err(R(Refusal::ChangedGroup));
        }
        if candidate
            .map(|c| c[..] != g.peer_identity[1..])
            .unwrap_or(true)
        {
            return Err(R(Refusal::CandidateNotPeer));
        }
        match &g.request {
            None => {
                g.request = Some(pt.request.clone());
                Ok(Outcome::Accepted)
            }
            Some(old) if *old == pt.request => Ok(Outcome::Repeat),
            Some(_) => Err(R(Refusal::DifferentRequest)),
        }
    }
}

// ---------------------------------------------------------------- signed bytes and weeks

pub const WEEK_MS: u64 = 604_800_000;
pub const FIVE_MIN_MS: u64 = 300_000;

/// §3 step 3, "The exact signed bytes": `Yap pairing confirm v2` NUL; the two complete
/// public bundles in lexicographic order of their identity keys, each with a 4-byte
/// big-endian length; the handshake hash (32); the starting week (8, big-endian);
/// SHA-256 of (`Yap pair secret v1`, NUL, pair secret).
pub fn confirm_v2_bytes(
    a: (&[u8; 33], &[u8]),
    b: (&[u8; 33], &[u8]),
    handshake_hash: &[u8; 32],
    starting_week: u64,
    pair_secret: &[u8; 32],
) -> Vec<u8> {
    let (first, second) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    let mut v = b"Yap pairing confirm v2\0".to_vec();
    for (_, bundle) in [first, second] {
        v.extend_from_slice(&(bundle.len() as u32).to_be_bytes());
        v.extend_from_slice(bundle);
    }
    v.extend_from_slice(handshake_hash);
    v.extend_from_slice(&starting_week.to_be_bytes());
    let mut h = Sha256::new();
    h.update(b"Yap pair secret v1\0");
    h.update(pair_secret);
    v.extend_from_slice(&h.finalize());
    v
}

pub fn week_of(ms: u64) -> u64 {
    ms / WEEK_MS
}

/// The initiator's starting week: the week containing its working time minus 5 minutes.
pub fn starting_week(initiator_ms: u64) -> u64 {
    week_of(initiator_ms.saturating_sub(FIVE_MIN_MS))
}

#[derive(Debug, PartialEq, Eq)]
pub struct CheckClock;

/// The receiving phone: refuse if its own current week is earlier than the starting
/// week, or more than one week later; otherwise step forward to its own week.
pub fn accept_starting_week(own_ms: u64, start: u64) -> Result<u64, CheckClock> {
    let own = week_of(own_ms);
    if own < start || own > start.saturating_add(1) {
        return Err(CheckClock);
    }
    Ok(own)
}

// ---------------------------------------------------------------- PAIR_FIND dispatch

pub const FIND_LEN: usize = 33;
pub const FIND_VERSION: u8 = 1;
pub const HANDSHAKE_START_GAP_MS: u64 = 10_000;
pub const MAX_RETAINED: usize = 2;
pub const MAX_BOUND_LINKS: usize = 4;

pub type Commitment = [u8; 32];
pub type AttemptId = u32;
pub type LinkId = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptState {
    Scanned,
    Handshake,
    Exchange,
    Confirmed,
    Ready,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Find {
    /// Wrong length or version: ignored before any lookup.
    Ignored,
    NoMatch,
    /// Matched, and this link is now bound to exactly this attempt.
    Bound(AttemptId),
    /// Already bound (same attempt: idempotent).
    AlreadyBound(AttemptId),
    /// The link is bound to a different attempt, or this attempt already has 4 links.
    Refused,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    /// Wrong length: dropped before any cryptographic work.
    DropLength,
    /// No bound attempt on this link: dropped without cryptographic work.
    DropUnbound,
    /// More than one handshake start on this link within 10 seconds.
    DropRate,
    /// Try only this attempt's `psk`; original if Scanned, resume if Confirmed or later.
    Original(AttemptId),
    Resume(AttemptId),
    /// The attempt is in a state that has neither handshake (Handshake or Exchange).
    DropState(AttemptId),
}

struct Entry {
    id: AttemptId,
    local: Commitment,
    state: AttemptState,
}

/// One phone's lookup lists: the shown QR (while Scanned) and retained attempts
/// (resume window, at most 2). A match is on all 32 bytes against at most 3 values.
#[derive(Default)]
pub struct Dispatcher {
    shown: Option<Entry>,
    retained: Vec<Entry>,
    bound: Vec<(LinkId, AttemptId)>,
    last_start: Vec<(LinkId, u64)>,
    /// Attempt ids whose resume window ended early because a third reached Confirmed.
    pub erased_early: Vec<AttemptId>,
}

impl Dispatcher {
    pub fn show_qr(&mut self, id: AttemptId, local: Commitment) {
        // Opening a new QR does not remove retained attempts.
        self.shown = Some(Entry {
            id,
            local,
            state: AttemptState::Scanned,
        });
    }

    /// The shown attempt reaches Confirmed: it moves to the retained list. A third
    /// retained attempt ends the oldest one early.
    pub fn confirm_shown(&mut self) {
        if let Some(mut e) = self.shown.take() {
            e.state = AttemptState::Confirmed;
            self.retained.push(e);
            while self.retained.len() > MAX_RETAINED {
                let old = self.retained.remove(0);
                self.unbind_attempt(old.id);
                self.erased_early.push(old.id);
            }
        }
    }

    /// An attempt's resume window ended (deadline): erased, links unbound.
    pub fn expire(&mut self, id: AttemptId) {
        self.retained.retain(|e| e.id != id);
        if self.shown.as_ref().is_some_and(|e| e.id == id) {
            self.shown = None;
        }
        self.unbind_attempt(id);
    }

    pub fn set_state(&mut self, id: AttemptId, s: AttemptState) {
        for e in self.shown.iter_mut().chain(self.retained.iter_mut()) {
            if e.id == id {
                e.state = s;
            }
        }
    }

    pub fn lookup_values(&self) -> usize {
        self.shown.iter().count() + self.retained.len()
    }

    pub fn on_find(&mut self, link: LinkId, body: &[u8]) -> Find {
        if body.len() != FIND_LEN || body[0] != FIND_VERSION {
            return Find::Ignored;
        }
        let want = &body[1..];
        let hit = self
            .shown
            .iter()
            .chain(self.retained.iter())
            .find(|e| e.local.as_slice() == want)
            .map(|e| e.id);
        let Some(id) = hit else { return Find::NoMatch };
        if let Some((_, existing)) = self.bound.iter().find(|(l, _)| *l == link) {
            return if *existing == id {
                Find::AlreadyBound(id)
            } else {
                Find::Refused
            };
        }
        if self.bound.iter().filter(|(_, a)| *a == id).count() >= MAX_BOUND_LINKS {
            return Find::Refused;
        }
        self.bound.push((link, id));
        Find::Bound(id)
    }

    pub fn on_handshake(&mut self, link: LinkId, msg: &[u8], now_ms: u64) -> Start {
        if msg.len() != crate::noise_link::HANDSHAKE_MESSAGE_LEN {
            return Start::DropLength;
        }
        let Some(&(_, id)) = self.bound.iter().find(|(l, _)| *l == link) else {
            return Start::DropUnbound;
        };
        if let Some((_, t)) = self.last_start.iter().find(|(l, _)| *l == link)
            && now_ms < t.saturating_add(HANDSHAKE_START_GAP_MS)
        {
            return Start::DropRate;
        }
        let state = self
            .shown
            .iter()
            .chain(self.retained.iter())
            .find(|e| e.id == id)
            .map(|e| e.state)
            .unwrap_or(AttemptState::Scanned);
        let start = match state {
            AttemptState::Scanned => Start::Original(id),
            AttemptState::Confirmed | AttemptState::Ready => Start::Resume(id),
            _ => return Start::DropState(id),
        };
        self.last_start.retain(|(l, _)| *l != link);
        self.last_start.push((link, now_ms));
        start
    }

    /// A link went away: it is free for another attempt (a host reuses a link number for the same
    /// nearby phone). Retained attempts stay resumable on a link that finds them again.
    pub fn unbind_link(&mut self, link: LinkId) {
        self.bound.retain(|(l, _)| *l != link);
        self.last_start.retain(|(l, _)| *l != link);
    }

    /// Two links completed a resume handshake: the first to finish wins, the other
    /// (and any further bound links) are unbound.
    pub fn resume_finished(&mut self, id: AttemptId, winner: LinkId) {
        self.bound.retain(|(l, a)| *a != id || *l == winner);
    }

    pub fn is_bound(&self, link: LinkId) -> Option<AttemptId> {
        self.bound.iter().find(|(l, _)| *l == link).map(|(_, a)| *a)
    }

    pub fn bound_count(&self, id: AttemptId) -> usize {
        self.bound.iter().filter(|(_, a)| *a == id).count()
    }

    fn unbind_attempt(&mut self, id: AttemptId) {
        self.bound.retain(|(_, a)| *a != id);
    }
}

// ---------------------------------------------------------------- queue hand-off

/// All pairing packets stay in a queue bound to the attempt's current authenticated
/// link. When it moves: packets not yet handed over move; packets already handed to
/// the old link count as possibly sent and are sent again from the exact cached bytes.
#[derive(Debug)]
pub struct Queue {
    pub link: LinkId,
    pub not_handed: Vec<Vec<u8>>,
    pub handed: Vec<Vec<u8>>,
}

impl Queue {
    pub fn new(link: LinkId) -> Queue {
        Queue {
            link,
            not_handed: vec![],
            handed: vec![],
        }
    }

    pub fn push(&mut self, packet: Vec<u8>) {
        self.not_handed.push(packet);
    }

    /// Hand the next packet to the current link.
    pub fn hand_over(&mut self) -> Option<(LinkId, Vec<u8>)> {
        if self.not_handed.is_empty() {
            return None;
        }
        let p = self.not_handed.remove(0);
        self.handed.push(p.clone());
        Some((self.link, p))
    }

    /// After a successful resume handshake the queue moves to `new_link`. Packets not yet
    /// handed over move with it (sent later by `hand_over`); packets already handed to the
    /// old link count as possibly sent, and are returned here to be sent again from the
    /// exact cached bytes (now handed to the new link).
    pub fn move_to(&mut self, new_link: LinkId) -> Vec<(LinkId, Vec<u8>)> {
        self.link = new_link;
        self.handed.iter().cloned().map(|p| (new_link, p)).collect()
    }
}

// ---------------------------------------------------------------- YGJ1 plaintext

// ---------------------------------------------------------------- YGJ1 plaintext

pub const YGJ1_MAX_REQUEST: usize = 8_192;

/// The decrypted plaintext of a `06`/`07`: `YGJ1`, creation time (8, big-endian), kind
/// (1 join request, 2 invitation), group ID (16); kind 1 then has the signed `JoinRequest`
/// (length 2, at most 8,192). Kind 2 is 29 bytes. group-encryption section 5a.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ygj1 {
    pub created_ms: u64,
    pub kind: u8,
    pub group: [u8; 16],
    pub request: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BadYgj {
    Truncated,
    Tag,
    Kind,
    Trailing,
    RequestTooLong,
    /// Kind 2 must carry no request.
    RequestOnInvitation,
}

impl Ygj1 {
    pub fn encode(&self) -> Result<Vec<u8>, BadYgj> {
        let mut v = b"YGJ1".to_vec();
        v.extend_from_slice(&self.created_ms.to_be_bytes());
        v.push(self.kind);
        v.extend_from_slice(&self.group);
        match self.kind {
            2 if !self.request.is_empty() => return Err(BadYgj::RequestOnInvitation),
            2 => {}
            1 => {
                if self.request.len() > YGJ1_MAX_REQUEST {
                    return Err(BadYgj::RequestTooLong);
                }
                v.extend_from_slice(&(self.request.len() as u16).to_be_bytes());
                v.extend_from_slice(&self.request);
            }
            _ => return Err(BadYgj::Kind),
        }
        Ok(v)
    }

    pub fn decode(b: &[u8]) -> Result<Ygj1, BadYgj> {
        if b.len() < 29 {
            return Err(BadYgj::Truncated);
        }
        if &b[..4] != b"YGJ1" {
            return Err(BadYgj::Tag);
        }
        let created_ms = u64::from_be_bytes(b[4..12].try_into().unwrap());
        let kind = b[12];
        let group: [u8; 16] = b[13..29].try_into().unwrap();
        let rest = &b[29..];
        let request = match kind {
            2 => {
                if !rest.is_empty() {
                    return Err(BadYgj::Trailing);
                }
                vec![]
            }
            1 => {
                if rest.len() < 2 {
                    return Err(BadYgj::Truncated);
                }
                let n = u16::from_be_bytes([rest[0], rest[1]]) as usize;
                if n > YGJ1_MAX_REQUEST {
                    return Err(BadYgj::RequestTooLong);
                }
                if rest.len() - 2 < n {
                    return Err(BadYgj::Truncated);
                }
                if rest.len() - 2 > n {
                    return Err(BadYgj::Trailing);
                }
                rest[2..].to_vec()
            }
            _ => return Err(BadYgj::Kind),
        };
        Ok(Ygj1 {
            created_ms,
            kind,
            group,
            request,
        })
    }
}

// ---------------------------------------------------------------- saved resume state

/// What each phone keeps, saved so it survives a restart, until the deadline.
/// (`psk`, original handshake hash, both identity keys and roles, both discovery
/// values, and the exact cached bootstrap bytes.) The byte format below is for this
/// experiment only: the real storage format belongs to the storage schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub psk: [u8; 32],
    pub original_hash: [u8; 32],
    pub identity_small: [u8; 33],
    pub identity_large: [u8; 33],
    pub role: Role,
    pub local_commitment: Commitment,
    pub remote_commitment: Commitment,
    pub cached_bootstrap: Option<Vec<u8>>,
    /// The peer's `03` (the 101-byte `YPC1` record), kept so a restarted phone accepts
    /// only an exact repeat (approved answer Q10).
    pub peer_confirmation: [u8; 101],
    /// Group join, if this attempt is one: kept in the same record, so a restart (even before
    /// the first `06`) keeps it.
    pub group_join: Option<GroupJoin>,
    pub deadline_ms: u64,
}

impl Saved {
    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::new();
        for f in [
            &self.psk[..],
            &self.original_hash,
            &self.identity_small,
            &self.identity_large,
        ] {
            v.extend_from_slice(f);
        }
        v.push(if self.role == Role::Initiator { 1 } else { 2 });
        v.extend_from_slice(&self.local_commitment);
        v.extend_from_slice(&self.remote_commitment);
        v.extend_from_slice(&self.peer_confirmation);
        match &self.group_join {
            None => v.push(0),
            Some(g) => {
                v.push(1);
                v.push(g.inviter as u8);
                v.extend_from_slice(&g.peer_identity);
                v.push(g.invited_sent as u8);
                match g.bound {
                    None => v.push(0),
                    Some(b) => {
                        v.push(1);
                        v.extend_from_slice(&b);
                    }
                }
                match &g.request {
                    None => v.push(0),
                    Some(r) => {
                        v.push(1);
                        v.extend_from_slice(&(r.len() as u16).to_be_bytes());
                        v.extend_from_slice(r);
                    }
                }
            }
        }
        v.extend_from_slice(&self.deadline_ms.to_be_bytes());
        match &self.cached_bootstrap {
            None => v.push(0),
            Some(b) => {
                v.push(1);
                v.extend_from_slice(&(b.len() as u32).to_be_bytes());
                v.extend_from_slice(b);
            }
        }
        v
    }

    pub fn decode(b: &[u8]) -> Option<Saved> {
        let mut p = 0usize;
        let mut take = |n: usize| -> Option<&[u8]> {
            let s = b.get(p..p + n)?;
            p += n;
            Some(s)
        };
        let psk = take(32)?.try_into().ok()?;
        let original_hash = take(32)?.try_into().ok()?;
        let identity_small = take(33)?.try_into().ok()?;
        let identity_large = take(33)?.try_into().ok()?;
        let role = match take(1)?[0] {
            1 => Role::Initiator,
            2 => Role::Responder,
            _ => return None,
        };
        let local_commitment = take(32)?.try_into().ok()?;
        let remote_commitment = take(32)?.try_into().ok()?;
        let peer_confirmation: [u8; 101] = take(101)?.try_into().ok()?;
        if &peer_confirmation[..4] != b"YPC1" {
            return None;
        }
        let group_join = match take(1)?[0] {
            0 => None,
            1 => {
                let inviter = take(1)?[0] == 1;
                let peer_identity = take(33)?.try_into().ok()?;
                let invited_sent = take(1)?[0] == 1;
                let bound = match take(1)?[0] {
                    0 => None,
                    1 => Some(take(16)?.try_into().ok()?),
                    _ => return None,
                };
                let request = match take(1)?[0] {
                    0 => None,
                    1 => {
                        let n = u16::from_be_bytes(take(2)?.try_into().ok()?) as usize;
                        Some(take(n)?.to_vec())
                    }
                    _ => return None,
                };
                Some(GroupJoin {
                    inviter,
                    peer_identity,
                    bound,
                    invited_sent,
                    request,
                })
            }
            _ => return None,
        };
        let deadline_ms = u64::from_be_bytes(take(8)?.try_into().ok()?);
        let cached_bootstrap = match take(1)?[0] {
            0 => None,
            1 => {
                let n = u32::from_be_bytes(take(4)?.try_into().ok()?) as usize;
                Some(take(n)?.to_vec())
            }
            _ => return None,
        };
        if p != b.len() {
            return None;
        }
        Some(Saved {
            psk,
            original_hash,
            identity_small,
            identity_large,
            role,
            local_commitment,
            remote_commitment,
            cached_bootstrap,
            peer_confirmation,
            group_join,
            deadline_ms,
        })
    }

    /// Saved state is erased at the deadline whatever the state.
    pub fn alive_at(&self, now_ms: u64) -> bool {
        now_ms < self.deadline_ms
    }
}
