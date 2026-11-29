//! Stage 7 (v3.1 group rules in `groups/`): the extended `JoinRequest`, the fifth
//! setting flag, the new event variants, founding rules, the member-key scramble
//! target, the handled-command list across a restart, the one-event state step
//! against full derivation, and the removal cases of gate 6 slice C (B13) that
//! need no wire carrier. No libsignal sessions, labels or envelopes are involved.

mod common;
mod common_votes;

use common_votes::*;
use yap_groups::founding::check_continuity;
use yap_groups::retained::*;
use yap_groups::scramble::SCRAMBLE_LIFETIME_MS;
use yap_groups::*;

fn ev(log: &Log, h: Hash) -> Event {
    log.get(&h).expect("in log").clone()
}

fn settings(review: bool) -> Settings {
    Settings::new(1, true, true, true, review).unwrap()
}

fn bundle(n: u8) -> Vec<u8> {
    vec![n; BUNDLE_LEN]
}

// ---------------------------------------------------------------------------
// Settings flag, join request, new events
// ---------------------------------------------------------------------------

#[test]
fn the_fifth_setting_flag_round_trips_and_a_sixth_bit_is_refused() {
    let (a, b) = (id(1), id(2));
    let s = settings(false).with_temporary_groups(true);
    let g = founding(&a, &b, group_id(), s);
    let back = Event::decode(&g.encode()).unwrap();
    let Body::Genesis { settings: got, .. } = &back.body else {
        panic!()
    };
    assert!(got.temporary_groups);
    assert_eq!(&back, &g);
    // The flags byte sits after: version 1, group 16, author 32, parent count 1,
    // discriminant 1 and the 8-byte window.
    let mut bytes = g.encode();
    let flags = 1 + 16 + 32 + 1 + 1 + 8;
    assert_eq!(bytes[flags], 0b1_0111);
    bytes[flags] |= 0b10_0000;
    assert_eq!(
        Event::decode(&bytes),
        Err(Error::Malformed("unknown settings flag"))
    );
}

#[test]
fn the_join_request_signature_covers_the_bundle_and_the_fallback_key() {
    let b = id(2);
    let r = JoinRequest::sign(&b, group_id(), bundle(7), [9; 32]).unwrap();
    assert!(r.verify());
    let mut changed = r.clone();
    changed.catch_up_bundle[100] ^= 1;
    assert!(!changed.verify());
    let mut changed = r.clone();
    changed.fallback_inbox_key[0] ^= 1;
    assert!(!changed.verify());
    assert!(JoinRequest::sign(&b, group_id(), vec![0; BUNDLE_LEN - 1], [0; 32]).is_err());
    assert!(JoinRequest::sign(&b, group_id(), vec![0; BUNDLE_LEN + 1], [0; 32]).is_err());
    // A proposal carrying a request with a short bundle cannot be built or decoded.
    let mut short = r.clone();
    short.catch_up_bundle.pop();
    assert!(Event::create(
        &id(1),
        group_id(),
        vec![[1; 32]],
        Body::Propose { request: short }
    )
    .is_err());
}

#[test]
fn replace_bundle_accept_offer_and_invite_nearby_round_trip_and_refuse_bad_lengths() {
    let (a, b) = (id(1), id(2));
    let bodies = [
        Body::ReplaceBundle {
            bundle: bundle(3),
            current_inbox_key: [4; 32],
        },
        Body::AcceptOffer {
            temporary_group: GroupId([1; 16]),
            original_group: GroupId([2; 16]),
            admitting_event: [3; 32],
            settings: settings(true).with_temporary_groups(true),
            offer_id: [5; 16],
            catch_up_bundle: bundle(6),
            fallback_inbox_key: [7; 32],
        },
        Body::InviteNearby {
            temporary_group: GroupId([1; 16]),
            original_group: GroupId([2; 16]),
            invited: b.key(),
            offer_id: [5; 16],
        },
    ];
    for body in bodies {
        let e = Event::create(&a, group_id(), vec![[1; 32]], body).unwrap();
        assert_eq!(Event::decode(&e.encode()).unwrap(), e);
        let mut cut = e.encode();
        cut.pop();
        assert!(Event::decode(&cut).is_err());
    }
    assert!(Event::create(
        &a,
        group_id(),
        vec![[1; 32]],
        Body::ReplaceBundle {
            bundle: vec![0; 10],
            current_inbox_key: [0; 32]
        }
    )
    .is_err());
}

#[test]
fn new_events_have_the_documented_discriminants_and_change_no_state() {
    let (mut log, v) = group_of(6);
    let before = log.state().unwrap();
    let r = log
        .append(
            &v[2],
            Body::ReplaceBundle {
                bundle: bundle(1),
                current_inbox_key: [2; 32],
            },
        )
        .unwrap();
    let i = log
        .append(
            &v[3],
            Body::InviteNearby {
                temporary_group: GroupId([1; 16]),
                original_group: log.group(),
                invited: id(50).key(),
                offer_id: [8; 16],
            },
        )
        .unwrap();
    assert_eq!(
        (log.is_valid(&r), log.is_valid(&i)),
        (Some(true), Some(true))
    );
    let disc = 1 + 16 + 32 + 1 + 32; // after one parent
    assert_eq!(ev(&log, r).encode()[disc], 18);
    assert_eq!(ev(&log, i).encode()[disc], 20);
    assert_eq!(log.state().unwrap().members, before.members);
    // A non-member's replacement is invalid.
    let outsider = Event::create(
        &id(77),
        log.group(),
        log.heads(),
        Body::ReplaceBundle {
            bundle: bundle(1),
            current_inbox_key: [2; 32],
        },
    )
    .unwrap();
    let h = log.insert(outsider).unwrap();
    assert_eq!(log.is_valid(&h), Some(false));
}

// ---------------------------------------------------------------------------
// Founding
// ---------------------------------------------------------------------------

#[test]
fn an_ordinary_genesis_that_starts_as_a_collective_is_refused_a_temporary_one_is_allowed() {
    let (a, b) = (id(1), id(2));
    // Build an ordinary genesis with the review on by hand.
    let request = common::join_request(&b, group_id());
    let bad = Event::create(
        &a,
        group_id(),
        vec![],
        Body::Genesis {
            settings: settings(true),
            second: request.clone(),
            author_bundle: bundle(1),
            author_fallback: [1; 32],
            origin: Origin::Ordinary,
        },
    )
    .unwrap();
    let mut log = Log::new(group_id());
    assert_eq!(
        log.insert(bad),
        Err(Error::Malformed(
            "an ordinary group cannot start as a collective"
        ))
    );
    assert!(log.is_empty());
    // Ordinary with the review off: fine, and a normal group.
    log.insert(founding(&a, &b, group_id(), settings(false)))
        .unwrap();
    assert_eq!(log.state().unwrap().group_type(), GroupType::Normal);
    // Temporary with the review on: fine, and a collective.
    let mut t = Log::new(group_id());
    t.insert(founding(&a, &b, group_id(), settings(true)))
        .unwrap();
    assert_eq!(t.state().unwrap().group_type(), GroupType::Collective);
}

/// A temporary genesis with chosen parts, so each mismatch can be tried alone.
#[allow(clippy::too_many_arguments)]
fn temporary(
    group: GroupId,
    accept_author: &Identity,
    accept_temp: GroupId,
    accept_original: GroupId,
    accept_offer: [u8; 16],
    accept_settings: Settings,
    accept_bundle: Vec<u8>,
    heads: Vec<Hash>,
    original: GroupId,
) -> Event {
    let (a, b) = (id(1), id(2));
    let request = common::join_request(&b, group);
    let accept = Event::create(
        accept_author,
        original,
        vec![],
        Body::AcceptOffer {
            temporary_group: accept_temp,
            original_group: accept_original,
            admitting_event: [2; 32],
            settings: accept_settings,
            offer_id: accept_offer,
            catch_up_bundle: accept_bundle,
            fallback_inbox_key: request.fallback_inbox_key,
        },
    )
    .unwrap();
    Event::create(
        &a,
        group,
        vec![],
        Body::Genesis {
            settings: settings(true),
            second: request,
            author_bundle: bundle(1),
            author_fallback: [1; 32],
            origin: Origin::Temporary {
                original_group: original,
                offer_id: [1; 16],
                heads,
                second_accept: Box::new(accept),
            },
        },
    )
    .unwrap()
}

#[test]
fn a_temporary_genesis_is_refused_when_the_embedded_acceptance_does_not_match() {
    let g = group_id();
    let orig = GroupId([5; 16]);
    let b = id(2);
    let good_bundle = common::join_request(&b, g).catch_up_bundle;
    let ok = |e: Event| Log::new(g).insert(e).is_ok();
    let base =
        |author: &Identity,
         t: GroupId,
         o: GroupId,
         offer: [u8; 16],
         s: Settings,
         bun: Vec<u8>,
         heads: Vec<Hash>,
         original: GroupId| { temporary(g, author, t, o, offer, s, bun, heads, original) };
    assert!(ok(base(
        &b,
        g,
        orig,
        [1; 16],
        settings(true),
        good_bundle.clone(),
        vec![[3; 32]],
        orig
    )));
    // wrong temporary group, original group, offer, settings, bundle, author
    assert!(!ok(base(
        &b,
        GroupId([9; 16]),
        orig,
        [1; 16],
        settings(true),
        good_bundle.clone(),
        vec![[3; 32]],
        orig
    )));
    assert!(!ok(base(
        &b,
        g,
        GroupId([9; 16]),
        [1; 16],
        settings(true),
        good_bundle.clone(),
        vec![[3; 32]],
        orig
    )));
    assert!(!ok(base(
        &b,
        g,
        orig,
        [2; 16],
        settings(true),
        good_bundle.clone(),
        vec![[3; 32]],
        orig
    )));
    assert!(!ok(base(
        &b,
        g,
        orig,
        [1; 16],
        settings(true).with_temporary_groups(true),
        good_bundle.clone(),
        vec![[3; 32]],
        orig
    )));
    assert!(!ok(base(
        &b,
        g,
        orig,
        [1; 16],
        settings(true),
        bundle(99),
        vec![[3; 32]],
        orig
    )));
    assert!(!ok(base(
        &id(3),
        g,
        orig,
        [1; 16],
        settings(true),
        good_bundle.clone(),
        vec![[3; 32]],
        orig
    )));
    // original group equal to the new group
    assert!(!ok(base(
        &b,
        g,
        g,
        [1; 16],
        settings(true),
        good_bundle.clone(),
        vec![[3; 32]],
        g
    )));
    // heads: none, and seventeen
    let heads17: Vec<Hash> = (0..17u8).map(|n| [n; 32]).collect();
    assert!(Event::create(
        &id(1),
        g,
        vec![],
        Body::Genesis {
            settings: settings(true),
            second: common::join_request(&b, g),
            author_bundle: bundle(1),
            author_fallback: [1; 32],
            origin: Origin::Temporary {
                original_group: orig,
                offer_id: [1; 16],
                heads: heads17,
                second_accept: Box::new(ev_accept(&b, g, orig))
            },
        }
    )
    .is_err());
}

fn ev_accept(b: &Identity, g: GroupId, orig: GroupId) -> Event {
    let r = common::join_request(b, g);
    Event::create(
        b,
        orig,
        vec![],
        Body::AcceptOffer {
            temporary_group: g,
            original_group: orig,
            admitting_event: [2; 32],
            settings: settings(true),
            offer_id: [1; 16],
            catch_up_bundle: r.catch_up_bundle,
            fallback_inbox_key: r.fallback_inbox_key,
        },
    )
    .unwrap()
}

#[test]
fn the_largest_temporary_genesis_is_6954_bytes_and_fits_the_event_limit() {
    let (a, b) = (id(1), id(2));
    let g = GroupId([8; 16]);
    let orig = GroupId([5; 16]);
    let r = common::join_request(&b, g);
    let parents: Vec<Hash> = (0..16u8).map(|n| [n + 1; 32]).collect();
    let accept = Event::create(
        &b,
        orig,
        parents.clone(),
        Body::AcceptOffer {
            temporary_group: g,
            original_group: orig,
            admitting_event: [2; 32],
            settings: settings(true),
            offer_id: [1; 16],
            catch_up_bundle: r.catch_up_bundle.clone(),
            fallback_inbox_key: r.fallback_inbox_key,
        },
    )
    .unwrap();
    assert_eq!(
        accept.encode().len(),
        2_534,
        "embedded acceptance with 16 parents"
    );
    let genesis = Event::create(
        &a,
        g,
        vec![],
        Body::Genesis {
            settings: settings(true),
            second: r,
            author_bundle: bundle(1),
            author_fallback: [1; 32],
            origin: Origin::Temporary {
                original_group: orig,
                offer_id: [1; 16],
                heads: parents,
                second_accept: Box::new(accept),
            },
        },
    )
    .unwrap();
    assert_eq!(genesis.encode().len(), 6_954);
    assert_eq!(Event::decode(&genesis.encode()).unwrap(), genesis);
}

#[test]
fn founders_must_have_the_same_admission_at_the_offered_heads_and_now() {
    // The original group: six members. Founders will be seeds 1 and 2.
    let (mut orig, v) = group_of(6);
    let heads = orig.heads();
    let at_heads = orig.state_at_heads(&heads).unwrap();
    let admitting = at_heads.members[&v[1].key()].joined_at;
    let g = GroupId([8; 16]);
    let r = common::join_request(&v[1], g);
    let accept = Event::create(
        &v[1],
        orig.group(),
        vec![],
        Body::AcceptOffer {
            temporary_group: g,
            original_group: orig.group(),
            admitting_event: admitting,
            settings: settings(true),
            offer_id: [1; 16],
            catch_up_bundle: r.catch_up_bundle.clone(),
            fallback_inbox_key: r.fallback_inbox_key,
        },
    )
    .unwrap();
    let genesis = Event::create(
        &v[0],
        g,
        vec![],
        Body::Genesis {
            settings: settings(true),
            second: r,
            author_bundle: bundle(1),
            author_fallback: [1; 32],
            origin: Origin::Temporary {
                original_group: orig.group(),
                offer_id: [1; 16],
                heads: heads.clone(),
                second_accept: Box::new(accept),
            },
        },
    )
    .unwrap();
    assert_eq!(
        check_continuity(&genesis, &at_heads, &orig.state().unwrap()),
        Ok(())
    );

    // The second founder is removed by vote before the check: they are no
    // longer active in the checker's own state.
    let p = propose_removal(&mut orig, &v[0], &v[1]);
    vote(&mut orig, &v[2], p);
    vote(&mut orig, &v[3], p);
    assert!(!orig.state().unwrap().is_active(&v[1].key()));
    assert!(check_continuity(&genesis, &at_heads, &orig.state().unwrap()).is_err());
}

// ---------------------------------------------------------------------------
// Scramble: member-key target and the handled list across a restart
// ---------------------------------------------------------------------------

#[test]
fn the_scramble_target_is_the_member_key_and_other_targets_are_not_this_phone() {
    let (mut log, v) = group_of(6);
    let p = remove(&mut log, &v, &v[5]);
    let state = log.state().unwrap();
    let mut mine = ScrambleGuard::new(v[5].key(), None);
    let own = ScrambleCommand::group(v[5].key(), log.group(), p);
    let other = ScrambleCommand::group(v[4].key(), log.group(), p);
    assert_eq!(
        mine.handle(&other, 0, 0, Some(&state)),
        Decision::Reject(Rejection::NotThisDevice)
    );
    assert_eq!(
        mine.handle(&own, 0, 0, Some(&state)),
        Decision::Wipe(Scope::Group(log.group()))
    );
}

#[test]
fn the_handled_list_survives_a_restart_and_is_forgotten_at_exactly_24_hours() {
    let (mut log, v) = group_of(6);
    let p = remove(&mut log, &v, &v[5]);
    let state = log.state().unwrap();
    let cmd = ScrambleCommand::group(v[5].key(), log.group(), p);
    let mut guard = ScrambleGuard::new(v[5].key(), None);
    assert_eq!(
        guard.handle(&cmd, 0, 1_000, Some(&state)),
        Decision::Wipe(Scope::Group(log.group()))
    );
    let saved = guard.handled_entries();
    assert_eq!(saved, vec![(cmd.id, 1_000)]);
    // Stop and start: a new guard with the saved list refuses the repeat.
    let mut restarted = ScrambleGuard::new(v[5].key(), None).with_handled(saved.clone());
    assert_eq!(
        restarted.handle(&cmd, 0, 2_000, Some(&state)),
        Decision::Reject(Rejection::AlreadyHandled)
    );
    // Still remembered one millisecond before 24 hours; gone at exactly 24 hours
    // (the command's own age is then 24 hours too, so it expires on its own).
    let mut early = ScrambleGuard::new(v[5].key(), None).with_handled(saved.clone());
    assert_eq!(
        early.handle(&cmd, 0, 1_000 + SCRAMBLE_LIFETIME_MS - 1, Some(&state)),
        Decision::Reject(Rejection::AlreadyHandled)
    );
    let mut late = ScrambleGuard::new(v[5].key(), None).with_handled(saved);
    assert_eq!(
        late.handle(&cmd, 0, 1_000 + SCRAMBLE_LIFETIME_MS, Some(&state)),
        Decision::Wipe(Scope::Group(log.group()))
    );
    assert!(late
        .handled_entries()
        .iter()
        .all(|(_, at)| *at == 1_000 + SCRAMBLE_LIFETIME_MS));
}

#[test]
fn an_aged_command_crosses_relays_and_expires_at_exactly_24_hours() {
    let (mut log, v) = group_of(6);
    let p = remove(&mut log, &v, &v[5]);
    let cmd = ScrambleCommand::group(v[5].key(), log.group(), p);
    let state = log.state().unwrap();
    let mut item = AgedItem::new(cmd.hash());
    item.add_hop(&v[1], 2 * HOUR).unwrap();
    item.add_hop(&id(99), 30 * HOUR).unwrap(); // a stranger's time counts for nothing
    item.add_hop(&v[2], 3 * HOUR).unwrap();
    let carried = item.verified_age_ms(|k| state.is_active(k)).unwrap();
    assert_eq!(carried, 5 * HOUR);
    // 18 h 59 m 59.999 s held here: still live; exactly 19 h: expired.
    let held_ok = 19 * HOUR - 1;
    let mut g = ScrambleGuard::new(v[5].key(), None);
    assert_eq!(
        g.handle(&cmd, carried + held_ok, 0, Some(&state)),
        Decision::Wipe(Scope::Group(log.group()))
    );
    let mut g = ScrambleGuard::new(v[5].key(), None);
    assert_eq!(
        g.handle(&cmd, carried + 19 * HOUR, 0, Some(&state)),
        Decision::Reject(Rejection::Expired)
    );
}

const HOUR: u64 = 3_600_000;

// ---------------------------------------------------------------------------
// The one-event state step against full derivation
// ---------------------------------------------------------------------------

/// Feeds `event` to `log` through the shortcut-capable path and compares the
/// returned state with a full derivation on a copy.
fn feed(log: &mut Log, state: &mut GroupState, event: Event) -> bool {
    let eligible = log.shortcut_applies(&event);
    let mut reference = log.clone();
    reference.insert(event.clone()).unwrap();
    let (_, got) = log.insert_with_state(event, state).unwrap();
    assert_eq!(
        got,
        reference.state().unwrap(),
        "shortcut == full derivation"
    );
    assert_eq!(log.state().unwrap(), got);
    *state = got;
    eligible
}

#[test]
fn the_one_event_step_matches_full_derivation_on_every_case() {
    let (mut log, v) = group_of(7);
    let mut state = log.state().unwrap();
    let mut shortcuts = 0;
    let mut fulls = 0;
    let mut count = |used: bool| {
        if used {
            shortcuts += 1
        } else {
            fulls += 1
        }
    };

    // Straight line: a removal proposal and its votes.
    let proposal = Event::create(
        &v[0],
        log.group(),
        log.heads(),
        Body::ProposeRevoke {
            electorate: everyone(&log),
            target: v[5].key(),
        },
    )
    .unwrap();
    let p = proposal.hash();
    count(feed(&mut log, &mut state, proposal));
    let base_heads = log.heads();
    let vote1 = Event::create(
        &v[1],
        log.group(),
        base_heads.clone(),
        Body::VoteRevoke { proposal: p },
    )
    .unwrap();
    count(feed(&mut log, &mut state, vote1));

    // A fork from the older head: a late branch, full derivation.
    let fork = Event::create(
        &v[2],
        log.group(),
        base_heads.clone(),
        Body::VoteRevoke { proposal: p },
    )
    .unwrap();
    count(feed(&mut log, &mut state, fork));
    assert_eq!(log.heads().len(), 2);

    // A merge over every head, which carries the removal.
    let merge = Event::create(
        &v[3],
        log.group(),
        log.heads(),
        Body::VoteRevoke { proposal: p },
    )
    .unwrap();
    count(feed(&mut log, &mut state, merge));
    assert!(!state.is_active(&v[5].key()));

    // An invalid event: a vote for a proposal that does not exist.
    let bogus = Event::create(
        &v[1],
        log.group(),
        log.heads(),
        Body::VoteRevoke { proposal: [3; 32] },
    )
    .unwrap();
    count(feed(&mut log, &mut state, bogus.clone()));
    assert_eq!(log.is_valid(&bogus.hash()), Some(false));

    // An event from the removed member, then a duplicate of it.
    let ghost = Event::create(
        &v[5],
        log.group(),
        log.heads(),
        Body::VoteRevoke { proposal: p },
    )
    .unwrap();
    count(feed(&mut log, &mut state, ghost.clone()));
    assert!(!log.shortcut_applies(&ghost), "already held");
    count(feed(&mut log, &mut state, ghost));

    // Settings: a collective's members vote on new settings.
    let new_settings = Settings::new(2, true, true, true, true).unwrap();
    let ps = Event::create(
        &v[0],
        log.group(),
        log.heads(),
        Body::ProposeSettings {
            settings: new_settings,
            electorate: everyone(&log),
        },
    )
    .unwrap();
    let psh = ps.hash();
    count(feed(&mut log, &mut state, ps));
    let vs = Event::create(
        &v[1],
        log.group(),
        log.heads(),
        Body::VoteSettings { proposal: psh },
    )
    .unwrap();
    count(feed(&mut log, &mut state, vs));
    let vs = Event::create(
        &v[2],
        log.group(),
        log.heads(),
        Body::VoteSettings { proposal: psh },
    )
    .unwrap();
    count(feed(&mut log, &mut state, vs));

    // A fresh admission through the ordinary join steps.
    let req = common::join_request(&id(40), log.group());
    let join = Event::create(
        &v[0],
        log.group(),
        log.heads(),
        Body::Propose { request: req },
    )
    .unwrap();
    let jh = join.hash();
    count(feed(&mut log, &mut state, join));
    let ap = Event::create(
        &v[1],
        log.group(),
        log.heads(),
        Body::Approve {
            proposal: jh,
            age_ms: 1_000,
        },
    )
    .unwrap();
    count(feed(&mut log, &mut state, ap));
    let ad = Event::create(
        &v[0],
        log.group(),
        log.heads(),
        Body::Admit {
            proposal: jh,
            age_ms: 120_000,
            rejection_ages: vec![],
        },
    )
    .unwrap();
    count(feed(&mut log, &mut state, ad));

    assert!(
        shortcuts >= 8 && fulls >= 2,
        "both paths were exercised: {shortcuts} / {fulls}"
    );
}

#[test]
fn the_one_event_step_matches_full_derivation_in_a_normal_group_with_a_clash() {
    // A normal group: an admin's decision and the SuperAdmin's about the same
    // member, made without seeing each other, so the admin's is set aside.
    let (mut log, a, b) = common::normal_group(true);
    let c = id(3);
    let add_c = Event::create(
        &a,
        log.group(),
        log.heads(),
        Body::AdminAdd {
            request: common::join_request(&c, log.group()),
        },
    )
    .unwrap();
    let mut state = log.state().unwrap();
    assert!(feed(&mut log, &mut state, add_c));
    let make_admin = Event::create(
        &a,
        log.group(),
        log.heads(),
        Body::SetAdmin {
            target: b.key(),
            admin: true,
        },
    )
    .unwrap();
    assert!(feed(&mut log, &mut state, make_admin));
    let heads = log.heads();
    // Two concurrent decisions about c from the same heads.
    let by_super = Event::create(
        &a,
        log.group(),
        heads.clone(),
        Body::AdminRemove { target: c.key() },
    )
    .unwrap();
    let by_admin = Event::create(
        &b,
        log.group(),
        heads,
        Body::SetAdmin {
            target: c.key(),
            admin: true,
        },
    )
    .unwrap();
    assert!(feed(&mut log, &mut state, by_super));
    assert!(
        !feed(&mut log, &mut state, by_admin),
        "a concurrent branch: full derivation"
    );
    assert!(state
        .warnings
        .iter()
        .any(|w| matches!(w, Warning::OverruledBySuperAdmin { .. })));
}

// ---------------------------------------------------------------------------
// Removals: old-generation exception, bundle rule, bounded set (gate 6 slice C)
// ---------------------------------------------------------------------------

#[test]
fn the_removed_phone_decrypts_under_the_retained_generation_in_every_arrival_order() {
    // The removed phone holds only generation 1 and never gets generation 2, so
    // for it generation 1 is still in use: evidence takes the ordinary path and
    // the command goes to the guard. Step 2 (new keys) is a no-op for it, which
    // covers evidence and command arriving after the new keys went out.
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for order in orders {
        let (mut log, v) = group_of(6);
        let pre = log.clone();
        let p = remove(&mut log, &v, &v[5]);
        let cmd = ScrambleCommand::group(v[5].key(), log.group(), p);
        let mut rx = pre;
        let mut guard = ScrambleGuard::new(v[5].key(), None);
        let mut wiped = None;
        let mut have_cmd = false;
        for step in order {
            match step {
                0 => {
                    for e in evidence_of(&log, &p) {
                        rx.insert(e).unwrap();
                    }
                }
                1 => have_cmd = true,
                _ => {}
            }
            if have_cmd && wiped.is_none() {
                let s = rx.state().unwrap();
                if let Decision::Wipe(sc) = guard.handle(&cmd, 0, 1, Some(&s)) {
                    wiped = Some(sc);
                }
            }
        }
        assert_eq!(wiped, Some(Scope::Group(log.group())), "order {order:?}");
    }
}

#[test]
fn a_continuing_member_receiving_the_removal_first_still_accepts_a_late_command() {
    let (mut log, v) = group_of(6);
    let mut rx = log.clone();
    let p = remove(&mut log, &v, &v[5]);
    let cmd = ScrambleCommand::group(v[5].key(), log.group(), p);
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&log, &[p], 1_000);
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
    let c1 = ScrambleCommand::group(v[5].key(), log.group(), p1);
    let mut ring = Keyring::new(v[0].key());
    ring.key_change(&log, &[p1], 100);
    let p2 = remove(&mut log, &v, &v[6]);
    let c2 = ScrambleCommand::group(v[6].key(), log.group(), p2);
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
    let target = v[5].key();
    let mut l = log.clone();
    let h = l
        .append(
            &v[0],
            Body::Propose {
                request: common::join_request(&id(99), log.group()),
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
    let other = ScrambleCommand::group(target, log.group(), [5; 32]);
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&other)),
        Verdict::NotInSet
    );
    let owner = ScrambleCommand::owner(target, "x");
    assert_eq!(
        ring.accept(&mut rx, 1, Item::Command(&owner)),
        Verdict::NotInSet
    );
    let cmds = [other];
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
