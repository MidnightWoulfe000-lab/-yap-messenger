//! Adding a friend through a group (encrypted pairing §5): two members who never met become
//! friends through their group's own encrypted connection, and the usual refusals hold.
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

#[allow(dead_code)]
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

#[allow(dead_code)]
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

/// A group of three: A made it, B joined through A, C joined through A. B and C never met.
async fn three() -> (Phone, Phone, Phone, String) {
    let now = now_ms();
    let (mut a, mut b, mut c) = (
        Phone::new(now).await,
        Phone::new(now).await,
        Phone::new(now).await,
    );
    let hc = member_hex(&c);
    let made = a
        .call("group_create", json!({"minutes": 1, "name": "Test group"}))
        .await
        .unwrap();
    let group = made["group"].as_str().unwrap().to_owned();
    join(&mut a, &mut b, &group, 1).await;
    settle(&mut [&mut a, &mut b]).await;
    join(&mut a, &mut c, &group, 2).await;
    admit(&mut a, &mut b, &mut [&mut c], &hc, &group).await;
    settle(&mut [&mut a, &mut b, &mut c]).await;
    assert_eq!(group_of(&c).unwrap()["members"], 3);
    (a, b, c, group)
}

fn requests(p: &Phone) -> Vec<Value> {
    p.view()["groups"]["friend_requests"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn friends(p: &Phone) -> Vec<Value> {
    p.view()["contacts"].as_array().cloned().unwrap_or_default()
}

fn person(p: &Phone, key: &str) -> Value {
    group_of(p).unwrap()["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["key"] == key)
        .cloned()
        .unwrap()
}

async fn advance(phones: &mut [&mut Phone], ms: u64) {
    for p in phones.iter_mut() {
        p.now += ms;
    }
}

#[test]
fn two_members_who_never_met_become_friends_through_the_group() {
    run(async {
        let (mut a, mut b, mut c, group) = three().await;
        let (hb, hc) = (member_hex(&b), member_hex(&c));
        assert_eq!(person(&b, &hc)["friend"], false);

        b.call(
            "friend_request",
            json!({"group": group, "member": hc, "name": "Bella"}),
        )
        .await
        .unwrap();
        assert_eq!(requests(&b)[0]["state"], "requested");
        settle(&mut [&mut a, &mut b, &mut c]).await;

        // C is asked, naming B and the group it came through. A sees nothing.
        let asked = requests(&c);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0]["incoming"], true);
        assert_eq!(asked[0]["state"], "waiting");
        assert_eq!(asked[0]["name"], "Bella");
        assert_eq!(asked[0]["peer"], hb);
        assert_eq!(asked[0]["group"], group);
        assert!(requests(&a).is_empty());
        assert!(friends(&c).is_empty(), "nothing is saved before C says yes");

        let id = asked[0]["id"].clone();
        c.call("friend_accept", json!({"request": id, "name": "Cal"}))
            .await
            .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;

        for (p, name, other) in [(&b, "Cal", &hc), (&c, "Bella", &hb)] {
            let list = friends(p);
            assert_eq!(list.len(), 1, "{list:?}");
            assert_eq!(list[0]["name"], name);
            assert_eq!(list[0]["ready"], true, "{list:?}");
            assert_eq!(
                list[0]["phase"],
                "Added through a group, not checked in person"
            );
            assert_eq!(list[0]["through"], group);
            assert_eq!(person(p, other)["friend"], true);
            assert_eq!(requests(p)[0]["state"], "done");
        }
        assert!(friends(&a).is_empty());

        // They are ordinary friends now: one-to-one messages cross both ways.
        let (cb, cc) = (friends(&b)[0]["id"].clone(), friends(&c)[0]["id"].clone());
        b.call("send", json!({"contact": cb, "text": "hi Cal"}))
            .await
            .unwrap();
        carry(&mut b, &mut c).await;
        c.call("send", json!({"contact": cc, "text": "hi Bella"}))
            .await
            .unwrap();
        carry(&mut c, &mut b).await;
        let got = |p: &Phone, t: &str| {
            p.view()["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["body"] == t && m["mine"] == false)
        };
        assert!(got(&c, "hi Cal"));
        assert!(got(&b, "hi Bella"));

        // Already friends: a second request is refused on the sender's side.
        let again = b
            .call(
                "friend_request",
                json!({"group": group, "member": hc, "name": "Bella"}),
            )
            .await;
        assert!(again.is_err_and(|e| e.to_string().contains("already friends")));
    });
}

#[test]
fn crossed_requests_make_one_friendship_without_asking() {
    run(async {
        let (mut a, mut b, mut c, group) = three().await;
        let (hb, hc) = (member_hex(&b), member_hex(&c));
        b.call(
            "friend_request",
            json!({"group": group, "member": hc, "name": "Bella"}),
        )
        .await
        .unwrap();
        c.call(
            "friend_request",
            json!({"group": group, "member": hb, "name": "Cal"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        settle(&mut [&mut a, &mut b, &mut c]).await;
        for p in [&b, &c] {
            let list = friends(p);
            assert_eq!(list.len(), 1, "{list:?}");
            assert_eq!(list[0]["ready"], true, "{list:?}");
            assert!(
                !requests(p).iter().any(|r| r["state"] == "waiting"),
                "nobody is asked when both asked"
            );
        }
        // Both phones agree on the one secret: the smaller identity's request won.
        assert_eq!(
            b.state.view().unwrap()["contacts"][0]["through"],
            c.state.view().unwrap()["contacts"][0]["through"]
        );
    });
}

#[test]
fn an_ignored_request_never_comes_back_and_an_unanswered_one_ends_after_a_week() {
    run(async {
        let (mut a, mut b, mut c, group) = three().await;
        let hc = member_hex(&c);
        b.call(
            "friend_request",
            json!({"group": group, "member": hc, "name": "Bella"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let id = requests(&c)[0]["id"].clone();
        c.call("friend_ignore", json!({"request": id}))
            .await
            .unwrap();
        assert_eq!(requests(&c)[0]["state"], "ignored");

        // B resends after 6 hours: C does not ask again.
        advance(&mut [&mut a, &mut b, &mut c], 6 * 3_600_000 + 1).await;
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert_eq!(requests(&c).len(), 1);
        assert_eq!(requests(&c)[0]["state"], "ignored");

        // A week on, B's request has not finished: it says so and leaves nothing behind.
        advance(&mut [&mut a, &mut b, &mut c], 7 * 86_400_000).await;
        b.call("group_tick", json!({})).await.unwrap();
        assert_eq!(requests(&b)[0]["state"], "failed");
        assert!(friends(&b).is_empty());
        // And B may ask again.
        let again = b
            .call(
                "friend_request",
                json!({"group": group, "member": hc, "name": "Bella"}),
            )
            .await;
        assert!(again.is_ok(), "{again:?}");
    });
}

#[test]
fn a_request_is_only_for_someone_in_the_group_and_once_at_a_time() {
    run(async {
        let (mut a, mut b, _c, group) = three().await;
        let stranger = Phone::new(a.now).await;
        let hs = member_hex(&stranger);
        let r = a
            .call(
                "friend_request",
                json!({"group": group, "member": hs, "name": "A"}),
            )
            .await;
        assert!(r.is_err_and(|e| e.to_string().contains("in this group")));
        let hb = member_hex(&b);
        let _ = &mut b;
        a.call(
            "friend_request",
            json!({"group": group, "member": hb, "name": "A"}),
        )
        .await
        .unwrap();
        let twice = a
            .call(
                "friend_request",
                json!({"group": group, "member": hb, "name": "A"}),
            )
            .await;
        assert!(twice.is_err_and(|e| e.to_string().contains("already a friend request")));
    });
}

#[test]
fn friends_added_through_a_group_exchange_texts_and_receipts_under_rotating_labels() {
    run(async {
        let (mut a, mut b, mut c, group) = three().await;
        let hc = member_hex(&c);
        b.call(
            "friend_request",
            json!({"group": group, "member": hc, "name": "Bella"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let id = requests(&c)[0]["id"].clone();
        c.call("friend_accept", json!({"request": id, "name": "Cal"}))
            .await
            .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let (cb, cc) = (friends(&b)[0]["id"].clone(), friends(&c)[0]["id"].clone());
        b.call("send", json!({"contact": cb, "text": "hi Cal"}))
            .await
            .unwrap();
        let sent = b.envelopes().await;
        let route_of_c = bytes::decode(c.view()["route"].as_str().unwrap(), 16).unwrap();
        let header = yap_core::envelope::Envelope::decode(
            &bytes::decode(sent[0]["bytes"].as_str().unwrap(), 65_536).unwrap(),
        )
        .unwrap()
        .header();
        assert_ne!(
            header.destination.to_vec(),
            route_of_c,
            "addressed by label"
        );
        carry(&mut b, &mut c).await;
        carry(&mut c, &mut b).await;
        c.call("send", json!({"contact": cc, "text": "hi Bella"}))
            .await
            .unwrap();
        carry(&mut c, &mut b).await;
        carry(&mut b, &mut c).await;
        let status = |p: &Phone, body: &str, mine: bool| {
            p.view()["messages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["body"] == body && m["mine"] == mine)
                .map(|m| m["status"].as_str().unwrap().to_owned())
        };
        assert_eq!(status(&b, "hi Cal", true).as_deref(), Some("Delivered"));
        assert_eq!(status(&c, "hi Bella", true).as_deref(), Some("Delivered"));
        assert!(status(&c, "hi Cal", false).is_some());
        assert!(status(&b, "hi Bella", false).is_some());
    });
}
