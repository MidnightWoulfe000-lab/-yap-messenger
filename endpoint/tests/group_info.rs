//! Group name, description and photo through the engine (group mechanics 2a): a name is required
//! to make a group, the first info is in the log from the start, a joiner gets the current info,
//! members see each change as a line, only those who may edit can, and a picture is kept, limited
//! and dropped when nothing refers to it. Helpers are copied from `group_end_to_end.rs`.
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

async fn made(a: &mut Phone, b: &mut Phone, args: Value) -> String {
    let made = a.call("group_create", args).await.unwrap();
    let group = made["group"].as_str().unwrap().to_owned();
    join(a, b, &group, 1).await;
    settle(&mut [&mut *a, &mut *b]).await;
    group
}

fn info(p: &Phone) -> Value {
    p.view()["groups"]["list"][0]["info"].clone()
}

#[test]
fn a_group_needs_a_name_to_be_made() {
    run(async {
        let mut a = Phone::new(now_ms()).await;
        for bad in [
            json!({"minutes": 1}),
            json!({"minutes": 1, "name": "   "}),
            json!({"minutes": 1, "name": "x".repeat(65)}),
            json!({"minutes": 1, "name": "Ok", "description": "d".repeat(501)}),
            json!({"minutes": 1, "name": "Ok", "photo_hash": bytes::encode(&[1u8; 32]), "photo_size": 262_145}),
        ] {
            assert!(a.call("group_create", bad.clone()).await.is_err(), "{bad}");
        }
        let ok = a
            .call("group_create", json!({"minutes": 1, "name": "Walkers"}))
            .await;
        assert!(ok.is_ok());
    });
}

#[test]
fn the_first_info_is_in_the_log_a_joiner_gets_it_and_changes_show_as_lines() {
    run(async {
        let now = now_ms();
        let (mut a, mut b, mut c) = (
            Phone::new(now).await,
            Phone::new(now).await,
            Phone::new(now).await,
        );
        let (ha, hc) = (member_hex(&a), member_hex(&c));
        let group = made(
            &mut a,
            &mut b,
            json!({"minutes": 1, "name": "Walkers", "description": "Saturday walks"}),
        )
        .await;
        // The founder's phone and the second founder's both show it, with no line for it.
        for p in [&a, &b] {
            let i = info(p);
            assert_eq!(i["name"], "Walkers");
            assert_eq!(i["description"], "Saturday walks");
            assert!(i["changes"].as_array().unwrap().is_empty());
        }
        // A third member joins and gets the current info with the log.
        join(&mut a, &mut c, &group, 2).await;
        admit(&mut a, &mut b, &mut [&mut c], &hc, &group).await;
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert_eq!(info(&c)["name"], "Walkers");
        // The SuperAdmin changes the name: everyone sees it, with one line naming who did it.
        a.call(
            "group_info_set",
            json!({"group": group, "name": "Walkers Club", "description": "Saturday walks"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        for p in [&a, &b, &c] {
            let i = info(p);
            assert_eq!(i["name"], "Walkers Club");
            let lines = i["changes"].as_array().unwrap();
            assert_eq!(lines.len(), 1);
            assert_eq!(lines[0]["author"], ha);
            assert_eq!(lines[0]["name"], "Walkers Club");
            assert!(lines[0]["description"].is_null());
            assert!(
                lines[0]["at"].as_u64().unwrap() > 0,
                "when this phone first saw it"
            );
        }
        assert_eq!(info(&a)["changes"][0]["mine"], true);
        assert_eq!(info(&b)["changes"][0]["mine"], false);
    });
}

#[test]
fn only_those_who_may_edit_can_and_a_refusal_changes_nothing() {
    run(async {
        let now = now_ms();
        let (mut a, mut b, mut stranger) = (
            Phone::new(now).await,
            Phone::new(now).await,
            Phone::new(now).await,
        );
        let group = made(&mut a, &mut b, json!({"minutes": 1, "name": "Walkers"})).await;
        // B is a member but not an admin of a normal group: refused, nothing stored.
        let refused = b
            .call(
                "group_info_set",
                json!({"group": group, "name": "Mine now"}),
            )
            .await
            .unwrap();
        assert_eq!(refused["valid"], false);
        settle(&mut [&mut a, &mut b]).await;
        assert_eq!(info(&a)["name"], "Walkers");
        assert_eq!(info(&b)["name"], "Walkers");
        // A phone that is not in the group cannot edit it at all.
        assert!(
            stranger
                .call("group_info_set", json!({"group": group, "name": "Hijack"}))
                .await
                .is_err()
        );
        // A blank or over-long name is refused before anything is signed.
        for bad in [json!(""), json!("x".repeat(65))] {
            assert!(
                a.call("group_info_set", json!({"group": group, "name": bad}))
                    .await
                    .is_err()
            );
        }
        assert_eq!(info(&a)["name"], "Walkers");
    });
}

#[test]
fn a_picture_is_kept_limited_shown_as_held_and_dropped_when_unused() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        let group = made(&mut a, &mut b, json!({"minutes": 1, "name": "Walkers"})).await;
        let big = bytes::encode(&vec![7u8; 262_145]);
        assert!(
            a.call("group_photo_put", json!({"bytes": big}))
                .await
                .is_err()
        );
        let jpeg = vec![9u8; 5_000];
        let put = a
            .call("group_photo_put", json!({"bytes": bytes::encode(&jpeg)}))
            .await
            .unwrap();
        assert_eq!(put["size"], 5_000);
        a.call(
            "group_info_set",
            json!({"group": group, "name": "Walkers", "photo_hash": put["hash"], "photo_size": put["size"]}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b]).await;
        // The setter has the bytes; the other member has the reference but not the picture yet.
        assert_eq!(info(&a)["photo"]["have"], true);
        assert_eq!(info(&b)["photo"]["have"], false);
        assert_eq!(info(&b)["photo"]["size"], 5_000);
        let got = a
            .call("group_photo_get", json!({"hash": put["hash"]}))
            .await
            .unwrap();
        assert_eq!(
            bytes::decode(got["bytes"].as_str().unwrap(), 300_000).unwrap(),
            jpeg
        );
        // A picture nothing refers to is dropped after an hour; the one in use stays.
        let spare = a
            .call(
                "group_photo_put",
                json!({"bytes": bytes::encode(&[1u8; 10])}),
            )
            .await
            .unwrap();
        a.now += 3_600_000;
        a.call("view", json!({})).await.unwrap();
        let gone = a
            .call("group_photo_get", json!({"hash": spare["hash"]}))
            .await
            .unwrap();
        assert!(gone["bytes"].is_null());
        let kept = a
            .call("group_photo_get", json!({"hash": put["hash"]}))
            .await
            .unwrap();
        assert!(kept["bytes"].is_string());
    });
}
