//! Durable, bounded custody of opaque envelopes. This never confirms delivery.
use crate::envelope::{Envelope, RelayKey, Token, MAX_ENVELOPE_BYTES};
use std::collections::{HashMap, VecDeque};
use std::error::Error;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};
use yap_sqlcipher::rusqlite::{self, params, Connection, Transaction};
pub use yap_sqlcipher::Key;

/// Tables of the carrier database. `relay_queue` holds one record per envelope (accepted time,
/// source, then the encoded envelope); `relay_routing` holds the nearby carriers' per-envelope
/// copies left (1 byte) and sender effort stamp (8 bytes), beside the queue so the queue record
/// format and the internet relay server are unchanged. A missing routing row means 1 copy, no stamp.
const RELAY_SQL: &str = "
CREATE TABLE relay_queue(key BLOB PRIMARY KEY, value BLOB NOT NULL) STRICT, WITHOUT ROWID;
CREATE TABLE relay_routing(key BLOB PRIMARY KEY, value BLOB NOT NULL) STRICT, WITHOUT ROWID;
CREATE TABLE relay_meta(key TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT, WITHOUT ROWID;
";
/// One row of the queue without its envelope: key, accepted time, source, expiry time and stored
/// record length, cut out of the record by SQL so scans never load 64 KiB envelopes. The expiry
/// is bytes 62..70 of the encoded envelope header, which starts after the 24-byte prefix.
const PEEK: &str = "SELECT key, substr(value, 1, 8), substr(value, 9, 16), substr(value, 87, 8), length(value) FROM relay_queue";
/// Spray-and-wait starting copy budget (owner decision, 25 Nov 2026).
pub const MAX_COPIES: u8 = 12;
const STORED_PREFIX: usize = 24;
pub type StoreResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy)]
pub struct Budget {
    pub envelopes: u32,
    pub bytes: usize,
}

/// Explicit operational limits; no implicit global or Sybil policy.
#[derive(Clone)]
pub struct RelayConfig {
    pub queue_envelopes: usize,
    /// Encoded bytes, excluding database/index/allocation overhead.
    pub queue_bytes: usize,
    pub recent_entries: usize,
    pub recent_lifetime: Duration,
    pub max_residence: Duration,
    pub max_connections: usize,
    pub rate_window: Duration,
    pub per_connection: Budget,
    pub global: Budget,
    pub max_future_skew_ms: u64,
    /// When full, delete the oldest carried envelopes to make room instead of
    /// rejecting new ones. For phones acting as carriers: their custody is
    /// best-effort and the original sender keeps retrying until a receipt. Keep
    /// this false for relays that promise custody (the internet relay server).
    pub evict_oldest_when_full: bool,
}

#[derive(Clone, Copy)]
pub struct Clock {
    pub unix_ms: u64,
    pub monotonic: Instant,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reject {
    RateLimited,
    Malformed,
    Expired,
    FutureDated,
    HopLimit,
    QueueFull,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    /// The commit completed. Only this and AlreadyStored confirm custody.
    Stored(RelayKey),
    AlreadyStored(RelayKey),
    /// NOT proof of current custody or recipient delivery.
    RecentlyForwarded,
    Rejected(Reject),
}

pub struct Forward {
    pub key: RelayKey,
    pub envelope: Envelope,
    /// Copies this holder may still hand out (spray and wait). 1 = deliver only
    /// directly to the recipient.
    pub copies: u8,
    /// Sender's effort stamp, carried unchanged. None for internet relay records.
    pub stamp: Option<[u8; 8]>,
}

struct Window {
    start: Instant,
    envelopes: u32,
    bytes: usize,
}

impl Window {
    fn new(start: Instant) -> Self {
        Self {
            start,
            envelopes: 0,
            bytes: 0,
        }
    }
    fn expired(&self, now: Instant, duration: Duration) -> bool {
        now.saturating_duration_since(self.start) >= duration
    }
    fn charge(&mut self, now: Instant, duration: Duration, budget: Budget, bytes: usize) -> bool {
        if self.expired(now, duration) {
            *self = Self::new(now);
        }
        if self.envelopes >= budget.envelopes || bytes > budget.bytes.saturating_sub(self.bytes) {
            return false;
        }
        self.envelopes += 1;
        self.bytes += bytes;
        true
    }
}

pub struct Relay {
    database: Connection,
    config: RelayConfig,
    recent: VecDeque<(RelayKey, Instant)>,
    connections: HashMap<Token, Window>,
    global: Window,
    clock_anchor: Clock,
}

fn invalid(message: &'static str) -> Box<dyn Error + Send + Sync> {
    io::Error::new(io::ErrorKind::InvalidData, message).into()
}

/// A peeked queue row: (key, accepted_ms, source, expires_ms, envelope length).
type Peek = (Vec<u8>, u64, Token, u64, usize);

fn peek_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(Vec<u8>, u64, Token, u64, usize)> {
    let key: Vec<u8> = row.get(0)?;
    let accepted: Vec<u8> = row.get(1)?;
    let source: Vec<u8> = row.get(2)?;
    let expires: Vec<u8> = row.get(3)?;
    let length: i64 = row.get(4)?;
    // Wrong lengths are caught by the caller's length check as an invalid record.
    let fixed = |bytes: &[u8]| -> [u8; 8] { bytes.try_into().unwrap_or([0; 8]) };
    let source: Token = source.as_slice().try_into().unwrap_or([0; 16]);
    Ok((
        key,
        u64::from_be_bytes(fixed(&accepted)),
        source,
        u64::from_be_bytes(fixed(&expires)),
        usize::try_from(length).unwrap_or(0),
    ))
}

/// All queue rows without their envelopes; the length is the envelope's, not the record's.
fn peek_rows(conn: &Connection) -> StoreResult<Vec<Peek>> {
    let mut statement = conn.prepare(PEEK)?;
    let rows = statement.query_map([], peek_row)?;
    let mut result = Vec::new();
    for row in rows {
        let row = row?;
        if row.4 <= STORED_PREFIX + crate::envelope::HEADER_BYTES
            || row.4 > STORED_PREFIX + MAX_ENVELOPE_BYTES
        {
            return Err(invalid("invalid stored relay record length"));
        }
        result.push((row.0, row.1, row.2, row.3, row.4 - STORED_PREFIX));
    }
    Ok(result)
}

fn parse_stored(value: &[u8]) -> StoreResult<(u64, Token, Envelope)> {
    if value.len() <= STORED_PREFIX || value.len() > STORED_PREFIX + MAX_ENVELOPE_BYTES {
        return Err(invalid("invalid stored relay record length"));
    }
    let accepted = u64::from_be_bytes(value[..8].try_into().unwrap());
    let source = value[8..24].try_into().unwrap();
    let envelope =
        Envelope::decode(&value[24..]).map_err(|_| invalid("invalid stored envelope"))?;
    Ok((accepted, source, envelope))
}

fn first<T>(result: rusqlite::Result<T>) -> StoreResult<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn meta_get(conn: &Connection, key: &str) -> StoreResult<Option<u64>> {
    let value: Option<i64> = first(conn.query_row(
        "SELECT value FROM relay_meta WHERE key = ?1",
        [key],
        |row| row.get(0),
    ))?;
    Ok(value.map(|v| v as u64))
}

fn meta_put(conn: &Connection, key: &str, value: u64) -> StoreResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO relay_meta(key, value) VALUES (?1, ?2)",
        params![key, value as i64],
    )?;
    Ok(())
}

impl Relay {
    /// Opens or creates the carrier database, encrypted with the host-supplied `key`. A wrong
    /// key or a damaged file is an error.
    pub fn open(
        path: impl AsRef<Path>,
        key: &Key,
        config: RelayConfig,
        clock: Clock,
    ) -> StoreResult<Self> {
        if config.queue_envelopes == 0
            || config.queue_bytes == 0
            || config.max_connections == 0
            || config.recent_entries == 0
            || config.recent_lifetime.is_zero()
            || config.max_residence.is_zero()
            || config.rate_window.is_zero()
            || config.per_connection.envelopes == 0
            || config.per_connection.bytes == 0
            || config.global.envelopes == 0
            || config.global.bytes == 0
        {
            return Err(invalid("relay limits must be nonzero"));
        }
        let database = yap_sqlcipher::open(path.as_ref(), key, RELAY_SQL)?;
        let transaction = database.unchecked_transaction()?;
        if let Some(schema) = meta_get(&transaction, "schema")? {
            if schema != 1 {
                return Err(invalid("unsupported relay database schema"));
            }
        }
        meta_put(&transaction, "schema", 1)?;
        let previous = meta_get(&transaction, "wall_high_water")?.unwrap_or(0);
        if clock.unix_ms < previous {
            return Err(invalid("clock rollback: relay remains closed"));
        }
        meta_put(&transaction, "wall_high_water", clock.unix_ms)?;
        {
            let mut bytes = 0usize;
            let mut count = 0usize;
            let mut statement = transaction.prepare("SELECT key, value FROM relay_queue")?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let row_key: Vec<u8> = row.get(0)?;
                let value: Vec<u8> = row.get(1)?;
                let (accepted, _, envelope) = parse_stored(&value)?;
                if accepted > clock.unix_ms || row_key != envelope.relay_key() {
                    return Err(invalid("relay database record/index mismatch"));
                }
                bytes = bytes
                    .checked_add(value.len() - STORED_PREFIX)
                    .ok_or_else(|| invalid("relay size overflow"))?;
                count += 1;
            }
            if count > config.queue_envelopes || bytes > config.queue_bytes {
                return Err(invalid("existing custody exceeds configured limits"));
            }
        }
        transaction.commit()?;
        let mut relay = Self {
            database,
            config,
            recent: VecDeque::new(),
            connections: HashMap::new(),
            global: Window::new(clock.monotonic),
            clock_anchor: clock,
        };
        relay.prune(clock)?;
        Ok(relay)
    }

    // While running, local time must advance even if wall time freezes or goes
    // backwards. Persist this high-water mark; reopen rejects an older clock.
    fn normalize_clock(&mut self, mut clock: Clock) -> Clock {
        let elapsed = clock
            .monotonic
            .saturating_duration_since(self.clock_anchor.monotonic)
            .as_millis()
            .min(u64::MAX as u128) as u64;
        clock.unix_ms = clock
            .unix_ms
            .max(self.clock_anchor.unix_ms.saturating_add(elapsed));
        self.clock_anchor = clock;
        clock
    }

    fn check_clock(&self, transaction: &Transaction<'_>, clock: Clock) -> StoreResult<()> {
        let previous = meta_get(transaction, "wall_high_water")?.unwrap_or(0);
        if clock.unix_ms < previous {
            return Err(invalid("clock rollback: no relay operations permitted"));
        }
        meta_put(transaction, "wall_high_water", clock.unix_ms)
    }

    fn prune_transaction(&self, transaction: &Transaction<'_>, clock: Clock) -> StoreResult<()> {
        self.check_clock(transaction, clock)?;
        for (key, accepted, _, expires_ms, _) in peek_rows(transaction)? {
            if expires_ms <= clock.unix_ms
                || Duration::from_millis(clock.unix_ms.saturating_sub(accepted))
                    >= self.config.max_residence
            {
                transaction.execute("DELETE FROM relay_queue WHERE key = ?1", [&key])?;
                transaction.execute("DELETE FROM relay_routing WHERE key = ?1", [&key])?;
            }
        }
        Ok(())
    }

    pub fn prune(&mut self, clock: Clock) -> StoreResult<()> {
        let clock = self.normalize_clock(clock);
        let transaction = self.database.unchecked_transaction()?;
        self.prune_transaction(&transaction, clock)?;
        transaction.commit()?;
        self.recent.retain(|(_, time)| {
            clock.monotonic.saturating_duration_since(*time) < self.config.recent_lifetime
        });
        Ok(())
    }

    fn charge(&mut self, source: Token, bytes: usize, clock: Clock) -> bool {
        // Rejected/malformed work is charged before parsing or hashing.
        if !self.global.charge(
            clock.monotonic,
            self.config.rate_window,
            self.config.global,
            bytes,
        ) {
            return false;
        }
        self.connections
            .retain(|_, window| !window.expired(clock.monotonic, self.config.rate_window));
        if !self.connections.contains_key(&source)
            && self.connections.len() >= self.config.max_connections
        {
            return false;
        }
        self.connections
            .entry(source)
            .or_insert_with(|| Window::new(clock.monotonic))
            .charge(
                clock.monotonic,
                self.config.rate_window,
                self.config.per_connection,
                bytes,
            )
    }

    pub fn admit(&mut self, bytes: &[u8], source: Token, clock: Clock) -> StoreResult<Admission> {
        self.admit_carried(bytes, source, 1, None, clock)
    }

    /// Admit with spray-and-wait routing data. `copies` is clamped to 1..=MAX_COPIES.
    /// An envelope already held keeps its existing routing data.
    pub fn admit_carried(
        &mut self,
        bytes: &[u8],
        source: Token,
        copies: u8,
        stamp: Option<[u8; 8]>,
        clock: Clock,
    ) -> StoreResult<Admission> {
        let clock = self.normalize_clock(clock);
        if !self.charge(source, bytes.len(), clock) {
            return Ok(Admission::Rejected(Reject::RateLimited));
        }
        let envelope = match Envelope::decode(bytes) {
            Ok(value) => value,
            Err(_) => return Ok(Admission::Rejected(Reject::Malformed)),
        };
        let header = envelope.header();
        if header.expires_ms <= clock.unix_ms {
            return Ok(Admission::Rejected(Reject::Expired));
        }
        if header.created_ms > clock.unix_ms.saturating_add(self.config.max_future_skew_ms) {
            return Ok(Admission::Rejected(Reject::FutureDated));
        }
        if header.hops == 0 {
            return Ok(Admission::Rejected(Reject::HopLimit));
        }
        let key = envelope.relay_key();
        let transaction = self.database.unchecked_transaction()?;
        self.prune_transaction(&transaction, clock)?;
        self.recent.retain(|(_, time)| {
            clock.monotonic.saturating_duration_since(*time) < self.config.recent_lifetime
        });
        let held: Option<i64> = first(transaction.query_row(
            "SELECT 1 FROM relay_queue WHERE key = ?1",
            [key.as_slice()],
            |r| r.get(0),
        ))?;
        let admission;
        if held.is_some() {
            admission = Admission::AlreadyStored(key);
        } else if let Some(index) = self.recent.iter().position(|(seen, _)| seen == &key) {
            let entry = self.recent.remove(index).unwrap();
            self.recent.push_back(entry); // LRU touch does not renew TTL
            admission = Admission::RecentlyForwarded;
        } else {
            let mut used = 0usize;
            let mut rows = Vec::new();
            for (row_key, accepted, _, _, length) in peek_rows(&transaction)? {
                used += length;
                rows.push((accepted, row_key, length));
            }
            let mut count = rows.len();
            let full = |count: usize, used: usize| {
                count >= self.config.queue_envelopes
                    || bytes.len() > self.config.queue_bytes.saturating_sub(used)
            };
            if full(count, used)
                && self.config.evict_oldest_when_full
                && bytes.len() <= self.config.queue_bytes
            {
                // Oldest first (ties broken by key so the order is stable).
                rows.sort();
                for (_, row_key, length) in rows {
                    if !full(count, used) {
                        break;
                    }
                    transaction.execute("DELETE FROM relay_queue WHERE key = ?1", [&row_key])?;
                    transaction.execute("DELETE FROM relay_routing WHERE key = ?1", [&row_key])?;
                    count -= 1;
                    used -= length;
                }
            }
            if full(count, used) {
                admission = Admission::Rejected(Reject::QueueFull);
            } else {
                let mut stored = Vec::with_capacity(STORED_PREFIX + bytes.len());
                stored.extend_from_slice(&clock.unix_ms.to_be_bytes());
                stored.extend_from_slice(&source);
                stored.extend_from_slice(bytes);
                transaction.execute(
                    "INSERT INTO relay_queue(key, value) VALUES (?1, ?2)",
                    params![key.as_slice(), stored],
                )?;
                let mut routing = [0u8; 9];
                routing[0] = copies.clamp(1, MAX_COPIES);
                if let Some(stamp) = stamp {
                    routing[1..].copy_from_slice(&stamp);
                }
                if routing != [1, 0, 0, 0, 0, 0, 0, 0, 0] {
                    transaction.execute(
                        "INSERT OR REPLACE INTO relay_routing(key, value) VALUES (?1, ?2)",
                        params![key.as_slice(), routing.as_slice()],
                    )?;
                }
                admission = Admission::Stored(key);
            }
        }
        transaction.commit()?;
        Ok(admission)
    }

    /// FIFO candidates, excluding the incoming connection. Retains custody.
    pub fn pending_for(
        &mut self,
        peer: Token,
        clock: Clock,
        limit: usize,
    ) -> StoreResult<Vec<Forward>> {
        self.prune(clock)?;
        // Order cheaply first, then decode only the envelopes actually returned.
        let mut order: Vec<(u64, RelayKey)> = Vec::new();
        for (key, accepted, source, _, _) in peek_rows(&self.database)? {
            if source != peer {
                let key: RelayKey = key
                    .as_slice()
                    .try_into()
                    .map_err(|_| invalid("invalid relay key"))?;
                order.push((accepted, key));
            }
        }
        order.sort();
        let mut result = Vec::new();
        for (_, key) in order {
            if result.len() >= limit {
                break;
            }
            let value: Option<Vec<u8>> = first(self.database.query_row(
                "SELECT value FROM relay_queue WHERE key = ?1",
                [key.as_slice()],
                |r| r.get(0),
            ))?;
            let Some(value) = value else {
                continue;
            };
            let (_, _, envelope) = parse_stored(&value)?;
            if let Some(envelope) = envelope.forwarded() {
                let (copies, stamp) = match self.routing(&key)? {
                    Some(row) => {
                        let stamp: [u8; 8] = row[1..].try_into().unwrap();
                        (row[0].max(1), (stamp != [0; 8]).then_some(stamp))
                    }
                    None => (1, None),
                };
                result.push(Forward {
                    key,
                    envelope,
                    copies,
                    stamp,
                });
            }
        }
        Ok(result)
    }

    fn routing(&self, key: &RelayKey) -> StoreResult<Option<Vec<u8>>> {
        let row: Option<Vec<u8>> = first(self.database.query_row(
            "SELECT value FROM relay_routing WHERE key = ?1",
            [key.as_slice()],
            |r| r.get(0),
        ))?;
        Ok(row.filter(|row| row.len() == 9))
    }

    /// Release RELAY custody after a next-link DURABLE custody acknowledgement.
    /// Never call this on the sender's outbox or merely for a GATT write ack.
    pub fn transfer_custody(&mut self, key: RelayKey, clock: Clock) -> StoreResult<bool> {
        let clock = self.normalize_clock(clock);
        let transaction = self.database.unchecked_transaction()?;
        self.prune_transaction(&transaction, clock)?;
        let removed =
            transaction.execute("DELETE FROM relay_queue WHERE key = ?1", [key.as_slice()])? > 0;
        transaction.execute("DELETE FROM relay_routing WHERE key = ?1", [key.as_slice()])?;
        transaction.commit()?;
        if removed {
            self.recent.retain(|(seen, time)| {
                seen != &key
                    && clock.monotonic.saturating_duration_since(*time)
                        < self.config.recent_lifetime
            });
            while self.recent.len() >= self.config.recent_entries {
                self.recent.pop_front();
            }
            self.recent.push_back((key, clock.monotonic));
        }
        Ok(removed)
    }

    /// Spray and wait: the next phone durably took `given` of our copies. Keep
    /// the rest; when none are left, release custody entirely. Returns copies left.
    pub fn hand_off(&mut self, key: RelayKey, given: u8, clock: Clock) -> StoreResult<u8> {
        let held: Option<i64> = first(self.database.query_row(
            "SELECT 1 FROM relay_queue WHERE key = ?1",
            [key.as_slice()],
            |r| r.get(0),
        ))?;
        if held.is_none() {
            return Ok(0);
        }
        let current = self
            .routing(&key)?
            .unwrap_or_else(|| vec![1, 0, 0, 0, 0, 0, 0, 0, 0]);
        let left = current[0].max(1).saturating_sub(given);
        if left == 0 {
            self.transfer_custody(key, clock)?;
            return Ok(0);
        }
        let clock = self.normalize_clock(clock);
        let transaction = self.database.unchecked_transaction()?;
        self.check_clock(&transaction, clock)?;
        let mut row = current;
        row[0] = left;
        transaction.execute(
            "INSERT OR REPLACE INTO relay_routing(key, value) VALUES (?1, ?2)",
            params![key.as_slice(), row.as_slice()],
        )?;
        transaction.commit()?;
        Ok(left)
    }

    pub fn queued_count(&self) -> StoreResult<u64> {
        let count: i64 = self
            .database
            .query_row("SELECT count(*) FROM relay_queue", [], |r| r.get(0))?;
        Ok(count as u64)
    }
    pub fn recent_count(&self) -> usize {
        self.recent.len()
    }
}
