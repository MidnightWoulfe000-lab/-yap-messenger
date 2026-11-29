#![allow(dead_code)]
use yap_groups::*;

pub const WINDOW_MS: u64 = 60_000;
pub const EARLY: u64 = 1_000;

pub fn id(n: u8) -> Identity {
    Identity::from_seed([n; 32])
}
pub fn group_id() -> GroupId {
    GroupId([7; 16])
}

pub fn genesis_with(a: &Identity, b: &Identity, settings: Settings) -> Event {
    let group = group_id();
    Event::create(
        a,
        group,
        vec![],
        Body::Genesis {
            settings,
            second: JoinRequest::sign(b, group),
        },
    )
    .unwrap()
}

pub fn new_group() -> (Log, Identity, Identity) {
    let (a, b) = (id(1), id(2));
    let settings = Settings::new(1, true, true, true, true).unwrap();
    let mut log = Log::new(group_id());
    log.insert(genesis_with(&a, &b, settings)).unwrap();
    (log, a, b)
}

pub fn everyone(log: &Log) -> Vec<MemberKey> {
    log.state().unwrap().active_members()
}

pub fn add(log: &mut Log, sponsor: &Identity, approver: &Identity, who: &Identity) {
    let request = JoinRequest::sign(who, log.group());
    let p = log.append(sponsor, Body::Propose { request }).unwrap();
    log.append(
        approver,
        Body::Approve {
            proposal: p,
            age_ms: EARLY,
        },
    )
    .unwrap();
    let a = log
        .append(
            sponsor,
            Body::Admit {
                proposal: p,
                age_ms: WINDOW_MS,
                rejection_ages: vec![],
            },
        )
        .unwrap();
    assert_eq!(log.is_valid(&a), Some(true));
}

/// Members with seeds 1..=n.
pub fn group_of(n: u8) -> (Log, Vec<Identity>) {
    let (mut log, a, b) = new_group();
    for s in 3..=n {
        add(&mut log, &a, &b, &id(s));
    }
    let mut p = vec![a, b];
    p.extend((3..=n).map(id));
    (log, p)
}

pub fn propose_removal(log: &mut Log, by: &Identity, target: &Identity) -> Hash {
    let electorate = everyone(log);
    log.append(
        by,
        Body::ProposeRevoke {
            electorate,
            target: target.key(),
        },
    )
    .unwrap()
}

pub fn vote(log: &mut Log, by: &Identity, proposal: Hash) -> Hash {
    log.append(by, Body::VoteRevoke { proposal }).unwrap()
}

/// Proposal plus two votes (the fixed threshold of 3 in groups of 6 or more).
pub fn remove(log: &mut Log, v: &[Identity], target: &Identity) -> Hash {
    let p = propose_removal(log, &v[0], target);
    vote(log, &v[1], p);
    if log.state().unwrap().is_active(&target.key()) {
        vote(log, &v[2], p);
    }
    assert!(!log.state().unwrap().is_active(&target.key()));
    p
}

pub fn evidence_of(log: &Log, p: &Hash) -> Vec<Event> {
    log.events()
        .into_iter()
        .filter(|e| match &e.body {
            Body::ProposeRevoke { .. } => &e.hash() == p,
            Body::VoteRevoke { proposal } => proposal == p,
            _ => false,
        })
        .cloned()
        .collect()
}
