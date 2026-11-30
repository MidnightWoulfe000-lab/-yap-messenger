//! The v3.1 work gate and carrying rules (stage 5). Ported from `experiments/gate6-carrying`.
//! Not yet called by the relay or the mesh; see `docs` notes for the remaining wiring.
//!
//! The work gate's epoch accounting (admission cursor, shares, reserved and
//! shared outer tries; review item B10) and the carrier's own-quota, promotion, low-storage and
//! canary rules (B11), run on gate 1's typed schema (`epoch_state`, `epoch_shares`,
//! `rate_counters`, `work_records`, `carrier_*`) on the pinned SQLCipher build.
//!
//! Rules come from `docs/proposals/local-storage-v1.md` section 5 and
//! `docs/proposals/storage-schema-v1.md` sections 2.4 and 3. Time is a fake clock: every call
//! takes `now_ms` (working time). A period ends at exactly start + period (owner-approved).
//!
//! Test harness only. Not linked into the app. Not reviewed. Not an audit. Where a proposal is
//! silent the code takes the smallest step and says so in a comment marked `OPEN`; see the
//! notes file for the list.

use std::collections::{HashMap, HashSet};

use yap_sqlcipher::rusqlite;
use yap_sqlcipher::rusqlite::{Connection, OptionalExtension, params};

pub type Id = [u8; 33];
type Res<T> = rusqlite::Result<T>;

pub const HOUR_MS: i64 = 3_600_000;
pub const POPULATION_CAP: usize = 12_000;
pub const SHARE_MAX: i64 = 60;
pub const SHARED_INNER_TOTAL: i64 = 6_000;
pub const SHARED_INNER_PER_SENDER: i64 = 2_000;
pub const SHARED_OUTER: i64 = 6_000;
pub const ROLLOVER_BATCH: usize = 2_000;
pub const OUTER_SAVE_EVERY_MS: i64 = 60_000;
pub const BATCH_TRIAL_CEILING: i64 = 32;
pub const WORK_CAP: i64 = 2_000;
pub const WORK_BATCH: i64 = 128;
pub const CARRIER_LINE: u64 = 1_512_000_000; // 1 GB + 512 MB free (storage section 5)
pub const ENVELOPE_LIFE_MS: i64 = 24 * HOUR_MS;
const SCOPE_SHARED_SENDER: i64 = 10; // rate_counters scope used here for the per-sender shared gate

/// The working-time hour an instant falls in. An hour ends at exactly start + 3,600,000.
pub fn epoch_of(now_ms: i64) -> i64 {
    now_ms.div_euclid(HOUR_MS)
}

// ---------------------------------------------------------------------------------------------
// The work gate (B10)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub epoch: i64,
    pub eligible_count: i64,
    pub share: i64,
    pub cursor: Option<Vec<u8>>,
    pub shared_inner_used: i64,
    pub shared_outer_used: i64,
    pub outer_saved_ms: i64,
    pub rollover_cursor: Option<Vec<u8>>,
    pub rollover_done: bool,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Entered {
    /// A new hour: the epoch was allocated and committed.
    Allocated,
    /// The hour was already visited (restart, or the clock moved back): accounting reused.
    Reused,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Inner {
    OwnShare,
    Shared,
    Refused,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Unit {
    Reserved,
    Shared,
    None,
}

pub struct Gate {
    pub conn: Connection,
    served: Vec<Id>,
    pos: HashMap<Id, usize>,
    rewritten: usize,
    shared_outer_used: i64,
    reserved_used: HashMap<Id, i64>,
    dirty: HashSet<Id>,
    saved_ms: i64,
}

fn sorted(eligible: &[Id]) -> Vec<Id> {
    let mut e = eligible.to_vec();
    e.sort();
    e.dedup();
    e
}

impl Gate {
    pub fn new(conn: Connection) -> Res<Gate> {
        conn.execute(
            "INSERT OR IGNORE INTO epoch_state(id,epoch,eligible_count,share,cursor_identity,shared_inner_used,\
             shared_outer_used,outer_saved_ms,rollover_cursor,rollover_done) VALUES(1,-1,0,0,NULL,0,0,0,NULL,1)",
            [],
        )?;
        let mut g = Gate {
            conn,
            served: vec![],
            pos: HashMap::new(),
            rewritten: 0,
            shared_outer_used: 0,
            reserved_used: HashMap::new(),
            dirty: HashSet::new(),
            saved_ms: 0,
        };
        g.load_counts()?;
        Ok(g)
    }

    pub fn state(&self) -> Res<State> {
        self.conn.query_row(
            "SELECT epoch,eligible_count,share,cursor_identity,shared_inner_used,shared_outer_used,outer_saved_ms,\
             rollover_cursor,rollover_done FROM epoch_state WHERE id=1",
            [],
            |r| {
                Ok(State {
                    epoch: r.get(0)?,
                    eligible_count: r.get(1)?,
                    share: r.get(2)?,
                    cursor: r.get(3)?,
                    shared_inner_used: r.get(4)?,
                    shared_outer_used: r.get(5)?,
                    outer_saved_ms: r.get(6)?,
                    rollover_cursor: r.get(7)?,
                    rollover_done: r.get::<_, i64>(8)? == 1,
                })
            },
        )
    }

    /// Outer counts live in memory and are reloaded from the last save (a crash forgets the rest).
    fn load_counts(&mut self) -> Res<()> {
        let st = self.state()?;
        self.shared_outer_used = st.shared_outer_used;
        self.saved_ms = st.outer_saved_ms;
        self.reserved_used.clear();
        self.dirty.clear();
        let mut q = self
            .conn
            .prepare("SELECT identity, reserved_outer_used FROM epoch_shares")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (k, used) = row?;
            self.reserved_used.insert(k.try_into().unwrap(), used);
        }
        Ok(())
    }

    /// The window of at most 12,000 identities an epoch serves, in service order.
    fn window_forward(e: &[Id], cursor: Option<&[u8]>) -> Vec<Id> {
        let n = e.len();
        if n <= POPULATION_CAP {
            return e.to_vec();
        }
        let start = match cursor {
            Some(c) => e.iter().position(|k| k.as_slice() > c).unwrap_or(0),
            None => 0,
        };
        (0..POPULATION_CAP).map(|i| e[(start + i) % n]).collect()
    }

    /// The window that ENDS at the saved cursor (used to rebuild the plan after a restart).
    fn window_ending_at(e: &[Id], cursor: Option<&[u8]>) -> Vec<Id> {
        let n = e.len();
        if n <= POPULATION_CAP {
            return e.to_vec();
        }
        let end = match cursor {
            Some(c) => e.iter().rposition(|k| k.as_slice() <= c).unwrap_or(n - 1),
            None => n - 1,
        };
        let start = (end + n + 1 - POPULATION_CAP) % n;
        (0..POPULATION_CAP).map(|i| e[(start + i) % n]).collect()
    }

    fn set_plan(&mut self, served: Vec<Id>) {
        self.pos = served.iter().enumerate().map(|(i, k)| (*k, i)).collect();
        self.served = served;
    }

    /// Called at start and at the top of every hour. A new hour is allocated and committed before
    /// any of its shares can be used; a revisited hour reuses what was committed.
    pub fn enter(&mut self, now_ms: i64, eligible: &[Id]) -> Res<Entered> {
        let hour = epoch_of(now_ms);
        let st = self.state()?;
        let e = sorted(eligible);
        if hour <= st.epoch {
            // Restart, or the clock moved back into an hour already visited: never mint again.
            let served = Self::window_ending_at(&e, st.cursor.as_deref());
            self.set_plan(served);
            self.rewritten = match (&st.rollover_cursor, st.rollover_done) {
                (_, true) => self.served.len(),
                (Some(c), false) => {
                    let c: Id = c.as_slice().try_into().unwrap();
                    self.pos.get(&c).map_or(0, |p| p + 1)
                }
                (None, false) => 0,
            };
            self.load_counts()?;
            return Ok(Entered::Reused);
        }
        let n = e.len() as i64;
        let (served, cursor, share) = if n == 0 {
            (vec![], st.cursor.clone(), 0)
        } else if e.len() <= POPULATION_CAP {
            // The cursor is kept for the next time the population goes over 12,000.
            (
                e.clone(),
                st.cursor.clone(),
                SHARE_MAX.min(POPULATION_CAP as i64 / n),
            )
        } else {
            let w = Self::window_forward(&e, st.cursor.as_deref());
            let last = w.last().unwrap().to_vec();
            (w, Some(last), 1)
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE epoch_state SET epoch=?1, eligible_count=?2, share=?3, cursor_identity=?4, shared_inner_used=0,\
             shared_outer_used=0, outer_saved_ms=?5, rollover_cursor=NULL, rollover_done=?6 WHERE id=1",
            params![hour, n, share, cursor, now_ms, if served.is_empty() { 1 } else { 0 }],
        )?;
        if served.is_empty() {
            tx.execute("DELETE FROM epoch_shares", [])?;
        }
        tx.commit()?;
        self.set_plan(served);
        self.rewritten = 0;
        self.reserved_used.clear();
        self.dirty.clear();
        self.shared_outer_used = 0;
        self.saved_ms = now_ms;
        Ok(Entered::Allocated)
    }

    /// One rollover batch (at most 2,000 shares, one transaction). Returns true when finished.
    pub fn rollover_step(&mut self) -> Res<bool> {
        let st = self.state()?;
        if st.rollover_done {
            return Ok(true);
        }
        let from = self.rewritten;
        let to = (from + ROLLOVER_BATCH).min(self.served.len());
        let tx = self.conn.unchecked_transaction()?;
        for id in &self.served[from..to] {
            tx.execute(
                "INSERT OR REPLACE INTO epoch_shares(identity,share,inner_used,reserved_outer,reserved_outer_used) \
                 VALUES(?1,?2,0,?3,0)",
                params![id.as_slice(), st.share, 2 * st.share],
            )?;
        }
        let done = to >= self.served.len();
        if done {
            let keep: HashSet<Id> = self.served.iter().copied().collect();
            let mut stale = vec![];
            {
                let mut q = tx.prepare("SELECT identity FROM epoch_shares")?;
                for r in q.query_map([], |r| r.get::<_, Vec<u8>>(0))? {
                    let k: Id = r?.try_into().unwrap();
                    if !keep.contains(&k) {
                        stale.push(k);
                    }
                }
            }
            for k in stale {
                tx.execute(
                    "DELETE FROM epoch_shares WHERE identity=?1",
                    params![k.as_slice()],
                )?;
            }
            tx.execute(
                "UPDATE epoch_state SET rollover_cursor=NULL, rollover_done=1 WHERE id=1",
                [],
            )?;
        } else {
            let last = self.served[to - 1];
            tx.execute(
                "UPDATE epoch_state SET rollover_cursor=?1 WHERE id=1",
                params![last.as_slice()],
            )?;
        }
        tx.commit()?;
        for id in &self.served[from..to] {
            self.reserved_used.insert(*id, 0);
        }
        self.rewritten = to;
        Ok(done)
    }

    pub fn rollover_all(&mut self) -> Res<usize> {
        let mut batches = 0;
        loop {
            batches += 1;
            if self.rollover_step()? {
                return Ok(batches);
            }
        }
    }

    /// (share, inner_used, reserved_outer) if the identity holds a share this epoch. One that
    /// becomes eligible mid-hour, or whose row is not yet rewritten, has none.
    pub fn share_of(&self, id: &Id) -> Res<Option<(i64, i64, i64)>> {
        let rewritten = match self.pos.get(id) {
            Some(p) => *p < self.rewritten,
            None => false,
        };
        if !rewritten {
            return Ok(None);
        }
        self.conn
            .query_row(
                "SELECT share,inner_used,reserved_outer FROM epoch_shares WHERE identity=?1",
                params![id.as_slice()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
    }

    /// One inner decryption for `who`, charged durably at once (saved per epoch).
    pub fn charge_inner(&mut self, now_ms: i64, who: &Id) -> Res<Inner> {
        if let Some((share, used, _)) = self.share_of(who)?
            && used < share
        {
            self.conn.execute(
                "UPDATE epoch_shares SET inner_used=inner_used+1 WHERE identity=?1",
                params![who.as_slice()],
            )?;
            return Ok(Inner::OwnShare);
        }
        let st = self.state()?;
        let window = epoch_of(now_ms);
        let sender: i64 = self
            .conn
            .query_row(
                "SELECT count FROM rate_counters WHERE scope=?1 AND subject=?2 AND window=?3",
                params![SCOPE_SHARED_SENDER, who.as_slice(), window],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if sender >= SHARED_INNER_PER_SENDER || st.shared_inner_used >= SHARED_INNER_TOTAL {
            return Ok(Inner::Refused);
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO rate_counters(scope,subject,window,count) VALUES(?1,?2,?3,1) \
             ON CONFLICT(scope,subject,window) DO UPDATE SET count=count+1",
            params![SCOPE_SHARED_SENDER, who.as_slice(), window],
        )?;
        tx.execute(
            "UPDATE epoch_state SET shared_inner_used=shared_inner_used+1 WHERE id=1",
            [],
        )?;
        tx.commit()?;
        Ok(Inner::Shared)
    }

    /// One outer AEAD trial. Reserved tries of the identity first (only its own labels can use
    /// them), then the phone-wide shared budget. No refund whether the trial then succeeds or not.
    /// `who` is None for a label that belongs to nobody known.
    pub fn take_outer(&mut self, who: Option<&Id>) -> Res<Unit> {
        if let Some(id) = who
            && let Some((_, _, reserved)) = self.share_of(id)?
        {
            let used = self.reserved_used.entry(*id).or_insert(0);
            if *used < reserved {
                *used += 1;
                self.dirty.insert(*id);
                return Ok(Unit::Reserved);
            }
        }
        if self.shared_outer_used < SHARED_OUTER {
            self.shared_outer_used += 1;
            return Ok(Unit::Shared);
        }
        Ok(Unit::None)
    }

    /// Saves the in-memory outer counts if a minute has passed since the last save.
    pub fn tick(&mut self, now_ms: i64) -> Res<bool> {
        if now_ms - self.saved_ms >= OUTER_SAVE_EVERY_MS {
            self.save_outer(now_ms)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Also done at shutdown.
    pub fn save_outer(&mut self, now_ms: i64) -> Res<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE epoch_state SET shared_outer_used=?1, outer_saved_ms=?2 WHERE id=1",
            params![self.shared_outer_used, now_ms],
        )?;
        for id in self.dirty.drain() {
            tx.execute(
                "UPDATE epoch_shares SET reserved_outer_used=?1 WHERE identity=?2",
                params![self.reserved_used[&id], id.as_slice()],
            )?;
        }
        tx.commit()?;
        self.saved_ms = now_ms;
        Ok(())
    }

    pub fn shared_outer_left(&self) -> i64 {
        SHARED_OUTER - self.shared_outer_used
    }
    pub fn reserved_left(&self, id: &Id) -> Res<i64> {
        Ok(match self.share_of(id)? {
            Some((_, _, r)) => r - self.reserved_used.get(id).copied().unwrap_or(0),
            None => 0,
        })
    }
    /// Test hook: leave exactly `n` shared outer tries.
    pub fn set_shared_outer_left(&mut self, n: i64) {
        self.shared_outer_used = SHARED_OUTER - n;
    }
    pub fn served(&self) -> &[Id] {
        &self.served
    }
    pub fn total_reserved(&self) -> Res<i64> {
        self.conn.query_row(
            "SELECT COALESCE(SUM(reserved_outer),0) FROM epoch_shares",
            [],
            |r| r.get(0),
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct BatchOutcome {
    pub trials: i64,
    pub opened: i64,
    /// At least one piece opened: kept and ACKed. Otherwise handled as not for this phone, ACKed.
    pub kept: bool,
    pub ack: bool,
}

/// A batch matched only through its directory: before the ACK, one unit per trial, up to the
/// 32-trial ceiling, while units last. `candidates[i]` is (identity the key belongs to, whether
/// the trial would open).
pub fn directory_batch(gate: &mut Gate, candidates: &[(Option<Id>, bool)]) -> Res<BatchOutcome> {
    let (mut trials, mut opened) = (0, 0);
    for (who, opens) in candidates {
        if trials >= BATCH_TRIAL_CEILING {
            break;
        }
        if gate.take_outer(who.as_ref())? == Unit::None {
            break;
        }
        trials += 1;
        if *opens {
            opened += 1;
        }
    }
    Ok(BatchOutcome {
        trials,
        opened,
        kept: opened > 0,
        ack: true,
    })
}

// ---------------------------------------------------------------------------------------------
// The carrier store (B11)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub carrier_rows: i64,
    pub carrier_bytes: i64,
    pub own_rows: i64,
    pub own_bytes: i64,
}

impl Limits {
    /// 10,000 envelopes and 64 MB; own quota 1,000 rows and 32 MB.
    /// Decimal units (owner decision, 29 November 2026): 64 MB is 64,000,000 bytes and 32 MB is
    /// 32,000,000 bytes.
    pub const REAL: Limits = Limits {
        carrier_rows: 10_000,
        carrier_bytes: 64_000_000,
        own_rows: 1_000,
        own_bytes: 32_000_000,
    };
}

pub const KIND_TRANSFERABLE: i64 = 1;
pub const KIND_OWN_ONLY: i64 = 2;

pub type Owner = (i64, Vec<u8>);

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Arrival {
    Class1Last,
    Split,
    GroupLast,
}

#[derive(Debug, PartialEq, Eq, Clone, PartialOrd, Ord)]
pub enum Kept {
    Nothing,
    Carrier,
    Own,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub ack: bool,
    pub kept: Kept,
    pub evicted: Vec<Vec<u8>>,
    pub promoted: bool,
    pub refused: bool,
}

/// The real bytes of the envelope being admitted (stage 5b). Without one, rows get a zero-filled
/// body and one copy, as the gate 6 tests expect.
#[derive(Clone)]
pub struct Payload {
    pub body: Vec<u8>,
    pub starting: i64,
    /// The copies this row holds: the number given in a split, or 1 for a last copy.
    pub copies: i64,
    pub last_copy: bool,
    pub stamp: Option<[u8; 8]>,
}

pub struct Carrier {
    pub conn: Connection,
    pub limits: Limits,
    payload: std::cell::RefCell<Option<Payload>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Counters {
    pub carrier_rows: i64,
    pub carrier_bytes: i64,
    pub own_rows: i64,
    pub own_bytes: i64,
}

impl Carrier {
    /// `conn` was opened with `yap_sqlcipher::CARRIER_SQL` as its schema.
    pub fn create(conn: Connection, limits: Limits) -> Res<Carrier> {
        conn.execute(
            "INSERT OR IGNORE INTO carrier_counters VALUES(1,0,0,0,0)",
            [],
        )?;
        Ok(Carrier {
            conn,
            limits,
            payload: Default::default(),
        })
    }

    pub fn reopened(conn: Connection, limits: Limits) -> Carrier {
        Carrier {
            conn,
            limits,
            payload: Default::default(),
        }
    }

    pub fn counters(&self) -> Res<Counters> {
        self.conn.query_row(
            "SELECT carrier_rows,carrier_bytes,own_rows,own_bytes FROM carrier_counters WHERE id=1",
            [],
            |r| {
                Ok(Counters {
                    carrier_rows: r.get(0)?,
                    carrier_bytes: r.get(1)?,
                    own_rows: r.get(2)?,
                    own_bytes: r.get(3)?,
                })
            },
        )
    }

    fn counted(&self) -> Res<Counters> {
        let one = |kind: i64| -> Res<(i64, i64)> {
            self.conn.query_row(
                "SELECT COUNT(*), COALESCE(SUM(bytes),0) FROM carrier_state WHERE kind=?1",
                params![kind],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        };
        let (cr, cb) = one(KIND_TRANSFERABLE)?;
        let (or, ob) = one(KIND_OWN_ONLY)?;
        Ok(Counters {
            carrier_rows: cr,
            carrier_bytes: cb,
            own_rows: or,
            own_bytes: ob,
        })
    }

    /// The counters are recounted from the rows at start. Returns true if they had to be corrected.
    pub fn recount(&self) -> Res<bool> {
        let (have, want) = (self.counters()?, self.counted()?);
        if have == want {
            return Ok(false);
        }
        self.conn.execute(
            "UPDATE carrier_counters SET carrier_rows=?1,carrier_bytes=?2,own_rows=?3,own_bytes=?4 WHERE id=1",
            params![want.carrier_rows, want.carrier_bytes, want.own_rows, want.own_bytes],
        )?;
        Ok(true)
    }

    pub fn has(&self, key: &[u8]) -> Res<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM carrier_state WHERE relay_key=?1",
                params![key],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn kind_of(&self, key: &[u8]) -> Res<Option<i64>> {
        self.conn
            .query_row(
                "SELECT kind FROM carrier_state WHERE relay_key=?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
    }

    /// Keys that may be offered onward: transferable rows only, in (accepted_ms, relay_key) order.
    /// An own-only row is never offered.
    pub fn offerable(&self) -> Res<Vec<Vec<u8>>> {
        let mut q = self.conn.prepare(
            "SELECT relay_key FROM carrier_state WHERE kind=1 ORDER BY accepted_ms, relay_key",
        )?;
        q.query_map([], |r| r.get(0))?.collect()
    }

    /// What this phone would WANT out of a peer's offer: the keys it does not already hold.
    pub fn want(&self, offered: &[Vec<u8>]) -> Res<Vec<bool>> {
        offered.iter().map(|k| Ok(!self.has(k)?)).collect()
    }

    /// Ordinary eviction for a stranger's row: oldest (accepted_ms, relay_key) first, kind 1 only.
    fn make_room(&self, len: i64) -> Res<Vec<Vec<u8>>> {
        let mut evicted = vec![];
        loop {
            let c = self.counters()?;
            if c.carrier_rows < self.limits.carrier_rows
                && c.carrier_bytes + len <= self.limits.carrier_bytes
            {
                return Ok(evicted);
            }
            let victim: Option<(Vec<u8>, i64)> = self
                .conn
                .query_row(
                    "SELECT relay_key,bytes FROM carrier_state WHERE kind=1 ORDER BY accepted_ms, relay_key LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((k, b)) = victim else {
                return Ok(evicted);
            };
            self.delete_row(&k)?;
            self.conn.execute(
                "UPDATE carrier_counters SET carrier_rows=carrier_rows-1, carrier_bytes=carrier_bytes-?1 WHERE id=1",
                params![b],
            )?;
            evicted.push(k);
        }
    }

    fn delete_row(&self, key: &[u8]) -> Res<()> {
        self.conn
            .execute("DELETE FROM carrier_state WHERE relay_key=?1", params![key])?;
        self.conn
            .execute("DELETE FROM carrier_rows WHERE relay_key=?1", params![key])?;
        Ok(())
    }

    /// The next admission stores this payload (the real envelope) instead of a placeholder.
    pub fn set_payload(&self, payload: Payload) {
        *self.payload.borrow_mut() = Some(payload);
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_row(
        &self,
        key: &[u8],
        class: i64,
        len: i64,
        now: i64,
        kind: i64,
        mark: bool,
        owner: Option<&Owner>,
    ) -> Res<()> {
        let payload = self.payload.borrow_mut().take();
        let (body, starting, copies, last) = match &payload {
            Some(p) => (p.body.clone(), p.starting, p.copies, p.last_copy as i64),
            None => (vec![0u8; len as usize], 1, 1, 1),
        };
        self.conn.execute(
            "INSERT INTO carrier_rows(relay_key,class,starting_copies,expires_ms,ciphertext) VALUES(?1,?2,?3,?4,?5)",
            params![key, class, starting, now + ENVELOPE_LIFE_MS, body],
        )?;
        self.conn.execute(
            "INSERT INTO carrier_state(relay_key,kind,copies_available,copies_spent,last_copy,accepted_ms,own_mark,\
             own_owner_kind,own_owner_id,bytes) VALUES(?1,?2,?8,0,?9,?3,?4,?5,?6,?7)",
            params![key, kind, now, mark as i64, owner.map(|o| o.0), owner.map(|o| o.1.clone()), len, copies, last],
        )?;
        if let Some(stamp) = payload.and_then(|p| p.stamp) {
            self.conn.execute(
                "INSERT OR REPLACE INTO carrier_stamps(relay_key,stamp) VALUES(?1,?2)",
                params![key, stamp.as_slice()],
            )?;
        }
        let (col_rows, col_bytes) = if kind == KIND_OWN_ONLY {
            ("own_rows", "own_bytes")
        } else {
            ("carrier_rows", "carrier_bytes")
        };
        self.conn.execute(
            &format!("UPDATE carrier_counters SET {col_rows}={col_rows}+1, {col_bytes}={col_bytes}+?1 WHERE id=1"),
            params![len],
        )?;
        Ok(())
    }

    /// A transferable row through ordinary carrier admission (oldest evicted if full).
    /// Every admission is one carrier transaction.
    pub fn admit_transferable(
        &self,
        key: &[u8],
        class: i64,
        len: i64,
        now: i64,
        mark: Option<&Owner>,
    ) -> Res<Option<Vec<Vec<u8>>>> {
        let tx = self.conn.unchecked_transaction()?;
        if self.has(key)? {
            return Ok(None);
        }
        let evicted = self.make_room(len)?;
        self.insert_row(
            key,
            class,
            len,
            now,
            KIND_TRANSFERABLE,
            mark.is_some(),
            mark,
        )?;
        tx.commit()?;
        Ok(Some(evicted))
    }

    /// An own-only row. `Ok(false)` means the own quota is full: dropped (and ACKed by the caller).
    /// It never touches carrier rows or carrier eviction.
    pub fn admit_own_only(
        &self,
        key: &[u8],
        class: i64,
        len: i64,
        now: i64,
        owner: &Owner,
    ) -> Res<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let c = self.counters()?;
        if self.has(key)?
            || c.own_rows >= self.limits.own_rows
            || c.own_bytes + len > self.limits.own_bytes
        {
            return Ok(false);
        }
        self.insert_row(key, class, len, now, KIND_OWN_ONLY, true, Some(owner))?;
        tx.commit()?;
        Ok(true)
    }

    /// Promotion: a split allocation arrives for an envelope held as an own-only row. It goes
    /// through ordinary carrier admission as for a stranger (arrival time as acceptance time,
    /// usual eviction), and if admitted leaves the own quota in the same commit.
    pub fn promote(&self, key: &[u8], now: i64) -> Res<Option<Vec<Vec<u8>>>> {
        let tx = self.conn.unchecked_transaction()?;
        let Some(bytes): Option<i64> = self
            .conn
            .query_row(
                "SELECT bytes FROM carrier_state WHERE relay_key=?1 AND kind=2",
                params![key],
                |r| r.get(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let evicted = self.make_room(bytes)?;
        self.conn.execute(
            "UPDATE carrier_state SET kind=1, accepted_ms=?2 WHERE relay_key=?1",
            params![key, now],
        )?;
        self.conn.execute(
            "UPDATE carrier_counters SET own_rows=own_rows-1, own_bytes=own_bytes-?1, \
             carrier_rows=carrier_rows+1, carrier_bytes=carrier_bytes+?1 WHERE id=1",
            params![bytes],
        )?;
        tx.commit()?;
        Ok(Some(evicted))
    }

    /// Local delivery committed: an own-only row and its charge go; a marked transferable row
    /// only loses its mark. OPEN: the proposal states the own-only case only.
    pub fn finish_own(&self, key: &[u8]) -> Res<()> {
        let tx = self.conn.unchecked_transaction()?;
        match self.kind_of(key)? {
            Some(KIND_OWN_ONLY) => self.remove_with_charge(key)?,
            Some(_) => {
                self.conn.execute(
                    "UPDATE carrier_state SET own_mark=0 WHERE relay_key=?1",
                    params![key],
                )?;
            }
            None => {}
        }
        tx.commit()
    }

    fn remove_with_charge(&self, key: &[u8]) -> Res<()> {
        let Some((kind, bytes)): Option<(i64, i64)> = self
            .conn
            .query_row(
                "SELECT kind,bytes FROM carrier_state WHERE relay_key=?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
        else {
            return Ok(());
        };
        self.delete_row(key)?;
        let (cr, cb) = if kind == KIND_OWN_ONLY {
            ("own_rows", "own_bytes")
        } else {
            ("carrier_rows", "carrier_bytes")
        };
        self.conn.execute(
            &format!("UPDATE carrier_counters SET {cr}={cr}-1, {cb}={cb}-?1 WHERE id=1"),
            params![bytes],
        )?;
        Ok(())
    }

    /// Expiry: a row ends at exactly creation + 24 hours.
    pub fn expire(&self, now: i64) -> Res<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let keys: Vec<Vec<u8>> = {
            let mut q = self
                .conn
                .prepare("SELECT relay_key FROM carrier_rows WHERE expires_ms<=?1")?;
            q.query_map(params![now], |r| r.get(0))?
                .collect::<Res<_>>()?
        };
        for k in &keys {
            self.remove_with_charge(k)?;
        }
        tx.commit()?;
        Ok(keys.len())
    }

    /// Contact removed or group left: own-only rows go with their charge in the own counter,
    /// marked transferable rows with theirs in the carrier counters.
    pub fn retire_owner(&self, owner: &Owner) -> Res<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let keys: Vec<Vec<u8>> = {
            let mut q = self.conn.prepare(
                "SELECT relay_key FROM carrier_state WHERE own_owner_kind=?1 AND own_owner_id=?2",
            )?;
            q.query_map(params![owner.0, owner.1], |r| r.get(0))?
                .collect::<Res<_>>()?
        };
        for k in &keys {
            self.remove_with_charge(k)?;
        }
        tx.commit()?;
        Ok(keys.len())
    }
}

/// Physical free space at the moment of arrival, and the strict switch.
#[derive(Debug, Clone, Copy)]
pub struct Env {
    pub free_bytes: u64,
    /// "Refuse all messages when storage is nearly full".
    pub refuse_when_full: bool,
}

/// Mesh frames. The switch refuses ordinary envelope intake (frames 4 and 9) only.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Frame {
    Envelope4,
    Envelope9,
    Hello,
    Keepalive,
    Probe,
    QrPairing,
}

/// Whether the switch lets a frame through to ordinary intake. The others keep their own rules.
pub fn intake_allowed(env: &Env, frame: Frame) -> bool {
    !(env.refuse_when_full && matches!(frame, Frame::Envelope4 | Frame::Envelope9))
}

/// One phone: endpoint store (work records), carrier store.
pub struct Phone {
    pub endpoint: Connection,
    pub carrier: Carrier,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Observed {
    pub ack: bool,
    pub offerable: Vec<Vec<u8>>,
    pub want_of_offerable: Vec<bool>,
    pub counters: (i64, i64),
}

impl Phone {
    /// `endpoint` was opened with `yap_sqlcipher::ENDPOINT_SQL` as its schema.
    pub fn new(endpoint: Connection, carrier: Carrier) -> Res<Phone> {
        Ok(Phone { endpoint, carrier })
    }

    pub fn work_count(&self) -> Res<i64> {
        self.endpoint
            .query_row("SELECT COUNT(*) FROM work_records", [], |r| r.get(0))
    }

    /// An envelope arrives. The ACK never depends on recognition, the budget or the work queue.
    /// Custody depends on recognition only below the carrier line (the recognition exception);
    /// above it the ordinary carrier rules apply, plus a one-to-one last copy that only a
    /// recognising phone keeps (in the own quota).
    #[allow(clippy::too_many_arguments)]
    pub fn receive(
        &self,
        frame: Frame,
        arrival: Arrival,
        key: &[u8],
        len: i64,
        recognised: Option<&Owner>,
        env: &Env,
        now: i64,
    ) -> Res<Outcome> {
        let mut out = Outcome {
            ack: true,
            kept: Kept::Nothing,
            evicted: vec![],
            promoted: false,
            refused: false,
        };
        if !intake_allowed(env, frame) {
            // OPEN: what a refused envelope looks like on the wire is not stated here.
            out.ack = false;
            out.refused = true;
            return Ok(out);
        }
        let class = if arrival == Arrival::GroupLast { 2 } else { 1 };
        let low = env.free_bytes < CARRIER_LINE;
        let held = self.carrier.kind_of(key)?;
        if low {
            // Below the carrier line carrying for others is off. Recognised: own-only row,
            // whatever its class, never offered onward. Not recognised: not kept, ACKed.
            if let (Some(owner), None) = (recognised, held) {
                if self.carrier.admit_own_only(key, class, len, now, owner)? {
                    out.kept = Kept::Own;
                }
            } else if held == Some(KIND_OWN_ONLY) {
                out.kept = Kept::Own; // stays own-only; no promotion below the line
            } else if held == Some(KIND_TRANSFERABLE) {
                out.kept = Kept::Carrier;
            }
        } else {
            match (arrival, held) {
                (Arrival::Split, Some(KIND_OWN_ONLY)) => {
                    if let Some(ev) = self.carrier.promote(key, now)? {
                        out.promoted = true;
                        out.evicted = ev;
                    }
                    out.kept = Kept::Carrier;
                }
                (_, Some(KIND_TRANSFERABLE)) => out.kept = Kept::Carrier,
                (_, Some(_)) => out.kept = Kept::Own,
                (Arrival::Class1Last, None) => {
                    // A stranger drops it. Only a recognising phone keeps it, in the own quota.
                    if let Some(owner) = recognised
                        && self.carrier.admit_own_only(key, class, len, now, owner)?
                    {
                        out.kept = Kept::Own;
                    }
                }
                (Arrival::GroupLast, None) if recognised.is_none() => {
                    // A stranger drops a group last copy; only a member keeps it.
                }
                (_, None) => {
                    if let Some(ev) = self
                        .carrier
                        .admit_transferable(key, class, len, now, recognised)?
                    {
                        out.evicted = ev;
                        out.kept = Kept::Carrier;
                    }
                }
            }
        }
        // After the ACK: a work record for an own-marked row, if a slot is free (cap 2,000).
        if out.kept != Kept::Nothing && recognised.is_some() && self.work_count()? < WORK_CAP {
            self.endpoint.execute(
                "INSERT OR IGNORE INTO work_records(relay_key,state,created_ms) VALUES(?1,1,?2)",
                params![key, now],
            )?;
        }
        Ok(out)
    }

    /// What another phone could see: the ACK, what is offered onward, and the WANT for that.
    pub fn observe(&self, ack: bool) -> Res<Observed> {
        let offerable = self.carrier.offerable()?;
        let want_of_offerable = self.carrier.want(&offerable)?;
        let c = self.carrier.counters()?;
        Ok(Observed {
            ack,
            offerable,
            want_of_offerable,
            counters: (c.carrier_rows, c.carrier_bytes),
        })
    }

    /// Start-up: recount the carrier, delete work records whose row is gone, then give own-marked
    /// rows without one a work record, oldest acceptance first, at most 128 per transaction and
    /// 2,000 live. Returns (batches committed, records created).
    pub fn startup_reconcile(&self) -> Res<(usize, usize)> {
        self.carrier.recount()?;
        let stale: Vec<Vec<u8>> = {
            let mut q = self
                .endpoint
                .prepare("SELECT relay_key FROM work_records")?;
            q.query_map([], |r| r.get(0))?.collect::<Res<_>>()?
        };
        for k in stale {
            if !self.carrier.has(&k)? {
                self.endpoint
                    .execute("DELETE FROM work_records WHERE relay_key=?1", params![k])?;
            }
        }
        let missing: Vec<(Vec<u8>, i64)> = {
            let mut q = self
                .carrier
                .conn
                .prepare("SELECT relay_key,accepted_ms FROM carrier_state WHERE own_mark=1 ORDER BY accepted_ms,relay_key")?;
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Res<_>>()?
        };
        let (mut batches, mut made) = (0, 0);
        let mut todo = vec![];
        for (k, t) in missing {
            let has: bool = self
                .endpoint
                .query_row(
                    "SELECT 1 FROM work_records WHERE relay_key=?1",
                    params![k],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if !has {
                todo.push((k, t));
            }
        }
        for chunk in todo.chunks(WORK_BATCH as usize) {
            let room = WORK_CAP - self.work_count()?;
            if room <= 0 {
                break;
            }
            let tx = self.endpoint.unchecked_transaction()?;
            for (k, t) in chunk.iter().take(room as usize) {
                tx.execute(
                    "INSERT INTO work_records(relay_key,state,created_ms) VALUES(?1,1,?2)",
                    params![k, t],
                )?;
                made += 1;
            }
            tx.commit()?;
            batches += 1;
        }
        Ok((batches, made))
    }
}
