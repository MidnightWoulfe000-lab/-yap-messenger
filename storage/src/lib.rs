//! Yap's encrypted local storage: SQLCipher 4.20 built with LibTomCrypt (see `build.rs`),
//! opened with the settings gate 1 measured (`experiments/sqlcipher-store`): a raw 256-bit key
//! (no passphrase derivation), 4096-byte pages, write-ahead log, `synchronous = FULL`,
//! `secure_delete = ON` and incremental auto-vacuum (local-storage-v1 section 5).
//!
//! The key is supplied by the host. Nothing here stores or derives it.

pub use rusqlite;
use rusqlite::{Connection, params};
use std::path::Path;

pub const PAGE: usize = 4096;
/// Typed tables of the endpoint database (storage-schema-v1), as measured in gate 1.
pub const ENDPOINT_SQL: &str = include_str!("schema_endpoint.sql");
/// Typed tables of the carrier database (storage-schema-v1), as measured in gate 1.
pub const CARRIER_SQL: &str = include_str!("schema_carrier.sql");
/// `meta` key of the "erasure pending" marker (local-storage-v1 section 5): its `ival` is the
/// working time the marker was first set.
pub const ERASURE_MARKER: &str = "erasure.pending_since_ms";

pub type Key = [u8; 32];

fn hex(key: &Key) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}

/// Opens the database at `path`, creating it with `schema_sql` when it has no tables yet (a new
/// file, or one whose creation was cut short). The schema is committed whole or not at all.
/// A wrong key, a damaged file or a file that is not a Yap database all fail here, never later.
pub fn open(path: &Path, key: &Key, schema_sql: &str) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex(key)))?;
    // After the key, before the first read or write of the file.
    conn.execute_batch(&format!("PRAGMA cipher_page_size = {PAGE};"))?;
    conn.execute_batch("PRAGMA cipher_memory_security = ON;")?;
    // SQLCipher logs every failed decrypt to stderr, including with a wrong key.
    let _ = conn.query_row("PRAGMA cipher_log_level = NONE", [], |_| Ok(()));
    // The first read proves the key; with a wrong key this is "file is not a database".
    let fresh = conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    })? == 0;
    if fresh {
        // auto_vacuum only takes effect on a database that has no tables yet.
        conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL;")?;
    }
    let mode: String = conn.query_row("PRAGMA journal_mode = WAL;", [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(rusqlite::Error::InvalidParameterName(
            "journal_mode did not switch to WAL".into(),
        ));
    }
    conn.execute_batch("PRAGMA synchronous = FULL; PRAGMA secure_delete = ON;")?;
    if fresh {
        // Rolled back when dropped, so a failure part way leaves no tables behind.
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(schema_sql)?;
        tx.commit()?;
    }
    Ok(conn)
}

/// A truncating checkpoint: `(busy, log frames, frames checkpointed)`. `busy = 1` means a
/// reader blocked it. Only this mode removes old copies from the log (gate 3, slice B).
pub fn checkpoint_truncate(conn: &Connection) -> rusqlite::Result<(i64, i64, i64)> {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })
}

/// Marks that keys were deleted and the log still needs a truncating checkpoint. Call it in the
/// same transaction that deletes the keys. Keeps the time of the first call.
pub fn set_erasure_pending(conn: &Connection, now_ms: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO meta(key, ival) VALUES (?1, ?2)",
        params![ERASURE_MARKER, now_ms],
    )?;
    Ok(())
}

pub fn erasure_pending_since(conn: &Connection) -> Option<i64> {
    conn.query_row(
        "SELECT ival FROM meta WHERE key = ?1",
        [ERASURE_MARKER],
        |r| r.get(0),
    )
    .ok()
}

/// Start-up rule: if the marker is set, run the truncating checkpoint before normal work and
/// clear the marker only after it succeeded. Returns true when nothing is pending any more.
pub fn finish_erasure(conn: &Connection) -> rusqlite::Result<bool> {
    if erasure_pending_since(conn).is_none() {
        return Ok(true);
    }
    if checkpoint_truncate(conn)?.0 != 0 {
        return Ok(false);
    }
    conn.execute("DELETE FROM meta WHERE key = ?1", [ERASURE_MARKER])?;
    Ok(true)
}
