//! Gate 2 slice 5: the group join flow over the pairing link (twenty-fourth review B1).
//!
//! Wraps gate 4's `Phase` (read only) with what that crate does not model: an attempt with a
//! deadline, a replacing attempt, a fake libsignal session (exact duplicate versus fresh
//! encryption), a storage floor, the sponsor's durable job and its completion evidence, and the
//! joiner's screen. Stand-ins: libsignal and the request signature are fakes (see `FakeSession`
//! and `make_request`); the stores are in memory and a "restart" rebuilds from their saved
//! form. No SQLCipher, no libsignal, no real clock.

use std::collections::{BTreeMap, BTreeSet};
use yap_noise_pairing::pair::*;

pub const PERIOD_MS: u64 = 600_000; // the 10-minute attempt deadline
pub const EVIDENCE_MS: u64 = 86_400_000; // evidence kept 24 hours after the deadline

// ---------------------------------------------------------------- fake libsignal

/// Stand-in for the pairwise libsignal session: a ciphertext is `[2, counter (4), plaintext]`.
/// A second delivery of the same counter is libsignal's duplicate; a fresh encryption of the
/// same plaintext has a new counter, so different bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FakeSession {
    seen: BTreeSet<u32>,
    next_out: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Libsignal {
    Duplicate,
    Bad,
}

impl FakeSession {
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Vec<u8> {
        self.next_out += 1;
        let mut v = vec![2];
        v.extend(self.next_out.to_be_bytes());
        v.extend(plaintext);
        v
    }
    pub fn decrypt(&mut self, ct: &[u8]) -> Result<Vec<u8>, Libsignal> {
        if ct.len() < 5 || ct[0] != 2 {
            return Err(Libsignal::Bad);
        }
        let n = u32::from_be_bytes(ct[1..5].try_into().unwrap());
        if !self.seen.insert(n) {
            return Err(Libsignal::Duplicate);
        }
        Ok(ct[5..].to_vec())
    }
}

// ---------------------------------------------------------------- the signed request stand-in

/// Stand-in for the signed `JoinRequest`: `group (16) | candidate (32) | signature flag (1) | body`.
/// The real request is signed by the candidate; this layout only lets a test make the group
/// inside the request differ, the candidate differ, or the signature fail.
pub fn make_request(group: [u8; 16], candidate: [u8; 32], sig_ok: bool, body: &[u8]) -> Vec<u8> {
    let mut v = group.to_vec();
    v.extend(candidate);
    v.push(sig_ok as u8);
    v.extend(body);
    v
}

#[derive(Debug, PartialEq, Eq)]
pub struct Parsed {
    pub group: [u8; 16],
    pub candidate: [u8; 32],
    pub sig_ok: bool,
}

pub fn parse_request(b: &[u8]) -> Option<Parsed> {
    if b.len() < 49 {
        return None;
    }
    Some(Parsed { group: b[..16].try_into().unwrap(), candidate: b[16..48].try_into().unwrap(), sig_ok: b[48] == 1 })
}

// ---------------------------------------------------------------- storage and results

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Ok,
    BelowFloor,
}

/// Terminal reasons: nothing saved, no reply, the attempt carries on.
#[derive(Debug, PartialEq, Eq)]
pub enum Terminal {
    BadSignature,
    RequestGroupDiffersFromOuter,
    BadPlaintext,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Accepted,
    /// A fresh encryption of what was already accepted: no new effect.
    Repeat,
    /// libsignal's duplicate (the exact ciphertext again): dropped, no effect, no refusal.
    LibsignalDuplicate,
    Refused(Refusal),
    Aborted(Abort),
    /// Dropped before libsignal ran; the sender resends a new message inside the deadline.
    Retryable,
    Terminal(Terminal),
    /// A late copy after the job published or was cancelled: the terminal evidence refuses it.
    LateCopy,
    /// The attempt is over (deadline, replacement or earlier abort): nothing is processed.
    AttemptOver,
}

// ---------------------------------------------------------------- the sponsor's job and evidence

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobOutcome {
    Published,
    Cancelled,
}

pub type JobKey = ([u8; 16], [u8; 32], [u8; 16]); // (group, candidate, attempt ID)

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub bytes: Vec<u8>,
    pub deadline_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub outcome: JobOutcome,
    pub keep_until_ms: u64,
}

/// Durable (here: in memory; `clone` is the saved form a restart reads back).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobStore {
    pub jobs: BTreeMap<JobKey, Job>,
    pub evidence: BTreeMap<JobKey, Evidence>,
}

impl JobStore {
    /// Evidence lives to exactly deadline + 24 hours: at that instant it is gone.
    pub fn evidence_at(&self, k: &JobKey, now: u64) -> Option<&Evidence> {
        self.evidence.get(k).filter(|e| now < e.keep_until_ms)
    }
    fn finish(&mut self, k: &JobKey, o: JobOutcome) {
        if let Some(j) = self.jobs.remove(k) {
            self.evidence.insert(*k, Evidence { outcome: o, keep_until_ms: j.deadline_ms + EVIDENCE_MS });
        }
    }
    /// The follow-on publishes only strictly before the deadline; at or after it, it cancels.
    /// (The authority recheck inside the same transaction is slice 6.)
    pub fn publish(&mut self, k: &JobKey, now: u64) -> JobOutcome {
        let ok = self.jobs.get(k).is_some_and(|j| now < j.deadline_ms);
        let o = if ok { JobOutcome::Published } else { JobOutcome::Cancelled };
        self.finish(k, o);
        o
    }
    /// Cancel every pending job of one attempt (replacement); evidence runs to that attempt's
    /// own deadline + 24 hours.
    pub fn cancel_attempt(&mut self, attempt: &[u8; 16]) {
        let keys: Vec<JobKey> = self.jobs.keys().filter(|k| &k.2 == attempt).copied().collect();
        for k in keys {
            self.finish(&k, JobOutcome::Cancelled);
        }
    }
    pub fn cancel(&mut self, k: &JobKey) {
        self.finish(k, JobOutcome::Cancelled);
    }
    /// A sweep: pending jobs at or past their deadline cancel; evidence at or past its end goes.
    pub fn sweep(&mut self, now: u64) {
        let due: Vec<JobKey> = self.jobs.iter().filter(|(_, j)| now >= j.deadline_ms).map(|(k, _)| *k).collect();
        for k in due {
            self.finish(&k, JobOutcome::Cancelled);
        }
        self.evidence.retain(|_, e| now < e.keep_until_ms);
    }
}

// ---------------------------------------------------------------- one phone's attempt

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Replaced,
    Aborted,
}

/// The join screen (owner-approved, 29 November 2026). There is no "joined" state and no
/// countdown: after "Request sent" the screen closes, and the rest lives in the chat list
/// (`JoinerList`). `Ended` is a join that stopped before any request was sent (the text does
/// not say what that shows; open question).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Connecting,
    WaitingForInvitation,
    InvitationReceived,
    RequestSent,
    Closed,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListEntry {
    /// "Waiting to be let in".
    Waiting([u8; 16]),
    /// The group arrived by the ordinary route: the normal group chat.
    Group([u8; 16]),
}

/// The joiner's chat-list entry. It does not depend on the ten-minute link deadline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinerList {
    pub entry: Option<ListEntry>,
}

impl JoinerList {
    pub fn request_sent(&mut self, group: [u8; 16]) {
        self.entry = Some(ListEntry::Waiting(group));
    }
    /// The ordinary group route delivered the group: the waiting entry becomes the chat.
    /// Returns false when there is no waiting entry for it (for example it was removed).
    pub fn group_arrived(&mut self, group: [u8; 16]) -> bool {
        if self.entry == Some(ListEntry::Waiting(group)) {
            self.entry = Some(ListEntry::Group(group));
            true
        } else {
            false
        }
    }
    /// The user removes the waiting entry (a real group chat is not removed this way).
    pub fn remove_waiting(&mut self) {
        if matches!(self.entry, Some(ListEntry::Waiting(_))) {
            self.entry = None;
        }
    }
}

#[derive(Clone, Debug)]
pub struct Side {
    pub id: [u8; 16],
    pub start_ms: u64,
    pub role: Role,
    pub phase: Phase,
    pub session: FakeSession,
    pub ready: bool,
    pub request_sent: bool,
    pub closed: bool,
    pub over: Option<End>,
}

impl Side {
    pub fn new(id: [u8; 16], start_ms: u64, role: Role, phase: Phase, ready: bool) -> Side {
        Side { id, start_ms, role, phase, session: FakeSession::default(), ready, request_sent: false, closed: false, over: None }
    }
    /// The period ends at exactly start + period.
    pub fn deadline(&self) -> u64 {
        self.start_ms + PERIOD_MS
    }
    pub fn live(&self, now: u64) -> bool {
        self.over.is_none() && now < self.deadline() && !self.phase.is_dead()
    }
    /// The saved attempt record a restart reads back.
    pub fn snapshot(&self) -> Saved {
        let peer = Msg::Confirm { identity: [7; 33], signature: [7; 64] }.encode().unwrap();
        Saved {
            psk: [1; 32],
            original_hash: [2; 32],
            identity_small: [2; 33],
            identity_large: [3; 33],
            role: self.role,
            local_commitment: [3; 32],
            remote_commitment: [4; 32],
            cached_bootstrap: Some(vec![5; 10]),
            peer_confirmation: peer[1..].try_into().unwrap(),
            group_join: self.phase.group_join().cloned(),
            deadline_ms: self.deadline(),
        }
    }
    /// A restarted phone: phase rebuilt from the saved record on a resumed link; the libsignal
    /// session is durable and carries over.
    pub fn restart(saved: &Saved, id: [u8; 16], start_ms: u64, session: FakeSession, request_sent: bool) -> Side {
        let peer = Msg::decode(&[&[0x03u8][..], &saved.peer_confirmation[..]].concat()).unwrap();
        let mut p = Phase::resumed(saved.role, &peer).with_bootstrap_done();
        if let Some(g) = saved.group_join.clone() {
            p = p.with_group_join(g);
        }
        let mut s = Side::new(id, start_ms, saved.role, p, true);
        s.session = session;
        s.request_sent = request_sent;
        s
    }
    fn end(&mut self, step: Step) -> Step {
        if let Step::Aborted(_) = step {
            self.over = Some(End::Aborted);
        }
        step
    }

    /// Inviter: send `06`, a fresh encryption each time. `None` when the phase refuses.
    pub fn send_06(&mut self, now: u64) -> Option<Msg> {
        if !self.live(now) {
            return None;
        }
        let g = self.phase.group_join()?.bound?;
        let y = Ygj1 { created_ms: now, kind: 2, group: g, request: vec![] }.encode().ok()?;
        let ct = self.session.encrypt(&y);
        let m = Msg::Invitation(ct);
        self.phase.sent(&m).ok()?;
        Some(m)
    }
    /// Joiner: send `07` (a fresh encryption each time; the same request is a repeat).
    pub fn send_07(&mut self, now: u64, group: [u8; 16], request: &[u8]) -> Option<Msg> {
        if !self.live(now) {
            return None;
        }
        let y = Ygj1 { created_ms: now, kind: 1, group, request: request.to_vec() }.encode().ok()?;
        let m = Msg::JoinRequest(self.session.encrypt(&y));
        self.phase.sent(&m).ok()?;
        self.request_sent = true;
        Some(m)
    }

    /// Joiner receives `06`. Storage below the floor drops it before libsignal runs.
    pub fn recv_06(&mut self, now: u64, st: Storage, m: &Msg) -> Step {
        if !self.live(now) {
            return Step::AttemptOver;
        }
        if st == Storage::BelowFloor {
            return Step::Retryable;
        }
        let Msg::Invitation(ct) = m else { return self.end(Step::Aborted(Abort::OutOfPhase(m.type_byte()))) };
        let mut sess = self.session.clone();
        let pt = match sess.decrypt(ct) {
            Ok(p) => p,
            Err(Libsignal::Duplicate) => return Step::LibsignalDuplicate,
            Err(Libsignal::Bad) => return Step::Terminal(Terminal::BadPlaintext),
        };
        let Ok(y) = Ygj1::decode(&pt) else { return Step::Terminal(Terminal::BadPlaintext) };
        self.session = sess;
        let step = match self.phase.receive_group(m, &y, None) {
            Ok(Outcome::Accepted) => Step::Accepted,
            Ok(Outcome::Repeat) => Step::Repeat,
            Err(GroupError::Refused(x)) => Step::Refused(x),
            Err(GroupError::Abort(a)) => Step::Aborted(a),
        };
        self.end(step)
    }

    /// Sponsor receives `07`. The libsignal step, the phase change and the job save commit
    /// together; the evidence of an earlier outcome refuses a late copy.
    pub fn recv_07(&mut self, now: u64, st: Storage, store: &mut JobStore, m: &Msg) -> Step {
        if !self.live(now) {
            return Step::AttemptOver;
        }
        if st == Storage::BelowFloor {
            return Step::Retryable; // before libsignal: the exact bytes can be sent again
        }
        let Msg::JoinRequest(ct) = m else { return self.end(Step::Aborted(Abort::OutOfPhase(m.type_byte()))) };
        let mut sess = self.session.clone();
        let pt = match sess.decrypt(ct) {
            Ok(p) => p,
            Err(Libsignal::Duplicate) => return Step::LibsignalDuplicate,
            Err(Libsignal::Bad) => return Step::Terminal(Terminal::BadPlaintext),
        };
        let Ok(y) = Ygj1::decode(&pt) else { return Step::Terminal(Terminal::BadPlaintext) };
        let Some(req) = parse_request(&y.request) else { return Step::Terminal(Terminal::BadPlaintext) };
        if !req.sig_ok {
            return Step::Terminal(Terminal::BadSignature);
        }
        if req.group != y.group {
            return Step::Terminal(Terminal::RequestGroupDiffersFromOuter);
        }
        let key: JobKey = (y.group, req.candidate, self.id);
        if store.evidence_at(&key, now).is_some() {
            return Step::LateCopy;
        }
        let mut phase = self.phase.clone();
        let step = match phase.receive_group(m, &y, Some(&req.candidate)) {
            Ok(Outcome::Accepted) => {
                store.jobs.insert(key, Job { bytes: y.request.clone(), deadline_ms: self.deadline() });
                Step::Accepted
            }
            Ok(Outcome::Repeat) => Step::Repeat,
            Err(GroupError::Refused(x)) => Step::Refused(x),
            Err(GroupError::Abort(a)) => Step::Aborted(a),
        };
        self.session = sess;
        self.phase = phase;
        self.end(step)
    }

    /// The screen closes after "Request sent"; the deadline shows nothing on it.
    pub fn close_screen(&mut self) {
        if self.request_sent {
            self.closed = true;
        }
    }
    pub fn screen(&self, now: u64) -> Screen {
        if self.request_sent {
            return if self.closed { Screen::Closed } else { Screen::RequestSent };
        }
        if !self.live(now) {
            return Screen::Ended;
        }
        let bound = self.phase.group_join().is_some_and(|g| g.bound.is_some());
        match (self.ready, bound) {
            (false, _) => Screen::Connecting,
            (true, false) => Screen::WaitingForInvitation,
            (true, true) => Screen::InvitationReceived,
        }
    }
}


/// One phone's unfinished attempts, by peer identity: a new attempt with the same peer
/// replaces an unfinished earlier one.
#[derive(Default)]
pub struct Registry {
    pub attempts: BTreeMap<[u8; 33], Side>,
}

impl Registry {
    /// Returns the replaced attempt, marked ended, and cancels its pending job (owner-approved).
    pub fn begin_cancelling(&mut self, peer: [u8; 33], new: Side, store: &mut JobStore) -> Option<Side> {
        let old = self.begin(peer, new);
        if let Some(o) = &old {
            store.cancel_attempt(&o.id);
        }
        old
    }
    /// Replaces without touching any job store (the attempt record only).
    pub fn begin(&mut self, peer: [u8; 33], new: Side) -> Option<Side> {
        let old = self.attempts.remove(&peer).map(|mut o| {
            o.over.get_or_insert(End::Replaced);
            o
        });
        self.attempts.insert(peer, new);
        old
    }
}
