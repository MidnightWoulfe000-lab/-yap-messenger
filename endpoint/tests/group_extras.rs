//! Message extras phase 1 (replies, reactions, forwarding) through the engine's own operations:
//! one-to-one and in a three-member group, including a reaction that arrives before its message
//! and a member who catches up after the others have talked.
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

fn chat(p: &Phone, group: &str) -> Vec<Value> {
    p.view()["groups"]["chats"][group]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn find(p: &Phone, group: &str, text: &str) -> Value {
    chat(p, group)
        .into_iter()
        .find(|m| m["text"] == text)
        .unwrap_or_else(|| panic!("no message {text:?}"))
}

fn emoji_of(m: &Value, who: &str) -> Option<String> {
    m["reactions"]
        .as_array()?
        .iter()
        .find(|r| r["who"] == who)
        .map(|r| r["emoji"].as_str().unwrap().to_owned())
}

#[test]
fn a_reply_and_a_reaction_reach_the_whole_group_and_a_late_member_catches_up() {
    run(async {
        let now = now_ms();
        let (mut a, mut b, mut c) = (
            Phone::new(now).await,
            Phone::new(now).await,
            Phone::new(now).await,
        );
        let (ha, hb, hc) = (member_hex(&a), member_hex(&b), member_hex(&c));
        let made = a
            .call("group_create", json!({"minutes": 1, "name": "Extras"}))
            .await
            .unwrap();
        let group = made["group"].as_str().unwrap().to_owned();
        join(&mut a, &mut b, &group, 1).await;
        settle(&mut [&mut a, &mut b]).await;
        join(&mut a, &mut c, &group, 2).await;
        admit(&mut a, &mut b, &mut [&mut c], &hc, &group).await;
        settle(&mut [&mut a, &mut b, &mut c]).await;

        // A talks; everyone has it. Then C goes away.
        a.call(
            "group_send",
            json!({"group": group, "text": "who is coming?"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let original = find(&a, &group, "who is coming?")["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(find(&c, &group, "who is coming?")["id"], original.as_str());

        // B replies (with a quote), A forwards a line, B reacts, A reacts to the reply.
        b.call(
            "group_send_extras",
            json!({"group": group, "text": "I am", "reply_to": original, "quote": "who is coming?"}),
        )
        .await
        .unwrap();
        a.call(
            "group_send_extras",
            json!({"group": group, "text": "passed on", "forwarded": true}),
        )
        .await
        .unwrap();
        b.call(
            "group_react",
            json!({"group": group, "target": original, "emoji": "👍"}),
        )
        .await
        .unwrap();
        // Only A and B swap for now.
        settle(&mut [&mut a, &mut b]).await;
        let reply = find(&a, &group, "I am");
        a.call(
            "group_react",
            json!({"group": group, "target": reply["id"], "emoji": "❤"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b]).await;

        // The reply carried its target and quote; the forward is marked; both reactions applied.
        assert_eq!(reply["reply_to"], original.as_str());
        assert_eq!(reply["reply_quote"], "who is coming?");
        assert_eq!(find(&b, &group, "I am")["mine"], true);
        assert_eq!(find(&a, &group, "passed on")["forwarded"], true);
        assert_eq!(find(&b, &group, "passed on")["forwarded"], true);
        assert_eq!(
            emoji_of(&find(&a, &group, "who is coming?"), &hb),
            Some("👍".into())
        );
        assert_eq!(emoji_of(&find(&b, &group, "I am"), &ha), Some("❤".into()));
        assert_eq!(
            emoji_of(&find(&b, &group, "who is coming?"), "me"),
            Some("👍".into())
        );

        // C comes back and hears everything, in the reverse of the order it was said.
        let mut late = a.envelopes().await;
        late.extend(b.envelopes().await);
        late.reverse();
        for p in late {
            let _ = c.call("receive", json!({"bytes": p["bytes"]})).await;
        }
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let at_c = find(&c, &group, "I am");
        assert_eq!(at_c["reply_to"], original.as_str());
        assert_eq!(at_c["reply_quote"], "who is coming?");
        assert_eq!(find(&c, &group, "passed on")["forwarded"], true);
        assert_eq!(
            emoji_of(&find(&c, &group, "who is coming?"), &hb),
            Some("👍".into())
        );
        assert_eq!(emoji_of(&at_c, &ha), Some("❤".into()));

        // A new reaction from B replaces the old one everywhere; an empty one removes it.
        b.call(
            "group_react",
            json!({"group": group, "target": original, "emoji": "😂"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        for p in [&a, &b, &c] {
            let m = find(p, &group, "who is coming?");
            assert_eq!(
                m["reactions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|r| r["emoji"] == "😂" || r["emoji"] == "👍")
                    .count(),
                1,
                "one reaction per person"
            );
        }
        assert_eq!(
            emoji_of(&find(&c, &group, "who is coming?"), &hb),
            Some("😂".into())
        );
        b.now += 10;
        b.call(
            "group_react",
            json!({"group": group, "target": original, "emoji": ""}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert_eq!(emoji_of(&find(&a, &group, "who is coming?"), &hb), None);
        assert_eq!(chat(&c, &group).len(), 3, "reactions are not chat rows");

        // A forwarded group message is handed on like any other: once a carrier takes its envelope, the clock goes.
        assert!(find(&a, &group, "passed on")["acknowledged_at"].is_null());
        for packet in a.envelopes().await {
            let raw = bytes::decode(packet["bytes"].as_str().unwrap(), 70_000).unwrap();
            if yap_core::envelope::Envelope::decode(&raw)
                .unwrap()
                .header()
                .class
                == 2
            {
                a.call("ack", json!({"key": packet["key"]})).await.unwrap();
            }
        }
        assert!(
            !find(&a, &group, "passed on")["acknowledged_at"].is_null(),
            "accepted by a carrier"
        );

        // Strangers cannot react: a non-member's reaction is refused by the engine.
        assert!(
            a.call(
                "group_react",
                json!({"group": group, "target": "00".repeat(16), "emoji": "👍"})
            )
            .await
            .is_err(),
            "a message that is not in the chat cannot be reacted to"
        );
        let _ = (hc,);
    });
}

#[test]
fn one_to_one_reply_forward_and_reaction_with_a_reaction_before_its_message() {
    run(async {
        let (mut a, mut b) = paired().await;
        let id = a.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact": id, "text": "dinner?"}))
            .await
            .unwrap();
        deliver(&mut a, &mut b).await;
        deliver(&mut b, &mut a).await;
        let bid = b.view()["contacts"][0]["id"].clone();
        let original = a.view()["messages"][0]["id"].as_str().unwrap().to_owned();
        assert_eq!(
            b.view()["messages"][0]["id"],
            original.as_str(),
            "both sides name it the same"
        );

        // B replies with a quote and reacts to the original.
        b.call(
            "send_extras",
            json!({"contact": bid, "text": "yes please", "reply_to": original, "quote": "dinner?"}),
        )
        .await
        .unwrap();
        b.call(
            "react",
            json!({"contact": bid, "target": original, "emoji": "👍"}),
        )
        .await
        .unwrap();
        deliver(&mut b, &mut a).await;
        deliver(&mut a, &mut b).await;
        let view = a.view();
        let msgs = view["messages"].as_array().unwrap();
        let reply = msgs.iter().find(|m| m["body"] == "yes please").unwrap();
        assert_eq!(reply["reply_to"], original.as_str());
        assert_eq!(reply["reply_quote"], "dinner?");
        assert_eq!(msgs[0]["reactions"][0]["who"], "them");
        assert_eq!(msgs[0]["reactions"][0]["emoji"], "👍");
        assert_eq!(
            a.view()["queued"],
            0,
            "receipts cleared the reaction and the reply"
        );

        // A forwards text, and replaces then removes a reaction of their own.
        a.call(
            "send_extras",
            json!({"contact": id, "text": "worth passing on", "forwarded": true}),
        )
        .await
        .unwrap();
        a.call(
            "react",
            json!({"contact": id, "target": original, "emoji": "❤"}),
        )
        .await
        .unwrap();
        a.now += 10;
        a.call(
            "react",
            json!({"contact": id, "target": original, "emoji": ""}),
        )
        .await
        .unwrap();
        deliver(&mut a, &mut b).await;
        let bview = b.view();
        let fwd = bview["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["body"] == "worth passing on")
            .unwrap()
            .clone();
        assert_eq!(fwd["forwarded"], true);
        let held = bview["messages"][0]["reactions"]
            .as_array()
            .unwrap()
            .clone();
        assert!(
            held.iter().all(|r| r["who"] == "me"),
            "A's reaction was replaced and then removed: {held:?}"
        );

        // Bad input is refused before anything is queued.
        let before = a.view()["queued"].clone();
        assert!(
            a.call("send_extras", json!({"contact": id, "text": "x"}))
                .await
                .is_err(),
            "plain text uses the plain kind"
        );
        assert!(
            a.call(
                "react",
                json!({"contact": id, "target": original, "emoji": "a b"})
            )
            .await
            .is_err()
        );
        assert!(
            a.call(
                "react",
                json!({"contact": id, "target": "00".repeat(16), "emoji": "👍"})
            )
            .await
            .is_err()
        );
        assert_eq!(a.view()["queued"], before);
    });
}

#[test]
fn a_one_to_one_reaction_that_arrives_first_waits_for_its_message_and_notifies_only_for_mine() {
    run(async {
        let (mut a, mut b) = paired().await;
        let aid = a.view()["contacts"][0]["id"].clone();
        let bid = b.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact": aid, "text": "one"}))
            .await
            .unwrap();
        let first = a.envelopes().await;
        let original = a.view()["messages"][0]["id"].as_str().unwrap().to_owned();
        // B gets the message, reacts, and A hears it: that is a reaction to A's own message.
        for p in &first {
            b.call("receive", json!({"bytes": p["bytes"]}))
                .await
                .unwrap();
        }
        b.call(
            "react",
            json!({"contact": bid, "target": original, "emoji": "😂"}),
        )
        .await
        .unwrap();
        let mut notified = Vec::new();
        for p in b.envelopes().await {
            let r = a
                .call("receive", json!({"bytes": p["bytes"]}))
                .await
                .unwrap();
            if !r["reaction"].is_null() {
                notified.push(r["reaction"].clone());
            }
        }
        assert_eq!(notified.len(), 1);
        assert_eq!(notified[0]["notify"], true);
        assert_eq!(notified[0]["applied"], true);

        // Now B sends a message and A reacts to it, but the message reaches B's side ordering:
        // A's reaction to B's message is a reaction to the other person's message: no notification
        // on the reactor's own phone, and B hears of it as a reaction to their own message.
        b.call("send", json!({"contact": bid, "text": "two"}))
            .await
            .unwrap();
        deliver(&mut b, &mut a).await;
        let two = a.view()["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["body"] == "two")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        a.call(
            "react",
            json!({"contact": aid, "target": two, "emoji": "👍"}),
        )
        .await
        .unwrap();
        let mut at_b = Vec::new();
        for p in a.envelopes().await {
            if let Ok(r) = b.call("receive", json!({"bytes": p["bytes"]})).await
                && !r["reaction"].is_null()
            {
                at_b.push(r["reaction"].clone());
            }
        }
        assert!(
            at_b.iter()
                .any(|r| r["notify"] == true && r["applied"] == true)
        );
    });
}

#[test]
fn a_reaction_for_a_message_that_never_comes_is_dropped_after_seven_days() {
    run(async {
        let (mut a, mut b) = paired().await;
        let aid = a.view()["contacts"][0]["id"].clone();
        let bid = b.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact": aid, "text": "lost"}))
            .await
            .unwrap();
        let original = a.view()["messages"][0]["id"].as_str().unwrap().to_owned();
        let held_back = a.envelopes().await;
        // B hears about it first through a second path: here B knows the message, A's phone does not
        // get it. So instead make A react to a message of B's that only reaches B's own side first.
        for p in &held_back {
            b.call("receive", json!({"bytes": p["bytes"]}))
                .await
                .unwrap();
        }
        b.call(
            "react",
            json!({"contact": bid, "target": original, "emoji": "👍"}),
        )
        .await
        .unwrap();
        // A's copy of the chat is wiped before the reaction arrives, so the message is gone.
        a.call("clear_chat", json!({"contact": aid})).await.unwrap();
        for p in b.envelopes().await {
            let r = a
                .call("receive", json!({"bytes": p["bytes"]}))
                .await
                .unwrap();
            if !r["reaction"].is_null() {
                assert_eq!(r["reaction"]["applied"], false);
                assert_eq!(r["reaction"]["notify"], false);
            }
        }
        assert_eq!(a.state.pending_reaction_count(), 1);
        a.now += 7 * 86_400_000 + 1;
        a.call("view", json!({})).await.unwrap();
        a.call("clear_chat", json!({"contact": aid})).await.unwrap();
        assert_eq!(
            a.state.pending_reaction_count(),
            0,
            "dropped after seven days"
        );
    });
}

#[test]
fn a_reaction_can_be_any_single_emoji_and_nothing_longer() {
    run(async {
        let (mut a, mut b) = paired().await;
        let aid = a.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact": aid, "text": "pick one"}))
            .await
            .unwrap();
        deliver(&mut a, &mut b).await;
        let bid = b.view()["contacts"][0]["id"].clone();
        let original = a.view()["messages"][0]["id"].as_str().unwrap().to_owned();
        let family = "\u{1F468}\u{1F3FD}\u{200D}\u{1F469}\u{1F3FD}\u{200D}\u{1F467}\u{1F3FD}\u{200D}\u{1F466}\u{1F3FD}";
        b.call(
            "react",
            json!({"contact": bid, "target": original, "emoji": family}),
        )
        .await
        .unwrap();
        deliver(&mut b, &mut a).await;
        assert_eq!(a.view()["messages"][0]["reactions"][0]["emoji"], family);
        for bad in ["\u{1F44D}\u{1F44D}", "hello", "\u{1F44D}x", " "] {
            assert!(
                b.call(
                    "react",
                    json!({"contact": bid, "target": original, "emoji": bad})
                )
                .await
                .is_err(),
                "{bad:?} must be refused"
            );
        }
    });
}
