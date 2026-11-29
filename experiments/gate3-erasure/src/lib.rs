//! Gate 3 slice B: how long a deleted key can stay in the write-ahead log, and the
//! erasure-pending marker's restart recovery (`local-storage-v1.md` section 5, "After a
//! key-erasure step"). Test harness only, desktop only. Not linked into the app, not reviewed,
//! not an audit. A file scan cannot see old copies that real flash memory may keep (section 7).

use std::fs;
use std::path::{Path, PathBuf};

use aes::Aes256;
use cbc::cipher::{BlockDecryptMut, KeyIvInit, block_padding::NoPadding};
use rusqlite::{Connection, params};
use yap_sqlcipher_store::schema::ENDPOINT_SQL;
use yap_sqlcipher_store::{PAGE, open, reopen};

pub const KEY: [u8; 32] = *b"gate3-erasure-store-key-0123456!";
/// The "deleted key": 32 bytes with a pattern that cannot occur by chance in ciphertext.
pub const MARK: [u8; 32] = *b"YAPKEY-ERASE-ME-0123456789abcdef";
pub const MARKER_KEY: &str = "erasure.pending_since_ms";

pub fn scratch(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("gate3-work")
        .join(name);
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

pub fn db_path(dir: &Path) -> PathBuf {
    dir.join("store.db")
}

fn side(dir: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{}", db_path(dir).display(), suffix))
}

/// Opens with gate 1's real settings, then the app's own checkpoint rule: no automatic
/// checkpoint (installing the hook sets `wal_autocheckpoint` to 0, storage-schema-v1 section 12).
pub fn open_store(dir: &Path) -> Connection {
    let existed = db_path(dir).exists();
    let conn = if existed {
        reopen(&db_path(dir), &KEY).unwrap()
    } else {
        open(&db_path(dir), &KEY).unwrap()
    };
    conn.execute_batch("PRAGMA wal_autocheckpoint = 0;")
        .unwrap();
    if !existed {
        conn.execute_batch(ENDPOINT_SQL).unwrap();
    }
    conn
}

pub fn insert_key(conn: &Connection, generation: i64) {
    conn.execute(
        "INSERT INTO group_keys(group_id, member, generation, own, distribution_id, signing_public, \
         sender_key_state, label_key, installed_ms) VALUES (x'01', x'02', ?1, 1, x'03', x'04', ?2, ?2, 1000)",
        params![generation, &MARK[..]],
    )
    .unwrap();
}

/// An unrelated row, so the pages are not otherwise empty.
pub fn insert_filler(conn: &Connection, n: i64) {
    conn.execute(
        "INSERT INTO sessions(contact, record, updated_ms) VALUES (?1, ?2, 1)",
        params![n.to_be_bytes().to_vec(), vec![0x5au8; 2000]],
    )
    .unwrap();
}

pub fn key_rows(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM group_keys", [], |r| r.get(0))
        .unwrap()
}

pub fn marker(conn: &Connection) -> Option<i64> {
    conn.query_row("SELECT ival FROM meta WHERE key = ?1", [MARKER_KEY], |r| {
        r.get(0)
    })
    .ok()
}

/// The erasure step (section 5): one transaction deletes the keys AND sets the marker, keeping
/// the time it was first set.
pub fn erase_step(conn: &Connection, now_ms: i64) {
    let tx = conn.unchecked_transaction().unwrap();
    tx.execute("DELETE FROM group_keys", []).unwrap();
    tx.execute(
        "INSERT OR IGNORE INTO meta(key, ival) VALUES (?1, ?2)",
        params![MARKER_KEY, now_ms],
    )
    .unwrap();
    tx.commit().unwrap();
}

/// `(busy, log frames, frames checkpointed)`. busy = 1 means a reader blocked it.
pub fn checkpoint(conn: &Connection, mode: &str) -> (i64, i64, i64) {
    conn.query_row(&format!("PRAGMA wal_checkpoint({mode})"), [], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })
    .unwrap()
}

pub fn clear_marker(conn: &Connection) {
    conn.execute("DELETE FROM meta WHERE key = ?1", [MARKER_KEY])
        .unwrap();
}

/// What a scan of the raw files finds.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Scan {
    /// Raw files (db, -wal, -shm) holding the plaintext key bytes. Expected 0: all encrypted.
    pub raw_hits: usize,
    /// Pages of the main file whose decrypted contents hold the key.
    pub db_pages: Vec<usize>,
    /// Frames of the -wal file (stale ones included) whose decrypted contents hold the key.
    pub wal_frames: Vec<usize>,
    pub db_len: u64,
    pub wal_len: u64,
}

impl Scan {
    pub fn found(&self) -> bool {
        self.raw_hits > 0 || !self.db_pages.is_empty() || !self.wal_frames.is_empty()
    }
    pub fn describe(&self) -> String {
        format!(
            "raw {} | db pages {:?} | wal frames {:?} | db {} B, wal {} B",
            self.raw_hits, self.db_pages, self.wal_frames, self.db_len, self.wal_len
        )
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Decrypts one SQLCipher page the way the store does (AES-256-CBC, raw key, IV in the 80-byte
/// reserve at the end; page 1 keeps 16 bytes of salt in the clear).
pub fn decrypt_page(page: &[u8], first: bool) -> Vec<u8> {
    let iv = &page[PAGE - 80..PAGE - 64];
    let start = if first { 16 } else { 0 };
    let mut buf = page[start..PAGE - 80].to_vec();
    cbc::Decryptor::<Aes256>::new((&KEY).into(), iv.into())
        .decrypt_padded_mut::<NoPadding>(&mut buf)
        .unwrap();
    buf
}

/// Scans the store files in `dir` without opening the database, so they are left untouched.
pub fn scan(dir: &Path) -> Scan {
    let mut s = Scan::default();
    for suffix in ["", "-wal", "-shm"] {
        if let Ok(b) = fs::read(side(dir, suffix))
            && contains(&b, &MARK)
        {
            s.raw_hits += 1;
        }
    }
    let db = fs::read(db_path(dir)).unwrap_or_default();
    s.db_len = db.len() as u64;
    for (i, page) in db.chunks(PAGE).filter(|p| p.len() == PAGE).enumerate() {
        if contains(&decrypt_page(page, i == 0), &MARK) {
            s.db_pages.push(i + 1);
        }
    }
    let wal = fs::read(side(dir, "-wal")).unwrap_or_default();
    s.wal_len = wal.len() as u64;
    if wal.len() > 32 {
        for (i, frame) in wal[32..]
            .chunks(24 + PAGE)
            .filter(|f| f.len() == 24 + PAGE)
            .enumerate()
        {
            if contains(&decrypt_page(&frame[24..], false), &MARK) {
                s.wal_frames.push(i + 1);
            }
        }
    }
    s
}

/// A crash image: copies the store files as they are on disk at this instant, as a power cut
/// would leave them (committed data is in the log; nothing is flushed on the way).
pub fn snapshot(dir: &Path, name: &str) -> PathBuf {
    let to = scratch(name);
    for suffix in ["", "-wal"] {
        // the -shm index is rebuilt on open and may be locked mid-transaction
        let from = side(dir, suffix);
        if from.exists() {
            fs::copy(&from, side(&to, suffix)).unwrap();
        }
    }
    to
}

/// Start-up rule (section 5): if the marker is set, run the truncating checkpoint before normal
/// work; clear the marker only after it succeeded. Returns `(checkpoint ran, marker cleared)`.
pub fn recover(conn: &Connection) -> (bool, bool) {
    if marker(conn).is_none() {
        return (false, false);
    }
    let (busy, _, _) = checkpoint(conn, "TRUNCATE");
    if busy != 0 {
        return (true, false);
    }
    clear_marker(conn);
    (true, true)
}

/// The line below which Yap writes nothing, not even cleanup (section 5, "Allowed down to").
pub const CLEANUP_FLOOR_FREE_BYTES: u64 = 64 * 1024 * 1024;
/// Marker age after which the storage status line says "Finishing deleting old keys".
pub const STATUS_AFTER_MS: i64 = 10 * 60 * 1000;

#[derive(Debug, PartialEq)]
pub enum Recovery {
    NothingPending,
    /// Below 64 MB real free space nothing is written, so the marker stays set.
    HeldBelowFloor,
    /// A reader or an I/O failure stopped the truncating checkpoint; retried every minute.
    Retry,
    Done,
}

/// The same start-up rule with the section 5 storage line applied as the proposal states it: the
/// checkpoint counts as cleanup work, which is allowed down to 64 MB real free space. This models
/// that rule; it does not fill a real disk.
pub fn recover_with_free_space(conn: &Connection, free_bytes: u64) -> Recovery {
    if marker(conn).is_none() {
        return Recovery::NothingPending;
    }
    if free_bytes < CLEANUP_FLOOR_FREE_BYTES {
        return Recovery::HeldBelowFloor;
    }
    match recover(conn) {
        (_, true) => Recovery::Done,
        _ => Recovery::Retry,
    }
}

pub fn status_line(conn: &Connection, now_ms: i64) -> Option<&'static str> {
    marker(conn)
        .filter(|since| now_ms - since > STATUS_AFTER_MS)
        .map(|_| "Finishing deleting old keys")
}
