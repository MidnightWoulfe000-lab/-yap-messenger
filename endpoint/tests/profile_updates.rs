//! A changed profile photo or name reaches friends who are already paired. Both travel as hidden
//! files over the existing encrypted session: neither is a chat message or counts as unread.
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use yap_endpoint::{bytes, vault::Vault};

const KEY: [u8; 32] = [5u8; 32];

fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("profile-updates")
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

fn data(n: usize, salt: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 + 7 + salt) as u8).collect()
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

/// Moves every queued envelope from `from` to `to` and acknowledges custody.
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

/// Runs both directions a few times so manifests, pieces and receipts all arrive.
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

fn avatar_messages(v: &Value) -> Vec<Value> {
    v["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["attachment"]["name"] == "yap-avatar")
        .cloned()
        .collect()
}

fn fetch(v: &mut Vault, id: &str) -> Vec<u8> {
    let out = call(v, "attachment_get", json!({"id":id}));
    bytes::decode(out["data"]["bytes"].as_str().unwrap(), 300_000).unwrap()
}

fn photo_set(v: &mut Vault, photo: &[u8]) {
    call(v, "profile_photo_set", json!({"data":bytes::encode(photo)}));
}

fn pair_with_photo(name: &str, photo: Option<&[u8]>) -> (Vault, Vault) {
    let d = dir(name);
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    if let Some(p) = photo {
        photo_set(&mut a, p);
    }
    pair(&mut a, &mut b);
    settle(&mut a, &mut b);
    (a, b)
}

/// The one avatar a friend holds, as the bytes of the photo they would show.
fn shown_photo(v: &mut Vault) -> Option<Vec<u8>> {
    let view = view(v);
    let mut list = avatar_messages(&view)
        .into_iter()
        .filter(|m| m["mine"] == false);
    let newest = list.next_back()?;
    Some(fetch(v, newest["attachment"]["id"].as_str().unwrap()))
}

#[test]
fn a_photo_changed_after_pairing_reaches_the_friend_and_replaces_the_old_one() {
    let (first, second) = (data(30_000, 0), data(20_000, 9));
    let (mut a, mut b) = pair_with_photo("changed", Some(&first));
    assert_eq!(shown_photo(&mut b), Some(first.clone()));

    photo_set(&mut a, &second);
    settle(&mut a, &mut b);
    assert_eq!(shown_photo(&mut b), Some(second.clone()));

    // The old photo is gone from the chat store: one avatar, nothing shown as a message, no unread.
    let seen = view(&mut b);
    assert_eq!(avatar_messages(&seen).len(), 1);
    assert_eq!(seen["contacts"][0]["unread"], 0);
    // A's own record of what it sent is tidied away once confirmed.
    assert_eq!(avatar_messages(&view(&mut a)).len(), 0);

    // The same photo set again is not sent again.
    photo_set(&mut a, &second);
    assert_eq!(deliver_count_after_view(&mut a), 0);
}

fn deliver_count_after_view(a: &mut Vault) -> usize {
    call(a, "view", json!({}));
    call(a, "pending", json!({"force":true}))["data"]["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "envelope")
        .count()
}

#[test]
fn a_photo_chosen_after_pairing_with_none_before_reaches_the_friend() {
    let (mut a, mut b) = pair_with_photo("late", None);
    assert_eq!(shown_photo(&mut b), None);
    let photo = data(25_000, 3);
    photo_set(&mut a, &photo);
    settle(&mut a, &mut b);
    assert_eq!(shown_photo(&mut b), Some(photo));
    assert_eq!(view(&mut b)["contacts"][0]["unread"], 0);
}

#[test]
fn a_removed_photo_is_removed_from_the_friends_phone_and_leaves_no_message() {
    let (mut a, mut b) = pair_with_photo("removed", Some(&data(30_000, 1)));
    assert!(shown_photo(&mut b).is_some());

    call(&mut a, "profile_photo_set", json!({}));
    settle(&mut a, &mut b);
    assert_eq!(shown_photo(&mut b), None);
    let seen = view(&mut b);
    assert!(
        seen["messages"].as_array().unwrap().is_empty(),
        "nothing is left in the chat: {seen}"
    );
    assert_eq!(seen["contacts"][0]["unread"], 0);

    // Removing it again, with nothing to remove, sends nothing.
    assert_eq!(deliver_count_after_view(&mut a), 0);
}

#[test]
fn a_photo_in_flight_does_not_show_a_hidden_file_in_the_chat() {
    let (mut a, mut b) = pair_with_photo("flight", Some(&data(30_000, 1)));
    call(&mut a, "profile_photo_set", json!({}));
    call(&mut a, "view", json!({}));
    // Only the first envelope (the manifest) arrives: it must not appear as a message.
    let packets: Vec<Value> = call(&mut a, "pending", json!({"force":true}))["data"]["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "envelope")
        .cloned()
        .collect();
    assert!(!packets.is_empty());
    for p in packets {
        call(&mut b, "receive", json!({"bytes":p["bytes"]}));
    }
    let seen = view(&mut b);
    assert!(
        seen["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["attachment"]["name"] != "yap-avatar-clear")
    );
    assert_eq!(seen["contacts"][0]["unread"], 0);
}

#[test]
fn a_changed_name_reaches_existing_friends_without_a_message_or_unread() {
    let (mut a, mut b) = pair_with_photo("name", None);
    assert_eq!(view(&mut b)["contacts"][0]["name"], "Alice");

    call(&mut a, "profile_name_set", json!({"name":"Alice  Renamed"}));
    settle(&mut a, &mut b);
    let seen = view(&mut b);
    assert_eq!(seen["contacts"][0]["name"], "Alice  Renamed");
    assert!(seen["messages"].as_array().unwrap().is_empty());
    assert_eq!(seen["contacts"][0]["unread"], 0);

    // A newer change replaces it; control characters and length are cleaned like a pairing name.
    let long = format!("Zed\u{7}{}", "x".repeat(60));
    call(&mut a, "profile_name_set", json!({"name":long}));
    settle(&mut a, &mut b);
    let name = view(&mut b)["contacts"][0]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(name.chars().count(), 32);
    assert!(name.starts_with("Zedxxx") && !name.chars().any(|c| c.is_control()));
    assert!(view(&mut b)["messages"].as_array().unwrap().is_empty());
}

#[test]
fn a_name_set_before_pairing_is_not_sent_again_to_a_new_friend() {
    let d = dir("fresh");
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    call(&mut a, "profile_name_set", json!({"name":"A"}));
    pair(&mut a, &mut b);
    settle(&mut a, &mut b);
    assert!(view(&mut a)["messages"].as_array().unwrap().is_empty());
    assert!(view(&mut b)["messages"].as_array().unwrap().is_empty());
    assert_eq!(deliver_count_after_view(&mut a), 0);
}
