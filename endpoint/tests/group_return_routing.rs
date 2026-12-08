//! How a restored phone is reached and how it bootstraps (profile backup specification 10.3.1,
//! 10.3.2 and 10.3.4 "which inner messages are accepted", version 1.6), through three real
//! engines. Protocol data passes between the phones **only as the envelopes they emit**: the
//! harness never feeds a log, a return or a hand-over to the restored phone.
//!
//! * the answer goes to the saved key, on every path, with controls that fail for their own reason;
//! * the full log arrives while the group is still `returning`, and the group is promoted;
//! * what a returning group reads is limited, and the first payload carries zero heads.
mod common;
use common::flow::*;
use common::groups_kit::*;
use common::*;
use serde_json::json;
use std::collections::HashSet;
use yap_core::envelope::Envelope;
use yap_endpoint::backup::body::Body as Ybk;
use yap_endpoint::{bytes, pieces::piece_label};

fn label_of(key: &[u8; 32], sender: &[u8; 32], now: u64) -> [u8; 16] {
    piece_label(key, sender, yap_core::outer::hour_of(now))
}

fn member_bytes(p: &Phone) -> [u8; 32] {
    identity_of(p).key().0
}

fn decoded(body: &str) -> Ybk {
    Ybk::decode(&bytes::decode(body, 4_000_000).unwrap())
        .unwrap()
        .body
}

fn encoded(body: &Ybk) -> String {
    bytes::encode(&body.encode().unwrap())
}

fn saved_key(body: &str) -> [u8; 32] {
    decoded(body).groups[0].own_fallback
}

/// Every envelope this phone holds, as raw bytes.
async fn held(p: &mut Phone) -> HashSet<Vec<u8>> {
    p.envelopes()
        .await
        .iter()
        .map(|e| bytes::decode(e["bytes"].as_str().unwrap(), 200_000).unwrap())
        .collect()
}

/// The envelopes this phone has made since `before`.
async fn since(p: &mut Phone, before: &HashSet<Vec<u8>>) -> Vec<Vec<u8>> {
    let mut now = held(p).await;
    now.retain(|e| !before.contains(e));
    now.into_iter().collect()
}

fn dest(raw: &[u8]) -> [u8; 16] {
    Envelope::decode(raw).unwrap().header().destination
}

async fn give(raw: &[u8], to: &mut Phone) -> bool {
    to.call("receive", json!({"bytes": bytes::encode(raw)}))
        .await
        .is_ok()
}

async fn give_all(raws: &[Vec<u8>], to: &mut Phone) -> usize {
    let mut taken = 0;
    for r in raws {
        if give(r, to).await {
            taken += 1;
        }
    }
    taken
}

/// Moves what the engine queued directly (a test switch, not an operation) into the phone's
/// outbox, as `Phone::call` does after an operation.
fn collect(p: &mut Phone) {
    for n in p.state.take_new_outbox() {
        p.outbox.insert(n.key, n.bytes);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// B has a current inbox for the old phone (it received a hand-over from it).
    KnowsCurrent,
    /// B has never received a hand-over from the old phone.
    NeverReceived,
    /// A test-only receiver that does not install the saved key as the old fallback.
    NoSavedKey,
    /// A non-zero wrong saved key, in a body that is validly resealed.
    WrongKey,
    /// A test-only responder that addresses the answer to the newest current inbox only.
    CurrentOnly,
}

struct First {
    /// Answers B emitted under the label of the key B's log gives for C.
    under_real: usize,
    /// Answers B emitted under the label of the key the backup carried.
    under_saved: usize,
    /// How many of B's new envelopes C2 could match and read.
    taken: usize,
    a: Phone,
    c2: Phone,
    b: Phone,
    group: String,
    real: [u8; 32],
    body: String,
    /// The pieces C2 made when it first asked (one to each rendezvous member).
    first_payloads: Vec<Vec<u8>>,
}

/// C2 asks the rendezvous members, only B hears it, B answers, and the answer is carried back.
async fn first_answer(mode: Mode) -> First {
    let (a, mut b, mut c, group) = trio().await;
    let hc = member_hex_of(&c);
    let (c2, body) = restore_c(&mut c).await;
    let real = saved_key(&body);
    let (mut c2, saved, body) = if mode == Mode::WrongKey {
        let mut changed = decoded(&body);
        changed.groups[0].own_fallback = [0x42; 32];
        let wrong = encoded(&changed);
        let (mut fresh, _) = restored_from(&wrong, c2.now).await;
        fresh.now = c2.now;
        (fresh, [0x42; 32], wrong)
    } else {
        (c2, real, body)
    };
    b.now = c2.now;
    match mode {
        Mode::NeverReceived => b.state.debug_forget_current_inbox(&group, &hc),
        Mode::NoSavedKey => c2.state.debug_no_saved_key(true),
        Mode::CurrentOnly => b.state.debug_answer_to_current_only(true),
        _ => {}
    }
    let hb = member_bytes(&b);
    c2.call("group_tick", json!({})).await.unwrap();
    let before_b = held(&mut b).await;
    let first_payloads: Vec<Vec<u8>> = held(&mut c2).await.into_iter().collect();
    for raw in &first_payloads {
        give(raw, &mut b).await;
    }
    let made = since(&mut b, &before_b).await;
    let under_real = made
        .iter()
        .filter(|e| dest(e) == label_of(&real, &hb, b.now))
        .count();
    let under_saved = made
        .iter()
        .filter(|e| dest(e) == label_of(&saved, &hb, b.now))
        .count();
    let taken = give_all(&made, &mut c2).await;
    First {
        under_real,
        under_saved,
        taken,
        a,
        c2,
        b,
        group,
        real,
        body,
        first_payloads,
    }
}

#[test]
fn the_answer_goes_to_the_saved_key_and_each_control_fails_for_its_own_reason() {
    run(async {
        // The positive routes: B knows a current inbox for the old phone, and B never did.
        for mode in [Mode::KnowsCurrent, Mode::NeverReceived] {
            let r = first_answer(mode).await;
            assert_eq!(r.under_real, 1, "{mode:?}: one answer, to the saved key");
            assert!(r.taken >= 1, "{mode:?}: C2 finds and opens it");
            assert_eq!(
                r.c2.view()["backup"]["returning"][0]["answered"],
                1,
                "{mode:?}"
            );
        }
        // Control 1: the saved key is not installed. The answer is emitted to the right label
        // (B's first answer, before any retry) and C2 cannot match it.
        let r = first_answer(Mode::NoSavedKey).await;
        assert_eq!(r.under_real, 1, "no saved key: the answer is emitted");
        assert_eq!(r.taken, 0, "no saved key: C2 cannot match or open it");
        // Control 2: a non-zero wrong saved key in a valid, resealed body. B addresses the key its
        // log gives, which C2 does not hold, so C2 cannot match it either. (Removing the field
        // would stop at parsing, not at routing, and is not a control.)
        let r = first_answer(Mode::WrongKey).await;
        assert_eq!(
            r.under_real, 1,
            "wrong key: the answer goes to the real key"
        );
        assert_eq!(r.under_saved, 0);
        assert_eq!(r.taken, 0, "wrong key: C2 cannot match or open it");
        // Control 3: the responder addresses its answer to the newest current inbox only, with no
        // fallback copy, while C2 lacks that key.
        let r = first_answer(Mode::CurrentOnly).await;
        assert_eq!(
            r.under_real, 0,
            "current only: nothing goes to the fallback"
        );
        assert_eq!(r.taken, 0, "current only: the answer is not found at C2");
    })
}

#[test]
fn replays_resends_and_the_generic_path_go_to_the_fallback_inbox() {
    run(async {
        let mut r = first_answer(Mode::KnowsCurrent).await;
        let hc = member_hex_of(&r.c2);
        let (hb, hcb) = (member_bytes(&r.b), member_bytes(&r.c2));
        // (2) The saved-answer replay: an exact repeat of the first payload an hour later is
        // answered from the saved record, to the fallback inbox, once, and not to a current inbox.
        let inbox_b = decoded(&r.body).groups[0]
            .rendezvous
            .iter()
            .find(|m| m.member[1..] == hb)
            .unwrap()
            .inbox;
        let first_payloads: Vec<Vec<u8>> = r
            .first_payloads
            .iter()
            .filter(|e| dest(e) == label_of(&inbox_b, &hcb, r.c2.now))
            .cloned()
            .collect();
        assert_eq!(first_payloads.len(), 1, "C2's first payload to B");
        r.b.now += 61 * 60_000;
        let before = held(&mut r.b).await;
        for raw in &first_payloads {
            give(raw, &mut r.b).await;
        }
        let made = since(&mut r.b, &before).await;
        assert_eq!(made.len(), 1, "one replayed answer, no second copy");
        assert_eq!(dest(&made[0]), label_of(&r.real, &hb, r.b.now));
        // The same again after a restart of the responder.
        r.b.restart();
        r.b.now += 61 * 60_000;
        let before = held(&mut r.b).await;
        for raw in &first_payloads {
            give(raw, &mut r.b).await;
        }
        let made = since(&mut r.b, &before).await;
        assert_eq!(made.len(), 1);
        assert_eq!(dest(&made[0]), label_of(&r.real, &hb, r.b.now));
        // (6) The generic path every pre-application piece passes through, `queue_session_message`,
        // while B owes C2 its first message: it goes to the fallback inbox as well. The control
        // switch lets it go to the current inbox, which shows the assertion can fail.
        let before = held(&mut r.b).await;
        r.b.state
            .debug_queue_session_probe(&r.group, &hc, r.b.now)
            .await
            .unwrap();
        collect(&mut r.b);
        let made = since(&mut r.b, &before).await;
        assert_eq!(made.len(), 1);
        assert_eq!(
            dest(&made[0]),
            label_of(&r.real, &hb, r.b.now),
            "while owed"
        );
        r.b.state.debug_answer_to_current_only(true);
        let before = held(&mut r.b).await;
        r.b.state
            .debug_queue_session_probe(&r.group, &hc, r.b.now)
            .await
            .unwrap();
        collect(&mut r.b);
        let made = since(&mut r.b, &before).await;
        assert_ne!(
            dest(&made[0]),
            label_of(&r.real, &hb, r.b.now),
            "the control goes to the current inbox"
        );
        // (4) C2's own set-up and each resend go to the rendezvous member's saved fallback key.
        let mut r2 = first_answer(Mode::CurrentOnly).await; // C2's answer was never read
        let (hb, hcb) = (member_bytes(&r2.b), member_bytes(&r2.c2));
        let inbox_b = decoded(&r2.body).groups[0]
            .rendezvous
            .iter()
            .find(|m| m.member[1..] == hb)
            .unwrap()
            .inbox;
        r2.c2.now += 61 * 60_000;
        let before = held(&mut r2.c2).await;
        r2.c2.call("group_tick", json!({})).await.unwrap();
        let resent = since(&mut r2.c2, &before).await;
        assert!(
            resent
                .iter()
                .any(|e| dest(e) == label_of(&inbox_b, &hcb, r2.c2.now)),
            "the resend to B goes to B's saved fallback key"
        );
        let _ = r2.a;
    })
}

#[test]
fn a_returning_group_reads_only_answers_and_log_pieces_from_sessions_it_opened() {
    run(async {
        let mut r = first_answer(Mode::KnowsCurrent).await;
        let hc = member_hex_of(&r.c2);
        let (hb, ha) = (member_hex_of(&r.b), member_hex_of(&r.a));
        // The zero-head first payload: 1,792 bytes, count 0, read by the rendezvous member.
        assert!(
            r.b.traces
                .iter()
                .any(|t| t.contains("piece decrypted") && t.contains("1792 bytes, session type 3")),
            "{:?}",
            r.b.traces
        );
        assert!(
            r.b.traces
                .iter()
                .any(|t| t.contains("their bundle and 0 head(s) read")),
            "no saved head is sent"
        );
        // A set-up from a saved rendezvous member while `returning` is refused before any work:
        // it would be a session the phone did not open.
        for who in [&mut r.b, &mut r.a] {
            who.call(
                "group_catchup_open",
                json!({"group": r.group, "member": hc}),
            )
            .await
            .unwrap();
        }
        let (b_made, a_made) = (r.b.envelopes().await, r.a.envelopes().await);
        let mut taken = 0;
        for p in b_made.iter().chain(a_made.iter()) {
            let raw = bytes::decode(p["bytes"].as_str().unwrap(), 200_000).unwrap();
            // Only the newest set-ups matter; the older ones were refused or read before.
            if r.c2
                .call("receive", json!({"bytes": bytes::encode(&raw)}))
                .await
                .is_ok()
            {
                taken += 1;
            }
        }
        let _ = taken;
        assert!(
            r.c2.traces
                .iter()
                .any(|t| t.contains("a set-up is not accepted while the group is returning")),
            "a set-up is refused while returning"
        );
        assert_eq!(r.c2.state.group_piece_state(&r.group, &hb)["served"], false);
        assert_eq!(r.c2.state.group_piece_state(&r.group, &ha)["served"], false);
        assert!(
            r.c2.view()["backup"]["returning"].as_array().unwrap().len() == 1,
            "still returning"
        );
    })
}

/// C2 asks B, B answers, C2 sends its return, B applies it and sends the full log and its
/// hand-over. Returns what B emitted after applying the return.
async fn bootstrap(answers_only: bool) -> (Phone, Phone, String, Vec<Vec<u8>>) {
    let (_a, mut b, mut c, group) = trio().await;
    let (mut c2, _) = restore_c(&mut c).await;
    b.now = c2.now;
    if answers_only {
        c2.state.debug_answers_only_while_returning(true);
    }
    c2.call("group_tick", json!({})).await.unwrap();
    for raw in held(&mut c2).await {
        give(&raw, &mut b).await;
    }
    // B's answer reaches C2, which sends its return over the established session.
    carry(&mut b, &mut c2).await;
    let before = held(&mut b).await;
    carry(&mut c2, &mut b).await;
    let made = since(&mut b, &before).await;
    (c2, b, group, made)
}

#[test]
fn the_full_log_arrives_while_returning_and_the_group_is_promoted() {
    run(async {
        let (mut c2, mut b, group, made) = bootstrap(false).await;
        let hb = member_hex_of(&b);
        assert!(
            made.len() >= 2,
            "the full log spans several pieces, with a hand-over: {} envelope(s)",
            made.len()
        );
        assert!(c2.state.group_log_rows().unwrap().is_empty(), "no log yet");
        // The phone restarts part-way, then every piece is read while the group is `returning`.
        c2.restart();
        let taken = give_all(&made, &mut c2).await;
        assert_eq!(taken, made.len(), "every piece is accepted while returning");
        assert!(
            !c2.view()["backup"]["returning"]
                .as_array()
                .unwrap()
                .is_empty(),
            "not promoted until the next tick"
        );
        assert!(
            !c2.state.group_log_rows().unwrap().is_empty(),
            "a pending log"
        );
        // The hand-over that arrived before the log was complete is held, not applied.
        assert!(c2.state.group_key_generations(&group, &hb).is_empty());
        // Promotion, then the held hand-over is applied and the keys are exchanged.
        for _ in 0..4 {
            round(&mut [&mut c2, &mut b]).await;
        }
        assert!(
            c2.view()["backup"]["returning"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(!c2.state.group_key_generations(&group, &hb).is_empty());
        assert!(
            !b.state
                .group_key_generations(&group, &member_hex_of(&c2))
                .is_empty()
        );
        c2.call("group_send", json!({"group": group, "text": "back"}))
            .await
            .unwrap();
        for _ in 0..3 {
            round(&mut [&mut c2, &mut b]).await;
        }
        assert!(texts(&b, &group).contains(&"back".to_owned()));
    })
}

#[test]
fn with_v1_5s_answers_only_rule_the_log_is_never_read_and_the_group_never_promotes() {
    run(async {
        let (mut c2, mut b, group, made) = bootstrap(true).await;
        let _ = give_all(&made, &mut c2).await;
        for _ in 0..4 {
            round(&mut [&mut c2, &mut b]).await;
        }
        assert!(
            c2.state.group_log_rows().unwrap().is_empty(),
            "the first log piece is refused: the blocker the rule caused"
        );
        assert!(
            !c2.view()["backup"]["returning"]
                .as_array()
                .unwrap()
                .is_empty(),
            "so it can never reach promotion"
        );
        let _ = group;
    })
}
