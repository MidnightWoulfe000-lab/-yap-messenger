//! Gate 2 slice 7 (twenty-fourth review B3): vote-log tests over the real
//! `groups/` log. Capture/deletion review is gate 3 and labels are gate 5:
//! neither is covered. The retained-generation model is a stand-in in `src/lib.rs`.

mod common;

use common::*;
use yap_gate2_vote_log::*;
use yap_groups::{
    DeviceKey, Error, Event, Hash, Log, MemberStatus, Rejection, Scope, ScrambleCommand,
    ScrambleGuard,
};

fn ev(log: &Log, h: Hash) -> Event {
    log.get(&h).expect("event is in the log").clone()
}

fn carried(log: &Log, p: &Hash) -> bool {
    log.state().unwrap().revocations[p].carried
}

// 1. Ordinary incremental support below the threshold -----------------------

#[test]
fn support_accumulates_below_the_threshold_and_carries_at_it() {
    let (mut log, v) = group_of(6);
    let p = propose_removal(&mut log, &v[0], &v[5]);
    let first = vote(&mut log, &v[1], p);
    let state = log.state().unwrap();
    let r = &state.revocations[&p];
    assert_eq!(r.threshold, 3);
    assert_eq!(r.supporters.len(), 2, "proposer and one vote are kept");
    assert!(!r.carried);
    assert!(
        state.is_active(&v[5].key()),
        "below threshold: nobody removed"
    );
    assert_eq!(log.is_valid(&p), Some(true));
    assert_eq!(log.is_valid(&first), Some(true));

    vote(&mut log, &v[2], p);
    assert!(carried(&log, &p));
    assert!(!log.state().unwrap().is_active(&v[5].key()));
}

// 2. Replaced-generation evidence is refused without recording --------------

#[test]
fn replaced_generation_evidence_with_missing_votes_rolls_back() {
    let (mut sender, v) = group_of(6);
    let before = sender.clone();
    let p = propose_removal(&mut sender, &v[0], &v[5]);
    let v1 = vote(&mut sender, &v[1], p);
    let v2 = vote(&mut sender, &v[2], p);

    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&sender, &[p], 1_000);

    // The receiver has none of the removal yet.
    let mut rx = before.clone();
    let len = rx.len();
    // A vote whose parents are missing: refused, nothing recorded.
    for _ in 0..2 {
        assert_eq!(
            ring.accept(&mut rx, 1, Item::Evidence(&ev(&sender, v2))),
            Verdict::Later,
            "a vote whose parents are missing is refused and may come again"
        );
    }
    assert_eq!(rx.len(), len);
    // Re-evaluate with the proposal known only as evidence: the proposal alone
    // arrives, is well formed, but P is not carried: refused, rolled back.
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Evidence(&ev(&sender, p))),
        Verdict::Later
    );
    assert_eq!(rx.len(), len, "a refusal for missing votes records nothing");
    // The same ciphertext can come again, with the same answer.
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Evidence(&ev(&sender, p))),
        Verdict::Later
    );
    assert_eq!(rx.len(), len);

    // Ordinary receive path: individually valid proposals and votes are stored
    // incrementally and support below the threshold is kept.
    rx.insert(ev(&sender, p)).unwrap();
    rx.insert(ev(&sender, v1)).unwrap();
    assert_eq!(rx.state().unwrap().revocations[&p].supporters.len(), 2);
    assert!(!carried(&rx, &p));
    // The last vote is evidence under the replaced generation: now accepted.
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Evidence(&ev(&sender, v2))),
        Verdict::Accepted
    );
    assert!(carried(&rx, &p));
    assert_eq!(rx.len(), len + 3);
}

// 3. Parent waiting ----------------------------------------------------------

#[test]
fn a_vote_waits_for_a_missing_parent_and_is_stored_when_it_arrives() {
    let (mut sender, v) = group_of(6);
    let mut rx = sender.clone();
    let p = propose_removal(&mut sender, &v[0], &v[5]);
    let v1 = vote(&mut sender, &v[1], p);
    let v2 = vote(&mut sender, &v[2], p);

    let len = rx.len();
    // The vote arrives before the one it follows.
    let err = rx.insert(ev(&sender, v2)).unwrap_err();
    assert_eq!(err, Error::MissingParents(vec![v1]));
    assert_eq!(rx.len(), len, "nothing stored while the parent is missing");
    rx.insert(ev(&sender, p)).unwrap();
    assert!(matches!(
        rx.insert(ev(&sender, v2)),
        Err(Error::MissingParents(_))
    ));
    rx.insert(ev(&sender, v1)).unwrap();
    // The same vote, later, is accepted and carries.
    rx.insert(ev(&sender, v2)).unwrap();
    assert!(carried(&rx, &p));
}

// 4. Merged and distinct removals --------------------------------------------

#[test]
fn removals_handled_together_make_one_key_change_and_later_ones_answer_to_their_own_set() {
    let (mut log, v) = group_of(9);
    let p1 = remove(&mut log, &v, &v[5]);
    let p2 = remove(&mut log, &v, &v[6]);
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&log, &[p1, p2], 10);
    assert_eq!(ring.current(), 2, "two removals, one key change");
    let g1 = ring.generation(1).unwrap();
    assert!(g1.set.contains(&p1) && g1.set.contains(&p2));

    // A distinct, later removal gets its own change and its own set.
    let p3 = remove(&mut log, &v, &v[7]);
    ring.key_change(&log, &[p3], 20);
    assert_eq!(ring.current(), 3);
    let (set1, set2) = (
        &ring.generation(1).unwrap().set,
        &ring.generation(2).unwrap().set,
    );
    assert!(!set1.contains(&p3));
    assert!(set2.contains(&p3) && !set2.contains(&p1) && !set2.contains(&p2));

    let mut rx = log.clone();
    let cmd = |p| ScrambleCommand::group(DeviceKey([9; 32]), group_id(), p);
    let (c1, c3) = (cmd(p1), cmd(p3));
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&c1)),
        Verdict::Accepted
    );
    assert_eq!(
        ring.accept(&mut rx, 2, Item::Command(&c3)),
        Verdict::Accepted
    );
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&c3)),
        Verdict::NotInSet
    );
    assert_eq!(
        ring.accept(&mut rx, 2, Item::Command(&c1)),
        Verdict::NotInSet
    );
}

// 5. Rejoin ------------------------------------------------------------------

#[test]
fn a_rejoined_identity_drops_its_entry_and_a_later_removal_replaces_it() {
    let (mut log, v) = group_of(6);
    let x = &v[5];
    let first = remove(&mut log, &v, x);
    let mut set = RemovalSet::default();
    assert!(set.record(&log, first));
    set.refresh(&log);
    assert_eq!(set.entries.len(), 1, "still removed: entry stays");

    add(&mut log, &v[0], &v[1], x);
    assert!(log.state().unwrap().is_active(&x.key()));
    set.refresh(&log);
    assert!(set.entries.is_empty(), "rejoined: entry dropped");

    let second = remove(&mut log, &v, x);
    assert_ne!(first, second);
    set.record(&log, second);
    assert_eq!(set.entries.len(), 1);
    assert_eq!(set.entries[0].proposal, second);
    assert!(!set.contains(&first));
}

// 6. The bounded set ---------------------------------------------------------

#[test]
fn the_129th_distinct_removal_pushes_out_the_oldest() {
    // Churn: a member joins, and the one who joined five steps earlier is
    // removed, so the group never holds more than 128 and 129 identities end
    // up removed.
    let (mut log, v) = group_of(6);
    let mut set = RemovalSet::default();
    let mut removed = Vec::new();
    let mut proposals = Vec::new();
    for i in 0..134u32 {
        let seed = 7 + i as u8;
        add(&mut log, &v[0], &v[1], &id(seed));
        if i >= 5 {
            let t = id(seed - 5);
            let p = remove(&mut log, &v, &t);
            assert!(set.record(&log, p));
            removed.push(t.key());
            proposals.push(p);
        }
        assert!(log.state().unwrap().active_count() <= yap_groups::MAX_MEMBERS);
    }
    assert_eq!(removed.len(), 129);
    let distinct: std::collections::BTreeSet<_> = removed.iter().collect();
    assert_eq!(distinct.len(), 129);
    assert_eq!(set.entries.len(), MAX_ENTRIES);
    assert_eq!(set.dropped, vec![proposals[0]], "only the oldest is lost");
    assert!(!set.contains(&proposals[0]));
    assert!(set.contains(&proposals[1]) && set.contains(&proposals[128]));
    // Every identity still in the set is still removed.
    let state = log.state().unwrap();
    assert!(set.entries.iter().all(|e| !state.is_active(&e.target)));
    // The lost entry gets no old-generation control.
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&log, &[], 0);
    let mut rx = log.clone();
    assert_eq!(
        ring.accept(
            &mut rx,
            1,
            Item::Command(&ScrambleCommand::group(
                DeviceKey([9; 32]),
                group_id(),
                proposals[0]
            ))
        ),
        Verdict::NotInSet
    );
}

fn recurring(rejoin_between: bool) {
    let (mut log, v) = group_of(6);
    let x = &v[5];
    let mut set = RemovalSet::default();
    for n in 0..129 {
        let p = remove(&mut log, &v, x);
        set.record(&log, p);
        assert_eq!(set.entries.len(), 1, "one entry per identity (removal {n})");
        assert_eq!(set.entries[0].proposal, p, "the newest proposal wins");
        add(&mut log, &v[0], &v[1], x);
        assert!(log.state().unwrap().active_count() <= yap_groups::MAX_MEMBERS);
        if rejoin_between {
            set.refresh(&log);
            assert!(set.entries.is_empty(), "rejoin drops the entry");
        }
    }
    assert!(set.dropped.is_empty(), "replacement is not overflow");
}

#[test]
fn removals_129_of_one_recurring_identity_replace_one_entry() {
    recurring(false);
}

#[test]
fn removals_129_of_one_recurring_identity_with_a_rejoin_each_time() {
    recurring(true);
}

// 7. Evidence, then command, then the new key --------------------------------

#[test]
fn evidence_then_command_then_new_key_and_old_generation_stays_readable() {
    let (mut log, v) = group_of(6);
    let mut ring = Keyring::new(v[0].key());
    assert_eq!(
        removal_steps(&ring),
        vec![
            Step::Evidence { under: 1 },
            Step::Command { under: 1 },
            Step::NewKey { generation: 2 }
        ]
    );
    let sender = log.clone();
    let p = remove(&mut log, &v, &v[5]);
    let vote_hash = log.heads()[0];
    let proposal_ev = ev(&log, p);
    let mut rx = sender;
    // Before the key change the generation in use is not an "old" one.
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Evidence(&proposal_ev)),
        Verdict::NotReplaced
    );
    ring.key_change(&log, &[p], 5);

    // Kinds 3, 7 and 8 under generation 1 still read after generation 2 exists.
    let evidence: Vec<Event> = log
        .events()
        .into_iter()
        .filter(|e| {
            matches!(
                &e.body,
                yap_groups::Body::ProposeRevoke { .. } | yap_groups::Body::VoteRevoke { .. }
            )
        })
        .cloned()
        .collect();
    // Without holding, one piece at a time never gets in: the proposal alone is
    // not carried and a vote needs its parents (the bundle tests below hold them).
    let mut stuck: Vec<&Event> = evidence.iter().collect();
    for _ in 0..evidence.len() {
        stuck.retain(|e| ring.accept(&mut rx, 1, Item::Evidence(e)) == Verdict::Later);
    }
    assert_eq!(stuck.len(), evidence.len());
    assert!(!rx.contains(&p), "nothing was recorded");
    // With all but the last piece stored by the ordinary path, the last is accepted.
    let (final_vote, earlier) = evidence
        .iter()
        .partition::<Vec<&Event>, _>(|e| e.hash() == vote_hash);
    let mut pending = earlier;
    while !pending.is_empty() {
        let n = pending.len();
        pending.retain(|e| rx.insert((*e).clone()).is_err());
        assert!(pending.len() < n, "no progress");
    }
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Evidence(final_vote[0])),
        Verdict::Accepted
    );
    assert!(carried(&rx, &p));
    let cmd = ScrambleCommand::group(DeviceKey([9; 32]), group_id(), p);
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&cmd)),
        Verdict::Accepted
    );
    let cmds = [cmd.clone()];
    assert_eq!(
        ring.accept(
            &mut rx,
            1,
            Item::Forward {
                item_hash: cmd.hash(),
                commands: &cmds
            }
        ),
        Verdict::Accepted
    );
    // A kind 7 for an unrelated command, and a kind 3 carrying an unrelated
    // Propose, are refused whatever the kind number says.
    let other = ScrambleCommand::group(DeviceKey([9; 32]), group_id(), [5; 32]);
    let others = [other.clone()];
    assert_eq!(
        ring.accept(
            &mut rx,
            1,
            Item::Forward {
                item_hash: other.hash(),
                commands: &others
            }
        ),
        Verdict::NotInSet
    );
    let unrelated = {
        let req = yap_groups::JoinRequest::sign(&id(99), group_id());
        let mut l = log.clone();
        let h = l
            .append(&v[0], yap_groups::Body::Propose { request: req })
            .unwrap();
        ev(&l, h)
    };
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Evidence(&unrelated)),
        Verdict::NotInSet
    );
}

#[test]
fn the_removed_members_own_key_never_carries_the_evidence() {
    let (mut log, v) = group_of(6);
    let p = remove(&mut log, &v, &v[5]);
    // The removed member's own sender key (generation 1 of v[5]).
    let mut own = Keyring::new(v[5].key());
    own.key_change(&log, &[p], 1);
    let mut rx = log.clone();
    let cmd = ScrambleCommand::group(DeviceKey([9; 32]), group_id(), p);
    assert_eq!(own.accept(&mut rx, 1, Item::Command(&cmd)), Verdict::OwnKey);
}

// 8. Retained-key deletion ----------------------------------------------------

#[test]
fn a_replaced_generation_is_deleted_at_exactly_24_hours_with_its_set() {
    let (mut log, v) = group_of(6);
    let p = remove(&mut log, &v, &v[5]);
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&log, &[p], 1_000);
    let cmd = ScrambleCommand::group(DeviceKey([9; 32]), group_id(), p);
    let mut rx = log.clone();

    ring.sweep(1_000 + RETENTION_MS - 1);
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&cmd)),
        Verdict::Accepted
    );
    ring.sweep(1_000 + RETENTION_MS);
    assert!(ring.generation(1).is_none(), "gone at exactly start + 24 h");
    assert_eq!(ring.accept(&mut rx, 1, Item::Command(&cmd)), Verdict::NoKey);
    assert!(
        ring.generation(2).is_some(),
        "the generation in use is never swept"
    );
}

#[test]
fn a_ninth_generation_pushes_out_the_oldest_and_its_set() {
    let (mut log, v) = group_of(6);
    let p = remove(&mut log, &v, &v[5]);
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&log, &[p], 1);
    for n in 0..6 {
        ring.key_change(&log, &[], 2 + n);
    }
    assert_eq!(ring.numbers(), (1..=8).collect::<Vec<_>>());
    ring.key_change(&log, &[], 100);
    assert_eq!(ring.numbers(), (2..=9).collect::<Vec<_>>());
    let cmd = ScrambleCommand::group(DeviceKey([9; 32]), group_id(), p);
    let mut rx = log.clone();
    assert_eq!(ring.accept(&mut rx, 1, Item::Command(&cmd)), Verdict::NoKey);
}

// 9. The carried-vote wipe guard ----------------------------------------------

#[test]
fn a_rejoined_target_is_never_wiped_by_an_earlier_removal() {
    let (mut log, v) = group_of(6);
    let x = &v[5];
    let device = DeviceKey([9; 32]);
    let mut guard = ScrambleGuard::new(device, x.key(), None);

    // A correctly signed proposal alone, and support below the threshold, never wipe.
    let p = propose_removal(&mut log, &v[0], x);
    let cmd = ScrambleCommand::group(device, group_id(), p);
    let seen = log.state().unwrap();
    assert_eq!(
        guard.handle(&cmd, 0, 0, Some(&seen)),
        yap_groups::Decision::Reject(Rejection::NotRevoked)
    );
    vote(&mut log, &v[1], p);
    assert_eq!(
        guard.handle(&cmd, 0, 0, Some(&log.state().unwrap())),
        yap_groups::Decision::Reject(Rejection::NotRevoked)
    );
    // Carried in the target's own synced log: wipes that group.
    vote(&mut log, &v[2], p);
    let state = log.state().unwrap();
    assert!(matches!(
        state.members[&x.key()].status,
        MemberStatus::Revoked { revocation } if revocation == p
    ));
    // A fresh guard (the command is single use) after the rejoin:
    add(&mut log, &v[0], &v[1], x);
    let mut fresh = ScrambleGuard::new(device, x.key(), None);
    assert_eq!(
        fresh.handle(&cmd, 0, 0, Some(&log.state().unwrap())),
        yap_groups::Decision::Reject(Rejection::NotRevoked),
        "rejoined: the earlier removal never wipes"
    );
    // Removed again by a second proposal: the old command still does not match.
    let p2 = remove(&mut log, &v, x);
    let state = log.state().unwrap();
    assert_eq!(
        fresh.handle(&cmd, 0, 0, Some(&state)),
        yap_groups::Decision::Reject(Rejection::NotRevoked)
    );
    let cmd2 = ScrambleCommand::group(device, group_id(), p2);
    assert_eq!(
        fresh.handle(&cmd2, 0, 0, Some(&state)),
        yap_groups::Decision::Wipe(Scope::Group(group_id()))
    );
    // Not the same wipe twice.
    assert_eq!(
        fresh.handle(&cmd2, 0, 0, Some(&state)),
        yap_groups::Decision::Reject(Rejection::AlreadyHandled)
    );
}

// 10. Evidence judged as one bundle (owner decision, 29 November 2026) --------

struct Bundle {
    ring: Keyring,
    rx: Log,
    pieces: Vec<Event>, // P, V1, V2
    p: Hash,
}

fn bundle() -> Bundle {
    let (mut sender, v) = group_of(6);
    let rx = sender.clone();
    let p = propose_removal(&mut sender, &v[0], &v[5]);
    let v1 = vote(&mut sender, &v[1], p);
    let v2 = vote(&mut sender, &v[2], p);
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&sender, &[p], 0);
    let pieces = vec![ev(&sender, p), ev(&sender, v1), ev(&sender, v2)];
    Bundle {
        ring,
        rx,
        pieces,
        p,
    }
}

#[test]
fn pieces_arriving_one_at_a_time_are_held_then_accepted_together() {
    let mut b = bundle();
    let len = b.rx.len();
    let mut held = Held::default();
    // Worst order: last vote, then the proposal, then the middle vote.
    assert_eq!(
        held.offer(&b.ring, &mut b.rx, 1, &b.pieces[2], 10),
        Verdict::Later
    );
    assert_eq!(
        held.offer(&b.ring, &mut b.rx, 1, &b.pieces[0], 20),
        Verdict::Later
    );
    assert_eq!((held.len(), b.rx.len()), (2, len), "held, nothing recorded");
    // The same piece again is not held twice.
    held.offer(&b.ring, &mut b.rx, 1, &b.pieces[0], 25);
    assert_eq!(held.len(), 2);
    assert_eq!(
        held.offer(&b.ring, &mut b.rx, 1, &b.pieces[1], 30),
        Verdict::Accepted
    );
    assert!(held.is_empty());
    assert_eq!(b.rx.len(), len + 3);
    assert!(carried(&b.rx, &b.p));
}

#[test]
fn an_incomplete_bundle_is_dropped_at_the_limit() {
    let mut b = bundle();
    let len = b.rx.len();
    let mut held = Held::default();
    held.offer(&b.ring, &mut b.rx, 1, &b.pieces[0], 1_000);
    held.offer(&b.ring, &mut b.rx, 1, &b.pieces[1], 2_000);
    assert_eq!(held.len(), 2);
    held.sweep(1_000 + HELD_MS - 1);
    assert_eq!(held.len(), 2, "kept until the limit");
    held.sweep(1_000 + HELD_MS);
    assert_eq!(held.len(), 1, "the first piece goes at exactly the limit");
    held.sweep(2_000 + HELD_MS);
    assert!(held.is_empty());
    // The last piece, much later, finds nothing held: still refused, no record.
    assert_eq!(
        held.offer(&b.ring, &mut b.rx, 1, &b.pieces[2], 2_000 + HELD_MS),
        Verdict::Later
    );
    assert_eq!(b.rx.len(), len);
    assert!(!b.rx.contains(&b.p));
}

#[test]
fn a_complete_bundle_in_one_batch_is_accepted() {
    let mut b = bundle();
    let len = b.rx.len();
    let all: Vec<&Event> = b.pieces.iter().rev().collect();
    assert_eq!(
        judge_together(&b.ring, &mut b.rx, 1, &all),
        Verdict::Accepted
    );
    assert_eq!(b.rx.len(), len + 3);
    assert!(carried(&b.rx, &b.p));
    // An incomplete batch is refused and rolled back.
    let mut b = bundle();
    let two: Vec<&Event> = b.pieces[..2].iter().collect();
    assert_eq!(judge_together(&b.ring, &mut b.rx, 1, &two), Verdict::Later);
    assert_eq!(b.rx.len(), len);
}
