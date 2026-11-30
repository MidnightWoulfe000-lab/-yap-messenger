//! The endpoint's durable home: one encrypted SQLCipher database owned by native code
//! (local-storage-v1). The host supplies the database key and sends small requests; the
//! engine state never crosses the host boundary and nothing is returned before the commit.
//!
//! Stage 1 keeps the engine's state as one snapshot row in `meta` inside the typed schema.
//! Moving the contents into the typed tables follows with the stages that change the engine.
use crate::bytes;
use crate::engine::{self, State};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use yap_core::envelope::Envelope;
use yap_sqlcipher::{
    ENDPOINT_SQL, Key, checkpoint_truncate, finish_erasure, open, rusqlite::Connection,
    rusqlite::params, set_erasure_pending,
};

const STATE_KEY: &str = "endpoint.state.v1";
const SETTINGS_KEY: &str = "host.settings.v1";
const SETTINGS_MAX: usize = 64 * 1024;

pub struct Vault {
    conn: Connection,
}

#[derive(Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    args: Value,
}

impl Vault {
    /// Opens or creates the database. A wrong key or a damaged file is an error. If a key
    /// deletion was left half-finished by a stop or crash, the log is cleaned first.
    pub fn open(path: &Path, key: &Key) -> Result<Self> {
        let conn = open(path, key, ENDPOINT_SQL)?;
        // The nearby carrier writes the same file from another connection.
        conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
        let vault = Self { conn };
        finish_erasure(&vault.conn)?;
        Ok(vault)
    }

    fn state(&self) -> Result<Option<State>> {
        let bytes: Option<Vec<u8>> = self
            .conn
            .query_row("SELECT bval FROM meta WHERE key = ?1", [STATE_KEY], |r| {
                r.get(0)
            })
            .ok();
        bytes
            .map(|b| serde_json::from_slice(&b).map_err(Into::into))
            .transpose()
    }

    /// Runs one request and returns the JSON answer. Operations that delete key material set the
    /// erasure marker in the same transaction and finish it right after the commit.
    pub fn execute(&mut self, input: &str, now: u64) -> String {
        match self.run(input, now) {
            Ok(value) => value.to_string(),
            Err(error) => json!({"ok":false,"error":error.to_string()}).to_string(),
        }
    }

    fn run(&mut self, input: &str, now: u64) -> Result<Value> {
        ensure!(
            input.len() <= 12 * 1024 * 1024,
            "native request exceeds limit"
        );
        let request: Request = serde_json::from_str(input)?;
        match request.op.as_str() {
            "settings_get" => {
                let text: Option<String> = self
                    .conn
                    .query_row(
                        "SELECT bval FROM meta WHERE key = ?1",
                        [SETTINGS_KEY],
                        |r| r.get::<_, Vec<u8>>(0),
                    )
                    .ok()
                    .and_then(|b| String::from_utf8(b).ok());
                let settings: Value = match text {
                    Some(t) => serde_json::from_str(&t)?,
                    None => json!({}),
                };
                return Ok(json!({"ok":true,"data":{"settings":settings}}));
            }
            "settings_set" => {
                let text = request
                    .args
                    .get("settings")
                    .map(Value::to_string)
                    .unwrap_or_default();
                ensure!(
                    !text.is_empty() && text.len() <= SETTINGS_MAX,
                    "settings too large"
                );
                self.conn.execute(
                    "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
                    params![SETTINGS_KEY, text.as_bytes()],
                )?;
                return Ok(json!({"ok":true,"data":{}}));
            }
            _ => {}
        }
        let mut state = self.state()?;
        // "init" on an existing identity is a plain view: the identity is never replaced.
        let op = if request.op == "init" && state.is_some() {
            "view"
        } else {
            request.op.as_str()
        };
        let (mut state, mut data) =
            futures::executor::block_on(engine::transact(state.take(), op, &request.args, now))?;
        let view = state.view()?;
        let queued = state.take_new_outbox();
        let kept = state.outbox_keys();
        if op == "pending" {
            self.fill_pending(&mut data)?;
        }
        let snapshot = serde_json::to_vec(&state)?;
        let deletes_keys = matches!(op, "retire" | "clear_history");
        let tx = self.conn.transaction()?;
        sync_outbox(&tx, &queued, &kept, now)?;
        tx.execute(
            "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
            params![STATE_KEY, snapshot],
        )?;
        if deletes_keys {
            set_erasure_pending(&tx, now as i64)?;
        }
        tx.commit()?;
        if deletes_keys {
            // Best effort here; the marker survives a failure and every start retries it.
            let _ = finish_erasure(&self.conn);
        }
        Ok(json!({"ok":true,"view":view,"data":data}))
    }

    /// The engine lists what is due by relay key; the destination and bytes come from the `outbox`
    /// table. A key whose row is missing is dropped from the answer.
    fn fill_pending(&self, data: &mut Value) -> Result<()> {
        let Some(list) = data.get_mut("packets").and_then(Value::as_array_mut) else {
            return Ok(());
        };
        let mut filled = Vec::new();
        for packet in list.drain(..) {
            if packet.get("bytes").is_some() {
                filled.push(packet);
                continue;
            }
            let key = bytes::decode(packet["key"].as_str().unwrap_or(""), 48)?;
            let row: Option<Vec<u8>> = self
                .conn
                .query_row(
                    "SELECT envelope FROM outbox WHERE relay_key = ?1",
                    [&key],
                    |r| r.get(0),
                )
                .ok();
            if let Some(raw) = row {
                let envelope = Envelope::decode(&raw)
                    .map_err(|_| anyhow::anyhow!("corrupt outbox envelope"))?;
                filled.push(json!({"kind":"envelope","destination":bytes::encode(&envelope.header().destination),"key":packet["key"],"bytes":bytes::encode(&raw)}));
            }
        }
        *list = filled;
        Ok(())
    }

    /// Truncates the write-ahead log. For tests and orderly shutdown.
    pub fn checkpoint(&self) -> Result<()> {
        ensure!(
            checkpoint_truncate(&self.conn)?.0 == 0,
            "checkpoint blocked"
        );
        Ok(())
    }
}

/// Writes new envelopes to `outbox` and `outbox_state` (all copies available, none spent) and
/// removes rows the engine no longer lists, with their state and reservations, in one
/// transaction with the snapshot. Copy counts are changed only by the offer code.
fn sync_outbox(
    tx: &yap_sqlcipher::rusqlite::Transaction<'_>,
    queued: &[engine::NewOutbox],
    kept: &std::collections::HashSet<Vec<u8>>,
    now: u64,
) -> Result<()> {
    for item in queued {
        let envelope = Envelope::decode(&item.bytes)
            .map_err(|_| anyhow::anyhow!("corrupt outbox envelope"))?;
        let header = envelope.header();
        tx.execute(
            "INSERT OR IGNORE INTO outbox(relay_key, chat_id, message_id, class, starting_copies, created_ms, expires_ms, envelope)              VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                item.key,
                item.contact.as_bytes(),
                item.message_id.as_bytes(),
                header.class,
                header.copies,
                item.created as i64,
                header.expires_ms as i64,
                item.bytes
            ],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO outbox_state(relay_key, copies_available, copies_spent, retired, updated_ms)              VALUES (?1, ?2, 0, 0, ?3)",
            params![item.key, header.copies, now as i64],
        )?;
    }
    let stored: Vec<Vec<u8>> = {
        let mut q = tx.prepare("SELECT relay_key FROM outbox")?;
        q.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    for key in stored.iter().filter(|k| !kept.contains(*k)) {
        tx.execute(
            "DELETE FROM outbox_reservations WHERE relay_key = ?1",
            [key],
        )?;
        tx.execute("DELETE FROM outbox_state WHERE relay_key = ?1", [key])?;
        tx.execute("DELETE FROM outbox WHERE relay_key = ?1", [key])?;
    }
    Ok(())
}
