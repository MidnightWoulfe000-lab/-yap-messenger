//! Shared helpers for the friends flares tests (flare engine specification 6.3): real paired
//! vaults, flares and ordinary attachments with chosen IDs, packets delivered one at a time and
//! looks into the database and the engine's snapshot.
use super::*;
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::PathBuf;

pub(super) const KEY: [u8; 32] = [11u8; 32];
pub(super) const T0: u64 = 1_800_000_000_000;
pub(super) const DAY: u64 = 86_400_000;

pub(super) fn run(v: &mut Vault, op: &str, args: Value, now: u64) -> Value {
    serde_json::from_str(&v.execute(&json!({"op": op, "args": args}).to_string(), now)).unwrap()
}

pub(super) fn ok(v: &mut Vault, op: &str, args: Value, now: u64) -> Value {
    let out = run(v, op, args, now);
    assert_eq!(out["ok"], true, "{op}: {out}");
    out
}

/// A poster `a` and its friends, each in its own database under one folder.
pub(super) struct World {
    pub d: PathBuf,
    pub a: Vault,
    pub friends: Vec<Vault>,
}

pub(super) fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("flare-more")
        .join(name);
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

pub(super) fn open(d: &std::path::Path, db: &str, now: u64) -> Vault {
    Vault::open_at(&d.join(format!("{db}.db")), &KEY, now).unwrap()
}

/// Closes a vault and opens it again.
pub(super) fn reopen(v: Vault, d: &std::path::Path, db: &str, now: u64) -> Vault {
    drop(v);
    open(d, db, now)
}

pub(super) fn pair(a: &mut Vault, b: &mut Vault, name: &str) {
    // A used offer is gone: each friend needs a new one.
    ok(a, "offer", json!({"force":true}), T0);
    let qr_b = ok(b, "view", json!({}), T0)["view"]["offer"]["qr"].clone();
    let qr_a = ok(a, "view", json!({}), T0)["view"]["offer"]["qr"].clone();
    ok(a, "scan", json!({"qr":qr_b,"name":name}), T0);
    ok(b, "scan", json!({"qr":qr_a,"name":"Alice"}), T0);
    let mut to_b: VecDeque<Value> = VecDeque::new();
    let mut to_a: VecDeque<Value> = VecDeque::new();
    let tick = |v: &mut Vault| {
        ok(v, "pair_tick", json!({"links":[1],"my_name":"N"}), T0)["data"]["frames"]
            .as_array()
            .unwrap()
            .clone()
    };
    to_b.extend(tick(a));
    to_a.extend(tick(b));
    let mut n = 0;
    while !to_a.is_empty() || !to_b.is_empty() {
        n += 1;
        assert!(n < 400, "frames did not settle");
        if let Some(f) = to_b.pop_front() {
            let r = run(
                b,
                "link_frame",
                json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"N"}),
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
                json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"N"}),
                T0,
            );
            if r["ok"] == true {
                to_b.extend(r["data"]["frames"].as_array().unwrap().clone());
            }
        }
    }
    ok(a, "link_lost", json!({"link":1}), T0);
    ok(b, "link_lost", json!({"link":1}), T0);
}

/// `a` paired with `n` friends, Flare on everywhere and nothing left queued by the pairing.
pub(super) fn world(name: &str, n: usize) -> World {
    let d = dir(name);
    let mut a = open(&d, "a", T0);
    ok(&mut a, "init", json!({}), T0);
    let mut friends = Vec::new();
    for i in 0..n {
        let mut f = open(&d, &format!("f{i}"), T0);
        ok(&mut f, "init", json!({}), T0);
        pair(&mut a, &mut f, &format!("Friend {i}"));
        ok(&mut f, "flare_policy", json!({"allowed":true}), T0);
        friends.push(f);
    }
    ok(&mut a, "flare_policy", json!({"allowed":true}), T0);
    let mut w = World { d, a, friends };
    for f in &mut w.friends {
        settle(&mut w.a, f, T0);
    }
    w
}

/// The usual two phones: the poster and one friend (database `f0`).
pub(super) fn duo(name: &str) -> (PathBuf, Vault, Vault) {
    let mut w = world(name, 1);
    let b = w.friends.pop().unwrap();
    (w.d, w.a, b)
}

/// Delivers everything one way and acknowledges it; how many were taken.
fn flow(from: &mut Vault, to: &mut Vault, now: u64) -> usize {
    let mut moved = 0;
    for p in packets(from, now) {
        let r = run(to, "receive", json!({"bytes":p.bytes}), now);
        if r["data"]["custody"].is_string() {
            moved += 1;
            ok(from, "ack", json!({"key":r["data"]["custody"]}), now);
        }
    }
    moved
}

/// Delivers everything both ways until both are quiet.
pub(super) fn settle(a: &mut Vault, b: &mut Vault, now: u64) {
    for _ in 0..30 {
        if flow(a, b, now) + flow(b, a, now) == 0 {
            return;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Packet {
    pub bytes: String,
    pub key: String,
    pub internet: bool,
}

/// The envelopes `v` would send now (the host lists at most 32 at a time).
pub(super) fn packets(v: &mut Vault, now: u64) -> Vec<Packet> {
    ok(v, "pending", json!({"force":true}), now)["data"]["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "envelope" && p["bytes"].is_string())
        .map(|p| Packet {
            bytes: p["bytes"].as_str().unwrap().to_owned(),
            key: p["key"].as_str().unwrap().to_owned(),
            internet: p["route"] == "internet",
        })
        .collect()
}

pub(super) fn deliver(to: &mut Vault, p: &Packet, now: u64) -> Value {
    run(to, "receive", json!({"bytes":p.bytes}), now)
}

/// Delivered and acknowledged.
pub(super) fn must_deliver(to: &mut Vault, p: &Packet, now: u64) -> Value {
    let out = ok(to, "receive", json!({"bytes":p.bytes}), now);
    assert!(
        out["data"]["custody"].is_string(),
        "not acknowledged: {}",
        out["data"]
    );
    out
}

/// Delivered and dropped by the engine: no acknowledgement, so the sender keeps it.
pub(super) fn turned_away(to: &mut Vault, p: &Packet, now: u64) -> bool {
    let out = deliver(to, p, now);
    out["ok"] == true && out["data"]["dropped"].is_string() && out["data"]["custody"].is_null()
}

/// The ID `v` gave its only contact (or the contact called `name`).
pub(super) fn contact(v: &mut Vault, name: &str) -> String {
    ok(v, "view", json!({}), T0.max(last_time(v)))["view"]["contacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no contact {name}"))["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

// ---------------------------------------------------------------------- media

/// A file with a chosen ID, cut into pieces as the vault cuts them.
#[derive(Clone)]
pub(super) struct Media {
    pub id: [u8; 16],
    pub kind: u8,
    pub plain: Vec<u8>,
    pub manifest: Vec<u8>,
    pub encrypted: Vec<u8>,
}

impl Media {
    fn new(id: u8, kind: u8, mime: &str, name: &str, len: usize) -> Media {
        let (id, key, nonce) = ([id; 16], [3u8; 32], [4u8; 19]);
        let plain: Vec<u8> = (0..len).map(|i| (i * 13 + 5) as u8).collect();
        let encrypted = attachment::encrypt(&key, &nonce, &plain);
        let m = Manifest::new(plain.len(), &encrypted);
        let yam = Yam1 {
            id,
            key,
            nonce,
            kind,
            class: CLASS_SMALL,
            plaintext_size: plain.len() as u64,
            encrypted_size: encrypted.len() as u64,
            segments: m.segment_count as u32,
            sha256: m.encrypted_sha256,
            voice_ms: 0,
            thumb: vec![],
            name: name.into(),
            mime: mime.into(),
        };
        Media {
            id,
            kind,
            plain,
            manifest: yam.encode().unwrap(),
            encrypted,
        }
    }

    pub fn photo(id: u8, len: usize) -> Media {
        Media::new(id, 1, "image/webp", "", len)
    }

    /// A maximum clip: 5 pieces.
    pub fn clip(id: u8) -> Media {
        Media::new(id, 3, "video/mp4", "", 256_000)
    }

    /// An ordinary file attachment.
    pub fn file(id: u8, len: usize) -> Media {
        Media::new(id, 3, "application/octet-stream", "f", len)
    }

    pub fn hex(&self) -> String {
        bytes::hex(&self.id)
    }

    pub fn pieces(&self) -> Vec<Piece> {
        self.encrypted
            .chunks(PIECE_MAX_BYTES)
            .enumerate()
            .map(|(n, chunk)| Piece {
                id: self.id,
                offset: (n * PIECE_MAX_BYTES) as u32,
                total: self.encrypted.len() as u32,
                bytes: chunk.to_vec(),
            })
            .collect()
    }

    fn piece_args(&self) -> Vec<String> {
        self.pieces()
            .iter()
            .map(|p| bytes::encode(&p.encode()))
            .collect()
    }
}

/// The offset of a piece as the engine would read it, without keeping the result.
fn offset_of(v: &Vault, p: &Packet, now: u64) -> u64 {
    let state = v.state().unwrap();
    let args = json!({"bytes":p.bytes});
    match futures::executor::block_on(engine::transact(state, "receive", &args, now)) {
        Ok((_, data)) => data["attachment"]["offset"].as_u64().unwrap_or(0),
        Err(_) => 0,
    }
}

/// The manifest packet and the piece packets in offset order of what was newly queued.
pub(super) struct Sent {
    pub manifest: Packet,
    pub pieces: Vec<Packet>,
}

impl Sent {
    pub fn all(&self) -> Vec<Packet> {
        let mut out = vec![self.manifest.clone()];
        out.extend(self.pieces.iter().cloned());
        out
    }
}

/// The kind of the queued envelope with this relay key, from the sender's own outbox.
fn kind_of(a: &Vault, key: &str) -> u64 {
    snapshot(a)["outbox"]
        .as_object()
        .unwrap()
        .values()
        .find(|p| {
            serde_json::from_value::<bytes::Bytes>(p["key"].clone())
                .is_ok_and(|k| bytes::encode(&k.0) == key)
        })
        .and_then(|p| p["kind"].as_u64())
        .unwrap_or(0)
}

/// Sorts the newly queued envelopes. The receiver is asked (without keeping anything) where each
/// piece goes; a piece it would drop keeps no order.
fn sort_new(a: &mut Vault, b: &Vault, before: &BTreeSet<String>, now: u64) -> Sent {
    let mut manifest = None;
    let mut pieces = Vec::new();
    for p in packets(a, now) {
        if before.contains(&p.key) {
            continue;
        }
        match kind_of(a, &p.key) {
            5 | 9 => manifest = Some(p),
            6 => pieces.push((offset_of(b, &p, now), p)),
            _ => {}
        }
    }
    pieces.sort_by_key(|(o, _)| *o);
    Sent {
        manifest: manifest.expect("a manifest was queued"),
        pieces: pieces.into_iter().map(|(_, p)| p).collect(),
    }
}

fn queued(a: &mut Vault, now: u64) -> BTreeSet<String> {
    packets(a, now).into_iter().map(|p| p.key).collect()
}

/// Queues a friends flare with a chosen ID from `a` to the contact `to` (whose vault is `b`), with
/// no own copy. Earlier jobs and the one-a-minute rule are set aside first, so a second call for
/// the same ID makes fresh envelopes.
pub(super) fn send_flare(a: &mut Vault, b: &Vault, to: &str, m: &Media, now: u64) -> Sent {
    edit_snapshot(a, |s| {
        s["flares"]["jobs"] = json!([]);
        s["flares"]["last_post"] = json!(0);
    });
    let before = queued(a, now);
    let manifest = bytes::encode(&m.manifest);
    a.step(
        "flare_job_new",
        &json!({"flare":m.hex(),"manifest":manifest}),
        now,
    )
    .unwrap();
    let (data, _) = a
        .step(
            "flare_send",
            &json!({"flare":m.hex(),"contact":to,"manifest":manifest,"pieces":m.piece_args()}),
            now,
        )
        .unwrap();
    assert_eq!(data["result"], "queued", "{data}");
    sort_new(a, b, &before, now)
}

/// Queues an ordinary attachment with a chosen ID.
pub(super) fn send_ordinary(a: &mut Vault, b: &Vault, to: &str, m: &Media, now: u64) -> Sent {
    let before = queued(a, now);
    a.step(
        "send_attachment",
        &json!({"contact":to,"manifest":bytes::encode(&m.manifest),"pieces":m.piece_args()}),
        now,
    )
    .unwrap();
    sort_new(a, b, &before, now)
}

// ---------------------------------------------------------------------- looking inside

pub(super) fn count(v: &Vault, what: &str) -> i64 {
    v.store
        .conn
        .query_row(&format!("SELECT COUNT(*) FROM {what}"), [], |r| r.get(0))
        .unwrap()
}

pub(super) fn early(v: &Vault) -> Vec<String> {
    let mut q = v
        .store
        .conn
        .prepare("SELECT key FROM meta WHERE key LIKE 'early.%' ORDER BY key")
        .unwrap();
    q.query_map([], |r| r.get(0))
        .unwrap()
        .map(|k| k.unwrap())
        .collect()
}

pub(super) fn files(d: &std::path::Path, db: &str) -> Vec<PathBuf> {
    fs::read_dir(d.join(format!("{db}.attachments")).join("files"))
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// The engine's saved state.
pub(super) fn snapshot(v: &Vault) -> Value {
    serde_json::from_slice(&v.meta_get(STATE_KEY).unwrap()).unwrap()
}

/// Changes the saved state directly, for set-ups that would take thousands of real messages.
pub(super) fn edit_snapshot(v: &mut Vault, edit: impl FnOnce(&mut Value)) {
    let mut s = snapshot(v);
    edit(&mut s);
    v.store
        .conn
        .execute(
            "UPDATE meta SET bval = ?2 WHERE key = ?1",
            params![STATE_KEY, serde_json::to_vec(&s).unwrap()],
        )
        .unwrap();
}

fn last_time(v: &Vault) -> u64 {
    snapshot(v)["last_time"].as_u64().unwrap_or(0)
}

/// The flare record for (contact, ID), or `Null`.
pub(super) fn record(v: &Vault, from: &str, m: &Media) -> Value {
    snapshot(v)["flares"]["records"][format!("{}:{from}", m.hex())].clone()
}

/// (class, route) of every acceptance record for this attachment ID.
pub(super) fn accepted(v: &Vault, m: &Media) -> Vec<(u64, u64)> {
    let id = m.id.to_vec();
    let mut out: Vec<(u64, u64)> = snapshot(v)["texts"]
        .as_object()
        .unwrap()
        .values()
        .filter(|a| {
            serde_json::from_value::<bytes::Bytes>(a["attachment"].clone()).is_ok_and(|b| b.0 == id)
        })
        .map(|a| (a["class"].as_u64().unwrap(), a["route"].as_u64().unwrap()))
        .collect();
    out.sort();
    out
}

pub(super) fn state_of(v: &Vault, id: &[u8; 16]) -> Option<i64> {
    v.item_row(id).unwrap().map(|r| r.state)
}

/// Whether `flare_media` serves this flare, and if it does that the bytes are right.
pub(super) fn served(v: &mut Vault, m: &Media, now: u64) -> bool {
    let got = run(v, "flare_media", json!({"id":m.hex()}), now);
    if got["ok"] == true {
        assert_eq!(
            bytes::decode(got["data"]["bytes"].as_str().unwrap(), 300_000).unwrap(),
            m.plain
        );
    }
    got["ok"] == true
}

/// The plain bytes of an ordinary attachment, if it is complete.
pub(super) fn fetched(v: &mut Vault, m: &Media, now: u64) -> bool {
    let got = run(v, "attachment_get", json!({"id":m.hex()}), now);
    if got["ok"] == true {
        assert_eq!(
            bytes::decode(got["data"]["bytes"].as_str().unwrap(), 300_000).unwrap(),
            m.plain
        );
    }
    got["ok"] == true
}

/// Nothing of this attachment is left: no flare row, store row, delete mark or charge, no file.
pub(super) fn assert_gone(v: &Vault, d: &std::path::Path, db: &str) {
    assert_eq!(count(v, "flare_items"), 0, "a flare row is left");
    assert_eq!(count(v, "attachments"), 0, "a store row is left");
    assert_eq!(count(v, "file_delete_intents"), 0, "a delete mark is left");
    assert_eq!(v.store.charged_total(), 0, "a charge is left");
    assert_eq!(files(d, db), Vec::<PathBuf>::new(), "files are left");
}

/// Puts a non-empty folder where a file is (or would be), so that it cannot be unlinked.
pub(super) fn obstruct(path: &std::path::Path) {
    let _ = fs::remove_file(path);
    fs::create_dir(path).unwrap();
    fs::write(path.join("x"), b"x").unwrap();
}

/// The path of the staging name the store's row holds for this ID.
pub(super) fn staging(v: &Vault, id: &[u8; 16]) -> PathBuf {
    v.store.staging_path(id).unwrap()
}

/// Makes the next snapshot write fail, as a storage error would.
pub(super) fn fail_snapshot(v: &Vault, on: bool) {
    let sql = if on {
        format!(
            "CREATE TEMP TRIGGER fail_snapshot BEFORE INSERT ON meta WHEN NEW.key = '{STATE_KEY}'
             BEGIN SELECT RAISE(ABORT, 'no room'); END"
        )
    } else {
        "DROP TRIGGER temp.fail_snapshot".to_owned()
    };
    v.store.conn.execute_batch(&sql).unwrap();
}
