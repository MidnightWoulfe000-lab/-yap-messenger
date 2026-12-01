//! A real group between in-process phones, through the engine's own operations only: create,
//! join by scanning, keys and the log carried as pieces, text both ways, a removal by vote, and a
//! rejoin. Nothing is passed between phones except the envelopes and link frames they produce.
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

#[test]
fn create_join_send_remove_and_rejoin() {
    run(async {
        let now = now_ms();
        let (mut a, mut b, mut c) = (
            Phone::new(now).await,
            Phone::new(now).await,
            Phone::new(now).await,
        );
        let (ha, hb, hc) = (member_hex(&a), member_hex(&b), member_hex(&c));

        // A makes a group; B scans A's code and is the second founder.
        let made = a.call("group_create", json!({"minutes": 1})).await.unwrap();
        let group = made["group"].as_str().unwrap().to_owned();
        join(&mut a, &mut b, &group, 1).await;
        assert_eq!(
            group_of(&a).unwrap()["events"],
            1,
            "A published the Genesis"
        );
        assert!(group_of(&b).is_none(), "B has no log yet");
        assert_eq!(b.view()["groups"]["waiting"].as_array().unwrap().len(), 1);

        // A sends B the log and its key; B answers with its own.
        settle(&mut [&mut a, &mut b]).await;
        assert_eq!(group_of(&b).unwrap()["members"], 2);
        assert!(
            b.view()["groups"]["waiting"].as_array().unwrap().is_empty(),
            "the waiting entry became the group"
        );
        assert_eq!(a.state.group_key_generations(&group, &hb), vec![1]);
        assert_eq!(b.state.group_key_generations(&group, &ha), vec![1]);

        // Text both ways.
        a.call("group_send", json!({"group": group, "text": "hello B"}))
            .await
            .unwrap();
        b.call("group_send", json!({"group": group, "text": "hello A"}))
            .await
            .unwrap();
        settle(&mut [&mut a, &mut b]).await;
        assert!(texts(&b, &group).contains(&"hello B".to_owned()));
        assert!(texts(&a, &group).contains(&"hello A".to_owned()));

        // C joins through A: proposal, approval by B, admission by A.
        join(&mut a, &mut c, &group, 2).await;
        admit(&mut a, &mut b, &mut [&mut c], &hc, &group).await;
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert_eq!(group_of(&c).unwrap()["members"], 3, "C has the whole log");
        for (x, y, hx, hy) in [(&a, &c, &ha, &hc), (&b, &c, &hb, &hc), (&c, &b, &hc, &hb)] {
            let _ = (hx, hy);
            assert!(!x.state.group_key_generations(&group, hy).is_empty());
            let _ = y;
        }
        c.call("group_send", json!({"group": group, "text": "hi from C"}))
            .await
            .unwrap();
        a.call("group_send", json!({"group": group, "text": "welcome C"}))
            .await
            .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert!(texts(&a, &group).contains(&"hi from C".to_owned()));
        assert!(texts(&b, &group).contains(&"hi from C".to_owned()));
        assert!(texts(&c, &group).contains(&"welcome C".to_owned()));

        // The host can tell a piece for this phone from one that is not, with no state change.
        a.call("group_send", json!({"group": group, "text": "probe"}))
            .await
            .unwrap();
        let pieces: Vec<Vec<u8>> = a
            .envelopes()
            .await
            .iter()
            .map(|p| bytes::decode(p["bytes"].as_str().unwrap(), 70_000).unwrap())
            .filter(|raw| {
                yap_core::envelope::Envelope::decode(raw)
                    .unwrap()
                    .header()
                    .class
                    == 1
            })
            .collect();
        assert!(!pieces.is_empty());
        let known =
            |p: &Phone, raw: &[u8]| p.state.group_label_known(raw, p.now).unwrap()["known"].clone();
        assert!(pieces.iter().any(|raw| known(&b, raw) == json!(true)));
        assert!(pieces.iter().all(|raw| known(&a, raw) == json!(false)));

        // A and B vote C out. C gets the evidence; nobody gets a key to C.
        a.call(
            "group_propose_revoke",
            json!({"group": group, "target": hc}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let proposal = revocation_of(&b, &hc);
        let open = b.view()["groups"]["list"][0]["removals"].clone();
        assert_eq!(open.as_array().unwrap().len(), 1, "{open}");
        assert_eq!(open[0]["target"], hc);
        assert_eq!(open[0]["voted"], false);
        assert_eq!(open[0]["supporters"], 1);
        b.call(
            "group_vote_revoke",
            json!({"group": group, "proposal": proposal}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert_eq!(group_of(&a).unwrap()["members"], 2);
        assert_eq!(group_of(&b).unwrap()["members"], 2);
        assert_eq!(a.state.group_key_generations(&group, &hb), vec![1, 2]);
        assert_eq!(b.state.group_key_generations(&group, &ha), vec![1, 2]);
        assert_eq!(c.state.group_key_generations(&group, &ha), vec![1]);
        a.call(
            "group_send",
            json!({"group": group, "text": "after removal"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert!(texts(&b, &group).contains(&"after removal".to_owned()));
        assert!(
            !texts(&c, &group).contains(&"after removal".to_owned()),
            "C cannot read the new generation"
        );

        // C rejoins with a fresh scan and request, and reads again.
        // An hour on: the first pairing's hidden record is gone, so C can pair again.
        for p in [&mut a, &mut b, &mut c] {
            p.now += 3_600_000;
            p.call("view", json!({})).await.unwrap();
        }
        join(&mut a, &mut c, &group, 3).await;
        admit(&mut a, &mut b, &mut [&mut c], &hc, &group).await;
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert_eq!(group_of(&a).unwrap()["members"], 3);
        a.call(
            "group_send",
            json!({"group": group, "text": "welcome back"}),
        )
        .await
        .unwrap();
        c.call("group_send", json!({"group": group, "text": "I am back"}))
            .await
            .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert!(texts(&c, &group).contains(&"welcome back".to_owned()));
        assert!(texts(&a, &group).contains(&"I am back".to_owned()));
        assert!(texts(&b, &group).contains(&"I am back".to_owned()));
        // B leaves with one signed event and no vote: A and C drop B and change keys, so B cannot
        // read what is sent afterwards.
        let before = c.state.group_key_generations(&group, &ha);
        b.call("group_leave", json!({"group": group}))
            .await
            .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert_eq!(group_of(&a).unwrap()["members"], 2);
        assert_eq!(group_of(&c).unwrap()["members"], 2);
        assert_eq!(
            c.state.group_key_generations(&group, &ha).len(),
            before.len() + 1,
            "A changed its key after B left"
        );
        a.call(
            "group_send",
            json!({"group": group, "text": "after B left"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert!(texts(&c, &group).contains(&"after B left".to_owned()));
        assert!(!texts(&b, &group).contains(&"after B left".to_owned()));

        // Every envelope any phone made, group text (class 2) and pieces (class 1) alike, decodes
        // back to the same bytes, survives a hop, and has a class and copy count the carrier accepts.
        for p in [&mut a, &mut b, &mut c] {
            for packet in p.envelopes().await {
                let raw = bytes::decode(packet["bytes"].as_str().unwrap(), 70_000).unwrap();
                let envelope = yap_core::envelope::Envelope::decode(&raw)
                    .unwrap_or_else(|e| panic!("an envelope we made does not decode: {e:?}"));
                assert_eq!(envelope.encode(), raw);
                let header = envelope.header();
                assert!(header.check_class().is_ok());
                let hopped = envelope.forwarded().expect("a hop is left");
                assert!(yap_core::envelope::Envelope::decode(&hopped.encode()).unwrap() == hopped);
                assert_eq!(
                    hopped.relay_key(),
                    envelope.relay_key(),
                    "the hop byte is not in the key"
                );
            }
        }

        // The same envelopes, offered and wanted and sent as real carrier frames between two
        // carriers, arrive byte for byte: a class 2 group message in a GROUP_ENVELOPE frame and a
        // class 1 piece in an ENVELOPE frame.
        {
            use yap_endpoint::carrying::Limits;
            use yap_endpoint::mesh::{GROUP_ENVELOPE, Mesh};
            use yap_sqlcipher::rusqlite::params;
            let dir =
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/mesh-group-work");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let open = |name: &str| {
                Mesh::open(
                    &dir.join(format!("{name}-carrier.db")),
                    &[4u8; 32],
                    &dir.join(format!("{name}-endpoint.db")),
                    &[4u8; 32],
                    Limits::REAL,
                )
                .unwrap()
            };
            let (mut from, mut to) = (open("from"), open("to"));
            from.link_open(1);
            to.link_open(1);
            let mut classes = std::collections::BTreeSet::new();
            let carried_now = a.now + 1_000;
            for packet in a.envelopes().await {
                let raw = bytes::decode(packet["bytes"].as_str().unwrap(), 70_000).unwrap();
                let envelope = yap_core::envelope::Envelope::decode(&raw).unwrap();
                let h = envelope.header();
                classes.insert(h.class);
                let conn = from.conn_for_tests();
                let _ = conn.execute(
                    "INSERT INTO outbox VALUES (?1,NULL,NULL,?2,?3,?4,?5,?6)",
                    params![
                        envelope.relay_key().as_slice(),
                        h.class,
                        h.copies,
                        carried_now as i64,
                        h.expires_ms as i64,
                        envelope.encode()
                    ],
                );
                let _ = conn.execute(
                    "INSERT INTO outbox_state VALUES (?1,?2,0,0,?3)",
                    params![
                        envelope.relay_key().as_slice(),
                        h.copies,
                        carried_now as i64
                    ],
                );
                from.set_own_stamp(&envelope.relay_key(), [9; 8]);
            }
            assert_eq!(
                classes.len(),
                2,
                "both a piece and a group message were made"
            );
            let mut arrived = 0;
            while let Some(offer) = from.next_offer(1, carried_now).unwrap() {
                let want = to.on_offer(1, &offer, carried_now).unwrap();
                let frames = from.on_want(1, &want, carried_now).unwrap();
                if frames.is_empty() {
                    break;
                }
                for (kind, payload) in frames {
                    let got = to
                        .on_envelope(1, kind, &payload, true, carried_now)
                        .unwrap();
                    let delivered = got
                        .deliver
                        .expect("the envelope is delivered to the endpoint");
                    let envelope = yap_core::envelope::Envelope::decode(&delivered)
                        .expect("the carrier delivers a whole envelope");
                    assert_eq!(
                        kind == GROUP_ENVELOPE,
                        envelope.header().class == 2,
                        "a class 2 envelope travels as GROUP_ENVELOPE"
                    );
                    from.on_ack(1, &got.ack.unwrap()).unwrap();
                    arrived += 1;
                }
            }
            assert!(arrived >= 2, "{arrived} envelopes crossed the carrier");
        }

        // The group trace says each step, with short hashes only and the exact reason for refusals.
        let has = |p: &Phone, text: &str| {
            p.traces
                .iter()
                .any(|l| l.starts_with("group: ") && l.contains(text))
        };
        for (who, text) in [
            (&a, "create: group"),
            (&a, "06 invitation sent"),
            (&a, "07 join request received"),
            (&a, "genesis "),
            (&a, "job published"),
            (&a, "log sent to"),
            (&a, "hand-over sent to"),
            (&a, "key installed from"),
            (&a, "group message queued"),
            (&a, "group message decrypted"),
            (&b, "06 invitation received"),
            (&b, "07 join request sent"),
            (&b, "became the group"),
            (&b, "log received from"),
        ] {
            assert!(has(who, text), "trace is missing: {text}");
        }
        // A refusal is traced with its exact reason.
        assert!(
            [&a, &b, &c]
                .iter()
                .any(|p| p.traces.iter().any(|l| l.contains("refused: ")
                    && (l.starts_with("group: piece refused")
                        || l.starts_with("group: group message refused")))),
            "no refusal reason in any trace"
        );
        // Nothing in any trace is a full key or ID: no run of 64 hex characters, and no message text.
        for p in [&a, &b, &c] {
            for line in &p.traces {
                assert!(
                    !line
                        .as_bytes()
                        .windows(64)
                        .any(|w| w.iter().all(u8::is_ascii_hexdigit)),
                    "a full key in the trace: {line}"
                );
                for text in [
                    "hello B",
                    "hello A",
                    "hi from C",
                    "welcome C",
                    "after removal",
                    "after B left",
                    "welcome back",
                    "I am back",
                    "probe",
                ] {
                    assert!(!line.contains(text), "text in the trace: {line}");
                }
            }
        }

        // Leaving here only (a separate local action) takes the group off this phone alone.
        c.call("group_leave_local", json!({"group": group}))
            .await
            .unwrap();
        assert!(group_of(&c).is_none());
        assert_eq!(
            group_of(&a).unwrap()["members"],
            2,
            "the others still list C"
        );
    });
}
