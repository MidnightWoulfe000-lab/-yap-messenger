//! The endpoint's durable home: one encrypted SQLCipher database owned by native code
//! (local-storage-v1). The host supplies the database key and sends small requests; the
//! engine state never crosses the host boundary and nothing is returned before the commit.
//!
//! Stage 1 keeps the engine's state as one snapshot row in `meta` inside the typed schema.
//! Moving the contents into the typed tables follows with the stages that change the engine.
//!
//! Attachments (stage 4): the vault encrypts and cuts a file for sending, keeps incoming
//! manifests and pieces in the staged attachment store, and sends the profile photo to a
//! contact as soon as pairing is complete.
use crate::attachments::{Err as AttachErr, PUBLISHED, Store};
use crate::bytes;
use crate::engine::{
    self, AVATAR_CLEAR_NAME, AVATAR_NAME, GROUP_PHOTO_NAME, ONION_NAME, PROFILE_NAME_NAME,
    PUSH_ENDPOINT_NAME, State,
};
use anyhow::{Result, anyhow, ensure};
use rand::{TryRngCore, rngs::OsRng};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{Duration, Instant};
use yap_core::attachment::{
    self, CLASS_SMALL, KIND_FILE, KIND_PHOTO, KIND_VOICE, MAX_THUMB, Manifest, PIECE_MAX_BYTES,
    Piece, Yam1,
};
use yap_core::envelope::Envelope;
use yap_sqlcipher::{
    ENDPOINT_SQL, Key, checkpoint_truncate, finish_erasure, open,
    rusqlite::{OptionalExtension, params},
    set_erasure_pending,
};

mod flare;
#[cfg(test)]
mod flare_admission_tests;
#[cfg(test)]
mod flare_cleanup_tests;
#[cfg(test)]
mod flare_fanout_tests;
#[cfg(test)]
mod flare_record_tests;
#[cfg(test)]
mod flare_support;
#[cfg(test)]
mod flare_tests;
use flare::Kept;

const STATE_KEY: &str = "endpoint.state.v1";
const SETTINGS_KEY: &str = "host.settings.v1";
const PHOTO_KEY: &str = "profile.photo.v1";
const PROFILE_NAME_KEY: &str = "profile.name.v1";
/// This phone's own UnifiedPush address and onion address (with its week), as friends are told.
const PUSH_KEY: &str = "profile.push.v1";
const ONION_KEY: &str = "profile.onion.v1";
/// The photo version recorded for a friend who was last told there is no photo.
const NO_PHOTO: &[u8] = b"none";
const SETTINGS_MAX: usize = 64 * 1024;
/// Space for attachments, in bytes: the starting value of the owner's setting (5 GB).
pub const ATTACHMENT_SPACE: u64 = 5 * 1024 * 1024 * 1024;
/// The smallest and largest limit the setting accepts.
pub const ATTACHMENT_SPACE_MIN: u64 = 1024 * 1024;
pub const ATTACHMENT_SPACE_MAX: u64 = 1024 * 1024 * 1024 * 1024;
const LIMIT_KEY: &str = "attachments.limit";
const NOSPACE_PREFIX: &str = "nospace.";
const NOSPACE_KEEP: i64 = 200;
/// The largest plaintext that still fits the small-attachment limit (262,144 bytes encrypted).
pub const SMALL_PLAINTEXT_MAX: usize = attachment::SMALL_MAX_ENCRYPTED - 4 * attachment::TAG;
/// How long after a send of a group's picture it is sent again (three more times in all).
const GROUP_PHOTO_GAPS_MS: [i64; 3] = [5 * 60_000, 60 * 60_000, 24 * 60 * 60_000];
/// Pieces that arrive before their manifest are kept this long, and at most this many.
const EARLY_KEEP_MS: i64 = 60 * 60 * 1000;
const EARLY_MAX: i64 = 40;

pub struct Vault {
    store: Store,
    /// When the attachment maintenance last ran (monotonic, in memory only), and the shortest gap
    /// between two runs.
    last_maintained: Option<Instant>,
    maintain_every: Duration,
    #[cfg(test)]
    hooks: flare::Hooks,
}

#[derive(Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    args: Value,
}

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    OsRng
        .try_fill_bytes(&mut out)
        .expect("the system random source is available");
    out
}

/// A UnifiedPush address a friend may be woken at: https, short, no spaces or control characters.
fn valid_push_url(url: &str) -> bool {
    url.len() <= 512
        && url.starts_with("https://")
        && url.len() > 8
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// "address week": a version 3 onion address (56 base32 characters and ".onion") and an ISO week
/// such as "2026-W49".
fn valid_onion(value: &str) -> bool {
    let Some((address, week)) = value.split_once(' ') else {
        return false;
    };
    let host = address.strip_suffix(".onion").unwrap_or("");
    let w = week.as_bytes();
    host.len() == 56
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
        && w.len() == 8
        && w[..4].iter().all(u8::is_ascii_digit)
        && &w[4..6] == b"-W"
        && w[6..].iter().all(u8::is_ascii_digit)
}

/// The friends who may be told this phone's wake-up and onion addresses: ready, and paired in
/// person (`through` is empty). Someone added through a group never qualifies.
fn in_person_ready(view: &Value) -> Vec<String> {
    view["contacts"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|c| c["ready"] == true && c["through"].is_null())
                .filter_map(|c| c["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The three hidden values a friend can send about themselves, with how each is checked.
fn valid_value(name: &str, text: &str) -> bool {
    match name {
        PROFILE_NAME_NAME => true,
        PUSH_ENDPOINT_NAME => valid_push_url(text),
        ONION_NAME => valid_onion(text),
        _ => false,
    }
}

fn id_of(hex: &str) -> Result<[u8; 16]> {
    ensure!(hex.len() == 32, "invalid attachment id");
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)?;
    }
    Ok(out)
}

fn stream_manifest(m: &Yam1) -> Manifest {
    Manifest {
        plaintext_size: m.plaintext_size as usize,
        encrypted_size: m.encrypted_size as usize,
        segment_count: m.segments as usize,
        encrypted_sha256: m.sha256,
    }
}

impl Vault {
    /// Opens or creates the database. A wrong key or a damaged file is an error. If a key
    /// deletion was left half-finished by a stop or crash, the log is cleaned first.
    pub fn open(path: &Path, key: &Key) -> Result<Self> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        Self::open_at(path, key, now)
    }

    /// As `open`, with the clock the start-up sweep of friends flares judges expiry by.
    pub fn open_at(path: &Path, key: &Key, now: u64) -> Result<Self> {
        let conn = open(path, key, ENDPOINT_SQL)?;
        // The nearby carrier writes the same file from another connection.
        conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
        finish_erasure(&conn)?;
        flare::create_tables(&conn)?;
        let mut store = Store::attach(conn, &path.with_extension("attachments"), ATTACHMENT_SPACE)
            .map_err(|e| anyhow!("attachment folder: {e:?}"))?;
        let saved: Option<i64> = store
            .conn
            .query_row("SELECT ival FROM meta WHERE key = ?1", [LIMIT_KEY], |r| {
                r.get(0)
            })
            .ok();
        if let Some(limit) = saved {
            store.limit = limit as u64;
        }
        let mut vault = Self {
            store,
            last_maintained: None,
            maintain_every: Duration::from_secs(60),
            #[cfg(test)]
            hooks: Default::default(),
        };
        // The order at open is fixed (4.4): Flare's pre-recovery pass, then the store's recovery,
        // then Flare's sweep, all before the first view is built.
        vault.flare_prerecovery()?;
        vault
            .store
            .recover()
            .map_err(|e| anyhow!("attachment recovery: {e:?}"))?;
        // Early pieces used to be kept as `early.<id>.<offset>`, with no chat. Nobody can say whose
        // they were, so they are dropped and never applied. (New rows are `early.<chat>.<id>.<offset>`,
        // which always has at least three dots.)
        vault.store.conn.execute(
            "DELETE FROM meta WHERE key LIKE 'early.%'
             AND length(key) - length(replace(key, '.', '')) = 2",
            [],
        )?;
        vault.flare_open_sweep(now);
        Ok(vault)
    }

    fn state(&self) -> Result<Option<State>> {
        let Some(bytes) = self.meta_get(STATE_KEY) else {
            return Ok(None);
        };
        let mut state: State = serde_json::from_slice(&bytes)?;
        // Group events live in the typed `group_log` table, parents first (by depth).
        let mut stmt = self.store.conn.prepare(
            "SELECT group_id, event FROM group_log ORDER BY group_id, depth, event_hash",
        )?;
        let events = stmt
            .query_map([], |r| {
                Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
            })?
            .filter_map(|row| row.ok())
            .filter_map(|(g, e)| Some((g.try_into().ok()?, e)))
            .collect();
        state.hydrate_group_log(events);
        let mut stmt = self.store.conn.prepare(
            "SELECT group_id, candidate, attempt_id, request, state, deadline_ms, evidence_until_ms              FROM join_requests",
        )?;
        let joins = stmt
            .query_map([], |r| {
                Ok(engine::JoinRow {
                    group: r.get(0)?,
                    candidate: r.get(1)?,
                    attempt: r.get(2)?,
                    request: r.get(3)?,
                    state: r.get(4)?,
                    deadline: r.get::<_, i64>(5)? as u64,
                    evidence_until: r.get::<_, i64>(6)? as u64,
                })
            })?
            .filter_map(|row| row.ok())
            .collect();
        state.hydrate_joins(joins);
        Ok(Some(state))
    }

    fn meta_has(&self, key: &str) -> bool {
        self.store
            .conn
            .query_row("SELECT 1 FROM meta WHERE key = ?1", [key], |_| Ok(()))
            .is_ok()
    }

    fn meta_get(&self, key: &str) -> Option<Vec<u8>> {
        self.store
            .conn
            .query_row("SELECT bval FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .ok()
    }

    /// Changes the shortest gap between two runs of `attachment_maintain` (one minute by default).
    /// Only tests need it.
    pub fn set_maintenance_interval(&mut self, every: Duration) {
        self.maintain_every = every;
    }

    /// Periodic upkeep of the attachment store: retries outstanding deletions (`Store::retry_deleting`,
    /// at most 16 rows). Runs at most once per interval by the monotonic clock, does nothing when no
    /// row is `Deleting`, and never fails: an error is reported in the answer and retried next time.
    fn attachment_maintain(&mut self) -> Value {
        let due = self
            .last_maintained
            .is_none_or(|at| at.elapsed() >= self.maintain_every);
        if !due {
            return json!({"ran":false,"remaining":Value::Null,"failed":false});
        }
        self.last_maintained = Some(Instant::now());
        let waiting: Result<i64, _> = self.store.conn.query_row(
            "SELECT COUNT(*) FROM attachments WHERE state=?1",
            [crate::attachments::DELETING],
            |r| r.get(0),
        );
        match waiting {
            Ok(0) => json!({"ran":false,"remaining":0,"failed":false}),
            Ok(_) => match self.store.retry_deleting() {
                Ok(left) => json!({"ran":true,"remaining":left,"failed":false}),
                Err(_) => json!({"ran":true,"remaining":Value::Null,"failed":true}),
            },
            Err(_) => json!({"ran":false,"remaining":Value::Null,"failed":true}),
        }
    }

    /// Runs one request and returns the JSON answer. Operations that delete key material set the
    /// erasure marker in the same transaction and finish it right after the commit.
    pub fn execute(&mut self, input: &str, now: u64) -> String {
        match self.run(input, now) {
            Ok(value) => value.to_string(),
            Err(error) => {
                // A storage failure (SQLite or the file system) is told apart from a refusal by the
                // engine, which leaves the stored state as it was and must never lock the identity.
                let storage = error.chain().any(|cause| {
                    cause.is::<yap_sqlcipher::rusqlite::Error>() || cause.is::<std::io::Error>()
                });
                json!({"ok":false,"error":error.to_string(),"storage":storage}).to_string()
            }
        }
    }

    fn run(&mut self, input: &str, now: u64) -> Result<Value> {
        ensure!(
            input.len() <= 12 * 1024 * 1024,
            "native request exceeds limit"
        );
        let request: Request = serde_json::from_str(input)?;
        match request.op.as_str() {
            // A read only check the host makes for every group envelope it carries: no state
            // is written.
            "group_label_known" => {
                let raw = crate::bytes::decode(
                    request
                        .args
                        .get("bytes")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    65_536,
                )?;
                let known = match self.state()? {
                    Some(state) => state.group_label_known(&raw, now)?,
                    None => json!({"known": false}),
                };
                return Ok(json!({"ok":true,"data":known}));
            }
            // Read only: the labels the host should ask the internet relays for.
            "expected_labels" => {
                let arg = |name: &str, default: u64| {
                    request
                        .args
                        .get(name)
                        .and_then(Value::as_u64)
                        .unwrap_or(default)
                };
                let data = match self.state()? {
                    Some(state) => {
                        state.expected_labels(arg("since", 0), arg("until", u64::MAX), now)?
                    }
                    None => json!({"labels": []}),
                };
                return Ok(json!({"ok":true,"data":data}));
            }
            "settings_get" => {
                let text: Option<String> = self
                    .meta_get(SETTINGS_KEY)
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
                self.store.conn.execute(
                    "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
                    params![SETTINGS_KEY, text.as_bytes()],
                )?;
                return Ok(json!({"ok":true,"data":{}}));
            }
            "profile_photo_get" => {
                let photo = self.meta_get(PHOTO_KEY).map(|b| bytes::encode(&b));
                return Ok(json!({"ok":true,"data":{"photo":photo}}));
            }
            "profile_photo_set" => {
                match request.args.get("data").and_then(Value::as_str) {
                    Some(data) => {
                        let photo = bytes::decode(data, SMALL_PLAINTEXT_MAX)?;
                        ensure!(!photo.is_empty(), "empty photo");
                        self.store.conn.execute(
                            "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
                            params![PHOTO_KEY, photo],
                        )?;
                    }
                    None => {
                        self.store
                            .conn
                            .execute("DELETE FROM meta WHERE key = ?1", [PHOTO_KEY])?;
                    }
                }
                return Ok(json!({"ok":true,"data":{}}));
            }
            "profile_name_set" => {
                // The name friends are told about when it changes; the engine's own copy (for
                // pairing) still comes with each pairing call.
                let name: String = request
                    .args
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_control())
                    .collect();
                let name: String = name.trim().chars().take(32).collect();
                if name.is_empty() {
                    self.store
                        .conn
                        .execute("DELETE FROM meta WHERE key = ?1", [PROFILE_NAME_KEY])?;
                } else {
                    self.store.conn.execute(
                        "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
                        params![PROFILE_NAME_KEY, name.as_bytes()],
                    )?;
                }
                return Ok(json!({"ok":true,"data":{}}));
            }
            "push_endpoint_set" => {
                // This phone's UnifiedPush address, which friends paired in person are told
                // (empty means none: they stop waking this phone).
                let url = request
                    .args
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if url.is_empty() {
                    self.store
                        .conn
                        .execute("DELETE FROM meta WHERE key = ?1", [PUSH_KEY])?;
                } else {
                    ensure!(valid_push_url(url), "push address is not valid");
                    self.store.conn.execute(
                        "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
                        params![PUSH_KEY, url.as_bytes()],
                    )?;
                }
                return Ok(json!({"ok":true,"data":{}}));
            }
            "onion_set" => {
                // This phone's onion address for the given ISO week, told to friends paired in
                // person. An empty address clears it.
                let address = request
                    .args
                    .get("address")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if address.is_empty() {
                    self.store
                        .conn
                        .execute("DELETE FROM meta WHERE key = ?1", [ONION_KEY])?;
                } else {
                    let week = request
                        .args
                        .get("week")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let value = format!("{address} {week}");
                    ensure!(valid_onion(&value), "onion address is not valid");
                    self.store.conn.execute(
                        "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
                        params![ONION_KEY, value.as_bytes()],
                    )?;
                }
                return Ok(json!({"ok":true,"data":{}}));
            }
            "friend_endpoints" => {
                // What friends have told this phone: their wake-up address and onion address
                // (with the week it was made for and when it arrived, in milliseconds).
                let mut friends: std::collections::BTreeMap<String, Value> = Default::default();
                for (prefix, field) in [("push.from.", "push"), ("onion.from.", "onion")] {
                    let mut q = self.store.conn.prepare(
                        "SELECT key, ival, bval FROM meta WHERE key LIKE ?1 ESCAPE '\\'",
                    )?;
                    let rows = q.query_map([format!("{prefix}%")], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, Option<i64>>(1)?,
                            r.get::<_, Vec<u8>>(2)?,
                        ))
                    })?;
                    for (key, at, value) in rows.filter_map(|r| r.ok()) {
                        let contact = key[prefix.len()..].to_owned();
                        let Ok(text) = String::from_utf8(value) else {
                            continue;
                        };
                        let entry = friends
                            .entry(contact.clone())
                            .or_insert_with(|| json!({"contact":contact}));
                        if field == "push" {
                            entry["push"] = json!(text);
                        } else if let Some((address, week)) = text.split_once(' ') {
                            entry["onion"] = json!(address);
                            entry["onion_week"] = json!(week);
                            entry["onion_at"] = json!(at);
                        }
                    }
                }
                let list: Vec<Value> = friends.into_values().collect();
                return Ok(json!({"ok":true,"data":{"friends":list}}));
            }
            "attachment_limit_set" => {
                let limit = request
                    .args
                    .get("bytes")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                ensure!(
                    (ATTACHMENT_SPACE_MIN..=ATTACHMENT_SPACE_MAX).contains(&limit),
                    "the attachment limit must be between 1 MB and 1 TB"
                );
                self.store.conn.execute(
                    "INSERT OR REPLACE INTO meta(key, ival) VALUES (?1, ?2)",
                    params![LIMIT_KEY, limit as i64],
                )?;
                self.store.limit = limit;
                return Ok(json!({"ok":true,"data":self.space()}));
            }
            "attachment_limit_get" => {
                return Ok(json!({"ok":true,"data":self.space()}));
            }
            // Periodic upkeep from the host's pump: no identity needed, no state written here.
            "attachment_maintain" => {
                return Ok(json!({"ok":true,"data":self.attachment_maintain()}));
            }
            "flare_media" => {
                let id = id_of(request.args.get("id").and_then(Value::as_str).unwrap_or(""))?;
                return Ok(json!({"ok":true,"data":self.flare_media(&id, now)?}));
            }
            "attachment_get" => {
                let id = id_of(request.args.get("id").and_then(Value::as_str).unwrap_or(""))?;
                // A flare is served only while it is held, not hidden and not expired. Where that
                // cannot be read, it is refused.
                if self.is_flare(&id)? {
                    self.flare_servable(&id, now)?;
                }
                let (plain, m) = self.open_attachment(&id)?;
                return Ok(json!({"ok":true,"data":{"bytes":bytes::encode(&plain),
                    "mime":m.mime,"kind":m.kind,"name":m.name,"voice_ms":m.voice_ms}}));
            }
            _ => {}
        }
        self.prune_early(now);
        let sending = matches!(
            request.op.as_str(),
            "send_attachment" | "group_send_attachment"
        );
        let args = if sending {
            // The vault encrypts and stores the file, then hands the engine the manifest and pieces.
            self.prepare_attachment(&request.args, now)?
        } else {
            request.args.clone()
        };
        // A backup is made from what the vault holds: the profile name and photo live in `meta`.
        let args = if request.op == "backup_export" {
            let mut args = args;
            if let Some(map) = args.as_object_mut() {
                if !map.contains_key("name")
                    && let Some(n) = self.meta_get(PROFILE_NAME_KEY)
                {
                    map.insert("name".into(), json!(String::from_utf8_lossy(&n)));
                }
                if !map.contains_key("photo")
                    && let Some(p) = self.meta_get(PHOTO_KEY)
                {
                    map.insert("photo".into(), json!(bytes::encode(&p)));
                }
            }
            args
        } else {
            args
        };
        let result = match self.flare_dispatch(&request.op, &args, now) {
            Some(result) => result,
            None => self.step(&request.op, &args, now),
        };
        if result.is_err()
            && sending
            && let Some(id) = args.get("local_id").and_then(Value::as_str)
            && let Ok(id) = id_of(id)
        {
            self.delete_attachment(&id);
        }
        let (data, mut view) = result?;
        if let Some(v) = self.send_names(&view, now)? {
            view = v;
        }
        if let Some(v) = self.send_avatars(&view, now)? {
            view = v;
        }
        if let Some(v) = self.send_values(&view, now)? {
            view = v;
        }
        if let Some(v) = self.tidy_profile_files(&view, now)? {
            view = v;
        }
        if let Some(v) = self.send_group_photos(&view, now)? {
            view = v;
        }
        if let Some(v) = self.adopt_group_photos(&view, now)? {
            view = v;
        }
        self.add_attachments(&mut view);
        self.add_flares(&mut view, now);
        Self::hide_profile_files(&mut view);
        Ok(json!({"ok":true,"view":view,"data":data}))
    }

    /// One engine operation: run it, apply what it says about attachments, commit the new state.
    fn step(&mut self, op: &str, args: &Value, now: u64) -> Result<(Value, Value)> {
        self.step_with(op, args, now, &mut |_, _| Ok(()))
    }

    /// As `step`, with `extra` run inside the snapshot's own transaction (it sees the engine's answer).
    fn step_with(
        &mut self,
        op: &str,
        args: &Value,
        now: u64,
        extra: &mut dyn FnMut(&yap_sqlcipher::rusqlite::Transaction<'_>, &Value) -> Result<()>,
    ) -> Result<(Value, Value)> {
        let mut state = self.state()?;
        // "init" on an existing identity is a plain view: the identity is never replaced.
        let op = if op == "init" && state.is_some() {
            "view"
        } else {
            op
        };
        let (mut state, mut data) =
            futures::executor::block_on(engine::transact(state.take(), op, args, now))?;
        // A restore brings the profile name and photo with it; they are stored in the same
        // transaction as the state, so a crash leaves an empty store or a complete one.
        let restored_meta = data
            .as_object_mut()
            .and_then(|m| m.remove("_meta"))
            .filter(|_| op == "backup_restore");
        // Friends flares: the vault's part (admission, drain, later pieces) runs before the snapshot
        // is stored and the view is built. A failure returns the error, acknowledging nothing.
        let mut plan = self.flare_before_commit(&mut state, &data, now)?;
        // Clear history takes own posts too, which the engine keeps no record of: marked with the
        // snapshot, cleaned up after it and listed in `flare_gone`.
        if op == "clear_history" {
            plan.delete.extend(self.flare_ids()?);
        }
        let view = state.view()?;
        let queued = state.take_new_outbox();
        let kept = state.outbox_keys();
        if op == "pending" {
            self.fill_pending(&mut data)?;
        }
        let snapshot = serde_json::to_vec(&state)?;
        // Stored first: if the commit below fails, the sender's resend finds the bytes already there.
        if let Some(event) = data
            .get("attachment")
            .filter(|e| e.is_object() && e.get("flare").is_none())
        {
            self.apply_event(event, now);
        }
        let deletes_keys = matches!(op, "retire" | "clear_history");
        let doomed = if op == "clear_history" {
            // Every file goes, named by a message or not, except those of the messages still
            // shown: after "clear_history" those are only profile files, arrived or not.
            let kept: Vec<[u8; 16]> = view["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m["attachment"]["id"].as_str().and_then(|s| id_of(s).ok()))
                .collect();
            let mut doomed = self.doomed(op, args);
            doomed.retain(|id| !kept.contains(id));
            doomed
        } else if deletes_keys {
            self.doomed(op, args)
        } else if op == "group_leave_local" {
            // Leaving a group deletes the files of its attachments.
            self.doomed(op, &json!({"contact": args.get("group")}))
        } else {
            vec![]
        };
        if op == "clear_history" {
            self.store
                .conn
                .execute("DELETE FROM meta WHERE key LIKE 'nospace.%'", [])?;
        }
        let committed = (|| -> Result<()> {
            let tx = self.store.conn.transaction()?;
            sync_outbox(&tx, &queued, &kept, now)?;
            sync_group_log(&tx, &state, now)?;
            sync_join_requests(&tx, &state, now)?;
            tx.execute(
                "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
                params![STATE_KEY, snapshot],
            )?;
            if let Some(meta) = &restored_meta {
                let name: String = meta["name"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_control())
                    .collect();
                let name: String = name.trim().chars().take(32).collect();
                if !name.is_empty() {
                    tx.execute(
                        "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
                        params![PROFILE_NAME_KEY, name.as_bytes()],
                    )?;
                }
                if let Some(photo) = meta["photo"].as_str()
                    && let Ok(photo) = bytes::decode(photo, SMALL_PLAINTEXT_MAX)
                    && !photo.is_empty()
                {
                    tx.execute(
                        "INSERT OR REPLACE INTO meta(key, bval) VALUES (?1, ?2)",
                        params![PHOTO_KEY, photo],
                    )?;
                }
            }
            if deletes_keys {
                set_erasure_pending(&tx, now as i64)?;
            }
            Vault::flare_in_tx(&tx, &plan)?;
            extra(&tx, &data)?;
            tx.commit()?;
            Ok(())
        })();
        if let Err(error) = committed {
            // Whatever this step admitted (its `pending` rows and the files its own `admit` made) is
            // rolled back before the error is returned; a power cut is finished by the next open.
            if !error.is::<flare::Crash>() {
                for id in &plan.live {
                    let _ = self.flare_cleanup(id);
                }
            }
            return Err(error);
        }
        self.flare_after_commit(&plan, &mut data)?;
        for id in doomed {
            self.delete_attachment(&id);
        }
        // "Delete for me" and "Clear this chat" remove the files of the messages they removed.
        for id in data
            .get("removed_attachments")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().and_then(|s| id_of(s).ok()))
        {
            self.delete_attachment(&id);
        }
        if deletes_keys {
            // Best effort here; the marker survives a failure and every start retries it.
            let _ = finish_erasure(&self.store.conn);
        }
        Ok((data, view))
    }

    /// The attachments a retire or a clear removes: the contact's, or all of them.
    fn doomed(&self, op: &str, args: &Value) -> Vec<[u8; 16]> {
        let contact = args.get("contact").and_then(Value::as_str);
        self.store
            .list()
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, chat, ..)| {
                op == "clear_history" || Some(chat.as_slice()) == contact.map(str::as_bytes)
            })
            .map(|(id, ..)| id)
            .collect()
    }

    // ------------------------------------------------------------------ sending

    /// Encrypts a file, keeps it in the store as the sender's own copy and returns the arguments
    /// of the engine's `send_attachment`.
    fn prepare_attachment(&mut self, args: &Value, now: u64) -> Result<Value> {
        self.prepare_attachment_with(args, now, false)
    }

    /// As `prepare_attachment`. With `keep_on_failure` (only `prepare_flare` asks for it) a failed
    /// write or publication leaves the row and both files where they are and returns [`Kept`], so the
    /// flare's tracked cleanup removes them and no file is ever left that no row names.
    fn prepare_attachment_with(
        &mut self,
        args: &Value,
        now: u64,
        keep_on_failure: bool,
    ) -> Result<Value> {
        let text = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or("");
        // A group attachment is kept under the group's id, as a chat of its own.
        let contact = if text("contact").is_empty() {
            text("group")
        } else {
            text("contact")
        };
        ensure!(!contact.is_empty(), "missing contact");
        let kind = match args.get("kind").and_then(Value::as_u64).unwrap_or(0) {
            1 => KIND_PHOTO,
            2 => KIND_VOICE,
            3 => KIND_FILE,
            _ => return Err(anyhow!("unknown attachment kind")),
        };
        let plain = bytes::decode(text("data"), SMALL_PLAINTEXT_MAX).map_err(|_| {
            anyhow!("attachment too big: files are limited to about 256 KB for now")
        })?;
        let thumb = match args.get("thumb").and_then(Value::as_str) {
            Some(t) => bytes::decode(t, MAX_THUMB)?,
            None => vec![],
        };
        let (id, key, nonce) = (random::<16>(), random::<32>(), random::<19>());
        let encrypted = attachment::encrypt(&key, &nonce, &plain);
        let manifest = Manifest::new(plain.len(), &encrypted);
        let yam = Yam1 {
            id,
            key,
            nonce,
            kind,
            class: CLASS_SMALL,
            plaintext_size: plain.len() as u64,
            encrypted_size: encrypted.len() as u64,
            segments: manifest.segment_count as u32,
            sha256: manifest.encrypted_sha256,
            voice_ms: args.get("voice_ms").and_then(Value::as_u64).unwrap_or(0) as u32,
            thumb,
            name: text("name").to_owned(),
            mime: text("mime").to_owned(),
        };
        let manifest_bytes = yam
            .encode()
            .map_err(|e| anyhow!("invalid attachment: {e:?}"))?;
        self.store
            .admit(
                &id,
                contact.as_bytes(),
                kind as i64,
                yam.plaintext_size,
                yam.encrypted_size,
                yam.segments as u64,
                &manifest_bytes,
                now as i64,
            )
            .map_err(|e| match e {
                AttachErr::NoSpace => anyhow!(
                    "attachment storage is full: the limit of {} MB is reached",
                    self.store.limit / (1024 * 1024)
                ),
                AttachErr::TooBig => {
                    anyhow!("attachment too big: files are limited to about 256 KB for now")
                }
                e => anyhow!("attachment refused: {e:?}"),
            })?;
        let stored = self
            .store
            .write_range(&id, 0, &encrypted, None)
            .and_then(|_| self.store.finish(&id, |_| true, None));
        if stored != Ok(PUBLISHED) {
            if keep_on_failure {
                return Err(anyhow::Error::new(Kept(id)));
            }
            self.delete_attachment(&id);
            return Err(anyhow!("attachment could not be stored: {stored:?}"));
        }
        let mut offset = 0u32;
        let mut pieces = Vec::new();
        for chunk in encrypted.chunks(PIECE_MAX_BYTES) {
            let piece = Piece {
                id,
                offset,
                total: encrypted.len() as u32,
                bytes: chunk.to_vec(),
            };
            offset += chunk.len() as u32;
            pieces.push(bytes::encode(&piece.encode()));
        }
        Ok(
            json!({"contact":contact,"group":contact,"manifest":bytes::encode(&manifest_bytes),
            "pieces":pieces,"local_id":bytes::hex(&id)}),
        )
    }

    /// Sends the profile photo to every contact that became ready since the last time, as the
    /// first message to them. Whatever the outcome of having no photo, the contact is marked, so a
    /// photo chosen later is never pushed to existing contacts.
    fn send_avatars(&mut self, view: &Value, now: u64) -> Result<Option<Value>> {
        // A friend who was removed loses their marker, so adding the same phone again sends the
        // photo again (a contact's id comes from their identity, so it comes back unchanged).
        let present: std::collections::HashSet<String> = view["contacts"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| c["id"].as_str().map(|id| format!("avatar.done.{id}")))
                    .collect()
            })
            .unwrap_or_default();
        let stale: Vec<String> = {
            let mut q = self
                .store
                .conn
                .prepare("SELECT key FROM meta WHERE key LIKE 'avatar.done.%'")?;
            q.query_map([], |r| r.get::<_, String>(0))?
                .filter_map(|k| k.ok())
                .filter(|k| !present.contains(k))
                .collect()
        };
        for key in stale {
            self.store
                .conn
                .execute("DELETE FROM meta WHERE key = ?1", [key])?;
        }
        let ready: Vec<String> = view["contacts"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|c| c["ready"] == true)
                    .filter_map(|c| c["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        // The marker records which photo (by hash, or "none") the friend was last sent, so a
        // photo that is changed or removed later is sent again. A marker from before versions
        // were recorded counts as up to date.
        let photo = self.meta_get(PHOTO_KEY);
        let version: Vec<u8> = match &photo {
            Some(p) => Sha256::digest(p).to_vec(),
            None => NO_PHOTO.to_vec(),
        };
        let mut latest = None;
        for contact in ready {
            let marker = format!("avatar.done.{contact}");
            let sent_before = if self.meta_has(&marker) {
                match self.meta_get(&marker) {
                    Some(v) if v == version => continue,
                    Some(v) => Some(v),
                    None => {
                        self.mark_version(&marker, &version, now)?;
                        continue;
                    }
                }
            } else {
                None
            };
            let args = if let Some(photo) = &photo {
                Some(json!({"contact":contact,"kind":1,"name":AVATAR_NAME,
                    "mime":"image/jpeg","data":bytes::encode(photo)}))
            } else if sent_before.is_some_and(|v| v != NO_PHOTO) {
                // The photo was removed: tell the friend to stop showing the old one.
                Some(json!({"contact":contact,"kind":3,"name":AVATAR_CLEAR_NAME,
                    "mime":"application/octet-stream","data":bytes::encode(&[0u8])}))
            } else {
                None
            };
            if let Some(args) = args {
                let sent = self
                    .prepare_attachment(&args, now)
                    .and_then(|prepared| self.step("send_attachment", &prepared, now));
                match sent {
                    Ok((_, v)) => latest = Some(v),
                    // Not sent (for example the store is full): try again with the next request.
                    Err(_) => continue,
                }
            }
            self.mark_version(&marker, &version, now)?;
        }
        Ok(latest)
    }

    fn mark_version(&self, marker: &str, version: &[u8], now: u64) -> Result<()> {
        self.store.conn.execute(
            "INSERT OR REPLACE INTO meta(key, ival, bval) VALUES (?1, ?2, ?3)",
            params![marker, now as i64, version],
        )?;
        Ok(())
    }

    /// Sends the profile name again to friends who met the real name, when it has changed. Only
    /// contacts paired in person qualify (`through` is empty): someone added through a group may
    /// only know the name chosen for that group, and real names can be hidden there, so they never
    /// get the real name from here. A contact new since the last request is marked, not sent to,
    /// as the pairing gave them the name already. Must run before `send_avatars`, whose marker
    /// tells a new contact from an old one.
    fn send_names(&mut self, view: &Value, now: u64) -> Result<Option<Value>> {
        let present: std::collections::HashSet<String> = view["contacts"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| c["id"].as_str().map(|id| format!("name.done.{id}")))
                    .collect()
            })
            .unwrap_or_default();
        let stale: Vec<String> = {
            let mut q = self
                .store
                .conn
                .prepare("SELECT key FROM meta WHERE key LIKE 'name.done.%'")?;
            q.query_map([], |r| r.get::<_, String>(0))?
                .filter_map(|k| k.ok())
                .filter(|k| !present.contains(k))
                .collect()
        };
        for key in stale {
            self.store
                .conn
                .execute("DELETE FROM meta WHERE key = ?1", [key])?;
        }
        let Some(name) = self.meta_get(PROFILE_NAME_KEY).filter(|n| !n.is_empty()) else {
            return Ok(None);
        };
        let version = Sha256::digest(&name).to_vec();
        let ready: Vec<String> = view["contacts"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|c| c["ready"] == true && c["through"].is_null())
                    .filter_map(|c| c["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let mut latest = None;
        for contact in ready {
            let marker = format!("name.done.{contact}");
            if self.meta_get(&marker).is_some_and(|v| v == version) {
                continue;
            }
            let is_new = !self.meta_has(&format!("avatar.done.{contact}"));
            if !is_new {
                let args = json!({"contact":contact,"kind":3,"name":PROFILE_NAME_NAME,
                    "mime":"text/plain","data":bytes::encode(&name)});
                let sent = self
                    .prepare_attachment(&args, now)
                    .and_then(|prepared| self.step("send_attachment", &prepared, now));
                match sent {
                    Ok((_, v)) => latest = Some(v),
                    Err(_) => continue,
                }
            }
            self.mark_version(&marker, &version, now)?;
        }
        Ok(latest)
    }

    /// Tells friends paired in person this phone's wake-up address and onion address, the same way
    /// names travel (a hidden file, never a message, never unread). Each friend is sent the current
    /// value when they have not had it, again when it changes, and a single zero byte when it was
    /// cleared after they had one. A friend who came through a group never gets either.
    fn send_values(&mut self, view: &Value, now: u64) -> Result<Option<Value>> {
        let mut latest = None;
        for (key, file, prefix) in [
            (PUSH_KEY, PUSH_ENDPOINT_NAME, "push"),
            (ONION_KEY, ONION_NAME, "onion"),
        ] {
            let done = format!("{prefix}.done.");
            let present: std::collections::HashSet<String> = view["contacts"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|c| c["id"].as_str().map(|id| format!("{done}{id}")))
                        .collect()
                })
                .unwrap_or_default();
            let stored: Vec<String> = {
                let mut q = self
                    .store
                    .conn
                    .prepare("SELECT key FROM meta WHERE key LIKE ?1 OR key LIKE ?2")?;
                q.query_map([format!("{done}%"), format!("{prefix}.from.%")], |r| {
                    r.get::<_, String>(0)
                })?
                .filter_map(|k| k.ok())
                .collect()
            };
            for stale in stored {
                let live = match stale.strip_prefix(&format!("{prefix}.from.")) {
                    Some(id) => present.contains(&format!("{done}{id}")),
                    None => present.contains(&stale),
                };
                if !live {
                    self.store
                        .conn
                        .execute("DELETE FROM meta WHERE key = ?1", [stale])?;
                }
            }
            let value = self.meta_get(key).filter(|v| !v.is_empty());
            let want: Vec<u8> = match &value {
                Some(v) => Sha256::digest(v).to_vec(),
                None => NO_PHOTO.to_vec(),
            };
            for contact in in_person_ready(view) {
                let marker = format!("{done}{contact}");
                let sent = self.meta_get(&marker);
                if sent.as_ref() == Some(&want) || (sent.is_none() && value.is_none()) {
                    continue;
                }
                let data = value.clone().unwrap_or_else(|| vec![0u8]);
                let args = json!({"contact":contact,"kind":3,"name":file,
                    "mime":"text/plain","data":bytes::encode(&data)});
                let result = self
                    .prepare_attachment(&args, now)
                    .and_then(|prepared| self.step("send_attachment", &prepared, now));
                match result {
                    Ok((_, v)) => latest = Some(v),
                    // Not sent (for example the outbox is full): tried again with the next request.
                    Err(_) => continue,
                }
                self.mark_version(&marker, &want, now)?;
            }
        }
        Ok(latest)
    }

    /// Looks after the hidden profile files in the chats. A received name is applied, then its
    /// message removed. Of the received photos only the newest stays (a "no photo" one removes
    /// them all and itself), so a new photo replaces the old and the chat never fills up. Sent
    /// profile files go once the friend's phone has confirmed them. Files still arriving are left.
    fn tidy_profile_files(&mut self, view: &Value, now: u64) -> Result<Option<Value>> {
        struct M {
            contact: String,
            ui_id: u64,
            name: String,
            mine: bool,
            confirmed: bool,
            file: String,
        }
        let published: std::collections::HashSet<String> = self
            .store
            .list()
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, _, state, _)| *state == PUBLISHED)
            .map(|(id, ..)| bytes::hex(&id))
            .collect();
        let mut all: Vec<M> = view["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                let a = m["attachment"].as_object()?;
                let name = a.get("name")?.as_str()?;
                if !engine::is_profile_file(name) {
                    return None;
                }
                Some(M {
                    contact: m["contact"].as_str()?.to_owned(),
                    ui_id: m["ui_id"].as_u64()?,
                    name: name.to_owned(),
                    mine: m["mine"] == true,
                    confirmed: !m["receipt_at"].is_null() || !m["acknowledged_at"].is_null(),
                    file: a.get("id")?.as_str()?.to_owned(),
                })
            })
            .collect();
        all.sort_by_key(|m| m.ui_id);
        let mut to_apply: Vec<(String, String, String)> = Vec::new();
        let mut to_delete: Vec<(String, u64)> = Vec::new();
        let contacts: std::collections::BTreeSet<String> =
            all.iter().map(|m| m.contact.clone()).collect();
        for contact in contacts {
            let mine_of = |m: &&M| m.contact == contact;
            for m in all.iter().filter(mine_of).filter(|m| m.mine && m.confirmed) {
                to_delete.push((contact.clone(), m.ui_id));
            }
            let got: Vec<&M> = all.iter().filter(mine_of).filter(|m| !m.mine).collect();
            for m in got.iter().filter(|m| {
                matches!(
                    m.name.as_str(),
                    PROFILE_NAME_NAME | PUSH_ENDPOINT_NAME | ONION_NAME
                )
            }) {
                if published.contains(&m.file) {
                    to_apply.push((contact.clone(), m.file.clone(), m.name.clone()));
                    to_delete.push((contact.clone(), m.ui_id));
                }
            }
            let photos: Vec<&&M> = got
                .iter()
                .filter(|m| matches!(m.name.as_str(), AVATAR_NAME | AVATAR_CLEAR_NAME))
                .collect();
            if let Some(newest) = photos.iter().rfind(|m| published.contains(&m.file)) {
                for m in &photos {
                    if m.ui_id < newest.ui_id
                        || (m.ui_id == newest.ui_id && m.name == AVATAR_CLEAR_NAME)
                    {
                        to_delete.push((contact.clone(), m.ui_id));
                    }
                }
            }
        }
        let mut latest = None;
        // Only friends paired in person are listened to for their wake-up and onion addresses.
        let in_person: std::collections::HashSet<&str> = view["contacts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["through"].is_null())
            .filter_map(|c| c["id"].as_str())
            .collect();
        for (contact, file, kind) in to_apply {
            let Ok(id) = id_of(&file) else { continue };
            let Ok((plain, _)) = self.open_attachment(&id) else {
                continue;
            };
            if plain.len() > 512 {
                continue;
            }
            if kind == PROFILE_NAME_NAME {
                if let Ok(name) = String::from_utf8(plain)
                    && name.len() <= 256
                    && let Ok((_, v)) = self.step(
                        "contact_name_set",
                        &json!({"contact":contact,"name":name}),
                        now,
                    )
                {
                    latest = Some(v);
                }
                continue;
            }
            if !in_person.contains(contact.as_str()) {
                continue;
            }
            let key = if kind == PUSH_ENDPOINT_NAME {
                format!("push.from.{contact}")
            } else {
                format!("onion.from.{contact}")
            };
            if plain == [0u8] {
                self.store
                    .conn
                    .execute("DELETE FROM meta WHERE key = ?1", [key])?;
            } else if let Ok(text) = String::from_utf8(plain)
                && valid_value(&kind, &text)
            {
                self.mark_version(&key, text.as_bytes(), now)?;
            }
        }
        for (contact, ui_id) in to_delete {
            if let Ok((data, v)) = self.step(
                "delete_message",
                &json!({"contact":contact,"ui_id":ui_id}),
                now,
            ) {
                for id in data["removed_attachments"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().and_then(|s| id_of(s).ok()))
                {
                    self.delete_attachment(&id);
                }
                latest = Some(v);
            }
        }
        Ok(latest)
    }

    /// Takes the hidden name and "no photo" files out of what the host is shown, even while they
    /// are still arriving.
    fn hide_profile_files(view: &mut Value) {
        if let Some(list) = view["messages"].as_array_mut() {
            list.retain(|m| {
                !matches!(
                    m["attachment"]["name"].as_str(),
                    Some(AVATAR_CLEAR_NAME | PROFILE_NAME_NAME | PUSH_ENDPOINT_NAME | ONION_NAME)
                )
            });
        }
    }

    /// Sends a group's picture to its members as a hidden attachment. Only the phone that made the
    /// group's current info sends it, and again whenever the group's members change, so someone
    /// who joined later gets it too. A group, picture and member set are marked once sent; a
    /// failure (no sending key yet, a full outbox) is tried again with the next request.
    fn send_group_photos(&mut self, view: &Value, now: u64) -> Result<Option<Value>> {
        let mut latest = None;
        for g in view["groups"]["list"].as_array().into_iter().flatten() {
            let (Some(id), Some(hash)) = (g["id"].as_str(), g["info"]["photo"]["hash"].as_str())
            else {
                continue;
            };
            if g["member"] != true
                || g["info"]["photo"]["have"] != true
                || g["info"]["by"] != g["me"]
            {
                continue;
            }
            let mut keys: Vec<&str> = g["handed_to"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            keys.sort_unstable();
            let members = bytes::hex(&Sha256::digest(keys.join(",").as_bytes())[..8]);
            // Each send is marked with its number and time. The hand-over of the key may arrive
            // after the picture (the picture is then dropped, and nothing tells the sender), so it
            // is sent up to three more times, after the gaps in `GROUP_PHOTO_GAPS_MS`.
            let base = format!("gphoto.{id}.{hash}.{members}");
            let mut sent_before = 0usize;
            let mut last = 0i64;
            for n in 0..=GROUP_PHOTO_GAPS_MS.len() {
                if let Ok(at) = self.store.conn.query_row(
                    "SELECT ival FROM meta WHERE key = ?1",
                    [format!("{base}.{n}")],
                    |r| r.get::<_, i64>(0),
                ) {
                    sent_before = n + 1;
                    last = at;
                }
            }
            if sent_before > GROUP_PHOTO_GAPS_MS.len()
                || (sent_before > 0
                    && (now as i64) < last.saturating_add(GROUP_PHOTO_GAPS_MS[sent_before - 1]))
            {
                continue;
            }
            let marker = format!("{base}.{sent_before}");
            let Ok(wanted) = bytes::decode(hash, 32) else {
                continue;
            };
            let Some(photo) = self
                .state()?
                .and_then(|s| s.group_photo_bytes(&wanted.try_into().unwrap_or([0; 32])))
            else {
                continue;
            };
            let args = json!({"group":id,"kind":1,"name":GROUP_PHOTO_NAME,
                "mime":"image/jpeg","data":bytes::encode(&photo)});
            let Ok(prepared) = self.prepare_attachment(&args, now) else {
                continue;
            };
            match self.step("group_send_attachment", &prepared, now) {
                Ok((_, v)) => latest = Some(v),
                Err(_) => {
                    if let Some(local) = prepared["local_id"].as_str().and_then(|l| id_of(l).ok()) {
                        self.delete_attachment(&local);
                    }
                    continue;
                }
            }
            self.store.conn.execute(
                "INSERT OR REPLACE INTO meta(key, ival) VALUES (?1, ?2)",
                params![marker, now as i64],
            )?;
        }
        Ok(latest)
    }

    /// Keeps a group's picture that arrived as an attachment, but only one whose size and SHA-256
    /// match what the group's signed info says; anything else a member sends is ignored.
    fn adopt_group_photos(&mut self, view: &Value, now: u64) -> Result<Option<Value>> {
        let mut latest = None;
        for g in view["groups"]["list"].as_array().into_iter().flatten() {
            let photo = &g["info"]["photo"];
            let (Some(id), Some(hash), Some(size)) = (
                g["id"].as_str(),
                photo["hash"].as_str(),
                photo["size"].as_u64(),
            ) else {
                continue;
            };
            if photo["have"] != false {
                continue;
            }
            let Ok(wanted) = bytes::decode(hash, 32) else {
                continue;
            };
            let candidates: Vec<[u8; 16]> = self
                .store
                .list()
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, chat, state, _)| chat.as_slice() == id.as_bytes() && *state == 3)
                .map(|(attachment, ..)| attachment)
                .collect();
            for attachment in candidates {
                let Ok((plain, m)) = self.open_attachment(&attachment) else {
                    continue;
                };
                if m.name != GROUP_PHOTO_NAME
                    || plain.len() as u64 != size
                    || Sha256::digest(&plain).as_slice() != wanted.as_slice()
                {
                    continue;
                }
                if let Ok((_, v)) = self.step(
                    "group_photo_put",
                    &json!({"bytes":bytes::encode(&plain)}),
                    now,
                ) {
                    latest = Some(v);
                    break;
                }
            }
        }
        Ok(latest)
    }

    // ------------------------------------------------------------------ receiving

    fn prune_early(&mut self, now: u64) {
        let _ = self.store.conn.execute(
            "DELETE FROM meta WHERE key LIKE 'early.%' AND ival < ?1",
            [now as i64 - EARLY_KEEP_MS],
        );
    }

    /// A manifest or a piece the engine accepted. Refusals are dropped quietly: the sender has its
    /// receipt either way, and the view shows the attachment as unavailable.
    fn apply_event(&mut self, event: &Value, now: u64) {
        let text = |k: &str| event.get(k).and_then(Value::as_str).unwrap_or("");
        let Ok(id) = id_of(text("id")) else { return };
        match text("type") {
            "manifest" => {
                #[cfg(test)]
                {
                    self.hooks.ordinary_manifests += 1;
                }
                let Ok(manifest) = bytes::decode(text("manifest"), 4_096 + 512) else {
                    return;
                };
                let Ok(yam) = Yam1::decode(&manifest) else {
                    return;
                };
                let admitted = self.store.admit(
                    &id,
                    text("contact").as_bytes(),
                    yam.kind as i64,
                    yam.plaintext_size,
                    yam.encrypted_size,
                    yam.segments as u64,
                    &manifest,
                    now as i64,
                );
                match admitted {
                    Ok(()) => self.drain_early(text("contact"), &id, text("id")),
                    Err(AttachErr::NoSpace) => self.note_no_space(text("id"), now),
                    Err(_) => {}
                }
            }
            "piece" => {
                let Ok(piece) = bytes::decode(text("bytes"), PIECE_MAX_BYTES) else {
                    return;
                };
                let offset = event.get("offset").and_then(Value::as_u64).unwrap_or(0);
                let total = event.get("total").and_then(Value::as_u64).unwrap_or(0);
                // A piece belongs to the chat it came from. Without one it cannot be placed.
                let chat = text("contact");
                if chat.is_empty() {
                    return;
                }
                if self.store.state(&id).is_some() {
                    self.write_piece(chat, &id, offset, total, &piece);
                } else {
                    let count: i64 = self
                        .store
                        .conn
                        .query_row(
                            "SELECT COUNT(*) FROM meta WHERE key LIKE 'early.%'",
                            [],
                            |r| r.get(0),
                        )
                        .unwrap_or(EARLY_MAX);
                    if count < EARLY_MAX {
                        let mut held = (total as u32).to_be_bytes().to_vec();
                        held.extend_from_slice(&piece);
                        let _ = self.store.conn.execute(
                            "INSERT OR IGNORE INTO meta(key, ival, bval) VALUES (?1, ?2, ?3)",
                            params![
                                format!("early.{chat}.{}.{offset}", text("id")),
                                now as i64,
                                held
                            ],
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// Remembers that an incoming attachment was not kept for lack of space, so the chat can say so.
    fn note_no_space(&mut self, id: &str, now: u64) {
        let _ = self.store.conn.execute(
            "INSERT OR REPLACE INTO meta(key, ival) VALUES (?1, ?2)",
            params![format!("{NOSPACE_PREFIX}{id}"), now as i64],
        );
        let _ = self.store.conn.execute(
            "DELETE FROM meta WHERE key LIKE 'nospace.%' AND key NOT IN
             (SELECT key FROM meta WHERE key LIKE 'nospace.%' ORDER BY ival DESC LIMIT ?1)",
            [NOSPACE_KEEP],
        );
    }

    /// The limit, what is charged against it and how many incoming attachments were refused for space.
    fn space(&self) -> Value {
        let refused: i64 = self
            .store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM meta WHERE key LIKE 'nospace.%'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        json!({"limit":self.store.limit,"used":self.store.charged_total(),"refused":refused})
    }

    /// Writes the pieces held for this manifest, but only those that arrived from the manifest's own
    /// chat. Rows held for the same ID under another chat stay where they are until they expire.
    fn drain_early(&mut self, chat: &str, id: &[u8; 16], hex: &str) {
        let prefix = format!("early.{chat}.{hex}.");
        let rows: Vec<(String, Vec<u8>)> = self
            .store
            .conn
            .prepare("SELECT key, bval FROM meta WHERE substr(key, 1, length(?1)) = ?1")
            .and_then(|mut s| {
                s.query_map([&prefix], |r| Ok((r.get(0)?, r.get(1)?)))
                    .and_then(|m| m.collect())
            })
            .unwrap_or_default();
        for (key, held) in rows {
            let _ = self
                .store
                .conn
                .execute("DELETE FROM meta WHERE key = ?1", [&key]);
            let offset: u64 = key
                .rsplit('.')
                .next()
                .and_then(|o| o.parse().ok())
                .unwrap_or(0);
            if held.len() > 4 {
                let total = u32::from_be_bytes(held[..4].try_into().unwrap()) as u64;
                self.write_piece(chat, id, offset, total, &held[4..]);
            }
        }
    }

    /// Writes a piece into a stored attachment, but only if the attachment belongs to `chat`, the
    /// chat the piece was authenticated from. A piece for another chat's attachment is dropped.
    fn write_piece(&mut self, chat: &str, id: &[u8; 16], offset: u64, total: u64, piece: &[u8]) {
        #[cfg(test)]
        {
            self.hooks.ordinary_writes += 1;
        }
        // A failed read is not "no owner": either way nothing is written.
        let owner: Result<Option<Vec<u8>>, _> = self
            .store
            .conn
            .query_row(
                "SELECT chat_id FROM attachments WHERE attachment_id = ?1",
                [&id[..]],
                |r| r.get(0),
            )
            .optional();
        match owner {
            Ok(Some(stored)) if stored == chat.as_bytes() => {}
            _ => return,
        }
        let Some(m) = self.store.manifest(id).and_then(|m| Yam1::decode(&m).ok()) else {
            return;
        };
        // The piece's stated total must equal the manifest's encrypted size.
        if total != m.encrypted_size {
            return;
        }
        if self.store.write_range(id, offset, piece, None).is_ok()
            && self.store.complete(id).unwrap_or(false)
        {
            let wanted = stream_manifest(&m);
            let check =
                move |data: &[u8]| attachment::decrypt(&m.key, &m.nonce, &wanted, data).is_ok();
            let _ = self.store.finish(id, check, None);
        }
    }

    /// The decrypted file of a published attachment, with its manifest.
    fn open_attachment(&self, id: &[u8; 16]) -> Result<(Vec<u8>, Yam1)> {
        let m = self
            .store
            .manifest(id)
            .and_then(|m| Yam1::decode(&m).ok())
            .ok_or_else(|| anyhow!("attachment not found"))?;
        let encrypted = self
            .store
            .read_published(id)
            .ok_or_else(|| anyhow!("attachment is not complete"))?;
        let plain = attachment::decrypt(&m.key, &m.nonce, &stream_manifest(&m), &encrypted)
            .map_err(|_| anyhow!("attachment failed its check"))?;
        Ok((plain, m))
    }

    /// `view.attachments`: for each stored attachment, its state (1 receiving ... 3 published)
    /// and the bytes received so far.
    fn add_attachments(&self, view: &mut Value) {
        let map: serde_json::Map<String, Value> = self
            .store
            .list()
            .unwrap_or_default()
            .into_iter()
            .map(|(id, _, state, got)| (bytes::hex(&id), json!({"state":state,"received":got})))
            .collect();
        let mut map = map;
        // An attachment refused for lack of space has no row: state 0 with `no_space` tells the chat.
        if let Ok(mut st) = self
            .store
            .conn
            .prepare("SELECT key FROM meta WHERE key LIKE 'nospace.%'")
            && let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0))
        {
            for key in rows.flatten() {
                map.entry(key[NOSPACE_PREFIX.len()..].to_owned())
                    .or_insert(json!({"state":0,"received":0,"no_space":true}));
            }
        }
        if let Some(o) = view.as_object_mut() {
            o.insert("attachment_space".into(), self.space());
            o.insert("attachments".into(), Value::Object(map));
        }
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
            // The row is read from the table the packet's route names (4.2).
            let internet = packet["route"] == "internet";
            let sql = if internet {
                "SELECT envelope FROM outbox_internet WHERE relay_key = ?1"
            } else {
                "SELECT envelope FROM outbox WHERE relay_key = ?1"
            };
            let row: Option<Vec<u8>> = self.store.conn.query_row(sql, [&key], |r| r.get(0)).ok();
            if let Some(raw) = row {
                let envelope = Envelope::decode(&raw)
                    .map_err(|_| anyhow::anyhow!("corrupt outbox envelope"))?;
                let mut out = json!({"kind":"envelope","contact":packet["contact"],"destination":bytes::encode(&envelope.header().destination),"key":packet["key"],"bytes":bytes::encode(&raw)});
                if internet {
                    out["route"] = json!("internet");
                }
                filled.push(out);
            }
        }
        *list = filled;
        Ok(())
    }

    /// Truncates the write-ahead log. For tests and orderly shutdown.
    pub fn checkpoint(&self) -> Result<()> {
        ensure!(
            checkpoint_truncate(&self.store.conn)?.0 == 0,
            "checkpoint blocked"
        );
        Ok(())
    }
}

/// Writes new envelopes to `outbox` and `outbox_state` (all copies available, none spent) and
/// removes rows the engine no longer lists, with their state and reservations, in one
/// transaction with the snapshot. Copy counts are changed only by the offer code.
///
/// An envelope the engine routes to the internet only (a friends flare and its receipts) goes to
/// `outbox_internet` instead, a table the nearby code never reads, so such a row can never be listed
/// in an `OFFER`, given a stamp or sent on the mesh (4.2). The rows the engine no longer lists are
/// removed from both tables against the same set of keys.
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
        if item.route == 1 {
            tx.execute(
                "INSERT OR IGNORE INTO outbox_internet(relay_key, chat_id, message_id, created_ms, expires_ms, envelope)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    item.key,
                    item.contact.as_bytes(),
                    item.message_id.as_bytes(),
                    item.created as i64,
                    header.expires_ms as i64,
                    item.bytes
                ],
            )?;
            continue;
        }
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
    let internet: Vec<Vec<u8>> = {
        let mut q = tx.prepare("SELECT relay_key FROM outbox_internet")?;
        q.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    for key in internet.iter().filter(|k| !kept.contains(*k)) {
        tx.execute("DELETE FROM outbox_internet WHERE relay_key = ?1", [key])?;
    }
    Ok(())
}

/// Makes the typed `group_log` table match the groups in `state`: new events are added with what
/// the log recorded about them, and rows of groups the phone no longer holds are deleted. Runs in
/// the same transaction as the snapshot, so a restart sees both or neither.
fn sync_group_log(
    tx: &yap_sqlcipher::rusqlite::Transaction<'_>,
    state: &State,
    now: u64,
) -> Result<()> {
    let rows = state.group_log_rows()?;
    for r in &rows {
        tx.execute(
            "INSERT OR IGNORE INTO group_log(group_id, event_hash, event, valid, depth,              active_count_before, by_super_admin, applied, received_ms, waiting_since_ms)              VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, NULL)",
            params![
                r.group.as_slice(),
                r.hash.as_slice(),
                r.event,
                r.valid,
                r.depth,
                r.active_before,
                r.by_super,
                now as i64
            ],
        )?;
    }
    let mut stmt = tx.prepare("SELECT DISTINCT group_id FROM group_log")?;
    let held: Vec<Vec<u8>> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, yap_sqlcipher::rusqlite::Error>>()?;
    for group in held {
        if !rows.iter().any(|r| r.group.as_slice() == group.as_slice()) {
            tx.execute("DELETE FROM group_log WHERE group_id = ?1", [group])?;
        }
    }
    Ok(())
}

/// Makes the typed `join_requests` table match the pending jobs and their evidence. A row is kept
/// until its evidence ends; the request bytes are empty once the job has published or cancelled.
fn sync_join_requests(
    tx: &yap_sqlcipher::rusqlite::Transaction<'_>,
    state: &State,
    now: u64,
) -> Result<()> {
    let rows = state.join_rows();
    for r in &rows {
        tx.execute(
            "INSERT INTO join_requests(group_id, candidate, attempt_id, request, request_ver, state,              created_ms, deadline_ms, evidence_until_ms) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7, ?8)              ON CONFLICT(group_id, candidate, attempt_id) DO UPDATE SET request = excluded.request,              state = excluded.state, deadline_ms = excluded.deadline_ms,              evidence_until_ms = excluded.evidence_until_ms",
            params![
                r.group,
                r.candidate,
                r.attempt,
                r.request,
                r.state,
                now as i64,
                r.deadline as i64,
                r.evidence_until as i64
            ],
        )?;
    }
    let mut stmt = tx.prepare("SELECT group_id, candidate, attempt_id FROM join_requests")?;
    let held: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, yap_sqlcipher::rusqlite::Error>>()?;
    for (g, c, a) in held {
        if !rows
            .iter()
            .any(|r| r.group == g && r.candidate == c && r.attempt == a)
        {
            tx.execute(
                "DELETE FROM join_requests WHERE group_id = ?1 AND candidate = ?2 AND attempt_id = ?3",
                params![g, c, a],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod avatar_marker_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_removed_friend_loses_the_photo_marker_and_a_present_one_keeps_it() {
        let dir = std::env::temp_dir().join(format!("yap-avatar-marker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut v = Vault::open(&dir.join("v.db"), &[7u8; 32]).unwrap();
        for id in ["kept", "gone"] {
            v.store
                .conn
                .execute(
                    "INSERT OR REPLACE INTO meta(key, ival) VALUES (?1, 1)",
                    [format!("avatar.done.{id}")],
                )
                .unwrap();
        }
        // "gone" was removed: only "kept" is still a contact. No photo is set, so nothing is sent.
        let view = json!({"contacts":[{"id":"kept","ready":true}]});
        v.send_avatars(&view, 1).unwrap();
        assert!(v.meta_has("avatar.done.kept"));
        assert!(!v.meta_has("avatar.done.gone"));
    }

    #[test]
    fn wake_up_and_onion_addresses_go_only_to_friends_paired_in_person() {
        let view = json!({"contacts":[
            {"id":"inperson","ready":true,"through":null},
            {"id":"notready","ready":false,"through":null},
            {"id":"viagroup","ready":true,"through":"g1"}]});
        assert_eq!(in_person_ready(&view), vec!["inperson".to_owned()]);
        assert!(in_person_ready(&json!({})).is_empty());
    }

    #[test]
    fn pushed_values_are_checked() {
        assert!(valid_push_url("https://ntfy.sh/upAbc123?up=1"));
        assert!(!valid_push_url("http://ntfy.sh/x"));
        assert!(!valid_push_url("https://"));
        assert!(!valid_push_url("https://a b"));
        let onion = format!("{}.onion 2026-W49", "a".repeat(56));
        assert!(valid_onion(&onion));
        assert!(!valid_onion(&format!("{}.onion 2026-49", "a".repeat(56))));
        assert!(!valid_onion(&format!("{}.onion 2026-W49", "a".repeat(55))));
        assert!(!valid_onion(&format!("{}.onion 2026-W49", "A".repeat(56))));
        assert!(!valid_onion("x.onion"));
    }

    #[test]
    fn the_real_name_is_never_sent_to_a_contact_added_through_a_group() {
        let dir = std::env::temp_dir().join(format!("yap-name-gate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut v = Vault::open(&dir.join("v.db"), &[7u8; 32]).unwrap();
        v.store
            .conn
            .execute(
                "INSERT OR REPLACE INTO meta(key, bval) VALUES ('profile.name.v1', ?1)",
                [b"Real Name".to_vec()],
            )
            .unwrap();
        // A new contact in person is marked (the pairing gave them the name); one through a group
        // is not even marked, and is never sent anything, whether it is new or old.
        let view = json!({"contacts":[
            {"id":"inperson","ready":true,"through":null},
            {"id":"viagroup","ready":true,"through":"g1"},
            {"id":"oldviagroup","ready":true,"through":"g1"}]});
        v.store
            .conn
            .execute(
                "INSERT OR REPLACE INTO meta(key, ival) VALUES ('avatar.done.oldviagroup', 1)",
                [],
            )
            .unwrap();
        assert!(v.send_names(&view, 1).unwrap().is_none());
        assert!(v.meta_has("name.done.inperson"));
        assert!(!v.meta_has("name.done.viagroup"));
        assert!(!v.meta_has("name.done.oldviagroup"));
    }
}

#[cfg(test)]
mod piece_ownership_tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    const KEY: [u8; 32] = [7u8; 32];
    const X: &str = "contact-x";
    const Y: &str = "contact-y";

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yap-piece-owner-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A small attachment as the receiver sees it: its id, manifest event and one piece event.
    struct Sample {
        id: [u8; 16],
        encrypted: Vec<u8>,
        manifest: Vec<u8>,
    }

    fn sample() -> Sample {
        let (id, key, nonce) = ([9u8; 16], [3u8; 32], [4u8; 19]);
        let plain: Vec<u8> = (0..3_000).map(|i| (i * 7) as u8).collect();
        let encrypted = attachment::encrypt(&key, &nonce, &plain);
        let m = Manifest::new(plain.len(), &encrypted);
        let yam = Yam1 {
            id,
            key,
            nonce,
            kind: KIND_FILE,
            class: CLASS_SMALL,
            plaintext_size: plain.len() as u64,
            encrypted_size: encrypted.len() as u64,
            segments: m.segment_count as u32,
            sha256: m.encrypted_sha256,
            voice_ms: 0,
            thumb: vec![],
            name: "f".into(),
            mime: "application/octet-stream".into(),
        };
        Sample {
            id,
            encrypted,
            manifest: yam.encode().unwrap(),
        }
    }

    fn manifest_event(s: &Sample, chat: &str) -> Value {
        json!({"type":"manifest","contact":chat,"id":bytes::hex(&s.id),
               "manifest":bytes::encode(&s.manifest)})
    }

    fn piece_event(s: &Sample, chat: &str) -> Value {
        json!({"type":"piece","contact":chat,"id":bytes::hex(&s.id),"offset":0,
               "total":s.encrypted.len(),"bytes":bytes::encode(&s.encrypted)})
    }

    fn early_keys(v: &Vault) -> Vec<String> {
        let mut stmt = v
            .store
            .conn
            .prepare("SELECT key FROM meta WHERE key LIKE 'early.%' ORDER BY key")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(|k| k.unwrap())
            .collect()
    }

    fn reopen(v: Vault, path: &Path) -> Vault {
        drop(v);
        Vault::open(path, &KEY).unwrap()
    }

    #[test]
    fn a_piece_after_the_manifest_is_written_only_for_its_own_chat_even_across_restarts() {
        let path = dir("after").join("v.db");
        let s = sample();
        let mut v = Vault::open(&path, &KEY).unwrap();
        v.apply_event(&manifest_event(&s, X), 10);
        v = reopen(v, &path);
        // The other contact knows the id and sends the genuine bytes: nothing is written.
        v.apply_event(&piece_event(&s, Y), 11);
        v = reopen(v, &path);
        assert_eq!(v.store.ranges(&s.id).unwrap(), vec![]);
        assert_ne!(v.store.state(&s.id), Some(PUBLISHED));
        // Nor is it held for later: the id is already known.
        assert!(early_keys(&v).is_empty());
        v.apply_event(&piece_event(&s, X), 12);
        v = reopen(v, &path);
        assert_eq!(v.store.state(&s.id), Some(PUBLISHED));
    }

    #[test]
    fn a_piece_before_the_manifest_is_held_and_drained_only_for_its_own_chat_even_across_restarts()
    {
        let path = dir("before").join("v.db");
        let s = sample();
        let hex = bytes::hex(&s.id);
        let mut v = Vault::open(&path, &KEY).unwrap();
        v.apply_event(&piece_event(&s, Y), 10);
        v = reopen(v, &path);
        v.apply_event(&piece_event(&s, X), 11);
        v = reopen(v, &path);
        assert_eq!(
            early_keys(&v),
            vec![format!("early.{X}.{hex}.0"), format!("early.{Y}.{hex}.0")]
        );
        // X's manifest takes X's piece and leaves Y's alone.
        v.apply_event(&manifest_event(&s, X), 12);
        v = reopen(v, &path);
        assert_eq!(v.store.state(&s.id), Some(PUBLISHED));
        assert_eq!(early_keys(&v), vec![format!("early.{Y}.{hex}.0")]);
        // Y's manifest is refused as a duplicate and drains nothing.
        v.apply_event(&manifest_event(&s, Y), 13);
        assert_eq!(early_keys(&v), vec![format!("early.{Y}.{hex}.0")]);
    }

    #[test]
    fn another_chats_early_piece_is_never_drained_into_a_manifest() {
        let path = dir("other").join("v.db");
        let s = sample();
        let mut v = Vault::open(&path, &KEY).unwrap();
        v.apply_event(&piece_event(&s, Y), 10);
        v = reopen(v, &path);
        v.apply_event(&manifest_event(&s, X), 11);
        v = reopen(v, &path);
        assert_eq!(v.store.ranges(&s.id).unwrap(), vec![]);
        assert_ne!(v.store.state(&s.id), Some(PUBLISHED));
        // It is dropped when it is old enough, and X's own piece still completes the file.
        v.prune_early(10 + EARLY_KEEP_MS as u64 + 1);
        assert!(early_keys(&v).is_empty());
        v.apply_event(&piece_event(&s, X), 12);
        assert_eq!(v.store.state(&s.id), Some(PUBLISHED));
    }

    #[test]
    fn early_rows_without_a_chat_are_deleted_at_open_and_never_drained() {
        let path = dir("old").join("v.db");
        let s = sample();
        let hex = bytes::hex(&s.id);
        let mut v = Vault::open(&path, &KEY).unwrap();
        let mut held = (s.encrypted.len() as u32).to_be_bytes().to_vec();
        held.extend_from_slice(&s.encrypted);
        for key in [format!("early.{hex}.0"), format!("early.{X}.{hex}.0")] {
            v.store
                .conn
                .execute(
                    "INSERT INTO meta(key, ival, bval) VALUES (?1, 10, ?2)",
                    params![key, held],
                )
                .unwrap();
        }
        v = reopen(v, &path);
        // Only the old, chat-less form is gone.
        assert_eq!(early_keys(&v), vec![format!("early.{X}.{hex}.0")]);
        v.store
            .conn
            .execute("DELETE FROM meta WHERE key LIKE 'early.%'", [])
            .unwrap();
        v.store
            .conn
            .execute(
                "INSERT INTO meta(key, ival, bval) VALUES (?1, 10, ?2)",
                params![format!("early.{hex}.0"), held],
            )
            .unwrap();
        v.apply_event(&manifest_event(&s, X), 11);
        assert_ne!(v.store.state(&s.id), Some(PUBLISHED));
    }

    #[test]
    fn the_early_limit_and_the_keep_time_still_hold() {
        let path = dir("limit").join("v.db");
        let mut v = Vault::open(&path, &KEY).unwrap();
        let mut s = sample();
        for n in 0..(EARLY_MAX as u8 + 5) {
            s.id = [n; 16];
            v.apply_event(&piece_event(&s, if n % 2 == 0 { X } else { Y }), 10);
        }
        assert_eq!(early_keys(&v).len() as i64, EARLY_MAX);
        v.prune_early(10 + EARLY_KEEP_MS as u64 + 1);
        assert!(early_keys(&v).is_empty());
    }

    #[test]
    fn a_group_attachment_belongs_to_the_group_chat_not_to_a_member() {
        let path = dir("group").join("v.db");
        let s = sample();
        let g = "group-g";
        let mut v = Vault::open(&path, &KEY).unwrap();
        // Piece before the manifest, then the manifest, both under the group's chat id.
        v.apply_event(&piece_event(&s, g), 10);
        v = reopen(v, &path);
        v.apply_event(&manifest_event(&s, g), 11);
        assert_eq!(v.store.state(&s.id), Some(PUBLISHED));
        // Piece after the manifest: a member's own contact id is a different chat and is refused.
        let mut t = sample();
        t.id = [8u8; 16];
        v.apply_event(&manifest_event(&t, g), 12);
        v.apply_event(&piece_event(&t, X), 13);
        assert_eq!(v.store.ranges(&t.id).unwrap(), vec![]);
        v.apply_event(&piece_event(&t, g), 14);
        assert_eq!(v.store.state(&t.id), Some(PUBLISHED));
    }
}
