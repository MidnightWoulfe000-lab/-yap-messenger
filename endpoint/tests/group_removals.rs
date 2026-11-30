//! Slice 4: removal evidence, then the key change, judged under replaced generations (group
//! encryption §3.6). Three in-process endpoints, real sessions and hand-overs.
mod common;
use common::*;
use serde_json::{Value, json};
use yap_core::envelope::Envelope;
use yap_endpoint::bytes;
use yap_groups::{Body, Event, GroupId, Hash, Identity, JoinRequest, Log, Origin, Settings};

const G: GroupId = GroupId([4; 16]);

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}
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

fn all(log: &Log) -> Vec<Event> {
    log.events().into_iter().cloned().collect()
}

async fn feed(p: &mut Phone, events: &[Event]) {
    for e in events {
        p.call("group_event", json!({"event": bytes::encode(&e.encode())}))
            .await
            .unwrap();
    }
}

async fn carry(from: &mut Phone, to: &mut Phone) -> Vec<anyhow::Result<Value>> {
    let mut out = Vec::new();
    for p in from.envelopes().await {
        out.push(to.call("receive", json!({"bytes": p["bytes"]})).await);
    }
    out
}

/// Both open a session to the other, answer, and swap hand-overs.
async fn connect(x: &mut Phone, y: &mut Phone) {
    x.call(
        "group_catchup_open",
        json!({"group": gid(), "member": hex(y)}),
    )
    .await
    .unwrap();
    for _ in 0..2 {
        carry(x, y).await;
        carry(y, x).await;
    }
}

/// Three connected phones: `a` founded with `b`, `c` was admitted. Returns the log too.
async fn three() -> (Phone, Phone, Phone, Log) {
    let now = now_ms();
    let (mut a, mut b, mut c) = (
        Phone::new(now).await,
        Phone::new(now).await,
        Phone::new(now).await,
    );
    let (ra, rb, rc) = (
        request_of(&mut a).await,
        request_of(&mut b).await,
        request_of(&mut c).await,
    );
    let (ia, ib) = (who(&a), who(&b));
    let mut log = Log::new(G);
    log.insert(
        Event::create(
            &ia,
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
        .unwrap(),
    )
    .unwrap();
    let p = log.append(&ia, Body::Propose { request: rc }).unwrap();
    log.append(
        &ib,
        Body::Approve {
            proposal: p,
            age_ms: 1_000,
        },
    )
    .unwrap();
    let admitted = log
        .append(
            &ia,
            Body::Admit {
                proposal: p,
                age_ms: 60_000,
                rejection_ages: vec![],
            },
        )
        .unwrap();
    assert_eq!(log.is_valid(&admitted), Some(true));
    let events = all(&log);
    for ph in [&mut a, &mut b, &mut c] {
        feed(ph, &events).await;
    }
    connect(&mut a, &mut b).await;
    connect(&mut a, &mut c).await;
    connect(&mut b, &mut c).await;
    for (x, y) in [(&a, &b), (&a, &c), (&b, &c)] {
        assert_eq!(x.state.group_key_generations(&gid(), &hex(y)), vec![1]);
        assert_eq!(y.state.group_key_generations(&gid(), &hex(x)), vec![1]);
    }
    (a, b, c, log)
}

/// `a` proposes to remove `c` and `b` votes; returns the proposal, the vote and the new events.
fn remove_c(log: &mut Log, a: &Phone, b: &Phone, c: &Phone) -> (Hash, Hash, Vec<Event>) {
    let before = log.len();
    let electorate = log.state().unwrap().active_members();
    let p = log
        .append(
            &who(a),
            Body::ProposeRevoke {
                electorate,
                target: who(c).key(),
            },
        )
        .unwrap();
    let v = log
        .append(&who(b), Body::VoteRevoke { proposal: p })
        .unwrap();
    assert!(!log.state().unwrap().is_active(&who(c).key()));
    let new = all(log).into_iter().skip(before).collect();
    (p, v, new)
}

fn class_of(packet: &Value) -> u8 {
    let raw = bytes::decode(packet["bytes"].as_str().unwrap(), 70_000).unwrap();
    Envelope::decode(&raw).unwrap().header().class
}

#[test]
fn after_a_removal_evidence_goes_first_then_one_new_generation_to_the_continuing_member_only() {
    run(async {
        let (mut a, mut b, mut c, mut log) = three().await;
        let (p, _v, new) = remove_c(&mut log, &a, &b, &c);
        feed(&mut a, &new).await;
        feed(&mut b, &new).await;
        // A has not rotated yet; nothing is sent twice.
        let out = a.call("group_removals_handle", json!({})).await.unwrap();
        let g = &out["groups"][0];
        assert_eq!(g["removals"], 1);
        assert_eq!(g["evidence"], 2, "the proposal and the vote");
        assert_eq!(g["handed_over"], json!([hex(&b)]), "{g}");
        assert_eq!(g["not_reached"], json!([]));
        let again = a.call("group_removals_handle", json!({})).await.unwrap();
        assert_eq!(again["groups"], json!([]), "a removal is handled once");
        // The evidence is group traffic (class 2); the hand-over is a piece (class 1).
        let packets = a.envelopes().await;
        assert!(packets.iter().filter(|p| class_of(p) == 2).count() >= 2);
        // B installs generation 2; C, who was removed, never gets it.
        carry(&mut a, &mut b).await;
        assert_eq!(b.state.group_key_generations(&gid(), &hex(&a)), vec![1, 2]);
        carry(&mut a, &mut c).await;
        assert_eq!(c.state.group_key_generations(&gid(), &hex(&a)), vec![1]);
        // B does the same: its generation 2 goes to A only.
        let out = b.call("group_removals_handle", json!({})).await.unwrap();
        assert_eq!(out["groups"][0]["handed_over"], json!([hex(&a)]));
        carry(&mut b, &mut a).await;
        assert_eq!(a.state.group_key_generations(&gid(), &hex(&b)), vec![1, 2]);
        let _ = (p, &mut c);
    });
}

#[test]
fn under_a_replaced_generation_only_removal_evidence_is_accepted() {
    run(async {
        let (mut a, mut b, c, mut log) = three().await;
        // Text sent under A's generation 1, kept back by the network.
        a.call("group_send", json!({"group": gid(), "text": "old text"}))
            .await
            .unwrap();
        let old_text: Vec<Value> = a
            .envelopes()
            .await
            .into_iter()
            .filter(|p| class_of(p) == 2)
            .collect();
        let (_p, _v, new) = remove_c(&mut log, &a, &b, &c);
        feed(&mut a, &new).await;
        feed(&mut b, &new).await;
        a.call("group_removals_handle", json!({})).await.unwrap();
        // B gets A's hand-over (pieces first): generation 1 of A is now a replaced one.
        for p in a.envelopes().await {
            if class_of(&p) == 1 {
                b.call("receive", json!({"bytes": p["bytes"]})).await.ok();
            }
        }
        assert_eq!(b.state.group_key_generations(&gid(), &hex(&a)), vec![1, 2]);
        // The old text arrives late under the replaced generation: refused.
        let late = b
            .call("receive", json!({"bytes": old_text[0]["bytes"]}))
            .await;
        assert!(
            late.as_ref()
                .is_err_and(|e| e.to_string().contains("only removal evidence")),
            "{late:?}"
        );
        // The removal's own evidence, also under generation 1, is accepted.
        let evidence: Vec<Value> = a
            .envelopes()
            .await
            .into_iter()
            .filter(|p| class_of(p) == 2)
            .filter(|p| p["bytes"] != old_text[0]["bytes"])
            .collect();
        assert!(!evidence.is_empty());
        let mut accepted = 0;
        for p in &evidence {
            if let Ok(r) = b.call("receive", json!({"bytes": p["bytes"]})).await
                && r["evidence"] == "accepted"
            {
                accepted += 1;
            }
        }
        assert!(accepted >= 1, "the evidence bundle is judged together");
        // A's new generation reads normally.
        a.call("group_send", json!({"group": gid(), "text": "new text"}))
            .await
            .unwrap();
        carry(&mut a, &mut b).await;
        let chat = b.view()["groups"]["chats"][gid()].clone();
        assert!(
            chat.as_array()
                .unwrap()
                .iter()
                .any(|m| m["text"] == "new text")
        );
        assert!(
            !chat
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["text"] == "old text")
        );
    });
}

#[test]
fn evidence_for_a_proposal_the_receiver_lacks_is_refused_until_it_arrives() {
    run(async {
        let (mut a, mut b, c, mut log) = three().await;
        let (p, _v, new) = remove_c(&mut log, &a, &b, &c);
        feed(&mut a, &new).await;
        // B never saw the removal: its log lacks the proposal and the vote.
        a.call("group_removals_handle", json!({})).await.unwrap();
        let packets = a.envelopes().await;
        for pk in &packets {
            if class_of(pk) == 1 {
                b.call("receive", json!({"bytes": pk["bytes"]})).await.ok();
            }
        }
        assert_eq!(b.state.group_key_generations(&gid(), &hex(&a)), vec![1, 2]);
        let evidence: Vec<&Value> = packets.iter().filter(|p| class_of(p) == 2).collect();
        for pk in &evidence {
            let r = b.call("receive", json!({"bytes": pk["bytes"]})).await;
            assert!(
                r.as_ref()
                    .is_err_and(|e| e.to_string().contains("NotInSet")),
                "refused while the proposal is unknown: {r:?}"
            );
        }
        // The proposal arrives by the ordinary route; then the evidence can be judged.
        let events: Vec<Event> = new.clone();
        b.call(
            "group_event",
            json!({"event": bytes::encode(&events[0].encode())}),
        )
        .await
        .unwrap();
        assert_eq!(events[0].hash(), p);
        let mut accepted = false;
        for pk in &evidence {
            if let Ok(r) = b.call("receive", json!({"bytes": pk["bytes"]})).await {
                accepted |= r["evidence"] == "accepted";
            }
        }
        assert!(accepted);
        assert_eq!(b.view()["groups"]["list"][0]["members"], 2);
    });
}
