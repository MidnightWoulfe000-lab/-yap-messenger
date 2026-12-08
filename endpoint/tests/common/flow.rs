//! Helpers shared by the group return tests: three real phones in one group, a restored phone, and
//! delivery by envelopes only.
#![allow(dead_code)]
use super::groups_kit::*;
use super::*;
use serde_json::json;
use yap_endpoint::bytes;
use yap_groups::{Body, Event};

pub fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

/// `inviter` shows the group code, `joiner` scans it and asks to join; the sponsor's job runs.
pub async fn join(inviter: &mut Phone, joiner: &mut Phone, group: &str, link: u32) {
    join_in_order(inviter, joiner, group, link, false).await
}

/// As `join`, with either phone scanning the other's code first.
pub async fn join_in_order(
    inviter: &mut Phone,
    joiner: &mut Phone,
    group: &str,
    link: u32,
    joiner_scans_first: bool,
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
    if !joiner_scans_first {
        inviter
            .call("scan", json!({"qr": qb, "name": "Joiner"}))
            .await
            .unwrap();
    }
    joiner
        .call(
            "scan",
            json!({"qr": qa, "name": "Inviter", "join_group": true}),
        )
        .await
        .unwrap();
    if joiner_scans_first {
        inviter
            .call("scan", json!({"qr": qb, "name": "Joiner"}))
            .await
            .unwrap();
    }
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
    for p in [&mut *inviter, &mut *joiner] {
        p.call("link_lost", json!({"link": link})).await.unwrap();
    }
}

/// Delivers every envelope `from` holds to `to`. Anything `to` refuses is simply not taken.
pub async fn carry(from: &mut Phone, to: &mut Phone) -> usize {
    let mut taken = 0;
    for p in from.envelopes().await {
        if to
            .call("receive", json!({"bytes": p["bytes"]}))
            .await
            .is_ok()
        {
            taken += 1;
        }
    }
    taken
}

/// Every phone does its housekeeping and every pair swaps what they have, a few times.
pub async fn settle(phones: &mut [&mut Phone]) {
    for _ in 0..6 {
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

/// One round: every phone does its housekeeping, then every ordered pair swaps the envelopes it
/// holds. Nothing else passes between the phones.
pub async fn round(phones: &mut [&mut Phone]) {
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

/// C2 rejoins with **nothing handed between the phones except the envelopes they emit**: each
/// round every phone does its housekeeping and every ordered pair swaps what it holds. It stops
/// the moment C2 is no longer `returning`, and returns C2's own `MemberReturn` read from its log.
pub async fn rejoin_by_envelopes(c2: &mut Phone, others: &mut [&mut Phone], group: &str) -> Event {
    for _ in 0..24 {
        let mut all: Vec<&mut Phone> = vec![&mut *c2];
        for o in others.iter_mut() {
            all.push(&mut **o);
        }
        round(&mut all).await;
        if c2.view()["backup"]["returning"]
            .as_array()
            .unwrap()
            .is_empty()
        {
            return own_return_of(c2, group);
        }
    }
    let tail = |p: &Phone| {
        let mut t: Vec<&String> = p
            .traces
            .iter()
            .filter(|l| {
                !l.contains("piece received")
                    && !l.contains("no matching piece label")
                    && !l.contains("old counter")
                    && !l.contains("decryption failed")
            })
            .rev()
            .take(30)
            .collect();
        t.reverse();
        t.into_iter().cloned().collect::<Vec<_>>().join("\n  ")
    };
    panic!(
        "the restored phone did not rejoin by envelopes: {}\nrestored phone:\n  {}\nothers:\n  {}",
        c2.view()["backup"],
        tail(c2),
        others
            .iter()
            .map(|o| tail(o))
            .collect::<Vec<_>>()
            .join("\n--\n  ")
    );
}

/// The `MemberReturn` this phone authored, read from its own log.
pub fn own_return_of(p: &Phone, group: &str) -> Event {
    let hc = member_hex_of(p);
    log_events(p, group)
        .into_iter()
        .filter(|e| bytes::hex(&e.author.0) == hc && matches!(e.body, Body::MemberReturn { .. }))
        .next_back()
        .expect("the phone's own return is in its log")
}

pub fn texts(p: &Phone, group: &str) -> Vec<String> {
    p.view()["groups"]["chats"][group]
        .as_array()
        .map(|c| {
            c.iter()
                .map(|m| m["text"].as_str().unwrap_or("").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

pub fn proposal_for(p: &Phone, candidate: &str) -> String {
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

/// A, B and C in one normal group (A made it and is the SuperAdmin; B is the second founder; C
/// was admitted by A with B's approval). All three hold each other's keys.
pub async fn trio() -> (Phone, Phone, Phone, String) {
    let now = now_ms();
    let (mut a, mut b, mut c) = (
        Phone::new(now).await,
        Phone::new(now).await,
        Phone::new(now).await,
    );
    let made = a
        .call("group_create", json!({"minutes": 1, "name": "Walkers"}))
        .await
        .unwrap();
    let group = made["group"].as_str().unwrap().to_owned();
    join(&mut a, &mut b, &group, 1).await;
    settle(&mut [&mut a, &mut b]).await;
    join(&mut a, &mut c, &group, 2).await;
    let hc = member_hex_of(&c);
    settle(&mut [&mut a, &mut b, &mut c]).await;
    let proposal = proposal_for(&b, &hc);
    b.call(
        "group_approve",
        json!({"group": group, "proposal": proposal, "age_ms": 1_000}),
    )
    .await
    .unwrap();
    settle(&mut [&mut a, &mut b, &mut c]).await;
    a.call(
        "group_admit",
        json!({"group": group, "proposal": proposal, "age_ms": 60_000}),
    )
    .await
    .unwrap();
    settle(&mut [&mut a, &mut b, &mut c]).await;
    assert_eq!(a.view()["groups"]["list"][0]["members"], 3);
    assert_eq!(c.view()["groups"]["list"][0]["members"], 3);
    (a, b, c, group)
}

/// C's backup, restored on a fresh phone one hour later.
pub async fn restore_c(c: &mut Phone) -> (Phone, String) {
    let exported = c.call("backup_export", json!({"name": "C"})).await.unwrap();
    assert_eq!(
        exported["groups"], 1,
        "the group is in the backup: {exported}"
    );
    let body = exported["body"].as_str().unwrap().to_owned();
    let (mut c2, _) = restored_from(&body, c.now + 3_600_000).await;
    c2.now = c.now + 3_600_000;
    (c2, body)
}

/// A new sending-key hand-over for `to` (member key, hex), as the phone would make one.
pub async fn handover_to(p: &mut Phone, group: &str, to: &str) -> String {
    p.call(
        "group_key_new",
        json!({"group": group, "recipient": to, "rotate": true}),
    )
    .await
    .unwrap()["handover"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The generation of this phone's own current sending key, as a hand-over to `to` names it.
pub async fn own_generation(p: &mut Phone, to: &str, group: &str) -> u64 {
    p.call(
        "group_key_new",
        json!({"group": group, "recipient": to, "rotate": false}),
    )
    .await
    .unwrap()["generation"]
        .as_u64()
        .unwrap()
}

pub fn effective_returns(p: &Phone) -> Vec<(String, u64)> {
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
