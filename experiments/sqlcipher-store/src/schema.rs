//! Gate 1 step 2: creates the typed schema of `docs/proposals/storage-schema-v1.md` on the pinned
//! SQLCipher + LibTomCrypt build, and measures encoded row maxima and whole-operation page and
//! peak-space costs against the section 5 estimate rule and the class page allowances.
//!
//! Test harness only. Not linked into the app. Not reviewed. Not an audit.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use crate::{Config, FRAME_BYTES, PAGE, Peaks, WAL_HEADER, blob, open, reopen, sizes};

pub const ENDPOINT_SQL: &str = include_str!("schema_endpoint.sql");
pub const CARRIER_SQL: &str = include_str!("schema_carrier.sql");

/// Usable bytes per page with SQLCipher's 80 reserved bytes (storage proposal section 5).
pub const USABLE: usize = 4016;

/// Libsignal record maxima, from `experiments/libsignal-record-sizes/results/record-sizes.md`
/// (largest seen, not proven). Sessions: the proposal's stated 512 KB limit.
pub mod rec {
    pub const SESSION: usize = 512_000;
    pub const PREKEY: usize = 71;
    pub const SIGNED_PREKEY: usize = 137;
    pub const KYBER_PREKEY: usize = 4_812;
    /// Largest seen: 5 chains under one distribution ID, each with a 2,000-key gap.
    pub const SENDER_KEY: usize = 389_790;
    /// Largest session seen (43 set-ups, each with a 2,000-key gap; libsignal keeps 40 archived states).
    /// This is **over** the stated 524,288-byte limit.
    pub const SESSION_OBSERVED_MAX: usize = 6_179_989;
}

pub fn pages_usable(bytes: usize) -> usize {
    bytes.div_ceil(USABLE)
}

/// The section 5 rule with usable page bytes: sum of each row rounded up to whole pages, doubled, plus 16.
pub fn estimate_rule(rows: &[usize]) -> usize {
    2 * rows.iter().map(|&b| pages_usable(b)).sum::<usize>() + 16
}

/// The n-th row of a Used template that survived the churn (rows with `i % 3 == 1` were deleted).
pub fn live(n: usize) -> u64 {
    let k = n as u64;
    (k / 2) * 3 + (k % 2) * 2
}

/// A tighter figure for many small rows: the total bytes rounded up once, doubled, plus 16.
pub fn estimate_tight(rows: &[usize]) -> usize {
    2 * pages_usable(rows.iter().sum()) + 16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Int,
    Blob,
    Text,
}

#[derive(Clone, Debug)]
pub struct Col {
    pub name: String,
    pub ty: Ty,
    pub pk: bool,
    pub max: usize,
}

#[derive(Clone, Debug)]
pub struct Tab {
    pub name: String,
    pub cols: Vec<Col>,
    /// A single-row table (`id INTEGER PRIMARY KEY CHECK (id = 1)`).
    pub singleton: bool,
}

/// Largest value of each blob or text column, from the schema document. Anything missing is a panic.
fn maxima() -> HashMap<String, usize> {
    use rec::*;
    let m: &[(&str, usize)] = &[
        ("meta.key", 80),
        ("meta.bval", 32),
        ("identity.identity_public", 33),
        ("identity.identity_private", 32),
        ("prekeys.record", KYBER_PREKEY),
        ("contacts.identity", 33),
        ("contacts.name", 64),
        ("contacts.pair_secret", 32),
        ("contacts.prev_secret", 32),
        ("contacts.route_group_id", 16),
        ("sessions.contact", 33),
        ("sessions.record", SESSION),
        ("pairing.attempt_id", 16),
        ("pairing.peer_identity", 33),
        ("pairing.psk", 32),
        ("pairing.handshake_hash", 32),
        ("pairing.local_commitment", 33),
        ("pairing.remote_commitment", 33),
        ("pairing.cached_kind03", 65_535),
        ("pairing.cached_kind04", 65_535),
        ("pairing_queue.attempt_id", 16),
        ("pairing_queue.link_id", 8),
        ("pairing_queue.packet", 65_535),
        ("friend_requests.request_id", 16),
        ("friend_requests.peer_identity", 33),
        ("friend_requests.display_name", 64),
        ("friend_requests.pair_secret", 32),
        ("friend_requests.request_bytes", 2_055),
        ("friend_requests.accept_bytes", 2_007),
        ("friend_requests.cached_kind03", 65_535),
        ("friend_requests.cached_kind04", 65_535),
        ("friend_requests.first_group_id", 16),
        ("history.chat_id", 33),
        ("history.message_id", 16),
        ("history.sender", 32),
        ("history.body", 4_096),
        ("history.route_receipt", 17),
        ("history.attachment_id", 16),
        ("outbox.relay_key", 48),
        ("outbox.chat_id", 33),
        ("outbox.message_id", 16),
        ("outbox.envelope", 65_536),
        ("outbox_state.relay_key", 48),
        ("outbox_reservations.offer_id", 8),
        ("outbox_reservations.relay_key", 48),
        ("received.sender", 33),
        ("received.message_id", 16),
        ("received.receipt", 65_536),
        ("seen_last_copies.relay_key", 48),
        ("group_log.group_id", 16),
        ("group_log.event_hash", 32),
        ("group_log.event", 8_192),
        ("group_log_waiting_parents.group_id", 16),
        ("group_log_waiting_parents.missing_parent", 32),
        ("group_log_waiting_parents.event_hash", 32),
        ("group_state.group_id", 16),
        ("group_state.key", 32),
        ("group_state.a", 32),
        ("group_state.b", 32),
        ("group_state.c", 32),
        ("group_state.d", 32),
        ("group_state_entries.group_id", 16),
        ("group_state_entries.struct_key", 32),
        ("group_state_entries.scope", 32),
        ("group_state_entries.member", 32),
        ("group_state_entries.other", 32),
        ("group_state_text.group_id", 16),
        ("group_state_text.struct_key", 32),
        ("group_state_text.scope", 32),
        ("group_state_text.reason", 1_000),
        ("group_members.group_id", 16),
        ("group_members.member", 32),
        ("group_members.sponsor", 32),
        ("group_members.joined_at", 32),
        ("group_members.revoked_by", 32),
        ("group_member_terms.group_id", 16),
        ("group_member_terms.member", 32),
        ("group_member_terms.sponsor", 32),
        ("group_member_terms.joined_at", 32),
        ("group_member_terms.revocation", 32),
        ("group_heads.group_id", 16),
        ("group_heads.head", 32),
        ("group_sessions.group_id", 16),
        ("group_sessions.member", 32),
        ("group_sessions.record", SESSION),
        ("group_sessions.chosen_base_key", 33),
        ("group_prekeys.group_id", 16),
        ("group_prekeys.signed_record", SIGNED_PREKEY),
        ("group_prekeys.kyber_record", KYBER_PREKEY),
        ("group_prekeys.bundle_bytes", 1_784),
        ("group_used_base_keys.group_id", 16),
        ("group_used_base_keys.member", 32),
        ("group_used_base_keys.base_key", 33),
        ("group_keys.group_id", 16),
        ("group_keys.member", 32),
        ("group_keys.distribution_id", 16),
        ("group_keys.signing_public", 33),
        ("group_keys.sender_key_state", SENDER_KEY),
        ("group_keys.label_key", 32),
        ("group_inboxes.group_id", 16),
        ("group_inboxes.member", 32),
        ("group_inboxes.key", 32),
        ("group_pending.group_id", 16),
        ("group_pending.recipient", 32),
        ("group_pending.message", 65_536),
        ("group_pending_counts.sender", 32),
        ("group_accepted.sender", 32),
        ("group_accepted.group_id", 16),
        ("group_accepted.digests", 128),
        ("group_accepted.ack", 65_536),
        ("group_accepted.distribution_id", 16),
        ("group_accepted.signing_public", 33),
        ("group_accepted_highest.group_id", 16),
        ("group_accepted_highest.sender", 32),
        ("attachments.attachment_id", 16),
        ("attachments.chat_id", 33),
        ("attachments.manifest", 4_611),
        ("attachments.file_name", 16),
        ("attachments.final_name", 16),
        ("attachments.ranges", 4_096),
        ("profile.display_name", 64),
        ("work_records.relay_key", 48),
        ("group_received.group_id", 16),
        ("group_received.sender", 32),
        ("rate_counters.subject", 48),
        ("epoch_state.cursor_identity", 33),
        ("epoch_shares.identity", 33),
        ("pins.group_id", 16),
        ("pins.request_id", 16),
        ("pending_inputs.input_id", 16),
        ("pending_inputs.group_id", 16),
        ("pending_inputs.sender", 32),
        ("pending_inputs.bytes", 65_535),
        ("catchup_served.group_id", 16),
        ("catchup_served.member", 32),
        ("catchup_served.setup_digest", 32),
        ("catchup_served.reply", 65_536),
        ("catchup_requested.group_id", 16),
        ("catchup_requested.member", 32),
        ("catchup_requested.setup", 65_536),
        ("catchup_requested.base_key", 33),
        ("retirements.subject_id", 33),
        ("retirements.cursor_key", 64),
        ("file_delete_intents.file_name", 16),
        ("scramble_handled.group_id", 16),
        ("scramble_handled.command_id", 16),
        ("temp_group_offers.offer_id", 16),
        ("temp_group_offers.original_group", 16),
        ("temp_group_offers.new_group", 16),
        ("temp_group_offers.from_member", 32),
        ("join_requests.group_id", 16),
        ("join_requests.candidate", 32),
        ("join_requests.attempt_id", 16),
        ("join_requests.request", 1_930),
        ("group_create.group_id", 16),
        ("group_create.settings", 9),
        ("carrier_rows.relay_key", 48),
        ("carrier_rows.ciphertext", 65_536),
        ("carrier_state.relay_key", 48),
        ("carrier_state.own_owner_id", 33),
        ("epoch_state.rollover_cursor", 33),
        ("carrier_reservations.offer_id", 8),
        ("carrier_reservations.relay_key", 48),
        ("carrier_meta.key", 40),
        ("carrier_meta.bval", 32),
    ];
    m.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

/// Reads the real tables from a live connection (so the DDL is what is measured).
pub fn load_tables(conn: &Connection) -> Vec<Tab> {
    let max = maxima();
    let names: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let mut out = Vec::new();
    for name in names {
        let mut cols = Vec::new();
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({name})")).unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(5)?,
                ))
            })
            .unwrap();
        for r in rows {
            let (cname, ctype, pk) = r.unwrap();
            let ty = match ctype.as_str() {
                "INTEGER" => Ty::Int,
                "BLOB" => Ty::Blob,
                "TEXT" => Ty::Text,
                other => panic!("unexpected column type {other} in {name}.{cname}"),
            };
            let m = if ty == Ty::Int {
                8
            } else {
                *max.get(&format!("{name}.{cname}"))
                    .unwrap_or_else(|| panic!("no maximum recorded for {name}.{cname}"))
            };
            cols.push(Col {
                name: cname,
                ty,
                pk: pk > 0,
                max: m,
            });
        }
        let singleton = cols.len() > 1 && cols[0].name == "id" && cols[0].pk;
        out.push(Tab {
            name,
            cols,
            singleton,
        });
    }
    out
}

fn int_width(v: i64) -> usize {
    match v {
        0 | 1 => 0,
        -128..=127 => 1,
        -32768..=32767 => 2,
        -8_388_608..=8_388_607 => 3,
        -2_147_483_648..=2_147_483_647 => 4,
        -140_737_488_355_328..=140_737_488_355_327 => 6,
        _ => 8,
    }
}

fn varint_len(n: usize) -> usize {
    match n {
        0..=127 => 1,
        128..=16_383 => 2,
        16_384..=2_097_151 => 3,
        _ => 4,
    }
}

/// Bytes of the SQLite record for a row of these values (header plus body).
pub fn record_bytes(vals: &[Value]) -> usize {
    let mut header = 0;
    let mut body = 0;
    for v in vals {
        match v {
            Value::Null => header += 1,
            Value::Integer(i) => {
                header += 1;
                body += int_width(*i);
            }
            Value::Real(_) => {
                header += 1;
                body += 8;
            }
            Value::Text(t) => {
                header += varint_len(13 + 2 * t.len());
                body += t.len();
            }
            Value::Blob(b) => {
                header += varint_len(12 + 2 * b.len());
                body += b.len();
            }
        }
    }
    varint_len(header + 1) + header + body
}

impl Tab {
    pub fn pk_cols(&self) -> Vec<&Col> {
        self.cols.iter().filter(|c| c.pk).collect()
    }

    /// Deterministic row `i`, at the column maxima. `ver` changes the non-key columns.
    pub fn row(&self, i: u64, ver: u64) -> Vec<Value> {
        self.cols
            .iter()
            .enumerate()
            .map(|(ci, c)| match c.ty {
                Ty::Int => {
                    if c.pk {
                        Value::Integer(if self.singleton { 1 } else { i as i64 + 1 })
                    } else {
                        Value::Integer(1_800_000_000_000 + (ver * 1000 + ci as u64) as i64)
                    }
                }
                Ty::Blob => {
                    let seed = if c.pk {
                        ci as u64 + 1
                    } else {
                        i.wrapping_mul(131) + ver * 7919 + ci as u64 + 5
                    };
                    let mut b = blob(c.max, seed);
                    if c.pk {
                        let n = c.max.min(8);
                        let be = (i + 1).to_be_bytes();
                        b[..n].copy_from_slice(&be[8 - n..]);
                    }
                    Value::Blob(b)
                }
                Ty::Text => {
                    let mut s: Vec<u8> = (0..c.max)
                        .map(|k| {
                            b'a' + ((k as u64 + if c.pk { 0 } else { ver } + ci as u64) % 26) as u8
                        })
                        .collect();
                    if c.pk {
                        let t = format!("{i:020}");
                        let n = t.len().min(c.max);
                        s[..n].copy_from_slice(&t.as_bytes()[..n]);
                    }
                    Value::Text(String::from_utf8(s).unwrap())
                }
            })
            .collect()
    }

    /// Encoded size of one maximum row.
    pub fn row_bytes(&self) -> usize {
        record_bytes(&self.row(0, 0))
    }

    fn insert_sql(&self) -> String {
        let names: Vec<&str> = self.cols.iter().map(|c| c.name.as_str()).collect();
        let ph: Vec<String> = (1..=names.len()).map(|n| format!("?{n}")).collect();
        format!(
            "INSERT INTO {}({}) VALUES ({})",
            self.name,
            names.join(","),
            ph.join(",")
        )
    }

    /// A copy of this table with one column's maximum changed (for a typical-size variant).
    pub fn with_max(&self, col: &str, max: usize) -> Tab {
        let mut t = self.clone();
        t.cols.iter_mut().find(|c| c.name == col).unwrap().max = max;
        t
    }

    pub fn has_non_key(&self) -> bool {
        self.cols.iter().any(|c| !c.pk)
    }

    fn update_sql(&self) -> String {
        let set: Vec<String> = self
            .cols
            .iter()
            .filter(|c| !c.pk)
            .enumerate()
            .map(|(n, c)| format!("{} = ?{}", c.name, n + 1))
            .collect();
        let nk = set.len();
        let wh: Vec<String> = self
            .pk_cols()
            .iter()
            .enumerate()
            .map(|(n, c)| format!("{} = ?{}", c.name, nk + n + 1))
            .collect();
        format!(
            "UPDATE {} SET {} WHERE {}",
            self.name,
            set.join(", "),
            wh.join(" AND ")
        )
    }

    fn delete_sql(&self) -> String {
        let wh: Vec<String> = self
            .pk_cols()
            .iter()
            .enumerate()
            .map(|(n, c)| format!("{} = ?{}", c.name, n + 1))
            .collect();
        format!("DELETE FROM {} WHERE {}", self.name, wh.join(" AND "))
    }

    pub fn insert(&self, conn: &Connection, i: u64, ver: u64) {
        conn.prepare(&self.insert_sql())
            .unwrap()
            .execute(params_from_iter(self.row(i, ver).iter()))
            .unwrap();
    }

    pub fn update(&self, conn: &Connection, i: u64, ver: u64) {
        let row = self.row(i, ver);
        let mut params: Vec<&Value> = row
            .iter()
            .zip(&self.cols)
            .filter(|(_, c)| !c.pk)
            .map(|(v, _)| v)
            .collect();
        let keys: Vec<&Value> = row
            .iter()
            .zip(&self.cols)
            .filter(|(_, c)| c.pk)
            .map(|(v, _)| v)
            .collect();
        params.extend(keys);
        let n = conn
            .prepare(&self.update_sql())
            .unwrap()
            .execute(params_from_iter(params))
            .unwrap();
        assert_eq!(n, 1, "update of {} row {i} changed {n} rows", self.name);
    }

    pub fn delete(&self, conn: &Connection, i: u64) {
        let row = self.row(i, 0);
        let keys: Vec<&Value> = row
            .iter()
            .zip(&self.cols)
            .filter(|(_, c)| c.pk)
            .map(|(v, _)| v)
            .collect();
        let n = conn
            .prepare(&self.delete_sql())
            .unwrap()
            .execute(params_from_iter(keys))
            .unwrap();
        assert_eq!(n, 1, "delete of {} row {i} removed {n} rows", self.name);
    }
}

// ---------------------------------------------------------------------------
// Templates (a prepared database, copied for each run)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Db {
    Endpoint,
    Carrier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Schema and row 0 of every table.
    Fresh,
    /// A realistic number of rows per table, then every third row deleted (free pages, scattered use).
    Used,
}

pub const INS: u64 = 9_000_000;

/// How many rows the Used template preloads in a table.
pub fn preload(t: &Tab) -> u64 {
    match t.name.as_str() {
        "epoch_shares" => 18_000,
        "seen_last_copies" => 3_000,
        "work_records" => 2_000,
        "carrier_rows" | "outbox" | "carrier_state" | "outbox_state" => 120,
        "outbox_reservations" | "carrier_reservations" => 768,
        "group_used_base_keys" => 600,
        "history" => 300,
        "group_heads" => 64,
        _ => {
            let by_size = 1_200_000 / t.row_bytes().max(1);
            by_size.clamp(4, 300) as u64
        }
    }
}

/// `only` limits the preload to one table (a small template for single-table cases); every
/// other table is created empty. `None` fills every table.
pub fn template(
    work: &Path,
    key: &[u8; 32],
    db: Db,
    fill: Fill,
    only: Option<&str>,
) -> (PathBuf, Vec<Tab>) {
    let dir = work.join(format!("tpl-{db:?}-{fill:?}-{}", only.unwrap_or("all")));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("store.db");
    let conn = open(&path, key).unwrap();
    conn.execute_batch(if db == Db::Endpoint {
        ENDPOINT_SQL
    } else {
        CARRIER_SQL
    })
    .unwrap();
    let tabs = load_tables(&conn);
    for t in tabs.iter().filter(|t| only.is_none_or(|o| o == t.name)) {
        let n = if fill == Fill::Fresh { 1 } else { preload(t) };
        conn.execute_batch("BEGIN").unwrap();
        for i in 0..n {
            t.insert(&conn, i, 0);
            if t.singleton {
                break;
            }
        }
        conn.execute_batch("COMMIT").unwrap();
    }
    if fill == Fill::Used {
        for t in tabs
            .iter()
            .filter(|t| !t.singleton && only.is_none_or(|o| o == t.name))
        {
            conn.execute_batch("BEGIN").unwrap();
            for i in (0..preload(t)).filter(|i| i % 3 == 1) {
                t.delete(&conn, i);
            }
            conn.execute_batch("COMMIT").unwrap();
        }
    }
    let r: (i64, i64, i64) = conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(r, (0, 0, 0), "template checkpoint");
    conn.close().map_err(|(_, e)| e).unwrap();
    (path, tabs)
}

// ---------------------------------------------------------------------------
// One measured case
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Ordinary,
    Essential,
    /// Sender-key hand-over accept only: owner decision 28 November 2026, 352 pages (measured worst case 344).
    HandOver,
    Cleanup,
    Carrier,
}

impl Class {
    pub fn allowance(self) -> usize {
        match self {
            Class::Ordinary | Class::Cleanup | Class::Carrier => 1024,
            Class::Essential => 320,
            Class::HandOver => 352,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Class::Ordinary => "ordinary 1,024",
            Class::Essential => "essential 320",
            Class::HandOver => "hand-over 352",
            Class::Cleanup => "cleanup 1,024",
            Class::Carrier => "carrier 1,024",
        }
    }
}

pub struct Ctx<'a> {
    pub conn: &'a Connection,
    pub tabs: &'a [Tab],
    dir: &'a Path,
    path: &'a Path,
    sampled: &'a Peaks,
    polled: &'a Peaks,
}

impl Ctx<'_> {
    pub fn tab(&self, name: &str) -> &Tab {
        self.tabs
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("no table {name}"))
    }
    pub fn sample(&self) {
        let s = sizes(self.dir, self.path);
        self.sampled.note(&s);
        self.polled.note(&s);
    }
    pub fn ins(&self, t: &str, i: u64) {
        self.tab(t).insert(self.conn, i, 0);
        self.sample();
    }
    pub fn upd(&self, t: &str, i: u64) {
        self.tab(t).update(self.conn, i, 1);
        self.sample();
    }
    pub fn del(&self, t: &str, i: u64) {
        self.tab(t).delete(self.conn, i);
        self.sample();
    }
    pub fn exec(&self, sql: &str) {
        self.conn.execute_batch(sql).unwrap();
        self.sample();
    }
}

#[derive(Debug, Clone)]
pub struct Result1 {
    pub label: String,
    pub db: Db,
    pub fill: Fill,
    pub config: Config,
    pub class: Class,
    pub est_rule: usize,
    pub est_tight: usize,
    pub row_bytes: usize,
    pub frames: i64,
    pub peak_pages: i64,
    pub hook_calls: i64,
    pub commit: bool,
    pub setup_ok: bool,
    pub hook_ok: bool,
    pub cross_ok: bool,
    pub frames_ok: bool,
    pub peak_ok: bool,
}

impl Result1 {
    /// The section 5 pass condition (frames and peak within the estimate, set-up and hook checks).
    pub fn pass(&self) -> bool {
        self.setup_ok && self.hook_ok && self.cross_ok && self.frames_ok && self.peak_ok
    }
    pub fn worst_pages(&self) -> i64 {
        self.frames.max(self.peak_pages)
    }
    pub fn over_class(&self) -> bool {
        self.worst_pages() as usize > self.class.allowance()
    }
}

pub fn cfg_name(c: &Config) -> &'static str {
    match (c.cache_spill, c.cache_size_pages) {
        (true, Some(_)) => "spill on, 64 KiB cache",
        (false, None) => "spill off, default cache",
        (true, None) => "spill on, default cache",
        (false, Some(_)) => "spill off, 64 KiB cache",
    }
}

pub struct CaseSpec<'a> {
    pub label: String,
    pub db: Db,
    pub class: Class,
    /// The rows (table, count) the operation writes or deletes, for the estimate.
    pub rows: Vec<(&'a str, usize)>,
    pub commit: bool,
}

/// Copies the template, applies the settings, runs `op`, and measures it as section 5 requires.
#[allow(clippy::too_many_arguments)]
pub fn run_case(
    work: &Path,
    key: &[u8; 32],
    template_path: &Path,
    tabs: &[Tab],
    fill: Fill,
    config: Config,
    spec: &CaseSpec,
    estimate_override: Option<usize>,
    op: &dyn Fn(&Ctx),
) -> Result1 {
    let dir = work.join("run");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("store.db");
    fs::copy(template_path, &path).unwrap();

    let mut conn = reopen(&path, key).unwrap();
    conn.execute_batch(&format!(
        "PRAGMA cache_spill = {};",
        if config.cache_spill { "ON" } else { "OFF" }
    ))
    .unwrap();
    if let Some(n) = config.cache_size_pages {
        conn.execute_batch(&format!("PRAGMA cache_size = {n};"))
            .unwrap();
    }
    let checkpoint: (i64, i64, i64) = conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    let log_start = sizes(&dir, &path).wal;

    let calls = Arc::new(AtomicI64::new(0));
    let frames = Arc::new(AtomicI64::new(0));
    {
        let (c, f) = (calls.clone(), frames.clone());
        conn.wal_hook(Some(
            move |_: &mut rusqlite::hooks::Wal, n: std::ffi::c_int| {
                c.fetch_add(1, Ordering::SeqCst);
                f.store(n as i64, Ordering::SeqCst);
                Ok(())
            },
        ))
        .unwrap();
    }
    let baseline = sizes(&dir, &path);
    let sampled = Arc::new(Peaks::default());
    let polled = Arc::new(Peaks::default());
    sampled.note(&baseline);
    polled.note(&baseline);
    let stop = Arc::new(AtomicBool::new(false));
    let poller = {
        let (stop, polled, dir, path) = (stop.clone(), polled.clone(), dir.clone(), path.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                polled.note(&sizes(&dir, &path));
                std::thread::sleep(Duration::from_micros(200));
            }
        })
    };
    {
        let ctx = Ctx {
            conn: &conn,
            tabs,
            dir: &dir,
            path: &path,
            sampled: &sampled,
            polled: &polled,
        };
        op(&ctx);
        ctx.sample();
    }
    stop.store(true, Ordering::Relaxed);
    poller.join().unwrap();

    let end = sizes(&dir, &path);
    let hook_calls = calls.load(Ordering::SeqCst);
    let frames_hook = frames.load(Ordering::SeqCst);
    let frames_file = if end.wal >= WAL_HEADER {
        ((end.wal - WAL_HEADER) / FRAME_BYTES) as i64
    } else {
        0
    };
    let row_list: Vec<usize> = spec
        .rows
        .iter()
        .flat_map(|(t, n)| {
            let b = tabs
                .iter()
                .find(|x| x.name == *t)
                .unwrap_or_else(|| panic!("no table {t}"))
                .row_bytes();
            std::iter::repeat_n(b, *n)
        })
        .collect();
    let est_rule = estimate_override.unwrap_or_else(|| estimate_rule(&row_list));
    let est_tight = estimate_tight(&row_list);
    let to_pages = |bytes: u64| ((bytes as i64 + PAGE as i64 - 1) / PAGE as i64).max(0);
    let extra = |p: &Peaks| {
        to_pages(
            p.total
                .load(Ordering::Relaxed)
                .saturating_sub(baseline.total()),
        )
    };
    let peak_pages = extra(&polled).max(extra(&sampled));
    let hook_ok = if spec.commit {
        hook_calls == 1
    } else {
        hook_calls == 0
    };
    let cross_ok = if spec.commit {
        frames_hook == frames_file
    } else {
        true
    };
    let frames_ok = if spec.commit {
        frames_hook as usize <= est_rule
    } else {
        true
    };
    let peak_ok = peak_pages as usize <= est_rule;
    drop(conn);
    let _ = fs::remove_dir_all(&dir);
    Result1 {
        label: spec.label.clone(),
        db: spec.db,
        fill,
        config,
        class: spec.class,
        est_rule,
        est_tight,
        row_bytes: row_list.iter().sum(),
        frames: frames_hook,
        peak_pages,
        hook_calls,
        commit: spec.commit,
        setup_ok: checkpoint == (0, 0, 0) && log_start == 0,
        hook_ok,
        cross_ok,
        frames_ok,
        peak_ok,
    }
}

/// Stand-in for the app's `SessionStore` adapter rule (owner decision, 28 November 2026): a libsignal
/// session or sender-key record over 512 KB is refused, the transaction rolls back, and nothing is stored.
pub fn store_record_checked(
    conn: &mut Connection,
    table: &str,
    record: &[u8],
) -> Result<(), String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let sql = match table {
        "sessions" => {
            "INSERT OR REPLACE INTO sessions(contact, record, updated_ms) VALUES (x'01', ?1, 0)"
        }
        "group_keys" => {
            "INSERT OR REPLACE INTO group_keys(group_id, member, generation, own, distribution_id, signing_public, sender_key_state, label_key, installed_ms) VALUES (x'01', x'02', 1, 0, x'03', x'04', ?1, x'05', 0)"
        }
        _ => return Err(format!("unknown table {table}")),
    };
    tx.execute(sql, [record]).map_err(|e| e.to_string())?;
    if record.len() > rec::SESSION {
        return Err(format!(
            "record of {} bytes is over 524,288; rolled back",
            record.len()
        )); // tx dropped: rollback
    }
    tx.commit().map_err(|e| e.to_string())
}
