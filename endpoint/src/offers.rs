//! Stage 5 port of `experiments/gate6-offers` (review item B12). Not yet called by the mesh.
//! Original header: gate 6 slice B (review item B12): offer, want, reservation and waiting-line accounting, run on
//! gate 1's real SQLCipher schema (`carrier_*` and `outbox_*` tables). Rules come from mesh v3.1 §1.4
//! ("States", "Reserving copies", "Paging", "Budget") and storage-schema §1.9 and §3.
//!
//! Test harness only. Not linked into the app. Not reviewed. Time is a number of milliseconds passed in
//! by the caller (a fake clock). Every period ends at exactly start + period (owner-approved): something
//! that started at `t` and lasts `p` has expired when `now >= t + p`, and is still live at `t + p - 1`.
//! A restart is `Store::reopen`, which counts every leftover reservation as spent.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use yap_sqlcipher::rusqlite::{self, Connection, OptionalExtension, params};
use yap_sqlcipher::{CARRIER_SQL, ENDPOINT_SQL};

pub const MAX_ENTRIES: usize = 64;
pub const MAX_LINKS: usize = 12;
pub const MAX_RESERVATIONS: i64 = (MAX_LINKS * MAX_ENTRIES) as i64; // 768
pub const SETTLED_CAP: usize = 20_000;
pub const PAGE_ROWS: usize = 128;
pub const WANT_WAIT_MS: u64 = 10_000;
pub const ACK_WAIT_MS: u64 = 30_000;
pub const BACKOFF_FIRST_MS: u64 = 30_000;
pub const BACKOFF_MAX_MS: u64 = 600_000;
pub const BUDGET_ENTRIES: usize = 600;
pub const BUDGET_PERIOD_MS: u64 = 60_000;
pub const LINE_RETRY_MS: u64 = 5_000;
pub const FRONT_WINDOW_MS: u64 = 10_000;

pub type Key = Vec<u8>;
pub type OfferId = [u8; 8];
/// (ordering time, relay key): the paging order.
pub type Cursor = (i64, Key);

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Err {
    Db(String),
    /// A WANT or ACK that the rules refuse (wrong length, bits past the count, index past the count).
    Refused(&'static str),
    /// A WANT or ACK that is ignored (unknown offer, second WANT, duplicate ACK).
    Ignored,
}
impl From<rusqlite::Error> for Err {
    fn from(e: rusqlite::Error) -> Err {
        Err::Db(e.to_string())
    }
}
type R<T> = Result<T, Err>;

// ---------------------------------------------------------------------------------------- store

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flavour {
    /// Carrier database: rows are deleted when available and reserved copies are both zero.
    Carrier,
    /// Endpoint database outbox: own envelopes; rows live until expiry or receipt (not decided here).
    Outbox,
}

pub struct Store {
    pub conn: Connection,
    pub flavour: Flavour,
    path: PathBuf,
    key: [u8; 32],
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Copies {
    pub available: i64,
    pub reserved: i64,
    pub spent: i64,
    pub starting: i64,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Entry {
    pub key: Key,
    /// 0 = a last copy (nothing reserved), otherwise the copies reserved for this entry.
    pub given: u8,
}

impl Store {
    pub fn create(path: &Path, key: &[u8; 32], flavour: Flavour) -> Store {
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let conn = yap_sqlcipher::open(
            path,
            key,
            match flavour {
                Flavour::Carrier => CARRIER_SQL,
                Flavour::Outbox => ENDPOINT_SQL,
            },
        )
        .unwrap();
        if flavour == Flavour::Carrier {
            conn.execute("INSERT INTO carrier_counters VALUES (1,0,0,0,0)", [])
                .unwrap();
        }
        Store {
            conn,
            flavour,
            path: path.to_path_buf(),
            key: *key,
        }
    }

    /// Production open (stage 5b): opens or creates the database at `path` with the carrier or
    /// endpoint schema, waits up to 5 s for another connection's write, and counts every
    /// reservation left by a crash as spent.
    pub fn attach(path: &Path, key: &[u8; 32], flavour: Flavour) -> R<Store> {
        let conn = yap_sqlcipher::open(
            path,
            key,
            match flavour {
                Flavour::Carrier => CARRIER_SQL,
                Flavour::Outbox => ENDPOINT_SQL,
            },
        )?;
        conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
        if flavour == Flavour::Carrier {
            conn.execute(
                "INSERT OR IGNORE INTO carrier_counters VALUES (1,0,0,0,0)",
                [],
            )?;
        }
        let mut s = Store {
            conn,
            flavour,
            path: path.to_path_buf(),
            key: *key,
        };
        s.recover()?;
        Ok(s)
    }

    /// The stored envelope: (class, starting copies, bytes).
    pub fn envelope(&self, key: &[u8]) -> Option<(i64, i64, Vec<u8>)> {
        let sql = match self.flavour {
            Flavour::Carrier => {
                "SELECT class, starting_copies, ciphertext FROM carrier_rows WHERE relay_key = ?1"
            }
            Flavour::Outbox => {
                "SELECT class, starting_copies, envelope FROM outbox WHERE relay_key = ?1"
            }
        };
        self.conn
            .query_row(sql, params![key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()
            .ok()
            .flatten()
    }

    /// Carrier only: the stored effort stamp of a row.
    pub fn stamp(&self, key: &[u8]) -> Option<[u8; 8]> {
        let v: Vec<u8> = self
            .conn
            .query_row(
                "SELECT stamp FROM carrier_stamps WHERE relay_key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()?;
        v.try_into().ok()
    }

    /// A restart: close, open again, and count every reservation left behind as spent (storage §1.9, §3.2).
    pub fn reopen(self) -> Store {
        let (path, key, flavour) = (self.path.clone(), self.key, self.flavour);
        drop(self.conn);
        let conn = yap_sqlcipher::open(&path, &key, "").unwrap();
        let mut s = Store {
            conn,
            flavour,
            path,
            key,
        };
        s.recover().unwrap();
        s
    }

    fn t(&self) -> (&'static str, &'static str, &'static str) {
        match self.flavour {
            Flavour::Carrier => ("carrier_rows", "carrier_state", "carrier_reservations"),
            Flavour::Outbox => ("outbox", "outbox_state", "outbox_reservations"),
        }
    }

    fn recover(&mut self) -> R<()> {
        let (_, st, res) = self.t();
        let tx = self.conn.transaction()?;
        tx.execute(
            &format!(
                "UPDATE {st} SET copies_spent = copies_spent + COALESCE((SELECT SUM(given) FROM {res} r WHERE r.relay_key = {st}.relay_key),0)
                 WHERE relay_key IN (SELECT relay_key FROM {res})"
            ),
            [],
        )?;
        tx.execute(&format!("DELETE FROM {res}"), [])?;
        tx.commit()?;
        self.sweep_empty()
    }

    /// Insert an envelope (a small stand-in body) holding `copies` of `starting`. `order_ms` is the
    /// acceptance time (carrier) or creation time (outbox); the paging order is (order_ms, relay_key).
    pub fn add(
        &mut self,
        key: &[u8],
        class: i64,
        starting: i64,
        copies: i64,
        order_ms: i64,
        expires_ms: i64,
    ) -> R<()> {
        let body = vec![7u8; 64];
        let tx = self.conn.transaction()?;
        match self.flavour {
            Flavour::Carrier => {
                tx.execute(
                    "INSERT INTO carrier_rows VALUES (?1,?2,?3,?4,?5)",
                    params![key, class, starting, expires_ms, body],
                )?;
                tx.execute(
                    "INSERT INTO carrier_state VALUES (?1,1,?2,0,0,?3,0,NULL,NULL,?4)",
                    params![key, copies, order_ms, body.len() as i64],
                )?;
                tx.execute(
                    "UPDATE carrier_counters SET carrier_rows = carrier_rows + 1, carrier_bytes = carrier_bytes + ?1",
                    params![body.len() as i64],
                )?;
            }
            Flavour::Outbox => {
                tx.execute(
                    "INSERT INTO outbox VALUES (?1,NULL,NULL,?2,?3,?4,?5,?6)",
                    params![key, class, starting, order_ms, expires_ms, body],
                )?;
                tx.execute(
                    "INSERT INTO outbox_state VALUES (?1,?2,0,0,?3)",
                    params![key, copies, order_ms],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Carrier only: many envelopes in one transaction (key list, acceptance times start at `order_start`).
    pub fn add_many(
        &mut self,
        keys: &[Key],
        class: i64,
        starting: i64,
        copies: i64,
        order_start: i64,
        expires_ms: i64,
    ) -> R<()> {
        assert_eq!(self.flavour, Flavour::Carrier);
        let body = vec![7u8; 64];
        let tx = self.conn.transaction()?;
        for (i, key) in keys.iter().enumerate() {
            tx.execute(
                "INSERT INTO carrier_rows VALUES (?1,?2,?3,?4,?5)",
                params![key, class, starting, expires_ms, body],
            )?;
            tx.execute(
                "INSERT INTO carrier_state VALUES (?1,1,?2,0,0,?3,0,NULL,NULL,?4)",
                params![key, copies, order_start + i as i64, body.len() as i64],
            )?;
        }
        tx.execute(
            "UPDATE carrier_counters SET carrier_rows = carrier_rows + ?2, carrier_bytes = carrier_bytes + ?1",
            params![body.len() as i64 * keys.len() as i64, keys.len() as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn exists(&self, key: &[u8]) -> bool {
        self.copies(key).is_some()
    }

    pub fn copies(&self, key: &[u8]) -> Option<Copies> {
        let (rows, st, res) = self.t();
        self.conn
            .query_row(
                &format!(
                    "SELECT s.copies_available, s.copies_spent, r.starting_copies,
                     COALESCE((SELECT SUM(given) FROM {res} x WHERE x.relay_key = s.relay_key),0)
                     FROM {st} s JOIN {rows} r ON r.relay_key = s.relay_key WHERE s.relay_key = ?1"
                ),
                params![key],
                |r| {
                    Ok(Copies {
                        available: r.get(0)?,
                        spent: r.get(1)?,
                        starting: r.get(2)?,
                        reserved: r.get(3)?,
                    })
                },
            )
            .optional()
            .unwrap()
    }

    pub fn reservation_rows(&self) -> i64 {
        let (_, _, res) = self.t();
        self.conn
            .query_row(&format!("SELECT COUNT(*) FROM {res}"), [], |r| r.get(0))
            .unwrap()
    }

    pub fn row_count(&self) -> i64 {
        let (rows, _, _) = self.t();
        self.conn
            .query_row(&format!("SELECT COUNT(*) FROM {rows}"), [], |r| r.get(0))
            .unwrap()
    }

    /// Carrier only: (rows, bytes) from the counters table.
    pub fn counters(&self) -> (i64, i64) {
        self.conn
            .query_row(
                "SELECT carrier_rows, carrier_bytes FROM carrier_counters",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    }

    /// Sum over every row of available + reserved + spent: the quantity that may never rise past starting.
    pub fn total_accounted(&self) -> i64 {
        let (_, st, res) = self.t();
        self.conn
            .query_row(
                &format!("SELECT COALESCE(SUM(copies_available + copies_spent),0) + (SELECT COALESCE(SUM(given),0) FROM {res}) FROM {st}"),
                [],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// The storage invariants: available + reserved + spent <= starting for every row; at most 768
    /// reservation rows; every reservation has its envelope; counters (carrier) match the rows.
    pub fn check_invariants(&self) {
        let (rows, st, res) = self.t();
        let bad: i64 = self
            .conn
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM {st} s JOIN {rows} r ON r.relay_key = s.relay_key WHERE
                     s.copies_available + s.copies_spent + (SELECT COALESCE(SUM(given),0) FROM {res} x WHERE x.relay_key = s.relay_key) > r.starting_copies"
                ),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            bad, 0,
            "a row accounts for more copies than it started with"
        );
        assert!(self.reservation_rows() <= MAX_RESERVATIONS);
        let orphans: i64 = self
            .conn
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM {res} WHERE relay_key NOT IN (SELECT relay_key FROM {st})"
                ),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(orphans, 0, "a reservation without its envelope");
        let states: i64 = self
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {st}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(states, self.row_count(), "state and row tables disagree");
        if self.flavour == Flavour::Carrier {
            let (n, b) = self.counters();
            let (cn, cb): (i64, i64) = self
                .conn
                .query_row(
                    "SELECT COUNT(*), COALESCE(SUM(bytes),0) FROM carrier_state",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!((n, b), (cn, cb), "counters disagree with the rows");
        }
    }

    /// One page of keys after `after`, in (order time, relay key) order. Stable when rows are added or removed.
    pub fn page(&self, after: &Option<Cursor>, limit: usize) -> Vec<Cursor> {
        let (col, tbl) = match self.flavour {
            Flavour::Carrier => ("accepted_ms", "carrier_state"),
            Flavour::Outbox => ("created_ms", "outbox"),
        };
        let (t, k) = after.clone().unwrap_or((i64::MIN, Vec::new()));
        let mut q = self
            .conn
            .prepare(&format!("SELECT {col}, relay_key FROM {tbl} WHERE ({col}, relay_key) > (?1, ?2) ORDER BY {col}, relay_key LIMIT ?3"))
            .unwrap();
        q.query_map(params![t, k, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|x| x.unwrap())
            .collect()
    }

    /// Reserve an offer in ONE transaction: each candidate with copies available gets
    /// floor(available / 2) given (1 available is a last copy: given 0, nothing reserved); a candidate with
    /// none available is left out. Returns the entries in order.
    pub fn reserve(&mut self, offer: &OfferId, candidates: &[Key]) -> R<Vec<Entry>> {
        let (_, st, res) = self.t();
        let tx = self.conn.transaction()?;
        let mut out = Vec::new();
        for k in candidates {
            let avail: Option<i64> = tx
                .query_row(
                    &format!("SELECT copies_available FROM {st} WHERE relay_key = ?1"),
                    params![k],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(avail) = avail else { continue };
            if avail <= 0 {
                continue;
            }
            let given = if avail == 1 { 0 } else { avail / 2 };
            if given > 0 {
                tx.execute(&format!("UPDATE {st} SET copies_available = copies_available - ?2 WHERE relay_key = ?1"), params![k, given])?;
                tx.execute(
                    &format!("INSERT INTO {res} VALUES (?1,?2,?3,?4)"),
                    params![offer.as_slice(), out.len() as i64, k, given],
                )?;
            }
            out.push(Entry {
                key: k.clone(),
                given: given as u8,
            });
        }
        tx.commit()?;
        Ok(out)
    }

    /// Release one reservation (safe only while no data has been sent): the copies go back to available.
    pub fn release(&mut self, offer: &OfferId, entry: usize) -> R<()> {
        self.finish(offer, entry, false)
    }

    /// An ACK, or an uncertain transfer: the reservation becomes spent copies. Never released.
    pub fn spend(&mut self, offer: &OfferId, entry: usize) -> R<()> {
        self.finish(offer, entry, true)
    }

    fn finish(&mut self, offer: &OfferId, entry: usize, spend: bool) -> R<()> {
        let (_, st, res) = self.t();
        let tx = self.conn.transaction()?;
        let row: Option<(Key, i64)> = tx
            .query_row(
                &format!("SELECT relay_key, given FROM {res} WHERE offer_id = ?1 AND entry = ?2"),
                params![offer.as_slice(), entry as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((k, given)) = row {
            tx.execute(
                &format!("DELETE FROM {res} WHERE offer_id = ?1 AND entry = ?2"),
                params![offer.as_slice(), entry as i64],
            )?;
            let col = if spend {
                "copies_spent"
            } else {
                "copies_available"
            };
            tx.execute(
                &format!("UPDATE {st} SET {col} = {col} + ?2 WHERE relay_key = ?1"),
                params![k, given],
            )?;
        }
        tx.commit()?;
        self.sweep_empty()
    }

    /// Carrier only: delete rows whose available and reserved copies are both zero (mesh §1.4).
    fn sweep_empty(&mut self) -> R<()> {
        if self.flavour != Flavour::Carrier {
            return Ok(());
        }
        let keys: Vec<Key> = {
            let mut q = self.conn.prepare(
                "SELECT relay_key FROM carrier_state WHERE copies_available = 0 AND relay_key NOT IN (SELECT relay_key FROM carrier_reservations)",
            )?;
            q.query_map([], |r| r.get(0))?.map(|x| x.unwrap()).collect()
        };
        for k in keys {
            self.delete_row(&k)?;
        }
        Ok(())
    }

    fn delete_row(&mut self, key: &[u8]) -> R<()> {
        let (rows, st, res) = self.t();
        let tx = self.conn.transaction()?;
        tx.execute(
            &format!("DELETE FROM {res} WHERE relay_key = ?1"),
            params![key],
        )?;
        let bytes: Option<i64> = if self.flavour == Flavour::Carrier {
            tx.query_row(
                "SELECT bytes FROM carrier_state WHERE relay_key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?
        } else {
            None
        };
        let n = tx.execute(
            &format!("DELETE FROM {st} WHERE relay_key = ?1"),
            params![key],
        )?;
        tx.execute(
            &format!("DELETE FROM {rows} WHERE relay_key = ?1"),
            params![key],
        )?;
        if n > 0 && self.flavour == Flavour::Carrier {
            tx.execute("UPDATE carrier_counters SET carrier_rows = carrier_rows - 1, carrier_bytes = carrier_bytes - ?1", params![bytes.unwrap_or(0)])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Eviction while offered: the row and its reservations go; the offer's entry is then answered as unavailable.
    pub fn evict(&mut self, key: &[u8]) -> R<()> {
        self.delete_row(key)
    }

    /// Expiry: rows whose expiry time has been reached (`expires_ms <= now`) are deleted with their reservations.
    pub fn expire(&mut self, now: i64) -> R<usize> {
        let (rows, _, _) = self.t();
        let keys: Vec<Key> = {
            let mut q = self.conn.prepare(&format!(
                "SELECT relay_key FROM {rows} WHERE expires_ms <= ?1"
            ))?;
            q.query_map(params![now], |r| r.get(0))?
                .map(|x| x.unwrap())
                .collect()
        };
        for k in &keys {
            self.delete_row(k)?;
        }
        Ok(keys.len())
    }
}

// ------------------------------------------------------------------------------- WANT and ACK frames

/// WANT payload: offer ID (8), status (1: 0 answered, 1 busy), 64-bit big-endian map (8). Exactly 17 bytes.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Want {
    pub offer: OfferId,
    pub busy: bool,
    pub map: u64,
}

pub fn encode_want(w: &Want) -> Vec<u8> {
    let mut v = w.offer.to_vec();
    v.push(w.busy as u8);
    v.extend_from_slice(&w.map.to_be_bytes());
    v
}

pub fn decode_want(b: &[u8]) -> R<Want> {
    if b.len() != 17 {
        return Err(Err::Refused("WANT length"));
    }
    if b[8] > 1 {
        return Err(Err::Refused("WANT status"));
    }
    Ok(Want {
        offer: b[..8].try_into().unwrap(),
        busy: b[8] == 1,
        map: u64::from_be_bytes(b[9..17].try_into().unwrap()),
    })
}

pub fn encode_ack(offer: &OfferId, entry: u8) -> Vec<u8> {
    let mut v = offer.to_vec();
    v.push(entry);
    v
}

// ------------------------------------------------------------------------------------------- link

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum EState {
    Offered,
    Sending,
    Uncertain,
    Settled,
}

#[derive(Debug, Clone)]
pub struct OfferEntry {
    pub entry: Entry,
    pub state: EState,
    /// The row was evicted while offered: no data is sent.
    pub unavailable: bool,
}

#[derive(Debug, Clone)]
pub struct Offer {
    pub id: OfferId,
    pub entries: Vec<OfferEntry>,
    pub sent_ms: u64,
    pub answered_ms: Option<u64>,
    start: Option<Cursor>,
}

/// One link's memory-only state. Cleared when the link closes (`close`); a new link starts afresh.
pub struct Link {
    pub offer: Option<Offer>,
    settled: VecDeque<Key>,
    settled_set: HashSet<Key>,
    cursor: Option<Cursor>,
    pub retry_at: u64,
    pub failures: u32,
}

impl Link {
    pub fn new() -> Link {
        Link {
            offer: None,
            settled: VecDeque::new(),
            settled_set: HashSet::new(),
            cursor: None,
            retry_at: 0,
            failures: 0,
        }
    }

    pub fn is_settled(&self, key: &[u8]) -> bool {
        self.settled_set.contains(key)
    }
    pub fn settled_len(&self) -> usize {
        self.settled.len()
    }

    fn settle(&mut self, key: &[u8]) {
        if self.settled_set.insert(key.to_vec()) {
            self.settled.push_back(key.to_vec());
            if self.settled.len() > SETTLED_CAP {
                let old = self.settled.pop_front().unwrap();
                self.settled_set.remove(&old);
            }
        }
    }

    /// Choose and reserve the next offer (at most 64 entries). Walks the store page by page from where
    /// this link's last page stopped, skipping settled keys before applying the limit. `None` while an
    /// offer is outstanding, before `retry_at`, or when a pass finds nothing (the next call starts a new pass).
    pub fn next_offer(&mut self, store: &mut Store, id: OfferId, now: u64) -> R<Option<Offer>> {
        if self.offer.is_some() || now < self.retry_at {
            return Ok(None);
        }
        let start = self.cursor.clone();
        let mut picked: Vec<Key> = Vec::new();
        'walk: loop {
            let page = store.page(&self.cursor, PAGE_ROWS);
            if page.is_empty() {
                break;
            }
            for c in page {
                self.cursor = Some(c.clone());
                if self.settled_set.contains(&c.1) {
                    continue;
                }
                picked.push(c.1);
                if picked.len() == MAX_ENTRIES {
                    break 'walk;
                }
            }
        }
        if picked.is_empty() {
            self.cursor = None;
            return Ok(None);
        }
        let entries = store.reserve(&id, &picked)?;
        if entries.is_empty() {
            return Ok(None);
        }
        let o = Offer {
            id,
            entries: entries
                .into_iter()
                .map(|e| OfferEntry {
                    entry: e,
                    state: EState::Offered,
                    unavailable: false,
                })
                .collect(),
            sent_ms: now,
            answered_ms: None,
            start,
        };
        self.offer = Some(o.clone());
        Ok(Some(o))
    }

    fn back_off(&mut self, now: u64, in_line: bool) {
        self.failures += 1;
        let d = (BACKOFF_FIRST_MS << (self.failures - 1).min(10)).min(BACKOFF_MAX_MS);
        self.retry_at = now + if in_line { LINE_RETRY_MS } else { d };
    }

    /// Release every reservation of the offer and go back to Not offered (busy WANT, no WANT).
    fn abandon(&mut self, store: &mut Store, now: u64, in_line: bool) -> R<()> {
        if let Some(o) = self.offer.take() {
            for (i, e) in o.entries.iter().enumerate() {
                if e.entry.given > 0 {
                    store.release(&o.id, i)?;
                }
            }
            self.cursor = o.start;
        }
        self.back_off(now, in_line);
        Ok(())
    }

    /// A WANT arrived. Returns the indexes to send as data (wanted and still stored). Wanted entries whose
    /// row was evicted are answered as unavailable (no data, reservation already gone). Unwanted entries are
    /// released and settled. A busy WANT releases everything and settles nothing.
    pub fn on_want(
        &mut self,
        store: &mut Store,
        frame: &[u8],
        now: u64,
        in_line: bool,
    ) -> R<Vec<usize>> {
        let w = decode_want(frame)?;
        let Some(o) = self.offer.as_ref() else {
            return Err(Err::Ignored);
        };
        if o.id != w.offer || o.answered_ms.is_some() {
            return Err(Err::Ignored);
        }
        let n = o.entries.len();
        if n < 64 && (w.map >> n) != 0 {
            return Err(Err::Refused("WANT bits past the entry count"));
        }
        if w.busy {
            self.abandon(store, now, in_line)?;
            return Ok(vec![]);
        }
        self.failures = 0;
        let mut send = Vec::new();
        let mut unwanted = Vec::new();
        {
            let o = self.offer.as_mut().unwrap();
            o.answered_ms = Some(now);
            for (i, e) in o.entries.iter_mut().enumerate() {
                if (w.map >> i) & 1 == 1 {
                    if store.exists(&e.entry.key) {
                        e.state = EState::Sending;
                        send.push(i);
                    } else {
                        e.unavailable = true;
                        e.state = EState::Settled;
                    }
                } else {
                    e.state = EState::Settled;
                    unwanted.push(i);
                }
            }
        }
        let id = self.offer.as_ref().unwrap().id;
        for i in unwanted {
            let (given, key) = {
                let e = &self.offer.as_ref().unwrap().entries[i].entry;
                (e.given, e.key.clone())
            };
            if given > 0 {
                store.release(&id, i)?;
            }
            self.settle(&key);
        }
        self.finish_if_done();
        Ok(send)
    }

    /// An ACK for an entry of the outstanding offer: the reservation is spent and the key settled.
    pub fn on_ack(&mut self, store: &mut Store, frame: &[u8]) -> R<()> {
        if frame.len() != 9 {
            return Err(Err::Refused("ACK length"));
        }
        let id: OfferId = frame[..8].try_into().unwrap();
        let idx = frame[8] as usize;
        let Some(o) = self.offer.as_mut() else {
            return Err(Err::Ignored);
        };
        if o.id != id {
            return Err(Err::Ignored);
        }
        if idx >= o.entries.len() {
            return Err(Err::Refused("ACK index"));
        }
        if o.entries[idx].state != EState::Sending {
            return Err(Err::Ignored);
        }
        o.entries[idx].state = EState::Settled;
        let (given, key) = (o.entries[idx].entry.given, o.entries[idx].entry.key.clone());
        if given > 0 {
            store.spend(&id, idx)?;
        }
        self.settle(&key);
        self.finish_if_done();
        Ok(())
    }

    fn finish_if_done(&mut self) {
        let done = self.offer.as_ref().is_some_and(|o| {
            o.answered_ms.is_some()
                && !o
                    .entries
                    .iter()
                    .any(|e| e.state == EState::Sending || e.state == EState::Offered)
        });
        if done {
            self.offer = None;
        }
    }

    /// Timers: no WANT by `sent + 10 s` releases and backs off; no ACK by `answered + 30 s` makes the entry
    /// Uncertain, spent, and eligible to be offered again.
    pub fn tick(&mut self, store: &mut Store, now: u64, in_line: bool) -> R<()> {
        let Some(o) = self.offer.as_ref() else {
            return Ok(());
        };
        match o.answered_ms {
            None if now >= o.sent_ms + WANT_WAIT_MS => self.abandon(store, now, in_line)?,
            Some(a) if now >= a + ACK_WAIT_MS => {
                let id = o.id;
                let o = self.offer.as_mut().unwrap();
                let mut any = false;
                for i in 0..o.entries.len() {
                    if o.entries[i].state == EState::Sending {
                        o.entries[i].state = EState::Uncertain;
                        if o.entries[i].entry.given > 0 {
                            store.spend(&id, i)?;
                        }
                        any = true;
                    }
                }
                if any {
                    // Uncertain entries may be offered again later: walk this link's store again from the offer's start.
                    self.cursor = self.offer.as_ref().unwrap().start.clone();
                }
                self.offer = None;
            }
            _ => {}
        }
        Ok(())
    }

    /// The link closes: unsent reservations are released; anything sent and not acknowledged is spent. State clears.
    pub fn close(mut self, store: &mut Store) -> R<()> {
        if let Some(o) = self.offer.take() {
            for (i, e) in o.entries.iter().enumerate() {
                if e.entry.given == 0 {
                    continue;
                }
                match e.state {
                    EState::Offered => store.release(&o.id, i)?,
                    EState::Sending => store.spend(&o.id, i)?,
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

impl Default for Link {
    fn default() -> Self {
        Link::new()
    }
}

// ----------------------------------------------------------------------------- budget and the line

pub type LinkId = u32;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Answer {
    Answered,
    Busy,
}

/// The answering phone's budget (600 entries over a rolling minute) and its waiting line (mesh v3.1 §1.4).
pub struct Responder {
    answered: VecDeque<(u64, usize)>,
    line: VecDeque<LinkId>,
    need: HashMap<LinkId, usize>,
    /// When the current front link became the front (its held budget starts building from here).
    front_since: u64,
    window: Option<(u64, u64)>,
}

impl Responder {
    pub fn new() -> Responder {
        Responder {
            answered: VecDeque::new(),
            line: VecDeque::new(),
            need: HashMap::new(),
            front_since: 0,
            window: None,
        }
    }

    pub fn line(&self) -> Vec<LinkId> {
        self.line.iter().copied().collect()
    }

    /// Entries answered within the rolling minute: an answer at `t` stops counting at exactly `t + 60,000`.
    pub fn used(&self, now: u64) -> usize {
        self.answered
            .iter()
            .filter(|(t, _)| t + BUDGET_PERIOD_MS > now)
            .map(|(_, n)| n)
            .sum()
    }

    pub fn free(&self, now: u64) -> usize {
        BUDGET_ENTRIES.saturating_sub(self.used(now))
    }

    /// The earliest time at or after `from` at which `need` entries are free.
    fn enough_at(&self, need: usize, from: u64) -> u64 {
        if self.free(from) >= need {
            return from;
        }
        let mut times: Vec<u64> = self
            .answered
            .iter()
            .map(|(t, _)| t + BUDGET_PERIOD_MS)
            .filter(|x| *x > from)
            .collect();
        times.sort();
        for x in times {
            if self.free(x) >= need {
                return x;
            }
        }
        u64::MAX
    }

    /// Move the line along to `now`: open the front link's 10-second window as soon as enough is held; if the
    /// window ran out unused, send the front to the back and give the next link its turn. Deterministic
    /// in `now` however rarely it is called.
    pub fn advance(&mut self, now: u64) {
        for _ in 0..=self.line.len() {
            let Some(&front) = self.line.front() else {
                self.window = None;
                return;
            };
            if self.window.is_none() {
                let at = self.enough_at(self.need[&front], self.front_since);
                if at <= now {
                    self.window = Some((at, at + FRONT_WINDOW_MS));
                } else {
                    return;
                }
            }
            let (_, end) = self.window.unwrap();
            if now >= end {
                self.line.pop_front();
                self.line.push_back(front);
                self.window = None;
                self.front_since = end;
            } else {
                return;
            }
        }
    }

    /// An `OFFER` of `entries` entries arrives on `link`. Answered whole or not at all.
    pub fn offer(&mut self, link: LinkId, entries: usize, now: u64) -> Answer {
        self.advance(now);
        if self.line.is_empty() {
            if self.free(now) >= entries {
                self.answered.push_back((now, entries));
                return Answer::Answered;
            }
            self.line.push_back(link);
            self.need.insert(link, entries);
            self.front_since = now;
            self.window = None;
            return Answer::Busy;
        }
        if self.line.front() == Some(&link) && self.window.is_some_and(|(s, e)| now >= s && now < e)
        {
            self.need.insert(link, entries);
            if self.free(now) >= entries {
                self.answered.push_back((now, entries));
                self.line.pop_front();
                self.need.remove(&link);
                self.window = None;
                self.front_since = now;
                self.advance(now);
                return Answer::Answered;
            }
            return Answer::Busy;
        }
        if self.line.contains(&link) {
            let changed = self.need.insert(link, entries) != Some(entries);
            if changed && self.line.front() == Some(&link) {
                self.window = None; // its need changed: the held budget is judged again
            }
        } else {
            self.line.push_back(link);
            self.need.insert(link, entries);
        }
        Answer::Busy
    }

    /// A link closes: it leaves the line, and budget held for it passes to the next.
    pub fn close(&mut self, link: LinkId, now: u64) {
        self.advance(now);
        let was_front = self.line.front() == Some(&link);
        self.line.retain(|l| *l != link);
        self.need.remove(&link);
        if was_front {
            self.window = None;
            self.front_since = now;
        }
        self.advance(now);
    }
}

impl Default for Responder {
    fn default() -> Self {
        Responder::new()
    }
}
