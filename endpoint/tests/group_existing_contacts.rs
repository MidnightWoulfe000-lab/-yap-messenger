//! A group invitation and join between two people who are already contacts: it runs as a group-join
//! attempt under its own hidden record and session, and never retires, replaces or breaks the
//! contact. A plain re-scan of an existing contact is still refused.
mod common;
use common::*;
use serde_json::json;

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

fn contact(p: &Phone) -> serde_json::Value {
    p.view()["contacts"][0].clone()
}

#[test]
fn a_group_join_between_existing_contacts_leaves_the_contact_alone() {
    run(async {
        let (mut a, mut b) = paired().await;
        let (id_a, id_b) = (contact(&a)["id"].clone(), contact(&b)["id"].clone());
        for p in [&mut a, &mut b] {
            p.call("link_lost", json!({"link": 1})).await.unwrap();
        }
        let sessions_before = (
            a.state
                .crypto
                .sessions
                .0
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
            b.state
                .crypto
                .sessions
                .0
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
        );

        // A plain scan of someone who is already a contact is still refused.
        a.call("offer", json!({})).await.unwrap();
        b.call("offer", json!({})).await.unwrap();
        let qr_b = b.view()["offer"]["qr"].clone();
        let plain = a.call("scan", json!({"qr": qr_b, "name": "Again"})).await;
        assert!(
            plain
                .as_ref()
                .is_err_and(|e| e.to_string().contains("retire the existing session")),
            "{plain:?}"
        );

        // A makes a group and invites B, who is a contact; B joins from the group screen.
        let made = a
            .call("group_create", json!({"minutes": 1, "name": "Test group"}))
            .await
            .unwrap();
        let group = made["group"].as_str().unwrap().to_owned();
        a.call("group_invite", json!({"group": group}))
            .await
            .unwrap();
        let (qa, qb) = (
            a.view()["offer"]["qr"].clone(),
            b.view()["offer"]["qr"].clone(),
        );
        a.call("scan", json!({"qr": qb, "name": "Joiner"}))
            .await
            .expect("the inviter's scan of a contact is a group attempt");
        b.call(
            "scan",
            json!({"qr": qa, "name": "Inviter", "join_group": true}),
        )
        .await
        .expect("the joiner's scan of a contact is a group attempt");
        pump_link(&mut a, &mut b, 1).await;
        let joins = b.view()["groups"]["joins"].clone();
        assert_eq!(joins[0]["state"], "invitation_received", "{joins}");
        let attempt = joins[0]["attempt"].clone();
        let out = b
            .call("group_join_send", json!({"attempt": attempt}))
            .await
            .unwrap();
        for f in out["frames"].as_array().unwrap() {
            a.call(
                "link_frame",
                json!({"link":1,"kind":f["kind"],"bytes":f["bytes"]}),
            )
            .await
            .unwrap();
        }
        // The sponsor published the Genesis: the group exists, and B waits to be let in.
        assert_eq!(a.view()["groups"]["list"][0]["events"], 1);
        assert_eq!(b.view()["groups"]["waiting"].as_array().unwrap().len(), 1);

        // The contact is exactly as it was: one visible, ready contact on each phone, the same
        // session, and one-to-one messages still cross.
        for (p, id) in [(&a, &id_a), (&b, &id_b)] {
            assert_eq!(p.view()["contacts"].as_array().unwrap().len(), 1);
            assert_eq!(contact(p)["id"], *id);
            assert_eq!(contact(p)["ready"], true);
        }
        assert!(
            sessions_before
                .0
                .iter()
                .all(|k| a.state.crypto.sessions.0.contains_key(k))
        );
        assert!(
            sessions_before
                .1
                .iter()
                .all(|k| b.state.crypto.sessions.0.contains_key(k))
        );
        a.call("send", json!({"contact": id_a, "text": "still friends"}))
            .await
            .unwrap();
        for packet in a.envelopes().await {
            let _ = b.call("receive", json!({"bytes": packet["bytes"]})).await;
        }
        assert!(
            b.view()["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["body"] == "still friends"),
            "the contact session still works"
        );
    });
}

#[test]
fn the_hidden_group_record_goes_at_its_deadline_and_the_contact_stays() {
    run(async {
        let (mut a, mut b) = paired().await;
        for p in [&mut a, &mut b] {
            p.call("link_lost", json!({"link": 1})).await.unwrap();
        }
        let made = a
            .call("group_create", json!({"minutes": 1, "name": "Test group"}))
            .await
            .unwrap();
        let group = made["group"].as_str().unwrap().to_owned();
        a.call("offer", json!({})).await.unwrap();
        b.call("offer", json!({})).await.unwrap();
        a.call("group_invite", json!({"group": group}))
            .await
            .unwrap();
        let (qa, qb) = (
            a.view()["offer"]["qr"].clone(),
            b.view()["offer"]["qr"].clone(),
        );
        a.call("scan", json!({"qr": qb, "name": "Joiner"}))
            .await
            .unwrap();
        b.call(
            "scan",
            json!({"qr": qa, "name": "Inviter", "join_group": true}),
        )
        .await
        .unwrap();
        pump_link(&mut a, &mut b, 2).await;
        for p in [&mut a, &mut b] {
            p.now += 3_600_000;
            p.call("view", json!({})).await.unwrap();
            assert_eq!(p.view()["contacts"].as_array().unwrap().len(), 1);
            assert_eq!(contact(p)["ready"], true);
            assert!(p.view()["groups"]["joins"].as_array().unwrap().is_empty());
        }
    });
}

#[test]
fn a_chat_of_a_retired_contact_is_nothing_to_mark_and_a_bad_envelope_says_why() {
    run(async {
        let (mut a, _b) = paired().await;
        // The chat of a contact that was just retired is still open: marking it read is a no-op.
        a.call("mark_read", json!({"contact": "no-such-contact"}))
            .await
            .expect("nothing to mark is not an error");
        // An envelope that does not decode (an older build's magic, a wrong length) is refused,
        // and the trace says its length, magic, class, copies, hops and declared length.
        let mut old = vec![0u8; 120];
        old[..4].copy_from_slice(b"YAP\x01");
        old[4] = 1;
        old[5] = 96;
        let refused = a
            .call(
                "receive",
                json!({"bytes": yap_endpoint::bytes::encode(&old)}),
            )
            .await;
        assert!(refused.is_err_and(|e| e.to_string().contains("malformed envelope")));
        // The trace of a refused call comes back with the next call.
        a.call("view", json!({})).await.unwrap();
        let traced = a.traces.iter().any(|l| {
            l.contains("does not decode") && l.contains("len 120 magic 59415001 class 01 copies 60")
        });
        assert!(traced, "{:?}", a.traces);
    });
}

#[test]
fn a_code_stops_being_a_group_invitation_when_the_invitation_ends() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        let made = a
            .call("group_create", json!({"minutes": 1, "name": "Test group"}))
            .await
            .unwrap();
        a.call("offer", json!({})).await.unwrap();
        a.call("group_invite", json!({"group": made["group"]}))
            .await
            .unwrap();
        // The invitation ends (the screen is left): the code is an ordinary friend code again.
        let out = a.call("group_uninvite", json!({})).await.unwrap();
        assert_eq!(out["cleared"], true);
        assert_eq!(
            a.call("group_uninvite", json!({})).await.unwrap()["cleared"],
            false
        );
        b.call("offer", json!({})).await.unwrap();
        let qb = b.view()["offer"]["qr"].clone();
        a.call("scan", json!({"qr": qb, "name": "Friend"}))
            .await
            .unwrap();
        assert!(
            a.view()["groups"]["joins"].as_array().unwrap().is_empty(),
            "a plain scan after the invitation is a plain scan"
        );
    });
}

#[test]
fn the_outgoing_list_is_fair_so_a_new_message_is_never_starved_by_old_rows() {
    run(async {
        let (mut a, _b) = paired().await;
        let id = contact(&a)["id"].clone();
        // 40 old messages that nobody receipted stay in the outbox (as group envelopes do).
        for n in 0..40 {
            a.call("send", json!({"contact": id, "text": format!("old {n}")}))
                .await
                .unwrap();
        }
        let first = a.call("pending", json!({})).await.unwrap();
        assert_eq!(first["packets"].as_array().unwrap().len(), 32);
        // A minute on, every old row is due again, and a new message is queued.
        a.now += 70_000;
        a.call("send", json!({"contact": id, "text": "the new one"}))
            .await
            .unwrap();
        let out = a.call("pending", json!({})).await.unwrap();
        let listed: Vec<u64> = out["packets"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| {
                let raw = yap_endpoint::bytes::decode(p["bytes"].as_str()?, 70_000).ok()?;
                Some(
                    yap_core::envelope::Envelope::decode(&raw)
                        .ok()?
                        .header()
                        .created_ms,
                )
            })
            .collect();
        assert_eq!(listed.len(), 32);
        // The new message has never been listed, so it comes before old rows that were.
        assert!(
            listed.contains(&a.now),
            "the new message is in the first 32"
        );
    });
}

#[test]
fn a_received_message_keeps_the_hops_left_on_arrival() {
    run(async {
        let (mut a, mut b) = paired().await;
        let id = contact(&a)["id"].clone();
        a.call("send", json!({"contact": id, "text": "one"}))
            .await
            .unwrap();
        a.call("send", json!({"contact": id, "text": "two"}))
            .await
            .unwrap();
        for (seen, packet) in a.envelopes().await.into_iter().enumerate() {
            let raw =
                yap_endpoint::bytes::decode(packet["bytes"].as_str().unwrap(), 70_000).unwrap();
            let envelope = yap_core::envelope::Envelope::decode(&raw).unwrap();
            // Every second one reaches B after one carrier took a hop off it.
            let bytes = if seen % 2 == 1 {
                envelope.forwarded().unwrap().encode()
            } else {
                raw
            };
            let _ = b
                .call(
                    "receive",
                    json!({"bytes": yap_endpoint::bytes::encode(&bytes)}),
                )
                .await;
        }
        let hops: Vec<u64> = b.view()["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["mine"] == false)
            .filter_map(|m| m["hops_left"].as_u64())
            .collect();
        assert!(
            hops.contains(&8),
            "a direct message arrives with all 8 hops left: {hops:?}"
        );
        assert!(
            hops.contains(&7),
            "a message passed on once arrives with 7 left: {hops:?}"
        );
        // A message this phone sent has no hop count.
        assert!(
            a.view()["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["mine"] == true)
                .all(|m| m["hops_left"].is_null())
        );
    });
}
