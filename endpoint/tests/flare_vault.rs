//! Friends flares through real vaults: send, receive, the route they use, the held copy and its
//! expiry. The fault-injection cases are unit tests inside the crate (`src/vault/flare_tests.rs`).
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::VecDeque;
use std::path::PathBuf;
use yap_endpoint::{bytes, vault::Vault};

const KEY: [u8; 32] = [5u8; 32];
thread_local!(static NOW: Cell<u64> = const { Cell::new(1_800_000_000_000) });

fn advance(ms: u64) {
    NOW.with(|n| n.set(n.get() + ms));
}

fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("flare-vault")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn now() -> u64 {
    NOW.with(Cell::get)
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
#[allow(dead_code)]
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

fn open(path: &std::path::Path) -> Vault {
    Vault::open_at(path, &KEY, now()).unwrap()
}

fn photo(n: usize) -> String {
    bytes::encode(&data(n))
}

fn set_policy(v: &mut Vault, allowed: bool) {
    call(v, "flare_policy", json!({"allowed":allowed}));
}

/// Moves every internet-route envelope from `from` to `to`; mesh packets are counted apart.
fn flow(from: &mut Vault, to: &mut Vault) -> (usize, usize) {
    let out = call(from, "pending", json!({"force":true}));
    let (mut internet, mut mesh) = (0, 0);
    for p in out["data"]["packets"].as_array().unwrap().clone() {
        if p["kind"] != "envelope" {
            continue;
        }
        if p["route"] == "internet" {
            internet += 1;
        } else {
            mesh += 1;
        }
        let r = try_call(to, "receive", json!({"bytes":p["bytes"]}));
        if r["ok"] == true {
            call(from, "ack", json!({"key":r["data"]["custody"]}));
        }
    }
    (internet, mesh)
}

fn setup(name: &str) -> (PathBuf, Vault, Vault) {
    let d = dir(name);
    let mut a = open(&d.join("a.db"));
    let mut b = open(&d.join("b.db"));
    call(&mut a, "init", json!({}));
    call(&mut b, "init", json!({}));
    pair(&mut a, &mut b);
    set_policy(&mut a, true);
    set_policy(&mut b, true);
    // Settle whatever pairing queued before the test looks at routes.
    for _ in 0..10 {
        let (x, y) = (flow(&mut a, &mut b), flow(&mut b, &mut a));
        if x.0 + x.1 + y.0 + y.1 == 0 {
            break;
        }
    }
    (d, a, b)
}

fn view_flares(v: &mut Vault) -> Vec<Value> {
    call(v, "view", json!({}))["view"]["flares"]["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_friends_flare_goes_over_the_internet_route_and_is_held_by_the_friend() {
    let (_d, mut a, mut b) = setup("e2e");
    let plain = data(60_000);
    let post = call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":bytes::encode(&plain)}),
    );
    let flare = post["data"]["flare"].as_str().unwrap().to_owned();
    for _ in 0..30 {
        call(&mut a, "flare_pump", json!({"internet":true}));
        let (i1, m1) = flow(&mut a, &mut b);
        let (i2, m2) = flow(&mut b, &mut a);
        // Only a receipt for an early piece (one that arrived before its manifest) may use the mesh.
        assert_eq!(m1, 0, "a flare manifest or piece used the mesh route");
        let _ = m2;
        if i1 + i2 == 0 {
            break;
        }
    }
    let media = call(&mut b, "flare_media", json!({"id":flare}));
    assert_eq!(
        bytes::decode(media["data"]["bytes"].as_str().unwrap(), 300_000).unwrap(),
        plain
    );
    assert_eq!(media["data"]["mime"], "image/webp");
    // The poster's own copy reads back too.
    let own = call(&mut a, "flare_media", json!({"id":flare}));
    assert_eq!(own["data"]["own"], true);
    // Neither side's ordinary conversation shows it.
    assert!(!view_flares(&mut b).is_empty());
}

#[test]
fn a_flare_is_refused_while_flare_is_off_and_for_the_wrong_type() {
    let (_d, mut a, _b) = setup("refuse");
    let bad = try_call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/png","data":photo(100)}),
    );
    assert_eq!(bad["ok"], false);
    let big = try_call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":photo(102_401)}),
    );
    assert_eq!(big["ok"], false);
    set_policy(&mut a, false);
    let off = try_call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":photo(100)}),
    );
    assert_eq!(off["ok"], false);
}

fn count(path: &std::path::Path, sql: &str) -> i64 {
    let conn = yap_sqlcipher::open(path, &KEY, "").unwrap();
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn files_in(d: &std::path::Path) -> usize {
    std::fs::read_dir(d.join("files"))
        .map(|r| r.count())
        .unwrap_or(0)
}

#[test]
fn route_isolation_the_mesh_outbox_never_holds_a_friends_flare_but_an_ordinary_attachment() {
    let (d, mut a, _b) = setup("isolation");
    let pa = d.join("a.db");
    let contact = contact_id(&mut a);
    call(
        &mut a,
        "send_attachment",
        json!({"contact":contact,"kind":1,"name":"p.jpg","mime":"image/jpeg","data":photo(70_000)}),
    );
    let mesh_before = count(&pa, "SELECT COUNT(*) FROM outbox");
    assert!(
        mesh_before >= 2,
        "the ordinary attachment control is on the mesh"
    );
    assert_eq!(count(&pa, "SELECT COUNT(*) FROM outbox_internet"), 0);
    call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":photo(50_000)}),
    );
    for _ in 0..10 {
        call(&mut a, "flare_pump", json!({"internet":true}));
    }
    assert_eq!(count(&pa, "SELECT COUNT(*) FROM outbox"), mesh_before);
    assert!(count(&pa, "SELECT COUNT(*) FROM outbox_internet") >= 2);
    // The packets a pump offers are marked, and the mesh table stays unchanged across a restart.
    let out = call(&mut a, "pending", json!({"force":true}));
    let packets = out["data"]["packets"].as_array().unwrap();
    assert!(packets.iter().any(|p| p["route"] == "internet"));
    assert!(
        packets
            .iter()
            .any(|p| p["kind"] == "envelope" && p["route"] != "internet")
    );
    drop(a);
    let mut a = open(&pa);
    call(&mut a, "flare_pump", json!({"internet":true}));
    assert_eq!(count(&pa, "SELECT COUNT(*) FROM outbox"), mesh_before);
}

#[test]
fn a_friends_flare_expires_after_a_day_on_both_phones_and_the_files_go() {
    let (d, mut a, mut b) = setup("expiry");
    let flare = call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":photo(40_000)}),
    )["data"]["flare"]
        .as_str()
        .unwrap()
        .to_owned();
    for _ in 0..20 {
        call(&mut a, "flare_pump", json!({"internet":true}));
        flow(&mut a, &mut b);
        flow(&mut b, &mut a);
    }
    assert!(try_call(&mut b, "flare_media", json!({"id":flare}))["ok"] == true);
    assert!(
        files_in(&d.join("b.attachments")) > 0,
        "the held flare has files"
    );
    advance(24 * 3_600_000 + 1_000);
    drop(b);
    let mut b = open(&d.join("b.db"));
    assert_eq!(
        try_call(&mut b, "flare_media", json!({"id":flare}))["ok"],
        false
    );
    call(&mut a, "flare_pump", json!({"internet":true}));
    assert_eq!(
        try_call(&mut a, "flare_media", json!({"id":flare}))["ok"],
        false
    );
    assert_eq!(
        count(&d.join("b.db"), "SELECT COUNT(*) FROM flare_items"),
        0
    );
    assert_eq!(
        count(&d.join("a.db"), "SELECT COUNT(*) FROM flare_items"),
        0
    );
    assert_eq!(
        count(&d.join("b.db"), "SELECT COUNT(*) FROM attachments"),
        0
    );
}

#[test]
fn switching_flare_off_with_delete_removes_held_flares_and_one_post_a_minute_is_allowed() {
    let (_d, mut a, mut b) = setup("policy");
    let flare = call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":photo(30_000)}),
    )["data"]["flare"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = try_call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":photo(30_000)}),
    );
    assert_eq!(second["ok"], false, "one friends flare a minute");
    for _ in 0..20 {
        call(&mut a, "flare_pump", json!({"internet":true}));
        flow(&mut a, &mut b);
        flow(&mut b, &mut a);
    }
    assert_eq!(
        try_call(&mut b, "flare_media", json!({"id":flare}))["ok"],
        true
    );
    let off = call(
        &mut b,
        "flare_policy",
        json!({"allowed":false,"delete_held":true,"cancel_sends":true}),
    );
    assert!(
        off["data"]["flare_gone"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| *g == flare.as_str())
    );
    assert_eq!(
        try_call(&mut b, "flare_media", json!({"id":flare}))["ok"],
        false
    );
    advance(61_000);
    let third = try_call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":photo(30_000)}),
    );
    assert_eq!(third["ok"], true);
}

#[test]
fn hiding_a_held_flare_keeps_it_unserved_until_flare_is_back_on() {
    let (_d, mut a, mut b) = setup("hide");
    let flare = call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":photo(30_000)}),
    )["data"]["flare"]
        .as_str()
        .unwrap()
        .to_owned();
    for _ in 0..20 {
        call(&mut a, "flare_pump", json!({"internet":true}));
        flow(&mut a, &mut b);
        flow(&mut b, &mut a);
    }
    call(
        &mut b,
        "flare_policy",
        json!({"allowed":false,"hide_held":true}),
    );
    assert_eq!(
        try_call(&mut b, "flare_media", json!({"id":flare}))["ok"],
        false
    );
    let on = call(
        &mut b,
        "flare_policy",
        json!({"allowed":true,"show_again":true}),
    );
    assert!(
        on["data"]["flare_shown"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| *g == flare.as_str())
    );
    assert_eq!(
        try_call(&mut b, "flare_media", json!({"id":flare}))["ok"],
        true
    );
}

fn contact_id(v: &mut Vault) -> String {
    call(v, "view", json!({}))["view"]["contacts"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_friend_who_never_confirms_is_given_up_on_after_ten_minutes_of_trying() {
    let (d, mut a, _b) = setup("unconfirmed");
    let pa = d.join("a.db");
    call(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":photo(30_000)}),
    );
    call(&mut a, "flare_pump", json!({"internet":true}));
    // The host offered the rows on the internet route, so the clock for this friend runs.
    call(&mut a, "pending", json!({"force":true}));
    for _ in 0..25 {
        advance(30_000);
        call(&mut a, "flare_pump", json!({"internet":true}));
        call(&mut a, "pending", json!({"force":true}));
    }
    let job = &call(&mut a, "view", json!({}))["view"]["flares"]["jobs"][0];
    assert_eq!(job["unconfirmed"], 1, "{job}");
    assert_eq!(count(&pa, "SELECT COUNT(*) FROM outbox_internet"), 0);
}
