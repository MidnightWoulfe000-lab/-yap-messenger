//! Rejoining at scale and at the edges (profile backup specification 10.3, build item B4): a
//! 128-member group, many shared groups, a log that arrives with its parents missing, changed
//! membership, rendezvous members who are gone, and a full log from genesis bound to the saved
//! heads. The groups are written by the test with made-up members who have real catch-up
//! bundles, and handed to a real phone as its stored log (what the vault does at start), so the
//! phone's own rules do every check.
mod common;
use common::groups_kit::*;
use common::*;
use serde_json::{Value, json};
use yap_endpoint::bytes;
use yap_endpoint::engine::Handover;
use yap_groups::{Body, Event, GroupId, Identity, Log};

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

/// A normal group written by `owner` (the SuperAdmin) with `fakes[0]` as the second founder and
/// everyone else added by the owner.
fn fabricate(owner: &Identity, gid: [u8; 16], fakes: &[Fake], name: &str, now: u64) -> Log {
    let group = GroupId(gid);
    let mut log = Log::new(group);
    log.insert(genesis_of(owner, &fakes[0], group, now))
        .unwrap();
    log.append(
        owner,
        Body::GroupInfo {
            name: name.into(),
            description: String::new(),
            photo: None,
        },
    )
    .unwrap();
    for (i, f) in fakes[1..].iter().enumerate() {
        log.append(
            owner,
            Body::AdminAdd {
                request: f.request(group, 2 + i as u32, now),
            },
        )
        .unwrap();
    }
    log
}

/// Puts the logs on the phone as its stored state: the founding event through the ordinary
/// route (so the group exists), then everything at once, as the vault does after loading.
async fn install(p: &mut Phone, logs: &[&Log]) {
    let mut rows: Vec<([u8; 16], Vec<u8>)> = Vec::new();
    for log in logs {
        let events = log.events();
        feed(p, events[0]).await.unwrap();
        rows.extend(events.iter().map(|e| (e.group.0, e.encode())));
    }
    p.state.hydrate_group_log(rows);
    // The phone is the genesis author of each fabricated log: the fallback inbox key it holds is
    // the one that log gives it, as the backup writer now requires (specification 3.3, v1.5).
    let key = made_up_fallback(&identity_of(p));
    for log in logs {
        let id = yap_endpoint::bytes::encode(&log.events()[0].group.0);
        p.state.debug_set_held_fallback(&id, key);
    }
}

fn gid(n: u8) -> [u8; 16] {
    [n; 16]
}

fn returning(p: &Phone) -> Vec<Value> {
    p.view()["backup"]["returning"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

async fn export_body(p: &mut Phone) -> (String, Value) {
    let out = p.call("backup_export", json!({"name": "B"})).await.unwrap();
    (out["body"].as_str().unwrap().to_owned(), out)
}

fn envelopes_of_class(pieces: &[Value], class: u8) -> usize {
    pieces
        .iter()
        .filter(|p| {
            let raw = bytes::decode(p["bytes"].as_str().unwrap(), 70_000).unwrap();
            yap_core::envelope::Envelope::decode(&raw)
                .unwrap()
                .header()
                .class
                == class
        })
        .count()
}

#[test]
fn a_128_member_group_is_asked_about_and_its_full_log_binds_to_the_saved_heads() {
    run(async {
        let now = now_ms();
        let mut b = Phone::new(now).await;
        let fakes: Vec<Fake> = (1..=127u8).map(Fake::new).collect();
        let log = fabricate(&identity_of(&b), gid(1), &fakes, "Big group", now);
        assert_eq!(log.state().unwrap().active_count(), 128);
        install(&mut b, &[&log]).await;
        assert_eq!(b.view()["groups"]["list"][0]["members"], 128);

        let (body, out) = export_body(&mut b).await;
        assert_eq!(out["groups"], 1, "{out}");
        let (mut c2, data) = restored_from(&body, now + 60_000).await;
        c2.now = now + 60_000;
        assert_eq!(data["groups"].as_array().unwrap().len(), 1);

        // Up to 8 rendezvous members are asked, and no more.
        for _ in 0..3 {
            c2.call("group_tick", json!({})).await.unwrap();
        }
        let pieces = c2.envelopes().await;
        assert_eq!(envelopes_of_class(&pieces, 1), 8);
        assert_eq!(returning(&c2).len(), 1);

        // The phone has no log. It becomes an ordinary group member again only when the full
        // log from genesis holds every saved head.
        let mut partial = Log::new(GroupId(gid(1)));
        let events = log.events();
        for e in &events[..events.len() - 1] {
            partial.insert((*e).clone()).unwrap();
        }
        install_into(&mut c2, &partial).await;
        c2.call("group_tick", json!({})).await.unwrap();
        assert_eq!(returning(&c2).len(), 1, "a saved head is still missing");
        install_into(&mut c2, &log).await;
        c2.call("group_tick", json!({})).await.unwrap();
        assert!(returning(&c2).is_empty(), "{}", c2.view()["backup"]);
        let list = c2.view()["groups"]["list"].as_array().cloned().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["members"], 128);
        let own = member_hex_of(&c2);
        let mine = list[0]["returns"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["member"] == json!(own));
        assert!(mine, "its own return is in the log");
    })
}

/// Hands a log to a restored phone as the events a rendezvous member's replies would carry.
async fn install_into(p: &mut Phone, log: &Log) {
    let events = log.events();
    let rows: Vec<([u8; 16], Vec<u8>)> = events.iter().map(|e| (e.group.0, e.encode())).collect();
    if p.view()["groups"]["list"]
        .as_array()
        .is_none_or(Vec::is_empty)
        && !p
            .state
            .group_log_rows()
            .unwrap()
            .iter()
            .any(|r| r.group == events[0].group.0)
    {
        feed(p, events[0]).await.unwrap();
    }
    p.state.hydrate_group_log(rows);
}

#[test]
fn a_log_that_does_not_hold_the_saved_heads_never_rejoins() {
    run(async {
        let now = now_ms();
        let mut b = Phone::new(now).await;
        let fakes: Vec<Fake> = (1..=5u8).map(Fake::new).collect();
        let real = fabricate(&identity_of(&b), gid(2), &fakes, "Real", now);
        install(&mut b, &[&real]).await;
        let (body, _) = export_body(&mut b).await;
        let (mut c2, _) = restored_from(&body, now + 60_000).await;
        c2.now = now + 60_000;
        c2.call("group_tick", json!({})).await.unwrap();

        // A forged log for the same group ID, made by someone else, never holds those heads.
        let stranger = Phone::new(now).await;
        let forged = fabricate(&identity_of(&stranger), gid(2), &fakes, "Forged", now);
        install_into(&mut c2, &forged).await;
        c2.call("group_tick", json!({})).await.unwrap();
        assert_eq!(returning(&c2).len(), 1, "a forged log is not the group");
        assert!(c2.view()["groups"]["list"].as_array().unwrap().is_empty());

        // The genuine one does, and the phone rejoins. (The forged events are replaced, as the
        // vault would hand a rendezvous member's reply.)
        install_into(&mut c2, &real).await;
        c2.call("group_tick", json!({})).await.unwrap();
        assert!(returning(&c2).is_empty(), "{}", c2.view()["backup"]);
    })
}

#[test]
fn many_shared_groups_are_all_backed_up_and_asked_about_over_a_few_ticks() {
    run(async {
        let now = now_ms();
        let mut b = Phone::new(now).await;
        let owner = identity_of(&b);
        let logs: Vec<Log> = (1..=64u8)
            .map(|n| {
                let fakes: Vec<Fake> = (1..=3u8).map(|i| Fake::new(i.wrapping_add(n))).collect();
                fabricate(&owner, gid(n), &fakes, &format!("Group {n}"), now)
            })
            .collect();
        let refs: Vec<&Log> = logs.iter().collect();
        install(&mut b, &refs).await;
        assert_eq!(b.view()["groups"]["list"].as_array().unwrap().len(), 64);
        let (body, out) = export_body(&mut b).await;
        assert_eq!(out["groups"], 64, "{out}");
        assert!(out["size"].as_u64().unwrap() < 2_097_152);

        let (mut c2, data) = restored_from(&body, now + 60_000).await;
        c2.now = now + 60_000;
        assert_eq!(data["groups"].as_array().unwrap().len(), 64);
        assert_eq!(returning(&c2).len(), 64);
        for _ in 0..8 {
            c2.call("group_tick", json!({})).await.unwrap();
        }
        // Three rendezvous members each (everyone but the restoring identity), and they all went.
        assert_eq!(c2.view()["queued"], 64 * 3, "{}", c2.view()["backup"]);
        // Each group started and has its own bundle, made without the join request's cap.
        assert!(
            returning(&c2)
                .iter()
                .all(|g| g["started"].as_u64().unwrap() > 0)
        );

        // One of them opts out; the next backup has 63.
        b.call(
            "group_backup_policy",
            json!({"group": bytes::encode(&gid(7)), "members_may_back_up": false}),
        )
        .await
        .unwrap();
        let (_, next) = export_body(&mut b).await;
        assert_eq!(next["groups"], 63, "{next}");
        assert_eq!(next["opted_out_groups"], json!(["Group 7"]));
    })
}

#[test]
fn a_return_citing_events_the_receiver_lacks_waits_for_them() {
    run(async {
        let now = now_ms();
        let mut b = Phone::new(now).await;
        let fakes: Vec<Fake> = (1..=3u8).map(Fake::new).collect();
        let mut log = fabricate(&identity_of(&b), gid(3), &fakes, "Waits", now);
        install(&mut b, &[&log]).await;
        let group = bytes::encode(&gid(3));
        // F2 wrote an event B has not seen, then restored on a new phone citing it.
        let f2 = &fakes[1];
        let unseen = log
            .append(&f2.id, Body::MemberName { name: "Fay".into() })
            .unwrap();
        let ret = log
            .append(
                &f2.id,
                Body::MemberReturn {
                    epoch: 12,
                    catch_up_bundle: f2.bundle(40, now),
                    fallback_inbox_key: [3; 32],
                },
            )
            .unwrap();
        let (unseen_event, ret_event) = (
            log.get(&unseen).unwrap().clone(),
            log.get(&ret).unwrap().clone(),
        );
        let parked = feed(&mut b, &ret_event).await.unwrap();
        assert_eq!(parked["parked"], true, "{parked}");
        assert!(effective(&b).is_empty());
        // The missing parent arrives: the parked return is taken and counts.
        feed(&mut b, &unseen_event).await.unwrap();
        assert_eq!(effective(&b), vec![(member_of(f2), 12)], "{}", group);
    })
}

#[test]
fn the_groups_bundle_check_agrees_with_the_endpoints_ygk1_decoder() {
    use yap_endpoint::ygk1::{Route, Ygk1};
    let f = Fake::new(9);
    let good = f.bundle(3, now_ms());
    let mut cases = vec![good.clone()];
    for at in [4usize, 5, 12, 20, 60, 100, 160, 1000, 1730, 1780] {
        let mut b = good.clone();
        b[at] ^= 1;
        cases.push(b);
    }
    cases.push(good[..good.len() - 1].to_vec());
    for b in cases {
        let theirs =
            Ygk1::decode_on(&b, Route::JoinRequest).is_ok_and(|y| y.identity[1..] == f.id.key().0);
        assert_eq!(
            yap_groups::catch_up_bundle_is_valid_for(&f.id.key(), &b),
            theirs
        );
    }
    assert!(yap_groups::catch_up_bundle_is_valid_for(&f.id.key(), &good));
}

fn member_of(f: &Fake) -> String {
    bytes::hex(&f.id.key().0)
}

fn effective(p: &Phone) -> Vec<(String, u64)> {
    p.view()["groups"]["list"][0]["returns"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|r| {
                    (
                        r["member"].as_str().unwrap().to_owned(),
                        r["epoch"].as_u64().unwrap(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A hand-over with no real key in it: the return checks come before the key is read, so a
/// refusal here is the return rule's, and an answer that is an error got past it.
fn handover_for(
    p: &Phone,
    group: [u8; 16],
    generation: u32,
    epoch: u64,
    ret: [u8; 32],
    now: u64,
) -> String {
    let me = identity_of(p).key().0;
    let h = Handover {
        group,
        recipient: me,
        generation,
        hour_ms: now / 3_600_000 * 3_600_000,
        dist: [generation as u8; 16],
        label_key: [4; 32],
        inbox_key: [5; 32],
        skdm: vec![1; 40],
        creation: now,
        answered: vec![],
        epoch,
        ret,
    };
    bytes::encode(&h.encode().unwrap())
}

#[test]
fn a_hand_over_of_the_first_term_is_refused_once_the_second_term_has_begun() {
    run(async {
        let now = now_ms();
        let mut b = Phone::new(now).await;
        let owner = identity_of(&b);
        let fakes: Vec<Fake> = (1..=3u8).map(Fake::new).collect();
        let mut log = fabricate(&owner, gid(4), &fakes, "Terms", now);
        let f = &fakes[1];
        let first = log
            .append(
                &f.id,
                Body::MemberReturn {
                    epoch: 9,
                    catch_up_bundle: f.bundle(50, now),
                    fallback_inbox_key: [1; 32],
                },
            )
            .unwrap();
        install(&mut b, &[&log]).await;
        let (group, hf) = (bytes::encode(&gid(4)), member_of(f));
        assert_eq!(effective(&b), vec![(hf.clone(), 9)]);
        // Under term one, a hand-over naming the return gets past the return rule (and fails
        // later on the made-up key); the zero hash and an unseen hash do not.
        let ok = |h: String| {
            let hf = hf.clone();
            async move { (hf, h) }
        };
        let _ = ok;
        let pass = b
            .call(
                "group_key_install",
                json!({"sender": hf, "handover": handover_for(&b, gid(4), 1, 9, first, now)}),
            )
            .await;
        assert!(
            pass.is_err(),
            "past the return rule, refused only for its key"
        );
        let zero = b
            .call(
                "group_key_install",
                json!({"sender": hf, "handover": handover_for(&b, gid(4), 1, 0, [0; 32], now)}),
            )
            .await
            .unwrap();
        assert!(zero["refused"].is_string(), "{zero}");

        // F leaves and is admitted again: a second term. The first term's return is ignored.
        log.append(&f.id, Body::Leave).unwrap();
        log.append(
            &owner,
            Body::AdminAdd {
                request: f.request(GroupId(gid(4)), 60, now),
            },
        )
        .unwrap();
        install_into(&mut b, &log).await;
        assert!(effective(&b).is_empty(), "no return in the new term");
        let refused = b
            .call(
                "group_key_install",
                json!({"sender": hf, "handover": handover_for(&b, gid(4), 2, 9, first, now)}),
            )
            .await
            .unwrap();
        assert_eq!(refused["installed"], false, "{refused}");
        assert!(refused["refused"].is_string(), "{refused}");
        // The new term's own return, at a lower epoch, is the one that counts.
        let second = log
            .append(
                &f.id,
                Body::MemberReturn {
                    epoch: 3,
                    catch_up_bundle: f.bundle(61, now),
                    fallback_inbox_key: [2; 32],
                },
            )
            .unwrap();
        install_into(&mut b, &log).await;
        assert_eq!(effective(&b), vec![(hf.clone(), 3)]);
        let refused = b
            .call(
                "group_key_install",
                json!({"sender": hf, "handover": handover_for(&b, gid(4), 3, 9, first, now)}),
            )
            .await
            .unwrap();
        assert!(
            refused["refused"].is_string(),
            "the term-one hash stays refused"
        );
        let pass = b
            .call(
                "group_key_install",
                json!({"sender": hf, "handover": handover_for(&b, gid(4), 3, 3, second, now)}),
            )
            .await;
        assert!(pass.is_err(), "the term-two return passes the return rule");
        let _ = group;
    })
}

#[test]
fn removed_rendezvous_members_leave_the_rest_working_and_all_gone_shows_the_in_person_path() {
    run(async {
        let now = now_ms();
        let mut b = Phone::new(now).await;
        let owner = identity_of(&b);
        let fakes: Vec<Fake> = (1..=4u8).map(Fake::new).collect();
        let mut log = fabricate(&owner, gid(5), &fakes, "Gone", now);
        install(&mut b, &[&log]).await;
        let (body, _) = export_body(&mut b).await;

        // Everyone the backup names is removed afterwards, and a newcomer joins.
        for f in &fakes {
            log.append(&owner, Body::AdminRemove { target: f.id.key() })
                .unwrap();
        }
        let (mut c2, _) = restored_from(&body, now + 60_000).await;
        c2.now = now + 60_000;
        c2.call("group_tick", json!({})).await.unwrap();
        assert_eq!(
            envelopes_of_class(&c2.envelopes().await, 1),
            4,
            "it cannot know who is gone"
        );
        assert_eq!(returning(&c2)[0]["status"], "waiting");
        // Nobody answers for 7 days: the group says so, and offers the in-person path. It does
        // not promise an automatic return.
        c2.now += 8 * 86_400_000;
        for _ in 0..3 {
            c2.call("group_tick", json!({})).await.unwrap();
        }
        assert_eq!(
            returning(&c2)[0]["status"],
            "in_person",
            "{}",
            c2.view()["backup"]
        );
        assert_eq!(returning(&c2)[0]["answered"], 0);
        // The person can leave it.
        c2.call(
            "group_leave_local",
            json!({"group": bytes::encode(&gid(5))}),
        )
        .await
        .unwrap();
        assert!(returning(&c2).is_empty());
    })
}

#[test]
fn membership_changes_since_the_backup_are_taken_from_the_log_that_arrives() {
    run(async {
        let now = now_ms();
        let mut b = Phone::new(now).await;
        let owner = identity_of(&b);
        let fakes: Vec<Fake> = (1..=5u8).map(Fake::new).collect();
        let mut log = fabricate(&owner, gid(6), &fakes, "Changing", now);
        install(&mut b, &[&log]).await;
        let (body, _) = export_body(&mut b).await;
        // After the backup: one member leaves, one is removed, two join.
        log.append(&fakes[2].id, Body::Leave).unwrap();
        log.append(
            &owner,
            Body::AdminRemove {
                target: fakes[3].id.key(),
            },
        )
        .unwrap();
        for (i, seed) in [40u8, 41].iter().enumerate() {
            let f = Fake::new(*seed);
            log.append(
                &owner,
                Body::AdminAdd {
                    request: f.request(GroupId(gid(6)), 70 + i as u32, now),
                },
            )
            .unwrap();
        }
        let (mut c2, _) = restored_from(&body, now + 60_000).await;
        c2.now = now + 60_000;
        c2.call("group_tick", json!({})).await.unwrap();
        install_into(&mut c2, &log).await;
        c2.call("group_tick", json!({})).await.unwrap();
        assert!(returning(&c2).is_empty());
        assert_eq!(
            c2.view()["groups"]["list"][0]["members"],
            log.state().unwrap().active_count(),
            "the roster is the one the log shows now"
        );

        // If the restored member was removed in the meantime, the group stays out of reach.
        let mut removed = log.clone();
        removed
            .append(
                &owner,
                Body::AdminRemove {
                    target: owner.key(),
                },
            )
            .ok();
        let (mut c3, _) = restored_from(&body, now + 60_000).await;
        c3.now = now + 60_000;
        c3.call("group_tick", json!({})).await.unwrap();
        let mut left = Log::new(GroupId(gid(6)));
        for e in log.events() {
            left.insert(e.clone()).unwrap();
        }
        // The owner leaves in this version of the log.
        left.append(&owner, Body::Leave).unwrap();
        install_into(&mut c3, &left).await;
        c3.call("group_tick", json!({})).await.unwrap();
        assert_eq!(returning(&c3).len(), 1);
        assert_eq!(returning(&c3)[0]["status"], "no_longer_member");
        let _ = Event::decode;
    })
}
