//! "Hide my real name in groups" (group mechanics 2c): with the switch on a group gets its own
//! name for this person, the real name is not sent over the pairing link or into the group, the
//! switch off puts the screen name back, and a name can be edited. Helpers are copied from
//! `group_end_to_end.rs`.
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
async fn join(
    inviter: &mut Phone,
    joiner: &mut Phone,
    group: &str,
    link: u32,
    joiner_name: Option<&str>,
) {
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
            json!({"qr": qa, "name": "Inviter", "join_group": true, "group_name": joiner_name}),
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

async fn names_on(p: &mut Phone, hide: bool) {
    p.call("group_names_mode", json!({"hide": hide}))
        .await
        .unwrap();
}

async fn made(a: &mut Phone, b: &mut Phone, a_name: Option<&str>, b_name: Option<&str>) -> String {
    let mut args = json!({"minutes": 1, "name": "Walkers"});
    if let Some(n) = a_name {
        args["my_name"] = json!(n);
    }
    let made = a.call("group_create", args).await.unwrap();
    let group = made["group"].as_str().unwrap().to_owned();
    join(a, b, &group, 1, b_name).await;
    settle(&mut [&mut *a, &mut *b]).await;
    group
}

fn people(p: &Phone) -> Vec<String> {
    p.view()["groups"]["list"][0]["people"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap().to_owned())
        .collect()
}

fn snapshot(p: &Phone) -> String {
    serde_json::to_string(&p.state).unwrap()
}

#[test]
fn the_switch_is_off_by_default_and_the_screen_name_is_used() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        assert_eq!(a.view()["groups"]["hide_names"], false);
        let _ = made(&mut a, &mut b, None, None).await;
        assert!(
            people(&b).contains(&"PhoneA".to_owned()),
            "{:?}",
            people(&b)
        );
        assert!(people(&a).contains(&"PhoneB".to_owned()));
    });
}

#[test]
fn with_the_switch_on_each_group_gets_its_own_name_and_the_real_name_is_never_sent() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        names_on(&mut a, true).await;
        names_on(&mut b, true).await;
        assert_eq!(a.view()["groups"]["hide_names"], true);
        let group = made(&mut a, &mut b, Some("Blue Fox"), Some("Red Owl")).await;
        assert_eq!(people(&b), ["You", "Blue Fox"]);
        assert_eq!(people(&a), ["You", "Red Owl"]);
        assert_eq!(a.view()["groups"]["list"][0]["my_name"], "Blue Fox");
        // The real names (the profile names the link was given) never reached the other phone:
        // not through the pairing link, not in the group.
        assert!(!snapshot(&a).contains("PhoneB"), "A learned B's real name");
        assert!(!snapshot(&b).contains("PhoneA"), "B learned A's real name");
        let _ = group;
    });
}

#[test]
fn a_name_can_be_edited_and_must_be_a_valid_name() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        names_on(&mut a, true).await;
        let group = made(&mut a, &mut b, Some("Blue Fox"), None).await;
        a.call(
            "group_name_set",
            json!({"group": group, "name": "Green Cat"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b]).await;
        assert!(
            people(&b).contains(&"Green Cat".to_owned()),
            "{:?}",
            people(&b)
        );
        assert!(!people(&b).contains(&"Blue Fox".to_owned()));
        for bad in ["", "   ", &"x".repeat(65)] {
            assert!(
                a.call("group_name_set", json!({"group": group, "name": bad}))
                    .await
                    .is_err()
            );
        }
        assert_eq!(a.view()["groups"]["list"][0]["my_name"], "Green Cat");
    });
}

#[test]
fn hidden_with_no_name_chosen_announces_nothing_and_others_see_a_numbered_member() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        names_on(&mut a, true).await;
        let _ = made(&mut a, &mut b, None, None).await;
        let seen = people(&b);
        assert!(seen.iter().any(|n| n.starts_with("Member ")), "{seen:?}");
        assert!(
            !snapshot(&b).contains("PhoneA"),
            "the real name did not leak"
        );
    });
}

#[test]
fn turning_the_switch_off_puts_the_screen_name_back() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        names_on(&mut a, true).await;
        let _ = made(&mut a, &mut b, Some("Blue Fox"), None).await;
        assert!(people(&b).contains(&"Blue Fox".to_owned()));
        names_on(&mut a, false).await;
        settle(&mut [&mut a, &mut b]).await;
        assert!(
            people(&b).contains(&"PhoneA".to_owned()),
            "{:?}",
            people(&b)
        );
        assert_eq!(
            a.view()["groups"]["list"][0]["my_name"],
            serde_json::Value::Null
        );
    });
}
