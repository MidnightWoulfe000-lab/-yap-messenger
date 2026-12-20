//! The incoming-attachment store (local-storage-v1 section 7a, attachments-v1 section 4): the staged
//! file lifecycle (Receiving, Checking, Publishing, Published, Resetting, Deleting), range
//! acknowledgement, reset after a failed check, and the quota with one charge per attachment.
//! Ported from `experiments/attachment-store`, whose crash-step tests are ported with it.
//!
//! The files hold STREAM ciphertext only; the key lives in the manifest row of the encrypted database.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use rand::{TryRngCore, rngs::OsRng};
use yap_sqlcipher::rusqlite::{Connection, OptionalExtension, params};

use yap_sqlcipher::{ENDPOINT_SQL, open};

pub const RECEIVING: i64 = 1;
pub const CHECKING: i64 = 2;
pub const PUBLISHED: i64 = 3;
pub const DELETING: i64 = 4;
pub const RESETTING: i64 = 5;
pub const PUBLISHING: i64 = 6;

pub const MAX_RANGES: usize = 256;
pub const MAX_PER_CHAT: i64 = 8;
pub const MAX_PER_PHONE: i64 = 64;
pub const SMALL_MAX_ENCRYPTED: u64 = 262_144;

#[derive(Debug, PartialEq, Eq)]
pub enum Err {
    /// An injected power loss: state is left as it was at that step.
    Crashed(Step),
    TooBig,
    NoSpace,
    TooManyInChat,
    TooManyOnPhone,
    BadManifest,
    Duplicate,
    NoSuchAttachment,
    WrongState(i64),
    /// A range outside the file, or one that overlaps received bytes with different content.
    DroppedRange,
    /// A 257th separate range: dropped, to be sent again later.
    TooManyRanges,
    Db(String),
    Io(String),
}
impl From<yap_sqlcipher::rusqlite::Error> for Err {
    fn from(e: yap_sqlcipher::rusqlite::Error) -> Err {
        Err::Db(e.to_string())
    }
}
impl From<std::io::Error> for Err {
    fn from(e: std::io::Error) -> Err {
        Err::Io(e.to_string())
    }
}
type R<T> = Result<T, Err>;
/// A Deleting row: `(id, staging name, final name or empty)`.
type DeletingRow = ([u8; 16], Vec<u8>, Vec<u8>);
/// `(id, chat, state, bytes received)`.
pub type Listed = ([u8; 16], Vec<u8>, i64, u64);

/// Where an injected crash happens. Each is "after this step has happened".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    // writing a range
    AfterBytesWritten,
    AfterBytesSynced,
    // resetting
    ResetRowCommitted,
    ResetFileEmptied,
    // publishing
    PublishRowCommitted,
    PublishRenamed,
    // deleting
    DeleteMarkCommitted,
    DeleteFileRemoved,
    // checking
    CheckingCommitted,
}

pub struct Store {
    pub conn: Connection,
    pub dir: PathBuf,
    /// The attachments space limit in bytes.
    pub limit: u64,
    /// Where the bounded `retry_deleting` last stopped (in memory only; reopen starts again).
    cleanup_cursor: Option<[u8; 16]>,
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn chat_key(chat: &[u8]) -> String {
    format!("space.chat.{}", hex(chat))
}

impl Store {
    /// A store over a database that is already open, keeping its files in `dir/files`.
    pub fn attach(conn: Connection, dir: &Path, limit: u64) -> R<Store> {
        fs::create_dir_all(dir.join("files"))?;
        Ok(Store {
            conn,
            dir: dir.to_path_buf(),
            limit,
            cleanup_cursor: None,
        })
    }

    /// A new empty database and folder (tests).
    pub fn create(dir: &Path, key: &[u8; 32], limit: u64) -> Store {
        let _ = fs::remove_dir_all(dir);
        fs::create_dir_all(dir.join("files")).unwrap();
        let conn = open(&dir.join("db.sqlite"), key, ENDPOINT_SQL).unwrap();
        Store {
            conn,
            dir: dir.to_path_buf(),
            limit,
            cleanup_cursor: None,
        }
    }

    /// A restart: the connection and everything in memory are dropped and rebuilt from disk.
    pub fn restart(self, key: &[u8; 32]) -> Store {
        let (dir, limit) = (self.dir.clone(), self.limit);
        drop(self.conn);
        let conn = open(&dir.join("db.sqlite"), key, ENDPOINT_SQL).unwrap();
        Store {
            conn,
            dir,
            limit,
            cleanup_cursor: None,
        }
    }

    fn path(&self, name: &[u8]) -> PathBuf {
        self.dir.join("files").join(hex(name))
    }

    fn new_name(&mut self) -> [u8; 16] {
        let mut name = [0u8; 16];
        OsRng
            .try_fill_bytes(&mut name)
            .expect("the system random source is available");
        name
    }

    // ------------------------------------------------------------- accounting

    /// Sum of `charged_bytes` over every row that is not gone (section 7a: recounted from all rows).
    pub fn charged_total(&self) -> u64 {
        self.conn
            .query_row(
                "SELECT COALESCE(SUM(charged_bytes),0) FROM attachments",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap() as u64
    }

    /// The running counter kept in `meta` (`space.chat.<hex>`), which a restart must be able to recompute.
    pub fn counter(&self, chat: &[u8]) -> Option<i64> {
        self.conn
            .query_row(
                "SELECT ival FROM meta WHERE key=?1",
                [chat_key(chat)],
                |r| r.get(0),
            )
            .optional()
            .unwrap()
    }

    fn set_counter(conn: &Connection, chat: &[u8], v: i64) -> R<()> {
        conn.execute(
            "INSERT INTO meta(key, ival) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET ival=excluded.ival",
            params![chat_key(chat), v],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------- admission

    /// Admit a manifest: checks with integer arithmetic, quota and counts first; nothing is written
    /// or reserved on any refusal. Then, in one transaction, the row (Receiving) and the charge.
    /// The empty staging file is created after the commit (a crash between leaves a Receiving row
    /// with no file, which start-up recreates).
    // One argument per stored column of the new row; a struct would only move the list.
    #[allow(clippy::too_many_arguments)]
    pub fn admit(
        &mut self,
        id: &[u8; 16],
        chat: &[u8],
        kind: i64,
        plaintext: u64,
        encrypted: u64,
        segments: u64,
        manifest: &[u8],
        now: i64,
    ) -> R<()> {
        let count = plaintext.div_ceil(65_536).max(1);
        if segments != count
            || encrypted != plaintext.checked_add(16 * count).ok_or(Err::BadManifest)?
        {
            return Err(Err::BadManifest);
        }
        if encrypted > SMALL_MAX_ENCRYPTED {
            return Err(Err::TooBig);
        }
        if self
            .conn
            .query_row(
                "SELECT 1 FROM attachments WHERE attachment_id=?1",
                [&id[..]],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            return Err(Err::Duplicate);
        }
        // Incomplete = not Published. At most 8 per chat and 64 per phone.
        let inc_chat: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM attachments WHERE chat_id=?1 AND state<>?2",
            params![chat, PUBLISHED],
            |r| r.get(0),
        )?;
        if inc_chat >= MAX_PER_CHAT {
            return Err(Err::TooManyInChat);
        }
        let inc_all: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM attachments WHERE state<>?1",
            [PUBLISHED],
            |r| r.get(0),
        )?;
        if inc_all >= MAX_PER_PHONE {
            return Err(Err::TooManyOnPhone);
        }
        if self.charged_total() + encrypted > self.limit {
            return Err(Err::NoSpace);
        }
        let name = self.new_name();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO attachments(attachment_id, chat_id, state, kind, plaintext_size, encrypted_size, segment_count, manifest, manifest_ver, charged_bytes, file_name, final_name, ranges, failure_count, created_ms, accepted_ms)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1,?9,?10,NULL,?11,0,?12,?12)",
            params![&id[..], chat, RECEIVING, kind, plaintext as i64, encrypted as i64, segments as i64, manifest, encrypted as i64, &name[..], Vec::<u8>::new(), now],
        )?;
        let prev: i64 = tx.query_row(
            "SELECT COALESCE((SELECT ival FROM meta WHERE key=?1),0)",
            [chat_key(chat)],
            |r| r.get(0),
        )?;
        Store::set_counter(&tx, chat, prev + encrypted as i64)?;
        tx.commit()?;
        File::create(self.path(&name))?.sync_all()?;
        Ok(())
    }

    // ------------------------------------------------------------- ranges

    // A plain tuple of the stored columns, used in one place.
    #[allow(clippy::type_complexity)]
    fn row(&self, id: &[u8; 16]) -> R<(i64, Vec<u8>, Vec<u8>, Vec<u8>, i64, i64)> {
        // (state, file_name, final_name or empty, ranges, encrypted_size, failure_count)
        self.conn
            .query_row(
                "SELECT state, file_name, COALESCE(final_name, x''), ranges, encrypted_size, failure_count FROM attachments WHERE attachment_id=?1",
                [&id[..]],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?
            .ok_or(Err::NoSuchAttachment)
    }

    pub fn ranges(&self, id: &[u8; 16]) -> R<Vec<(u64, u64)>> {
        Ok(decode_ranges(&self.row(id)?.3))
    }

    /// Write a piece or chunk into the staging file: write, sync, and only then commit the range.
    /// Returns the ACK (the committed ranges) only after the commit. `crash` injects a power loss.
    pub fn write_range(
        &mut self,
        id: &[u8; 16],
        start: u64,
        bytes: &[u8],
        crash: Option<Step>,
    ) -> R<Vec<(u64, u64)>> {
        let (state, file, _, ranges_b, enc, _) = self.row(id)?;
        if state != RECEIVING {
            return Err(Err::WrongState(state));
        }
        let end = start
            .checked_add(bytes.len() as u64)
            .ok_or(Err::DroppedRange)?;
        if bytes.is_empty() || end > enc as u64 {
            return Err(Err::DroppedRange);
        }
        let mut ranges = decode_ranges(&ranges_b);
        let path = self.path(&file);
        // Overlap with bytes already received must match exactly.
        let mut f = OpenOptions::new().read(true).write(true).open(&path)?;
        for &(s, e) in &ranges {
            let (os, oe) = (s.max(start), e.min(end));
            if os < oe {
                let mut have = vec![0u8; (oe - os) as usize];
                f.seek(SeekFrom::Start(os))?;
                f.read_exact(&mut have)?;
                if have != bytes[(os - start) as usize..(oe - start) as usize] {
                    return Err(Err::DroppedRange);
                }
            }
        }
        let merged = merge(&ranges, (start, end));
        if merged.len() > MAX_RANGES {
            return Err(Err::TooManyRanges);
        }
        f.seek(SeekFrom::Start(start))?;
        f.write_all(bytes)?;
        if crash == Some(Step::AfterBytesWritten) {
            return Err(Err::Crashed(Step::AfterBytesWritten));
        }
        f.sync_all()?;
        if crash == Some(Step::AfterBytesSynced) {
            return Err(Err::Crashed(Step::AfterBytesSynced));
        }
        ranges = merged;
        self.conn.execute(
            "UPDATE attachments SET ranges=?2 WHERE attachment_id=?1",
            params![&id[..], encode_ranges(&ranges)],
        )?;
        Ok(ranges)
    }

    pub fn complete(&self, id: &[u8; 16]) -> R<bool> {
        let (_, _, _, rb, enc, _) = self.row(id)?;
        Ok(decode_ranges(&rb) == vec![(0, enc as u64)])
    }

    // ------------------------------------------------------------- checking, reset, publication

    /// All bytes present: commit Checking, run `check` on the whole staging file, then reset (first
    /// failure), delete (second failure) or publish (success).
    pub fn finish(
        &mut self,
        id: &[u8; 16],
        check: impl Fn(&[u8]) -> bool,
        crash: Option<Step>,
    ) -> R<i64> {
        if !self.complete(id)? {
            return Err(Err::WrongState(self.row(id)?.0));
        }
        self.conn.execute(
            "UPDATE attachments SET state=?2 WHERE attachment_id=?1 AND state=?3",
            params![&id[..], CHECKING, RECEIVING],
        )?;
        if crash == Some(Step::CheckingCommitted) {
            return Err(Err::Crashed(Step::CheckingCommitted));
        }
        let (_, file, _, _, _, failures) = self.row(id)?;
        let data = fs::read(self.path(&file))?;
        if check(&data) {
            self.publish(id, crash)?;
            Ok(PUBLISHED)
        } else if failures + 1 >= 2 {
            self.delete(id, crash)?;
            Ok(DELETING)
        } else {
            self.reset(id, crash)?;
            Ok(RESETTING)
        }
    }

    /// Resetting, in order: (1) commit Resetting with ranges cleared and the failure count raised;
    /// (2) empty the staging file and sync it; (3) commit Receiving.
    pub fn reset(&mut self, id: &[u8; 16], crash: Option<Step>) -> R<()> {
        self.conn.execute(
            "UPDATE attachments SET state=?2, ranges=x'', failure_count=failure_count+1 WHERE attachment_id=?1",
            params![&id[..], RESETTING],
        )?;
        if crash == Some(Step::ResetRowCommitted) {
            return Err(Err::Crashed(Step::ResetRowCommitted));
        }
        let file = self.row(id)?.1;
        let f = OpenOptions::new().write(true).open(self.path(&file))?;
        f.set_len(0)?;
        f.sync_all()?;
        if crash == Some(Step::ResetFileEmptied) {
            return Err(Err::Crashed(Step::ResetFileEmptied));
        }
        self.conn.execute(
            "UPDATE attachments SET state=?2 WHERE attachment_id=?1",
            params![&id[..], RECEIVING],
        )?;
        Ok(())
    }

    /// Publishing, in order: (1) commit Publishing with the final random name; (2) rename the staging
    /// file and sync the folder; (3) commit Published.
    pub fn publish(&mut self, id: &[u8; 16], crash: Option<Step>) -> R<()> {
        let fin = self.new_name();
        self.conn.execute(
            "UPDATE attachments SET state=?2, final_name=?3 WHERE attachment_id=?1",
            params![&id[..], PUBLISHING, &fin[..]],
        )?;
        if crash == Some(Step::PublishRowCommitted) {
            return Err(Err::Crashed(Step::PublishRowCommitted));
        }
        let file = self.row(id)?.1;
        rename(&self.path(&file), &self.path(&fin))?;
        sync_dir(&self.dir.join("files"));
        if crash == Some(Step::PublishRenamed) {
            return Err(Err::Crashed(Step::PublishRenamed));
        }
        self.conn.execute(
            "UPDATE attachments SET state=?2 WHERE attachment_id=?1",
            params![&id[..], PUBLISHED],
        )?;
        Ok(())
    }

    /// Deleting: commit the change first (row Deleting plus a delete mark for each of the row's
    /// filenames), then remove both files, then remove the marks and the row, releasing the one charge
    /// in the same transaction.
    ///
    /// Both names are tried, because a failed publication rename leaves the bytes under the staging
    /// name although the row already holds the final one. Only "not found" counts as removed. If any
    /// removal fails, the row stays Deleting (so its bytes stay charged) with both marks, an
    /// `Err::Io` is returned, and the next `recover` (at open) or a call to `retry_deleting` tries again.
    pub fn delete(&mut self, id: &[u8; 16], crash: Option<Step>) -> R<()> {
        let (_, file, fin, _, _, _) = self.row(id)?;
        let names = Store::names(file, fin);
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE attachments SET state=?2 WHERE attachment_id=?1",
            params![&id[..], DELETING],
        )?;
        for n in &names {
            tx.execute(
                "INSERT OR REPLACE INTO file_delete_intents(file_name, marked_ms) VALUES(?1, 0)",
                [n],
            )?;
        }
        tx.commit()?;
        if crash == Some(Step::DeleteMarkCommitted) {
            return Err(Err::Crashed(Step::DeleteMarkCommitted));
        }
        let all_gone = self.unlink_all(&names);
        if crash == Some(Step::DeleteFileRemoved) {
            return Err(Err::Crashed(Step::DeleteFileRemoved));
        }
        if !all_gone {
            return Err(Err::Io(
                "a file could not be removed; the deletion will be retried".into(),
            ));
        }
        self.finish_delete(id, &names)
    }

    /// The row's filenames: staging, and the final name once one has been recorded.
    fn names(file: Vec<u8>, fin: Vec<u8>) -> Vec<Vec<u8>> {
        if fin.is_empty() || fin == file {
            vec![file]
        } else {
            vec![file, fin]
        }
    }

    /// Removes one file. Only success or "not found" counts as removed.
    fn unlink(&self, name: &[u8]) -> bool {
        match fs::remove_file(self.path(name)) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        }
    }

    /// Tries every name (no early exit) and says whether all of them are gone.
    fn unlink_all(&self, names: &[Vec<u8>]) -> bool {
        // Collected first so that every name is tried even after one fails.
        let results: Vec<bool> = names.iter().map(|n| self.unlink(n)).collect();
        results.iter().all(|&ok| ok)
    }

    fn finish_delete(&mut self, id: &[u8; 16], victims: &[Vec<u8>]) -> R<()> {
        let chat: Vec<u8> = self.conn.query_row(
            "SELECT chat_id FROM attachments WHERE attachment_id=?1",
            [&id[..]],
            |r| r.get(0),
        )?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM attachments WHERE attachment_id=?1", [&id[..]])?;
        for v in victims {
            tx.execute("DELETE FROM file_delete_intents WHERE file_name=?1", [v])?;
        }
        let left: i64 = tx.query_row(
            "SELECT COALESCE(SUM(charged_bytes),0) FROM attachments WHERE chat_id=?1",
            [&chat],
            |r| r.get(0),
        )?;
        Store::set_counter(&tx, &chat, left)?;
        tx.commit()?;
        Ok(())
    }

    /// The most Deleting rows `retry_deleting` attempts in one call.
    pub const RETRY_BATCH: usize = 16;

    /// Tries to finish one Deleting row: both names are tried and the row, its marks and its charge
    /// go only when both are gone. Returns whether the row is finished.
    fn retry_row(&mut self, id: &[u8; 16], file: Vec<u8>, fin: Vec<u8>) -> R<bool> {
        let names = Store::names(file, fin);
        for n in &names {
            self.conn.execute(
                "INSERT OR IGNORE INTO file_delete_intents(file_name, marked_ms) VALUES(?1, 0)",
                [n],
            )?;
        }
        if self.unlink_all(&names) {
            self.finish_delete(id, &names)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn deleting_after(
        &self,
        after: Option<[u8; 16]>,
        upto: bool,
        limit: usize,
    ) -> R<Vec<DeletingRow>> {
        // `upto` false: rows with an ID after the cursor; true: rows up to and including it.
        let cmp = if upto { "<=" } else { ">" };
        let sql = format!(
            "SELECT attachment_id, file_name, COALESCE(final_name, x'') FROM attachments \
             WHERE state=?1 AND attachment_id {cmp} ?2 ORDER BY attachment_id LIMIT ?3"
        );
        let bound: Vec<u8> = after.map(|a| a.to_vec()).unwrap_or_default();
        let rows = self
            .conn
            .prepare(&sql)?
            .query_map(params![DELETING, bound, limit as i64], |r| {
                Ok((
                    r.get::<_, Vec<u8>>(0)?.try_into().unwrap(),
                    r.get(1)?,
                    r.get(2)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Bounded retry for a later periodic caller (nothing calls it yet). Attempts at most
    /// `RETRY_BATCH` Deleting rows per call, in attachment-ID order after a cursor and wrapping
    /// round; the cursor moves past failed rows too, so every row is tried within ceil(n/16) calls.
    /// A row goes (with its marks and charge) only when both its files are gone. Returns how many
    /// Deleting rows remain. Reopen recovery (`recover`) is separate and retries every row.
    pub fn retry_deleting(&mut self) -> R<usize> {
        let mut batch = self.deleting_after(self.cleanup_cursor, false, Store::RETRY_BATCH)?;
        if batch.len() < Store::RETRY_BATCH
            && let Some(c) = self.cleanup_cursor
        {
            let more = Store::RETRY_BATCH - batch.len();
            batch.extend(self.deleting_after(Some(c), true, more)?);
        }
        self.cleanup_cursor = batch.last().map(|r| r.0);
        for (id, file, fin) in batch {
            self.retry_row(&id, file, fin)?;
        }
        let left: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM attachments WHERE state=?1",
            [DELETING],
            |r| r.get(0),
        )?;
        Ok(left as usize)
    }

    /// Retries every outstanding deletion (all Deleting rows and all marks), used at open. A mark or
    /// row is cleared only when every file it names is gone; otherwise it stays and the row keeps its
    /// charge. Returns how many deletions are still outstanding.
    fn retry_all(&mut self) -> R<usize> {
        let mut outstanding = 0;
        let deleting: Vec<DeletingRow> = self
            .conn
            .prepare("SELECT attachment_id, file_name, COALESCE(final_name, x'') FROM attachments WHERE state=?1")?
            .query_map([DELETING], |r| {
                Ok((r.get::<_, Vec<u8>>(0)?.try_into().unwrap(), r.get(1)?, r.get(2)?))
            })?
            .collect::<Result<_, _>>()?;
        for (id, file, fin) in deleting {
            if !self.retry_row(&id, file, fin)? {
                outstanding += 1;
            }
        }
        // Marks no row accounts for (for example from an older build): remove the file, then the mark.
        let marks: Vec<Vec<u8>> = self
            .conn
            .prepare("SELECT file_name FROM file_delete_intents")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for m in marks {
            let tracked: bool = self
                .conn
                .query_row(
                    "SELECT 1 FROM attachments WHERE state=?2 AND (file_name=?1 OR final_name=?1)",
                    params![&m, DELETING],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if tracked {
                continue; // its row is still outstanding and was counted above
            }
            if self.unlink(&m) {
                self.conn
                    .execute("DELETE FROM file_delete_intents WHERE file_name=?1", [&m])?;
            } else {
                outstanding += 1;
            }
        }
        Ok(outstanding)
    }

    // ------------------------------------------------------------- start-up

    /// Everything §7a says to do at every start, in order. Returns the attachments that are
    /// Published with their file missing ("Attachment missing").
    pub fn recover(&mut self) -> R<Vec<[u8; 16]>> {
        // Deleting rows and marked files first. Anything that cannot be removed keeps its mark (and
        // its row, so its bytes stay charged) and is retried later; it never stops start-up.
        self.retry_all()?;

        #[allow(clippy::type_complexity)] // a local tuple of stored columns
        let rows: Vec<([u8; 16], i64, Vec<u8>, Option<Vec<u8>>)> = self
            .conn
            .prepare("SELECT attachment_id, state, file_name, final_name FROM attachments")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, Vec<u8>>(0)?.try_into().unwrap(),
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        let mut missing = vec![];
        for (id, state, file, fin) in rows {
            let staging = self.path(&file);
            match state {
                RECEIVING | CHECKING => {
                    if !staging.exists() {
                        // A missing staging file is recreated empty and its ranges reset.
                        File::create(&staging)?.sync_all()?;
                        self.conn.execute(
                            "UPDATE attachments SET ranges=x'' WHERE attachment_id=?1",
                            [&id[..]],
                        )?;
                    }
                    if state == CHECKING {
                        self.conn.execute(
                            "UPDATE attachments SET state=?2 WHERE attachment_id=?1",
                            params![&id[..], RECEIVING],
                        )?;
                    }
                }
                RESETTING => {
                    // Ranges were cleared first; empty the file again and move to Receiving.
                    let f = OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(false)
                        .open(&staging)?;
                    f.set_len(0)?; // emptied explicitly on the next line
                    f.sync_all()?;
                    self.conn.execute(
                        "UPDATE attachments SET state=?2, ranges=x'' WHERE attachment_id=?1",
                        params![&id[..], RECEIVING],
                    )?;
                }
                PUBLISHING => {
                    let fin = fin.unwrap_or_default();
                    let final_path = self.path(&fin);
                    if final_path.exists() {
                        self.conn.execute(
                            "UPDATE attachments SET state=?2 WHERE attachment_id=?1",
                            params![&id[..], PUBLISHED],
                        )?;
                    } else if staging.exists() {
                        rename(&staging, &final_path)?;
                        sync_dir(&self.dir.join("files"));
                        self.conn.execute(
                            "UPDATE attachments SET state=?2 WHERE attachment_id=?1",
                            params![&id[..], PUBLISHED],
                        )?;
                    } else {
                        File::create(&staging)?.sync_all()?;
                        self.conn.execute("UPDATE attachments SET state=?2, final_name=NULL, ranges=x'' WHERE attachment_id=?1", params![&id[..], RECEIVING])?;
                    }
                }
                PUBLISHED if !self.path(&fin.unwrap_or_default()).exists() => {
                    missing.push(id);
                }
                _ => {}
            }
        }
        // Files with no reference are deleted. Never a file named by a Receiving, Resetting,
        // Checking, Publishing or Deleting row (all rows keep their names here).
        let mut named: Vec<String> = vec![];
        // A file with a surviving delete mark is tracked, even if it cannot be removed yet.
        for m in self
            .conn
            .prepare("SELECT file_name FROM file_delete_intents")?
            .query_map([], |r| r.get::<_, Vec<u8>>(0))?
        {
            named.push(hex(&m?));
        }
        let mut st = self
            .conn
            .prepare("SELECT file_name, final_name FROM attachments")?;
        let mut q = st.query([])?;
        while let Some(r) = q.next()? {
            named.push(hex(&r.get::<_, Vec<u8>>(0)?));
            if let Some(f) = r.get::<_, Option<Vec<u8>>>(1)? {
                named.push(hex(&f));
            }
        }
        drop(q);
        drop(st);
        for e in fs::read_dir(self.dir.join("files"))? {
            let e = e?;
            let n = e.file_name().to_string_lossy().to_string();
            if !named.contains(&n) {
                // A Published row's old staging name no longer exists; anything else is an orphan.
                fs::remove_file(e.path())?;
            }
        }
        // The one charge per attachment is recounted from every row that is not gone.
        let chats: Vec<Vec<u8>> = self
            .conn
            .prepare("SELECT DISTINCT chat_id FROM attachments")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM meta WHERE key LIKE 'space.chat.%'", [])?;
        for c in chats {
            let v: i64 = tx.query_row(
                "SELECT COALESCE(SUM(charged_bytes),0) FROM attachments WHERE chat_id=?1",
                [&c],
                |r| r.get(0),
            )?;
            Store::set_counter(&tx, &c, v)?;
        }
        tx.commit()?;
        Ok(missing)
    }

    // ------------------------------------------------------------- inspection

    pub fn state(&self, id: &[u8; 16]) -> Option<i64> {
        self.row(id).ok().map(|r| r.0)
    }

    pub fn failure_count(&self, id: &[u8; 16]) -> i64 {
        self.row(id).map(|r| r.5).unwrap_or(-1)
    }

    pub fn file_names(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.dir.join("files"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        v.sort();
        v
    }

    pub fn staging_len(&self, id: &[u8; 16]) -> Option<u64> {
        let (_, file, ..) = self.row(id).ok()?;
        fs::metadata(self.path(&file)).ok().map(|m| m.len())
    }

    pub fn final_path(&self, id: &[u8; 16]) -> Option<PathBuf> {
        let (_, _, fin, ..) = self.row(id).ok()?;
        if fin.is_empty() {
            None
        } else {
            Some(self.path(&fin))
        }
    }

    /// The stored manifest bytes (the `YAM1` record, with the file key).
    pub fn manifest(&self, id: &[u8; 16]) -> Option<Vec<u8>> {
        self.conn
            .query_row(
                "SELECT manifest FROM attachments WHERE attachment_id=?1",
                [&id[..]],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// `(id, chat, state, bytes received)` for every row.
    pub fn list(&self) -> R<Vec<Listed>> {
        let mut st = self.conn.prepare(
            "SELECT attachment_id, chat_id, state, ranges, encrypted_size FROM attachments",
        )?;
        let rows = st.query_map([], |r| {
            let ranges: Vec<u8> = r.get(3)?;
            let enc: i64 = r.get(4)?;
            let state: i64 = r.get(2)?;
            let got = if state == PUBLISHED {
                enc as u64
            } else {
                decode_ranges(&ranges).iter().map(|(s, e)| e - s).sum()
            };
            Ok((
                r.get::<_, Vec<u8>>(0)?.try_into().unwrap_or([0; 16]),
                r.get(1)?,
                state,
                got,
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The published encrypted file, or `None` while it is not finished.
    pub fn read_published(&self, id: &[u8; 16]) -> Option<Vec<u8>> {
        let (state, _, fin, ..) = self.row(id).ok()?;
        if state != PUBLISHED {
            return None;
        }
        fs::read(self.path(&fin)).ok()
    }

    pub fn staging_path(&self, id: &[u8; 16]) -> Option<PathBuf> {
        Some(self.path(&self.row(id).ok()?.1))
    }
}

/// The store's one rename (in `publish` and in `recover`'s `Publishing` branch). In a shipped build it
/// is `fs::rename`. A test build can make it fail while a switch is set, so the tests can reach the
/// recovery rename (owner decision, 20 December 2026). Compiled out of every build that ships.
#[cfg(not(test))]
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::rename(from, to)
}

#[cfg(test)]
thread_local! {
    static FAIL_RENAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test only: makes the store's rename fail (or work again) on this thread.
#[cfg(test)]
pub(crate) fn fail_rename(on: bool) {
    FAIL_RENAME.with(|f| f.set(on));
}

#[cfg(test)]
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    if FAIL_RENAME.with(|f| f.get()) {
        return Err(std::io::Error::other("injected rename failure"));
    }
    fs::rename(from, to)
}

fn sync_dir(_dir: &Path) {
    // Folder sync is not available through std on Windows, so it is a no-op there. The step order is
    // still what is tested; real folder syncing is for the Android run.
}

pub fn encode_ranges(r: &[(u64, u64)]) -> Vec<u8> {
    let mut v = Vec::with_capacity(r.len() * 16);
    for (s, e) in r {
        v.extend_from_slice(&s.to_be_bytes());
        v.extend_from_slice(&e.to_be_bytes());
    }
    v
}

pub fn decode_ranges(b: &[u8]) -> Vec<(u64, u64)> {
    #[allow(clippy::chunks_exact_to_as_chunks)] // plain and works on any length
    b.chunks_exact(16)
        .map(|c| {
            (
                u64::from_be_bytes(c[..8].try_into().unwrap()),
                u64::from_be_bytes(c[8..].try_into().unwrap()),
            )
        })
        .collect()
}

/// Insert `[s, e)` and merge adjacent or overlapping ranges.
pub fn merge(r: &[(u64, u64)], new: (u64, u64)) -> Vec<(u64, u64)> {
    let mut all: Vec<(u64, u64)> = r.to_vec();
    all.push(new);
    all.sort();
    let mut out: Vec<(u64, u64)> = vec![];
    for (s, e) in all {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}
