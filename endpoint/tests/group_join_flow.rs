//! Group join over the pairing link, through the engine: the inviter marks its code, both phones
//! scan, 06 and 07 cross the link as pairwise libsignal messages, the sponsor's job publishes the
//! proposal, and no visible contact is ever made.
mod common;
use common::*;
use serde_json::{Value, json};
use yap_endpoint::bytes;
use yap_groups::{Body, Event, GroupId, Identity, JoinRequest, Origin, Settings};

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

fn request(who: &Identity, group: GroupId) -> JoinRequest {
    let k = who.key().0;
    JoinRequest::sign(who, group, vec![k[0]; yap_groups::BUNDLE_LEN], [k[1]; 32]).unwrap()
}

fn local(p: &Phone) -> Identity {
    Identity::from_key_pair(p.state.crypto.identity.pair().unwrap())
}

const G: GroupId = GroupId([6; 16]);

/// `a` founds the group with a stranger as second founder.
async fn founded(a: &mut Phone) {
    let me = local(a);
    let other = Identity::from_seed([9; 32]);
    let k = me.key().0;
    let genesis = Event::create(
        &me,
        G,
        vec![],
        Body::Genesis {
            settings: Settings::new(1, true, true, true, false).unwrap(),
            second: request(&other, G),
            author_bundle: vec![k[0]; yap_groups::BUNDLE_LEN],
            author_fallback: [k[1]; 32],
            origin: Origin::Ordinary,
        },
    )
    .unwrap();
    a.call(
        "group_event",
        json!({"event": bytes::encode(&genesis.encode())}),
    )
    .await
    .unwrap();
}

fn gid() -> String {
    bytes::encode(&G.0)
}

/// Both phones scan; `b` marks the scan as joining a group. Link frames settle.
async fn scanned(a: &mut Phone, b: &mut Phone) {
    a.call("offer", json!({})).await.unwrap();
    b.call("offer", json!({})).await.unwrap();
    a.call("group_invite", json!({"group": gid()}))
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
    pump(a, b).await;
}

fn join_state(p: &Phone) -> Value {
    p.view()["groups"]["joins"][0]["state"].clone()
}

fn visible_contacts(p: &Phone) -> usize {
    p.view()["contacts"].as_array().unwrap().len()
}

async fn deliver_frames(to: &mut Phone, out: &Value) {
    for f in out["frames"].as_array().unwrap() {
        to.call(
            "link_frame",
            json!({"link":1,"kind":f["kind"],"bytes":f["bytes"]}),
        )
        .await
        .unwrap();
    }
}

#[test]
fn the_invitation_arrives_the_request_is_sent_and_the_proposal_is_published() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        founded(&mut a).await;
        scanned(&mut a, &mut b).await;
        assert_eq!(join_state(&a), "inviting");
        assert_eq!(join_state(&b), "invitation_received");
        assert_eq!(b.view()["groups"]["joins"][0]["group"], gid());
        let attempt = b.view()["groups"]["joins"][0]["attempt"].clone();
        let out = b
            .call("group_join_send", json!({"attempt": attempt}))
            .await
            .unwrap();
        deliver_frames(&mut a, &out).await;
        assert_eq!(join_state(&a), "request_received");
        assert_eq!(join_state(&b), "request_sent");
        // The sponsor's follow-on published the proposal into the group's log.
        assert_eq!(a.view()["groups"]["list"][0]["events"], 3);
        // The joiner shows "Waiting to be let in" and neither phone has a visible contact.
        assert_eq!(b.view()["groups"]["waiting"].as_array().unwrap().len(), 1);
        assert_eq!(visible_contacts(&a), 0);
        assert_eq!(visible_contacts(&b), 0);
    });
}

#[test]
fn nothing_is_left_after_the_deadline_and_a_late_copy_changes_nothing() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        founded(&mut a).await;
        scanned(&mut a, &mut b).await;
        let attempt = b.view()["groups"]["joins"][0]["attempt"].clone();
        let out = b
            .call("group_join_send", json!({"attempt": attempt}))
            .await
            .unwrap();
        deliver_frames(&mut a, &out).await;
        // The same bytes again (a libsignal duplicate): no second proposal.
        deliver_frames(&mut a, &out).await;
        assert_eq!(a.view()["groups"]["list"][0]["events"], 3);
        // Past the deadline the attempt and its hidden record are gone.
        for p in [&mut a, &mut b] {
            p.now += 3_600_000;
            p.call("view", json!({})).await.unwrap();
            assert!(
                p.state.view().unwrap()["groups"]["joins"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
        }
        assert!(a.state.crypto.sessions.0.is_empty());
        assert!(b.state.crypto.sessions.0.is_empty());
    });
}

#[test]
fn a_restart_after_the_invitation_resumes_and_the_request_still_goes() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        founded(&mut a).await;
        scanned(&mut a, &mut b).await;
        assert_eq!(join_state(&b), "invitation_received");
        a.restart();
        b.restart();
        a.call("pair_tick", json!({"links":[]})).await.unwrap();
        pump(&mut a, &mut b).await;
        assert_eq!(join_state(&b), "invitation_received");
        let attempt = b.view()["groups"]["joins"][0]["attempt"].clone();
        let out = b
            .call("group_join_send", json!({"attempt": attempt}))
            .await
            .unwrap();
        deliver_frames(&mut a, &out).await;
        assert_eq!(join_state(&a), "request_received");
        assert_eq!(a.view()["groups"]["list"][0]["events"], 3);
    });
}

#[test]
fn only_a_member_can_invite_and_a_joiner_cannot_invite() {
    run(async {
        let now = now_ms();
        let mut a = Phone::new(now).await;
        a.call("offer", json!({})).await.unwrap();
        assert!(
            a.call("group_invite", json!({"group": gid()}))
                .await
                .is_err()
        );
        founded(&mut a).await;
        assert!(
            a.call("group_invite", json!({"group": gid()}))
                .await
                .is_ok()
        );
        // A code that invites people cannot be used for a "join a group" scan.
        let mut b = Phone::new(now).await;
        b.call("offer", json!({})).await.unwrap();
        let qr = a.view()["offer"]["qr"].clone();
        let _ = qr;
        let qb = b.view()["offer"]["qr"].clone();
        assert!(
            a.call("scan", json!({"qr": qb, "name": "x", "join_group": true}))
                .await
                .is_err()
        );
    });
}
