//! `MemberReturn` (profile backup specification 10.2): who may author one, which one is
//! effective, membership terms, and that it never changes membership. Every ordering test inserts
//! the same events in every order and compares the derived state, and compares
//! `insert_with_state` with a full replay.
mod common;
use common::*;
use libsignal_protocol::{kem, IdentityKeyPair, KeyPair, PrivateKey};
use rand::{rngs::OsRng, TryRngCore};
use yap_groups::*;

/// A real `YGK1` record (group encryption 3.2) for the identity made from `seed`.
fn bundle(seed: u8, purpose: u8) -> Vec<u8> {
    let private = PrivateKey::deserialize(&[seed; 32]).unwrap();
    let public = private.public_key().unwrap();
    let pair = IdentityKeyPair::new(public.into(), private);
    let mut rng = OsRng.unwrap_err();
    let spk = KeyPair::generate(&mut rng);
    let kyber = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut rng);
    let spk_public = spk.public_key.serialize();
    let kyber_public = kyber.public_key.serialize();
    let spk_sig = pair
        .private_key()
        .calculate_signature(&spk_public, &mut rng)
        .unwrap();
    let kyber_sig = pair
        .private_key()
        .calculate_signature(&kyber_public, &mut rng)
        .unwrap();
    let id = 7u32;
    let mut out = b"YGK1".to_vec();
    out.push(purpose);
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(pair.identity_key().serialize().as_ref());
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&spk_public);
    out.extend_from_slice(&spk_sig);
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&kyber_public);
    out.extend_from_slice(&kyber_sig);
    assert_eq!(out.len(), BUNDLE_LEN);
    out
}

fn ret_body(seed: u8, epoch: u64) -> Body {
    Body::MemberReturn {
        epoch,
        catch_up_bundle: bundle(seed, 1),
        fallback_inbox_key: [seed ^ 0x55; 32],
    }
}

fn make_return(who: &Identity, seed: u8, parents: Vec<Hash>, epoch: u64) -> Event {
    Event::create(who, group_id(), parents, ret_body(seed, epoch)).unwrap()
}

fn effective(state: &GroupState, who: &Identity) -> Option<(Hash, u64)> {
    state
        .effective_return(&who.key())
        .map(|(h, r)| (h, r.epoch))
}

/// All orderings of `items` (small sets only).
fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..items.len() {
        let mut rest = items.to_vec();
        let first = rest.remove(i);
        for mut tail in permutations(&rest) {
            tail.insert(0, first.clone());
            out.push(tail);
        }
    }
    out
}

/// Inserts `events` into a copy of `base` in the given order, parking any whose parents are not
/// there yet and retrying, so any permutation of a causally closed set ends with every event in.
fn insert_all(base: &Log, events: &[Event]) -> Log {
    let mut log = base.clone();
    let mut pending: Vec<Event> = events.to_vec();
    while !pending.is_empty() {
        let before = pending.len();
        pending.retain(|e| log.insert(e.clone()).is_err());
        assert!(pending.len() < before, "events do not fit together");
    }
    log
}

/// The state is the same in every insertion order, and equal to a replay in causal order.
fn same_in_every_order(base: &Log, events: &[Event]) -> GroupState {
    let reference = insert_all(base, events).state().unwrap();
    for order in permutations(events) {
        let log = insert_all(base, &order);
        assert_eq!(log.state().unwrap(), reference, "state depends on order");
    }
    reference
}

#[test]
fn a_return_with_sixteen_parents_is_2451_bytes_and_round_trips() {
    let (_, a, _) = normal_group(true);
    let parents: Vec<Hash> = (1..=16u8).map(|i| [i; 32]).collect();
    let e = Event::create(&a, group_id(), parents, ret_body(1, 5)).unwrap();
    assert_eq!(e.encode().len(), 2451);
    assert_eq!(Event::decode(&e.encode()).unwrap(), e);
    // A bundle of the wrong length cannot be built at all.
    assert!(Event::create(
        &a,
        group_id(),
        vec![[1; 32]],
        Body::MemberReturn {
            epoch: 1,
            catch_up_bundle: vec![0; BUNDLE_LEN - 1],
            fallback_inbox_key: [0; 32],
        }
    )
    .is_err());
}

#[test]
fn the_bundle_check_demands_purpose_one_the_authors_key_and_good_signatures() {
    let a = id(1);
    let good = bundle(1, 1);
    assert!(catch_up_bundle_is_valid_for(&a.key(), &good));
    assert!(
        !catch_up_bundle_is_valid_for(&id(2).key(), &good),
        "another member's"
    );
    assert!(
        !catch_up_bundle_is_valid_for(&a.key(), &bundle(1, 2)),
        "purpose 2"
    );
    let mut tampered = good.clone();
    tampered[100] ^= 1; // inside the signed pre-key signature
    assert!(!catch_up_bundle_is_valid_for(&a.key(), &tampered));
    let mut tampered = good.clone();
    tampered[1750] ^= 1; // inside the post-quantum signature
    assert!(!catch_up_bundle_is_valid_for(&a.key(), &tampered));
    let mut zero_id = good;
    zero_id[5..9].copy_from_slice(&0u32.to_be_bytes());
    assert!(!catch_up_bundle_is_valid_for(&a.key(), &zero_id));
}

#[test]
fn an_active_member_may_return_and_it_changes_nothing_else() {
    let (mut log, people) = group_of(3, false, true);
    let before = log.state().unwrap();
    let m = &people[2];
    let heads = log.heads();
    let r = make_return(m, 3, heads, 100);
    let h = log.insert(r).unwrap();
    assert_eq!(log.is_valid(&h), Some(true));
    let after = log.state().unwrap();
    assert_eq!(effective(&after, m), Some((h, 100)));
    let mut stripped = after.clone();
    stripped.returns.clear();
    let mut base = before.clone();
    base.returns.clear();
    assert_eq!(
        stripped, base,
        "membership, roles, votes and settings are untouched"
    );
}

#[test]
fn bad_bundles_and_inactive_authors_are_stored_and_ignored() {
    let (mut log, people) = group_of(4, false, true);
    let m = &people[2];
    let heads = log.heads();
    let wrong_purpose = Event::create(
        m,
        group_id(),
        heads.clone(),
        Body::MemberReturn {
            epoch: 9,
            catch_up_bundle: bundle(3, 2),
            fallback_inbox_key: [1; 32],
        },
    )
    .unwrap();
    let not_theirs = Event::create(
        m,
        group_id(),
        heads.clone(),
        Body::MemberReturn {
            epoch: 9,
            catch_up_bundle: bundle(4, 1),
            fallback_inbox_key: [1; 32],
        },
    )
    .unwrap();
    for e in [wrong_purpose, not_theirs] {
        let h = log.insert(e).unwrap();
        assert_eq!(log.is_valid(&h), Some(false));
    }
    assert!(effective(&log.state().unwrap(), m).is_none());

    // A removed member's return is stored and ignored, and so is a member who left.
    let (mut log, a, b) = normal_group(true);
    let c = id(3);
    add(&mut log, &a, &b, &c);
    let d = id(4);
    add(&mut log, &a, &b, &d);
    log.append(&a, Body::AdminRemove { target: c.key() })
        .unwrap();
    log.append(&d, Body::Leave).unwrap();
    let heads = log.heads();
    for (who, seed) in [(&c, 3u8), (&d, 4u8)] {
        let h = log
            .insert(make_return(who, seed, heads.clone(), 50))
            .unwrap();
        assert_eq!(
            log.is_valid(&h),
            Some(false),
            "an inactive author cannot return"
        );
    }
    let state = log.state().unwrap();
    assert!(!state.is_active(&c.key()) && !state.is_active(&d.key()));
    assert!(state.returns.is_empty());
}

#[test]
fn highest_epoch_wins_and_equal_epochs_go_to_the_lowest_hash() {
    let (log, people) = group_of(3, false, true);
    let m = &people[2];
    let heads = log.heads();
    let low = make_return(m, 3, heads.clone(), 5);
    let high = make_return(m, 3, heads.clone(), 8);
    let state = same_in_every_order(&log, &[low.clone(), high.clone()]);
    assert_eq!(effective(&state, m), Some((high.hash(), 8)));

    let tie_a = make_return(m, 3, heads.clone(), 8);
    let mut tie_b = make_return(m, 3, heads.clone(), 8);
    // Two different bundles at the same epoch.
    if let Body::MemberReturn {
        fallback_inbox_key, ..
    } = &mut tie_b.body
    {
        *fallback_inbox_key = [0xEE; 32];
    }
    let tie_b = Event::create(m, group_id(), heads, tie_b.body.clone()).unwrap();
    let winner = tie_a.hash().min(tie_b.hash());
    let state = same_in_every_order(&log, &[low, tie_a, tie_b]);
    assert_eq!(effective(&state, m), Some((winner, 8)));
}

#[test]
fn a_leave_made_after_the_backup_is_never_undone_by_a_return() {
    let (base, people) = group_of(3, false, true);
    let m = &people[2];
    let backup_heads = base.heads();
    let leave = Event::create(m, group_id(), backup_heads.clone(), Body::Leave).unwrap();
    // The restored phone cites the heads it held at backup time, not the leave.
    let r = make_return(m, 3, backup_heads, 99);
    let state = same_in_every_order(&base, &[leave.clone(), r.clone()]);
    assert!(!state.is_active(&m.key()), "the leave stands");
    assert!(
        effective(&state, m).is_none(),
        "an inactive member has no effective return"
    );
    let log = insert_all(&base, &[r.clone(), leave.clone()]);
    assert_eq!(
        log.is_valid(&r.hash()),
        Some(true),
        "valid at its own parents"
    );
    assert_eq!(log.is_valid(&leave.hash()), Some(true));
}

#[test]
fn a_return_concurrent_with_a_removal_changes_no_membership_and_counts_for_nothing() {
    let (mut log, a, b) = normal_group(true);
    let c = id(3);
    add(&mut log, &a, &b, &c);
    let heads = log.heads();
    let remove = Event::create(
        &a,
        group_id(),
        heads.clone(),
        Body::AdminRemove { target: c.key() },
    )
    .unwrap();
    let ret = make_return(&c, 3, heads, 5);
    let state = same_in_every_order(&log, &[remove, ret]);
    assert!(!state.is_active(&c.key()));
    assert!(state.effective_return(&c.key()).is_none());
}

/// A normal group of a (SuperAdmin), b and c; c returns at `epoch_one` in term one, then leaves
/// (or is removed), is admitted again, and the caller adds the term-two events.
struct Terms {
    log: Log,
    a: Identity,
    c: Identity,
    first_return: Hash,
    readmitted_at: Hash,
}

fn terms(by_removal: bool, epoch_one: u64) -> Terms {
    let (mut log, a, b) = normal_group(true);
    let c = id(3);
    add(&mut log, &a, &b, &c);
    let first_return = log.append(&c, ret_body_for(&c, 3, epoch_one)).unwrap();
    if by_removal {
        log.append(&a, Body::AdminRemove { target: c.key() })
            .unwrap();
    } else {
        log.append(&c, Body::Leave).unwrap();
    }
    let request = join_request(&c, log.group());
    let readmitted_at = log.append(&a, Body::AdminAdd { request }).unwrap();
    Terms {
        log,
        a,
        c,
        first_return,
        readmitted_at,
    }
}

fn ret_body_for(_who: &Identity, seed: u8, epoch: u64) -> Body {
    ret_body(seed, epoch)
}

#[test]
fn a_higher_epoch_return_of_an_earlier_term_cannot_win_again() {
    for by_removal in [false, true] {
        let mut t = terms(by_removal, 9);
        // The joined_at really changes on re-admission, and the earlier stay is on record.
        let state = t.log.state().unwrap();
        let member = &state.members[&t.c.key()];
        assert_eq!(member.joined_at, t.readmitted_at);
        assert_eq!(member.earlier_terms.len(), 1);
        // Term one's return is valid but not eligible: the member has no effective return.
        assert_eq!(t.log.is_valid(&t.first_return), Some(true));
        assert!(state.effective_return(&t.c.key()).is_none());
        // Term two: a return at epoch 3 is the only eligible one although 9 is higher.
        let two = t.log.append(&t.c, ret_body(3, 3)).unwrap();
        let state = t.log.state().unwrap();
        assert_eq!(effective(&state, &t.c), Some((two, 3)));
        assert_eq!(state.returns[&t.c.key()].len(), 2);
        let _ = &t.a;
    }
}

#[test]
fn terms_hold_in_every_insertion_order_and_against_a_replay() {
    // Build the events of a stay, a return in it, a leave, a re-admission and a term-two return,
    // all as one causally closed set over a base of founders, and compare every order.
    let (base, a, b) = normal_group(true);
    let mut base = base;
    let c = id(3);
    add(&mut base, &a, &b, &c);
    let mut scratch = base.clone();
    let r1 = scratch.append(&c, ret_body(3, 9)).unwrap();
    let leave = scratch.append(&c, Body::Leave).unwrap();
    let readmit = scratch
        .append(
            &a,
            Body::AdminAdd {
                request: join_request(&c, scratch.group()),
            },
        )
        .unwrap();
    let r2 = scratch.append(&c, ret_body(3, 3)).unwrap();
    let events: Vec<Event> = [r1, leave, readmit, r2]
        .iter()
        .map(|h| scratch.get(h).unwrap().clone())
        .collect();
    let state = same_in_every_order(&base, &events);
    assert_eq!(effective(&state, &c), Some((r2, 3)));
    // The shortcut and the full derivation agree at every step of the chain.
    let mut log = base.clone();
    let mut running = log.state().unwrap();
    for e in &events {
        let (_, next) = log.insert_with_state(e.clone(), &running).unwrap();
        assert_eq!(next, log.state().unwrap());
        running = next;
    }
    assert_eq!(running, state);
}

#[test]
fn a_return_concurrent_with_the_readmission_belongs_to_the_old_term() {
    let (mut log, a, b) = normal_group(true);
    let c = id(3);
    add(&mut log, &a, &b, &c);
    let leave = log.append(&c, Body::Leave).unwrap();
    let after_leave = log.heads();
    assert_eq!(after_leave, vec![leave]);
    // Cited parents are the heads before the leave: the stay that has ended.
    let stale_parents = log.get(&leave).unwrap().parents.clone();
    let stale = make_return(&c, 3, stale_parents, 77);
    let readmit = Event::create(
        &a,
        group_id(),
        after_leave,
        Body::AdminAdd {
            request: join_request(&c, group_id()),
        },
    )
    .unwrap();
    let state = same_in_every_order(&log, &[stale.clone(), readmit]);
    assert!(state.is_active(&c.key()));
    assert!(
        state.effective_return(&c.key()).is_none(),
        "the old stay's return is ignored"
    );
    assert!(state.returns.contains_key(&c.key()), "but it is stored");
    assert_eq!(effective(&state, &c), None);
    let _ = stale;
}

#[test]
fn a_readmitted_member_who_never_returns_has_no_effective_return() {
    let t = terms(false, 4);
    let state = t.log.state().unwrap();
    assert!(state.is_active(&t.c.key()));
    assert!(state.effective_return(&t.c.key()).is_none());
}

#[test]
fn founders_and_each_admitting_kind_give_a_term() {
    // Genesis: both founders. AdminAdd: a normal group. Admit: a collective.
    let (mut log, a, b) = normal_group(true);
    for (who, seed) in [(&a, 1u8), (&b, 2u8)] {
        let h = log.append(who, ret_body(seed, 1)).unwrap();
        let state = log.state().unwrap();
        let term = state.current_term(&who.key()).unwrap();
        assert_eq!(term, log.genesis().unwrap(), "a founder's term is genesis");
        assert_eq!(effective(&state, who), Some((h, 1)));
    }
    let c = id(3);
    add(&mut log, &a, &b, &c); // normal group: propose, approve, admit
    let admitted = log.state().unwrap().members[&c.key()].joined_at;
    let h = log.append(&c, ret_body(3, 2)).unwrap();
    let state = log.state().unwrap();
    assert_eq!(state.returns[&c.key()][&h].term, admitted);

    let (mut collective, a, b) = new_group(false, true);
    let d = id(4);
    add(&mut collective, &a, &b, &d);
    let admitted = collective.state().unwrap().members[&d.key()].joined_at;
    let h = collective.append(&d, ret_body(4, 2)).unwrap();
    assert_eq!(
        collective.state().unwrap().returns[&d.key()][&h].term,
        admitted
    );
}

#[test]
fn a_collective_member_gets_the_same_effective_rule() {
    let (log, people) = group_of(4, false, true);
    let m = &people[3];
    let heads = log.heads();
    let r1 = make_return(m, 4, heads.clone(), 3);
    let r2 = make_return(m, 4, heads, 3);
    let state = same_in_every_order(&log, &[r1.clone(), r2.clone()]);
    assert_eq!(effective(&state, m).unwrap().0, r1.hash().min(r2.hash()));
}

#[test]
fn a_128_member_group_derives_and_every_member_can_return() {
    let (mut log, a, _b) = normal_group(true);
    let mut people = vec![id(1)];
    assert_eq!(a.key(), people[0].key());
    for seed in 2..=128u8 {
        let who = id(seed);
        let request = join_request(&who, log.group());
        log.append(&a, Body::AdminAdd { request }).unwrap();
        people.push(who);
    }
    assert_eq!(log.state().unwrap().active_count(), 128);
    let heads = log.heads();
    let mut expected = Vec::new();
    for (i, who) in people.iter().enumerate() {
        let seed = (i + 1) as u8;
        let r = Event::create(
            who,
            group_id(),
            heads.clone(),
            ret_body(seed, 10 + i as u64),
        )
        .unwrap();
        let h = log.insert(r).unwrap();
        assert_eq!(log.is_valid(&h), Some(true));
        expected.push((h, 10 + i as u64));
    }
    let state = log.state().unwrap();
    for (who, want) in people.iter().zip(expected) {
        assert_eq!(effective(&state, who), Some(want));
    }
    assert_eq!(state.active_count(), 128);
}

#[test]
fn a_return_cites_missing_parents_and_waits() {
    let (mut log, people) = group_of(3, false, true);
    let m = &people[2];
    let unseen = [0xAB; 32];
    let r = make_return(m, 3, vec![unseen], 4);
    match log.insert(r) {
        Err(Error::MissingParents(missing)) => assert_eq!(missing, vec![unseen]),
        other => panic!("expected missing parents, got {other:?}"),
    }
    assert!(log.state().unwrap().returns.is_empty());
}
