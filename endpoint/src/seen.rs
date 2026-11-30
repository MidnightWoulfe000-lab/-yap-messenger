//! The seen-last-copy table (local storage §5, mesh v3.1 §1.4): the relay keys of envelopes this
//! phone was sent as a last copy in the last 24 hours, so it declines another one. At most
//! 200,000 rows; when full the oldest is dropped (the cost is one extra last copy). A record
//! ends at exactly seen + 24 hours.
use yap_sqlcipher::rusqlite::{Connection, OptionalExtension, Result, params};

pub const CAP: i64 = 200_000;
pub const LIFE_MS: i64 = 24 * 3_600_000;

/// Records `key` as seen at `now_ms`. Returns false if it was already recorded and still live.
pub fn record(conn: &Connection, key: &[u8], now_ms: i64) -> Result<bool> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM seen_last_copies WHERE seen_ms <= ?1",
        [now_ms - LIFE_MS],
    )?;
    let had = tx
        .query_row(
            "SELECT 1 FROM seen_last_copies WHERE relay_key = ?1",
            [key],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !had {
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM seen_last_copies", [], |r| r.get(0))?;
        if count >= CAP {
            tx.execute(
                "DELETE FROM seen_last_copies WHERE relay_key = (SELECT relay_key FROM seen_last_copies ORDER BY seen_ms, relay_key LIMIT 1)",
                [],
            )?;
        }
        tx.execute(
            "INSERT INTO seen_last_copies(relay_key, seen_ms) VALUES (?1, ?2)",
            params![key, now_ms],
        )?;
    }
    tx.commit()?;
    Ok(!had)
}

/// Whether `key` was sent as a last copy within the last 24 hours.
pub fn seen(conn: &Connection, key: &[u8], now_ms: i64) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM seen_last_copies WHERE relay_key = ?1 AND seen_ms > ?2",
            params![key, now_ms - LIFE_MS],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}
