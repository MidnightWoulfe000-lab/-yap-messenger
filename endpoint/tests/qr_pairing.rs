//! QR v2 pairing through the engine: two phones, one in-memory link, frames pumped by hand.
mod common;
use common::*;
use serde_json::json;
use yap_endpoint::pairing::QrV2;

fn ready(p: &Phone) -> bool {
    p.view()["contacts"]
        .as_array()
        .unwrap()
        .first()
        .is_some_and(|c| c["ready"] == true)
}
fn contacts(p: &Phone) -> usize {
    p.view()["contacts"].as_array().unwrap().len()
}
fn attempts_left(p: &Phone) -> usize {
    serde_json::to_value(&p.state).unwrap()["attempts"]
        .as_object()
        .unwrap()
        .len()
}

#[test]
fn the_v2_qr_is_133_bytes_and_round_trips() {
    futures::executor::block_on(async {
        let a = Phone::new(now_ms()).await;
        let text = a.view()["offer"]["qr"].as_str().unwrap().to_owned();
        assert!(text.starts_with("yap:v2:"));
        let q = QrV2::parse(&text).unwrap();
        assert_eq!(q.payload().len(), 133);
        assert_eq!(&q.payload()[..4], b"YPR2");
        assert_eq!(q.text(), text);
        // A different QR each time: a fresh key and bundle per attempt.
        let mut a2 = a;
        a2.call("offer", json!({})).await.unwrap();
        let q2 = QrV2::parse(a2.view()["offer"]["qr"].as_str().unwrap()).unwrap();
        assert_ne!(q.key, q2.key);
        assert_ne!(q.bundle_hash, q2.bundle_hash);
        // Refusals: old format, truncated, bad base64, wrong tag.
        assert!(QrV2::parse(&text.replace("yap:v2:", "yap:v1:")).is_err());
        assert!(QrV2::parse(&text[..text.len() - 4]).is_err());
        assert!(QrV2::parse("yap:v2:AAAA").is_err());
        let mut payload = q.payload();
        payload[0] = b'X';
        assert!(QrV2::from_payload(&payload).is_err());
    });
}

#[test]
fn both_scan_orders_and_both_identity_orders_reach_ready() {
    futures::executor::block_on(async {
        // Random identities give both orders across a few pairs; each pair runs both scan orders.
        for first_scans_a in [true, false, true, false, true, false] {
            let now = now_ms();
            let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
            if first_scans_a {
                scan(&mut a, &b, "Bob").await;
                scan(&mut b, &a, "Alice").await;
            } else {
                scan(&mut b, &a, "Alice").await;
                scan(&mut a, &b, "Bob").await;
            }
            pump(&mut a, &mut b).await;
            assert!(ready(&a) && ready(&b));
            assert_eq!(a.view()["contacts"][0]["name"], "Bob");
            // The pair secret is saved with the contact (in its weekly table once the next
            // transaction has run); both phones hold the same one.
            a.call("view", json!({})).await.unwrap();
            b.call("view", json!({})).await.unwrap();
            let sa = serde_json::to_value(&a.state).unwrap()["contacts"].clone();
            let sb = serde_json::to_value(&b.state).unwrap()["contacts"].clone();
            let secret = |v: &serde_json::Value| {
                v.as_object().unwrap().values().next().unwrap()["secrets"].clone()
            };
            assert_eq!(secret(&sa), secret(&sb));
            assert_eq!(secret(&sa).as_object().unwrap().len(), 1);
            assert!(
                secret(&sa)
                    .as_object()
                    .unwrap()
                    .values()
                    .all(|s| s.as_str().unwrap().len() > 40)
            );
            // The same session carries a message both ways.
            let id = a.view()["contacts"][0]["id"].clone();
            a.call("send", json!({"contact":id,"text":"hello"}))
                .await
                .unwrap();
            deliver(&mut a, &mut b).await;
            deliver(&mut b, &mut a).await;
            assert_eq!(a.view()["messages"][0]["status"], "Delivered");
        }
    });
}

#[test]
fn a_single_scan_pairs_nothing() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        scan(&mut a, &b, "Bob").await;
        // b never scanned a: a's PAIR_FIND matches nothing at b, so no handshake starts.
        pump(&mut a, &mut b).await;
        assert!(!ready(&a) && !ready(&b));
        assert_eq!(contacts(&a) + contacts(&b), 0);
        assert!(a.state.crypto.sessions.0.is_empty() && b.state.crypto.sessions.0.is_empty());
        assert!(
            a.call("send", json!({"contact":"x","text":"no"}))
                .await
                .is_err()
        );
    });
}

#[test]
fn scanning_a_third_phones_qr_cannot_complete() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, mut b, c) = (
            Phone::new(now).await,
            Phone::new(now).await,
            Phone::new(now).await,
        );
        // a scans c, b scans a: the commitments and keys do not agree with each other.
        scan(&mut a, &c, "C").await;
        scan(&mut b, &a, "A").await;
        pump(&mut a, &mut b).await;
        assert!(!ready(&a) && !ready(&b));
        assert_eq!(contacts(&a) + contacts(&b), 0);
    });
}

#[test]
fn a_wrong_pairing_key_fails_silently() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        // b's QR as a sees it has another pairing key: same commitment, so the finds match,
        // but the psk differs and the handshake fails at the responder.
        let mut q = QrV2::parse(b.view()["offer"]["qr"].as_str().unwrap()).unwrap();
        q.key = [7; 32];
        a.call("scan", json!({"qr":q.text(),"name":"Bob"}))
            .await
            .unwrap();
        scan(&mut b, &a, "Alice").await;
        pump(&mut a, &mut b).await;
        assert!(!ready(&a) && !ready(&b));
        assert_eq!(contacts(&a) + contacts(&b), 0);
    });
}

#[test]
fn scanning_yourself_the_old_format_or_a_second_time_is_refused_or_replaced() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, b) = (Phone::new(now).await, Phone::new(now).await);
        let own = a.view()["offer"]["qr"].clone();
        assert!(a.call("scan", json!({"qr":own,"name":"me"})).await.is_err());
        assert!(
            a.call("scan", json!({"qr":"yap:v1:AAAA","name":"x"}))
                .await
                .is_err()
        );
        scan(&mut a, &b, "Bob").await;
        assert_eq!(attempts_left(&a), 1);
        // A new QR from a, then a scans b again: the unfinished attempt is replaced.
        a.call("offer", json!({})).await.unwrap();
        scan(&mut a, &b, "Bob").await;
        assert_eq!(attempts_left(&a), 1);
    });
}

#[test]
fn an_expired_attempt_is_erased_and_cannot_be_used() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        scan(&mut a, &b, "Bob").await;
        scan(&mut b, &a, "Alice").await;
        a.now += 600_000;
        b.now += 600_000;
        pump(&mut a, &mut b).await;
        assert!(!ready(&a) && !ready(&b));
        assert_eq!(attempts_left(&a) + attempts_left(&b), 0);
    });
}

#[test]
fn a_clock_two_weeks_behind_is_refused() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, mut b) = (
            Phone::new(now).await,
            Phone::new(now - 14 * 86_400_000).await,
        );
        scan(&mut a, &b, "Bob").await;
        scan(&mut b, &a, "Alice").await;
        pump(&mut a, &mut b).await;
        // Whichever phone is the responder refuses "Check your clock"; nobody reaches Ready.
        assert!(!ready(&a) && !ready(&b));
    });
}

#[test]
fn a_lost_bootstrap_resumes_on_a_fresh_handshake_after_a_restart() {
    futures::executor::block_on(async {
        // Drop the 4th data frame sent by one side, then the other: in one of the two the
        // initiator's `04` is lost, in the other the responder's `05`.
        for from_a in [true, false] {
            let now = now_ms();
            let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
            scan(&mut a, &b, "Bob").await;
            scan(&mut b, &a, "Alice").await;
            let mut data_from_side = 0;
            pump_with(&mut a, &mut b, |_, frame_from_a, f| {
                if f["kind"] == 18 && frame_from_a == from_a {
                    data_from_side += 1;
                    data_from_side == 4
                } else {
                    false
                }
            })
            .await;
            if ready(&a) && ready(&b) {
                continue; // the dropped frame did not exist for this side's role
            }
            // Both phones restart (live links are gone); the saved attempt resumes.
            a.state.forget_live();
            b.state.forget_live();
            a.restart();
            b.restart();
            a.now += 11_000;
            b.now += 11_000;
            assert_eq!(contacts(&a), 1);
            assert_eq!(contacts(&b), 1);
            pump(&mut a, &mut b).await;
            assert!(
                ready(&a) && ready(&b),
                "resume did not finish (from_a={from_a})"
            );
        }
    });
}

#[test]
fn a_restart_before_confirmed_cancels_the_attempt() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        scan(&mut a, &b, "Bob").await;
        scan(&mut b, &a, "Alice").await;
        // Stop after the handshake: drop every data frame, so nobody reaches Confirmed.
        pump_with(&mut a, &mut b, |_, _, f| f["kind"] == 18).await;
        a.state.forget_live();
        b.state.forget_live();
        a.restart();
        b.restart();
        a.now += 11_000;
        b.now += 11_000;
        pump(&mut a, &mut b).await;
        assert!(!ready(&a) && !ready(&b));
        assert_eq!(attempts_left(&a) + attempts_left(&b), 0);
        assert_eq!(contacts(&a) + contacts(&b), 0);
    });
}

#[test]
fn pair_find_is_rate_limited_per_link() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, b) = (Phone::new(now).await, Phone::new(now).await);
        scan(&mut a, &b, "Bob").await;
        let first = a.call("pair_tick", json!({"links":[1]})).await.unwrap();
        assert_eq!(first["frames"].as_array().unwrap().len(), 1);
        assert_eq!(first["frames"][0]["kind"], 7);
        let again = a.call("pair_tick", json!({"links":[1]})).await.unwrap();
        assert!(again["frames"].as_array().unwrap().is_empty());
        a.now += 9_999;
        let still = a.call("pair_tick", json!({"links":[1]})).await.unwrap();
        assert!(still["frames"].as_array().unwrap().is_empty());
        a.now += 1;
        let later = a.call("pair_tick", json!({"links":[1]})).await.unwrap();
        assert_eq!(later["frames"].as_array().unwrap().len(), 1);
        // Another link has its own allowance.
        let other = a.call("pair_tick", json!({"links":[2]})).await.unwrap();
        assert_eq!(other["frames"].as_array().unwrap().len(), 1);
    });
}

#[test]
fn junk_frames_are_dropped_without_changing_state() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, b) = (Phone::new(now).await, Phone::new(now).await);
        scan(&mut a, &b, "Bob").await;
        let before = serde_json::to_vec(&a.state).unwrap();
        for (kind, len) in [(7, 5), (7, 33), (17, 47), (17, 49), (17, 48), (18, 100)] {
            let f = vec![0u8; len];
            let r = a
                .call(
                    "link_frame",
                    json!({"link":9,"kind":kind,"bytes":yap_endpoint::bytes::encode(&f)}),
                )
                .await
                .unwrap();
            assert!(r["frames"].as_array().unwrap().is_empty());
        }
        assert_eq!(serde_json::to_vec(&a.state).unwrap(), before);
    });
}

#[test]
fn the_peers_display_name_is_used_when_none_was_typed_and_a_found_code_is_kept() {
    futures::executor::block_on(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        assert_eq!(b.view()["offer"]["reserved"], false);
        scan(&mut a, &b, "").await;
        // a's PAIR_FIND reaches b before b has scanned anything: b's code is now held.
        let f = a.call("pair_tick", json!({"links":[1]})).await.unwrap();
        let f = &f["frames"][0];
        b.call(
            "link_frame",
            json!({"link":1,"kind":f["kind"],"bytes":f["bytes"]}),
        )
        .await
        .unwrap();
        assert_eq!(b.view()["offer"]["reserved"], true);
        // b's scan answers a's earlier find at once; the host sends these frames.
        let answer = scan(&mut b, &a, "").await;
        let frames = answer["frames"]
            .as_array()
            .unwrap()
            .iter()
            .cloned()
            .collect();
        settle_named(
            &mut b,
            &mut a,
            Default::default(),
            frames,
            "PhoneB",
            "PhoneA",
        )
        .await;
        a.now += 11_000;
        b.now += 11_000;
        pump(&mut a, &mut b).await;
        assert!(ready(&a) && ready(&b));
        assert_eq!(a.view()["contacts"][0]["name"], "PhoneB");
        assert_eq!(b.view()["contacts"][0]["name"], "PhoneA");
    });
}
