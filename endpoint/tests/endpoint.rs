mod common;
use common::*;
use serde_json::json;
use yap_endpoint::{bytes, engine::transact};

#[test]
fn mutual_pairing_bootstraps_without_user_text_and_survives_restart() {
    futures::executor::block_on(async {
        let (mut a, mut b) = paired().await;
        a.restart();
        b.restart();
        assert!(
            a.state.crypto.prekeys.0.is_empty()
                && a.state.crypto.pq.0.is_empty()
                && a.state.crypto.signed.0.is_empty()
        );
        assert!(
            b.state.crypto.prekeys.0.is_empty()
                && b.state.crypto.pq.0.is_empty()
                && b.state.crypto.signed.0.is_empty()
        );
        let id = a.view()["contacts"][0]["id"].clone();
        a.call("send",json!({"contact":id,"text":"A long encrypted message 🌍 that exceeds the old twenty-byte limit"})).await.unwrap();
        a.restart();
        deliver(&mut a, &mut b).await;
        b.restart();
        deliver(&mut b, &mut a).await;
        assert_eq!(a.view()["messages"][0]["status"], "Delivered");
        assert_eq!(b.view()["messages"][0]["mine"], false);
        assert_eq!(a.view()["queued"], 0);
    });
}

#[test]
fn tampering_rolls_back_and_exact_replay_returns_the_original_receipt() {
    futures::executor::block_on(async {
        let (mut a, mut b) = paired().await;
        let id = a.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact":id,"text":"Store exactly once"}))
            .await
            .unwrap();
        let packet = a.envelopes().await.pop().unwrap();
        let mut raw = bytes::decode(packet["bytes"].as_str().unwrap(), 65536).unwrap();
        *raw.last_mut().unwrap() ^= 1;
        let old = serde_json::to_vec(&b.state).unwrap();
        assert!(
            b.call("receive", json!({"bytes":bytes::encode(&raw)}))
                .await
                .is_err()
        );
        assert!(serde_json::to_vec(&b.state).unwrap() == old);
        b.call("receive", json!({"bytes":packet["bytes"]}))
            .await
            .unwrap();
        let first = b.envelopes().await.pop().unwrap();
        let received = a
            .call("receive", json!({"bytes":first["bytes"]}))
            .await
            .unwrap();
        b.call("ack", json!({"key":received["custody"]}))
            .await
            .unwrap();
        b.restart();
        b.now += 11_000;
        let replay = b
            .call("receive", json!({"bytes":packet["bytes"]}))
            .await
            .unwrap();
        assert_eq!(replay["duplicate"], true);
        let second = b.envelopes().await.pop().unwrap();
        assert_eq!(first["bytes"], second["bytes"]);
        assert_eq!(b.view()["messages"].as_array().unwrap().len(), 1);
    });
}

#[test]
fn visible_history_clear_does_not_prevent_a_receipt_from_freeing_the_outbox() {
    futures::executor::block_on(async {
        let (mut a, mut b) = paired().await;
        let id = a.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact":id,"text":"still queued"}))
            .await
            .unwrap();
        a.call("clear_history", json!({})).await.unwrap();
        deliver(&mut a, &mut b).await;
        deliver(&mut b, &mut a).await;
        assert_eq!(a.view()["queued"], 0);
        assert!(a.view()["messages"].as_array().unwrap().is_empty());
    });
}

#[test]
fn retirement_rejects_old_hints_and_never_reuses_a_prekey() {
    futures::executor::block_on(async {
        let (mut a, mut b) = paired().await;
        let a_id = a.view()["contacts"][0]["id"].clone();
        let b_id = b.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact":a_id,"text":"old session"}))
            .await
            .unwrap();
        let packet = a.envelopes().await.pop().unwrap();
        b.call("retire", json!({"contact":b_id})).await.unwrap();
        assert!(
            b.call("receive", json!({"bytes":packet["bytes"]}))
                .await
                .is_err()
        );
        b.call("offer", json!({})).await.unwrap();
        let current = b.view()["offer"]["qr"].as_str().unwrap().to_owned();
        b.call("offer", json!({})).await.unwrap();
        assert_ne!(b.view()["offer"]["qr"], current);
        assert_eq!(b.state.crypto.prekeys.0.len(), 1);
        assert_eq!(b.state.crypto.pq.0.len(), 1);
        assert_eq!(b.state.crypto.signed.0.len(), 1);
    });
}

#[test]
fn restoring_a_clock_older_than_the_snapshot_fails_closed() {
    futures::executor::block_on(async {
        let mut a = Phone::new(2_000_000).await;
        a.call("view", json!({})).await.unwrap();
        a.restart();
        a.now -= 1;
        assert!(a.call("view", json!({})).await.is_err());
        assert!(transact(None, "view", &json!({}), 2_000_000).await.is_err());
    });
}

#[test]
fn reordered_messages_and_receipts_survive_restart() {
    futures::executor::block_on(async {
        let (mut a, mut b) = paired().await;
        let contact = a.view()["contacts"][0]["id"].clone();
        for text in ["first", "second", "third"] {
            a.call("send", json!({"contact":contact,"text":text}))
                .await
                .unwrap();
        }
        let packets = a.envelopes().await;
        for packet in packets.iter().rev() {
            b.call("receive", json!({"bytes":packet["bytes"]}))
                .await
                .unwrap();
            b.restart();
        }
        let receipts = b.envelopes().await;
        for receipt in receipts.iter().rev() {
            a.call("receive", json!({"bytes":receipt["bytes"]}))
                .await
                .unwrap();
            a.restart();
        }
        assert_eq!(a.view()["queued"], 0);
        assert!(
            a.view()["messages"]
                .as_array()
                .unwrap()
                .iter()
                .all(|m| m["status"] == "Delivered")
        );
        assert_eq!(b.view()["messages"].as_array().unwrap().len(), 3);
    });
}

#[test]
fn authenticated_receipt_can_reduce_a_completely_full_outbox() {
    futures::executor::block_on(async {
        let (mut a, mut b) = paired().await;
        let contact = a.view()["contacts"][0]["id"].clone();
        a.call(
            "send",
            json!({"contact":contact,"text":"admit the receipt"}),
        )
        .await
        .unwrap();
        deliver(&mut a, &mut b).await;
        // Fault fixture: all remaining slots are occupied at receipt arrival.
        // The actual outstanding message and authenticated receipt stay intact.
        let mut saved = serde_json::to_value(&a.state).unwrap();
        let entry = saved["outbox"]
            .as_object()
            .unwrap()
            .values()
            .next()
            .unwrap()
            .clone();
        for i in 0..511 {
            let mut occupied = entry.clone();
            occupied["kind"] = json!(if i < 447 { 1 } else { 2 });
            saved["outbox"]
                .as_object_mut()
                .unwrap()
                .insert(format!("fixture-{i}"), occupied);
        }
        a.state = serde_json::from_value(saved).unwrap();
        deliver(&mut b, &mut a).await;
        assert_eq!(a.view()["queued"], 511);
        assert_eq!(a.view()["messages"][0]["status"], "Delivered");
    });
}

#[test]
fn sent_envelopes_use_the_v3_1_header_and_bind_class_and_starting_copies() {
    futures::executor::block_on(async {
        let (mut a, mut b) = paired().await;
        let id = a.view()["contacts"][0]["id"].clone();
        a.call("send", json!({"contact":id,"text":"v3.1 header"}))
            .await
            .unwrap();
        let packet = a.envelopes().await.pop().unwrap();
        let raw = bytes::decode(packet["bytes"].as_str().unwrap(), 65536).unwrap();
        assert_eq!(&raw[..4], b"YAP\x02");
        assert_eq!((raw[4], raw[5]), (1, 96)); // one recipient, 96 starting copies
        assert_eq!(raw[70], 8); // the hop byte follows the 70-byte binding
        // Class and starting copies are authenticated: a changed one is refused, with no state change.
        let old = serde_json::to_vec(&b.state).unwrap();
        for (index, value) in [(4usize, 2u8), (5, 95)] {
            let mut changed = raw.clone();
            changed[index] = value;
            // Refused: an error, or (for a group-class envelope) a drop; either way no state change.
            let r = b
                .call("receive", json!({"bytes":bytes::encode(&changed)}))
                .await;
            assert!(r.is_err() || r.as_ref().is_ok_and(|v| v.get("dropped").is_some()));
            assert!(serde_json::to_vec(&b.state).unwrap() == old);
        }
        // Class 0 and 97 copies never get as far as decryption.
        for (index, value) in [(4usize, 0u8), (5, 97)] {
            let mut changed = raw.clone();
            changed[index] = value;
            assert!(
                b.call("receive", json!({"bytes":bytes::encode(&changed)}))
                    .await
                    .is_err()
            );
        }
        b.call("receive", json!({"bytes":packet["bytes"]}))
            .await
            .unwrap();
    });
}

#[test]
fn one_message_or_a_whole_chat_can_be_deleted_on_this_phone_only() {
    futures::executor::block_on(async {
        let (mut a, b) = common::paired().await;
        let id = a.view()["contacts"][0]["id"].as_str().unwrap().to_owned();
        for t in ["first", "second", "third"] {
            a.call("send", json!({"contact": id, "text": t}))
                .await
                .unwrap();
        }
        let ids: Vec<u64> = a.view()["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["ui_id"].as_u64().unwrap())
            .collect();
        assert_eq!(ids.len(), 3);
        a.call("delete_message", json!({"contact": id, "ui_id": ids[1]}))
            .await
            .unwrap();
        let bodies: Vec<_> = a.view()["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["body"].clone())
            .collect();
        assert_eq!(bodies, vec![json!("first"), json!("third")]);
        a.call("clear_chat", json!({"contact": id})).await.unwrap();
        assert!(a.view()["messages"].as_array().unwrap().is_empty());
        // The friendship is untouched.
        assert_eq!(a.view()["contacts"][0]["ready"], true);
        drop(b);
    });
}
