//! Slice 3: the catch-up exchange and hand-over carriage over pairwise group sessions
//! (group encryption §3.11, §3.6), with real libsignal sessions between two in-process endpoints.
mod common;
use common::*;
use serde_json::{Value, json};
use yap_endpoint::bytes;
use yap_groups::{Body, Event, GroupId, Identity, JoinRequest, Origin, Settings};

const G: GroupId = GroupId([4; 16]);

fn who(p: &Phone) -> Identity {
    Identity::from_key_pair(p.state.crypto.identity.pair().unwrap())
}
fn hex(p: &Phone) -> String {
    bytes::hex(&who(p).key().0)
}
fn gid() -> String {
    bytes::encode(&G.0)
}

async fn request_of(p: &mut Phone) -> JoinRequest {
    let out = p
        .call("group_join_request", json!({"group": gid()}))
        .await
        .unwrap();
    JoinRequest::from_bytes(&bytes::decode(out["request"].as_str().unwrap(), 4096).unwrap())
        .unwrap()
}

/// `a` founded the group and `b` is the second founder; both hold real catch-up bundles.
pub async fn pair_in_group() -> (Phone, Phone) {
    let now = now_ms();
    let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
    let (ra, rb) = (request_of(&mut a).await, request_of(&mut b).await);
    let genesis = Event::create(
        &who(&a),
        G,
        vec![],
        Body::Genesis {
            settings: Settings::new(1, true, true, true, false).unwrap(),
            second: rb,
            author_bundle: ra.catch_up_bundle.clone(),
            author_fallback: ra.fallback_inbox_key,
            origin: Origin::Ordinary,
        },
    )
    .unwrap();
    for p in [&mut a, &mut b] {
        p.call(
            "group_event",
            json!({"event": bytes::encode(&genesis.encode())}),
        )
        .await
        .unwrap();
    }
    (a, b)
}

/// Delivers every pending envelope of `from` to `to`; returns the results.
pub async fn carry(from: &mut Phone, to: &mut Phone) -> Vec<anyhow::Result<Value>> {
    let mut out = Vec::new();
    for p in from.envelopes().await {
        out.push(to.call("receive", json!({"bytes": p["bytes"]})).await);
    }
    out
}

/// Some result carries `key` equal to `value` (the outbox keeps already-delivered envelopes, so
/// a later call also sees repeats, which are answered as duplicates).
fn has(got: &[anyhow::Result<Value>], path: &[&str], value: Value) -> bool {
    got.iter().flatten().any(|r| {
        let mut v = r;
        for k in path {
            v = &v[*k];
        }
        *v == value
    })
}

fn chat(p: &Phone) -> Vec<Value> {
    p.view()["groups"]["chats"][gid()]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

#[test]
fn a_member_catches_up_and_both_receive_each_others_keys_then_text_crosses() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        // B opens a session to A's catch-up bundle and sends step 2.
        b.call(
            "group_catchup_open",
            json!({"group": gid(), "member": hex(&a)}),
        )
        .await
        .unwrap();
        let got = carry(&mut b, &mut a).await;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].as_ref().unwrap()["answered"], true, "{got:?}");
        // A holds a saved catch-up record and owes a hand-over after B's reply.
        assert_eq!(a.state.group_piece_state(&gid(), &hex(&b))["served"], true);
        assert_eq!(a.state.group_piece_state(&gid(), &hex(&b))["owed"], true);
        // A's reply reaches B: B settles and sends its hand-over.
        let got = carry(&mut a, &mut b).await;
        assert!(has(&got, &["settled"], json!(true)), "{got:?}");
        // B's hand-over reaches A: A installs it and sends its own.
        let got = carry(&mut b, &mut a).await;
        assert!(
            has(&got, &["handover", "installed"], json!(true)),
            "{got:?}"
        );
        assert_eq!(a.state.group_piece_state(&gid(), &hex(&b))["owed"], false);
        // A's hand-over reaches B.
        let got = carry(&mut a, &mut b).await;
        assert!(
            has(&got, &["handover", "installed"], json!(true)),
            "{got:?}"
        );
        assert_eq!(b.state.group_key_generations(&gid(), &hex(&a)), vec![1]);
        assert_eq!(a.state.group_key_generations(&gid(), &hex(&b)), vec![1]);
        // Now group text works both ways with no help from the test.
        a.call("group_send", json!({"group": gid(), "text": "hello B"}))
            .await
            .unwrap();
        let got = carry(&mut a, &mut b).await;
        assert!(got.iter().any(|r| r.is_ok()), "{got:?}");
        b.call("group_send", json!({"group": gid(), "text": "hello A"}))
            .await
            .unwrap();
        carry(&mut b, &mut a).await;
        assert!(
            chat(&b)
                .iter()
                .any(|m| m["text"] == "hello B" && m["mine"] == false)
        );
        assert!(
            chat(&a)
                .iter()
                .any(|m| m["text"] == "hello A" && m["mine"] == false)
        );
    });
}

async fn opened_and_answered() -> (Phone, Phone, Vec<Value>) {
    let (mut a, mut b) = pair_in_group().await;
    b.call(
        "group_catchup_open",
        json!({"group": gid(), "member": hex(&a)}),
    )
    .await
    .unwrap();
    let step2 = b.envelopes().await;
    a.call("receive", json!({"bytes": step2[0]["bytes"]}))
        .await
        .unwrap();
    (a, b, step2)
}

#[test]
fn an_exact_repeat_is_answered_from_the_saved_record_once_an_hour() {
    run(async {
        let (mut a, _b, step2) = opened_and_answered().await;
        // Inside the hour: a duplicate, no new answer.
        let again = a
            .call("receive", json!({"bytes": step2[0]["bytes"]}))
            .await
            .unwrap();
        assert_eq!(again["duplicate"], true);
        // After an hour: the saved reply goes out again, with no new allowance or session.
        a.now += 3_600_000;
        let before = a.state.group_piece_state(&gid(), &hex(&_b))["used"].clone();
        let again = a
            .call("receive", json!({"bytes": step2[0]["bytes"]}))
            .await
            .unwrap();
        assert_eq!(again["resent_saved_reply"], true);
        assert_eq!(a.state.group_piece_state(&gid(), &hex(&_b))["used"], before);
    });
}

#[test]
fn after_the_saved_record_ends_a_repeat_is_refused_as_a_replay() {
    run(async {
        let (mut a, b, step2) = opened_and_answered().await;
        a.now += 7 * 86_400_000 + 1;
        let refused = a.call("receive", json!({"bytes": step2[0]["bytes"]})).await;
        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(a.state.group_piece_state(&gid(), &hex(&b))["used"], 1);
    });
}

#[test]
fn when_both_open_at_once_the_smaller_identity_wins() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        a.call(
            "group_catchup_open",
            json!({"group": gid(), "member": hex(&b)}),
        )
        .await
        .unwrap();
        b.call(
            "group_catchup_open",
            json!({"group": gid(), "member": hex(&a)}),
        )
        .await
        .unwrap();
        let (small, large) = if who(&a).key().0 < who(&b).key().0 {
            (&mut a, &mut b)
        } else {
            (&mut b, &mut a)
        };
        // The larger identity's set-up reaches the smaller: the smaller keeps its own session.
        let got = carry(large, small).await;
        assert!(has(&got, &["kept_own_session"], json!(true)), "{got:?}");
        // The smaller identity's set-up reaches the larger: it installs it and answers.
        let got = carry(small, large).await;
        assert!(has(&got, &["answered"], json!(true)), "{got:?}");
    });
}

#[test]
fn step_2_is_resent_hourly_and_given_up_after_seven_days() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        b.call(
            "group_catchup_open",
            json!({"group": gid(), "member": hex(&a)}),
        )
        .await
        .unwrap();
        let _ = &mut a;
        b.now += 3_599_999;
        assert_eq!(
            b.call("group_catchup_tick", json!({})).await.unwrap()["resent"],
            0
        );
        b.now += 1;
        assert_eq!(
            b.call("group_catchup_tick", json!({})).await.unwrap()["resent"],
            1
        );
        b.now += 7 * 86_400_000;
        let out = b.call("group_catchup_tick", json!({})).await.unwrap();
        assert_eq!(out["gave_up"].as_array().unwrap().len(), 1);
        assert_eq!(
            b.state.group_piece_state(&gid(), &hex(&a))["requested"],
            false
        );
    });
}
