//! Gate 2 slice 4: the re-sent group key rules of group-encryption-v1 section 3.6, as a small
//! receiver over gate 1's real endpoint schema (`group_accepted`, `group_accepted_highest`,
//! `group_keys`, `group_pending_counts`). Experiment only: not linked into the Yap app.
//!
//! Stand-ins, stated plainly: libsignal is NOT called. "Libsignal decrypts the piece and the
//! generation, distribution ID and signing key come out of the plaintext" is modelled by the
//! caller passing a `Piece` that already holds those fields, and "libsignal refuses an exact
//! duplicate" by `Piece::libsignal_dup`. Each libsignal step that would be committed is counted
//! in the test-only table `sim_session_steps`, so tests can show the chain is never rolled back.
//!
//! Boundary convention (owner-approved): a period ends at exactly start + period.

use rusqlite::{Connection, OptionalExtension, params};
use std::path::PathBuf;

pub const SEC: i64 = 1_000;
pub const HOUR: i64 = 3_600 * SEC;
pub const DIGEST_CAP: usize = 4;
/// Hand-overs acted on, per sender, per hour (section 3.6).
pub const HANDOVER_CAP: i64 = 4;

#[derive(Clone, Debug)]
pub struct Piece {
    pub sender: Vec<u8>,
    pub group: Vec<u8>,
    /// SHA-256 of the exact libsignal message (the outer layer is already removed).
    pub digest: [u8; 32],
    /// Fields read from the libsignal plaintext (only meaningful if libsignal accepts the piece).
    pub generation: i64,
    pub dist: Vec<u8>,    // 16 bytes
    pub signing: Vec<u8>, // 33 bytes
    pub creation: i64,
    /// True if libsignal would refuse this exact message again (`DuplicatedMessage`).
    pub libsignal_dup: bool,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Outcome {
    /// Newer generation installed; acknowledgement sent.
    Installed,
    /// Exact saved digest: stored acknowledgement resent, libsignal never called.
    ExactResent,
    /// Exact saved digest, but this piece's one resend this hour is already used.
    ExactNoResend,
    /// Same three fields as the record: re-acknowledged, digest added, nothing installed.
    ReAcked,
    /// Over the 4-an-hour cap: dropped, no acknowledgement, no record. Session step committed.
    DroppedOverCap,
    /// Different hand-over for a recorded generation: refused, no acknowledgement.
    RefusedDiffers,
    /// Generation at or below the highest with no record: dropped and lost, no acknowledgement.
    DroppedLost,
    /// libsignal duplicate with no record: dropped, never proof of acceptance, no reply.
    DroppedDuplicate,
}

pub struct Db {
    pub path: PathBuf,
    pub key: [u8; 32],
    pub conn: Connection,
}

impl Db {
    pub fn create(dir: PathBuf, key: [u8; 32]) -> Db {
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("endpoint.db");
        let _ = std::fs::remove_file(&path);
        let conn = yap_sqlcipher_store::open(&path, &key).unwrap();
        conn.execute_batch(yap_sqlcipher_store::schema::ENDPOINT_SQL).unwrap();
        conn.execute_batch("CREATE TABLE sim_session_steps(sender BLOB PRIMARY KEY, steps INTEGER NOT NULL) STRICT;").unwrap();
        Db { path, key, conn }
    }
    /// Closes and reopens the file: a restart. Nothing is carried in memory.
    pub fn restart(self) -> Db {
        let Db { path, key, conn } = self;
        drop(conn);
        let conn = yap_sqlcipher_store::reopen(&path, &key).unwrap();
        Db { path, key, conn }
    }

    /// Receives one piece. Everything that changes state happens in one transaction.
    pub fn receive(&mut self, now: i64, p: &Piece) -> Outcome {
        let tx = self.conn.transaction().unwrap();

        // 1. Exact saved digest for this sender and group: fast path, never calls libsignal.
        let rows: Vec<(i64, Vec<u8>, Option<i64>)> = {
            let mut st = tx.prepare("SELECT generation, digests, ack_sent_ms FROM group_accepted WHERE sender=?1 AND group_id=?2").unwrap();
            st.query_map(params![p.sender, p.group], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|x| x.unwrap()).collect()
        };
        for (gen_, digests, sent) in &rows {
            if digests.chunks(32).any(|d| d == p.digest) {
                if sent.is_some_and(|s| now < s.saturating_add(HOUR)) { return Outcome::ExactNoResend; }
                tx.execute("UPDATE group_accepted SET ack_sent_ms=?4 WHERE sender=?1 AND group_id=?2 AND generation=?3",
                    params![p.sender, p.group, gen_, now]).unwrap();
                tx.commit().unwrap();
                return Outcome::ExactResent;
            }
        }

        // 2. libsignal. A duplicate with no record is never proof of acceptance.
        if p.libsignal_dup { return Outcome::DroppedDuplicate; }
        // The session step is committed with everything below (never rolled back).
        tx.execute("INSERT INTO sim_session_steps(sender,steps) VALUES(?1,1) ON CONFLICT(sender) DO UPDATE SET steps=steps+1", params![p.sender]).unwrap();

        // 3. Cap, after decryption, by the receiver's own clock; committed with the session step.
        let hour = now.div_euclid(HOUR);
        let used: i64 = tx.query_row("SELECT COALESCE((SELECT processed FROM group_pending_counts WHERE sender=?1 AND hour=?2),0)",
            params![p.sender, hour], |r| r.get(0)).unwrap();
        if used >= HANDOVER_CAP {
            tx.commit().unwrap();
            return Outcome::DroppedOverCap;
        }
        tx.execute("INSERT INTO group_pending_counts(sender,hour,processed) VALUES(?1,?2,1) ON CONFLICT(sender,hour) DO UPDATE SET processed=processed+1", params![p.sender, hour]).unwrap();
        tx.execute("DELETE FROM group_pending_counts WHERE sender=?1 AND hour<?2", params![p.sender, hour]).unwrap();

        // 4. The generation is now read inside the same transaction.
        let rec = tx.query_row("SELECT digests, distribution_id, signing_public, latest_creation_ms FROM group_accepted WHERE sender=?1 AND group_id=?2 AND generation=?3",
            params![p.sender, p.group, p.generation],
            |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?, r.get::<_, Vec<u8>>(2)?, r.get::<_, i64>(3)?))).optional().unwrap();
        let outcome = if let Some((mut digests, rd, rs, latest)) = rec {
            if rd == p.dist && rs == p.signing {
                if digests.len() / 32 >= DIGEST_CAP { digests.drain(..32); } // newest replaces oldest
                digests.extend_from_slice(&p.digest);
                tx.execute("UPDATE group_accepted SET digests=?4, digest_count=?5, latest_creation_ms=?6, ack_sent_ms=?7 WHERE sender=?1 AND group_id=?2 AND generation=?3",
                    params![p.sender, p.group, p.generation, digests, (digests.len() / 32) as i64, latest.max(p.creation), now]).unwrap();
                Outcome::ReAcked
            } else {
                Outcome::RefusedDiffers // record and any installed key untouched
            }
        } else {
            let highest: Option<i64> = tx.query_row("SELECT highest_generation FROM group_accepted_highest WHERE group_id=?1 AND sender=?2",
                params![p.group, p.sender], |r| r.get(0)).optional().unwrap();
            if highest.is_some_and(|h| p.generation <= h) {
                Outcome::DroppedLost
            } else {
                tx.execute("UPDATE group_keys SET superseded_ms=?3 WHERE group_id=?1 AND member=?2 AND superseded_ms IS NULL", params![p.group, p.sender, now]).unwrap();
                tx.execute("INSERT INTO group_keys(group_id,member,generation,own,distribution_id,signing_public,sender_key_state,label_key,installed_ms,superseded_ms) VALUES(?1,?2,?3,0,?4,?5,x'01',x'02',?6,NULL)",
                    params![p.group, p.sender, p.generation, p.dist, p.signing, now]).unwrap();
                tx.execute("INSERT INTO group_accepted(sender,group_id,generation,digest_count,digests,ack,ack_ver,distribution_id,signing_public,latest_creation_ms,ack_sent_ms) VALUES(?1,?2,?3,1,?4,x'01',1,?5,?6,?7,?8)",
                    params![p.sender, p.group, p.generation, p.digest.to_vec(), p.dist, p.signing, p.creation, now]).unwrap();
                tx.execute("INSERT INTO group_accepted_highest(group_id,sender,highest_generation) VALUES(?1,?2,?3) ON CONFLICT(group_id,sender) DO UPDATE SET highest_generation=?3",
                    params![p.group, p.sender, p.generation]).unwrap();
                Outcome::Installed
            }
        };
        tx.commit().unwrap();
        outcome
    }

    /// Erases a generation's keys (not its record), as the 24-hour or 8-generation rule would.
    pub fn erase_keys(&self, group: &[u8], sender: &[u8], generation: i64) {
        self.conn.execute("DELETE FROM group_keys WHERE group_id=?1 AND member=?2 AND generation=?3", params![group, sender, generation]).unwrap();
    }

    /// The sender or receiver left and rejoined: this membership's state starts from none.
    pub fn rejoin(&self, group: &[u8], sender: &[u8]) {
        for t in ["group_accepted WHERE group_id=?1 AND sender=?2", "group_accepted_highest WHERE group_id=?1 AND sender=?2", "group_keys WHERE group_id=?1 AND member=?2"] {
            self.conn.execute(&format!("DELETE FROM {t}"), params![group, sender]).unwrap();
        }
    }

    pub fn installed(&self, group: &[u8], sender: &[u8]) -> Vec<(i64, Vec<u8>, Vec<u8>)> {
        let mut st = self.conn.prepare("SELECT generation, distribution_id, signing_public FROM group_keys WHERE group_id=?1 AND member=?2 ORDER BY generation").unwrap();
        st.query_map(params![group, sender], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|x| x.unwrap()).collect()
    }
    pub fn digest_count(&self, group: &[u8], sender: &[u8], generation: i64) -> Option<i64> {
        self.conn.query_row("SELECT digest_count FROM group_accepted WHERE group_id=?1 AND sender=?2 AND generation=?3", params![group, sender, generation], |r| r.get(0)).optional().unwrap()
    }
    pub fn digests(&self, group: &[u8], sender: &[u8], generation: i64) -> Vec<[u8; 32]> {
        let d: Vec<u8> = self.conn.query_row("SELECT digests FROM group_accepted WHERE group_id=?1 AND sender=?2 AND generation=?3", params![group, sender, generation], |r| r.get(0)).unwrap();
        d.chunks(32).map(|c| c.try_into().unwrap()).collect()
    }
    pub fn highest(&self, group: &[u8], sender: &[u8]) -> Option<i64> {
        self.conn.query_row("SELECT highest_generation FROM group_accepted_highest WHERE group_id=?1 AND sender=?2", params![group, sender], |r| r.get(0)).optional().unwrap()
    }
    pub fn records(&self, group: &[u8], sender: &[u8]) -> i64 {
        self.conn.query_row("SELECT COUNT(*) FROM group_accepted WHERE group_id=?1 AND sender=?2", params![group, sender], |r| r.get(0)).unwrap()
    }
    pub fn session_steps(&self, sender: &[u8]) -> i64 {
        self.conn.query_row("SELECT COALESCE((SELECT steps FROM sim_session_steps WHERE sender=?1),0)", [sender], |r| r.get(0)).unwrap()
    }
    pub fn cap_used(&self, sender: &[u8], now: i64) -> i64 {
        self.conn.query_row("SELECT COALESCE((SELECT processed FROM group_pending_counts WHERE sender=?1 AND hour=?2),0)", params![sender, now.div_euclid(HOUR)], |r| r.get(0)).unwrap()
    }
}
