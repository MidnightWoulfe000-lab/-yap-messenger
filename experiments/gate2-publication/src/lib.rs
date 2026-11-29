//! Gate 2 slice 6: publishing or cancelling a saved join request (twenty-fourth review B2).
//!
//! Stand-ins: the group event log is a plain `group_events` table (encoded events in arrival
//! order, parents first) rather than the real storage, and the `join_requests` table is created
//! here from storage-schema-v1 §2.11a. The sponsor's `Identity` is passed in for signing.
//! Nothing here is linked into the app.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use yap_groups::{Body, Event, GroupId, Hash, Identity, JoinRequest, Log, MemberKey, Settings};

pub const ATTEMPT_MS: u64 = 10 * 60 * 1000;
pub const EVIDENCE_MS: u64 = 24 * 60 * 60 * 1000;

pub const PENDING: i64 = 0;
pub const PUBLISHED: i64 = 1;
pub const CANCELLED: i64 = 2;

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS join_requests(
  group_id BLOB, candidate BLOB, attempt_id BLOB, request BLOB, request_ver INTEGER,
  state INTEGER, created_ms INTEGER, deadline_ms INTEGER, evidence_until_ms INTEGER,
  PRIMARY KEY (group_id, candidate, attempt_id)) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS join_requests_evidence ON join_requests(evidence_until_ms);
CREATE TABLE IF NOT EXISTS group_events(seq INTEGER PRIMARY KEY, hash BLOB UNIQUE, bytes BLOB) STRICT;
";

pub type Key = (GroupId, MemberKey, [u8; 16]);

#[derive(Debug)]
pub enum Err {
    /// An injected crash: the transaction was dropped, nothing after this point ran.
    Crash,
    Db(rusqlite::Error),
    Groups(yap_groups::Error),
    Msg(&'static str),
}
impl From<rusqlite::Error> for Err {
    fn from(e: rusqlite::Error) -> Self {
        Err::Db(e)
    }
}
impl From<yap_groups::Error> for Err {
    fn from(e: yap_groups::Error) -> Self {
        Err::Groups(e)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    BeforeTransaction,
    AfterRecheck,
    AfterEventWrite,
    AfterStateWrite,
    BeforeCommit,
    AfterCommit,
}
pub const ALL_STEPS: [Step; 6] = [
    Step::BeforeTransaction,
    Step::AfterRecheck,
    Step::AfterEventWrite,
    Step::AfterStateWrite,
    Step::BeforeCommit,
    Step::AfterCommit,
];

/// Called at each step. Returning `Err(Err::Crash)` simulates the process dying there.
/// The current time in milliseconds, read when the check runs.
pub type Clock<'a> = &'a mut dyn FnMut() -> u64;

pub type Hook<'a> = &'a mut dyn FnMut(Step) -> Result<(), Err>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    Expired,
    NoAuthority,
    NotGovernanceValid,
    BadRequest,
}

#[derive(PartialEq, Eq, Debug)]
pub enum Outcome {
    Published(Hash),
    Cancelled(Why),
    /// Nothing changed: no such request, or it is already terminal (state given).
    Refused(Option<i64>),
}

/// The temporary-origin byte of a `Genesis` (group §5a item 4): `0` ordinary, `1` temporary.
/// groups/ has no such field today, so the rule below is checked in this layer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    Ordinary,
    Temporary,
}

/// Where the authority and deadline check runs. `Outside` exists only so a test can show that
/// the invariants catch it; the real path is `Inside`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Recheck {
    Inside,
    Outside,
}

pub fn create_tables(conn: &Connection) -> Result<(), Err> {
    conn.execute_batch(SCHEMA)?;
    Ok(())
}

fn request_bytes(r: &JoinRequest) -> Vec<u8> {
    let mut v = Vec::with_capacity(112);
    v.extend_from_slice(&r.group.0);
    v.extend_from_slice(&r.candidate.0);
    v.extend_from_slice(&r.signature);
    v
}
fn request_from(b: &[u8]) -> Option<JoinRequest> {
    if b.len() != 112 {
        return None;
    }
    Some(JoinRequest {
        group: GroupId(b[..16].try_into().ok()?),
        candidate: MemberKey(b[16..48].try_into().ok()?),
        signature: b[48..].try_into().ok()?,
    })
}

/// Stand-in for the log's own storage: append an event row (used by set-up and by publication).
pub fn persist_event(conn: &Connection, e: &Event) -> Result<(), Err> {
    conn.execute(
        "INSERT OR IGNORE INTO group_events(hash, bytes) VALUES (?1, ?2)",
        params![e.hash().to_vec(), e.encode()],
    )?;
    Ok(())
}
pub fn event_count(conn: &Connection) -> Result<i64, Err> {
    Ok(conn.query_row("SELECT count(*) FROM group_events", [], |r| r.get(0))?)
}
fn load_log(conn: &Connection, group: GroupId) -> Result<Log, Err> {
    let mut log = Log::new(group);
    let mut st = conn.prepare("SELECT bytes FROM group_events ORDER BY seq")?;
    for bytes in st.query_map([], |r| r.get::<_, Vec<u8>>(0))? {
        log.insert(Event::decode(&bytes?)?)?;
    }
    Ok(log)
}

/// Saves a verified request. Any other pending attempt by the same candidate for the group is
/// cancelled in the same transaction (its bytes deleted, its evidence window kept).
/// Returns how many were cancelled.
pub fn save_request(
    conn: &mut Connection,
    attempt: [u8; 16],
    request: &JoinRequest,
    now: u64,
) -> Result<usize, Err> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (g, c) = (request.group.0.to_vec(), request.candidate.0.to_vec());
    let n = tx.execute(
        "UPDATE join_requests SET state=?1, request=x'' WHERE group_id=?2 AND candidate=?3 AND state=?4 AND attempt_id<>?5",
        params![CANCELLED, g, c, PENDING, attempt.to_vec()],
    )?;
    tx.execute(
        "INSERT INTO join_requests VALUES (?1,?2,?3,?4,1,?5,?6,?7,?8)",
        params![
            g,
            c,
            attempt.to_vec(),
            request_bytes(request),
            PENDING,
            now as i64,
            (now + ATTEMPT_MS) as i64,
            (now + ATTEMPT_MS + EVIDENCE_MS) as i64
        ],
    )?;
    tx.commit()?;
    Ok(n)
}

/// Cancels every pending request whose deadline has been reached (`now >= deadline`).
pub fn expire(conn: &mut Connection, now: u64) -> Result<usize, Err> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let n = tx.execute(
        "UPDATE join_requests SET state=?1, request=x'' WHERE state=?2 AND deadline_ms<=?3",
        params![CANCELLED, PENDING, now as i64],
    )?;
    tx.commit()?;
    Ok(n)
}

/// Deletes evidence rows that are no longer alive (`now >= evidence_until`).
pub fn sweep_evidence(conn: &mut Connection, now: u64) -> Result<usize, Err> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let n = tx.execute(
        "DELETE FROM join_requests WHERE evidence_until_ms<=?1",
        params![now as i64],
    )?;
    tx.commit()?;
    Ok(n)
}

/// The state of a request while its evidence is alive (`now < evidence_until`).
pub fn evidence(conn: &Connection, key: &Key, now: u64) -> Result<Option<i64>, Err> {
    Ok(conn
        .query_row(
            "SELECT state FROM join_requests WHERE group_id=?1 AND candidate=?2 AND attempt_id=?3 AND evidence_until_ms>?4",
            params![key.0.0.to_vec(), key.1.0.to_vec(), key.2.to_vec(), now as i64],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn saved_bytes(conn: &Connection, key: &Key) -> Result<Option<Vec<u8>>, Err> {
    Ok(conn
        .query_row(
            "SELECT request FROM join_requests WHERE group_id=?1 AND candidate=?2 AND attempt_id=?3",
            params![key.0.0.to_vec(), key.1.0.to_vec(), key.2.to_vec()],
            |r| r.get(0),
        )
        .optional()?)
}

enum Decision {
    Refuse(Option<i64>),
    Cancel(Why),
    Publish(Box<Event>),
}

/// The authority and deadline recheck. Reads only from `conn` (the store) and `now`.
fn decide(
    conn: &Connection,
    key: &Key,
    sponsor: &Identity,
    settings: Option<&Settings>,
    origin: Origin,
    now: u64,
) -> Result<Decision, Err> {
    let row: Option<(i64, i64, Vec<u8>)> = conn
        .query_row(
            "SELECT state, deadline_ms, request FROM join_requests WHERE group_id=?1 AND candidate=?2 AND attempt_id=?3",
            params![key.0.0.to_vec(), key.1.0.to_vec(), key.2.to_vec()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((state, deadline, bytes)) = row else {
        return Ok(Decision::Refuse(None));
    };
    if state != PENDING {
        return Ok(Decision::Refuse(Some(state)));
    }
    if now as i64 >= deadline {
        return Ok(Decision::Cancel(Why::Expired));
    }
    let Some(req) =
        request_from(&bytes).filter(|r| r.verify() && r.group == key.0 && r.candidate == key.1)
    else {
        return Ok(Decision::Cancel(Why::BadRequest));
    };
    // Dry run on a copy: Log::insert may return a hash for an event it has marked invalid.
    let mut log = load_log(conn, key.0)?;
    if log.genesis().is_none() {
        let settings = settings.ok_or(Err::Msg("Genesis needs the group settings"))?;
        // Owner decision, 29 November 2026: an ordinary group cannot start as a collective.
        if origin == Origin::Ordinary && settings.rejection_review {
            return Ok(Decision::Cancel(Why::NotGovernanceValid));
        }
        let ev = Event::create(
            sponsor,
            key.0,
            vec![],
            Body::Genesis {
                settings: *settings,
                second: req,
            },
        )?;
        return Ok(match log.insert(ev.clone()) {
            Ok(h) if log.genesis() == Some(h) => Decision::Publish(Box::new(ev)),
            _ => Decision::Cancel(Why::NotGovernanceValid),
        });
    }
    if !log.state()?.is_active(&sponsor.key()) {
        return Ok(Decision::Cancel(Why::NoAuthority));
    }
    let mut parents = log.heads();
    parents.truncate(yap_groups::event::MAX_PARENTS);
    let ev = Event::create(sponsor, key.0, parents, Body::Propose { request: req })?;
    Ok(match log.insert(ev.clone()) {
        Ok(h) if log.is_valid(&h) == Some(true) => Decision::Publish(Box::new(ev)),
        _ => Decision::Cancel(Why::NotGovernanceValid),
    })
}

fn finish(tx: Transaction<'_>, hook: Hook<'_>) -> Result<(), Err> {
    hook(Step::AfterStateWrite)?;
    hook(Step::BeforeCommit)?;
    tx.commit()?;
    hook(Step::AfterCommit)
}

/// Publishes the follow-on event, or cancels the job. The authority and deadline are decided
/// inside the transaction that also writes the event, the state and the evidence.
pub fn publish(
    conn: &mut Connection,
    key: &Key,
    sponsor: &Identity,
    settings: Option<&Settings>,
    clock: Clock<'_>,
    hook: Hook<'_>,
) -> Result<Outcome, Err> {
    publish_with(
        conn,
        key,
        sponsor,
        settings,
        clock,
        Origin::Ordinary,
        Recheck::Inside,
        hook,
    )
}

/// Like [`publish`] for a `Genesis` with an explicit temporary-origin byte.
pub fn publish_genesis(
    conn: &mut Connection,
    key: &Key,
    sponsor: &Identity,
    settings: &Settings,
    origin: Origin,
    clock: Clock<'_>,
    hook: Hook<'_>,
) -> Result<Outcome, Err> {
    publish_with(
        conn,
        key,
        sponsor,
        Some(settings),
        clock,
        origin,
        Recheck::Inside,
        hook,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn publish_with(
    conn: &mut Connection,
    key: &Key,
    sponsor: &Identity,
    settings: Option<&Settings>,
    clock: Clock<'_>,
    origin: Origin,
    placement: Recheck,
    hook: Hook<'_>,
) -> Result<Outcome, Err> {
    // Outside: decide first, then the world may change before the transaction starts.
    let early = if placement == Recheck::Outside {
        let now = clock();
        Some(decide(conn, key, sponsor, settings, origin, now)?)
    } else {
        None
    };
    hook(Step::BeforeTransaction)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let decision = match early {
        Some(d) => d,
        None => {
            let now = clock();
            decide(&tx, key, sponsor, settings, origin, now)?
        }
    };
    hook(Step::AfterRecheck)?;
    let kg = (key.0.0.to_vec(), key.1.0.to_vec(), key.2.to_vec());
    match decision {
        Decision::Refuse(s) => Ok(Outcome::Refused(s)),
        Decision::Cancel(why) => {
            tx.execute(
                "UPDATE join_requests SET state=?1, request=x'' WHERE group_id=?2 AND candidate=?3 AND attempt_id=?4 AND state=?5",
                params![CANCELLED, kg.0, kg.1, kg.2, PENDING],
            )?;
            finish(tx, hook)?;
            Ok(Outcome::Cancelled(why))
        }
        Decision::Publish(ev) => {
            persist_event(&tx, &ev)?;
            hook(Step::AfterEventWrite)?;
            tx.execute(
                "UPDATE join_requests SET state=?1, request=x'' WHERE group_id=?2 AND candidate=?3 AND attempt_id=?4 AND state=?5",
                params![PUBLISHED, kg.0, kg.1, kg.2, PENDING],
            )?;
            finish(tx, hook)?;
            Ok(Outcome::Published(ev.hash()))
        }
    }
}

/// Opens (or creates) the encrypted store with gate 1's settings and makes the tables.
pub fn open(path: &std::path::Path, key: &[u8; 32]) -> Result<Connection, Err> {
    let conn = if path.exists() {
        yap_sqlcipher_store::reopen(path, key)?
    } else {
        yap_sqlcipher_store::open(path, key)?
    };
    create_tables(&conn)?;
    Ok(conn)
}
