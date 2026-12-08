//! Hand-overs bound to the selected return, and key generations ordered epoch first (profile
//! backup specification 10.2, "Key generations and the epoch"; check A9 and its trace).
mod common;
use common::*;
use libsignal_protocol::{kem, IdentityKeyPair, KeyPair, PrivateKey};
use rand::{rngs::OsRng, TryRngCore};
use yap_groups::generations::{
    judge_handover, record_is_current, HighWater, Refusal, Triple, Verdict, NO_RETURN,
};
use yap_groups::*;

fn bundle(seed: u8) -> Vec<u8> {
    let private = PrivateKey::deserialize(&[seed; 32]).unwrap();
    let public = private.public_key().unwrap();
    let pair = IdentityKeyPair::new(public.into(), private);
    let mut rng = OsRng.unwrap_err();
    let spk = KeyPair::generate(&mut rng);
    let kyber = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut rng);
    let (sp, kp) = (spk.public_key.serialize(), kyber.public_key.serialize());
    let ssig = pair
        .private_key()
        .calculate_signature(&sp, &mut rng)
        .unwrap();
    let ksig = pair
        .private_key()
        .calculate_signature(&kp, &mut rng)
        .unwrap();
    let id = 9u32.to_be_bytes();
    let mut out = b"YGK1".to_vec();
    out.push(1);
    out.extend_from_slice(&id);
    out.extend_from_slice(&id);
    out.extend_from_slice(pair.identity_key().serialize().as_ref());
    out.extend_from_slice(&id);
    out.extend_from_slice(&sp);
    out.extend_from_slice(&ssig);
    out.extend_from_slice(&id);
    out.extend_from_slice(&kp);
    out.extend_from_slice(&ksig);
    out
}

fn ret(who: &Identity, seed: u8, parents: Vec<Hash>, epoch: u64, inbox: u8) -> Event {
    Event::create(
        who,
        group_id(),
        parents,
        Body::MemberReturn {
            epoch,
            catch_up_bundle: bundle(seed),
            fallback_inbox_key: [inbox; 32],
        },
    )
    .unwrap()
}

fn judge(log: &Log, who: &Identity, epoch: u64, hash: &Hash) -> Verdict {
    judge_handover(log, &log.state().unwrap(), &who.key(), epoch, hash)
}

#[test]
fn order_is_epoch_first_then_generation_within_a_return() {
    let r = [7; 32];
    assert!(Triple::new(2, r, 1) > Triple::new(1, r, 9));
    assert!(Triple::new(2, r, 2) > Triple::new(2, r, 1));
    assert_eq!(Triple::before_returns(3), Triple::new(0, NO_RETURN, 3));
}

#[test]
fn a_member_with_no_return_sends_epoch_zero_and_a_zero_hash() {
    let (log, people) = group_of(3, false, true);
    let m = &people[2];
    assert_eq!(judge(&log, m, 0, &NO_RETURN), Verdict::Accept);
    // Epoch with no hash is refused.
    assert_eq!(
        judge(&log, m, 4, &NO_RETURN),
        Verdict::Refuse(Refusal::EpochMismatch)
    );
}

#[test]
fn a_zero_hash_from_a_member_who_has_a_return_is_refused() {
    let (mut log, people) = group_of(3, false, true);
    let m = &people[2];
    let r = ret(m, 3, log.heads(), 5, 1);
    let h = log.insert(r).unwrap();
    assert_eq!(
        judge(&log, m, 0, &NO_RETURN),
        Verdict::Refuse(Refusal::NoReturnNamed),
        "a delayed old YGH1 after a return is refused"
    );
    assert_eq!(
        judge(&log, m, 5, &h),
        Verdict::Accept,
        "a new generation at the restored epoch"
    );
    assert_eq!(
        judge(&log, m, 4, &h),
        Verdict::Refuse(Refusal::BelowEffective),
        "an epoch below the effective return's"
    );
    assert_eq!(
        judge(&log, m, 6, &h),
        Verdict::Refuse(Refusal::EpochMismatch),
        "an epoch that is not the named return's"
    );
}

#[test]
fn a_hash_that_is_not_a_return_by_the_sender_is_refused() {
    let (log, people) = group_of(3, false, true);
    let (m, other) = (&people[2], &people[1]);
    let genesis = log.genesis().unwrap();
    assert_eq!(
        judge(&log, m, 1, &genesis),
        Verdict::Refuse(Refusal::NotAReturn)
    );
    let mut log = log;
    let others = log.insert(ret(other, 2, log.heads(), 1, 1)).unwrap();
    assert_eq!(
        judge(&log, m, 1, &others),
        Verdict::Refuse(Refusal::NotAReturn),
        "somebody else's return"
    );
}

#[test]
fn a_hand_over_naming_an_unknown_return_is_held_then_judged_when_it_arrives() {
    let (base, people) = group_of(3, false, true);
    let m = &people[2];
    let r = ret(m, 3, base.heads(), 5, 1);
    let hash = r.hash();
    assert_eq!(judge(&base, m, 5, &hash), Verdict::Hold { ret: hash });
    // Below the effective epoch is refused even though the hash is unknown.
    let mut log = base.clone();
    let low = ret(m, 3, log.heads(), 9, 2);
    log.insert(low).unwrap();
    assert_eq!(
        judge(&log, m, 5, &hash),
        Verdict::Refuse(Refusal::BelowEffective)
    );
    // The held one is dropped when its return arrives and is not the effective one.
    log.insert(r).unwrap();
    assert_eq!(
        judge(&log, m, 5, &hash),
        Verdict::Refuse(Refusal::BelowEffective)
    );
    // A held one for a return that does become effective is accepted.
    let mut log2 = base.clone();
    let r2 = ret(m, 3, log2.heads(), 5, 1);
    let h2 = r2.hash();
    assert_eq!(judge(&log2, m, 5, &h2), Verdict::Hold { ret: h2 });
    log2.insert(r2).unwrap();
    assert_eq!(judge(&log2, m, 5, &h2), Verdict::Accept);
}

/// The trace of check A9: R1 and R2 are valid, eligible returns at the same epoch E, R1 the lower
/// hash. Returns `(low, high)`.
fn tied_returns(base: &Log, m: &Identity) -> (Event, Event) {
    let a = ret(m, 3, base.heads(), 8, 1);
    let b = ret(m, 3, base.heads(), 8, 2);
    if a.hash() < b.hash() {
        (a, b)
    } else {
        (b, a)
    }
}

#[test]
fn a_hand_over_naming_the_loser_of_an_equal_epoch_tie_is_refused_in_either_order() {
    let (base, people) = group_of(3, false, true);
    let m = &people[2];
    let (r1, r2) = tied_returns(&base, m);
    let (h1, h2) = (r1.hash(), r2.hash());
    let mut marks = HighWater::default();
    for first_seen_is_r2 in [true, false] {
        let mut log = base.clone();
        let mut marks_here = HighWater::default();
        if first_seen_is_r2 {
            log.insert(r2.clone()).unwrap();
            // R2 is effective for now: a generation 1 hand-over under it is accepted.
            assert_eq!(judge(&log, m, 8, &h2), Verdict::Accept);
            assert!(marks_here.accept(&m.key(), &Triple::new(8, h2, 1)));
            log.insert(r1.clone()).unwrap();
        } else {
            log.insert(r1.clone()).unwrap();
            log.insert(r2.clone()).unwrap();
        }
        let state = log.state().unwrap();
        assert_eq!(state.effective_return(&m.key()).unwrap().0, h1);
        assert_eq!(
            judge(&log, m, 8, &h2),
            Verdict::Refuse(Refusal::NotEffective),
            "the loser is refused whichever was seen first"
        );
        assert_eq!(judge(&log, m, 8, &h1), Verdict::Accept);
        // The change drops the loser's marks.
        marks_here.retain_effective(&state);
        assert!(marks_here.mark(&m.key(), &h2).is_none());
        assert!(marks_here.accept(&m.key(), &Triple::new(8, h1, 1)));
        marks = marks_here;
    }
    assert_eq!(marks.len(), 1);
}

#[test]
fn a_refused_hand_over_never_advances_the_winners_mark() {
    let (mut log, people) = group_of(3, false, true);
    let m = &people[2];
    let (r1, r2) = tied_returns(&log, m);
    let (h1, h2) = (r1.hash(), r2.hash());
    log.insert(r1).unwrap();
    log.insert(r2).unwrap();
    let state = log.state().unwrap();
    let mut marks = HighWater::default();
    assert!(marks.accept(&m.key(), &Triple::new(8, h1, 4)));
    let before = marks.clone();
    // The judge refuses R2's hand-over, so it never reaches the comparison; and even if a caller
    // skipped the judge, R2's mark is separate from R1's.
    assert_eq!(
        judge(&log, m, 8, &h2),
        Verdict::Refuse(Refusal::NotEffective)
    );
    let mut skipped = marks.clone();
    skipped.accept(&m.key(), &Triple::new(8, h2, 99));
    assert_eq!(skipped.mark(&m.key(), &h1), before.mark(&m.key(), &h1));
    skipped.retain_effective(&state);
    assert_eq!(skipped, before, "R1's mark is identical before and after");
    // A mark is never reset to admit a lower or equal generation under the same return.
    assert!(!marks.accept(&m.key(), &Triple::new(8, h1, 4)));
    assert!(!marks.accept(&m.key(), &Triple::new(8, h1, 3)));
    assert!(marks.accept(&m.key(), &Triple::new(8, h1, 5)));
}

#[test]
fn records_keyed_by_the_return_hash_do_not_alias_even_without_clean_up() {
    // The trace: accept R2 generation 1, then select R1. With the drop suppressed, R1's own
    // generation 1 is still not a duplicate, because the key itself includes the hash.
    let (mut log, people) = group_of(3, false, true);
    let m = &people[2];
    let (r1, r2) = tied_returns(&log, m);
    let (h1, h2) = (r1.hash(), r2.hash());
    log.insert(r2).unwrap();
    let mut marks = HighWater::default();
    assert!(marks.accept(&m.key(), &Triple::new(8, h2, 1)));
    log.insert(r1).unwrap();
    // No retain_effective here.
    assert_eq!(marks.mark(&m.key(), &h1), None, "nothing under (E, R1)");
    assert!(
        marks.accept(&m.key(), &Triple::new(8, h1, 1)),
        "not a duplicate of R2's"
    );
    let state = log.state().unwrap();
    assert!(
        !record_is_current(&state, &m.key(), 8, &h2),
        "R2's records are ignored"
    );
    assert!(record_is_current(&state, &m.key(), 8, &h1));
    assert!(
        !record_is_current(&state, &m.key(), 7, &h1),
        "right hash, wrong epoch"
    );
    // After the clean-up only R1's remain.
    marks.retain_effective(&state);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks.mark(&m.key(), &h1), Some((8, 1)));
}

#[test]
fn the_same_end_state_follows_from_either_arrival_order() {
    let (base, people) = group_of(3, false, true);
    let m = &people[2];
    let (r1, r2) = tied_returns(&base, m);
    let mut ends = Vec::new();
    for order in [[&r1, &r2], [&r2, &r1]] {
        let mut log = base.clone();
        let mut marks = HighWater::default();
        for r in order {
            log.insert(r.clone()).unwrap();
            let state = log.state().unwrap();
            let (effective, _) = state.effective_return(&m.key()).unwrap();
            if effective == r.hash() {
                marks.accept(&m.key(), &Triple::new(8, r.hash(), 1));
            }
            marks.retain_effective(&state);
        }
        ends.push((log.state().unwrap(), marks));
    }
    assert_eq!(ends[0], ends[1]);
}

#[test]
fn a_term_one_hand_over_is_refused_after_term_two_begins() {
    let (mut log, a, b) = normal_group(true);
    let c = id(3);
    add(&mut log, &a, &b, &c);
    let first = log
        .append(
            &c,
            Body::MemberReturn {
                epoch: 9,
                catch_up_bundle: bundle(3),
                fallback_inbox_key: [1; 32],
            },
        )
        .unwrap();
    assert_eq!(judge(&log, &c, 9, &first), Verdict::Accept);
    let mut marks = HighWater::default();
    marks.accept(&c.key(), &Triple::new(9, first, 6));
    log.append(&c, Body::Leave).unwrap();
    log.append(
        &a,
        Body::AdminAdd {
            request: join_request(&c, log.group()),
        },
    )
    .unwrap();
    // Term two has begun and the member has no return in it.
    assert_eq!(
        judge(&log, &c, 9, &first),
        Verdict::Refuse(Refusal::NotEffective)
    );
    assert_eq!(
        judge(&log, &c, 0, &NO_RETURN),
        Verdict::Accept,
        "what the admission itself gave, never the earlier term's return"
    );
    // The term change discards the earlier term's marks.
    marks.retain_effective(&log.state().unwrap());
    assert!(marks.is_empty());
    // A term-two return at a lower epoch is the effective one, and the term-one hash stays refused.
    let second = log
        .append(
            &c,
            Body::MemberReturn {
                epoch: 3,
                catch_up_bundle: bundle(3),
                fallback_inbox_key: [2; 32],
            },
        )
        .unwrap();
    assert_eq!(judge(&log, &c, 3, &second), Verdict::Accept);
    assert_eq!(
        judge(&log, &c, 9, &first),
        Verdict::Refuse(Refusal::NotEffective)
    );
}
