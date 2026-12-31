//! Rotating address labels for one-to-one messages: hourly labels, weekly secrets, the outer
//! wrapper and the refusals around them (docs/proposals/rotating-address-labels.md, "As built").
mod common;
use common::*;
use serde_json::{Value, json};
use yap_core::envelope::Envelope;
use yap_endpoint::{bytes, labels, pairing::PublicBundle};

const HOUR: u64 = 3_600_000;
const WEEK: u64 = labels::WEEK_MS;

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

fn contact_id(p: &Phone) -> Value {
    p.view()["contacts"][0]["id"].clone()
}

fn moved(p: &mut Phone, to: u64) {
    assert!(to >= p.now, "time only moves forward");
    p.now = to;
}

fn has(p: &Phone, body: &str, mine: bool) -> bool {
    p.view()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["body"] == body && m["mine"] == mine)
}

fn delivered(p: &Phone, body: &str) -> bool {
    p.view()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["body"] == body && m["mine"] == true && m["status"] == "Delivered")
}

/// `from` sends, the envelope and the receipt cross, and the text shows as Delivered.
async fn talk(from: &mut Phone, to: &mut Phone, text: &str) {
    let id = contact_id(from);
    from.call("send", json!({"contact":id,"text":text}))
        .await
        .unwrap();
    deliver(from, to).await;
    assert!(has(to, text, false), "{text:?} arrived");
    deliver(to, from).await;
    assert!(delivered(from, text), "{text:?} was acknowledged");
}

async fn both_ways(a: &mut Phone, b: &mut Phone) {
    talk(a, b, &format!("a to b at {}", a.now)).await;
    talk(b, a, &format!("b to a at {}", b.now)).await;
}

fn secrets(p: &Phone) -> Vec<u64> {
    let state = serde_json::to_value(&p.state).unwrap();
    state["contacts"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap()["secrets"]
        .as_object()
        .unwrap()
        .keys()
        .map(|k| k.parse().unwrap())
        .collect()
}

fn header_of(raw: &Value) -> yap_core::envelope::Header {
    let bytes = bytes::decode(raw.as_str().unwrap(), 65_536).unwrap();
    Envelope::decode(&bytes).unwrap().header()
}

fn snapshot(p: &Phone) -> Value {
    serde_json::to_value(&p.state).unwrap()
}

/// The next boundary of `unit` after `now`, less `before`.
fn before_boundary(now: u64, unit: u64, before: u64) -> u64 {
    // The boundary after the next one, so that every test point is still ahead of `now`
    // whatever the wall clock says when the test runs.
    assert!(before < unit);
    ((now + unit) / unit + 1) * unit - before
}

#[test]
fn a_new_pair_exchanges_texts_and_receipts() {
    run(async {
        let (mut a, mut b) = paired().await;
        both_ways(&mut a, &mut b).await;
        // The pair secret now lives in the weekly table, and the old field is empty.
        assert_eq!(secrets(&a), secrets(&b));
        let state = snapshot(&a);
        let c = state["contacts"]
            .as_object()
            .unwrap()
            .values()
            .next()
            .unwrap();
        assert_eq!(c["pair_secret"], "");
    });
}

#[test]
fn messages_cross_an_hour_boundary() {
    run(async {
        let (mut a, mut b) = paired().await;
        let t = before_boundary(a.now, HOUR, 60_000);
        moved(&mut a, t);
        moved(&mut b, t);
        let id = contact_id(&a);
        a.call("send", json!({"contact":id,"text":"before the hour"}))
            .await
            .unwrap();
        moved(&mut a, t + 120_000);
        moved(&mut b, t + 120_000);
        deliver(&mut a, &mut b).await;
        assert!(has(&b, "before the hour", false));
        deliver(&mut b, &mut a).await;
        assert!(delivered(&a, "before the hour"));
        both_ways(&mut a, &mut b).await;
    });
}

#[test]
fn messages_cross_a_week_boundary() {
    run(async {
        let (mut a, mut b) = paired().await;
        let t = before_boundary(a.now, WEEK, 60_000);
        moved(&mut a, t);
        moved(&mut b, t);
        both_ways(&mut a, &mut b).await;
        let id = contact_id(&a);
        a.call(
            "send",
            json!({"contact":id,"text":"last minute of the week"}),
        )
        .await
        .unwrap();
        moved(&mut a, t + 120_000);
        moved(&mut b, t + 120_000);
        deliver(&mut a, &mut b).await;
        assert!(has(&b, "last minute of the week", false));
        deliver(&mut b, &mut a).await;
        assert!(delivered(&a, "last minute of the week"));
        both_ways(&mut a, &mut b).await;
        // Both weeks are held for a day or so.
        assert_eq!(secrets(&a).len(), 2);
        assert_eq!(secrets(&a), secrets(&b));
    });
}

#[test]
fn five_minutes_of_clock_skew_either_way_is_fine_across_an_hour() {
    run(async {
        for a_ahead in [true, false] {
            let (mut a, mut b) = paired().await;
            let boundary = before_boundary(a.now, HOUR, 0);
            let (ta, tb) = if a_ahead {
                (boundary + 180_000, boundary - 120_000)
            } else {
                (boundary - 120_000, boundary + 180_000)
            };
            moved(&mut a, ta);
            moved(&mut b, tb);
            both_ways(&mut a, &mut b).await;
        }
    });
}

#[test]
fn two_and_ten_weeks_without_contact_change_nothing() {
    run(async {
        for weeks in [2, 10] {
            let (mut a, mut b) = paired().await;
            both_ways(&mut a, &mut b).await;
            let t = a.now + weeks * WEEK + 3 * HOUR;
            moved(&mut a, t);
            moved(&mut b, t + 90_000);
            both_ways(&mut a, &mut b).await;
            // Each phone stepped to the current week, and at most the week just ended is kept.
            for p in [&a, &b] {
                assert!(secrets(p).contains(&labels::week_of(p.now)));
                assert!(secrets(p).len() <= 2);
            }
        }
    });
}

#[test]
fn a_weeks_secret_goes_26_hours_after_the_week_ends() {
    run(async {
        let (mut a, mut b) = paired().await;
        let week = labels::week_of(a.now) + 1;
        // Next week, so the test point is ahead of the wall clock.
        let end = (week + 1) * WEEK;
        // A message made in the last minute of the week.
        moved(&mut a, end - 60_000);
        moved(&mut b, end - 60_000);
        let id = contact_id(&a);
        a.call("send", json!({"contact":id,"text":"late"}))
            .await
            .unwrap();
        let late = a.envelopes().await;
        assert_eq!(late.len(), 1);
        // Just after the week ends, both weeks are held.
        moved(&mut b, end + 60_000);
        b.call("view", json!({})).await.unwrap();
        assert_eq!(secrets(&b), vec![week, week + 1]);
        moved(&mut b, end + 26 * HOUR - 1);
        b.call("view", json!({})).await.unwrap();
        assert_eq!(secrets(&b), vec![week, week + 1]);
        // 26 hours after, the old week's secret is gone and the late message is refused.
        moved(&mut b, end + 26 * HOUR);
        b.call("view", json!({})).await.unwrap();
        assert_eq!(secrets(&b), vec![week + 1]);
        let before = snapshot(&b);
        let refused = b.call("receive", json!({"bytes":late[0]["bytes"]})).await;
        assert!(refused.is_err());
        assert_eq!(snapshot(&b), before);
        assert!(!has(&b, "late", false));
    });
}

#[test]
fn labels_share_a_pair_direction_and_hour_and_hide_the_route_and_hint() {
    run(async {
        let (mut a, mut b) = paired().await;
        let ida = contact_id(&a);
        a.call("send", json!({"contact":ida,"text":"one"}))
            .await
            .unwrap();
        a.call("send", json!({"contact":ida,"text":"two"}))
            .await
            .unwrap();
        let first = a.envelopes().await;
        assert_eq!(first.len(), 2);
        let (h1, h2) = (header_of(&first[0]["bytes"]), header_of(&first[1]["bytes"]));
        assert_eq!(
            h1.destination, h2.destination,
            "same pair, direction and hour"
        );
        assert_ne!(
            h1.sender_hint, h2.sender_hint,
            "the hint is random each time"
        );

        // A later hour differs.
        let later = a.now + HOUR;
        moved(&mut a, later);
        a.call("send", json!({"contact":ida,"text":"three"}))
            .await
            .unwrap();
        let all = a.envelopes().await;
        let h3 = all
            .iter()
            .map(|p| header_of(&p["bytes"]))
            .find(|h| h.created_ms > h1.created_ms + HOUR / 2)
            .unwrap();
        assert_ne!(h3.destination, h1.destination);

        // The other direction differs.
        let sync = a.now;
        moved(&mut b, sync);
        deliver(&mut a, &mut b).await;
        let idb = contact_id(&b);
        b.call("send", json!({"contact":idb,"text":"back"}))
            .await
            .unwrap();
        let back = b.envelopes().await;
        let hb = back
            .iter()
            .map(|p| header_of(&p["bytes"]))
            .find(|h| h.created_ms > h1.created_ms + HOUR / 2)
            .unwrap();
        assert_ne!(hb.destination, h3.destination);

        // No route token or pairing hint appears anywhere in an envelope.
        let mut forbidden: Vec<Vec<u8>> = Vec::new();
        for p in [&a, &b] {
            let view = p.view();
            forbidden.push(bytes::decode(view["route"].as_str().unwrap(), 16).unwrap());
            for field in ["route", "hint"] {
                forbidden
                    .push(bytes::decode(view["contacts"][0][field].as_str().unwrap(), 16).unwrap());
            }
            let state = snapshot(p);
            let c = state["contacts"]
                .as_object()
                .unwrap()
                .values()
                .next()
                .unwrap();
            for side in ["local", "remote"] {
                let bundle =
                    PublicBundle::decode(&bytes::decode(c[side].as_str().unwrap(), 4096).unwrap())
                        .unwrap();
                forbidden.push(bundle.route.to_vec());
                forbidden.push(bundle.hint.to_vec());
            }
        }
        for packet in all.iter().chain(back.iter()) {
            let raw = bytes::decode(packet["bytes"].as_str().unwrap(), 65_536).unwrap();
            for token in &forbidden {
                assert_eq!(token.len(), 16);
                assert!(
                    !raw.windows(16).any(|w| w == token.as_slice()),
                    "an envelope shows a route token or pairing hint"
                );
            }
        }
    });
}

#[test]
fn a_delayed_retry_keeps_its_creation_hours_label_and_still_opens() {
    run(async {
        let (mut a, mut b) = paired().await;
        let t = before_boundary(a.now, HOUR, 10 * 60_000);
        moved(&mut a, t);
        moved(&mut b, t);
        let id = contact_id(&a);
        a.call("send", json!({"contact":id,"text":"delayed"}))
            .await
            .unwrap();
        let first = a.envelopes().await;
        let made = header_of(&first[0]["bytes"]);
        // Three hours on, the same bytes are sent again and still open.
        moved(&mut a, t + 3 * HOUR);
        moved(&mut b, t + 3 * HOUR);
        let again = a.envelopes().await;
        assert_eq!(header_of(&again[0]["bytes"]).destination, made.destination);
        deliver(&mut a, &mut b).await;
        assert!(has(&b, "delayed", false));
        deliver(&mut b, &mut a).await;
        assert!(delivered(&a, "delayed"));
    });
}

#[test]
fn tampering_with_the_creation_time_or_destination_is_refused_without_a_trace() {
    run(async {
        let (mut a, mut b) = paired().await;
        let id = contact_id(&a);
        a.call("send", json!({"contact":id,"text":"genuine"}))
            .await
            .unwrap();
        let sent = a.envelopes().await;
        let raw = bytes::decode(sent[0]["bytes"].as_str().unwrap(), 65_536).unwrap();
        b.call("view", json!({})).await.unwrap();
        let before = snapshot(&b);
        // created_ms (bytes 54..62) and expires_ms moved together: the label still matches, the
        // wrapper's associated data does not.
        let mut moved_time = raw.clone();
        moved_time[61] ^= 1;
        moved_time[69] ^= 1;
        let r = b
            .call("receive", json!({"bytes":bytes::encode(&moved_time)}))
            .await;
        assert!(r.is_err());
        assert_eq!(snapshot(&b), before);
        // Destination (22..38).
        let mut wrong_label = raw.clone();
        wrong_label[22] ^= 1;
        let r = b
            .call("receive", json!({"bytes":bytes::encode(&wrong_label)}))
            .await;
        assert!(r.is_err());
        assert_eq!(snapshot(&b), before);
        // A changed hint is part of the binding too.
        let mut wrong_hint = raw.clone();
        wrong_hint[38] ^= 1;
        let r = b
            .call("receive", json!({"bytes":bytes::encode(&wrong_hint)}))
            .await;
        assert!(r.is_err());
        assert_eq!(snapshot(&b), before);
        // The untouched envelope still arrives.
        b.call("receive", json!({"bytes":bytes::encode(&raw)}))
            .await
            .unwrap();
        assert!(has(&b, "genuine", false));
    });
}

#[test]
fn only_the_two_friends_know_their_labels_and_a_retired_friend_stops_matching() {
    run(async {
        let (mut a, mut b) = paired().await;
        let mut stranger = Phone::new(a.now).await;
        let id = contact_id(&a);
        a.call("send", json!({"contact":id,"text":"hi"}))
            .await
            .unwrap();
        let sent = a.envelopes().await;
        let known = |r: Value| r["known"] == true;
        let ask = json!({"bytes":sent[0]["bytes"]});
        assert!(known(
            b.call("group_label_known", ask.clone()).await.unwrap()
        ));
        assert!(!known(
            stranger
                .call("group_label_known", ask.clone())
                .await
                .unwrap()
        ));
        assert!(
            stranger.call("receive", ask.clone()).await.is_err(),
            "a stranger cannot take it"
        );
        // Our own mail is not ours to receive.
        assert!(!known(
            a.call("group_label_known", ask.clone()).await.unwrap()
        ));
        // After b retires a, a's mail stops matching at once.
        let idb = contact_id(&b);
        b.call("retire", json!({"contact":idb})).await.unwrap();
        assert!(!known(
            b.call("group_label_known", ask.clone()).await.unwrap()
        ));
        assert!(b.call("receive", ask).await.is_err());
    });
}

#[test]
fn expected_labels_list_what_the_friend_will_address_and_stay_in_the_window() {
    run(async {
        let (mut a, mut b) = paired().await;
        // Phones paired this week hold no secret for the week before, so early in a week the
        // window is rightly shorter. The middle of next week always has all of it.
        let t = (a.now / WEEK + 1) * WEEK + 3 * 24 * HOUR;
        moved(&mut a, t);
        moved(&mut b, t);
        let id = contact_id(&a);
        a.call("send", json!({"contact":id,"text":"hi"}))
            .await
            .unwrap();
        let sent = a.envelopes().await;
        let header = header_of(&sent[0]["bytes"]);
        let label = bytes::hex(&header.destination);
        let hour = header.created_ms / HOUR;
        let ask = |p: &Phone, since: u64, until: u64| -> Vec<(String, u64)> {
            let data = p.state.expected_labels(since, until, p.now).unwrap();
            data["labels"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| {
                    (
                        l["label"].as_str().unwrap().to_owned(),
                        l["hour"].as_u64().unwrap(),
                    )
                })
                .collect()
        };
        // The receiver expects the label the sender used for that hour; the sender does not.
        let mine = ask(&b, 0, u64::MAX);
        assert!(mine.contains(&(label.clone(), hour)));
        assert!(!ask(&a, 0, u64::MAX).contains(&(label.clone(), hour)));
        // At most 25 hours back and 1 hour ahead: 27 hours, one friend.
        assert_eq!(mine.len(), 27);
        assert!(mine.iter().all(|(l, _)| l.len() == 32));
        let hours: Vec<u64> = mine.iter().map(|(_, h)| *h).collect();
        assert_eq!(*hours.iter().min().unwrap(), b.now / HOUR - 25);
        assert_eq!(*hours.iter().max().unwrap(), b.now / HOUR + 1);
        // `since` and `until` narrow it; a range wholly in the future gives nothing.
        let now_hour = b.now / HOUR;
        assert_eq!(ask(&b, b.now, b.now).len(), 1);
        assert_eq!(ask(&b, now_hour * HOUR, (now_hour + 1) * HOUR).len(), 2);
        assert!(ask(&b, b.now + 5 * HOUR, u64::MAX).is_empty());
        // The same through the operation the host calls.
        let viaop = b
            .call("expected_labels", json!({"since":b.now,"until":b.now}))
            .await
            .unwrap();
        assert_eq!(viaop["labels"].as_array().unwrap().len(), 1);
        // A retired friend is no longer expected.
        let idb = contact_id(&b);
        b.call("retire", json!({"contact":idb})).await.unwrap();
        assert!(ask(&b, 0, u64::MAX).is_empty());
    });
}
