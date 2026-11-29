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

/// A new collective with founders `a` and `b`, a 1-minute objection window
/// and group scramble on.
pub fn new_group(independent_approval: bool, group_revoking: bool) -> (Log, Identity, Identity) {
    new_group_with(Settings::new(1, independent_approval, group_revoking, true, true).unwrap())
}

/// A normal group: `a` is the creator and SuperAdmin.
pub fn normal_group(group_revoking: bool) -> (Log, Identity, Identity) {
    new_group_with(Settings::new(1, true, group_revoking, true, false).unwrap())
}

/// A test join request: a bundle of the right length filled with one byte (the
/// endpoint's real `YGK1` record is not built here) and a fallback key.
pub fn join_request(identity: &Identity, group: GroupId) -> JoinRequest {
    let k = identity.key().0;
    JoinRequest::sign(identity, group, vec![k[0]; BUNDLE_LEN], [k[1]; 32]).unwrap()
}

/// A founding event. A collective can only start as a temporary group (owner
/// decision, 29 November 2026), so `rejection_review` on builds a temporary
/// founding with the second founder's embedded `AcceptOffer`.
pub fn founding(author: &Identity, second: &Identity, group: GroupId, settings: Settings) -> Event {
    let request = join_request(second, group);
    let origin = if settings.rejection_review {
        let accept = Event::create(
            second,
            GroupId([5; 16]),
            vec![],
            Body::AcceptOffer {
                temporary_group: group,
                original_group: GroupId([5; 16]),
                admitting_event: [2; 32],
                settings,
                offer_id: [1; 16],
                catch_up_bundle: request.catch_up_bundle.clone(),
                fallback_inbox_key: request.fallback_inbox_key,
            },
        )
        .unwrap();
        Origin::Temporary {
            original_group: GroupId([5; 16]),
            offer_id: [1; 16],
            heads: vec![[3; 32]],
            second_accept: Box::new(accept),
        }
    } else {
        Origin::Ordinary
    };
    let k = author.key().0;
    Event::create(
        author,
        group,
        vec![],
        Body::Genesis {
            settings,
            second: request,
            author_bundle: vec![k[0]; BUNDLE_LEN],
            author_fallback: [k[1]; 32],
            origin,
        },
    )
    .unwrap()
}

pub fn new_group_with(settings: Settings) -> (Log, Identity, Identity) {
    let (a, b) = (id(1), id(2));
    let group = group_id();
    let genesis = founding(&a, &b, group, settings);
    let mut log = Log::new(group);
    log.insert(genesis).unwrap();
    (log, a, b)
}

pub fn propose(log: &mut Log, sponsor: &Identity, candidate: &Identity) -> Hash {
    let request = join_request(candidate, log.group());
    log.append(sponsor, Body::Propose { request }).unwrap()
}

pub fn approve(log: &mut Log, who: &Identity, proposal: Hash) -> Hash {
    log.append(
        who,
        Body::Approve {
            proposal,
            age_ms: EARLY,
        },
    )
    .unwrap()
}

pub fn admit(log: &mut Log, sponsor: &Identity, proposal: Hash) -> Hash {
    log.append(
        sponsor,
        Body::Admit {
            proposal,
            age_ms: WINDOW_MS,
            rejection_ages: vec![],
        },
    )
    .unwrap()
}

/// Full admission: `sponsor` proposes, `approver` approves, sponsor admits.
pub fn add(log: &mut Log, sponsor: &Identity, approver: &Identity, candidate: &Identity) {
    let p = propose(log, sponsor, candidate);
    approve(log, approver, p);
    let admitted = admit(log, sponsor, p);
    assert_eq!(
        log.is_valid(&admitted),
        Some(true),
        "admission should be valid"
    );
}

/// A group of `n` members (seeds 1..=n), each admitted with approval from
/// founder b.
pub fn group_of(n: u8, independent_approval: bool, group_revoking: bool) -> (Log, Vec<Identity>) {
    let (mut log, a, b) = new_group(independent_approval, group_revoking);
    for seed in 3..=n {
        let candidate = id(seed);
        add(&mut log, &a, &b, &candidate);
    }
    let mut people = vec![a, b];
    people.extend((3..=n).map(id));
    (log, people)
}

/// Copies every event `from` has that `to` lacks.
/// Every current member, as the list for a new vote.
pub fn everyone(log: &Log) -> Vec<MemberKey> {
    log.state().unwrap().active_members()
}

pub fn sync(from: &Log, to: &mut Log) {
    for event in from.events() {
        to.insert(event.clone()).unwrap();
    }
}
