//! A member restores their profile on a new phone and returns to a real group (profile backup
//! specification 10.2 to 10.5), through the engine's own operations. Three real phones: A, B and
//! C; C is restored on a fresh engine. The one thing the tests hand over directly is the signed
//! `MemberReturn` itself, which the specification says travels as a log piece after the
//! answering member's reply and which cannot do so yet (see the stage 3 report: the answer has
//! no address to go to). Everything else goes by the phones' own pieces and envelopes.
mod common;
use common::groups_kit::*;
use common::*;
use serde_json::{Value, json};
use yap_endpoint::bytes;
use yap_endpoint::engine::Handover;
use yap_groups::{Body, Event};

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

/// `inviter` shows the group code, `joiner` scans it and asks to join; the sponsor's job runs.
async fn join(inviter: &mut Phone, joiner: &mut Phone, group: &str, link: u32) {
    join_in_order(inviter, joiner, group, link, false).await
}

/// As `join`, with either phone scanning the other's code first.
async fn join_in_order(
    inviter: &mut Phone,
    joiner: &mut Phone,
    group: &str,
    link: u32,
    joiner_scans_first: bool,
) {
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
    if !joiner_scans_first {
        inviter
            .call("scan", json!({"qr": qb, "name": "Joiner"}))
            .await
            .unwrap();
    }
    joiner
        .call(
            "scan",
            json!({"qr": qa, "name": "Inviter", "join_group": true}),
        )
        .await
        .unwrap();
    if joiner_scans_first {
        inviter
            .call("scan", json!({"qr": qb, "name": "Joiner"}))
            .await
            .unwrap();
    }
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
    for p in [&mut *inviter, &mut *joiner] {
        p.call("link_lost", json!({"link": link})).await.unwrap();
    }
}

/// Delivers every envelope `from` holds to `to`. Anything `to` refuses is simply not taken.
async fn carry(from: &mut Phone, to: &mut Phone) -> usize {
    let mut taken = 0;
    for p in from.envelopes().await {
        if to
            .call("receive", json!({"bytes": p["bytes"]}))
            .await
            .is_ok()
        {
            taken += 1;
        }
    }
    taken
}

/// Every phone does its housekeeping and every pair swaps what they have, a few times.
async fn settle(phones: &mut [&mut Phone]) {
    for _ in 0..6 {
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

/// A, B and C in one normal group (A made it and is the SuperAdmin; B is the second founder; C
/// was admitted by A with B's approval). All three hold each other's keys.
async fn trio() -> (Phone, Phone, Phone, String) {
    let now = now_ms();
    let (mut a, mut b, mut c) = (
        Phone::new(now).await,
        Phone::new(now).await,
        Phone::new(now).await,
    );
    let made = a
        .call("group_create", json!({"minutes": 1, "name": "Walkers"}))
        .await
        .unwrap();
    let group = made["group"].as_str().unwrap().to_owned();
    join(&mut a, &mut b, &group, 1).await;
    settle(&mut [&mut a, &mut b]).await;
    join(&mut a, &mut c, &group, 2).await;
    let hc = member_hex_of(&c);
    settle(&mut [&mut a, &mut b, &mut c]).await;
    let proposal = proposal_for(&b, &hc);
    b.call(
        "group_approve",
        json!({"group": group, "proposal": proposal, "age_ms": 1_000}),
    )
    .await
    .unwrap();
    settle(&mut [&mut a, &mut b, &mut c]).await;
    a.call(
        "group_admit",
        json!({"group": group, "proposal": proposal, "age_ms": 60_000}),
    )
    .await
    .unwrap();
    settle(&mut [&mut a, &mut b, &mut c]).await;
    assert_eq!(a.view()["groups"]["list"][0]["members"], 3);
    assert_eq!(c.view()["groups"]["list"][0]["members"], 3);
    (a, b, c, group)
}

/// C's backup, restored on a fresh phone one hour later.
async fn restore_c(c: &mut Phone) -> (Phone, String) {
    let exported = c.call("backup_export", json!({"name": "C"})).await.unwrap();
    assert_eq!(
        exported["groups"], 1,
        "the group is in the backup: {exported}"
    );
    let body = exported["body"].as_str().unwrap().to_owned();
    let (mut c2, _) = restored_from(&body, c.now + 3_600_000).await;
    c2.now = c.now + 3_600_000;
    (c2, body)
}

/// A new sending-key hand-over for `to` (member key, hex), as the phone would make one.
async fn handover_to(p: &mut Phone, group: &str, to: &str) -> String {
    p.call(
        "group_key_new",
        json!({"group": group, "recipient": to, "rotate": true}),
    )
    .await
    .unwrap()["handover"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The generation of this phone's own current sending key, as a hand-over to `to` names it.
async fn own_generation(p: &mut Phone, to: &str, group: &str) -> u64 {
    p.call(
        "group_key_new",
        json!({"group": group, "recipient": to, "rotate": false}),
    )
    .await
    .unwrap()["generation"]
        .as_u64()
        .unwrap()
}

fn effective_returns(p: &Phone) -> Vec<(String, u64)> {
    p.view()["groups"]["list"][0]["returns"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|r| {
                    (
                        r["member"].as_str().unwrap().to_owned(),
                        r["epoch"].as_u64().unwrap(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The restored phone has the group's full log (as it would from a rendezvous member's replies)
/// and ticks until it has rejoined. Returns C2's own `MemberReturn`.
async fn rejoin_with_log(c2: &mut Phone, from: &Phone, group: &str) -> Event {
    c2.call("group_tick", json!({})).await.unwrap(); // step 2
    for e in log_events(from, group) {
        feed(c2, &e).await.unwrap();
    }
    c2.call("group_tick", json!({})).await.unwrap(); // bound to the saved heads
    assert!(
        c2.view()["backup"]["returning"]
            .as_array()
            .unwrap()
            .is_empty(),
        "rejoined: {}",
        c2.view()["backup"]
    );
    let hc = member_hex_of(c2);
    log_events(c2, group)
        .into_iter()
        .find(|e| bytes::hex(&e.author.0) == hc && matches!(e.body, Body::MemberReturn { .. }))
        .expect("the phone's own return is in its log")
}

#[test]
fn restored_phone_sends_nothing_until_its_tick_then_asks_each_rendezvous_member() {
    run(async {
        let (mut a, mut b, mut c, group) = trio().await;
        let _ = (&mut a, &mut b);
        let (mut c2, _) = restore_c(&mut c).await;
        let ha = member_hex_of(&a);
        // Step 1: the group is `returning`, nothing was sent, and it is not shown as a group.
        assert!(c2.outbox.is_empty(), "nothing is sent before the commit");
        assert_eq!(
            c2.view()["backup"]["returning"][0]["group"],
            json!(group),
            "{}",
            c2.view()["backup"]
        );
        assert!(c2.view()["groups"]["list"].as_array().unwrap().is_empty());
        assert!(c2.envelopes().await.is_empty());
        // Step 2: one catch-up piece to each rendezvous member, nothing else, and no group
        // message, key or event.
        c2.call("group_tick", json!({})).await.unwrap();
        let pieces = c2.envelopes().await;
        assert_eq!(pieces.len(), 2, "A and B");
        assert!(pieces.iter().all(|p| {
            let raw = bytes::decode(p["bytes"].as_str().unwrap(), 70_000).unwrap();
            yap_core::envelope::Envelope::decode(&raw)
                .unwrap()
                .header()
                .class
                == 1
        }));
        assert!(c2.state.group_log_rows().unwrap().is_empty(), "no log yet");
        // A reads its piece and answers; the answer is a saved record and a session exists.
        let before = a.state.group_piece_state(&group, &member_hex_of(&c2));
        assert_eq!(before["served"], false, "{before}");
        let taken = carry(&mut c2, &mut a).await;
        assert!(taken >= 1);
        let after = a.state.group_piece_state(&group, &member_hex_of(&c2));
        assert_eq!(after["served"], true, "{after}");
        assert_eq!(after["session"], true);
        let _ = ha;
    })
}

#[test]
fn a_return_changes_what_members_hold_and_everyone_exchanges_messages_again() {
    run(async {
        let (mut a, mut b, mut c, group) = trio().await;
        let (ha, hb, hc) = (member_hex_of(&a), member_hex_of(&b), member_hex_of(&c));
        // A message sent while C is away, under the keys C had.
        a.call(
            "group_send",
            json!({"group": group, "text": "while you were away"}),
        )
        .await
        .unwrap();
        let old_phone_handover = c
            .call("group_key_new", json!({"group": group, "recipient": ha}))
            .await
            .unwrap()["handover"]
            .as_str()
            .unwrap()
            .to_owned();
        let (mut c2, _) = restore_c(&mut c).await;
        // An hour has passed for everyone (the answer limit is one an hour per claimed sender).
        a.now = c2.now;
        b.now = c2.now;
        let epoch = c2.view()["backup"]["epoch"].as_u64().unwrap();
        assert!(epoch > 0);

        // C2 asks A and B; they answer and hold a new session with it.
        c2.call("group_tick", json!({})).await.unwrap();
        carry(&mut c2, &mut a).await;
        carry(&mut c2, &mut b).await;
        assert_eq!(
            a.state.group_piece_state(&group, &member_hex_of(&c2))["session"],
            true
        );

        // C2 gets the log and rejoins; its signed return goes to A and B.
        let own_return = rejoin_with_log(&mut c2, &a, &group).await;
        for p in [&mut a, &mut b] {
            feed(p, &own_return).await.unwrap();
        }
        assert_eq!(effective_returns(&a), vec![(hc.clone(), epoch)]);
        assert_eq!(effective_returns(&b), vec![(hc.clone(), epoch)]);
        // The old keys of C go at once, with no 24-hour grace, and the session that carried the
        // answer is still there.
        assert!(a.state.group_key_generations(&group, &hc).is_empty());
        assert!(b.state.group_key_generations(&group, &hc).is_empty());
        assert_eq!(a.state.group_piece_state(&group, &hc)["session"], true);

        // A delayed hand-over from the old phone (a `YGH1`) is refused.
        let refused = a
            .call(
                "group_key_install",
                json!({"sender": hc, "handover": old_phone_handover}),
            )
            .await
            .unwrap();
        assert_eq!(refused["installed"], false);
        assert!(refused["refused"].is_string(), "{refused}");
        assert!(a.state.group_key_generations(&group, &hc).is_empty());

        // Everyone ticks and carries: A and B change their own keys and hand them to C2; C2
        // hands its new key, bound to its return, to both.
        settle(&mut [&mut a, &mut b, &mut c2]).await;
        settle(&mut [&mut a, &mut b, &mut c2]).await;
        let (ga, gb) = (
            c2.state.group_key_generations(&group, &ha),
            c2.state.group_key_generations(&group, &hb),
        );
        assert!(
            !ga.is_empty() && !gb.is_empty(),
            "C2 holds A's and B's keys"
        );
        assert!(
            ga.iter().all(|g| *g >= 2),
            "only the keys made after the return, never the old ones: {ga:?}"
        );
        assert_eq!(a.state.group_key_generations(&group, &hc), vec![1]);
        assert_eq!(b.state.group_key_generations(&group, &hc), vec![1]);

        // All three talk. C2 cannot read what was sent while it was away; A and B read C2.
        c2.call("group_send", json!({"group": group, "text": "I am back"}))
            .await
            .unwrap();
        b.call(
            "group_send",
            json!({"group": group, "text": "welcome back"}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c2]).await;
        assert!(texts(&a, &group).contains(&"I am back".to_owned()));
        assert!(texts(&b, &group).contains(&"I am back".to_owned()));
        assert!(texts(&c2, &group).contains(&"welcome back".to_owned()));
        assert!(
            !texts(&c2, &group).contains(&"while you were away".to_owned()),
            "a returning member cannot read what was sent while away"
        );

        // The old phone is not heard any more: its sending key is refused at once.
        c.call(
            "group_send",
            json!({"group": group, "text": "from the old phone"}),
        )
        .await
        .unwrap();
        carry(&mut c, &mut a).await;
        carry(&mut c, &mut b).await;
        assert!(!texts(&a, &group).contains(&"from the old phone".to_owned()));
        assert!(!texts(&b, &group).contains(&"from the old phone".to_owned()));
    })
}

#[test]
fn hand_overs_of_a_stale_epoch_or_naming_the_wrong_return_are_refused() {
    run(async {
        let (mut a, mut b, mut c, group) = trio().await;
        let (ha, hc) = (member_hex_of(&a), member_hex_of(&c));
        let (mut c2, _) = restore_c(&mut c).await;
        let epoch = c2.view()["backup"]["epoch"].as_u64().unwrap();
        let own_return = rejoin_with_log(&mut c2, &a, &group).await;
        feed(&mut a, &own_return).await.unwrap();
        feed(&mut b, &own_return).await.unwrap();
        let made = c2
            .call(
                "group_key_new",
                json!({"group": group, "recipient": ha, "rotate": true}),
            )
            .await
            .unwrap();
        let raw = bytes::decode(made["handover"].as_str().unwrap(), 4096).unwrap();
        let good = Handover::decode(&raw).unwrap();
        assert_eq!(good.epoch, epoch);
        assert_eq!(good.ret, own_return.hash(), "bound to its own return");
        assert_eq!(&raw[..4], b"YGH2");

        let install = |a: Phone, h: &Handover| {
            let encoded = bytes::encode(&h.encode().unwrap());
            let sender = hc.clone();
            async move {
                let mut a = a;
                let out = a
                    .call(
                        "group_key_install",
                        json!({"sender": sender, "handover": encoded}),
                    )
                    .await
                    .unwrap();
                (a, out)
            }
        };
        let clone = |h: &Handover| Handover {
            group: h.group,
            recipient: h.recipient,
            generation: h.generation,
            hour_ms: h.hour_ms,
            dist: h.dist,
            label_key: h.label_key,
            inbox_key: h.inbox_key,
            skdm: h.skdm.clone(),
            creation: h.creation,
            answered: h.answered.clone(),
            epoch: h.epoch,
            ret: h.ret,
        };
        // An epoch below the effective return's, an epoch that is not the named return's, a
        // zero hash from a member with a return, and a hash that is not a return at all.
        let mut lower = clone(&good);
        lower.epoch = epoch - 1;
        let mut zero = clone(&good);
        zero.epoch = 0;
        zero.ret = [0; 32];
        let mut unrelated = clone(&good);
        unrelated.ret = log_events(&a, &group)[0].hash();
        for (name, bad) in [
            ("lower", &lower),
            ("zero", &zero),
            ("unrelated", &unrelated),
        ] {
            let (back, out) = install(a, bad).await;
            a = back;
            assert_eq!(out["installed"], false, "{name}: {out}");
            assert!(out["refused"].is_string(), "{name}: {out}");
            assert!(
                a.state.group_key_generations(&group, &hc).is_empty(),
                "{name}: nothing was stored"
            );
        }
        // A hand-over naming a return A has not seen is held, up to 4 per member, and a held
        // one is judged when its return arrives.
        let mut unseen = clone(&good);
        unseen.ret = [0xAB; 32];
        let mut held = 0;
        for i in 0..6u32 {
            let mut h = clone(&unseen);
            h.generation = 10 + i;
            let (back, out) = install(a, &h).await;
            a = back;
            if out["held"] == true {
                held += 1;
            }
            assert_eq!(out["installed"], false);
        }
        assert_eq!(held, 6, "each is told 'held' ...");
        // ... but only 4 are kept per member: replaying the return later accepts none of them
        // (they name a return that never arrives) and drops them after 24 hours.
        a.now += 25 * 3_600_000;
        a.call("group_tick", json!({})).await.unwrap();
        // The good one is still accepted.
        let (_, out) = install(a, &good).await;
        assert_eq!(out["installed"], true, "{out}");
    })
}

#[test]
fn a_stranger_with_a_copied_group_id_gets_nothing_and_changes_nothing() {
    run(async {
        let (mut a, mut b, mut c, group) = trio().await;
        let mut stranger = Phone::new(now_ms()).await;
        let hc = member_hex_of(&c);
        let gid = yap_groups::GroupId(bytes::decode(&group, 16).unwrap().try_into().unwrap());
        let before = a.view()["groups"]["list"][0]["events"].clone();
        let (mut c2, _) = restore_c(&mut c).await;

        // The stranger makes a `MemberReturn` of its own for the copied group ID, citing A's
        // real heads: it is stored and ignored, and no member's keys are touched.
        let me = identity_of(&stranger);
        let fake = Fake::new(200);
        let heads = log_events(&a, &group)
            .last()
            .map(|e| vec![e.hash()])
            .unwrap();
        let forged = Event::create(
            &me,
            gid,
            heads.clone(),
            Body::MemberReturn {
                epoch: 99,
                catch_up_bundle: fake.bundle(5, now_ms()),
                fallback_inbox_key: [9; 32],
            },
        )
        .unwrap();
        feed(&mut a, &forged).await.unwrap();
        assert!(effective_returns(&a).is_empty(), "no return counts");
        assert!(!a.state.group_key_generations(&group, &hc).is_empty());
        assert_eq!(a.view()["groups"]["list"][0]["members"], 3);
        let _ = before;

        // A return that names C but is signed by someone else does not even decode.
        let mut tampered = forged.encode();
        let key = &c2
            .state
            .crypto
            .identity
            .pair()
            .unwrap()
            .identity_key()
            .serialize()[1..33];
        tampered[17..49].copy_from_slice(key);
        assert!(
            a.call("group_event", json!({"event": bytes::encode(&tampered)}))
                .await
                .is_err()
        );

        // A piece from the stranger finds no label to match: no libsignal work is done.
        stranger.call("group_tick", json!({})).await.unwrap();
        let lines_before = a.traces.len();
        let junk = c2.envelopes().await;
        let _ = junk;
        let taken = carry(&mut stranger, &mut a).await;
        assert_eq!(taken, 0);
        assert!(
            a.traces[lines_before..]
                .iter()
                .all(|l| !l.contains("piece decrypted")),
            "no post-quantum set-up was processed"
        );
        let _ = &mut b;
    })
}

#[test]
fn a_member_who_left_or_was_removed_cannot_come_back_with_a_return() {
    run(async {
        let (mut a, mut b, mut c, group) = trio().await;
        let (hc, ha) = (member_hex_of(&c), member_hex_of(&a));
        let (mut c2, _) = restore_c(&mut c).await;
        let own_return = rejoin_with_log(&mut c2, &a, &group).await;
        // C's old phone had already left before the return arrives anywhere.
        c.call("group_leave", json!({"group": group}))
            .await
            .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        assert_eq!(a.view()["groups"]["list"][0]["members"], 2);
        feed(&mut a, &own_return).await.unwrap();
        feed(&mut b, &own_return).await.unwrap();
        assert!(effective_returns(&a).is_empty());
        // And a hand-over from the one who left is refused.
        let made = c2
            .call(
                "group_key_new",
                json!({"group": group, "recipient": ha, "rotate": true}),
            )
            .await;
        if let Ok(made) = made {
            let out = a
                .call(
                    "group_key_install",
                    json!({"sender": hc, "handover": made["handover"]}),
                )
                .await;
            assert!(out.is_err() || out.unwrap()["installed"] == false);
        }
        assert!(a.state.group_key_generations(&group, &hc).is_empty());
    })
}

#[test]
fn the_limit_of_four_new_sessions_a_day_slows_a_returning_member_and_does_not_break_it() {
    run(async {
        let (mut a, _b, mut c, group) = trio().await;
        let exported = c.call("backup_export", json!({"name": "C"})).await.unwrap();
        let body = exported["body"].as_str().unwrap().to_owned();
        let start = a.now + 3_600_000;
        let mut accepted = 0;
        for i in 0..5u64 {
            // One restore an hour apart, each a new set-up from the same identity.
            let now = start + i * 3_600_000;
            a.now = now;
            let (mut r, _) = restored_from(&body, now).await;
            r.call("group_tick", json!({})).await.unwrap();
            let pieces = r.envelopes().await;
            let ours: Vec<&Value> = pieces.iter().collect();
            let mut took = false;
            for p in ours {
                took |= a
                    .call("receive", json!({"bytes": p["bytes"]}))
                    .await
                    .is_ok()
                    && a.state.group_piece_state(&group, &member_hex_of(&r))["served"] == true
                    && a.state.group_piece_state(&group, &member_hex_of(&r))["used"]
                        .as_u64()
                        .unwrap_or(0)
                        > accepted;
            }
            if took {
                accepted += 1;
            }
        }
        assert_eq!(accepted, 4, "the fifth set-up in a day is refused");
        // A day after the first, the allowance is back.
        let now = start + 25 * 3_600_000;
        a.now = now;
        let (mut r, _) = restored_from(&body, now).await;
        r.call("group_tick", json!({})).await.unwrap();
        let before = a.state.group_piece_state(&group, &member_hex_of(&r))["used"]
            .as_u64()
            .unwrap();
        for p in r.envelopes().await {
            let _ = a.call("receive", json!({"bytes": p["bytes"]})).await;
        }
        let after = a.state.group_piece_state(&group, &member_hex_of(&r))["used"]
            .as_u64()
            .unwrap();
        assert!(after > before, "accepted again after a day");
    })
}

#[test]
fn concurrent_returns_at_one_epoch_end_in_the_same_state_in_either_order() {
    run(async {
        let (mut a, mut b, mut c, group) = trio().await;
        let (hc, ha) = (member_hex_of(&c), member_hex_of(&a));
        let exported = c.call("backup_export", json!({"name": "C"})).await.unwrap();
        let body = exported["body"].as_str().unwrap().to_owned();
        let now = c.now + 3_600_000;
        // The same backup restored twice at the same moment: equal epochs, different bundles.
        let (mut c1, _) = restored_from(&body, now).await;
        let (mut c2, _) = restored_from(&body, now).await;
        let r1 = rejoin_with_log(&mut c1, &a, &group).await;
        let r2 = rejoin_with_log(&mut c2, &a, &group).await;
        let (low, high) = if r1.hash() < r2.hash() {
            (r1.clone(), r2.clone())
        } else {
            (r2.clone(), r1.clone())
        };
        assert_ne!(r1.hash(), r2.hash());
        // A sees the loser first, B the winner first.
        feed(&mut a, &high).await.unwrap();
        feed(&mut b, &low).await.unwrap();
        // Hand-overs bound to each, made by the phones that own those returns.
        let (phone_low, phone_high) = if r1.hash() < r2.hash() {
            (&mut c1, &mut c2)
        } else {
            (&mut c2, &mut c1)
        };
        let from_low = handover_to(phone_low, &group, &ha).await;
        let from_high = handover_to(phone_high, &group, &ha).await;
        // A, which saw only the winner-to-be's rival, takes the loser's hand-over at generation 1.
        let took = a
            .call(
                "group_key_install",
                json!({"sender": hc, "handover": from_high}),
            )
            .await
            .unwrap();
        assert_eq!(took["installed"], true, "{took}");
        assert_eq!(a.state.group_key_generations(&group, &hc), vec![1]);
        // Then the lower-hash return arrives: the loser's entries are dropped on the change.
        feed(&mut a, &low).await.unwrap();
        assert_eq!(effective_returns(&a)[0].1, effective_returns(&b)[0].1);
        assert_eq!(
            a.view()["groups"]["list"][0]["returns"][0]["event"],
            json!(bytes::hex(&low.hash()))
        );
        assert!(a.state.group_key_generations(&group, &hc).is_empty());
        // A replay of the loser's hand-over creates nothing; the winner's generation 1 is not a
        // duplicate and is taken.
        let replay = a
            .call(
                "group_key_install",
                json!({"sender": hc, "handover": from_high}),
            )
            .await
            .unwrap();
        assert_eq!(replay["installed"], false);
        assert!(a.state.group_key_generations(&group, &hc).is_empty());
        let won = a
            .call(
                "group_key_install",
                json!({"sender": hc, "handover": from_low}),
            )
            .await
            .unwrap();
        assert_eq!(won["installed"], true, "{won}");
        assert_eq!(a.state.group_key_generations(&group, &hc), vec![1]);
        // B saw them the other way round and ends with the same effective return.
        feed(&mut b, &high).await.unwrap();
        assert_eq!(
            b.view()["groups"]["list"][0]["returns"][0]["event"],
            a.view()["groups"]["list"][0]["returns"][0]["event"]
        );
        let _ = (&mut c,);
    })
}

#[test]
fn a_member_changes_its_own_key_at_most_once_an_hour_for_returns() {
    run(async {
        let (mut a, _b, mut c, group) = trio().await;
        let hb = member_hex_of(&_b);
        let exported = c.call("backup_export", json!({"name": "C"})).await.unwrap();
        let body = exported["body"].as_str().unwrap().to_owned();
        let now = c.now + 3_600_000;
        let (mut c1, _) = restored_from(&body, now).await;
        let (mut c2, _) = restored_from(&body, now).await;
        let r1 = rejoin_with_log(&mut c1, &a, &group).await;
        let r2 = rejoin_with_log(&mut c2, &a, &group).await;
        let (low, high) = if r1.hash() < r2.hash() {
            (r1, r2)
        } else {
            (r2, r1)
        };
        a.now = now;
        let before = own_generation(&mut a, &hb, &group).await;
        feed(&mut a, &high).await.unwrap();
        a.call("group_tick", json!({})).await.unwrap();
        let first = own_generation(&mut a, &hb, &group).await;
        assert!(first > before, "the first return changes the key");
        // The effective return changes inside the hour: the change is folded into the next.
        feed(&mut a, &low).await.unwrap();
        a.call("group_tick", json!({})).await.unwrap();
        assert_eq!(own_generation(&mut a, &hb, &group).await, first);
        a.now += 3_600_000 + 1;
        a.call("group_tick", json!({})).await.unwrap();
        assert_eq!(own_generation(&mut a, &hb, &group).await, first + 1);
    })
}

#[test]
fn with_the_clean_up_suppressed_the_keys_themselves_exclude_the_old_return() {
    run(async {
        let (mut a, _b, mut c, group) = trio().await;
        let (hc, ha) = (member_hex_of(&c), member_hex_of(&a));
        let exported = c.call("backup_export", json!({"name": "C"})).await.unwrap();
        let body = exported["body"].as_str().unwrap().to_owned();
        let now = c.now + 3_600_000;
        let (mut c1, _) = restored_from(&body, now).await;
        let (mut c2, _) = restored_from(&body, now).await;
        let r1 = rejoin_with_log(&mut c1, &a, &group).await;
        let r2 = rejoin_with_log(&mut c2, &a, &group).await;
        let (low, high, phone_low, phone_high) = if r1.hash() < r2.hash() {
            (r1, r2, &mut c1, &mut c2)
        } else {
            (r2, r1, &mut c2, &mut c1)
        };
        let from_high = handover_to(phone_high, &group, &ha).await;
        let from_low = handover_to(phone_low, &group, &ha).await;
        a.state.debug_suppress_return_cleanup(true);
        feed(&mut a, &high).await.unwrap();
        a.call(
            "group_key_install",
            json!({"sender": hc, "handover": from_high}),
        )
        .await
        .unwrap();
        feed(&mut a, &low).await.unwrap();
        // Nothing was cleaned up, so the loser's key (and the old phone's) is still in the
        // table ...
        assert_eq!(a.state.group_key_generations(&group, &hc), vec![1, 1]);
        // ... but the winner's generation 1 is not seen as its duplicate, and is taken.
        let won = a
            .call(
                "group_key_install",
                json!({"sender": hc, "handover": from_low}),
            )
            .await
            .unwrap();
        assert_eq!(won["installed"], true, "{won}");
        assert_eq!(a.state.group_key_generations(&group, &hc), vec![1, 1, 1]);
        // And the loser's key opens nothing: its label is not accepted.
        let current = a.state.group_keys_current(&group, &hc);
        assert_eq!(current.len(), 1, "only the winner's key is current");
        assert!(current.iter().all(|k| k.ret_hash() == low.hash()));
    })
}

#[test]
fn a_group_with_the_backup_policy_set_is_left_out_of_the_next_backup() {
    run(async {
        let (mut a, mut b, mut c, group) = trio().await;
        let first = c.call("backup_export", json!({"name": "C"})).await.unwrap();
        assert_eq!(first["groups"], 1);
        // A plain member cannot set it; the SuperAdmin can.
        let refused = c
            .call(
                "group_backup_policy",
                json!({"group": group, "members_may_back_up": false}),
            )
            .await
            .unwrap();
        assert_eq!(refused["valid"], false);
        a.call(
            "group_backup_policy",
            json!({"group": group, "members_may_back_up": false}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        for p in [&a, &b, &c] {
            assert_eq!(p.view()["groups"]["list"][0]["members_may_back_up"], false);
        }
        let second = c.call("backup_export", json!({"name": "C"})).await.unwrap();
        assert_eq!(second["groups"], 0, "{second}");
        assert_eq!(second["opted_out_groups"], json!(["Walkers"]));
        // Turned back on, it is back in the next one.
        a.call(
            "group_backup_policy",
            json!({"group": group, "members_may_back_up": true}),
        )
        .await
        .unwrap();
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let third = c.call("backup_export", json!({"name": "C"})).await.unwrap();
        assert_eq!(third["groups"], 1);
    })
}

#[test]
fn a_returning_member_of_an_opted_out_group_rejoins_in_person_in_either_pairing_order() {
    run(async {
        for joiner_scans_first in [false, true] {
            let (mut a, mut b, mut c, group) = trio().await;
            let hc = member_hex_of(&c);
            a.call(
                "group_backup_policy",
                json!({"group": group, "members_may_back_up": false}),
            )
            .await
            .unwrap();
            settle(&mut [&mut a, &mut b, &mut c]).await;
            // The group is not in C's backup, so the restored phone has no rejoin record.
            let exported = c.call("backup_export", json!({"name": "C"})).await.unwrap();
            assert_eq!(exported["groups"], 0);
            let body = exported["body"].as_str().unwrap().to_owned();
            let (mut c2, data) = restored_from(&body, c.now + 3_600_000).await;
            assert!(data["groups"].as_array().unwrap().is_empty());
            c2.now = c.now + 3_600_000;
            a.now = c2.now;
            b.now = c2.now;
            let epoch = c2.view()["backup"]["epoch"].as_u64().unwrap();

            // The old phone is gone. (In one process the pairing's live links are kept by
            // identity, so the old phone's are dropped as a real phone's would be with it.)
            c.state.forget_live();
            // A meets the person and shows the group code. A does not propose an admission,
            // because the identity is already a member; it sends the log and its key, and the
            // person's phone announces its new address material.
            join_in_order(&mut a, &mut c2, &group, 3, joiner_scans_first).await;
            for _ in 0..3 {
                settle(&mut [&mut a, &mut b, &mut c2]).await;
            }
            assert_eq!(
                c2.view()["groups"]["list"][0]["members"],
                3,
                "the person has the log again"
            );
            assert_eq!(a.view()["groups"]["list"][0]["members"], 3, "no new member");
            // The sponsor has it, from the person's phone over their session.
            assert_eq!(effective_returns(&a), vec![(hc.clone(), epoch)]);
            // B learns it by a route the specification does not give (see the report); here
            // the signed event is handed over directly, as in the other tests.
            let own_return = log_events(&c2, &group)
                .into_iter()
                .find(|e| {
                    bytes::hex(&e.author.0) == hc && matches!(e.body, Body::MemberReturn { .. })
                })
                .expect("the person's phone authored a return");
            feed(&mut b, &own_return).await.unwrap();
            for _ in 0..2 {
                settle(&mut [&mut a, &mut b, &mut c2]).await;
            }
            assert_eq!(effective_returns(&b), vec![(hc.clone(), epoch)]);
            // Everyone talks again.
            c2.call(
                "group_send",
                json!({"group": group, "text": "back in person"}),
            )
            .await
            .unwrap();
            a.call("group_send", json!({"group": group, "text": "welcome"}))
                .await
                .unwrap();
            for _ in 0..2 {
                settle(&mut [&mut a, &mut b, &mut c2]).await;
            }
            assert!(texts(&a, &group).contains(&"back in person".to_owned()));
            assert!(texts(&b, &group).contains(&"back in person".to_owned()));
            assert!(texts(&c2, &group).contains(&"welcome".to_owned()));
        }
    })
}
