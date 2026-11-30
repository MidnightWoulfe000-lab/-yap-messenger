//! Stage 5a: the sender's envelopes live in the typed `outbox` and `outbox_state` tables, not in the
//! snapshot. A restart, a receipt and a retirement all keep the tables and the engine in step.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use yap_endpoint::{bytes, vault::Vault};
use yap_sqlcipher::{ENDPOINT_SQL, open, rusqlite::params};

const KEY: [u8; 32] = [7u8; 32];

fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("outbox-work")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn call(v: &mut Vault, op: &str, args: Value, now: u64) -> Value {
    let out: Value =
        serde_json::from_str(&v.execute(&json!({"op": op, "args": args}).to_string(), now))
            .unwrap();
    assert_eq!(out["ok"], true, "{op}: {out}");
    out
}

/// A vault whose snapshot is a paired phone's state.
fn vault_of(name: &str, phone: &Phone) -> (PathBuf, Vault) {
    let path = dir(name).join("endpoint.db");
    {
        let conn = open(&path, &KEY, ENDPOINT_SQL).unwrap();
        conn.execute(
            "INSERT INTO meta(key, bval) VALUES ('endpoint.state.v1', ?1)",
            params![serde_json::to_vec(&phone.state).unwrap()],
        )
        .unwrap();
    }
    (path.clone(), Vault::open(&path, &KEY).unwrap())
}

fn rows(path: &std::path::Path, sql: &str) -> i64 {
    let conn = open(path, &KEY, "").unwrap();
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn a_sent_message_is_stored_in_the_outbox_tables_and_not_in_the_snapshot() {
    let (a, _b) = futures::executor::block_on(paired());
    let id = a.view()["contacts"][0]["id"].clone();
    let (path, mut v) = vault_of("send", &a);
    call(
        &mut v,
        "send",
        json!({"contact":id,"text":"hello outbox"}),
        a.now,
    );
    assert_eq!(rows(&path, "SELECT COUNT(*) FROM outbox"), 1);
    let (class, start, avail, spent): (i64, i64, i64, i64) = open(&path, &KEY, "")
            .unwrap()
            .query_row(
                "SELECT o.class, o.starting_copies, s.copies_available, s.copies_spent FROM outbox o JOIN outbox_state s USING (relay_key)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
    assert_eq!((class, avail, spent), (1, start, 0));
    assert!(start >= 1);
    // The snapshot holds no envelope bytes.
    let snapshot: Vec<u8> = open(&path, &KEY, "")
        .unwrap()
        .query_row(
            "SELECT bval FROM meta WHERE key='endpoint.state.v1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let envelope: Vec<u8> = open(&path, &KEY, "")
        .unwrap()
        .query_row("SELECT envelope FROM outbox", [], |r| r.get(0))
        .unwrap();
    let text = String::from_utf8_lossy(&snapshot);
    assert!(!text.contains(&bytes::encode(&envelope)));
}

#[test]
fn pending_reads_the_envelope_from_the_table_and_survives_a_restart() {
    let (a, _b) = futures::executor::block_on(paired());
    let id = a.view()["contacts"][0]["id"].clone();
    let (path, mut v) = vault_of("restart", &a);
    call(&mut v, "send", json!({"contact":id,"text":"again"}), a.now);
    let first = call(&mut v, "pending", json!({"force":true}), a.now + 1);
    let packet = first["data"]["packets"][0].clone();
    assert!(packet["bytes"].is_string() && packet["destination"].is_string());
    drop(v);
    let mut v = Vault::open(&path, &KEY).unwrap();
    let second = call(&mut v, "pending", json!({"force":true}), a.now + 2);
    assert_eq!(second["data"]["packets"][0]["bytes"], packet["bytes"]);
    assert_eq!(second["data"]["packets"][0]["key"], packet["key"]);
}

#[test]
fn a_receipt_removes_the_outbox_row_with_its_state_and_reservations() {
    let (a, mut b) = futures::executor::block_on(paired());
    let id = a.view()["contacts"][0]["id"].clone();
    let (path, mut v) = vault_of("receipt", &a);
    call(
        &mut v,
        "send",
        json!({"contact":id,"text":"to be received"}),
        a.now,
    );
    // A reservation left by an offer, to prove it goes too.
    {
        let conn = open(&path, &KEY, "").unwrap();
        conn.execute(
                "INSERT INTO outbox_reservations SELECT x'0102030405060708', 0, relay_key, 1 FROM outbox",
                [],
            )
            .unwrap();
    }
    // Deliver to b in memory, then b's receipt back into the vault.
    let packets =
        call(&mut v, "pending", json!({"force":true}), a.now + 1)["data"]["packets"].clone();
    let mut receipts = Vec::new();
    for p in packets.as_array().unwrap() {
        futures::executor::block_on(b.call("receive", json!({"bytes":p["bytes"]}))).unwrap();
    }
    for p in futures::executor::block_on(b.envelopes()) {
        receipts.push(p);
    }
    for p in receipts {
        let _ = v.execute(
            &json!({"op":"receive","args":{"bytes":p["bytes"]}}).to_string(),
            a.now + 2,
        );
    }
    assert_eq!(rows(&path, "SELECT COUNT(*) FROM outbox"), 0);
    assert_eq!(rows(&path, "SELECT COUNT(*) FROM outbox_state"), 0);
    assert_eq!(rows(&path, "SELECT COUNT(*) FROM outbox_reservations"), 0);
}

#[test]
fn retiring_the_contact_deletes_its_outbox_rows() {
    let (a, _b) = futures::executor::block_on(paired());
    let id = a.view()["contacts"][0]["id"].clone();
    let (path, mut v) = vault_of("retire", &a);
    call(&mut v, "send", json!({"contact":id,"text":"one"}), a.now);
    call(&mut v, "send", json!({"contact":id,"text":"two"}), a.now);
    assert_eq!(rows(&path, "SELECT COUNT(*) FROM outbox"), 2);
    call(&mut v, "retire", json!({"contact":id}), a.now + 1);
    assert_eq!(rows(&path, "SELECT COUNT(*) FROM outbox"), 0);
    assert_eq!(rows(&path, "SELECT COUNT(*) FROM outbox_state"), 0);
}
