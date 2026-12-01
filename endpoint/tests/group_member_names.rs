//! Member names (group mechanics 2b): each member announces their own name in the group, the
//! group shows "You", a paired friend's name, the announced name, or "Member N" in that order,
//! never a key, with roles, and the same names in the chat and the change lines. Helpers are
//! copied from `group_end_to_end.rs`.
#![allow(dead_code)]
mod common;
use common::*;
use serde_json::{Value, json};
use yap_endpoint::bytes;
use yap_groups::{Body, Event};

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

fn member_hex(p: &Phone) -> String {
    let id = yap_groups::Identity::from_key_pair(p.state.crypto.identity.pair().unwrap());
    bytes::hex(&id.key().0)
}

/// `inviter` shows the group code, `joiner` scans it and asks to join; the sponsor's job runs.
async fn join(inviter: &mut Phone, joiner: &mut Phone, group: &str, link: u32) {
    inviter.call("offer", json!({})).await.unwrap();
    joiner.call("offer", json!({})).await.unwrap();
    inviter
        .call("group_invite", json!({"group": group}))
        .await
        .unwrap();
    let (qa, qb) = (
        inviter.view()["offer"]["qr"].clone(),
        joiner.view()["offer"]["qr"].clone(),
    );
    inviter
        .call("scan", json!({"qr": qb, "name": "Joiner"}))
        .await
        .unwrap();
    joiner
        .call(
            "scan",
            json!({"qr": qa, "name": "Inviter", "join_group": true}),
        )
        .await
        .unwrap();
    pump_link(inviter, joiner, link).await;
    let attempt = joiner.view()["groups"]["joins"][0]["attempt"].clone();
    let out = joiner
        .call("group_join_send", json!({"attempt": attempt}))
        .await
        .unwrap();
    for f in out["frames"].as_array().unwrap() {
        inviter
            .call(
                "link_frame",
                json!({"link":link,"kind":f["kind"],"bytes":f["bytes"]}),
            )
            .await
            .unwrap();
    }
    // The link is done: the host closes it on both phones.
    for p in [&mut *inviter, &mut *joiner] {
        p.call("link_lost", json!({"link": link})).await.unwrap();
    }
}

async fn carry(from: &mut Phone, to: &mut Phone) {
    for p in from.envelopes().await {
        let _ = to.call("receive", json!({"bytes": p["bytes"]})).await;
    }
}

/// Every phone does its housekeeping and every pair swaps what they have, a few times.
async fn settle(phones: &mut [&mut Phone]) {
    for _ in 0..5 {
        for p in phones.iter_mut() {
            p.call("group_tick", json!({})).await.unwrap();
        }
        let n = phones.len();
        for i in 0..n {
            for j in 0..n {
                if i != j {
                    let (a, b) = if i < j {
                        let (l, r) = phones.split_at_mut(j);
                        (&mut *l[i], &mut *r[0])
                    } else {
                        let (l, r) = phones.split_at_mut(i);
                        (&mut *r[0], &mut *l[j])
                    };
                    carry(a, b).await;
                }
            }
        }
    }
}

fn group_of(p: &Phone) -> Option<Value> {
    p.view()["groups"]["list"].as_array()?.first().cloned()
}

fn texts(p: &Phone, group: &str) -> Vec<String> {
    p.view()["groups"]["chats"][group]
        .as_array()
        .map(|c| {
            c.iter()
                .map(|m| m["text"].as_str().unwrap_or("").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The hash of the newest `Propose` for `candidate` in this phone's log (the deepest one).
fn proposal_for(p: &Phone, candidate: &str) -> String {
    p.state
        .group_log_rows()
        .unwrap()
        .iter()
        .filter_map(|r| Some((r.depth, Event::decode(&r.event).ok()?)))
        .filter(|(_, e)| {
            matches!(&e.body, Body::Propose { request } if bytes::hex(&request.candidate.0) == candidate)
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, e)| bytes::hex(&e.hash()))
        .expect("a proposal for the candidate is in the log")
}

fn revocation_of(p: &Phone, target: &str) -> String {
    p.state
        .group_log_rows()
        .unwrap()
        .iter()
        .filter_map(|r| Event::decode(&r.event).ok())
        .filter_map(|e| match &e.body {
            Body::ProposeRevoke { target: t, .. } if bytes::hex(&t.0) == target => {
                Some(bytes::hex(&e.hash()))
            }
            _ => None,
        })
        .next_back()
        .expect("a removal proposal is in the log")
}

async fn admit(
    sponsor: &mut Phone,
    approver: &mut Phone,
    others: &mut [&mut Phone],
    candidate: &str,
    group: &str,
) {
    let mut all: Vec<&mut Phone> = vec![&mut *sponsor, &mut *approver];
    all.append(&mut others.iter_mut().map(|p| &mut **p).collect());
    settle(&mut all).await;
    let proposal = proposal_for(approver, candidate);
    let open = approver.view()["groups"]["list"][0]["requests"].clone();
    assert_eq!(
        open.as_array().unwrap().len(),
        1,
        "one open request: {open}"
    );
    assert_eq!(open[0]["candidate"], candidate);
    assert_eq!(open[0]["approved_by_me"], false);
    approver
        .call(
            "group_approve",
            json!({"group": group, "proposal": proposal, "age_ms": 1_000}),
        )
        .await
        .unwrap();
    let mut all: Vec<&mut Phone> = vec![&mut *sponsor, &mut *approver];
    all.append(&mut others.iter_mut().map(|p| &mut **p).collect());
    settle(&mut all).await;
    sponsor
        .call(
            "group_admit",
            json!({"group": group, "proposal": proposal, "age_ms": 60_000}),
        )
        .await
        .unwrap();
}

async fn made(a: &mut Phone, b: &mut Phone) -> String {
    let made = a
        .call("group_create", json!({"minutes": 1, "name": "Walkers"}))
        .await
        .unwrap();
    let group = made["group"].as_str().unwrap().to_owned();
    join(a, b, &group, 1).await;
    settle(&mut [&mut *a, &mut *b]).await;
    group
}

async fn call_name(p: &mut Phone, name: &str) {
    p.call("pair_tick", json!({"links": [], "my_name": name}))
        .await
        .unwrap();
}

fn people(p: &Phone) -> Vec<(String, String)> {
    p.view()["groups"]["list"][0]["people"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["name"].as_str().unwrap().to_owned(),
                m["role"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn looks_like_a_key(text: &str) -> bool {
    let run = text
        .split(|c: char| !c.is_ascii_hexdigit())
        .map(str::len)
        .max()
        .unwrap_or(0);
    run >= 8 && text.chars().all(|c| c.is_ascii_hexdigit())
}

#[test]
fn founders_see_each_others_names_and_roles() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        let _ = made(&mut a, &mut b).await;
        call_name(&mut a, "Alex").await;
        call_name(&mut b, "Bo").await;
        settle(&mut [&mut a, &mut b]).await;
        assert_eq!(
            people(&a),
            vec![
                ("You".to_owned(), "superadmin".to_owned()),
                ("Bo".to_owned(), "member".to_owned())
            ]
        );
        assert_eq!(
            people(&b),
            vec![
                ("You".to_owned(), "member".to_owned()),
                ("Alex".to_owned(), "superadmin".to_owned())
            ]
        );
    });
}

#[test]
fn a_third_member_admitted_by_someone_else_is_named_to_everyone() {
    run(async {
        let now = now_ms();
        let (mut a, mut b, mut c) = (
            Phone::new(now).await,
            Phone::new(now).await,
            Phone::new(now).await,
        );
        let hc = member_hex(&c);
        let group = made(&mut a, &mut b).await;
        join(&mut a, &mut c, &group, 2).await;
        admit(&mut a, &mut b, &mut [&mut c], &hc, &group).await;
        for (p, n) in [(&mut a, "Alex"), (&mut b, "Bo"), (&mut c, "Cat")] {
            call_name(p, n).await;
        }
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let names = |p: &Phone| {
            let mut v: Vec<String> = people(p).into_iter().map(|(n, _)| n).collect();
            v.sort();
            v
        };
        assert_eq!(names(&a), ["Bo", "Cat", "You"]);
        assert_eq!(names(&b), ["Alex", "Cat", "You"]);
        assert_eq!(
            names(&c),
            ["Alex", "Bo", "You"],
            "the newcomer sees everyone's name"
        );
        // The chat and the change lines use the same names.
        a.call("group_send", json!({"group": group, "text": "hi"}))
            .await
            .unwrap();
        a.call(
            "group_info_set",
            json!({"group": group, "name": "Walkers Club"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let chat = |p: &Phone| p.view()["groups"]["chats"][group.as_str()][0].clone();
        assert_eq!(chat(&c)["sender_name"], "Alex");
        assert_eq!(chat(&a)["sender_name"], "You");
        let line =
            |p: &Phone| p.view()["groups"]["list"][0]["info"]["changes"][0]["author_name"].clone();
        assert_eq!(line(&b), "Alex");
        assert_eq!(line(&a), "You");
    });
}

#[test]
fn a_rename_reaches_the_others() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        let _ = made(&mut a, &mut b).await;
        call_name(&mut a, "Alex").await;
        settle(&mut [&mut a, &mut b]).await;
        assert!(people(&b).iter().any(|(n, _)| n == "Alex"));
        call_name(&mut a, "Alexandra").await;
        settle(&mut [&mut a, &mut b]).await;
        assert!(people(&b).iter().any(|(n, _)| n == "Alexandra"));
        assert!(!people(&b).iter().any(|(n, _)| n == "Alex"));
    });
}

/// A group made from a founding event fed to the phone, with `other` as second founder.
async fn feed_genesis(p: &mut Phone, other: &yap_groups::Identity, other_is_second: bool) {
    let me = yap_groups::Identity::from_key_pair(p.state.crypto.identity.pair().unwrap());
    let group = yap_groups::GroupId([5; 16]);
    let req = |who: &yap_groups::Identity| {
        let k = who.key().0;
        yap_groups::JoinRequest::sign(who, group, vec![k[0]; yap_groups::BUNDLE_LEN], [k[1]; 32])
            .unwrap()
    };
    let k = me.key().0;
    let _ = other_is_second;
    let genesis = Event::create(
        &me,
        group,
        vec![],
        Body::Genesis {
            settings: yap_groups::Settings::new(1, true, true, true, false).unwrap(),
            second: req(other),
            author_bundle: vec![k[0]; yap_groups::BUNDLE_LEN],
            author_fallback: [k[1]; 32],
            origin: yap_groups::Origin::Ordinary,
        },
    )
    .unwrap();
    p.call(
        "group_event",
        json!({"event": bytes::encode(&genesis.encode())}),
    )
    .await
    .unwrap();
}

#[test]
fn a_member_who_never_gave_a_name_is_a_numbered_member_never_a_key() {
    run(async {
        let mut a = Phone::new(now_ms()).await;
        feed_genesis(&mut a, &yap_groups::Identity::from_seed([7; 32]), true).await;
        let list = people(&a);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].0, "You");
        assert!(list[1].0.starts_with("Member "), "{list:?}");
        assert!(list.iter().all(|(n, _)| !looks_like_a_key(n)));
    });
}

#[test]
fn a_paired_friends_own_name_for_them_is_shown() {
    run(async {
        let (mut a, b) = paired().await;
        let ib = yap_groups::Identity::from_key_pair(b.state.crypto.identity.pair().unwrap());
        feed_genesis(&mut a, &ib, true).await;
        // `paired()` named the other phone "Bob" when a scanned it.
        let list = people(&a);
        assert_eq!(list[1].0, "Bob", "{list:?}");
        assert_eq!(
            a.state.friend_names().get(&ib.key()).map(String::as_str),
            Some("Bob")
        );
    });
}
