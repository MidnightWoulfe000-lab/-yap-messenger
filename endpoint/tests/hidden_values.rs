//! A friend's wake-up address (`yap-push-endpoint`) and onion address (`yap-onion`) reach friends
//! paired in person as hidden files over the existing encrypted session, the same way a changed
//! name does: never a chat message, never unread, applied and then removed by the receiver.
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use yap_endpoint::vault::Vault;

const KEY: [u8; 32] = [6u8; 32];
const PUSH: &str = "https://ntfy.example/upAbCdEf0123?up=1";

fn onion(week: &str) -> (String, String) {
    (format!("{}.onion", "q".repeat(56)), week.to_owned())
}

fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("hidden-values")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn try_call(v: &mut Vault, op: &str, args: Value) -> Value {
    serde_json::from_str(&v.execute(&json!({"op": op, "args": args}).to_string(), now())).unwrap()
}

fn call(v: &mut Vault, op: &str, args: Value) -> Value {
    let out = try_call(v, op, args);
    assert_eq!(out["ok"], true, "{op}: {out}");
    out
}

fn pair(a: &mut Vault, b: &mut Vault) {
    let qr_b = call(b, "view", json!({}))["view"]["offer"]["qr"].clone();
    let qr_a = call(a, "view", json!({}))["view"]["offer"]["qr"].clone();
    call(a, "scan", json!({"qr":qr_b,"name":"Bob"}));
    call(b, "scan", json!({"qr":qr_a,"name":"Alice"}));
    let mut to_b: VecDeque<Value> = VecDeque::new();
    let mut to_a: VecDeque<Value> = VecDeque::new();
    to_b.extend(
        call(a, "pair_tick", json!({"links":[1],"my_name":"A"}))["data"]["frames"]
            .as_array()
            .unwrap()
            .clone(),
    );
    to_a.extend(
        call(b, "pair_tick", json!({"links":[1],"my_name":"B"}))["data"]["frames"]
            .as_array()
            .unwrap()
            .clone(),
    );
    let mut n = 0;
    while !to_a.is_empty() || !to_b.is_empty() {
        n += 1;
        assert!(n < 400, "frames did not settle");
        if let Some(f) = to_b.pop_front() {
            let r = try_call(
                b,
                "link_frame",
                json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"B"}),
            );
            if r["ok"] == true {
                to_a.extend(r["data"]["frames"].as_array().unwrap().clone());
            }
        }
        if let Some(f) = to_a.pop_front() {
            let r = try_call(
                a,
                "link_frame",
                json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"A"}),
            );
            if r["ok"] == true {
                to_b.extend(r["data"]["frames"].as_array().unwrap().clone());
            }
        }
    }
}

fn deliver(from: &mut Vault, to: &mut Vault) -> usize {
    let packets: Vec<Value> = call(from, "pending", json!({"force":true}))["data"]["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "envelope")
        .cloned()
        .collect();
    let count = packets.len();
    for p in packets {
        let r = call(to, "receive", json!({"bytes":p["bytes"]}));
        call(from, "ack", json!({"key":r["data"]["custody"]}));
    }
    count
}

fn settle(a: &mut Vault, b: &mut Vault) {
    for _ in 0..4 {
        deliver(a, b);
        deliver(b, a);
        call(a, "view", json!({}));
        call(b, "view", json!({}));
    }
}

fn view(v: &mut Vault) -> Value {
    call(v, "view", json!({}))["view"].clone()
}

fn friends(v: &mut Vault) -> Vec<Value> {
    call(v, "friend_endpoints", json!({}))["data"]["friends"]
        .as_array()
        .unwrap()
        .clone()
}

fn paired(name: &str) -> (Vault, Vault) {
    let d = dir(name);
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    pair(&mut a, &mut b);
    settle(&mut a, &mut b);
    (a, b)
}

fn nothing_shown(v: &mut Vault) {
    let seen = view(v);
    assert!(
        seen["messages"].as_array().unwrap().is_empty(),
        "nothing is left in the chat: {seen}"
    );
    assert_eq!(seen["contacts"][0]["unread"], 0);
}

#[test]
fn a_wake_up_address_reaches_a_friend_without_a_message_or_unread() {
    let (mut a, mut b) = paired("push");
    assert!(friends(&mut b).is_empty());

    call(&mut a, "push_endpoint_set", json!({"url":PUSH}));
    settle(&mut a, &mut b);
    let list = friends(&mut b);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["push"], PUSH);
    nothing_shown(&mut b);
    // A's own record of the hidden file is tidied away once confirmed.
    assert!(view(&mut a)["messages"].as_array().unwrap().is_empty());

    // The same address again sends nothing.
    call(&mut a, "push_endpoint_set", json!({"url":PUSH}));
    call(&mut a, "view", json!({}));
    assert_eq!(deliver(&mut a, &mut b), 0);

    // Changing it replaces the old one.
    let newer = "https://ntfy.example/upZzZz9999";
    call(&mut a, "push_endpoint_set", json!({"url":newer}));
    settle(&mut a, &mut b);
    assert_eq!(friends(&mut b)[0]["push"], newer);
    nothing_shown(&mut b);
}

#[test]
fn turning_wake_ups_off_tells_friends_to_stop() {
    let (mut a, mut b) = paired("push-off");
    call(&mut a, "push_endpoint_set", json!({"url":PUSH}));
    settle(&mut a, &mut b);
    assert_eq!(friends(&mut b).len(), 1);

    call(&mut a, "push_endpoint_set", json!({"url":""}));
    settle(&mut a, &mut b);
    assert!(friends(&mut b).is_empty());
    nothing_shown(&mut b);

    // Clearing again, with nothing set, sends nothing.
    call(&mut a, "push_endpoint_set", json!({"url":""}));
    call(&mut a, "view", json!({}));
    assert_eq!(deliver(&mut a, &mut b), 0);
}

#[test]
fn an_onion_address_reaches_a_friend_with_its_week_and_is_replaced_weekly() {
    let (mut a, mut b) = paired("onion");
    let (addr, week) = onion("2026-W49");
    call(&mut a, "onion_set", json!({"address":addr,"week":week}));
    settle(&mut a, &mut b);
    let list = friends(&mut b);
    assert_eq!(list[0]["onion"], addr.as_str());
    assert_eq!(list[0]["onion_week"], "2026-W49");
    assert!(list[0]["onion_at"].as_u64().unwrap() > 0);
    nothing_shown(&mut b);

    let next = format!("{}.onion", "w".repeat(56));
    call(
        &mut a,
        "onion_set",
        json!({"address":next,"week":"2026-W50"}),
    );
    settle(&mut a, &mut b);
    let list = friends(&mut b);
    assert_eq!(list[0]["onion"], next.as_str());
    assert_eq!(list[0]["onion_week"], "2026-W50");

    call(&mut a, "onion_set", json!({"address":""}));
    settle(&mut a, &mut b);
    assert!(friends(&mut b).is_empty());
    nothing_shown(&mut b);
}

#[test]
fn bad_values_are_refused_when_set() {
    let (mut a, _b) = paired("bad");
    let out = try_call(
        &mut a,
        "push_endpoint_set",
        json!({"url":"http://x.example/a"}),
    );
    assert_eq!(out["ok"], false);
    let out = try_call(
        &mut a,
        "onion_set",
        json!({"address":"short.onion","week":"2026-W49"}),
    );
    assert_eq!(out["ok"], false);
    let out = try_call(
        &mut a,
        "onion_set",
        json!({"address":format!("{}.onion", "q".repeat(56)),"week":"soon"}),
    );
    assert_eq!(out["ok"], false);
}

#[test]
fn values_do_not_disturb_a_name_or_the_chat() {
    let (mut a, mut b) = paired("with-name");
    call(&mut a, "push_endpoint_set", json!({"url":PUSH}));
    call(&mut a, "profile_name_set", json!({"name":"Alice Two"}));
    let (addr, week) = onion("2026-W49");
    call(&mut a, "onion_set", json!({"address":addr,"week":week}));
    settle(&mut a, &mut b);
    assert_eq!(view(&mut b)["contacts"][0]["name"], "Alice Two");
    let list = friends(&mut b);
    assert_eq!(list[0]["push"], PUSH);
    assert_eq!(list[0]["onion"], addr.as_str());
    nothing_shown(&mut b);
}

/// The owner's two phones, 6 December 2026: wake-up address first, then the onion address set
/// again and again as the app opens and closes, with deliveries in between. The friend must end
/// up with both.
#[test]
fn an_onion_address_set_repeatedly_after_a_wake_up_address_still_arrives() {
    let (mut a, mut b) = paired("repeat");
    call(&mut a, "push_endpoint_set", json!({"url":PUSH}));
    settle(&mut a, &mut b);
    assert_eq!(friends(&mut b)[0]["push"], PUSH);

    let (addr, week) = onion("2026-W49");
    // Opened: published and told. Nothing delivered yet, then the app is closed and reopened.
    call(&mut a, "onion_set", json!({"address":addr,"week":week}));
    call(&mut a, "view", json!({}));
    call(&mut a, "onion_set", json!({"address":addr,"week":week}));
    call(&mut a, "view", json!({}));
    deliver(&mut a, &mut b);
    call(&mut b, "view", json!({}));
    call(&mut a, "onion_set", json!({"address":addr,"week":week}));
    settle(&mut a, &mut b);
    let list = friends(&mut b);
    assert_eq!(list[0]["push"], PUSH);
    assert_eq!(
        list[0]["onion"],
        addr.as_str(),
        "friend got the onion address: {list:?}"
    );
    nothing_shown(&mut b);
}

/// Values set before the phones pair (as when the app has been running and published already)
/// still reach the friend once the pairing is ready, in both directions at once.
#[test]
fn values_set_before_pairing_reach_the_friend_in_both_directions() {
    let d = dir("before-pairing");
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    let (addr_a, week) = onion("2026-W49");
    let addr_b = format!("{}.onion", "r".repeat(56));
    call(&mut a, "push_endpoint_set", json!({"url":PUSH}));
    call(&mut a, "onion_set", json!({"address":addr_a,"week":week}));
    call(
        &mut b,
        "push_endpoint_set",
        json!({"url":"https://ntfy.example/bobbob"}),
    );
    call(&mut b, "onion_set", json!({"address":addr_b,"week":week}));
    pair(&mut a, &mut b);
    settle(&mut a, &mut b);
    settle(&mut a, &mut b);
    let fa = friends(&mut a);
    let fb = friends(&mut b);
    assert_eq!(fb[0]["onion"], addr_a.as_str(), "b has a's onion: {fb:?}");
    assert_eq!(fb[0]["push"], PUSH);
    assert_eq!(fa[0]["onion"], addr_b.as_str(), "a has b's onion: {fa:?}");
    assert_eq!(fa[0]["push"], "https://ntfy.example/bobbob");
}

/// What a hidden value costs on the wire: how many envelopes, and how big each is. The internet
/// route refuses an envelope over 65,536 bytes, so every one of these must fit.
#[test]
fn a_hidden_value_travels_as_a_few_small_envelopes() {
    let (mut a, _b) = paired("sizes");
    let (addr, week) = onion("2026-W49");
    call(&mut a, "onion_set", json!({"address":addr,"week":week}));
    call(&mut a, "view", json!({}));
    let out = call(&mut a, "pending", json!({"force":true}));
    let sizes: Vec<usize> = out["data"]["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "envelope")
        .map(|p| p["bytes"].as_str().unwrap().len() * 3 / 4)
        .collect();
    eprintln!("hidden value envelope sizes: {sizes:?}");
    assert!(!sizes.is_empty());
    assert!(sizes.iter().all(|s| *s <= 65_536), "sizes: {sizes:?}");
}

/// The internet route hands envelopes over in whatever order the relays return them, and a few
/// at a time. A hidden value whose piece comes before its manifest still arrives.
#[test]
fn a_hidden_value_arrives_when_its_piece_comes_before_its_manifest() {
    let (mut a, mut b) = paired("reversed");
    let (addr, week) = onion("2026-W49");
    call(&mut a, "onion_set", json!({"address":addr,"week":week}));
    call(&mut a, "view", json!({}));
    let mut packets: Vec<Value> = call(&mut a, "pending", json!({"force":true}))["data"]["packets"]
        .as_array()
        .unwrap()
        .clone();
    packets.reverse();
    for p in packets {
        let r = call(
            &mut b,
            "receive",
            json!({"bytes":p["bytes"],"via":"internet"}),
        );
        call(
            &mut a,
            "ack",
            json!({"key":r["data"]["custody"],"via":"internet"}),
        );
        call(&mut b, "view", json!({}));
    }
    settle(&mut a, &mut b);
    assert_eq!(friends(&mut b)[0]["onion"], addr.as_str());
}

/// Chat messages flowing between the phones while the values are sent do not lose them.
#[test]
fn values_survive_chat_traffic_in_both_directions() {
    let (mut a, mut b) = paired("traffic");
    let cid_a = view(&mut a)["contacts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let cid_b = view(&mut b)["contacts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    call(&mut a, "push_endpoint_set", json!({"url":PUSH}));
    let (addr, week) = onion("2026-W49");
    call(&mut a, "onion_set", json!({"address":addr,"week":week}));
    for i in 0..3 {
        call(
            &mut a,
            "send",
            json!({"contact":cid_a,"text":format!("hi {i}")}),
        );
        call(
            &mut b,
            "send",
            json!({"contact":cid_b,"text":format!("yo {i}")}),
        );
        settle(&mut a, &mut b);
    }
    let list = friends(&mut b);
    assert_eq!(list[0]["onion"], addr.as_str(), "b has a's onion: {list:?}");
    assert_eq!(list[0]["push"], PUSH);
}
