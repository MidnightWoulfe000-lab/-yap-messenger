//! Gate 2 slice 3: the storage section 5 completion table, as small decision functions over
//! gate 1's real endpoint schema. Experiment only: not linked into the Yap app.
//!
//! Boundary convention (owner-approved): at exactly start + period, the item has expired or
//! been deleted. Every instant below is the receiver's working time in milliseconds, supplied
//! by a `Clock` the tests move by hand.

use rusqlite::{Connection, OptionalExtension, params};
use std::cell::Cell;
use std::path::PathBuf;

pub const SEC: i64 = 1_000;
pub const HOUR: i64 = 3_600 * SEC;
pub const DAY: i64 = 24 * HOUR;
pub const MAX_AGE: i64 = 32 * DAY;
pub const FUTURE: i64 = 2 * DAY;
pub const REISSUE: i64 = 28 * DAY;
pub const CATCHUP_RECORD: i64 = 7 * DAY;
pub const REPLAY_CAP: i64 = 256;
pub const DIGEST_CAP: usize = 4;
pub const WAITING_CAP: i64 = 256;
pub const JOIN_DEADLINE: i64 = 10 * 60 * SEC;
pub const JOIN_EVIDENCE: i64 = JOIN_DEADLINE + DAY;
pub const FRIEND_RETAIN: i64 = 30 * DAY;

/// Rate scopes from storage-schema section on `rate_counters`.
pub const SCOPE_SETUP_PER_MEMBER: i64 = 1; // 4 a day
pub const SCOPE_SETUP_TOTAL: i64 = 2; // 64 an hour
pub const SCOPE_ANSWER_PER_SENDER: i64 = 3; // 1 an hour
pub const SCOPE_ANSWER_TOTAL: i64 = 4; // 10 an hour

pub struct Clock(Cell<i64>);
impl Clock {
    pub fn new(ms: i64) -> Self { Clock(Cell::new(ms)) }
    pub fn now(&self) -> i64 { self.0.get() }
    pub fn set(&self, ms: i64) { self.0.set(ms) }
    pub fn advance(&self, ms: i64) { self.0.set(self.0.get().saturating_add(ms)) }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Age { Ok, TooOld, FromFuture }

/// The age rule. With saturating arithmetic. Too old at exactly `creation + 32 days` (owner
/// convention; the proposal text says `now > creation + 32 days`, see open question 1).
pub fn age_rule(now: i64, creation: i64) -> Age {
    if now >= creation.saturating_add(MAX_AGE) { Age::TooOld }
    else if creation > now.saturating_add(FUTURE) { Age::FromFuture }
    else { Age::Ok }
}

/// Sender side: a pending piece is reissued once it is 28 days old (at exactly 28 days).
pub fn reissue_due(now: i64, created: i64) -> bool { now >= created.saturating_add(REISSUE) }

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Outcome {
    Accepted,
    /// A matching record exists: the stored reply is (re)sent, nothing is processed again.
    Replied,
    /// Matching record, but the once-an-hour resend has already been used.
    RecordedNoReply,
    /// Refused or dropped, no reply, work can finish.
    Terminal(Why),
    /// Work stays Queued.
    Retry(Why),
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Why {
    Expired, TooOld, FromFuture, DuplicateNoRecord, Replay, ReplayListFull, Differs,
    AtOrBelowHighest, NoMatchingOutgoing, NoLongerOpen, AllowanceUsed, AnswerLimit,
    ParentsMissingSetFull, Waiting, Cap,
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
        Db { path, key, conn }
    }
    /// Closes and reopens the file: a restart. Nothing is carried in memory.
    pub fn restart(self) -> Db {
        let Db { path, key, conn } = self;
        drop(conn);
        let conn = yap_sqlcipher_store::reopen(&path, &key).unwrap();
        Db { path, key, conn }
    }
    pub fn count(&self, table: &str) -> i64 {
        self.conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    }

    // ---- rate counters (committed in their own transaction, never refunded) ----
    /// Charges one unit to every (scope, subject, cap) pair at `now` or charges nothing.
    pub fn charge(&mut self, now: i64, pairs: &[(i64, &[u8], i64)]) -> bool {
        let tx = self.conn.transaction().unwrap();
        for (scope, subject, cap) in pairs {
            let w = window_of(*scope, now);
            let n: i64 = tx.query_row("SELECT COALESCE((SELECT count FROM rate_counters WHERE scope=?1 AND subject=?2 AND window=?3),0)",
                params![scope, subject, w], |r| r.get(0)).unwrap();
            if n >= *cap { return false; }
        }
        for (scope, subject, _) in pairs {
            let w = window_of(*scope, now);
            tx.execute("INSERT INTO rate_counters(scope,subject,window,count) VALUES(?1,?2,?3,1)
                ON CONFLICT(scope,subject,window) DO UPDATE SET count=count+1", params![scope, subject, w]).unwrap();
            tx.execute("DELETE FROM rate_counters WHERE scope=?1 AND subject=?2 AND window<?3", params![scope, subject, w]).unwrap();
        }
        tx.commit().unwrap();
        true
    }

    // ---- one-to-one message: received record with cached receipt ----
    pub fn one_to_one(&mut self, now: i64, sender: &[u8], id: &[u8], expires: i64, libsignal_dup: bool) -> Outcome {
        if now >= expires { return Outcome::Terminal(Why::Expired); }
        let rec: Option<Option<i64>> = self.conn.query_row(
            "SELECT receipt_sent_ms FROM received WHERE sender=?1 AND message_id=?2", params![sender, id],
            |r| r.get::<_, Option<i64>>(0)).optional().unwrap();
        match rec {
            Some(sent) => resend_gate(&self.conn, now, sent, "UPDATE received SET receipt_sent_ms=?3 WHERE sender=?1 AND message_id=?2", sender, id),
            None if libsignal_dup => Outcome::Terminal(Why::DuplicateNoRecord),
            None => {
                self.conn.execute("INSERT INTO received(sender,message_id,expires_ms,receipt,receipt_ver,receipt_sent_ms) VALUES(?1,?2,?3,x'01',1,?4)",
                    params![sender, id, expires, now]).unwrap();
                Outcome::Accepted
            }
        }
    }
    pub fn sweep_received(&self, now: i64) -> usize {
        self.conn.execute("DELETE FROM received WHERE expires_ms<=?1", [now]).unwrap()
    }

    // ---- group hand-over: accepted-piece record keyed on (sender, group, generation) ----
    #[allow(clippy::too_many_arguments)]
    pub fn handover(&mut self, now: i64, sender: &[u8], group: &[u8], generation: i64, digest: &[u8; 32],
                    dist: &[u8], signing: &[u8], creation: i64, libsignal_dup: bool) -> Outcome {
        match age_rule(now, creation) {
            Age::TooOld => return Outcome::Terminal(Why::TooOld),
            Age::FromFuture => return Outcome::Terminal(Why::FromFuture),
            Age::Ok => {}
        }
        let rec = self.conn.query_row(
            "SELECT digests, distribution_id, signing_public, latest_creation_ms, ack_sent_ms FROM group_accepted WHERE sender=?1 AND group_id=?2 AND generation=?3",
            params![sender, group, generation],
            |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?, r.get::<_, Vec<u8>>(2)?, r.get::<_, i64>(3)?, r.get::<_, Option<i64>>(4)?))).optional().unwrap();
        if let Some((digests, rd, rs, latest, sent)) = rec {
            if digests.chunks(32).any(|d| d == digest) {
                // Exact saved digest: skips libsignal, re-acknowledged at most once an hour.
                return resend_gate3(&self.conn, now, sent, sender, group, generation);
            }
            if rd != dist || rs != signing { return Outcome::Terminal(Why::Differs); }
            // A reissue with matching distribution ID and signing key (keys may be erased).
            let mut list: Vec<u8> = digests;
            if list.len() / 32 >= DIGEST_CAP { list.drain(..32); }
            list.extend_from_slice(digest);
            self.conn.execute("UPDATE group_accepted SET digests=?4, digest_count=?5, latest_creation_ms=?6, ack_sent_ms=?7 WHERE sender=?1 AND group_id=?2 AND generation=?3",
                params![sender, group, generation, list, (list.len() / 32) as i64, latest.max(creation), now]).unwrap();
            return Outcome::Replied;
        }
        let highest: Option<i64> = self.conn.query_row("SELECT highest_generation FROM group_accepted_highest WHERE group_id=?1 AND sender=?2",
            params![group, sender], |r| r.get(0)).optional().unwrap();
        if highest.is_some_and(|h| generation <= h) { return Outcome::Terminal(Why::AtOrBelowHighest); }
        if libsignal_dup { return Outcome::Terminal(Why::DuplicateNoRecord); }
        let tx = self.conn.transaction().unwrap();
        tx.execute("INSERT INTO group_accepted(sender,group_id,generation,digest_count,digests,ack,ack_ver,distribution_id,signing_public,latest_creation_ms,ack_sent_ms) VALUES(?1,?2,?3,1,?4,x'01',1,?5,?6,?7,?8)",
            params![sender, group, generation, digest.to_vec(), dist, signing, creation, now]).unwrap();
        tx.execute("INSERT INTO group_accepted_highest(group_id,sender,highest_generation) VALUES(?1,?2,?3) ON CONFLICT(group_id,sender) DO UPDATE SET highest_generation=?3",
            params![group, sender, generation]).unwrap();
        tx.commit().unwrap();
        Outcome::Accepted
    }
    pub fn sweep_group_accepted(&self, now: i64) -> usize {
        self.conn.execute("DELETE FROM group_accepted WHERE latest_creation_ms + ?2 <= ?1", params![now, MAX_AGE]).unwrap()
    }

    // ---- sender side: pending piece reissued at 28 days with a new creation time ----
    pub fn pending_add(&self, group: &[u8], to: &[u8], tag: i64, kind: i64, created: i64) {
        self.conn.execute("INSERT INTO group_pending(group_id,recipient,tag,kind,message,message_ver,created_ms,last_sent_ms,resend_count) VALUES(?1,?2,?3,?4,x'01',1,?5,?5,0)",
            params![group, to, tag, kind, created]).unwrap();
    }
    /// Returns the new creation time if the piece was reissued now.
    pub fn pending_reissue(&self, now: i64, group: &[u8], to: &[u8], tag: i64, kind: i64) -> Option<i64> {
        let created: i64 = self.conn.query_row("SELECT created_ms FROM group_pending WHERE group_id=?1 AND recipient=?2 AND tag=?3 AND kind=?4",
            params![group, to, tag, kind], |r| r.get(0)).unwrap();
        if !reissue_due(now, created) { return None; }
        self.conn.execute("UPDATE group_pending SET created_ms=?5, last_sent_ms=?5 WHERE group_id=?1 AND recipient=?2 AND tag=?3 AND kind=?4",
            params![group, to, tag, kind, now]).unwrap();
        Some(now)
    }

    // ---- ordinary group message: received record keyed on sender, generation, iteration ----
    pub fn group_message(&mut self, now: i64, group: &[u8], sender: &[u8], generation: i64, iteration: i64, creation: i64) -> Outcome {
        match age_rule(now, creation) {
            Age::TooOld => return Outcome::Terminal(Why::TooOld),
            Age::FromFuture => return Outcome::Terminal(Why::FromFuture),
            Age::Ok => {}
        }
        let n = self.conn.execute("INSERT OR IGNORE INTO group_received(group_id,sender,generation,iteration,creation_ms) VALUES(?1,?2,?3,?4,?5)",
            params![group, sender, generation, iteration, creation]).unwrap();
        if n == 0 { Outcome::Terminal(Why::DuplicateNoRecord) } else { Outcome::Accepted }
    }
    pub fn sweep_group_received(&self, now: i64) -> usize {
        self.conn.execute("DELETE FROM group_received WHERE creation_ms + ?2 <= ?1", params![now, MAX_AGE]).unwrap()
    }

    // ---- governance event in the group log ----
    /// `parents_present` false puts the event in the waiting-for-parents set (cap 256 per group).
    pub fn governance(&mut self, now: i64, group: &[u8], hash: &[u8], wrapper_creation: i64, parents_present: bool) -> Outcome {
        match age_rule(now, wrapper_creation) {
            Age::TooOld => return Outcome::Terminal(Why::TooOld),
            Age::FromFuture => return Outcome::Terminal(Why::FromFuture),
            Age::Ok => {}
        }
        if parents_present {
            self.conn.execute("INSERT OR IGNORE INTO group_log(group_id,event_hash,event,valid,depth,active_count_before,by_super_admin,applied,received_ms,waiting_since_ms) VALUES(?1,?2,x'01',1,0,1,0,1,?3,NULL)",
                params![group, hash, now]).unwrap();
            return Outcome::Accepted;
        }
        let waiting: i64 = self.conn.query_row("SELECT COUNT(*) FROM group_log WHERE group_id=?1 AND applied=0", [group], |r| r.get(0)).unwrap();
        let exists: bool = self.conn.query_row("SELECT EXISTS(SELECT 1 FROM group_log WHERE group_id=?1 AND event_hash=?2)", params![group, hash], |r| r.get(0)).unwrap();
        if exists { return Outcome::Accepted; }
        if waiting >= WAITING_CAP { return Outcome::Terminal(Why::ParentsMissingSetFull); }
        self.conn.execute("INSERT INTO group_log(group_id,event_hash,event,valid,depth,active_count_before,by_super_admin,applied,received_ms,waiting_since_ms) VALUES(?1,?2,x'01',1,0,1,0,0,?3,?3)",
            params![group, hash, now]).unwrap();
        Outcome::Retry(Why::Waiting)
    }

    // ---- catch-up set-up (YGC1 kind 1) ----
    #[allow(clippy::too_many_arguments)]
    pub fn catchup_setup(&mut self, now: i64, group: &[u8], member: &[u8], digest: &[u8; 32], base_key: &[u8], libsignal_ok: bool) -> Outcome {
        // (3) saved catch-up record, looked up first, before allowance, replay list and libsignal.
        let rec = self.conn.query_row("SELECT setup_digest, deadline_ms, reply_sent_ms FROM catchup_served WHERE group_id=?1 AND member=?2",
            params![group, member], |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?))).optional().unwrap();
        if let Some((d, deadline, sent)) = rec {
            if now >= deadline {
                self.conn.execute("DELETE FROM catchup_served WHERE group_id=?1 AND member=?2", params![group, member]).unwrap();
            } else if d == digest {
                return match sent {
                    Some(t) if now < t.saturating_add(HOUR) => Outcome::RecordedNoReply,
                    _ => {
                        self.conn.execute("UPDATE catchup_served SET reply_sent_ms=?3 WHERE group_id=?1 AND member=?2", params![group, member, now]).unwrap();
                        Outcome::Replied
                    }
                };
            }
        }
        // Replay list: refused before any allowance is spent when the base key is known or the list is full.
        let known: bool = self.conn.query_row("SELECT EXISTS(SELECT 1 FROM group_used_base_keys WHERE group_id=?1 AND member=?2 AND base_key=?3)",
            params![group, member, base_key], |r| r.get(0)).unwrap();
        if known { return Outcome::Terminal(Why::Replay); }
        let used: i64 = self.conn.query_row("SELECT COUNT(*) FROM group_used_base_keys WHERE group_id=?1 AND member=?2", params![group, member], |r| r.get(0)).unwrap();
        if used >= REPLAY_CAP { return Outcome::Terminal(Why::ReplayListFull); }
        // (4)(5) allowance, its own transaction, never refunded.
        if !self.charge(now, &[(SCOPE_SETUP_PER_MEMBER, member, 4), (SCOPE_SETUP_TOTAL, b"", 64)]) {
            return Outcome::Terminal(Why::AllowanceUsed);
        }
        if !libsignal_ok { return Outcome::Terminal(Why::Differs); } // authentication fails: charge stays
        // Answer limits, charged before the reply is made.
        if !self.charge(now, &[(SCOPE_ANSWER_PER_SENDER, member, 1), (SCOPE_ANSWER_TOTAL, b"", 10)]) {
            return Outcome::Retry(Why::AnswerLimit);
        }
        let tx = self.conn.transaction().unwrap();
        tx.execute("INSERT INTO group_used_base_keys(group_id,bundle_id,member,base_key,used_ms) VALUES(?1,1,?2,?3,?4)", params![group, member, base_key, now]).unwrap();
        tx.execute("INSERT OR REPLACE INTO catchup_served(group_id,member,setup_digest,reply,reply_ver,created_ms,deadline_ms,reply_sent_ms) VALUES(?1,?2,?3,x'01',1,?4,?5,?4)",
            params![group, member, digest.to_vec(), now, now + CATCHUP_RECORD]).unwrap();
        tx.commit().unwrap();
        Outcome::Accepted
    }

    // ---- friend request: record kept 30 days after the request's signed expiry ----
    pub fn friend_request(&mut self, now: i64, id: &[u8], expires: i64) -> Outcome {
        if now >= expires { return Outcome::Terminal(Why::Expired); }
        let n = self.conn.execute("INSERT OR IGNORE INTO friend_requests(request_id,direction,peer_identity,state,display_name,starting_week,created_ms,expires_ms,retain_until_ms,pair_secret,request_bytes,request_ver,first_group_id) VALUES(?1,1,x'01',0,'x',0,?2,?3,?4,x'01',x'01',1,x'01')",
            params![id, now, expires, expires + FRIEND_RETAIN]).unwrap();
        if n == 0 { Outcome::Replied } else { Outcome::Accepted }
    }
    pub fn sweep_friend_requests(&self, now: i64) -> usize {
        self.conn.execute("DELETE FROM friend_requests WHERE retain_until_ms<=?1", [now]).unwrap()
    }

    // ---- temporary-group offer ----
    pub fn temp_offer_accept(&mut self, now: i64, offer: &[u8]) -> Outcome {
        let row = self.conn.query_row("SELECT state, deadline_ms FROM temp_group_offers WHERE offer_id=?1", [offer], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).optional().unwrap();
        match row {
            Some((0, deadline)) if now < deadline => {
                self.conn.execute("UPDATE temp_group_offers SET state=1 WHERE offer_id=?1", [offer]).unwrap();
                Outcome::Accepted
            }
            Some((1, deadline)) if now < deadline => Outcome::Replied, // idempotent
            _ => Outcome::Terminal(Why::NoLongerOpen),
        }
    }
    pub fn temp_offer_add(&self, offer: &[u8], created: i64, deadline: i64) {
        self.conn.execute("INSERT INTO temp_group_offers(offer_id,original_group,new_group,kind,state,from_member,created_ms,deadline_ms) VALUES(?1,x'01',x'02',1,0,x'03',?2,?3)",
            params![offer, created, deadline]).unwrap();
    }

    // ---- work records: Queued (0) / Done (1) ----
    pub fn work_add(&self, key: &[u8], now: i64) {
        self.conn.execute("INSERT INTO work_records(relay_key,state,created_ms) VALUES(?1,0,?2)", params![key, now]).unwrap();
    }
    pub fn work_not_done(&self) -> Vec<Vec<u8>> {
        let mut s = self.conn.prepare("SELECT relay_key FROM work_records WHERE state<>1 ORDER BY created_ms, relay_key").unwrap();
        s.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }
}

pub fn window_of(scope: i64, now: i64) -> i64 {
    if scope == SCOPE_SETUP_PER_MEMBER { now.div_euclid(DAY) } else { now.div_euclid(HOUR) }
}

fn resend_gate(conn: &Connection, now: i64, sent: Option<i64>, update_sql: &str, a: &[u8], b: &[u8]) -> Outcome {
    match sent {
        Some(t) if now < t.saturating_add(HOUR) => Outcome::RecordedNoReply,
        _ => { conn.execute(update_sql, params![a, b, now]).unwrap(); Outcome::Replied }
    }
}
fn resend_gate3(conn: &Connection, now: i64, sent: Option<i64>, sender: &[u8], group: &[u8], generation: i64) -> Outcome {
    match sent {
        Some(t) if now < t.saturating_add(HOUR) => Outcome::RecordedNoReply,
        _ => {
            conn.execute("UPDATE group_accepted SET ack_sent_ms=?4 WHERE sender=?1 AND group_id=?2 AND generation=?3", params![sender, group, generation, now]).unwrap();
            Outcome::Replied
        }
    }
}

/// The join request exception: job lives to the 10-minute deadline, evidence 24 hours after it.
pub fn join_job_open(now: i64, attempt_start: i64) -> bool { now < attempt_start.saturating_add(JOIN_DEADLINE) }
pub fn join_evidence_kept(now: i64, attempt_start: i64) -> bool { now < attempt_start.saturating_add(JOIN_EVIDENCE) }

/// Content-free rows: acknowledgement, receipt, resync request, generation hint carry no record.
/// Only the age rule (and, for a receipt, a matching outgoing message) decides.
pub fn recordless(now: i64, creation: i64) -> Outcome {
    match age_rule(now, creation) {
        Age::Ok => Outcome::Accepted,
        Age::TooOld => Outcome::Terminal(Why::TooOld),
        Age::FromFuture => Outcome::Terminal(Why::FromFuture),
    }
}

/// Small attachment piece: classification only (range tests are in gate 5's attachment-store).
#[derive(Debug, PartialEq, Eq)]
pub enum RangeVerdict { Stage, Conflict, OutsideManifest, BufferFull }
pub fn classify_piece(outside_manifest: bool, conflicts: bool, buffer_full: bool) -> Outcome {
    let _ = RangeVerdict::Stage;
    if outside_manifest || conflicts { Outcome::Terminal(Why::Differs) }
    else if buffer_full { Outcome::Retry(Why::Cap) }
    else { Outcome::Accepted }
}

/// One-to-one receipt: settles the matching outgoing message; no match means dropped, no reply.
pub fn receipt(now: i64, creation: i64, has_matching_outgoing: bool) -> Outcome {
    match recordless(now, creation) {
        Outcome::Accepted if !has_matching_outgoing => Outcome::Terminal(Why::NoMatchingOutgoing),
        o => o,
    }
}

/// Catch-up requester: resend its set-up at most once an hour, until exactly the 7-day deadline.
pub fn catchup_resend_due(now: i64, last_sent: i64, deadline: i64) -> bool {
    now < deadline && now >= last_sent.saturating_add(HOUR)
}

/// Owner-approved 29 November 2026: every expiry sweep runs on start-up and then hourly.
pub struct Sweeper { next_due: Option<i64> }
impl Sweeper {
    /// A new sweeper has never run, so the first `tick` (the start-up pass) always sweeps.
    pub fn new() -> Self { Sweeper { next_due: None } }
    /// Returns the number of rows deleted when a pass ran, or None when none was due.
    pub fn tick(&mut self, db: &Db, now: i64) -> Option<usize> {
        if self.next_due.is_some_and(|t| now < t) { return None; }
        self.next_due = Some(now.saturating_add(HOUR));
        Some(db.sweep_received(now) + db.sweep_group_accepted(now) + db.sweep_group_received(now) + db.sweep_friend_requests(now))
    }
}
impl Default for Sweeper { fn default() -> Self { Self::new() } }
