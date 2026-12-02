//! Group sending keys and group text (group encryption 3.4, 3.6, 5a): a hand-over installs a
//! key, a text message crosses as a class-2 envelope under the group label and outer layer,
//! and the receiver's checks refuse what they should. The hand-over is carried by the test
//! (its pairwise carriage is not built).
mod common;
use common::*;
use serde_json::{Value, json};
use yap_endpoint::bytes;
use yap_groups::{BUNDLE_LEN, Body, Event, GroupId, Identity, JoinRequest, Origin, Settings};

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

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

fn request(who: &Identity) -> JoinRequest {
    let k = who.key().0;
    JoinRequest::sign(who, G, vec![k[0]; BUNDLE_LEN], [k[1]; 32]).unwrap()
}

/// Both phones hold the same founding event: `a` founded, `b` is the second founder.
async fn pair_in_group() -> (Phone, Phone) {
    let now = now_ms();
    let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
    let (ia, ib) = (who(&a), who(&b));
    let k = ia.key().0;
    let genesis = Event::create(
        &ia,
        G,
        vec![],
        Body::Genesis {
            settings: Settings::new(1, true, true, true, false).unwrap(),
            second: request(&ib),
            author_bundle: vec![k[0]; BUNDLE_LEN],
            author_fallback: [k[1]; 32],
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

async fn hand_over(from: &mut Phone, to: &mut Phone) -> Value {
    let made = from
        .call(
            "group_key_new",
            json!({"group": gid(), "recipient": hex(to)}),
        )
        .await
        .unwrap();
    to.call(
        "group_key_install",
        json!({"sender": hex(from), "handover": made["handover"]}),
    )
    .await
    .unwrap()
}

/// Delivers every pending envelope of `from` to `to`; returns the results.
async fn carry(from: &mut Phone, to: &mut Phone) -> Vec<anyhow::Result<Value>> {
    let mut out = Vec::new();
    for p in from.envelopes().await {
        out.push(to.call("receive", json!({"bytes": p["bytes"]})).await);
    }
    out
}

fn chat(p: &Phone) -> Vec<Value> {
    p.view()["groups"]["chats"][gid()]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_text_crosses_the_group_and_survives_a_restart() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        assert_eq!(hand_over(&mut a, &mut b).await["installed"], true);
        a.call("group_send", json!({"group": gid(), "text": "hello group"}))
            .await
            .unwrap();
        let got = carry(&mut a, &mut b).await;
        assert!(got.iter().all(|r| r.is_ok()), "{got:?}");
        assert_eq!(chat(&b).len(), 1);
        assert_eq!(chat(&b)[0]["text"], "hello group");
        assert_eq!(chat(&b)[0]["mine"], false);
        assert_eq!(chat(&a)[0]["mine"], true);
        // The same envelope again is a duplicate and adds nothing.
        carry(&mut a, &mut b).await;
        assert_eq!(chat(&b).len(), 1);
        // A second message after both restart still decrypts: the key chain was saved.
        a.restart();
        b.restart();
        a.call(
            "group_send",
            json!({"group": gid(), "text": "after restart"}),
        )
        .await
        .unwrap();
        carry(&mut a, &mut b).await;
        assert_eq!(chat(&b).len(), 2);
        assert_eq!(chat(&b)[1]["text"], "after restart");
    });
}

#[test]
fn only_members_send_and_a_key_needs_a_member_recipient() {
    run(async {
        let (mut a, b) = pair_in_group().await;
        // No key yet: nothing to send with.
        assert!(
            a.call("group_send", json!({"group": gid(), "text": "x"}))
                .await
                .is_err()
        );
        // Not a member of an unknown group.
        let other = bytes::encode(&[9u8; 16]);
        assert!(
            a.call(
                "group_key_new",
                json!({"group": other, "recipient": hex(&b)})
            )
            .await
            .is_err()
        );
        // The recipient must be another member, and not yourself.
        let stranger = bytes::hex(&Identity::from_seed([5; 32]).key().0);
        assert!(
            a.call(
                "group_key_new",
                json!({"group": gid(), "recipient": stranger})
            )
            .await
            .is_err()
        );
        let me = hex(&a);
        assert!(
            a.call("group_key_new", json!({"group": gid(), "recipient": me}))
                .await
                .is_err()
        );
    });
}

#[test]
fn a_hand_over_for_someone_else_an_old_one_or_a_stranger_changes_nothing() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        let made = a
            .call(
                "group_key_new",
                json!({"group": gid(), "recipient": hex(&b)}),
            )
            .await
            .unwrap();
        // Installed by the right phone once; the same generation again is dropped.
        let args = json!({"sender": hex(&a), "handover": made["handover"]});
        assert_eq!(
            b.call("group_key_install", args.clone()).await.unwrap()["installed"],
            true
        );
        assert_eq!(
            b.call("group_key_install", args).await.unwrap()["installed"],
            false
        );
        // Addressed to b, so a refuses it.
        assert!(
            a.call(
                "group_key_install",
                json!({"sender": hex(&b), "handover": made["handover"]})
            )
            .await
            .is_err()
        );
        // Claimed from a member key that is not the group's.
        let stranger = bytes::hex(&Identity::from_seed([5; 32]).key().0);
        assert!(
            b.call(
                "group_key_install",
                json!({"sender": stranger, "handover": made["handover"]})
            )
            .await
            .is_err()
        );
        // Damage: a shortened hand-over is refused.
        let mut raw = bytes::decode(made["handover"].as_str().unwrap(), 1024).unwrap();
        raw.truncate(raw.len() - 1);
        assert!(
            b.call(
                "group_key_install",
                json!({"sender": hex(&a), "handover": bytes::encode(&raw)})
            )
            .await
            .is_err()
        );
    });
}

#[test]
fn a_damaged_or_unknown_envelope_is_refused_and_leaves_no_message() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        hand_over(&mut a, &mut b).await;
        a.call("group_send", json!({"group": gid(), "text": "secret"}))
            .await
            .unwrap();
        let packets = a.envelopes().await;
        let mut raw = bytes::decode(packets[0]["bytes"].as_str().unwrap(), 70_000).unwrap();
        let n = raw.len();
        raw[n - 1] ^= 1;
        assert!(
            b.call("receive", json!({"bytes": bytes::encode(&raw)}))
                .await
                .is_err()
        );
        assert!(chat(&b).is_empty());
        // A third phone holding no key for the group cannot read it.
        let mut c = Phone::new(now_ms()).await;
        assert!(
            c.call("receive", json!({"bytes": packets[0]["bytes"]}))
                .await
                .is_err()
        );
        // The untouched envelope still works for the right phone.
        assert!(
            b.call("receive", json!({"bytes": packets[0]["bytes"]}))
                .await
                .is_ok()
        );
        assert_eq!(chat(&b).len(), 1);
    });
}

#[test]
fn both_members_can_talk_and_text_limits_hold() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        hand_over(&mut a, &mut b).await;
        hand_over(&mut b, &mut a).await;
        a.call("group_send", json!({"group": gid(), "text": "ping"}))
            .await
            .unwrap();
        carry(&mut a, &mut b).await;
        b.call("group_send", json!({"group": gid(), "text": "pong"}))
            .await
            .unwrap();
        carry(&mut b, &mut a).await;
        assert_eq!(chat(&a).len(), 2);
        assert_eq!(chat(&b).len(), 2);
        assert!(
            a.call("group_send", json!({"group": gid(), "text": ""}))
                .await
                .is_err()
        );
        let long = "x".repeat(4097);
        assert!(
            a.call("group_send", json!({"group": gid(), "text": long}))
                .await
                .is_err()
        );
    });
}

fn unread(p: &Phone) -> u64 {
    p.view()["groups"]["unread"][gid()].as_u64().unwrap_or(0)
}

#[test]
fn group_messages_count_as_unread_until_read_and_can_be_deleted_here() {
    run(async {
        let (mut a, mut b) = pair_in_group().await;
        hand_over(&mut a, &mut b).await;
        for t in ["one", "two", "three"] {
            a.call("group_send", json!({"group": gid(), "text": t}))
                .await
                .unwrap();
        }
        carry(&mut a, &mut b).await;
        assert_eq!(unread(&b), 3);
        assert_eq!(unread(&a), 0, "my own messages are never unread");
        b.call("mark_group_read", json!({"group": gid()}))
            .await
            .unwrap();
        assert_eq!(unread(&b), 0);
        // Delete one message here only.
        let id = chat(&b).iter().find(|m| m["text"] == "two").unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let out = b
            .call("delete_group_message", json!({"group": gid(), "id": id}))
            .await
            .unwrap();
        assert_eq!(out["deleted"], true);
        let mut texts: Vec<_> = chat(&b).iter().map(|m| m["text"].clone()).collect();
        texts.sort_by_key(|t| t.to_string());
        assert_eq!(texts, vec![json!("one"), json!("three")]);
        assert_eq!(chat(&a).len(), 3, "the sender's copy is untouched");
        // A deleted message that arrives again is not shown again as new: it is a duplicate only
        // while it is held, so just check clearing.
        b.call("clear_group_chat", json!({"group": gid()}))
            .await
            .unwrap();
        assert!(chat(&b).is_empty());
        assert_eq!(chat(&a).len(), 3);
        // The group itself and its key survive: b can still receive.
        a.call("group_send", json!({"group": gid(), "text": "four"}))
            .await
            .unwrap();
        carry(&mut a, &mut b).await;
        assert_eq!(unread(&b), 1);
    });
}
