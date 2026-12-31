//! Friends flares, the vault side (flare engine specification, section 4.4 and 5.3): the
//! `flare_items` table that says what to delete, the ownership lookup, admission of a received
//! flare with the early-piece drain, the tracked cleanup through the merged store deletion, the
//! pre-recovery pass, the sweep, and the posting and fan-out operations.
//!
//! One rule runs through all of it: the attachment store owns the files and its own charge while
//! its row exists. The vault records the amount, asks the store to finish and waits. It never
//! removes, renames or moves a flare's file itself.
use super::*;
use crate::engine::FlareOutcome;
use std::collections::BTreeSet;
use yap_core::attachment::check_flare_manifest;
use yap_sqlcipher::rusqlite::{Connection, Transaction};

/// The chat that holds the poster's own copy of a flare. No real contact can have this ID.
pub(super) const OWN_CHAT: &str = "flare.own";

pub(super) const ITEM_PENDING: i64 = 0;
pub(super) const ITEM_LIVE: i64 = 1;
pub(super) const ITEM_DELETING: i64 = 2;

/// At most this many incomplete flares phone-wide and in one friend's chat.
const INCOMPLETE_PHONE: i64 = 32;
const INCOMPLETE_CHAT: i64 = 4;

/// The tables of this work item. `storage/` is not changed, so they are made here, at open.
pub(super) fn create_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS flare_items(
            attachment_id BLOB PRIMARY KEY, chat_id BLOB NOT NULL, manifest_hash BLOB NOT NULL,
            state INTEGER NOT NULL, own INTEGER NOT NULL DEFAULT 0, posted_ms INTEGER NOT NULL DEFAULT 0,
            expires_ms INTEGER NOT NULL, charge INTEGER NOT NULL DEFAULT 0,
            cleanup_bytes INTEGER NOT NULL DEFAULT 0, hidden INTEGER NOT NULL DEFAULT 0,
            off_hidden INTEGER NOT NULL DEFAULT 0, owned INTEGER NOT NULL DEFAULT 0
         ) STRICT, WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS outbox_internet(
            relay_key BLOB PRIMARY KEY, chat_id BLOB, message_id BLOB, created_ms INTEGER NOT NULL,
            expires_ms INTEGER NOT NULL, envelope BLOB NOT NULL
         ) STRICT, WITHOUT ROWID;",
    )?;
    Ok(())
}

/// An early piece: its meta key, offset, expiry and bytes.
pub(super) type EarlyRow = (String, u64, u64, Vec<u8>);

/// A stand-in for a power cut in tests: the code stops where it is and does none of its rollback.
#[derive(Debug)]
pub(crate) struct Crash(pub String);
impl std::fmt::Display for Crash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "simulated crash at {}", self.0)
    }
}
impl std::error::Error for Crash {}

/// Test hooks. Compiled out of every build that ships.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Hooks {
    /// Stop (as if the power failed) at the next time this point is reached.
    pub crash: Option<String>,
    /// One entry per `attachment_owner` call: true makes that call fail.
    pub owner_fail: std::collections::VecDeque<bool>,
    /// Every point reached, in order.
    pub seen: Vec<String>,
    /// Calls to `admit_flare`.
    pub flare_admissions: usize,
    /// Entries into the ordinary manifest arm of `apply_event` and into `write_piece`.
    pub ordinary_manifests: usize,
    pub ordinary_writes: usize,
    /// Run once when a point is reached for the `skip + 1`th time. Its error is the point's error.
    pub on_point: Option<(&'static str, usize, PointAction)>,
    /// Makes the next `Store::delete` of the tracked cleanup answer "no such attachment".
    pub delete_missing: bool,
}

#[cfg(test)]
pub(crate) type PointAction = Box<dyn FnOnce(&mut Vault) -> Result<()>>;

/// The owner of an attachment ID: the chat it was stored for, the SHA-256 of its manifest bytes and
/// what the store charges for it.
#[derive(Debug, PartialEq, Eq, Clone)]
pub(super) struct Owner {
    pub chat: Vec<u8>,
    pub hash: Vec<u8>,
    pub charged: i64,
}

pub(super) struct ItemRow {
    pub chat: Vec<u8>,
    pub hash: Vec<u8>,
    pub state: i64,
    pub own: bool,
    pub posted: i64,
    pub expires: i64,
    pub charge: i64,
    pub hidden: bool,
    pub off_hidden: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PieceResult {
    Written,
    Complete,
    Dropped,
    WholeFileFailed,
}

#[derive(Debug)]
pub(super) enum Stage {
    /// Reading the owner or writing the range: the flare stays as it was.
    Range,
    /// The whole-file check, `finish` or `publish`: the flare is rolled back.
    Publish,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Cleanup {
    /// Both files, the store row and its charge are gone, and so is the flare row.
    Done,
    /// The store's deletion is outstanding (an unlink failed): the flare row stays `deleting`.
    Outstanding,
}

pub(super) enum Admission {
    Admitted {
        /// The early rows to delete in the snapshot's transaction.
        early: Vec<String>,
        /// The whole file arrived early and is published.
        published: bool,
    },
    Refused,
    Collision,
}

/// What a step does in its transaction and after it, for friends flares.
#[derive(Default)]
pub(super) struct Plan {
    pub live: Vec<[u8; 16]>,
    pub early_delete: Vec<String>,
    pub delete: Vec<String>,
    pub hide: Vec<String>,
    pub shown: Vec<String>,
    pub new: Vec<String>,
    pub gone: Vec<String>,
}

fn hash_of(manifest: &[u8]) -> Vec<u8> {
    Sha256::digest(manifest).to_vec()
}

/// An error that is not a power cut: only these are rolled back.
fn recoverable(e: &anyhow::Error) -> bool {
    !e.is::<Crash>()
}

impl Vault {
    /// A crash point. In a test build it can stop the code here; in a shipped build it does nothing.
    pub(super) fn point(&mut self, _name: &str) -> Result<()> {
        #[cfg(test)]
        {
            self.hooks.seen.push(_name.to_owned());
            if self.hooks.crash.as_deref() == Some(_name) {
                self.hooks.crash = None;
                return Err(Crash(_name.to_owned()).into());
            }
            if let Some((name, skip, _)) = &mut self.hooks.on_point
                && *name == _name
            {
                if *skip > 0 {
                    *skip -= 1;
                } else if let Some((_, _, action)) = self.hooks.on_point.take() {
                    return action(self);
                }
            }
        }
        Ok(())
    }

    /// The owner of an attachment ID. A database error is an `Err`; only a successful query with no
    /// row is `Ok(None)`. `Store::state` is never used for an ownership or absence decision.
    pub(super) fn attachment_owner(&mut self, id: &[u8; 16]) -> Result<Option<Owner>> {
        #[cfg(test)]
        if self.hooks.owner_fail.pop_front() == Some(true) {
            return Err(anyhow!("simulated lookup failure"));
        }
        let row = self
            .store
            .conn
            .query_row(
                "SELECT chat_id, manifest, charged_bytes FROM attachments WHERE attachment_id = ?1",
                [&id[..]],
                |r| {
                    Ok((
                        r.get::<_, Vec<u8>>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(|(chat, manifest, charged)| Owner {
            chat,
            hash: hash_of(&manifest),
            charged,
        }))
    }

    pub(super) fn item_row(&self, id: &[u8; 16]) -> Result<Option<ItemRow>> {
        Ok(self
            .store
            .conn
            .query_row(
                "SELECT chat_id, manifest_hash, state, own, posted_ms, expires_ms, charge, cleanup_bytes,
                        hidden, off_hidden FROM flare_items WHERE attachment_id = ?1",
                [&id[..]],
                |r| {
                    Ok(ItemRow {
                        chat: r.get(0)?,
                        hash: r.get(1)?,
                        state: r.get(2)?,
                        own: r.get::<_, i64>(3)? != 0,
                        posted: r.get(4)?,
                        expires: r.get(5)?,
                        charge: r.get(6)?,
                        hidden: r.get::<_, i64>(8)? != 0,
                        off_hidden: r.get::<_, i64>(9)? != 0,
                    })
                },
            )
            .optional()?)
    }

    fn owns(row: &ItemRow, owner: &Owner) -> bool {
        owner.chat == row.chat && owner.hash == row.hash
    }

    // ------------------------------------------------------------------ deletion

    /// The one wrapper every attachment deletion in the vault goes through. A flare (a `flare_items`
    /// row, or an attachment stored in the poster's own chat) runs the tracked cleanup; anything else
    /// is deleted as before. A read error keeps the attachment.
    pub(super) fn delete_attachment(&mut self, id: &[u8; 16]) {
        let flare = self.item_row(id).map(|r| r.is_some()).and_then(|row| {
            if row {
                return Ok(true);
            }
            Ok(self
                .store
                .conn
                .query_row(
                    "SELECT chat_id FROM attachments WHERE attachment_id = ?1",
                    [&id[..]],
                    |r| r.get::<_, Vec<u8>>(0),
                )
                .optional()?
                .is_some_and(|chat| chat == OWN_CHAT.as_bytes()))
        });
        match flare {
            Ok(true) => {
                let _ = self.flare_cleanup_for(id);
            }
            Ok(false) => {
                let _ = self.store.delete(id, None);
            }
            Err(_) => {}
        }
    }

    /// Cleanup for an attachment that is Flare's but may have no row yet (an own copy): the row is
    /// made first, as `deleting`, with the charge saved.
    pub(super) fn flare_cleanup_for(&mut self, id: &[u8; 16]) -> Result<Cleanup> {
        if self.item_row(id)?.is_none() {
            let owner = self.attachment_owner(id)?;
            match owner {
                Some(o) if o.chat == OWN_CHAT.as_bytes() => {
                    self.store.conn.execute(
                        "INSERT OR IGNORE INTO flare_items(attachment_id, chat_id, manifest_hash, state, own,
                            expires_ms, charge, cleanup_bytes, owned) VALUES (?1, ?2, ?3, ?4, 1, 0, ?5, ?5, 1)",
                        params![&id[..], o.chat, o.hash, ITEM_DELETING, o.charged],
                    )?;
                }
                _ => return Ok(Cleanup::Done),
            }
        }
        self.flare_cleanup(id)
    }

    /// The tracked cleanup (4.4). Ownership checks stay fallible, the charge is recorded in the
    /// `flare_items` row before anything is asked of the store, and `Store::delete` is called only for an
    /// attachment that has this flare's chat and manifest hash.
    pub(super) fn flare_cleanup(&mut self, id: &[u8; 16]) -> Result<Cleanup> {
        let Some(row) = self.item_row(id)? else {
            return Ok(Cleanup::Done);
        };
        let owner = self.attachment_owner(id)?;
        let mine = owner.as_ref().is_some_and(|o| Self::owns(&row, o));
        if row.state != ITEM_DELETING {
            let charge = match &owner {
                Some(o) if mine => o.charged,
                _ => row.charge,
            };
            self.store.conn.execute(
                "UPDATE flare_items SET state = ?2, cleanup_bytes = ?3 WHERE attachment_id = ?1",
                params![&id[..], ITEM_DELETING, charge],
            )?;
        }
        self.point("cleanup_marked")?;
        match owner {
            // The store's row is gone, so (item B) both files are already removed.
            None => self.drop_item(id),
            // Not this flare's: nothing of Flare's remains. The flare row alone goes.
            Some(_) if !mine => self.drop_item(id),
            Some(_) => {
                #[cfg(test)]
                let missing = std::mem::take(&mut self.hooks.delete_missing);
                #[cfg(not(test))]
                let missing = false;
                let result = if missing {
                    Err(AttachErr::NoSuchAttachment)
                } else {
                    self.store.delete(id, None)
                };
                self.point("cleanup_deleted")?;
                match result {
                    Ok(()) => self.drop_item(id),
                    // An unlink failed: the store keeps its row, marks and charge and owns the
                    // outstanding deletion. The flare row stays `deleting`. Nothing is moved.
                    Err(AttachErr::Io(_)) => Ok(Cleanup::Outstanding),
                    Err(AttachErr::NoSuchAttachment) => {
                        if self.attachment_owner(id)?.is_none() {
                            self.drop_item(id)
                        } else {
                            Ok(Cleanup::Outstanding)
                        }
                    }
                    // A database error says nothing about the files: keep everything.
                    Err(_) => Ok(Cleanup::Outstanding),
                }
            }
        }
    }

    fn drop_item(&mut self, id: &[u8; 16]) -> Result<Cleanup> {
        self.store.conn.execute(
            "DELETE FROM flare_items WHERE attachment_id = ?1",
            [&id[..]],
        )?;
        Ok(Cleanup::Done)
    }

    // ------------------------------------------------------------------ the early rows

    /// The rows held for this chat's flare, read without deleting them (the drain copies).
    pub(super) fn read_early(&self, chat: &str, hex: &str) -> Result<Vec<EarlyRow>> {
        let prefix = format!("early.{chat}.{hex}.");
        let mut stmt = self.store.conn.prepare(
            "SELECT key, bval FROM meta WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key",
        )?;
        let rows: Vec<(String, Vec<u8>)> = stmt
            .query_map([&prefix], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        let mut out = Vec::new();
        for (key, held) in rows {
            let offset: u64 = key
                .rsplit('.')
                .next()
                .and_then(|o| o.parse().ok())
                .unwrap_or(0);
            if held.len() > 4 {
                let total = u64::from(u32::from_be_bytes(held[..4].try_into().unwrap()));
                out.push((key, offset, total, held[4..].to_vec()));
            }
        }
        Ok(out)
    }

    /// Purges one chat's early rows for an ID, and nothing else.
    pub(super) fn purge_early(&self, chat: &str, hex: &str) {
        let prefix = format!("early.{chat}.{hex}.");
        let _ = self.store.conn.execute(
            "DELETE FROM meta WHERE substr(key, 1, length(?1)) = ?1",
            [&prefix],
        );
    }

    // ------------------------------------------------------------------ writing a flare's pieces

    /// As `write_piece`, but fallible and with the whole-file check done here on the staged bytes,
    /// before `Store::finish` is called, so `finish` never reaches its own `reset` or `delete`.
    pub(super) fn write_flare_piece(
        &mut self,
        chat: &str,
        id: &[u8; 16],
        offset: u64,
        total: u64,
        piece: &[u8],
    ) -> std::result::Result<PieceResult, (Stage, anyhow::Error)> {
        let range = |e: anyhow::Error| (Stage::Range, e);
        let owner = self.attachment_owner(id).map_err(range)?;
        match owner {
            Some(o) if o.chat == chat.as_bytes() => {}
            _ => return Ok(PieceResult::Dropped),
        }
        let Some(m) = self.store.manifest(id).and_then(|m| Yam1::decode(&m).ok()) else {
            return Ok(PieceResult::Dropped);
        };
        if total != m.encrypted_size {
            return Ok(PieceResult::Dropped);
        }
        match self.store.write_range(id, offset, piece, None) {
            Ok(_) => {}
            Err(AttachErr::DroppedRange | AttachErr::WrongState(_) | AttachErr::TooManyRanges) => {
                return Ok(PieceResult::Dropped);
            }
            Err(e) => return Err((Stage::Range, anyhow!("storing a flare piece: {e:?}"))),
        }
        self.point("range").map_err(range)?;
        if !self
            .store
            .complete(id)
            .map_err(|e| (Stage::Range, anyhow!("{e:?}")))?
        {
            return Ok(PieceResult::Written);
        }
        let publish = |e: anyhow::Error| (Stage::Publish, e);
        let staged = self
            .store
            .staging_path(id)
            .ok_or_else(|| publish(anyhow!("staged flare not found")))?;
        let data = std::fs::read(staged).map_err(|e| publish(e.into()))?;
        let wanted = stream_manifest(&m);
        if attachment::decrypt(&m.key, &m.nonce, &wanted, &data).is_err() {
            return Ok(PieceResult::WholeFileFailed);
        }
        match self.store.finish(id, |_| true, None) {
            Ok(PUBLISHED) => {}
            Ok(other) => return Err(publish(anyhow!("unexpected publication state {other}"))),
            Err(e) => return Err(publish(anyhow!("publishing a flare: {e:?}"))),
        }
        self.point("publish").map_err(publish)?;
        Ok(PieceResult::Complete)
    }

    // ------------------------------------------------------------------ admission

    fn incomplete_counts(&self, chat: &[u8]) -> Result<(i64, i64)> {
        let count = |sql: &str, extra: Option<&[u8]>| -> Result<i64> {
            let n = match extra {
                Some(c) => {
                    self.store
                        .conn
                        .query_row(sql, params![PUBLISHED, ITEM_DELETING, c], |r| r.get(0))?
                }
                None => self
                    .store
                    .conn
                    .query_row(sql, params![PUBLISHED, ITEM_DELETING], |r| r.get(0))?,
            };
            Ok(n)
        };
        let base = "SELECT COUNT(*) FROM flare_items f LEFT JOIN attachments a ON a.attachment_id = f.attachment_id
                    WHERE f.state != ?2 AND (a.state IS NULL OR a.state != ?1)";
        Ok((
            count(base, None)?,
            count(&format!("{base} AND f.chat_id = ?3"), Some(chat))?,
        ))
    }

    /// The bytes friends flares hold, counted from `flare_items` alone and once per row: the stored
    /// size while a flare is held, `cleanup_bytes` once it is `deleting`.
    pub(super) fn flare_bytes(&self) -> Result<i64> {
        Ok(self.store.conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN state = ?1 THEN cleanup_bytes ELSE charge END), 0) FROM flare_items",
            [ITEM_DELETING],
            |r| r.get(0),
        )?)
    }

    /// The flare share (4.3): at most 32 incomplete flares phone-wide and 4 in one chat, and flare
    /// bytes at most a quarter of the attachment limit. Checked before the intent row.
    fn flare_room(&self, chat: &[u8], extra: u64, slots: bool) -> Result<bool> {
        if slots {
            let (all, mine) = self.incomplete_counts(chat)?;
            if all >= INCOMPLETE_PHONE || mine >= INCOMPLETE_CHAT {
                return Ok(false);
            }
        }
        Ok(self.flare_bytes()?.saturating_add(extra as i64) <= (self.store.limit / 4) as i64)
    }

    /// A received flare's manifest (4.4): the lookup and precheck, the share check, the intent row,
    /// `admit`, the post-commit cleanup, and the non-consuming drain of this chat's early rows.
    /// `Err` is the outcome `Failed`: nothing is acknowledged and the sender retries.
    pub(super) fn admit_flare(&mut self, event: &Value, now: u64) -> Result<Admission> {
        #[cfg(test)]
        {
            self.hooks.flare_admissions += 1;
        }
        let text = |k: &str| event.get(k).and_then(Value::as_str).unwrap_or("");
        let (chat, hex) = (text("contact").to_owned(), text("id").to_owned());
        let id = id_of(&hex)?;
        let manifest = bytes::decode(text("manifest"), 4_096 + 512)?;
        let yam = Yam1::decode(&manifest).map_err(|e| anyhow!("invalid flare manifest: {e:?}"))?;
        let hash = hash_of(&manifest);
        let expires = event["flare"]["expires"].as_u64().unwrap_or(0);
        let posted = u64::from(event["flare"]["posted"].as_u64().unwrap_or(0) as u32) * 1000;
        let chat_bytes = chat.as_bytes().to_vec();
        // The ownership rule: the intent row is taken only if no attachment with this ID exists.
        if let Some(owner) = self.attachment_owner(&id)? {
            if owner.chat == chat_bytes {
                return Ok(Admission::Collision);
            }
            self.purge_early(&chat, &hex);
            return Ok(Admission::Refused);
        }
        if expires <= now || !self.flare_room(&chat_bytes, yam.encrypted_size, true)? {
            self.purge_early(&chat, &hex);
            return Ok(Admission::Refused);
        }
        self.store.conn.execute(
            "INSERT INTO flare_items(attachment_id, chat_id, manifest_hash, state, own, posted_ms, expires_ms, charge)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7)",
            params![&id[..], chat_bytes, hash, ITEM_PENDING, posted as i64, expires as i64, yam.encrypted_size as i64],
        )?;
        self.point("intent")?;
        let admitted = self.store.admit(
            &id,
            &chat_bytes,
            yam.kind as i64,
            yam.plaintext_size,
            yam.encrypted_size,
            yam.segments as u64,
            &manifest,
            now as i64,
        );
        self.point("admit")?;
        if admitted.is_err() {
            // An error does not prove nothing was created: `admit` commits before it makes the file.
            return self.after_failed_admit(&id, &chat, &hex, &hash);
        }
        self.store.conn.execute(
            "UPDATE flare_items SET owned = 1 WHERE attachment_id = ?1",
            [&id[..]],
        )?;
        // The drain copies and leaves the early rows in place: they are the only copy of pieces that
        // were already acknowledged. They go in the snapshot's transaction, not before.
        let held = match self.read_early(&chat, &hex) {
            Ok(h) => h,
            Err(e) => return self.roll_back(&id, e),
        };
        let mut early = Vec::new();
        for (n, (key, offset, total, piece)) in held.iter().enumerate() {
            early.push(key.clone());
            match self.write_flare_piece(&chat, &id, *offset, *total, piece) {
                Ok(PieceResult::WholeFileFailed) => {
                    self.refuse_after_cleanup(&id)?;
                    self.purge_early(&chat, &hex);
                    return Ok(Admission::Refused);
                }
                Ok(_) => {}
                Err((_, e)) => return self.roll_back(&id, e),
            }
            self.point(&format!("range{n}"))?;
        }
        if expires <= now {
            self.refuse_after_cleanup(&id)?;
            self.purge_early(&chat, &hex);
            return Ok(Admission::Refused);
        }
        let published = self.store.state(&id) == Some(PUBLISHED);
        Ok(Admission::Admitted { early, published })
    }

    /// The admission could not go on: the whole admission is rolled back by the cleanup and the
    /// outcome is `Failed`. A power cut is not rolled back; the next open finishes it.
    fn roll_back(&mut self, id: &[u8; 16], error: anyhow::Error) -> Result<Admission> {
        if recoverable(&error) {
            let _ = self.flare_cleanup(id);
        }
        Err(error)
    }

    /// The cleanup, then "refused and acknowledged". If the cleanup itself cannot finish (the row is
    /// `deleting` and the store owns an outstanding deletion) the flare is still refused.
    fn refuse_after_cleanup(&mut self, id: &[u8; 16]) -> Result<()> {
        match self.flare_cleanup(id) {
            Ok(_) => Ok(()),
            Err(e) if !recoverable(&e) => Err(e),
            // A lookup error leaves the row for the sweep; the flare is not admitted either way.
            Err(_) => Ok(()),
        }
    }

    fn after_failed_admit(
        &mut self,
        id: &[u8; 16],
        chat: &str,
        hex: &str,
        hash: &[u8],
    ) -> Result<Admission> {
        match self.attachment_owner(id) {
            // Cannot tell. The intent row stays, nothing is acknowledged, the sweep repeats the lookup.
            Err(e) => Err(e),
            Ok(None) => {
                // `admit` failed before its commit (no space, a slot limit): only now does the row go.
                self.drop_item(id)?;
                self.purge_early(chat, hex);
                Ok(Admission::Refused)
            }
            Ok(Some(owner)) if owner.chat == chat.as_bytes() && owner.hash == hash => {
                self.refuse_after_cleanup(id)?;
                self.purge_early(chat, hex);
                Ok(Admission::Refused)
            }
            Ok(Some(owner)) => {
                // Not this flare's (the precheck found none, but it is checked, not assumed).
                self.drop_item(id)?;
                if owner.chat == chat.as_bytes() {
                    Ok(Admission::Collision)
                } else {
                    self.purge_early(chat, hex);
                    Ok(Admission::Refused)
                }
            }
        }
    }

    /// A later piece of a flare that is already admitted. Returns the flare's ID as hex when this
    /// piece completed it, and whether the flare was lost.
    fn flare_piece(&mut self, event: &Value) -> Result<(bool, bool)> {
        let text = |k: &str| event.get(k).and_then(Value::as_str).unwrap_or("");
        let (chat, hex) = (text("contact"), text("id"));
        let Ok(id) = id_of(hex) else {
            return Ok((false, false));
        };
        let Ok(piece) = bytes::decode(text("bytes"), PIECE_MAX_BYTES) else {
            return Ok((false, false));
        };
        let offset = event.get("offset").and_then(Value::as_u64).unwrap_or(0);
        let total = event.get("total").and_then(Value::as_u64).unwrap_or(0);
        match self.item_row(&id) {
            Ok(Some(row)) if row.state == ITEM_LIVE && row.chat == chat.as_bytes() => {}
            _ => return Ok((false, false)),
        }
        match self.write_flare_piece(chat, &id, offset, total, &piece) {
            Ok(PieceResult::Complete) => Ok((true, false)),
            Ok(PieceResult::Written | PieceResult::Dropped) => Ok((false, false)),
            Ok(PieceResult::WholeFileFailed) => {
                self.flare_cleanup(&id)?;
                Ok((false, true))
            }
            Err((Stage::Range, e)) if recoverable(&e) => Ok((false, false)),
            Err((Stage::Publish, e)) if recoverable(&e) => {
                // The attachment may now be `Publishing` with its final name recorded: the tracked
                // cleanup runs in this step, not at the next open.
                let _ = self.flare_cleanup(&id);
                Ok((false, true))
            }
            Err((_, e)) => Err(e),
        }
    }

    /// The vault's part of a step, run after the engine and before the snapshot is stored.
    pub(super) fn flare_before_commit(
        &mut self,
        state: &mut State,
        data: &Value,
        now: u64,
    ) -> Result<Plan> {
        let mut plan = Plan::default();
        let list = |name: &str| -> Vec<String> {
            data.get(name)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        };
        plan.delete = list("flare_delete");
        plan.hide = list("flare_hide");
        plan.shown = list("flare_shown");
        // Manifests the engine refused: their early pieces go with the snapshot that records it.
        for pair in data["flare_purge"].as_array().into_iter().flatten() {
            if let (Some(chat), Some(hex)) = (pair[0].as_str(), pair[1].as_str()) {
                let early = self.read_early(chat, hex)?;
                plan.early_delete.extend(early.into_iter().map(|row| row.0));
            }
        }
        let Some(event) = data.get("attachment").filter(|e| e.is_object()) else {
            return Ok(plan);
        };
        let text = |k: &str| {
            event
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let (contact, hex) = (text("contact"), text("id"));
        match (text("type").as_str(), event.get("flare")) {
            ("manifest", Some(_)) => match self.admit_flare(event, now)? {
                Admission::Admitted { early, published } => {
                    // Room was found, with every held flare still counted: only now does the
                    // oldest of eight go, committed together with the newcomer.
                    plan.delete
                        .extend(state.flare_outcome(&contact, &hex, FlareOutcome::Admitted));
                    if let Ok(id) = id_of(&hex) {
                        plan.live.push(id);
                    }
                    plan.early_delete.extend(early);
                    if published {
                        plan.new.push(hex);
                    }
                }
                Admission::Refused => {
                    state.flare_outcome(&contact, &hex, FlareOutcome::Refused);
                }
                Admission::Collision => {
                    state.flare_outcome(&contact, &hex, FlareOutcome::Collision);
                }
            },
            ("piece", Some(flare)) if flare.as_bool() == Some(true) => {
                let (new, gone) = self.flare_piece(event)?;
                if new {
                    plan.new.push(hex.clone());
                }
                if gone {
                    state.flare_mark_deleted(&contact, &hex);
                    plan.gone.push(hex);
                }
            }
            _ => {}
        }
        Ok(plan)
    }

    /// Every flare the vault holds, received and own, that is not already being deleted.
    pub(super) fn flare_ids(&self) -> Result<Vec<String>> {
        let mut q = self
            .store
            .conn
            .prepare("SELECT attachment_id FROM flare_items WHERE state != ?1")?;
        let ids = q
            .query_map([ITEM_DELETING], |r| r.get::<_, Vec<u8>>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(ids.iter().map(|id| bytes::hex(id)).collect())
    }

    /// The vault's part of the snapshot's transaction: flares become `live` and their early rows go
    /// together with the snapshot; flares the engine asked to delete are marked `deleting` with their
    /// charge saved; flares it asked to hide are flagged.
    pub(super) fn flare_in_tx(tx: &Transaction<'_>, plan: &Plan) -> Result<()> {
        for id in &plan.live {
            tx.execute(
                "UPDATE flare_items SET state = ?2 WHERE attachment_id = ?1 AND state = ?3",
                params![&id[..], ITEM_LIVE, ITEM_PENDING],
            )?;
        }
        for key in &plan.early_delete {
            tx.execute("DELETE FROM meta WHERE key = ?1", [key])?;
        }
        for hex in &plan.delete {
            if let Ok(id) = id_of(hex) {
                mark_deleting(tx, &id)?;
            }
        }
        for hex in &plan.hide {
            if let Ok(id) = id_of(hex) {
                tx.execute(
                    "UPDATE flare_items SET off_hidden = 1 WHERE attachment_id = ?1",
                    [&id[..]],
                )?;
            }
        }
        for hex in &plan.shown {
            if let Ok(id) = id_of(hex) {
                tx.execute(
                    "UPDATE flare_items SET off_hidden = 0 WHERE attachment_id = ?1 AND own = 0",
                    [&id[..]],
                )?;
            }
        }
        Ok(())
    }

    /// After the commit: the cleanup of everything marked `deleting`, and the lists the host needs.
    pub(super) fn flare_after_commit(&mut self, plan: &Plan, data: &mut Value) -> Result<()> {
        self.point("committed")?;
        let mut gone = plan.gone.clone();
        for hex in &plan.delete {
            if let Ok(id) = id_of(hex) {
                match self.flare_cleanup(&id) {
                    Ok(_) => {}
                    Err(e) if !recoverable(&e) => return Err(e),
                    Err(_) => {}
                }
            }
            gone.push(hex.clone());
        }
        gone.extend(plan.hide.iter().cloned());
        if let Value::Object(map) = data {
            map.remove("flare_delete");
            map.remove("flare_hide");
            map.remove("flare_purge");
            if !gone.is_empty() {
                gone.sort();
                gone.dedup();
                map.insert("flare_gone".into(), json!(gone));
            }
            if !plan.new.is_empty() {
                map.insert("flare_new".into(), json!(plan.new));
            }
            if let Some(shown) = map.get("flare_shown").cloned() {
                map.insert("flare_shown".into(), shown);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------ start-up

    /// The pre-recovery pass (4.4): before `Store::recover`, every interrupted flare attachment is made
    /// `deleting` in its own row and the store's row is set to `Deleting`, so recovery never meets a
    /// `Publishing` row that belongs to Flare. It moves, renames and unlinks nothing, never calls
    /// `Store::delete`, never drops an attachment row and never touches an early row.
    pub(super) fn flare_prerecovery(&mut self) -> Result<()> {
        // (c) An own preparation that never became live has no row yet: make one, `deleting`.
        let own: Vec<(Vec<u8>, Vec<u8>, i64)> = {
            let mut q = self.store.conn.prepare(
                "SELECT attachment_id, manifest, charged_bytes FROM attachments
                 WHERE chat_id = ?1 AND attachment_id NOT IN
                   (SELECT attachment_id FROM flare_items WHERE state = ?2)",
            )?;
            q.query_map(params![OWN_CHAT.as_bytes(), ITEM_LIVE], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<std::result::Result<_, _>>()?
        };
        for (id, manifest, charged) in own {
            self.store.conn.execute(
                "INSERT INTO flare_items(attachment_id, chat_id, manifest_hash, state, own, expires_ms, charge, cleanup_bytes, owned)
                 VALUES (?1, ?2, ?3, ?4, 1, 0, ?5, ?5, 1)
                 ON CONFLICT(attachment_id) DO UPDATE SET state = ?4,
                   cleanup_bytes = CASE WHEN cleanup_bytes > 0 THEN cleanup_bytes ELSE ?5 END",
                params![id, OWN_CHAT.as_bytes(), hash_of(&manifest), ITEM_DELETING, charged],
            )?;
        }
        // (a) `deleting`, (b) `pending`, (d) every flare-owned attachment in `Publishing`.
        let ids: Vec<Vec<u8>> = {
            let mut q = self.store.conn.prepare(
                "SELECT attachment_id FROM flare_items WHERE state IN (?1, ?2)
                 UNION SELECT f.attachment_id FROM flare_items f JOIN attachments a
                       ON a.attachment_id = f.attachment_id WHERE a.state = ?3",
            )?;
            q.query_map(
                params![ITEM_DELETING, ITEM_PENDING, crate::attachments::PUBLISHING],
                |r| r.get(0),
            )?
            .collect::<std::result::Result<_, _>>()?
        };
        for raw in ids {
            let Ok(id) = <[u8; 16]>::try_from(raw.as_slice()) else {
                continue;
            };
            let Some(row) = self.item_row(&id)? else {
                continue;
            };
            // A database that cannot be read stops `Store::recover` too, as today.
            match self.attachment_owner(&id)? {
                None => {
                    // The store finished (item B): both files are gone. A `pending` row has no file.
                    self.drop_item(&id)?;
                }
                Some(o) if Self::owns(&row, &o) => {
                    self.store.conn.execute(
                        "UPDATE flare_items SET state = ?2,
                           cleanup_bytes = CASE WHEN cleanup_bytes > 0 THEN cleanup_bytes ELSE ?3 END
                         WHERE attachment_id = ?1",
                        params![&id[..], ITEM_DELETING, o.charged],
                    )?;
                    self.point("prerecovery_marked")?;
                    self.store.conn.execute(
                        "UPDATE attachments SET state = ?2 WHERE attachment_id = ?1",
                        params![&id[..], crate::attachments::DELETING],
                    )?;
                }
                // Another owner's: touch nothing.
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// The sweep (4.4), at open and then periodically: finishes every `deleting` row, rolls back a
    /// `pending` one, deletes what has reached its expiry or is not listed live by the engine, and
    /// deletes an own copy that never became live. Returns the IDs the host must forget.
    pub(super) fn flare_sweep(
        &mut self,
        now: u64,
        engine_live: Option<&BTreeSet<String>>,
    ) -> Vec<String> {
        let mut gone = Vec::new();
        let rows: Vec<(Vec<u8>, i64, i64, i64)> = (|| -> Result<_> {
            let mut q = self
                .store
                .conn
                .prepare("SELECT attachment_id, state, expires_ms, own FROM flare_items")?;
            Ok(
                q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                    .collect::<std::result::Result<Vec<_>, _>>()?,
            )
        })()
        .unwrap_or_default();
        for (raw, state, expires, own) in rows {
            let Ok(id) = <[u8; 16]>::try_from(raw.as_slice()) else {
                continue;
            };
            let hex = bytes::hex(&id);
            let unlisted = own == 0
                && state == ITEM_LIVE
                && engine_live.is_some_and(|live| !live.contains(&hex));
            let due = state != ITEM_LIVE || expires as u64 <= now || unlisted;
            if !due {
                continue;
            }
            if state == ITEM_LIVE {
                gone.push(hex.clone());
            }
            if self.flare_cleanup(&id).is_err() {
                // A lookup or database error keeps the row; the next sweep tries again.
            }
        }
        // An own copy with no live row is an abandoned creation.
        let strays: Vec<Vec<u8>> = (|| -> Result<_> {
            let mut q = self.store.conn.prepare(
                "SELECT attachment_id FROM attachments WHERE chat_id = ?1 AND attachment_id NOT IN
                   (SELECT attachment_id FROM flare_items WHERE state = ?2)",
            )?;
            Ok(
                q.query_map(params![OWN_CHAT.as_bytes(), ITEM_LIVE], |r| r.get(0))?
                    .collect::<std::result::Result<Vec<_>, _>>()?,
            )
        })()
        .unwrap_or_default();
        for raw in strays {
            if let Ok(id) = <[u8; 16]>::try_from(raw.as_slice()) {
                let _ = self.flare_cleanup_for(&id);
            }
        }
        gone
    }

    /// At open: the sweep with the engine's list of live flares, then the engine's records are
    /// reconciled with what the vault holds. Nothing here may stop the vault opening.
    pub(super) fn flare_open_sweep(&mut self, now: u64) {
        let state = self.state().ok().flatten();
        let live = state.as_ref().map(|s| s.flare_live());
        self.flare_sweep(now, live.as_ref());
        // With no flare anywhere there is nothing to reconcile, and the engine's clock is left alone.
        let rows: i64 = self
            .store
            .conn
            .query_row("SELECT COUNT(*) FROM flare_items", [], |r| r.get(0))
            .unwrap_or(0);
        if state.is_some() && (rows > 0 || live.as_ref().is_some_and(|l| !l.is_empty())) {
            let _ = self.flare_reconcile(now);
        }
    }

    fn flare_reconcile(&mut self, now: u64) -> Result<()> {
        let list = |own: i64| -> Result<Vec<String>> {
            let mut q = self
                .store
                .conn
                .prepare("SELECT attachment_id FROM flare_items WHERE state = ?1 AND own = ?2")?;
            Ok(
                q.query_map(params![ITEM_LIVE, own], |r| r.get::<_, Vec<u8>>(0))?
                    .collect::<std::result::Result<Vec<_>, _>>()?
                    .iter()
                    .map(|b| bytes::hex(b))
                    .collect(),
            )
        };
        let (live, own) = (list(0)?, list(1)?);
        self.step("flare_reconcile", &json!({"live":live,"own":own}), now)?;
        Ok(())
    }

    // ------------------------------------------------------------------ the host's operations

    /// Whether the host may be shown or served this flare now.
    pub(super) fn flare_servable(&self, id: &[u8; 16], now: u64) -> Result<Option<ItemRow>> {
        let Some(row) = self.item_row(id)? else {
            return Ok(None);
        };
        if row.state != ITEM_LIVE || row.hidden || row.off_hidden || row.expires as u64 <= now {
            anyhow::bail!("this flare is not available");
        }
        Ok(Some(row))
    }

    /// `flare_media`: the plain bytes of a held flare, refused for a deleted, hidden or expired one.
    pub(super) fn flare_media(&mut self, id: &[u8; 16], now: u64) -> Result<Value> {
        let row = self
            .flare_servable(id, now)?
            .ok_or_else(|| anyhow!("this flare is not available"))?;
        let (plain, m) = self.open_attachment(id)?;
        Ok(
            json!({"bytes":bytes::encode(&plain),"mime":m.mime,"kind":m.kind,"own":row.own,
            "contact":String::from_utf8_lossy(&row.chat),"posted":row.posted,"expires":row.expires}),
        )
    }

    /// Whether an attachment is Flare's, for the gate on `attachment_get`.
    pub(super) fn is_flare(&self, id: &[u8; 16]) -> Result<bool> {
        if self.item_row(id)?.is_some() {
            return Ok(true);
        }
        Ok(self
            .store
            .conn
            .query_row(
                "SELECT chat_id FROM attachments WHERE attachment_id = ?1",
                [&id[..]],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()?
            .is_some_and(|c| c == OWN_CHAT.as_bytes()))
    }

    /// The flares for the view: what is held, received and own, with the state the screen needs.
    pub(super) fn add_flares(&self, view: &mut Value, now: u64) {
        let mut items = Vec::new();
        if let Ok(mut q) = self.store.conn.prepare(
            "SELECT f.attachment_id, f.chat_id, f.own, f.posted_ms, f.expires_ms, f.hidden, f.off_hidden,
                    a.state, a.manifest FROM flare_items f LEFT JOIN attachments a ON a.attachment_id = f.attachment_id
             WHERE f.state = ?1 ORDER BY f.posted_ms DESC",
        ) && let Ok(rows) = q.query_map([ITEM_LIVE], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, Option<Vec<u8>>>(8)?,
            ))
        }) {
            for (id, chat, own, posted, expires, hidden, off, a_state, manifest) in rows.flatten() {
                if expires as u64 <= now {
                    continue;
                }
                let yam = manifest.and_then(|m| Yam1::decode(&m).ok());
                items.push(json!({"id":bytes::hex(&id),"contact":String::from_utf8_lossy(&chat),
                    "own":own != 0,"posted":posted,"expires":expires,
                    "hidden":hidden != 0 || off != 0,"ready":a_state == Some(PUBLISHED),
                    "kind":yam.as_ref().map_or(0, |y| y.kind),"mime":yam.map(|y| y.mime).unwrap_or_default()}));
            }
        }
        if let Some(o) = view.as_object_mut() {
            let flares = o.entry("flares").or_insert_with(|| json!({}));
            flares["items"] = json!(items);
        }
    }

    /// Ops of the friends work item that need the vault as well as the engine. `None` for any other op.
    pub(super) fn flare_dispatch(
        &mut self,
        op: &str,
        args: &Value,
        now: u64,
    ) -> Option<Result<(Value, Value)>> {
        Some(match op {
            "flare_post" => self.flare_post(args, now),
            "flare_pump" => self.flare_pump(args, now),
            "flare_policy" => self.flare_policy_op(args, now),
            "flare_hide" => self.flare_discard_op(args, false, now),
            "flare_delete" => self.flare_discard_op(args, true, now),
            "flare_cancel" => self.step("flare_cancel", args, now),
            _ => return None,
        })
    }

    /// Posts a flare to all friends, or to exactly those `to` lists: checks, one prepared own copy,
    /// then the job and the `live` row in one transaction. An own copy whose creation fails or is cut
    /// short is rolled back.
    fn flare_post(&mut self, args: &Value, now: u64) -> Result<(Value, Value)> {
        // Who it goes to is checked before the media is touched, and again when the job is made.
        let to = args.get("to").cloned().unwrap_or(Value::Null);
        self.step("flare_post_check", &json!({"to":to}), now)?;
        let prepared = self.prepare_flare(args, now)?;
        let hex = prepared["flare"].as_str().unwrap_or_default().to_owned();
        let id = id_of(&hex)?;
        self.point("own_prepared")?;
        let manifest = prepared["manifest"].as_str().unwrap_or_default().to_owned();
        let hash = hash_of(&bytes::decode(&manifest, 4_096 + 512)?);
        let encrypted = prepared["encrypted"].as_i64().unwrap_or(0);
        let result = self.step_with(
            "flare_job_new",
            &json!({"flare":hex,"manifest":manifest,"to":to}),
            now,
            &mut |tx, data| {
                let posted = data["posted"].as_i64().unwrap_or(now as i64);
                let expires = data["expires"].as_i64().unwrap_or(0);
                tx.execute(
                    "INSERT OR REPLACE INTO flare_items(attachment_id, chat_id, manifest_hash, state, own,
                        posted_ms, expires_ms, charge, owned) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7, 1)",
                    params![&id[..], OWN_CHAT.as_bytes(), hash, ITEM_LIVE, posted, expires, encrypted],
                )?;
                Ok(())
            },
        );
        match result {
            Ok((mut data, view)) => {
                data["flare"] = json!(hex);
                Ok((data, view))
            }
            Err(e) => {
                // Abandoned creation: nothing else can read the own copy yet.
                if recoverable(&e) {
                    let _ = self.flare_cleanup_for(&id);
                }
                Err(e)
            }
        }
    }

    /// Encrypts a flare once and keeps it as the poster's own copy, in the chat `flare.own`.
    fn prepare_flare(&mut self, args: &Value, now: u64) -> Result<Value> {
        let kind = args.get("kind").and_then(Value::as_u64).unwrap_or(0);
        let mime = args.get("mime").and_then(Value::as_str).unwrap_or("");
        let data = args.get("data").and_then(Value::as_str).unwrap_or("");
        let plain = bytes::decode(data, attachment::FLARE_CLIP_MAX as usize)
            .map_err(|_| anyhow!("that flare is too big to send to friends"))?;
        let limit = match (kind, mime) {
            (1, attachment::FLARE_MIME_WEBP | attachment::FLARE_MIME_JPEG) => {
                attachment::FLARE_PHOTO_MAX
            }
            (3, attachment::FLARE_MIME_MP4) => attachment::FLARE_CLIP_MAX,
            _ => return Err(anyhow!("that is not a flare photo or clip")),
        };
        ensure!(
            !plain.is_empty() && plain.len() as u64 <= limit,
            "that flare is too big to send to friends"
        );
        let encrypted = attachment::encrypted_size(plain.len()) as u64;
        ensure!(
            self.flare_room(OWN_CHAT.as_bytes(), encrypted, false)?,
            "wait for flares to expire: your flares are using their share of the space"
        );
        let own = json!({"contact":OWN_CHAT,"kind":kind,"mime":mime,"data":data,"name":""});
        let prepared = match self.prepare_attachment_with(&own, now, true) {
            Ok(p) => p,
            Err(e) => {
                if let Some(kept) = e.downcast_ref::<Kept>() {
                    // The row and both files were left in place: the tracked cleanup removes them.
                    let id = kept.0;
                    let _ = self.flare_cleanup_for(&id);
                }
                return Err(e);
            }
        };
        let manifest = prepared["manifest"].as_str().unwrap_or_default().to_owned();
        let yam = Yam1::decode(&bytes::decode(&manifest, 4_096 + 512)?)
            .map_err(|e| anyhow!("invalid flare manifest: {e:?}"))?;
        let id = yam.id;
        if let Err(e) = check_flare_manifest(&yam) {
            let _ = self.flare_cleanup_for(&id);
            return Err(anyhow!("not a flare manifest: {e:?}"));
        }
        Ok(json!({"flare":bytes::hex(&id),"manifest":manifest,"encrypted":encrypted}))
    }

    /// The manifest and the pieces of an own copy, cut as `prepare_attachment` cut them.
    fn own_pieces(&self, id: &[u8; 16]) -> Result<(Vec<u8>, Vec<String>)> {
        let manifest = self
            .store
            .manifest(id)
            .ok_or_else(|| anyhow!("the flare's own copy is gone"))?;
        let encrypted = self
            .store
            .read_published(id)
            .ok_or_else(|| anyhow!("the flare's own copy is gone"))?;
        let mut pieces = Vec::new();
        let mut offset = 0u32;
        for chunk in encrypted.chunks(PIECE_MAX_BYTES) {
            let piece = Piece {
                id: *id,
                offset,
                total: encrypted.len() as u32,
                bytes: chunk.to_vec(),
            };
            offset += chunk.len() as u32;
            pieces.push(bytes::encode(&piece.encode()));
        }
        Ok((manifest, pieces))
    }

    /// Flare's own upkeep, called from the host's pump: the sweep (expiry, interrupted deletions),
    /// the engine's turn of the scheduler and the next friends' rows. Never fails the pump.
    fn flare_pump(&mut self, args: &Value, now: u64) -> Result<(Value, Value)> {
        let internet = args
            .get("internet")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let live = self.state()?.map(|s| s.flare_live());
        let mut gone = self.flare_sweep(now, live.as_ref());
        let (tick, mut view) = self.step("flare_tick", &json!({"internet":internet}), now)?;
        let mut data = json!({});
        let mut sent = 0usize;
        let take = |d: &Value, gone: &mut Vec<String>| {
            for g in d["flare_gone"].as_array().into_iter().flatten() {
                if let Some(g) = g.as_str() {
                    gone.push(g.to_owned());
                }
            }
        };
        take(&tick, &mut gone);
        for next in tick["next"].as_array().cloned().unwrap_or_default() {
            let (flare, contact) = (
                next["flare"].as_str().unwrap_or_default().to_owned(),
                next["contact"].as_str().unwrap_or_default().to_owned(),
            );
            let Ok(id) = id_of(&flare) else { continue };
            let args = match self.own_pieces(&id) {
                Ok((manifest, pieces)) => json!({"flare":flare,"contact":contact,
                    "manifest":bytes::encode(&manifest),"pieces":pieces}),
                // A read of the file that fails after the file has gone skips that friend.
                Err(e) => json!({"flare":flare,"contact":contact,"fail":e.to_string()}),
            };
            match self.step("flare_send", &args, now) {
                Ok((d, v)) => {
                    view = v;
                    take(&d, &mut gone);
                    if d["result"] == "queued" {
                        sent += 1;
                    }
                }
                Err(e) if !recoverable(&e) => return Err(e),
                Err(_) => {}
            }
        }
        // Engine deletions of this call (expired records) arrive in the step results.
        gone.sort();
        gone.dedup();
        data["sent"] = json!(sent);
        if !gone.is_empty() {
            data["flare_gone"] = json!(gone);
        }
        Ok((data, view))
    }

    /// A change of the Flare switches (4.5): the engine applies the flags and the value; the vault
    /// does the same to the own copies and flags the held flares the engine says to hide or show.
    fn flare_policy_op(&mut self, args: &Value, now: u64) -> Result<(Value, Value)> {
        let flag = |name: &str| args.get(name).and_then(Value::as_bool).unwrap_or(false);
        let (delete, hide, show) = (flag("delete_held"), flag("hide_held"), flag("show_again"));
        let allowed = flag("allowed");
        let incomplete: Vec<String> = {
            let mut q = self.store.conn.prepare(
                "SELECT f.attachment_id FROM flare_items f LEFT JOIN attachments a ON a.attachment_id = f.attachment_id
                 WHERE f.own = 0 AND f.state IN (?1, ?2) AND (a.state IS NULL OR a.state != ?3)",
            )?;
            q.query_map(params![ITEM_PENDING, ITEM_LIVE, PUBLISHED], |r| {
                r.get::<_, Vec<u8>>(0)
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?
            .iter()
            .map(|b| bytes::hex(b))
            .collect()
        };
        let mut args = args.clone();
        args["incomplete"] = json!(incomplete);
        let mut own_deleted: Vec<[u8; 16]> = Vec::new();
        let mut own_shown: Vec<String> = Vec::new();
        let (mut data, view) = self.step_with("flare_policy", &args, now, &mut |tx, _| {
            if delete {
                let mut q = tx.prepare(
                    "SELECT attachment_id FROM flare_items WHERE own = 1 AND state IN (?1, ?2)",
                )?;
                let ids: Vec<Vec<u8>> = q
                    .query_map(params![ITEM_PENDING, ITEM_LIVE], |r| r.get(0))?
                    .collect::<std::result::Result<_, _>>()?;
                drop(q);
                for raw in ids {
                    if let Ok(id) = <[u8; 16]>::try_from(raw.as_slice()) {
                        mark_deleting(tx, &id)?;
                        own_deleted.push(id);
                    }
                }
            } else if hide {
                tx.execute(
                    "UPDATE flare_items SET off_hidden = 1 WHERE own = 1 AND state = ?1",
                    [ITEM_LIVE],
                )?;
            }
            if allowed && show {
                let mut q = tx.prepare(
                    "SELECT attachment_id FROM flare_items WHERE own = 1 AND state = ?1 AND off_hidden = 1
                     AND hidden = 0 AND expires_ms > ?2",
                )?;
                let ids: Vec<Vec<u8>> = q
                    .query_map(params![ITEM_LIVE, now as i64], |r| r.get(0))?
                    .collect::<std::result::Result<_, _>>()?;
                drop(q);
                for raw in ids {
                    tx.execute(
                        "UPDATE flare_items SET off_hidden = 0 WHERE attachment_id = ?1",
                        [&raw],
                    )?;
                    own_shown.push(bytes::hex(&raw));
                }
            }
            Ok(())
        })?;
        let mut gone: Vec<String> = Vec::new();
        for id in own_deleted {
            let _ = self.flare_cleanup(&id);
            gone.push(bytes::hex(&id));
        }
        if hide && !delete {
            let mut q = self.store.conn.prepare(
                "SELECT attachment_id FROM flare_items WHERE own = 1 AND state = ?1 AND off_hidden = 1",
            )?;
            for raw in q
                .query_map([ITEM_LIVE], |r| r.get::<_, Vec<u8>>(0))?
                .flatten()
            {
                gone.push(bytes::hex(&raw));
            }
        }
        if let Value::Object(map) = &mut data {
            let mut all: Vec<String> = map
                .get("flare_gone")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            all.extend(gone);
            all.sort();
            all.dedup();
            if !all.is_empty() {
                map.insert("flare_gone".into(), json!(all));
            }
            let mut shown: Vec<String> = map
                .get("flare_shown")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            shown.extend(own_shown);
            if !shown.is_empty() {
                map.insert("flare_shown".into(), json!(shown));
            }
        }
        Ok((data, view))
    }

    /// The person deletes or hides one flare. For an own flare the job is cancelled first, in the
    /// same step (the engine does it), so no waiting friend reads a removed file.
    fn flare_discard_op(&mut self, args: &Value, delete: bool, now: u64) -> Result<(Value, Value)> {
        let hex = args
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let id = id_of(&hex)?;
        let mut call = args.clone();
        call["delete"] = json!(delete);
        let (mut data, view) = self.step_with("flare_discard", &call, now, &mut |tx, _| {
            if delete {
                mark_deleting(tx, &id)?;
            } else {
                tx.execute(
                    "UPDATE flare_items SET hidden = 1 WHERE attachment_id = ?1",
                    [&id[..]],
                )?;
            }
            Ok(())
        })?;
        if delete {
            let _ = self.flare_cleanup(&id);
        }
        data["flare_gone"] = json!([hex]);
        Ok((data, view))
    }
}

/// Marks a flare `deleting` and saves the amount owed, in the caller's transaction.
fn mark_deleting(tx: &Transaction<'_>, id: &[u8; 16]) -> Result<()> {
    tx.execute(
        "UPDATE flare_items SET state = ?2,
           cleanup_bytes = CASE WHEN cleanup_bytes > 0 THEN cleanup_bytes ELSE charge END
         WHERE attachment_id = ?1 AND state != ?2",
        params![&id[..], ITEM_DELETING],
    )?;
    Ok(())
}

/// `prepare_attachment` left the row and both files after a failure (for `prepare_flare`).
#[derive(Debug)]
pub(super) struct Kept(pub [u8; 16]);
impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the flare could not be stored")
    }
}
impl std::error::Error for Kept {}
