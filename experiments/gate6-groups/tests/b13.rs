//! Gate 6 slice C (review item B13): group state, aged items and removals across
//! relays, over the real `groups/` code. No libsignal sessions, labels, envelopes or
//! radios are involved, and nothing here is an audit or an emulator or phone result.

mod common;

use common::*;
use yap_gate2_vectors::ygm1::{
    counted_age_ms, decode_kind7, decode_kind8, encode_kind7, encode_kind8, Kind8, Refused,
};
use yap_gate2_vote_log::{removal_steps, Held, Item, Keyring, Step, Verdict, RETENTION_MS};
use yap_gate6_groups::*;
use yap_groups::scramble::SCRAMBLE_LIFETIME_MS;
use yap_groups::{
    AgedItem, Body, Decision, DeviceKey, Error, Event, GroupId, GroupState, Hash, Log,
    MemberStatus, Rejection, Scope, ScrambleCommand, Settings, Trigger,
};

fn ev(log: &Log, h: Hash) -> Event {
    log.get(&h).expect("in log").clone()
}

fn kind8_of(c: &ScrambleCommand, hops: &AgedItem) -> Kind8 {
    let Trigger::GroupRevocation { group, revocation } = &c.trigger else {
        panic!("group command")
    };
    Kind8 {
        command_id: c.id,
        target: c.target.0,
        group: group.0,
        revocation: *revocation,
        hops: hops.hops.clone(),
    }
}

fn command_of(k: &Kind8) -> ScrambleCommand {
    ScrambleCommand {
        id: k.command_id,
        target: DeviceKey(k.target),
        trigger: Trigger::GroupRevocation {
            group: GroupId(k.group),
            revocation: k.revocation,
        },
    }
}

// ---------------------------------------------------------------------------
// Group-state shortcut against full derivation (storage §6)
// ---------------------------------------------------------------------------

/// The text's rule: the shortcut may run only when the new event's parents are
/// exactly all the current heads.
fn shortcut_allowed(log: &Log, event: &Event) -> bool {
    let mut heads = log.heads();
    let mut parents = event.parents.clone();
    heads.sort();
    parents.sort();
    heads == parents
}

/// Rebuilds a log from events in the order given (events wait for parents).
fn replay(group: GroupId, events: &[Event]) -> Log {
    let mut log = Log::new(group);
    let mut pending: Vec<Event> = events.to_vec();
    while !pending.is_empty() {
        let n = pending.len();
        pending.retain(|e| log.insert(e.clone()).is_err());
        assert!(pending.len() < n, "no progress");
    }
    log
}

#[test]
fn shortcut_is_offered_only_when_parents_are_exactly_all_current_heads() {
    let (mut log, v) = group_of(6);
    let p = propose_removal(&mut log, &v[0], &v[5]);
    let straight = Event::create(
        &v[1],
        log.group(),
        log.heads(),
        Body::VoteRevoke { proposal: p },
    )
    .unwrap();
    assert!(shortcut_allowed(&log, &straight));
    log.insert(straight).unwrap();

    // A fork: an event that cites the older head.
    let fork = Event::create(
        &v[2],
        log.group(),
        vec![p],
        Body::VoteRevoke { proposal: p },
    )
    .unwrap();
    assert!(
        !shortcut_allowed(&log, &fork),
        "stale parent: full derivation"
    );
    log.insert(fork).unwrap();
    assert_eq!(log.heads().len(), 2, "two heads now");

    // One of two heads is not eligible; both heads is (literal reading, open question 2).
    let one = Event::create(
        &v[3],
        log.group(),
        vec![log.heads()[0]],
        Body::VoteRevoke { proposal: p },
    )
    .unwrap();
    assert!(!shortcut_allowed(&log, &one));
    let both = Event::create(
        &v[3],
        log.group(),
        log.heads(),
        Body::VoteRevoke { proposal: p },
    )
    .unwrap();
    assert!(shortcut_allowed(&log, &both));
}

#[test]
fn straight_line_state_equals_full_derivation_after_every_event() {
    let (mut log, v) = group_of(6);
    let group = log.group();
    let mut seen: Vec<Event> = log.events().into_iter().cloned().collect();
    let p = propose_removal(&mut log, &v[0], &v[5]);
    let mut steps = vec![p];
    for (i, voter) in v.iter().enumerate().take(3) {
        if i > 0 {
            steps.push(vote(&mut log, voter, p));
        }
        let h = *steps.last().unwrap();
        seen.push(ev(&log, h));
        assert_eq!(log.heads(), vec![h]);
        assert_eq!(log.state().unwrap(), log.state_at(&h).unwrap());
        let mut rev = seen.clone();
        rev.reverse();
        assert_eq!(replay(group, &rev).state().unwrap(), log.state().unwrap());
    }
    assert!(log.state_at(&p).unwrap().is_active(&v[5].key()));
    assert!(!log.state().unwrap().is_active(&v[5].key()));
}

#[test]
fn a_late_branch_is_worked_out_in_full_and_order_does_not_change_the_result() {
    let (base, v) = group_of(7);
    let mut x = base.clone();
    let px = propose_removal(&mut x, &v[0], &v[5]);
    vote(&mut x, &v[1], px);
    let mut y = base.clone();
    let py = propose_removal(&mut y, &v[2], &v[6]);
    vote(&mut y, &v[3], py);
    let xs: Vec<Event> = x.events().into_iter().cloned().collect();
    let ys: Vec<Event> = y.events().into_iter().cloned().collect();

    let mut late = x.clone();
    let before = late.state().unwrap();
    let first_y = ys.iter().find(|e| e.hash() == py).unwrap().clone();
    assert!(
        !shortcut_allowed(&late, &first_y),
        "late branch is not eligible"
    );
    for e in &ys {
        let _ = late.insert(e.clone());
    }
    assert_eq!(late.heads().len(), 2);
    let after = late.state().unwrap();
    assert_ne!(before, after, "the late branch changed the state");

    let mut other = y.clone();
    for e in &xs {
        let _ = other.insert(e.clone());
    }
    assert_eq!(other.state().unwrap(), after);
    let mut all = xs.clone();
    all.extend(ys.clone());
    assert_eq!(replay(late.group(), &all).state().unwrap(), after);

    let merge = Event::create(
        &v[4],
        late.group(),
        late.heads(),
        Body::VoteRevoke { proposal: px },
    )
    .unwrap();
    assert!(shortcut_allowed(&late, &merge));
    let h = late.insert(merge).unwrap();
    assert_eq!(late.state().unwrap(), late.state_at(&h).unwrap());
}

#[test]
fn an_invalid_event_is_stored_but_changes_no_state() {
    let (mut log, v) = group_of(6);
    let before = log.state().unwrap();
    let bogus = Event::create(
        &v[1],
        log.group(),
        log.heads(),
        Body::VoteRevoke { proposal: [3; 32] },
    )
    .unwrap();
    let h = log.insert(bogus).unwrap();
    assert_eq!(log.is_valid(&h), Some(false));
    assert_eq!(log.state().unwrap().members, before.members);
    assert_eq!(log.state().unwrap().revocations, before.revocations);
}

// ---------------------------------------------------------------------------
// Founder bootstrap
// ---------------------------------------------------------------------------

#[test]
fn founder_bootstrap_both_founders_are_in_signed_founding_events() {
    let (log, a, b) = new_group();
    let g = log.genesis().unwrap();
    let genesis = log.get(&g).unwrap();
    assert!(
        genesis.verify_signature(),
        "first founder signed the genesis"
    );
    let Body::Genesis { second, .. } = &genesis.body else {
        panic!()
    };
    assert!(second.verify(), "second founder signed their own consent");
    assert_eq!((genesis.author, second.candidate), (a.key(), b.key()));
    let st = log.state().unwrap();
    assert!(st.is_active(&a.key()) && st.is_active(&b.key()));
    assert_eq!(st.members[&a.key()].joined_at, g);
    assert_eq!(st.members[&b.key()].joined_at, g);
}

fn refused(r: yap_groups::Result<Event>, into: &mut Log) -> bool {
    match r {
        Err(_) => true,
        Ok(e) => into.insert(e).is_err(),
    }
}

#[test]
fn founder_bootstrap_refuses_a_bad_second_founder_or_a_second_genesis() {
    let (a, b) = (id(1), id(2));
    let settings = Settings::new(1, true, true, true, true).unwrap();
    let mut empty = Log::new(group_id());
    let wrong_group = Event::create(
        &a,
        group_id(),
        vec![],
        Body::Genesis {
            settings,
            second: yap_groups::JoinRequest::sign(&b, GroupId([8; 16])),
        },
    );
    assert!(refused(wrong_group, &mut empty));
    let own_second = Event::create(
        &a,
        group_id(),
        vec![],
        Body::Genesis {
            settings,
            second: yap_groups::JoinRequest::sign(&a, group_id()),
        },
    );
    assert!(refused(own_second, &mut empty));
    let mut req = yap_groups::JoinRequest::sign(&b, group_id());
    req.signature[0] ^= 1;
    let bad_sig = Event::create(
        &a,
        group_id(),
        vec![],
        Body::Genesis {
            settings,
            second: req,
        },
    );
    assert!(refused(bad_sig, &mut empty));
    assert!(empty.is_empty(), "nothing refused was recorded");

    let (mut log, _, _) = new_group();
    assert_eq!(
        log.insert(genesis_with(&id(3), &id(4), settings)),
        Err(Error::BadRoot)
    );
    let other = Event::create(
        &a,
        GroupId([9; 16]),
        vec![],
        Body::Genesis {
            settings,
            second: yap_groups::JoinRequest::sign(&b, GroupId([9; 16])),
        },
    )
    .unwrap();
    assert_eq!(log.insert(other), Err(Error::WrongGroup));
}

#[test]
fn groups_code_lets_a_genesis_choose_either_type_so_the_ordinary_group_rule_lives_elsewhere() {
    // Records what groups/ does today (open question 1): it does not stop an
    // ordinary group starting as a collective. The owner decision (ordinary
    // groups cannot; temporary groups can) is not enforceable at this layer.
    let (a, b) = (id(1), id(2));
    for (review, expect) in [
        (true, yap_groups::GroupType::Collective),
        (false, yap_groups::GroupType::Normal),
    ] {
        let s = Settings::new(1, true, true, true, review).unwrap();
        let mut log = Log::new(group_id());
        log.insert(genesis_with(&a, &b, s)).unwrap();
        assert_eq!(log.state().unwrap().group_type(), expect);
    }
}

// ---------------------------------------------------------------------------
// Kind 7 and kind 8 carriers
// ---------------------------------------------------------------------------

const BATCH_PIECE_LIMIT: usize = 4096;

#[test]
fn kind7_and_kind8_are_larger_than_a_batch_piece_so_never_batched() {
    let (log, v) = group_of(6);
    let cmd = ScrambleCommand::group(device_of(v[5].key()), log.group(), [1; 32]);
    let mut aged = AgedItem::new(cmd.hash());
    for i in 0..64u8 {
        aged.add_hop(&id(100 + i), 1).unwrap();
    }
    assert_eq!(encode_kind7(&aged).len(), 6_689);
    assert_eq!(encode_kind8(&kind8_of(&cmd, &aged)).len(), 6_753);
    assert!(encode_kind7(&aged).len() > BATCH_PIECE_LIMIT);
    assert!(encode_kind8(&kind8_of(&cmd, &aged)).len() > BATCH_PIECE_LIMIT);
    assert!(aged.add_hop(&id(200), 1).is_err(), "65th hop refused");
    let wire = encode_kind7(&aged);
    assert_eq!(decode_kind7(&wire).unwrap(), aged);
    let mut long = wire.clone();
    long.push(0);
    assert_eq!(decode_kind7(&long).unwrap_err(), Refused::Trailing);
}

// ---------------------------------------------------------------------------
// Aged items and scramble commands across relays, a stopped and restarted phone
// ---------------------------------------------------------------------------

struct Scene {
    log: Log,
    v: Vec<yap_groups::Identity>,
    p: Hash,
    cmd: ScrambleCommand,
    /// The target's log before it heard of the removal.
    pre: Log,
}

fn scene() -> Scene {
    let (mut log, v) = group_of(6);
    let pre = log.clone();
    let p = remove(&mut log, &v, &v[5]);
    let cmd = ScrambleCommand::group(device_of(v[5].key()), log.group(), p);
    Scene {
        log,
        v,
        p,
        cmd,
        pre,
    }
}

#[test]
fn aged_command_crosses_relays_and_only_member_hops_count() {
    let s = scene();
    let stranger = Relay { who: id(99) };
    let (r1, r2) = (Relay { who: id(2) }, Relay { who: id(3) });
    let a0 = AgedItem::new(s.cmd.hash());
    let a1 = r1.pass(&a0, 2 * HOUR);
    let a2 = stranger.pass(&a1, 30 * HOUR);
    let a3 = r2.pass(&a2, 3 * HOUR);
    let wire = encode_kind8(&kind8_of(&s.cmd, &a3));
    let back = decode_kind8(&wire, |k| command_of(k).hash()).unwrap();
    assert_eq!(command_of(&back), s.cmd);
    let state = s.log.state().unwrap();
    assert_eq!(
        counted_age_ms(&a3, |k| state.is_active(k)).unwrap(),
        5 * HOUR
    );

    let mut bad = back.clone();
    bad.hops[0].held_ms += 1;
    assert_eq!(
        decode_kind8(&encode_kind8(&bad), |k| command_of(k).hash()).unwrap_err(),
        Refused::BadSignature
    );

    let mut t = Phone::new(id(6), s.log.clone());
    t.park(s.cmd.clone(), a3, 100);
    assert_eq!(
        t.judge(0, 100 + HOUR),
        Decision::Wipe(Scope::Group(s.log.group()))
    );
}

#[test]
fn two_relay_paths_expire_independently_at_exactly_24_hours() {
    let s = scene();
    let fast = Relay { who: id(2) }.pass(&AgedItem::new(s.cmd.hash()), 10 * HOUR);
    let slow = Relay { who: id(3) }.pass(&AgedItem::new(s.cmd.hash()), DAY - 1);
    let group = s.log.group();
    let mut t = Phone::new(id(6), s.log.clone());
    t.park(s.cmd.clone(), slow.clone(), 0);
    assert_eq!(t.judge(0, 0), Decision::Wipe(Scope::Group(group)));
    // One more millisecond held on this phone reaches exactly 24 hours: expired.
    let mut u = Phone::new(id(6), s.log.clone());
    u.park(s.cmd.clone(), slow, 0);
    assert_eq!(u.judge(0, 1), Decision::Reject(Rejection::Expired));
    let mut w = Phone::new(id(6), s.log.clone());
    w.park(s.cmd.clone(), fast, 0);
    assert_eq!(w.judge(0, HOUR), Decision::Wipe(Scope::Group(group)));
    assert_eq!(SCRAMBLE_LIFETIME_MS, DAY);
}

#[test]
fn a_stopped_phone_keeps_the_parked_command_and_wipes_once_its_log_shows_the_vote() {
    let s = scene();
    let aged = Relay { who: id(2) }.pass(&AgedItem::new(s.cmd.hash()), HOUR);
    let mut t = Phone::new(id(6), s.pre.clone());
    t.park(s.cmd.clone(), aged, 0);
    assert_eq!(t.judge(0, 10), Decision::Reject(Rejection::NotRevoked));
    t.restart();
    for e in evidence_of(&s.log, &s.p) {
        t.log.insert(e).unwrap();
    }
    assert_eq!(
        t.judge(0, 2 * HOUR),
        Decision::Wipe(Scope::Group(s.log.group()))
    );
    assert_eq!(
        t.judge(0, 2 * HOUR + 1),
        Decision::Reject(Rejection::AlreadyHandled)
    );
}

#[test]
fn a_restart_forgets_which_commands_were_handled_so_a_replay_is_judged_again() {
    // Records what the code does today (open question 3): the guard's handled
    // list is in memory only.
    let s = scene();
    let mut t = Phone::new(id(6), s.log.clone());
    t.park(s.cmd.clone(), AgedItem::new(s.cmd.hash()), 0);
    let wipe = Decision::Wipe(Scope::Group(s.log.group()));
    assert_eq!(t.judge(0, 1), wipe);
    assert_eq!(t.judge(0, 2), Decision::Reject(Rejection::AlreadyHandled));
    t.restart();
    assert_eq!(t.judge(0, 3), wipe);
}

#[test]
fn a_command_for_another_phone_or_a_group_with_scramble_off_wipes_nothing() {
    let s = scene();
    let mut other = Phone::new(id(5), s.log.clone());
    other.park(s.cmd.clone(), AgedItem::new(s.cmd.hash()), 0);
    assert_eq!(
        other.judge(0, 1),
        Decision::Reject(Rejection::NotThisDevice)
    );

    let (a, b) = (id(1), id(2));
    let off = Settings::new(1, true, true, false, true).unwrap();
    let mut log = Log::new(group_id());
    log.insert(genesis_with(&a, &b, off)).unwrap();
    for n in 3..=6 {
        add(&mut log, &a, &b, &id(n));
    }
    let v: Vec<_> = (1..=6).map(id).collect();
    let p = remove(&mut log, &v, &v[5]);
    let cmd = ScrambleCommand::group(device_of(v[5].key()), log.group(), p);
    let mut t = Phone::new(id(6), log);
    t.park(cmd.clone(), AgedItem::new(cmd.hash()), 0);
    assert_eq!(t.judge(0, 1), Decision::Reject(Rejection::GroupScrambleOff));
}

// ---------------------------------------------------------------------------
// The scramble ordering and the removed phone under the retained generation
// ---------------------------------------------------------------------------

#[test]
fn the_scramble_ordering_is_revocation_then_command_then_new_keys() {
    let ring = Keyring::new(id(1).key());
    assert_eq!(
        removal_steps(&ring),
        vec![
            Step::Evidence { under: 1 },
            Step::Command { under: 1 },
            Step::NewKey { generation: 2 }
        ]
    );
}

#[test]
fn the_removed_phone_decrypts_under_the_retained_generation_in_every_arrival_order() {
    // The removed phone holds only generation 1 and never gets generation 2, so
    // for it generation 1 is still in use: the evidence takes the ordinary path
    // and the command goes to the ScrambleGuard. Step 2 (new keys) is a no-op for
    // it, which covers the evidence and command arriving after the new keys went out.
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for order in orders {
        let s = scene();
        let mut t = Phone::new(id(6), s.pre.clone());
        let evid = evidence_of(&s.log, &s.p);
        let mut wiped = None;
        for step in order {
            match step {
                0 => {
                    for e in &evid {
                        t.log.insert(e.clone()).unwrap();
                    }
                }
                1 => t.park(s.cmd.clone(), AgedItem::new(s.cmd.hash()), 0),
                _ => {}
            }
            if !t.parked.is_empty() && wiped.is_none() {
                if let Decision::Wipe(sc) = t.judge(0, 1) {
                    wiped = Some(sc);
                }
            }
        }
        assert_eq!(wiped, Some(Scope::Group(s.log.group())), "order {order:?}");
    }
}

#[test]
fn a_continuing_member_receiving_the_removal_first_still_accepts_a_late_command() {
    let (mut log, v) = group_of(6);
    let rx_pre = log.clone();
    let p = remove(&mut log, &v, &v[5]);
    let cmd = ScrambleCommand::group(device_of(v[5].key()), log.group(), p);
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&log, &[p], 1_000);
    let mut rx = rx_pre;
    let mut held = Held::default();
    let mut last = Verdict::Later;
    for (i, e) in evidence_of(&log, &p).iter().enumerate() {
        last = held.offer(&ring, &mut rx, 1, e, 2_000 + i as u64);
    }
    assert_eq!(last, Verdict::Accepted, "bundle judged as one");
    let cmds = [cmd.clone()];
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&cmd)),
        Verdict::Accepted
    );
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
    let mut own = Keyring::new(v[5].key());
    own.key_change(&log, &[p], 1_000);
    assert_eq!(own.accept(&mut rx, 1, Item::Command(&cmd)), Verdict::OwnKey);
    ring.sweep(1_000 + RETENTION_MS - 1);
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&cmd)),
        Verdict::Accepted
    );
    ring.sweep(1_000 + RETENTION_MS);
    assert_eq!(ring.accept(&mut rx, 1, Item::Command(&cmd)), Verdict::NoKey);
}

#[test]
fn two_removals_have_distinct_forwarding_generations() {
    let (mut log, v) = group_of(7);
    let p1 = remove(&mut log, &v, &v[5]);
    let c1 = ScrambleCommand::group(device_of(v[5].key()), log.group(), p1);
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&log, &[p1], 100);
    let p2 = remove(&mut log, &v, &v[6]);
    let c2 = ScrambleCommand::group(device_of(v[6].key()), log.group(), p2);
    ring.key_change(&log, &[p2], 200);
    assert_eq!(ring.numbers(), vec![1, 2, 3]);
    let mut rx = log.clone();
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&c1)),
        Verdict::Accepted
    );
    assert_eq!(
        ring.accept(&mut rx, 2, Item::Command(&c1)),
        Verdict::NotInSet
    );
    assert_eq!(
        ring.accept(&mut rx, 2, Item::Command(&c2)),
        Verdict::Accepted
    );
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&c2)),
        Verdict::NotInSet
    );
    assert_eq!(
        ring.accept(&mut rx, 3, Item::Command(&c2)),
        Verdict::NotReplaced
    );
}

#[test]
fn an_unrelated_kind3_kind7_or_kind8_is_refused_whatever_the_kind_number_says() {
    let (mut log, v) = group_of(6);
    let p = remove(&mut log, &v, &v[5]);
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&log, &[p], 1);
    let mut rx = log.clone();
    let device = device_of(v[5].key());
    let mut l = log.clone();
    let h = l
        .append(
            &v[0],
            Body::Propose {
                request: yap_groups::JoinRequest::sign(&id(99), log.group()),
            },
        )
        .unwrap();
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Evidence(&ev(&l, h))),
        Verdict::NotInSet
    );
    let unrelated = Event::create(
        &v[1],
        log.group(),
        log.heads(),
        Body::VoteRevoke { proposal: [4; 32] },
    )
    .unwrap();
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Evidence(&unrelated)),
        Verdict::NotInSet
    );
    let other = ScrambleCommand::group(device, log.group(), [5; 32]);
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&other)),
        Verdict::NotInSet
    );
    let owner = ScrambleCommand::owner(device, "x");
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&owner)),
        Verdict::NotInSet
    );
    let cmds = [other.clone()];
    assert_eq!(
        ring.accept(
            &mut rx,
            1,
            Item::Forward {
                item_hash: [6; 32],
                commands: &cmds
            }
        ),
        Verdict::NotInSet
    );
    assert_eq!(rx.len(), log.len(), "nothing was recorded");
}

// ---------------------------------------------------------------------------
// DeviceKey equals the member key
// ---------------------------------------------------------------------------

#[test]
fn device_key_is_the_member_key_for_every_member() {
    let s = scene();
    let state: GroupState = s.log.state().unwrap();
    for m in state.members.keys() {
        let mut g = yap_groups::ScrambleGuard::new(device_of(*m), *m, None);
        let own = ScrambleCommand::group(DeviceKey(m.0), s.log.group(), s.p);
        assert_ne!(
            g.handle(&own, 0, 0, Some(&state)),
            Decision::Reject(Rejection::NotThisDevice)
        );
        let other = state.members.keys().find(|k| *k != m).unwrap();
        let theirs = ScrambleCommand::group(DeviceKey(other.0), s.log.group(), s.p);
        assert_eq!(
            g.handle(&theirs, 0, 0, Some(&state)),
            Decision::Reject(Rejection::NotThisDevice)
        );
    }
    let revoked: Vec<_> = state
        .members
        .iter()
        .filter(|(_, m)| matches!(m.status, MemberStatus::Revoked { .. }))
        .map(|(k, _)| *k)
        .collect();
    assert_eq!(revoked, vec![s.v[5].key()]);
}
