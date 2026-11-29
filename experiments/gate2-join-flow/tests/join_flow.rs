//! Gate 2 slice 5: join flow phases. Scenario traces are compared with `vectors/*.txt`
//! (write them with `YAP_WRITE_VECTORS=1`). Host only; libsignal and signatures are fakes.

use std::fs;
use yap_gate2_join_flow::*;
use yap_noise_pairing::pair::*;

const G1: [u8; 16] = [0x61; 16];
const G2: [u8; 16] = [0x62; 16];
const START: u64 = 1_000_000;
const DEADLINE: u64 = START + PERIOD_MS;
const AID: [u8; 16] = [0xA1; 16];

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Default)]
struct Trace(Vec<String>);
impl Trace {
    fn l(&mut self, s: impl Into<String>) {
        self.0.push(s.into());
    }
    fn check(&self, name: &str) {
        let got = self.0.join("\n");
        let path = format!("{}/vectors/{name}", env!("CARGO_MANIFEST_DIR"));
        if std::env::var("YAP_WRITE_VECTORS").is_ok() {
            fs::write(&path, format!("{got}\n")).unwrap();
        }
        assert_eq!(fs::read_to_string(&path).unwrap().trim(), got, "{name}");
    }
}

fn ident(first: u8, rest: u8) -> [u8; 33] {
    let mut v = [rest; 33];
    v[0] = first;
    v
}
fn cand(id: &[u8; 33]) -> [u8; 32] {
    id[1..].try_into().unwrap()
}
fn m03(seed: u8) -> Msg {
    Msg::Confirm { identity: [seed; 33], signature: [seed; 64] }
}
fn bundle(s: u8) -> Msg {
    Msg::Bundle { bundle: vec![s; BUNDLE_LEN], name: "n".into() }
}

/// Both phones reach bootstrap Ready through the real `01`-`05` phase checks.
/// Returns (inviter, joiner, joiner identity). The smaller identity is the Noise initiator.
fn ready(inviter_is_initiator: bool, bound_joiner: bool, t: &mut Trace) -> (Side, Side, [u8; 33]) {
    let id_i = ident(0x02, 0x10);
    let id_r = ident(0x03, 0x20);
    let gj = |inviter: bool, peer: [u8; 33]| GroupJoin {
        inviter,
        peer_identity: peer,
        bound: if inviter || bound_joiner { Some(G1) } else { None },
        invited_sent: false,
        request: None,
    };
    let mut i = Phase::new(Role::Initiator, Link::Original).with_group_join(gj(inviter_is_initiator, id_r));
    let mut r = Phase::new(Role::Responder, Link::Original).with_group_join(gj(!inviter_is_initiator, id_i));
    let sec = Msg::Secret { secret: [7; 32], week: 1 };
    let step = |name: &str, m: &Msg, t: &mut Trace| {
        let b = m.encode().unwrap();
        t.l(format!("{name} {:02x} len {}", b[0], b.len()));
    };
    i.sent(&bundle(1)).unwrap();
    r.sent(&bundle(2)).unwrap();
    r.receive(&bundle(1)).unwrap();
    i.receive(&bundle(2)).unwrap();
    step("01 both", &bundle(1), t);
    i.sent(&sec).unwrap();
    r.receive(&sec).unwrap();
    step("02 I->R", &sec, t);
    i.sent(&m03(1)).unwrap();
    r.sent(&m03(2)).unwrap();
    i.receive(&m03(2)).unwrap();
    r.receive(&m03(1)).unwrap();
    i.mark_confirmed().unwrap();
    r.mark_confirmed().unwrap();
    step("03 both", &m03(1), t);
    i.sent(&Msg::Bootstrap(vec![3; 8])).unwrap();
    r.receive(&Msg::Bootstrap(vec![3; 8])).unwrap();
    step("04 I->R", &Msg::Bootstrap(vec![3; 8]), t);
    r.sent(&Msg::BootstrapReply(vec![4; 8])).unwrap();
    i.receive(&Msg::BootstrapReply(vec![4; 8])).unwrap();
    step("05 R->I", &Msg::BootstrapReply(vec![4; 8]), t);
    t.l("bootstrap Ready on both");
    let si = Side::new(AID, START, Role::Initiator, i, true);
    let sr = Side::new(AID, START, Role::Responder, r, true);
    if inviter_is_initiator { (si, sr, id_r) } else { (sr, si, id_i) }
}

fn req(c: &[u8; 32]) -> Vec<u8> {
    make_request(G1, *c, true, b"signed join request")
}
fn key(c: &[u8; 32]) -> JobKey {
    (G1, *c, AID)
}

// ------------------------------------------------------------------ vectors

#[test]
fn messages_01_to_07_vectors() {
    let mut t = Trace::default();
    let mut s = FakeSession::default();
    let y2 = Ygj1 { created_ms: 1_795_780_800_000, kind: 2, group: G1, request: vec![] }.encode().unwrap();
    let y1 = Ygj1 { created_ms: 1_795_780_800_000, kind: 1, group: G1, request: req(&[9; 32]) }.encode().unwrap();
    let all = [
        bundle(1),
        Msg::Secret { secret: [7; 32], week: 1 },
        m03(1),
        Msg::Bootstrap(vec![3; 8]),
        Msg::BootstrapReply(vec![4; 8]),
        Msg::Invitation(s.encrypt(&y2)),
        Msg::JoinRequest(s.encrypt(&y1)),
    ];
    for (n, m) in all.iter().enumerate() {
        let b = m.encode().unwrap();
        assert_eq!(b[0] as usize, n + 1);
        assert_eq!(&Msg::decode(&b).unwrap(), m);
        t.l(format!("{:02x} {}", b[0], hex(&b)));
    }
    // There is no reply type for a join request: 08 and above are refused.
    for ty in [0x08u8, 0x09, 0xff] {
        assert!(Msg::decode(&[ty, 0, 1, 2]).is_err());
    }
    t.check("messages-01-07.txt");
}

// ------------------------------------------------------------------ normal join

#[test]
fn normal_join_both_orders_with_screen() {
    for inv_init in [true, false] {
        let mut t = Trace::default();
        let mut store = JobStore::default();
        let (mut inviter, mut joiner, jid) = ready(inv_init, false, &mut t);
        let c = cand(&jid);
        assert_eq!(joiner.screen(START + 1), Screen::WaitingForInvitation);
        let m06 = inviter.send_06(START + 1).unwrap();
        t.l(format!("06 {}", hex(&m06.encode().unwrap())));
        t.l(format!("joiner recv 06 {:?}", joiner.recv_06(START + 2, Storage::Ok, &m06)));
        assert_eq!(joiner.screen(START + 2), Screen::InvitationReceived);
        let m07 = joiner.send_07(START + 3, G1, &req(&c)).unwrap();
        t.l(format!("07 {}", hex(&m07.encode().unwrap())));
        assert_eq!(joiner.screen(START + 3), Screen::RequestSent);
        t.l(format!("sponsor recv 07 {:?}", inviter.recv_07(START + 4, Storage::Ok, &mut store, &m07)));
        assert_eq!(store.jobs[&key(&c)].bytes, req(&c));
        t.l(format!("publish {:?}", store.publish(&key(&c), START + 5)));
        // Publication deletes the bytes and keeps small evidence to deadline + 24 h.
        assert!(store.jobs.is_empty());
        assert_eq!(store.evidence[&key(&c)].keep_until_ms, DEADLINE + EVIDENCE_MS);
        // Publication is sponsor-side only: nothing reaches the joiner, whose screen is unchanged.
        assert_eq!(joiner.screen(START + 6), Screen::RequestSent);
        t.l("joiner screen after publication: RequestSent (no reply exists)");
        t.check(if inv_init { "flow-inviter-initiator.txt" } else { "flow-inviter-responder.txt" });
    }
}

// ------------------------------------------------------------------ first invitation lost

#[test]
fn first_invitation_loss_then_fresh_resend() {
    for inv_init in [true, false] {
        let mut t = Trace::default();
        let (mut inviter, mut joiner, _) = ready(inv_init, false, &mut t);
        let lost = inviter.send_06(START + 1).unwrap(); // never delivered
        assert_eq!(joiner.screen(START + 2), Screen::WaitingForInvitation);
        assert!(joiner.send_07(START + 2, G1, &req(&[1; 32])).is_none(), "unbound joiner cannot send 07");
        // The failed send ended the joiner's attempt locally (out-of-phase rule); a joiner that
        // only waits is untouched, so rebuild the clean case for the resend.
        let (mut inviter, mut joiner, _) = ready(inv_init, false, &mut t);
        let _lost = inviter.send_06(START + 1).unwrap();
        let again = inviter.send_06(START + 30_000).unwrap();
        assert_ne!(Msg::encode(&_lost), Msg::encode(&again), "each resend is a fresh encryption");
        t.l(format!("recv resent 06 {:?}", joiner.recv_06(START + 30_001, Storage::Ok, &again)));
        // The lost one turns up late: a fresh encryption of the same group is a repeat.
        t.l(format!("recv late first 06 {:?}", joiner.recv_06(START + 30_002, Storage::Ok, &_lost)));
        // The exact ciphertext again is libsignal's duplicate.
        t.l(format!("recv exact replay {:?}", joiner.recv_06(START + 30_003, Storage::Ok, &again)));
        let _ = lost;
        t.check(if inv_init { "invitation-loss-inviter-initiator.txt" } else { "invitation-loss-inviter-responder.txt" });
    }
}

// ------------------------------------------------------------------ resume

#[test]
fn resume_before_binding_the_unbound_ready_state() {
    // Either identity order, and the joiner is the initiator in one and the responder in the other.
    for inv_init in [true, false] {
        let mut t = Trace::default();
        let mut store = JobStore::default();
        let (mut inviter, joiner, jid) = ready(inv_init, false, &mut t);
        let c = cand(&jid);
        let _lost_06 = inviter.send_06(START + 1).unwrap();
        // Both phones restart before the joiner ever accepted a 06.
        let js = joiner.snapshot();
        assert_eq!(js.group_join.as_ref().unwrap().bound, None);
        let js = Saved::decode(&js.encode()).unwrap();
        let mut joiner = Side::restart(&js, AID, START, joiner.session.clone(), false);
        let is = Saved::decode(&inviter.snapshot().encode()).unwrap();
        let mut inviter = Side::restart(&is, AID, START, inviter.session.clone(), false);
        t.l(format!("restart: joiner role {:?} bound {:?}", joiner.role, joiner.phase.group_join().unwrap().bound));
        assert_eq!(joiner.screen(START + 5), Screen::WaitingForInvitation);
        // A 07 now would be before any 06: the sponsor-side check aborts.
        let m06 = inviter.send_06(START + 6).unwrap();
        t.l(format!("recv 06 on resumed link {:?}", joiner.recv_06(START + 7, Storage::Ok, &m06)));
        let m07 = joiner.send_07(START + 8, G1, &req(&c)).unwrap();
        t.l(format!("recv 07 {:?}", inviter.recv_07(START + 9, Storage::Ok, &mut store, &m07)));
        t.l(format!("publish {:?}", store.publish(&key(&c), START + 10)));
        t.check(if inv_init { "resume-unbound-inviter-initiator.txt" } else { "resume-unbound-inviter-responder.txt" });
    }
}

#[test]
fn ready_resume_and_restart_after_binding_and_after_request() {
    for inv_init in [true, false] {
        let mut t = Trace::default();
        let mut store = JobStore::default();
        let (mut inviter, mut joiner, jid) = ready(inv_init, false, &mut t);
        let c = cand(&jid);
        let m06 = inviter.send_06(START + 1).unwrap();
        joiner.recv_06(START + 2, Storage::Ok, &m06);
        let m07 = joiner.send_07(START + 3, G1, &req(&c)).unwrap();
        assert_eq!(inviter.recv_07(START + 4, Storage::Ok, &mut store, &m07), Step::Accepted);
        // Both phones restart; the sponsor's job store is durable and unchanged.
        let before = store.clone();
        let mut joiner = Side::restart(&Saved::decode(&joiner.snapshot().encode()).unwrap(), AID, START, joiner.session.clone(), true);
        let mut inviter = Side::restart(&Saved::decode(&inviter.snapshot().encode()).unwrap(), AID, START, inviter.session.clone(), false);
        assert_eq!(store, before);
        assert_eq!(joiner.phase.group_join().unwrap().bound, Some(G1));
        assert_eq!(joiner.screen(START + 10), Screen::RequestSent);
        // The joiner repeats 07 on resume (a fresh encryption of the same request): a repeat.
        let again = joiner.send_07(START + 11, G1, &req(&c)).unwrap();
        t.l(format!("resumed 07 repeat {:?}", inviter.recv_07(START + 12, Storage::Ok, &mut store, &again)));
        // A changed second request is refused; the saved bytes are the first.
        let other = joiner.send_07(START + 13, G1, &make_request(G1, c, true, b"other")).unwrap();
        t.l(format!("resumed 07 different {:?}", inviter.recv_07(START + 14, Storage::Ok, &mut store, &other)));
        assert_eq!(store.jobs[&key(&c)].bytes, req(&c));
        // The restarted sponsor publishes from the saved bytes.
        t.l(format!("publish after restart {:?}", store.publish(&key(&c), START + 20)));
        t.check(if inv_init { "ready-restart-inviter-initiator.txt" } else { "ready-restart-inviter-responder.txt" });
    }
}

// ------------------------------------------------------------------ replacement

#[test]
fn a_new_attempt_with_the_same_peer_replaces_the_unfinished_one() {
    let mut t = Trace::default();
    let mut store = JobStore::default();
    let (mut inviter, mut joiner, jid) = ready(true, false, &mut t);
    let c = cand(&jid);
    let m06 = inviter.send_06(START + 1).unwrap();
    joiner.recv_06(START + 2, Storage::Ok, &m06);
    let m07 = joiner.send_07(START + 3, G1, &req(&c)).unwrap();
    assert_eq!(inviter.recv_07(START + 4, Storage::Ok, &mut store, &m07), Step::Accepted);
    let old_job = key(&c);
    let peer = ident(3, 0x20);
    let mut reg = Registry::default();
    assert!(reg.begin(peer, inviter).is_none());
    // A second attempt with the same peer, scanned later.
    let (mut inv2, _j2, _) = ready(true, false, &mut Trace::default());
    inv2.id = [0xA2; 16];
    inv2.start_ms = START + 100_000;
    let old = reg.begin_cancelling(peer, inv2, &mut store).unwrap();
    assert_eq!(old.over, Some(End::Replaced));
    t.l(format!("old attempt ended: {:?}", old.over));
    let mut old = old;
    assert_eq!(old.recv_07(START + 100_001, Storage::Ok, &mut store, &m07), Step::AttemptOver);
    // Replacement cancels the old pending job at once; its evidence runs to the OLD deadline + 24 h.
    assert!(store.jobs.is_empty());
    assert_eq!(store.evidence[&old_job].outcome, JobOutcome::Cancelled);
    assert_eq!(store.evidence[&old_job].keep_until_ms, DEADLINE + EVIDENCE_MS);
    t.l("replacement cancelled the old pending job; evidence kept to old deadline + 24 h");
    // The new attempt takes a different request under its own key.
    let new = reg.attempts.get_mut(&peer).unwrap();
    let m06b = new.send_06(START + 100_002).unwrap();
    let mut j2 = _j2;
    j2.start_ms = START + 100_000;
    j2.id = [0xA2; 16];
    assert_eq!(j2.recv_06(START + 100_003, Storage::Ok, &m06b), Step::Accepted);
    let m07b = j2.send_07(START + 100_004, G1, &make_request(G1, c, true, b"newer")).unwrap();
    t.l(format!("new attempt 07 {:?}", new.recv_07(START + 100_005, Storage::Ok, &mut store, &m07b)));
    assert_eq!(store.jobs.len(), 1, "only the new attempt's job is pending");
    store.sweep(DEADLINE);
    t.l(format!("sweep at old deadline: pending {}, evidence {}", store.jobs.len(), store.evidence.len()));
    assert_eq!(store.jobs.len(), 1, "the new attempt (later start) is still alive");
    t.check("replacement.txt");
}

// ------------------------------------------------------------------ wrong group, peer, candidate, early 07

#[test]
fn wrong_group_peer_and_candidate_are_refused_and_the_attempt_lives() {
    let mut t = Trace::default();
    let mut store = JobStore::default();
    let (mut inviter, mut joiner, jid) = ready(true, false, &mut t);
    let c = cand(&jid);
    let m06 = inviter.send_06(START + 1).unwrap();
    joiner.recv_06(START + 2, Storage::Ok, &m06);
    // Second 06 for another group, after binding.
    let y = Ygj1 { created_ms: 5, kind: 2, group: G2, request: vec![] }.encode().unwrap();
    // A forged 06 with a counter libsignal has not seen, so only the group check can refuse it.
    let forged = Msg::Invitation({
        let mut v = vec![2];
        v.extend(9_999u32.to_be_bytes());
        v.extend(&y);
        v
    });
    let r = joiner.recv_06(START + 3, Storage::Ok, &forged);
    t.l(format!("06 for another group {r:?}"));
    assert_eq!(r, Step::Refused(Refusal::ChangedGroup));
    assert!(joiner.live(START + 4));
    // 07 cases at the sponsor.
    let send = |j: &mut Side, group: [u8; 16], r: &[u8]| j.send_07(START + 5, group, r).unwrap();
    let m = send(&mut joiner, G2, &make_request(G2, c, true, b"x"));
    let r = inviter.recv_07(START + 6, Storage::Ok, &mut store, &m);
    t.l(format!("07 for another group {r:?}"));
    assert_eq!(r, Step::Refused(Refusal::ChangedGroup));
    let m = send(&mut joiner, G1, &make_request(G1, [0x99; 32], true, b"x"));
    let r = inviter.recv_07(START + 7, Storage::Ok, &mut store, &m);
    t.l(format!("07 candidate is not the peer {r:?}"));
    assert_eq!(r, Step::Refused(Refusal::CandidateNotPeer));
    let m = send(&mut joiner, G1, &make_request(G2, c, true, b"x"));
    let r = inviter.recv_07(START + 8, Storage::Ok, &mut store, &m);
    t.l(format!("07 request group differs from outer {r:?}"));
    assert_eq!(r, Step::Terminal(Terminal::RequestGroupDiffersFromOuter));
    let m = send(&mut joiner, G1, &make_request(G1, c, false, b"x"));
    let r = inviter.recv_07(START + 9, Storage::Ok, &mut store, &m);
    t.l(format!("07 bad signature {r:?}"));
    assert_eq!(r, Step::Terminal(Terminal::BadSignature));
    assert!(store.jobs.is_empty(), "nothing saved for any of these");
    assert!(inviter.live(START + 10));
    let m = send(&mut joiner, G1, &req(&c));
    assert_eq!(inviter.recv_07(START + 11, Storage::Ok, &mut store, &m), Step::Accepted);
    t.check("wrong-group-peer-candidate.txt");
}

#[test]
fn early_07_aborts_in_both_orders() {
    for inv_init in [true, false] {
        let mut t = Trace::default();
        let mut store = JobStore::default();
        let (mut inviter, joiner, jid) = ready(inv_init, true, &mut t); // joiner pre-bound: it can send 07
        let c = cand(&jid);
        let mut joiner = joiner;
        // The inviter has not sent 06; the joiner (pre-bound by a test) sends a 07 first.
        let m = joiner.send_07(START + 1, G1, &req(&c)).unwrap();
        let r = inviter.recv_07(START + 2, Storage::Ok, &mut store, &m);
        t.l(format!("07 before 06 {r:?}"));
        assert_eq!(r, Step::Aborted(Abort::OutOfPhase(0x07)));
        assert!(!inviter.live(START + 3));
        assert_eq!(inviter.recv_07(START + 3, Storage::Ok, &mut store, &m), Step::AttemptOver);
        assert!(store.jobs.is_empty());
        t.check(if inv_init { "early-07-inviter-initiator.txt" } else { "early-07-inviter-responder.txt" });
    }
}

// ------------------------------------------------------------------ replay versus fresh, storage

#[test]
fn exact_replay_is_a_duplicate_and_fresh_encryption_is_a_repeat() {
    let mut t = Trace::default();
    let mut store = JobStore::default();
    let (mut inviter, mut joiner, jid) = ready(true, false, &mut t);
    let c = cand(&jid);
    let m06 = inviter.send_06(START + 1).unwrap();
    joiner.recv_06(START + 2, Storage::Ok, &m06);
    let m07 = joiner.send_07(START + 3, G1, &req(&c)).unwrap();
    assert_eq!(inviter.recv_07(START + 4, Storage::Ok, &mut store, &m07), Step::Accepted);
    let snap = store.clone();
    assert_eq!(inviter.recv_07(START + 5, Storage::Ok, &mut store, &m07), Step::LibsignalDuplicate);
    let fresh = joiner.send_07(START + 6, G1, &req(&c)).unwrap();
    assert_ne!(m07.encode(), fresh.encode());
    assert_eq!(inviter.recv_07(START + 7, Storage::Ok, &mut store, &fresh), Step::Repeat);
    let diff = joiner.send_07(START + 8, G1, &make_request(G1, c, true, b"different")).unwrap();
    assert_eq!(inviter.recv_07(START + 9, Storage::Ok, &mut store, &diff), Step::Refused(Refusal::DifferentRequest));
    assert_eq!(store, snap, "none of the three changed the saved job");
    // After publication the bytes are gone; a late copy (fresh or different) meets the evidence.
    store.publish(&key(&c), START + 10);
    let late = joiner.send_07(START + 11, G1, &req(&c)).unwrap();
    assert_eq!(inviter.recv_07(START + 12, Storage::Ok, &mut store, &late), Step::LateCopy);
    let late2 = joiner.send_07(START + 13, G1, &make_request(G1, c, true, b"different")).unwrap();
    assert_eq!(inviter.recv_07(START + 14, Storage::Ok, &mut store, &late2), Step::LateCopy);
    assert!(store.jobs.is_empty());
    t.l("duplicate, repeat, different-refused, late copies refused by evidence: all as asserted");
    t.check("replay-vs-fresh.txt");
}

#[test]
fn storage_below_the_floor_drops_before_libsignal_and_the_same_bytes_work_later() {
    let mut t = Trace::default();
    let mut store = JobStore::default();
    let (mut inviter, mut joiner, jid) = ready(true, false, &mut t);
    let c = cand(&jid);
    let m06 = inviter.send_06(START + 1).unwrap();
    assert_eq!(joiner.recv_06(START + 2, Storage::BelowFloor, &m06), Step::Retryable);
    assert_eq!(joiner.phase.group_join().unwrap().bound, None);
    // libsignal did not run, so the very same bytes are accepted once storage recovers.
    assert_eq!(joiner.recv_06(START + 3, Storage::Ok, &m06), Step::Accepted);
    let m07 = joiner.send_07(START + 4, G1, &req(&c)).unwrap();
    assert_eq!(inviter.recv_07(START + 5, Storage::BelowFloor, &mut store, &m07), Step::Retryable);
    assert!(store.jobs.is_empty());
    assert_eq!(inviter.phase.group_join().unwrap().request, None);
    assert_eq!(inviter.recv_07(START + 6, Storage::Ok, &mut store, &m07), Step::Accepted);
    // A refusal never ends the attempt, and it is not terminal.
    assert!(inviter.live(START + 7));
    t.l("below floor: Retryable twice, then the same bytes Accepted");
    t.check("storage-refusal.txt");
}

// ------------------------------------------------------------------ deadline races

#[test]
fn deadline_races_end_exactly_at_start_plus_period() {
    let mut t = Trace::default();
    let mut store = JobStore::default();
    let (mut inviter, mut joiner, jid) = ready(true, false, &mut t);
    let c = cand(&jid);
    let m06 = inviter.send_06(START + 1).unwrap();
    joiner.recv_06(START + 2, Storage::Ok, &m06);
    // One millisecond before: accepted. Exactly at the deadline: the attempt is over.
    let m07 = joiner.send_07(DEADLINE - 1, G1, &req(&c)).unwrap();
    assert!(joiner.send_07(DEADLINE, G1, &req(&c)).is_none());
    assert_eq!(joiner.screen(DEADLINE - 1), Screen::RequestSent);
    assert_eq!(joiner.screen(DEADLINE), Screen::RequestSent, "no countdown or retry text on the screen");
    assert_eq!(inviter.recv_07(DEADLINE - 1, Storage::Ok, &mut store, &m07), Step::Accepted);
    t.l("07 accepted at deadline - 1; joiner screen RequestSent at both");
    // Publish at deadline - 1 wins; at the deadline the job cancels instead.
    let mut a = store.clone();
    assert_eq!(a.publish(&key(&c), DEADLINE - 1), JobOutcome::Published);
    let mut b = store.clone();
    assert_eq!(b.publish(&key(&c), DEADLINE), JobOutcome::Cancelled);
    t.l("publish at deadline - 1: Published; at deadline: Cancelled");
    // A sweep at exactly the deadline cancels a pending job; one millisecond earlier leaves it.
    let mut s1 = store.clone();
    s1.sweep(DEADLINE - 1);
    assert_eq!(s1.jobs.len(), 1);
    let mut s2 = store.clone();
    s2.sweep(DEADLINE);
    assert!(s2.jobs.is_empty());
    assert_eq!(s2.evidence[&key(&c)].outcome, JobOutcome::Cancelled);
    // Evidence lives 24 hours after the deadline and is gone at exactly that instant.
    let end = DEADLINE + EVIDENCE_MS;
    assert!(s2.evidence_at(&key(&c), end - 1).is_some());
    assert!(s2.evidence_at(&key(&c), end).is_none());
    s2.sweep(end - 1);
    assert_eq!(s2.evidence.len(), 1);
    s2.sweep(end);
    assert!(s2.evidence.is_empty());
    t.l("sweep at deadline - 1 keeps the job, at deadline cancels it; evidence gone at deadline + 24 h exactly");
    // A cancelled job never publishes later.
    assert_eq!(s2.publish(&key(&c), DEADLINE - 1), JobOutcome::Cancelled);
    assert!(s2.jobs.is_empty());
    // The sponsor stops processing at the deadline, so a copy at the deadline is not read at all.
    let late = joiner.send_07(DEADLINE - 2, G1, &req(&c)).unwrap();
    assert_eq!(inviter.recv_07(DEADLINE, Storage::Ok, &mut store, &late), Step::AttemptOver);
    t.check("deadline-races.txt");
}

#[test]
fn the_joiner_screen_has_no_joined_state() {
    let mut t = Trace::default();
    let (mut inviter, mut joiner, _) = ready(false, false, &mut t);
    assert_eq!(joiner.screen(START), Screen::WaitingForInvitation);
    let m06 = inviter.send_06(START + 1).unwrap();
    joiner.recv_06(START + 2, Storage::Ok, &m06);
    assert_eq!(joiner.screen(START + 2), Screen::InvitationReceived);
    // The joiner receives nothing back for a 07: anything arriving of type 07 is an abort.
    let m07 = joiner.send_07(START + 3, G1, &req(&[3; 32])).unwrap();
    assert_eq!(joiner.recv_06(START + 4, Storage::Ok, &m07), Step::Aborted(Abort::OutOfPhase(0x07)));
    assert_eq!(joiner.screen(START + 4), Screen::RequestSent);
}

#[test]
fn screen_closes_and_the_chat_list_entry_waits_then_becomes_the_group() {
    let mut t = Trace::default();
    let (mut inviter, mut joiner, jid) = ready(true, false, &mut t);
    let mut list = JoinerList::default();
    let mut seen = vec![joiner.screen(START)];
    assert_eq!(list.entry, None);
    seen.push(joiner.screen(START));
    let m06 = inviter.send_06(START + 1).unwrap();
    joiner.recv_06(START + 2, Storage::Ok, &m06);
    seen.push(joiner.screen(START + 2));
    joiner.send_07(START + 3, G1, &req(&cand(&jid))).unwrap();
    list.request_sent(G1);
    seen.push(joiner.screen(START + 3));
    joiner.close_screen();
    seen.push(joiner.screen(START + 4));
    t.l(format!("screens {seen:?}"));
    assert_eq!(seen, [Screen::WaitingForInvitation, Screen::WaitingForInvitation, Screen::InvitationReceived, Screen::RequestSent, Screen::Closed]);
    // The entry outlives the ten-minute link deadline: nothing about the link shows in the list.
    assert_eq!(joiner.screen(DEADLINE + 1), Screen::Closed);
    assert_eq!(list.entry, Some(ListEntry::Waiting(G1)));
    // Only the ordinary group route turns it into the chat; another group does not.
    assert!(!list.group_arrived(G2));
    assert_eq!(list.entry, Some(ListEntry::Waiting(G1)));
    assert!(list.group_arrived(G1));
    assert_eq!(list.entry, Some(ListEntry::Group(G1)));
    list.remove_waiting(); // a real chat is not removed by the waiting-entry control
    assert_eq!(list.entry, Some(ListEntry::Group(G1)));
    // Removing the waiting entry clears it; a later arrival finds nothing to turn into a chat here.
    let mut l2 = JoinerList::default();
    l2.request_sent(G1);
    l2.remove_waiting();
    assert_eq!(l2.entry, None);
    assert!(!l2.group_arrived(G1));
    t.l("entry: Waiting -> Group on arrival; removal clears; deadline does not touch it");
    t.check("joiner-screen-and-list.txt");
}
