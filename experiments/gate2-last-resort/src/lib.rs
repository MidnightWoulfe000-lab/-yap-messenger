//! Gate 2 slice 2 (review item B5): last-resort key state on gate 1's SQLCipher schema.
//!
//! Test harness only. Not linked into the app. Not reviewed. It implements libsignal's
//! `KyberPreKeyStore` and `SessionStore` over the endpoint tables `group_prekeys`,
//! `group_used_base_keys`, `sessions` and `group_sessions` (storage schema 1.5, 1.14, and
//! the `group_prekeys` tables), plus the pin and sweep rules of group encryption 3.2 and
//! pairing 5. Nothing here chooses policy the proposals leave open; see the plan notes.

use std::rc::Rc;

use async_trait::async_trait;
use libsignal_protocol::*;
use rusqlite::{Connection, OptionalExtension, params};

pub use yap_sqlcipher_store::{open, reopen, schema::ENDPOINT_SQL};

pub const DAY_MS: i64 = 86_400_000;
/// Old pre-keys are kept for 24 hours after replacement (group 3.2).
pub const GRACE_MS: i64 = DAY_MS;
/// Retention end of a pin = request's signed expiry + 2 days of allowed clock skew (pairing 5).
pub const SKEW_MS: i64 = 2 * DAY_MS;
/// At most 25 pins at once (pairing 5).
pub const MAX_PINS: i64 = 25;
/// Catch-up used-base-key rows per other member; a 257th set-up is refused (owner-approved, 29 Nov 2026).
pub const MAX_CATCH_UP_ROWS: i64 = 256;
/// A message more than this many chain steps ahead is dropped before libsignal (group 3.6).
pub const MAX_STEPS_AHEAD: u32 = 2_000;

pub const PURPOSE_CATCH_UP: i64 = 1;
pub const PURPOSE_MONTHLY: i64 = 2;

/// Plain bytes standing in for the 1,784-byte `YGK1` record (slice 1 covers the real one).
pub fn placeholder_bundle_bytes() -> Vec<u8> {
    vec![0x59; 1_784]
}

#[derive(Debug, PartialEq, Eq)]
pub enum StateErr {
    /// A 26th pin while 25 are active. Nothing is released to make room.
    TooManyPins,
    NoSuchBundle,
    Db(String),
}
impl From<rusqlite::Error> for StateErr {
    fn from(e: rusqlite::Error) -> Self {
        StateErr::Db(e.to_string())
    }
}

/// Test-side table helpers shared by the stores.
pub struct Keys;

impl Keys {
    #[allow(clippy::too_many_arguments)]
    pub fn add_bundle(
        db: &Connection,
        group: &[u8; 16],
        bundle_id: u32,
        purpose: i64,
        signed_id: u32,
        signed_record: &[u8],
        kyber_id: u32,
        kyber_record: &[u8],
        created_ms: i64,
    ) -> Result<(), StateErr> {
        db.execute(
            "INSERT INTO group_prekeys(group_id, bundle_id, purpose, signed_prekey_id, kyber_prekey_id, signed_record, kyber_record, bundle_bytes, bundle_ver, created_ms, replaced_ms, pinned_until_ms) VALUES (?,?,?,?,?,?,?,?,1,?,NULL,NULL)",
            params![&group[..], bundle_id, purpose, signed_id, kyber_id, signed_record, kyber_record, placeholder_bundle_bytes(), created_ms],
        )?;
        Ok(())
    }

    /// A monthly replacement: the old bundle keeps its keys for the 24-hour grace.
    pub fn mark_replaced(db: &Connection, group: &[u8; 16], bundle_id: u32, now_ms: i64) -> Result<(), StateErr> {
        let n = db.execute(
            "UPDATE group_prekeys SET replaced_ms = ? WHERE group_id = ? AND bundle_id = ?",
            params![now_ms, &group[..], bundle_id],
        )?;
        if n == 0 { Err(StateErr::NoSuchBundle) } else { Ok(()) }
    }

    /// Retention end for a friend request whose signed expiry is `expiry_ms`.
    pub fn retention_end(expiry_ms: i64) -> i64 {
        expiry_ms + SKEW_MS
    }

    /// Pins in force at `now_ms` (a pin counts until its retention end, whatever happened to
    /// the request that made it).
    pub fn pins_active(db: &Connection, now_ms: i64) -> Result<i64, StateErr> {
        Ok(db.query_row("SELECT COUNT(*) FROM group_prekeys WHERE pinned_until_ms > ?", [now_ms], |r| r.get(0))?)
    }

    /// Pins a bundle until `until_ms`. There is no release call: a pin ends only by passing
    /// its retention end. A second pin on the same bundle can only extend it.
    pub fn pin(db: &Connection, group: &[u8; 16], bundle_id: u32, until_ms: i64, now_ms: i64) -> Result<(), StateErr> {
        let tx = db.unchecked_transaction()?;
        let cur: Option<Option<i64>> = tx
            .query_row("SELECT pinned_until_ms FROM group_prekeys WHERE group_id = ? AND bundle_id = ?", params![&group[..], bundle_id], |r| r.get(0))
            .optional()?;
        let Some(cur) = cur else { return Err(StateErr::NoSuchBundle) };
        let already = cur.is_some_and(|c| c > now_ms);
        if !already && Self::pins_active(&tx, now_ms)? >= MAX_PINS {
            return Err(StateErr::TooManyPins);
        }
        let new_until = cur.map_or(until_ms, |c| c.max(until_ms));
        tx.execute("UPDATE group_prekeys SET pinned_until_ms = ? WHERE group_id = ? AND bundle_id = ?", params![new_until, &group[..], bundle_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes replaced bundles whose 24-hour grace is over and which no pin holds, with their
    /// used-base-key rows, in one transaction. Rows never replaced (current monthly bundle,
    /// catch-up bundles) are untouched. Returns the bundle count deleted.
    pub fn sweep(db: &Connection, now_ms: i64) -> Result<usize, StateErr> {
        let tx = db.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM group_used_base_keys WHERE (group_id, bundle_id) IN (SELECT group_id, bundle_id FROM group_prekeys WHERE replaced_ms IS NOT NULL AND ? - replaced_ms >= ? AND (pinned_until_ms IS NULL OR pinned_until_ms <= ?))",
            params![now_ms, GRACE_MS, now_ms],
        )?;
        let n = tx.execute(
            "DELETE FROM group_prekeys WHERE replaced_ms IS NOT NULL AND ? - replaced_ms >= ? AND (pinned_until_ms IS NULL OR pinned_until_ms <= ?)",
            params![now_ms, GRACE_MS, now_ms],
        )?;
        tx.commit()?;
        Ok(n)
    }

    pub fn used_rows(db: &Connection, group: &[u8; 16], member: &[u8; 32]) -> Result<i64, StateErr> {
        Ok(db.query_row("SELECT COUNT(*) FROM group_used_base_keys WHERE group_id = ? AND member = ?", params![&group[..], &member[..]], |r| r.get(0))?)
    }
    pub fn bundle_count(db: &Connection) -> Result<i64, StateErr> {
        Ok(db.query_row("SELECT COUNT(*) FROM group_prekeys", [], |r| r.get(0))?)
    }
    pub fn used_total(db: &Connection) -> Result<i64, StateErr> {
        Ok(db.query_row("SELECT COUNT(*) FROM group_used_base_keys", [], |r| r.get(0))?)
    }
}

/// Transaction brackets for "authenticate, compare, then commit or commit nothing" (group 3.11).
pub fn begin(db: &Connection) {
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
}
pub fn commit(db: &Connection) {
    db.execute_batch("COMMIT").unwrap();
}
pub fn rollback(db: &Connection) {
    db.execute_batch("ROLLBACK").unwrap();
}

#[derive(Debug)]
struct DbErr(String);
impl std::fmt::Display for DbErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for DbErr {}

fn cb(m: &'static str) -> impl FnOnce(rusqlite::Error) -> SignalProtocolError {
    move |e| SignalProtocolError::ApplicationCallbackError(m, Box::new(DbErr(e.to_string())))
}

/// libsignal's `KyberPreKeyStore` over `group_prekeys` and `group_used_base_keys`, for one group.
///
/// libsignal's trait passes no sender, so the caller sets `member` (the sender's 32-byte key)
/// before every decrypt: it is the `member` column of the used-base-key record.
pub struct SqlKyber {
    pub db: Rc<Connection>,
    pub group: [u8; 16],
    /// `None` = sender unknown: the decrypt is refused and nothing is stored (owner-approved, 29 Nov 2026).
    pub member: Option<[u8; 32]>,
}

#[async_trait(?Send)]
impl KyberPreKeyStore for SqlKyber {
    async fn get_kyber_pre_key(&self, id: KyberPreKeyId) -> Result<KyberPreKeyRecord, SignalProtocolError> {
        let bytes: Option<Vec<u8>> = self
            .db
            .query_row("SELECT kyber_record FROM group_prekeys WHERE group_id = ? AND kyber_prekey_id = ?", params![&self.group[..], u32::from(id)], |r| r.get(0))
            .optional()
            .map_err(cb("get_kyber_pre_key"))?;
        match bytes {
            Some(b) => KyberPreKeyRecord::deserialize(&b),
            None => Err(SignalProtocolError::InvalidKyberPreKeyId),
        }
    }

    async fn save_kyber_pre_key(&mut self, id: KyberPreKeyId, record: &KyberPreKeyRecord) -> Result<(), SignalProtocolError> {
        let n = self
            .db
            .execute("UPDATE group_prekeys SET kyber_record = ? WHERE group_id = ? AND kyber_prekey_id = ?", params![record.serialize()?, &self.group[..], u32::from(id)])
            .map_err(cb("save_kyber_pre_key"))?;
        if n == 0 { Err(SignalProtocolError::InvalidKyberPreKeyId) } else { Ok(()) }
    }

    async fn mark_kyber_pre_key_used(&mut self, kyber_id: KyberPreKeyId, ec_id: SignedPreKeyId, base_key: &PublicKey) -> Result<(), SignalProtocolError> {
        let bundle: Option<(i64, i64)> = self
            .db
            .query_row(
                "SELECT bundle_id, signed_prekey_id FROM group_prekeys WHERE group_id = ? AND kyber_prekey_id = ?",
                params![&self.group[..], u32::from(kyber_id)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(cb("mark_kyber_pre_key_used"))?;
        let Some((bundle_id, signed_id)) = bundle else { return Err(SignalProtocolError::InvalidKyberPreKeyId) };
        let Some(member) = self.member else {
            return Err(SignalProtocolError::InvalidMessage(CiphertextMessageType::PreKey, "unknown sender".to_owned()));
        };
        let purpose: i64 = self
            .db
            .query_row("SELECT purpose FROM group_prekeys WHERE group_id = ? AND bundle_id = ?", params![&self.group[..], bundle_id], |r| r.get(0))
            .map_err(cb("mark_kyber_pre_key_used"))?;
        if purpose == PURPOSE_CATCH_UP {
            let n: i64 = self
                .db
                .query_row(
                    "SELECT COUNT(*) FROM group_used_base_keys u JOIN group_prekeys p ON p.group_id = u.group_id AND p.bundle_id = u.bundle_id WHERE u.group_id = ? AND u.member = ? AND p.purpose = 1",
                    params![&self.group[..], &member[..]],
                    |r| r.get(0),
                )
                .map_err(cb("mark_kyber_pre_key_used"))?;
            if n >= MAX_CATCH_UP_ROWS {
                return Err(SignalProtocolError::InvalidMessage(CiphertextMessageType::PreKey, "catch-up limit reached".to_owned()));
            }
        }
        if signed_id != i64::from(u32::from(ec_id)) {
            return Err(SignalProtocolError::InvalidSignedPreKeyId);
        }
        let r = self.db.execute(
            "INSERT INTO group_used_base_keys(group_id, bundle_id, member, base_key, used_ms) VALUES (?,?,?,?,0)",
            params![&self.group[..], bundle_id, &member[..], &base_key.serialize()[..]],
        );
        match r {
            Ok(_) => Ok(()),
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => {
                Err(SignalProtocolError::InvalidMessage(CiphertextMessageType::PreKey, "reused base key".to_owned()))
            }
            Err(e) => Err(cb("mark_kyber_pre_key_used")(e)),
        }
    }
}

/// Which table a session lives in. `Contact` is `sessions` (one per contact, 33-byte identity);
/// `Group` is `group_sessions` (one per group and member, 32-byte key): never shared.
#[derive(Clone)]
pub enum Scope {
    Contact,
    Group([u8; 16]),
}

/// libsignal's `SessionStore` over `sessions` or `group_sessions`. The libsignal address name
/// is the hex of the peer key; it is only a lookup key here.
pub struct SqlSessions {
    pub db: Rc<Connection>,
    pub scope: Scope,
}

pub fn addr(key: &[u8]) -> ProtocolAddress {
    ProtocolAddress::new(key.iter().map(|b| format!("{b:02x}")).collect(), DeviceId::new(1).unwrap())
}
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

#[async_trait(?Send)]
impl SessionStore for SqlSessions {
    async fn load_session(&self, a: &ProtocolAddress) -> Result<Option<SessionRecord>, SignalProtocolError> {
        let key = unhex(a.name());
        let bytes: Option<Vec<u8>> = match &self.scope {
            Scope::Contact => self.db.query_row("SELECT record FROM sessions WHERE contact = ?", [&key], |r| r.get(0)).optional(),
            Scope::Group(g) => self.db.query_row("SELECT record FROM group_sessions WHERE group_id = ? AND member = ?", params![&g[..], &key], |r| r.get(0)).optional(),
        }
        .map_err(cb("load_session"))?;
        bytes.map(|b| SessionRecord::deserialize(&b)).transpose()
    }

    async fn store_session(&mut self, a: &ProtocolAddress, rec: &SessionRecord) -> Result<(), SignalProtocolError> {
        let key = unhex(a.name());
        let bytes = rec.serialize()?;
        match &self.scope {
            Scope::Contact => self.db.execute("INSERT OR REPLACE INTO sessions(contact, record, updated_ms) VALUES (?,?,0)", params![&key, &bytes]),
            Scope::Group(g) => self.db.execute(
                "INSERT OR REPLACE INTO group_sessions(group_id, member, record, updated_ms, provisional, chosen_base_key, retiring) VALUES (?,?,?,0,0,NULL,0)",
                params![&g[..], &key, &bytes],
            ),
        }
        .map_err(cb("store_session"))?;
        Ok(())
    }
}

pub fn count_sessions(db: &Connection) -> (i64, i64) {
    (
        db.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0)).unwrap(),
        db.query_row("SELECT COUNT(*) FROM group_sessions", [], |r| r.get(0)).unwrap(),
    )
}

/// Yap's check made before libsignal: drop a sender-key message more than 2,000 chain steps
/// ahead of the last step seen from that sender (group 3.6). `iteration` is read without
/// decrypting (`SenderKeyMessage::iteration`).
pub fn within_step_limit(last_seen: u32, message_iteration: u32) -> bool {
    message_iteration.saturating_sub(last_seen) <= MAX_STEPS_AHEAD
}
