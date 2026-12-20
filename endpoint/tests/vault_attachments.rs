//! Attachments through two real vaults: send, receive (also out of order), the size limit,
//! the profile photo sent straight after pairing, and a restart in the middle.
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use yap_endpoint::{bytes, vault::Vault};

const KEY: [u8; 32] = [5u8; 32];

fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("vault-attachments")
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

fn data(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 + 7) as u8).collect()
}

/// Pairs the two vaults over one in-memory link.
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

/// Moves every queued envelope from `from` to `to` (optionally reversed) and acknowledges custody.
fn deliver(from: &mut Vault, to: &mut Vault, reversed: bool) -> usize {
    let mut packets: Vec<Value> = call(from, "pending", json!({"force":true}))["data"]["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "envelope")
        .cloned()
        .collect();
    if reversed {
        packets.reverse();
    }
    let count = packets.len();
    for p in packets {
        let r = call(to, "receive", json!({"bytes":p["bytes"]}));
        call(from, "ack", json!({"key":r["data"]["custody"]}));
    }
    count
}

fn attachment_messages(v: &Value) -> Vec<Value> {
    v["view"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["attachment"].is_object())
        .cloned()
        .collect()
}

fn contact_id(v: &mut Vault) -> String {
    call(v, "view", json!({}))["view"]["contacts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn fetch(v: &mut Vault, id: &str) -> Vec<u8> {
    let out = call(v, "attachment_get", json!({"id":id}));
    bytes::decode(out["data"]["bytes"].as_str().unwrap(), 300_000).unwrap()
}

#[test]
fn the_profile_photo_goes_first_after_pairing_and_a_photo_round_trips() {
    let d = dir("avatar");
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    let photo = data(200_000);
    call(
        &mut a,
        "profile_photo_set",
        json!({"data":bytes::encode(&photo)}),
    );
    assert_eq!(
        call(&mut a, "profile_photo_get", json!({}))["data"]["photo"],
        bytes::encode(&photo)
    );
    pair(&mut a, &mut b);

    // The photo is already queued on A's side, and it is the only message.
    let view_a = call(&mut a, "view", json!({}));
    let sent = attachment_messages(&view_a);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["attachment"]["name"], "yap-avatar");
    assert_eq!(view_a["view"]["messages"].as_array().unwrap().len(), 1);

    assert_eq!(deliver(&mut a, &mut b, false), 5); // manifest + 4 pieces of 61,440 bytes
    let view_b = call(&mut b, "view", json!({}));
    let got = attachment_messages(&view_b);
    assert_eq!(got.len(), 1);
    let id = got[0]["attachment"]["id"].as_str().unwrap();
    assert_eq!(view_b["view"]["attachments"][id]["state"], 3);
    assert_eq!(fetch(&mut b, id), photo);

    // B had no photo: nothing was sent the other way. A photo chosen later is pushed to the
    // friend (see profile_updates.rs), so B now has the received one and its own queued one.
    assert_eq!(deliver(&mut b, &mut a, false), 5); // receipts only
    call(
        &mut b,
        "profile_photo_set",
        json!({"data":bytes::encode(&photo)}),
    );
    let after = call(&mut b, "view", json!({}));
    assert_eq!(
        attachment_messages(&after).len(),
        2,
        "the received one and the new one sent"
    );
}

#[test]
fn a_largest_photo_arrives_even_when_its_pieces_come_first_and_survives_a_restart() {
    let d = dir("large");
    let (pa, pb) = (d.join("a.db"), d.join("b.db"));
    let mut a = Vault::open(&pa, &KEY).unwrap();
    let mut b = Vault::open(&pb, &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    pair(&mut a, &mut b);
    let (ca, _) = (contact_id(&mut a), ());
    let photo = data(262_080);
    call(
        &mut a,
        "send_attachment",
        json!({"contact":ca,"kind":1,"name":"big.jpg","mime":"image/jpeg","data":bytes::encode(&photo)}),
    );
    // Reversed: the pieces reach B before the manifest does.
    deliver(&mut a, &mut b, true);
    drop(b);
    let mut b = Vault::open(&pb, &KEY).unwrap();
    let view = call(&mut b, "view", json!({}));
    let got = attachment_messages(&view);
    assert_eq!(got.len(), 1);
    let id = got[0]["attachment"]["id"].as_str().unwrap();
    assert_eq!(view["view"]["attachments"][id]["state"], 3);
    assert_eq!(fetch(&mut b, id), photo);
    // The sender can still show its own copy.
    let mine = attachment_messages(&call(&mut a, "view", json!({})));
    assert_eq!(
        fetch(&mut a, mine[0]["attachment"]["id"].as_str().unwrap()),
        photo
    );
}

#[test]
fn too_big_is_refused_and_leaves_nothing_behind() {
    let d = dir("big");
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    pair(&mut a, &mut b);
    let ca = contact_id(&mut a);
    let out = try_call(
        &mut a,
        "send_attachment",
        json!({"contact":ca,"kind":3,"name":"x","mime":"a/b","data":bytes::encode(&data(262_081))}),
    );
    assert_eq!(out["ok"], false, "{out}");
    let view = call(&mut a, "view", json!({}));
    assert!(view["view"]["attachments"].as_object().unwrap().is_empty());
    assert!(attachment_messages(&view).is_empty());
}

#[test]
fn clearing_history_removes_the_files() {
    let d = dir("clear");
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    pair(&mut a, &mut b);
    let ca = contact_id(&mut a);
    call(
        &mut a,
        "send_attachment",
        json!({"contact":ca,"kind":3,"name":"n.bin","mime":"application/octet-stream","data":bytes::encode(&data(70_000))}),
    );
    let files = d.join("a.attachments").join("files");
    assert_eq!(std::fs::read_dir(&files).unwrap().count(), 1);
    call(&mut a, "clear_history", json!({}));
    assert_eq!(std::fs::read_dir(&files).unwrap().count(), 0);
}

fn space(v: &mut Vault) -> Value {
    call(v, "attachment_limit_get", json!({}))["data"].clone()
}

#[test]
fn the_limit_starts_at_five_gigabytes_and_can_be_changed_and_kept() {
    let d = dir("limit");
    let path = d.join("a.db");
    let mut a = Vault::open(&path, &KEY).unwrap();
    call(&mut a, "init", json!({}));
    assert_eq!(space(&mut a)["limit"], 5u64 * 1024 * 1024 * 1024);
    assert_eq!(space(&mut a)["used"], 0);
    let view = call(&mut a, "view", json!({}));
    assert_eq!(
        view["view"]["attachment_space"]["limit"],
        5u64 * 1024 * 1024 * 1024
    );
    // Outside what makes sense is refused.
    for bad in [0u64, 1000, 2 * 1024 * 1024 * 1024 * 1024] {
        assert_eq!(
            try_call(&mut a, "attachment_limit_set", json!({"bytes":bad}))["ok"],
            false
        );
    }
    call(
        &mut a,
        "attachment_limit_set",
        json!({"bytes": 2_000_000u64}),
    );
    assert_eq!(space(&mut a)["limit"], 2_000_000);
    drop(a);
    let mut a = Vault::open(&path, &KEY).unwrap();
    assert_eq!(space(&mut a)["limit"], 2_000_000, "kept across a restart");
}

#[test]
fn a_full_store_refuses_to_send_and_says_so_and_a_larger_limit_lets_it_through() {
    let d = dir("full");
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    pair(&mut a, &mut b);
    let ca = contact_id(&mut a);
    call(
        &mut a,
        "attachment_limit_set",
        json!({"bytes": 1_048_576u64}),
    );
    let send = |a: &mut Vault| {
        try_call(
            a,
            "send_attachment",
            json!({"contact":ca,"kind":3,"name":"n.bin","mime":"application/octet-stream","data":bytes::encode(&data(262_080))}),
        )
    };
    for _ in 0..4 {
        assert_eq!(send(&mut a)["ok"], true);
    }
    let used = space(&mut a)["used"].as_u64().unwrap();
    assert_eq!(used, 4 * 262_144);
    // The fifth would take it past 1 MiB: refused with a plain message, and nothing is left behind.
    let out = send(&mut a);
    assert_eq!(out["ok"], false);
    assert!(
        out["error"]
            .as_str()
            .unwrap()
            .contains("attachment storage is full"),
        "{out}"
    );
    assert_eq!(space(&mut a)["used"], used);
    assert_eq!(
        attachment_messages(&call(&mut a, "view", json!({}))).len(),
        4
    );
    // A bigger limit lets it through.
    call(
        &mut a,
        "attachment_limit_set",
        json!({"bytes": 2_000_000u64}),
    );
    assert_eq!(send(&mut a)["ok"], true);
}

#[test]
fn an_incoming_attachment_that_does_not_fit_is_reported_not_kept() {
    let d = dir("incoming-full");
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    pair(&mut a, &mut b);
    let ca = contact_id(&mut a);
    call(
        &mut b,
        "attachment_limit_set",
        json!({"bytes": 1_048_576u64}),
    );
    for _ in 0..5 {
        call(
            &mut a,
            "send_attachment",
            json!({"contact":ca,"kind":3,"name":"n.bin","mime":"application/octet-stream","data":bytes::encode(&data(262_080))}),
        );
    }
    deliver(&mut a, &mut b, false);
    let view = call(&mut b, "view", json!({}));
    let got = attachment_messages(&view);
    assert_eq!(got.len(), 5, "the messages are shown");
    let states: Vec<Value> = got
        .iter()
        .map(|m| view["view"]["attachments"][m["attachment"]["id"].as_str().unwrap()].clone())
        .collect();
    let kept = states.iter().filter(|s| s["state"] == 3).count();
    let refused = states.iter().filter(|s| s["no_space"] == true).count();
    assert_eq!(kept, 4);
    assert_eq!(refused, 1, "{states:?}");
    assert_eq!(view["view"]["attachment_space"]["refused"], 1);
    assert!(space(&mut b)["used"].as_u64().unwrap() <= 1_048_576);
}

#[test]
fn deleting_one_message_or_clearing_a_chat_removes_its_files() {
    let d = dir("delete-files");
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    pair(&mut a, &mut b);
    let ca = contact_id(&mut a);
    for name in ["one.bin", "two.bin"] {
        call(
            &mut a,
            "send_attachment",
            json!({"contact":ca,"kind":3,"name":name,"mime":"application/octet-stream","data":bytes::encode(&data(70_000))}),
        );
    }
    let files = d.join("a.attachments").join("files");
    let count = || std::fs::read_dir(&files).unwrap().count();
    assert_eq!(count(), 2);
    let view = call(&mut a, "view", json!({}));
    let first = attachment_messages(&view)
        .into_iter()
        .find(|m| m["attachment"]["name"] == "one.bin")
        .unwrap();
    call(
        &mut a,
        "delete_message",
        json!({"contact":ca,"ui_id":first["ui_id"]}),
    );
    assert_eq!(count(), 1, "the deleted message's file is gone");
    assert_eq!(
        attachment_messages(&call(&mut a, "view", json!({}))).len(),
        1
    );
    call(&mut a, "clear_chat", json!({"contact":ca}));
    assert_eq!(count(), 0, "clearing the chat removes the rest");
}

/// The periodic upkeep retries a deletion the file system refused, keeps the charge meanwhile,
/// clears it once the obstruction goes (without reopening), and honours its rate limit.
#[test]
fn maintenance_retries_a_stuck_deletion_once_per_interval() {
    let d = dir("maintain");
    let mut a = Vault::open(&d.join("a.db"), &KEY).unwrap();
    let mut b = Vault::open(&d.join("b.db"), &KEY).unwrap();
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    pair(&mut a, &mut b);
    let ca = contact_id(&mut a);
    call(
        &mut a,
        "send_attachment",
        json!({"contact":ca,"kind":3,"name":"one.bin","mime":"application/octet-stream","data":bytes::encode(&data(70_000))}),
    );
    let files = d.join("a.attachments").join("files");
    let file = std::fs::read_dir(&files)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let charged = space(&mut a);
    // Nothing is deleting yet: the first call does nothing, and starts the clock.
    let idle = call(&mut a, "attachment_maintain", json!({}));
    assert_eq!(idle["data"]["ran"], false);
    assert_eq!(idle["data"]["remaining"], 0);

    // A non-empty directory where the file was makes the unlink fail.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(&file).unwrap();
    std::fs::write(file.join("child"), b"x").unwrap();
    let view = call(&mut a, "view", json!({}));
    let message = attachment_messages(&view).remove(0);
    let _ = try_call(
        &mut a,
        "delete_message",
        json!({"contact":ca,"ui_id":message["ui_id"]}),
    );
    assert!(file.exists(), "the obstruction is still there");
    assert_eq!(space(&mut a), charged, "the quota stays charged");

    // Inside the interval nothing is attempted.
    let early = call(&mut a, "attachment_maintain", json!({}));
    assert_eq!(early["data"]["ran"], false);
    assert!(early["data"]["remaining"].is_null());

    // After the interval it tries, fails to unlink, and leaves everything as it was.
    a.set_maintenance_interval(std::time::Duration::ZERO);
    let stuck = call(&mut a, "attachment_maintain", json!({}));
    assert_eq!(stuck["data"]["ran"], true);
    assert_eq!(stuck["data"]["remaining"], 1);
    assert_eq!(stuck["data"]["failed"], false);
    assert!(file.exists());
    assert_eq!(space(&mut a), charged);

    // Remove the obstruction; the next run clears the row and releases the charge, no reopen.
    std::fs::remove_dir_all(&file).unwrap();
    let done = call(&mut a, "attachment_maintain", json!({}));
    assert_eq!(done["data"]["ran"], true);
    assert_eq!(done["data"]["remaining"], 0);
    assert_ne!(space(&mut a), charged, "the charge is released");
    let after = call(&mut a, "attachment_maintain", json!({}));
    assert_eq!(after["data"]["ran"], false, "nothing left to do");
}
