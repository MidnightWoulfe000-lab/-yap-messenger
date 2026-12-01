//! A member's own display name in the group (group mechanics 2b): any member may name themselves,
//! nobody else, the newest wins, limits hold, a newcomer derives the names from the log, and the
//! order of admission is a stable number that never changes.
mod common;
use common::*;
use yap_groups::*;

fn name(log: &mut Log, who: &Identity, text: &str) -> Hash {
    log.append(
        who,
        Body::MemberName {
            name: text.to_owned(),
        },
    )
    .unwrap()
}

#[test]
fn the_event_encodes_decodes_and_keeps_to_its_limits() {
    let a = id(1);
    let make = |n: &str| {
        Event::create(
            &a,
            group_id(),
            vec![[1; 32]],
            Body::MemberName { name: n.into() },
        )
    };
    let ok = make("Sam").unwrap();
    assert_eq!(Event::decode(&ok.encode()).unwrap(), ok);
    assert!(make("").is_err());
    assert!(make("   ").is_err());
    assert!(make(&"x".repeat(MAX_NAME_BYTES + 1)).is_err());
    assert!(make("bell\u{7}").is_err());
    assert!(make(&"x".repeat(MAX_NAME_BYTES)).is_ok());
}

#[test]
fn every_member_names_themselves_and_only_themselves() {
    let (mut log, a, b) = normal_group(true);
    let c = id(3);
    add(&mut log, &a, &b, &c);
    for (who, n) in [(&a, "Alex"), (&b, "Bo"), (&c, "Cat")] {
        let h = name(&mut log, who, n);
        assert_eq!(log.is_valid(&h), Some(true), "{n}");
    }
    let state = log.state().unwrap();
    assert_eq!(state.names.get(&a.key()).map(String::as_str), Some("Alex"));
    assert_eq!(state.names.get(&b.key()).map(String::as_str), Some("Bo"));
    assert_eq!(state.names.get(&c.key()).map(String::as_str), Some("Cat"));
    // A stranger cannot add a name for themselves.
    let h = name(&mut log, &id(9), "Stranger");
    assert_eq!(log.is_valid(&h), Some(false));
    assert!(!log.state().unwrap().names.contains_key(&id(9).key()));
}

#[test]
fn a_member_who_renames_replaces_their_name_only() {
    let (mut log, a, b) = normal_group(true);
    name(&mut log, &a, "Alex");
    name(&mut log, &b, "Bo");
    name(&mut log, &a, "Alexandra");
    let names = log.state().unwrap().names;
    assert_eq!(names.get(&a.key()).map(String::as_str), Some("Alexandra"));
    assert_eq!(names.get(&b.key()).map(String::as_str), Some("Bo"));
}

#[test]
fn a_removed_members_later_name_is_not_accepted() {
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
    let h = name(&mut log, &target, "Too late");
    assert_eq!(log.is_valid(&h), Some(false));
    assert!(!log.state().unwrap().names.contains_key(&target.key()));
}

#[test]
fn a_newcomer_derives_every_name_from_the_log() {
    let (mut log, a, b) = normal_group(true);
    name(&mut log, &a, "Alex");
    name(&mut log, &b, "Bo");
    let mut newcomer = Log::new(log.group());
    sync(&log, &mut newcomer);
    assert_eq!(newcomer.state().unwrap().names, log.state().unwrap().names);
}

#[test]
fn the_order_of_admission_is_stable_as_people_join() {
    let (mut log, a, b) = normal_group(true);
    let c = id(3);
    add(&mut log, &a, &b, &c);
    let depth_of = |log: &Log, m: &MemberKey| {
        let s = log.state().unwrap();
        log.depth_of(&s.members[m].joined_at).unwrap()
    };
    let (da, db, dc) = (
        depth_of(&log, &a.key()),
        depth_of(&log, &b.key()),
        depth_of(&log, &c.key()),
    );
    assert_eq!((da, db), (0, 0), "the two founders are the founding event");
    assert!(dc > 0, "a later member is deeper");
    let d = id(4);
    add(&mut log, &a, &b, &d);
    assert_eq!(
        depth_of(&log, &c.key()),
        dc,
        "an earlier member keeps their place"
    );
    assert!(depth_of(&log, &d.key()) > dc);
}
