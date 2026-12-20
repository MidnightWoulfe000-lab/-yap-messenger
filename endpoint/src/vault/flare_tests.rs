//! Fault-injection tests for friends flares: crashes at every point of the admission, a failing
//! rename, a failing ownership lookup and an unlink that cannot finish. They live in the crate because
//! the hooks exist only in test builds.
use super::flare::ITEM_DELETING;
use super::*;
use std::collections::VecDeque;
use std::fs;

const KEY: [u8; 32] = [9u8; 32];
const T0: u64 = 1_800_000_000_000;

fn dir(name: &str) -> std::path::PathBuf {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("flare-faults")
        .join(name);
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn run(v: &mut Vault, op: &str, args: Value, now: u64) -> Value {
    serde_json::from_str(&v.execute(&json!({"op": op, "args": args}).to_string(), now)).unwrap()
}

fn ok(v: &mut Vault, op: &str, args: Value, now: u64) -> Value {
    let out = run(v, op, args, now);
    assert_eq!(out["ok"], true, "{op}: {out}");
    out
}

fn pair(a: &mut Vault, b: &mut Vault) {
    let qr_b = ok(b, "view", json!({}), T0)["view"]["offer"]["qr"].clone();
    let qr_a = ok(a, "view", json!({}), T0)["view"]["offer"]["qr"].clone();
    ok(a, "scan", json!({"qr":qr_b,"name":"Bob"}), T0);
    ok(b, "scan", json!({"qr":qr_a,"name":"Alice"}), T0);
    let mut to_b: VecDeque<Value> = VecDeque::new();
    let mut to_a: VecDeque<Value> = VecDeque::new();
    to_b.extend(
        ok(a, "pair_tick", json!({"links":[1],"my_name":"A"}), T0)["data"]["frames"]
            .as_array()
            .unwrap()
            .clone(),
    );
    to_a.extend(
        ok(b, "pair_tick", json!({"links":[1],"my_name":"B"}), T0)["data"]["frames"]
            .as_array()
            .unwrap()
            .clone(),
    );
    let mut n = 0;
    while !to_a.is_empty() || !to_b.is_empty() {
        n += 1;
        assert!(n < 400);
        if let Some(f) = to_b.pop_front() {
            let r = run(
                b,
                "link_frame",
                json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"B"}),
                T0,
            );
            if r["ok"] == true {
                to_a.extend(r["data"]["frames"].as_array().unwrap().clone());
            }
        }
        if let Some(f) = to_a.pop_front() {
            let r = run(
                a,
                "link_frame",
                json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"A"}),
                T0,
            );
            if r["ok"] == true {
                to_b.extend(r["data"]["frames"].as_array().unwrap().clone());
            }
        }
    }
}

struct Pair {
    d: std::path::PathBuf,
    a: Vault,
    b: Vault,
    flare: String,
}

fn row_count(v: &Vault, table: &str) -> i64 {
    v.store
        .conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

fn files(d: &std::path::Path, db: &str) -> usize {
    fs::read_dir(d.join(db).with_extension("attachments").join("files"))
        .map(|r| r.count())
        .unwrap_or(0)
}

/// Two paired vaults with Flare on; A has posted a photo that B has not yet received.
fn posted(name: &str, size: usize) -> Pair {
    let d = dir(name);
    let mut a = Vault::open_at(&d.join("a.db"), &KEY, T0).unwrap();
    let mut b = Vault::open_at(&d.join("b.db"), &KEY, T0).unwrap();
    ok(&mut a, "init", json!({}), T0);
    ok(&mut b, "init", json!({}), T0);
    pair(&mut a, &mut b);
    for v in [&mut a, &mut b] {
        ok(v, "flare_policy", json!({"allowed":true}), T0);
    }
    let data: Vec<u8> = (0..size).map(|i| (i * 7 + 3) as u8).collect();
    let flare = ok(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":bytes::encode(&data)}),
        T0,
    )["data"]["flare"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&mut a, "flare_pump", json!({"internet":true}), T0);
    Pair { d, a, b, flare }
}

/// A's queued packets handed to B one by one; stops at the first failed receive (the crash).
fn hand_over(p: &mut Pair, now: u64) -> bool {
    let out = ok(&mut p.a, "pending", json!({"force":true}), now);
    for pk in out["data"]["packets"].as_array().unwrap().clone() {
        if pk["kind"] != "envelope" || pk["route"] != "internet" {
            continue;
        }
        let r = run(&mut p.b, "receive", json!({"bytes":pk["bytes"]}), now);
        if r["ok"] != true {
            return false;
        }
        ok(&mut p.a, "ack", json!({"key":r["data"]["custody"]}), now);
    }
    true
}

fn reopen_b(p: &mut Pair, now: u64) {
    let path = p.d.join("b.db");
    let old = std::mem::replace(&mut p.b, Vault::open_at(&path, &KEY, now).unwrap());
    drop(old);
    // `replace` opened the second connection while the first was alive; the first is dropped now.
    p.b = Vault::open_at(&path, &KEY, now).unwrap();
}

fn flare_state(v: &Vault, hex: &str) -> Option<i64> {
    let id = id_of(hex).unwrap();
    v.store
        .conn
        .query_row(
            "SELECT state FROM flare_items WHERE attachment_id = ?1",
            [&id[..]],
            |r| r.get(0),
        )
        .ok()
}

/// After any crash and a reopen: nothing is half-held. Every store row is a live flare row's, no
/// flare row is left pending or deleting, and no file is without a row.
fn assert_tidy(v: &Vault, d: &std::path::Path) {
    assert_eq!(
        row_count(v, "flare_items WHERE state != 1"),
        0,
        "a flare row is left half-done"
    );
    assert_eq!(
        row_count(v, "attachments"),
        row_count(v, "flare_items"),
        "a store row has no flare row, or the other way round"
    );
    if row_count(v, "attachments") == 0 {
        assert_eq!(files(d, "b.db"), 0, "files left behind");
    }
}

#[test]
fn a_crash_at_every_point_of_admission_leaves_nothing_half_held_and_a_resend_finishes() {
    for point in ["intent", "admit", "range", "publish", "committed"] {
        let mut p = posted(&format!("crash-{point}"), 70_000);
        p.b.hooks.crash = Some(point.to_owned());
        assert!(!hand_over(&mut p, T0), "{point} was not reached");
        reopen_b(&mut p, T0);
        assert_tidy(&p.b, &p.d);
        // The sender never got a receipt for the stopped packet, so everything is offered again.
        for _ in 0..4 {
            hand_over(&mut p, T0);
        }
        let got = run(&mut p.b, "flare_media", json!({"id":p.flare}), T0);
        assert_eq!(got["ok"], true, "{point}: {got}");
        assert_eq!(flare_state(&p.b, &p.flare), Some(1));
    }
}

#[test]
fn a_failing_rename_at_publish_refuses_the_flare_and_leaves_no_file_or_row() {
    let mut p = posted("rename", 70_000);
    crate::attachments::fail_rename(true);
    for _ in 0..4 {
        hand_over(&mut p, T0);
    }
    crate::attachments::fail_rename(false);
    reopen_b(&mut p, T0);
    assert_tidy(&p.b, &p.d);
    assert_eq!(
        run(&mut p.b, "flare_media", json!({"id":p.flare}), T0)["ok"],
        false
    );
    assert_eq!(files(&p.d, "b.db"), 0);
}

fn held(name: &str) -> Pair {
    let mut p = posted(name, 70_000);
    for _ in 0..6 {
        hand_over(&mut p, T0);
    }
    assert_eq!(
        run(&mut p.b, "flare_media", json!({"id":p.flare}), T0)["ok"],
        true
    );
    p
}

#[test]
fn a_failing_ownership_lookup_keeps_the_row_deleting_and_the_next_open_finishes() {
    let mut p = held("owner");
    p.b.hooks.owner_fail = [true, true].into();
    let out = ok(
        &mut p.b,
        "flare_policy",
        json!({"allowed":false,"delete_held":true}),
        T0,
    );
    assert!(
        out["data"]["flare_gone"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| *g == p.flare.as_str())
    );
    // Served no more, whatever the cleanup managed.
    assert_eq!(
        run(&mut p.b, "flare_media", json!({"id":p.flare}), T0)["ok"],
        false
    );
    reopen_b(&mut p, T0);
    assert_eq!(row_count(&p.b, "flare_items"), 0);
    assert_eq!(row_count(&p.b, "attachments"), 0);
    assert_eq!(files(&p.d, "b.db"), 0);
}

#[test]
fn an_unlink_that_cannot_finish_keeps_the_row_and_the_charge_until_it_can() {
    let mut p = held("unlink");
    let folder = p.d.join("b.attachments").join("files");
    let mut swapped = Vec::new();
    for e in fs::read_dir(&folder).unwrap().flatten() {
        let path = e.path();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        fs::write(path.join("x"), b"x").unwrap();
        swapped.push(path);
    }
    assert!(!swapped.is_empty());
    ok(
        &mut p.b,
        "flare_policy",
        json!({"allowed":false,"delete_held":true}),
        T0,
    );
    reopen_b(&mut p, T0);
    assert_eq!(flare_state(&p.b, &p.flare), Some(ITEM_DELETING));
    assert!(
        row_count(&p.b, "attachments") >= 1,
        "the charge was released early"
    );
    for path in swapped {
        fs::remove_dir_all(path).unwrap();
    }
    reopen_b(&mut p, T0);
    assert_eq!(row_count(&p.b, "flare_items"), 0);
    assert_eq!(row_count(&p.b, "attachments"), 0);
}

#[test]
fn the_store_delete_is_called_only_from_the_tracked_cleanup_code() {
    let mut hits = Vec::new();
    for name in ["vault.rs", "vault/flare.rs"] {
        let text = fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src")
                .join(name),
        )
        .unwrap();
        for (n, line) in text.lines().enumerate() {
            if line.contains("store.delete(") {
                hits.push(format!("{name}:{}", n + 1));
            }
        }
    }
    // The wrapper and the tracked cleanup (both in the flare module) are the only callers.
    assert_eq!(hits.len(), 2, "{hits:?}");
    assert!(
        hits.iter().all(|h| h.starts_with("vault/flare.rs")),
        "{hits:?}"
    );
}
