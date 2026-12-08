//! `BackupPolicy` (profile backup specification 10.5): the same authority, order and clash rule as
//! `GroupInfo`, kept in its own event so a name edit cannot silently turn the flag back.
mod common;
use common::*;
use yap_groups::*;

fn policy(on: bool) -> Body {
    Body::BackupPolicy {
        members_may_back_up: on,
    }
}

fn info(name: &str) -> Body {
    Body::GroupInfo {
        name: name.into(),
        description: String::new(),
        photo: None,
    }
}

fn may(log: &Log) -> bool {
    log.state().unwrap().members_may_back_up()
}

/// A normal group: `a` is the SuperAdmin, `b` an admin, `c` an ordinary member.
fn normal_with_admin() -> (Log, Identity, Identity, Identity) {
    let (mut log, a, b) = normal_group(true);
    log.append(
        &a,
        Body::SetAdmin {
            target: b.key(),
            admin: true,
        },
    )
    .unwrap();
    let c = id(3);
    add(&mut log, &a, &b, &c);
    (log, a, b, c)
}

#[test]
fn the_event_round_trips_and_a_bad_flag_is_refused() {
    let a = id(1);
    for on in [true, false] {
        let e = Event::create(&a, group_id(), vec![[1; 32]], policy(on)).unwrap();
        assert_eq!(Event::decode(&e.encode()).unwrap(), e);
    }
    let e = Event::create(&a, group_id(), vec![[1; 32]], policy(true)).unwrap();
    let mut bytes = e.encode();
    // The flag sits just before the 64-byte signature.
    let at = bytes.len() - 64 - 1;
    bytes[at] = 2;
    assert!(Event::decode(&bytes).is_err());
}

#[test]
fn the_default_is_on_and_the_first_event_can_turn_it_off() {
    let (mut log, a, _b, _c) = normal_with_admin();
    assert!(may(&log), "members may back up by default");
    let off = log.append(&a, policy(false)).unwrap();
    assert!(!may(&log));
    let state = log.state().unwrap();
    assert_eq!(state.policy_changes.len(), 1);
    assert_eq!(state.policy_changes[0].event, off);
    assert!(!state.policy_changes[0].members_may_back_up);
    log.append(&a, policy(true)).unwrap();
    assert!(may(&log));
    assert_eq!(log.state().unwrap().policy_changes.len(), 2);
    // Setting what is already set makes no change line.
    log.append(&a, policy(true)).unwrap();
    assert_eq!(log.state().unwrap().policy_changes.len(), 2);
}

#[test]
fn in_a_normal_group_only_an_admin_may_set_it_and_the_superadmin_counts() {
    let (mut log, a, b, c) = normal_with_admin();
    let by_member = log.append(&c, policy(false)).unwrap();
    assert_eq!(log.is_valid(&by_member), Some(false));
    assert!(may(&log));
    let by_admin = log.append(&b, policy(false)).unwrap();
    assert_eq!(log.is_valid(&by_admin), Some(true));
    assert!(!may(&log));
    let by_super = log.append(&a, policy(true)).unwrap();
    assert_eq!(log.is_valid(&by_super), Some(true));
    assert!(may(&log));
}

#[test]
fn in_a_collective_any_member_may_set_it() {
    let (mut log, people) = group_of(4, false, true);
    let any = &people[3];
    let h = log.append(any, policy(false)).unwrap();
    assert_eq!(log.is_valid(&h), Some(true));
    assert!(!may(&log));
}

#[test]
fn the_latest_in_the_log_order_wins() {
    let (mut log, a, b, _c) = normal_with_admin();
    log.append(&b, policy(false)).unwrap();
    log.append(&a, policy(true)).unwrap();
    log.append(&b, policy(false)).unwrap();
    assert!(!may(&log));
}

#[test]
fn the_superadmin_beats_another_admin_when_neither_saw_the_other_in_every_order() {
    let (log, a, b, _c) = normal_with_admin();
    let heads = log.heads();
    let by_admin = Event::create(&b, group_id(), heads.clone(), policy(false)).unwrap();
    let by_super = Event::create(&a, group_id(), heads, policy(true)).unwrap();
    for order in [[&by_admin, &by_super], [&by_super, &by_admin]] {
        let mut l = log.clone();
        for e in order {
            l.insert(e.clone()).unwrap();
        }
        let state = l.state().unwrap();
        assert!(
            state.members_may_back_up(),
            "the SuperAdmin's decision stands"
        );
        assert!(state.warnings.iter().any(|w| matches!(
            w,
            Warning::OverruledBySuperAdmin { event, by }
                if *event == by_admin.hash() && *by == by_super.hash()
        )));
    }
    // And the other way round: the SuperAdmin turns it off, the admin turns it on.
    let heads = log.heads();
    let s_off = Event::create(&a, group_id(), heads.clone(), policy(false)).unwrap();
    let b_on = Event::create(&b, group_id(), heads, policy(true)).unwrap();
    let mut l = log.clone();
    l.insert(b_on).unwrap();
    l.insert(s_off).unwrap();
    assert!(!may(&l));
}

#[test]
fn a_name_edit_during_a_split_does_not_turn_the_flag_back() {
    let (log, a, b, _c) = normal_with_admin();
    let heads = log.heads();
    let off = Event::create(&a, group_id(), heads.clone(), policy(false)).unwrap();
    // Another admin renames the group without having seen the policy event.
    let rename = Event::create(&b, group_id(), heads, info("New name")).unwrap();
    for order in [[&off, &rename], [&rename, &off]] {
        let mut l = log.clone();
        for e in order {
            l.insert(e.clone()).unwrap();
        }
        let state = l.state().unwrap();
        assert!(!state.members_may_back_up(), "the flag is its own event");
        assert_eq!(
            state.info.as_ref().map(|i| i.name.as_str()),
            Some("New name")
        );
    }
}

#[test]
fn a_return_and_a_policy_do_not_interfere() {
    let (mut log, a, _b, _c) = normal_with_admin();
    log.append(&a, policy(false)).unwrap();
    let state = log.state().unwrap();
    assert!(state.returns.is_empty());
    assert!(!state.members_may_back_up());
}
