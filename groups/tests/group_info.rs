//! Group name, description and photo (group mechanics 2a): who may set them, the newest wins,
//! a SuperAdmin's change beats another admin's when neither saw the other, a newcomer derives the
//! current info from the log, and the change lines.
mod common;
use common::*;
use yap_groups::*;

fn info(name: &str, description: &str) -> Body {
    Body::GroupInfo {
        name: name.into(),
        description: description.into(),
        photo: None,
    }
}

fn set(log: &mut Log, who: &Identity, name: &str) -> Hash {
    log.append(who, info(name, "")).unwrap()
}

fn shown(log: &Log) -> Option<String> {
    log.state().unwrap().info.map(|i| i.name)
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
fn the_event_encodes_and_decodes_and_refuses_what_is_out_of_limits() {
    let a = id(1);
    let ok = Event::create(
        &a,
        group_id(),
        vec![[1; 32]],
        Body::GroupInfo {
            name: "Walkers".into(),
            description: "Saturday walks\nBring water".into(),
            photo: Some(Photo {
                hash: [9; 32],
                size: MAX_PHOTO_BYTES,
            }),
        },
    )
    .unwrap();
    assert_eq!(Event::decode(&ok.encode()).unwrap(), ok);
    let bad = |name: &str, description: &str, photo: Option<Photo>| {
        Event::create(
            &a,
            group_id(),
            vec![[1; 32]],
            Body::GroupInfo {
                name: name.into(),
                description: description.into(),
                photo,
            },
        )
        .is_err()
    };
    assert!(bad("", "", None), "a name is required");
    assert!(bad("   ", "", None), "a blank name is not a name");
    assert!(bad(&"x".repeat(MAX_NAME_BYTES + 1), "", None));
    assert!(bad("tab\there", "", None));
    assert!(bad("ok", &"y".repeat(MAX_DESCRIPTION_BYTES + 1), None));
    assert!(bad("ok", "bell\u{7}", None));
    for size in [0, MAX_PHOTO_BYTES + 1] {
        assert!(bad(
            "ok",
            "",
            Some(Photo {
                hash: [1; 32],
                size
            })
        ));
    }
    assert!(!bad(
        &"x".repeat(MAX_NAME_BYTES),
        &"y".repeat(MAX_DESCRIPTION_BYTES),
        None
    ));
}

#[test]
fn in_a_normal_group_the_super_admin_and_admins_may_edit_and_members_may_not() {
    let (mut log, a, b, c) = normal_with_admin();
    let by_super = set(&mut log, &a, "Walkers");
    let by_admin = set(&mut log, &b, "Walkers Club");
    let by_member = set(&mut log, &c, "Mine now");
    let stranger = set(&mut log, &id(9), "Hijack");
    assert_eq!(log.is_valid(&by_super), Some(true));
    assert_eq!(log.is_valid(&by_admin), Some(true));
    assert_eq!(log.is_valid(&by_member), Some(false));
    assert_eq!(log.is_valid(&stranger), Some(false));
    assert_eq!(shown(&log).as_deref(), Some("Walkers Club"));
}

#[test]
fn in_a_collective_any_member_may_edit() {
    let (mut log, a, b) = new_group(true, true);
    let c = id(3);
    add(&mut log, &a, &b, &c);
    for (who, name) in [(&a, "One"), (&b, "Two"), (&c, "Three")] {
        let h = set(&mut log, who, name);
        assert_eq!(log.is_valid(&h), Some(true), "{name}");
    }
    assert_eq!(shown(&log).as_deref(), Some("Three"));
    assert_eq!(set_valid(&mut log, &id(9)), Some(false));
}

fn set_valid(log: &mut Log, who: &Identity) -> Option<bool> {
    let h = set(log, who, "Not a member");
    log.is_valid(&h)
}

#[test]
fn the_newest_change_wins_and_each_change_has_one_line() {
    let (mut log, a, b, _c) = normal_with_admin();
    set(&mut log, &a, "Walkers");
    log.append(&b, info("Walkers Club", "Saturdays")).unwrap();
    log.append(
        &a,
        Body::GroupInfo {
            name: "Walkers Club".into(),
            description: "Saturdays".into(),
            photo: Some(Photo {
                hash: [4; 32],
                size: 1000,
            }),
        },
    )
    .unwrap();
    let state = log.state().unwrap();
    let now = state.info.unwrap();
    assert_eq!(now.name, "Walkers Club");
    assert_eq!(now.description, "Saturdays");
    assert_eq!(now.photo.map(|p| p.size), Some(1000));
    // The first info makes no line; then name and description by b, then the photo by a.
    let lines = state.info_changes;
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].author, b.key());
    assert_eq!(lines[0].name.as_deref(), Some("Walkers Club"));
    assert_eq!(lines[0].description.as_deref(), Some("Saturdays"));
    assert!(!lines[0].photo_changed);
    assert_eq!(lines[1].author, a.key());
    assert!(lines[1].photo_changed);
    assert!(lines[1].name.is_none());
}

#[test]
fn a_repeat_that_changes_nothing_makes_no_line() {
    let (mut log, a, b, _c) = normal_with_admin();
    set(&mut log, &a, "Walkers");
    set(&mut log, &b, "Walkers");
    assert!(log.state().unwrap().info_changes.is_empty());
}

/// Two changes made from the same parents: neither phone had seen the other's.
fn concurrent(log: &mut Log, first: (&Identity, &str), second: (&Identity, &str)) {
    let parents = log.heads();
    for (who, name) in [first, second] {
        let e = Event::create(who, log.group(), parents.clone(), info(name, "")).unwrap();
        log.insert(e).unwrap();
    }
}

#[test]
fn a_super_admins_change_beats_another_admins_whatever_the_order() {
    for round in 0..12u8 {
        let (mut log, a, b, _c) = normal_with_admin();
        set(&mut log, &a, "Start");
        let (n1, n2) = (format!("Super {round}"), format!("Admin {round}"));
        if round % 2 == 0 {
            concurrent(&mut log, (&a, &n1), (&b, &n2));
        } else {
            concurrent(&mut log, (&b, &n2), (&a, &n1));
        }
        assert_eq!(shown(&log), Some(n1), "round {round}");
    }
}

#[test]
fn clashing_changes_between_equals_converge_on_every_phone() {
    // Two admins (neither the SuperAdmin) and a collective both fall back to the log's own
    // order, so two phones that insert the events the other way round agree.
    let (mut one, a, b) = new_group(true, true);
    set(&mut one, &a, "Start");
    let mut two = Log::new(one.group());
    sync(&one, &mut two);
    let parents = one.heads();
    let ea = Event::create(&a, one.group(), parents.clone(), info("From a", "")).unwrap();
    let eb = Event::create(&b, one.group(), parents, info("From b", "")).unwrap();
    one.insert(ea.clone()).unwrap();
    one.insert(eb.clone()).unwrap();
    two.insert(eb).unwrap();
    two.insert(ea).unwrap();
    assert_eq!(one.state().unwrap(), two.state().unwrap());
    assert!(shown(&one).is_some());
}

#[test]
fn a_change_made_after_seeing_another_is_always_later() {
    // b sees the SuperAdmin's change and then changes it: that is later, not a clash.
    let (mut log, a, b, _c) = normal_with_admin();
    set(&mut log, &a, "Super says");
    set(&mut log, &b, "Admin then says");
    assert_eq!(shown(&log).as_deref(), Some("Admin then says"));
}

#[test]
fn a_newcomer_derives_the_current_info_from_the_log() {
    let (mut log, a, b, _c) = normal_with_admin();
    set(&mut log, &a, "Walkers");
    log.append(&b, info("Walkers Club", "Saturdays")).unwrap();
    let mut newcomer = Log::new(log.group());
    sync(&log, &mut newcomer);
    let theirs = newcomer.state().unwrap();
    let ours = log.state().unwrap();
    assert_eq!(theirs.info, ours.info);
    assert_eq!(theirs.info_changes, ours.info_changes);
    assert_eq!(theirs.info.unwrap().name, "Walkers Club");
}

#[test]
fn a_removed_members_later_change_is_not_accepted() {
    let (mut log, a, b) = new_group(true, true);
    let members: Vec<Identity> = (3..=6).map(id).collect();
    for m in &members {
        add(&mut log, &a, &b, m);
    }
    let target = id(6);
    let proposal = log
        .append(
            &a,
            Body::ProposeRevoke {
                electorate: log.state().unwrap().active_members(),
                target: target.key(),
            },
        )
        .unwrap();
    for voter in [&b, &members[0], &members[1]] {
        if log.state().unwrap().is_active(&target.key()) {
            log.append(voter, Body::VoteRevoke { proposal }).unwrap();
        }
    }
    assert!(!log.state().unwrap().is_active(&target.key()));
    let h = set(&mut log, &target, "After removal");
    assert_eq!(log.is_valid(&h), Some(false));
}
