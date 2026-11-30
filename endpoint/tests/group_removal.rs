//! Keys after a removal and old generations (group encryption 3.6, "Keeping old keys"): a removed
//! member's keys go at once and their messages are refused; an older generation is kept 24 hours
//! after the next one is installed and gone at exactly that time; at most 8 are kept.
mod common;
use common::*;
use serde_json::{Value, json};
use yap_endpoint::bytes;
use yap_groups::{BUNDLE_LEN, Body, Event, GroupId, Identity, JoinRequest, Log, Origin, Settings};

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

const G: GroupId = GroupId([2; 16]);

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

async fn feed(p: &mut Phone, events: &[Event]) {
    for e in events {
        p.call("group_event", json!({"event": bytes::encode(&e.encode())}))
            .await
            .unwrap();
    }
}

fn all(log: &Log) -> Vec<Event> {
    log.events().into_iter().cloned().collect()
}

/// Three phones in one group: `a` founded it with `b`, and `c` was admitted. Every phone has the
/// whole log up to the admission. Returns the log too, so a test can add the removal.
async fn three() -> (Phone, Phone, Phone, Log) {
    let now = now_ms();
    let (mut a, mut b, mut c) = (
        Phone::new(now).await,
        Phone::new(now).await,
        Phone::new(now).await,
    );
    let (ia, ib, ic) = (who(&a), who(&b), who(&c));
    let k = ia.key().0;
    let mut log = Log::new(G);
    log.insert(
        Event::create(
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
        .unwrap(),
    )
    .unwrap();
    let p = log
        .append(
            &ia,
            Body::Propose {
                request: request(&ic),
            },
        )
        .unwrap();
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
    (a, b, c, log)
}

async fn hand_over(from: &mut Phone, to: &mut Phone, rotate: bool) -> Value {
    let made = from
        .call(
            "group_key_new",
            json!({"group": gid(), "recipient": hex(to), "rotate": rotate}),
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

fn chat_len(p: &Phone) -> usize {
    p.view()["groups"]["chats"][gid()]
        .as_array()
        .map_or(0, |c| c.len())
}

#[test]
fn a_removed_members_key_goes_at_once_and_their_messages_are_refused() {
    run(async {
        let (mut a, mut b, mut c, mut log) = three().await;
        hand_over(&mut c, &mut b, false).await;
        c.call("group_send", json!({"group": gid(), "text": "before"}))
            .await
            .unwrap();
        let first = c.envelopes().await;
        b.call("receive", json!({"bytes": first[0]["bytes"]}))
            .await
            .unwrap();
        assert_eq!(chat_len(&b), 1);
        // a and b vote c out.
        let (ia, ib, ic) = (who(&a), who(&b), who(&c));
        let electorate = log.state().unwrap().active_members();
        let before = log.len();
        let proposal = log
            .append(
                &ia,
                Body::ProposeRevoke {
                    electorate,
                    target: ic.key(),
                },
            )
            .unwrap();
        if log.state().unwrap().is_active(&ic.key()) {
            log.append(&ib, Body::VoteRevoke { proposal }).unwrap();
        }
        assert!(
            !log.state().unwrap().is_active(&ic.key()),
            "the vote should have carried"
        );
        let new: Vec<Event> = all(&log).into_iter().skip(before).collect();
        // Not every order of `all` is causal; the new events were appended after the old ones.
        feed(&mut b, &new).await;
        assert_eq!(b.view()["groups"]["list"][0]["members"], 2);
        // c's key is gone from b: a later message from c is refused and adds nothing.
        c.call("group_send", json!({"group": gid(), "text": "after"}))
            .await
            .unwrap();
        let later = c.envelopes().await;
        let last = later.last().unwrap();
        assert!(
            b.call("receive", json!({"bytes": last["bytes"]}))
                .await
                .is_err()
        );
        assert_eq!(chat_len(&b), 1);
        let _ = &mut a;
    });
}

#[test]
fn an_old_generation_is_kept_24_hours_after_the_next_and_gone_at_exactly_that_time() {
    run(async {
        let (mut a, mut b, _c, _log) = three().await;
        // b sends under generation 1, then rotates.
        hand_over(&mut b, &mut a, false).await;
        b.call("group_send", json!({"group": gid(), "text": "old key"}))
            .await
            .unwrap();
        let old = b.envelopes().await;
        a.now += 1_000;
        assert_eq!(hand_over(&mut b, &mut a, true).await["generation"], 2);
        // A delayed message under generation 1 still opens while it is retained.
        assert!(
            a.call("receive", json!({"bytes": old[0]["bytes"]}))
                .await
                .is_ok()
        );
        assert_eq!(chat_len(&a), 1);
        // Exactly 24 hours after generation 2 was installed, generation 1 is gone.
        let installed = a.now;
        a.now = installed + 86_400_000 - 1;
        a.call("view", json!({})).await.unwrap();
        assert_eq!(a.state.group_key_generations(&gid(), &hex(&b)), vec![1, 2]);
        a.now = installed + 86_400_000;
        a.call("view", json!({})).await.unwrap();
        assert_eq!(a.state.group_key_generations(&gid(), &hex(&b)), vec![2]);
    });
}

#[test]
fn at_most_eight_generations_are_kept() {
    run(async {
        let (mut a, mut b, _c, _log) = three().await;
        hand_over(&mut b, &mut a, false).await;
        for _ in 0..9 {
            a.now += 1_000;
            hand_over(&mut b, &mut a, true).await;
            a.call("view", json!({})).await.unwrap();
        }
        let held = a.state.group_key_generations(&gid(), &hex(&b));
        assert_eq!(held.len(), 8);
        assert_eq!(*held.last().unwrap(), 10);
    });
}

#[test]
fn a_governance_event_sent_to_the_group_reaches_the_other_members_log() {
    run(async {
        let (mut a, mut b, _c, mut log) = three().await;
        hand_over(&mut a, &mut b, false).await;
        let newcomer = Identity::from_seed([8; 32]);
        let before = log.len();
        log.append(
            &who(&a),
            Body::Propose {
                request: request(&newcomer),
            },
        )
        .unwrap();
        let event = all(&log).pop().unwrap();
        assert_eq!(log.len(), before + 1);
        feed(&mut a, std::slice::from_ref(&event)).await;
        let events_b = b.view()["groups"]["list"][0]["events"].clone();
        a.call(
            "group_send_event",
            json!({"group": gid(), "event": bytes::encode(&event.encode())}),
        )
        .await
        .unwrap();
        for p in a.envelopes().await {
            b.call("receive", json!({"bytes": p["bytes"]}))
                .await
                .unwrap();
        }
        let after = b.view()["groups"]["list"][0]["events"].as_u64().unwrap();
        assert_eq!(after, events_b.as_u64().unwrap() + 1);
        // An event for another group is refused at the sender.
        let other = bytes::encode(&[7u8; 16]);
        assert!(
            a.call(
                "group_send_event",
                json!({"group": other, "event": bytes::encode(&event.encode())})
            )
            .await
            .is_err()
        );
    });
}

#[test]
fn the_host_can_ask_whether_a_group_envelope_is_ours_without_changing_anything() {
    run(async {
        let (mut a, mut b, mut c, _log) = three().await;
        hand_over(&mut a, &mut b, false).await;
        a.call("group_send", json!({"group": gid(), "text": "hi"}))
            .await
            .unwrap();
        let sent = a.envelopes().await;
        let raw = bytes::decode(sent[0]["bytes"].as_str().unwrap(), 70_000).unwrap();
        // b holds a's key, so the label is known; c holds none, a does not hold its own as a peer.
        let known = |p: &Phone| p.state.group_label_known(&raw, p.now).unwrap()["known"].clone();
        assert_eq!(known(&b), true);
        assert_eq!(known(&c), false);
        assert_eq!(known(&a), false);
        // Garbage is simply not ours.
        assert_eq!(
            b.state.group_label_known(&[1, 2, 3], b.now).unwrap()["known"],
            false
        );
        let _ = &mut c;
    });
}
