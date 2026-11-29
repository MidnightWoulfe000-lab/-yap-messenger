//! The endpoint's durable home: one encrypted SQLCipher database owned by native code
//! (local-storage-v1). The host supplies the database key and sends small requests; the
//! engine state never crosses the host boundary and nothing is returned before the commit.
//!
//! Stage 1 keeps the engine's state as one snapshot row in `meta` inside the typed schema.
//! Moving the contents into the typed tables follows with the stages that change the engine.
use crate::engine::{self, State};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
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
        let (state, data) =
            futures::executor::block_on(engine::transact(state.take(), op, &request.args, now))?;
        let view = state.view()?;
        let snapshot = serde_json::to_vec(&state)?;
        let deletes_keys = matches!(op, "retire" | "clear_history");
        let tx = self.conn.transaction()?;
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

    /// Truncates the write-ahead log. For tests and orderly shutdown.
    pub fn checkpoint(&self) -> Result<()> {
        ensure!(
            checkpoint_truncate(&self.conn)?.0 == 0,
            "checkpoint blocked"
        );
        Ok(())
    }
}
