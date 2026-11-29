use rusqlite::Connection;
use std::path::PathBuf;
use yap_gate2_publication::*;
use yap_groups::*;

const KEY: [u8; 32] = [0x42; 32];
const ATT: [u8; 16] = [9; 16];
const T0: u64 = 1_000_000;
const DEADLINE: u64 = T0 + ATTEMPT_MS;

fn id(n: u8) -> Identity {
    Identity::from_seed([n; 32])
}
fn gid() -> GroupId {
    GroupId([7; 16])
}
fn path(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("work")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p.join("s.db")
}
fn ok(_: Step) -> std::result::Result<(), Err> {
    Ok(())
}
fn key(c: &Identity, attempt: [u8; 16]) -> Key {
    (gid(), c.key(), attempt)
}
fn settings() -> Settings {
    Settings::new(1, true, false, true, false).unwrap()
}

/// A normal group: a (SuperAdmin), b (second founder), c (admitted member), all persisted.
fn world(name: &str) -> (PathBuf, Connection, Log) {
    let p = path(name);
    let conn = open(&p, &KEY).unwrap();
    let (a, b, c) = (id(1), id(2), id(3));
    let mut log = Log::new(gid());
    let genesis = Event::create(
        &a,
        gid(),
        vec![],
        Body::Genesis {
            settings: settings(),
            second: JoinRequest::sign(&b, gid()),
        },
    )
    .unwrap();
    log.insert(genesis).unwrap();
    let prop = log
        .append(
            &a,
            Body::Propose {
                request: JoinRequest::sign(&c, gid()),
            },
        )
        .unwrap();
    log.append(
        &b,
        Body::Approve {
            proposal: prop,
            age_ms: 1,
        },
    )
    .unwrap();
    let adm = log
        .append(
            &a,
            Body::Admit {
                proposal: prop,
                age_ms: 60_000,
                rejection_ages: vec![],
            },
        )
        .unwrap();
    assert_eq!(log.is_valid(&adm), Some(true));
    assert!(log.state().unwrap().is_active(&c.key()));
    for e in log.events() {
        persist_event(&conn, e).unwrap();
    }
    (p, conn, log)
}

fn remove_sponsor(conn: &Connection, log: &mut Log) {
    let h = log
        .append(
            &id(1),
            Body::AdminRemove {
                target: id(3).key(),
            },
        )
        .unwrap();
    assert_eq!(log.is_valid(&h), Some(true));
    persist_event(conn, log.get(&h).unwrap()).unwrap();
}

fn save(conn: &mut Connection, candidate: &Identity, attempt: [u8; 16], now: u64) {
    save_request(conn, attempt, &JoinRequest::sign(candidate, gid()), now).unwrap();
}

fn count_state(conn: &Connection, s: i64) -> i64 {
    conn.query_row(
        "SELECT count(*) FROM join_requests WHERE state=?1",
        [s],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn log_insert_alone_would_accept_an_event_from_a_removed_sponsor() {
    // The trap B2 names: a hash comes back, but the event is marked invalid.
    let (_p, _conn, log) = world("trap");
    let mut live = log.clone();
    remove_sponsor(&_conn, &mut live);
    let d = id(4);
    let ev = Event::create(
        &id(3),
        gid(),
        live.heads(),
        Body::Propose {
            request: JoinRequest::sign(&d, gid()),
        },
    )
    .unwrap();
    let h = live.insert(ev).expect("insert returns a hash");
    assert_eq!(live.is_valid(&h), Some(false));
    log.heads();
}

#[test]
fn a_saved_request_publishes_a_governance_valid_propose() {
    let (_p, mut conn, _log) = world("publishes");
    let (c, d) = (id(3), id(4));
    save(&mut conn, &d, ATT, T0);
    let before = event_count(&conn).unwrap();
    let out = publish(&mut conn, &key(&d, ATT), &c, None, &mut || T0 + 1, &mut ok).unwrap();
    let Outcome::Published(h) = out else {
        panic!("{out:?}")
    };
    assert_eq!(event_count(&conn).unwrap(), before + 1);
    // Rebuild from the store: the event is in the log and valid, and the saved bytes are gone.
    let mut log = Log::new(gid());
    let mut st = conn
        .prepare("SELECT bytes FROM group_events ORDER BY seq")
        .unwrap();
    for b in st.query_map([], |r| r.get::<_, Vec<u8>>(0)).unwrap() {
        log.insert(Event::decode(&b.unwrap()).unwrap()).unwrap();
    }
    assert_eq!(log.is_valid(&h), Some(true));
    drop(st);
    assert_eq!(saved_bytes(&conn, &key(&d, ATT)).unwrap().unwrap().len(), 0);
    assert_eq!(
        evidence(&conn, &key(&d, ATT), T0 + 2).unwrap(),
        Some(PUBLISHED)
    );
    // A second run is refused and writes nothing.
    let again = publish(&mut conn, &key(&d, ATT), &c, None, &mut || T0 + 3, &mut ok).unwrap();
    assert_eq!(again, Outcome::Refused(Some(PUBLISHED)));
    assert_eq!(event_count(&conn).unwrap(), before + 1);
}

#[test]
fn a_saved_request_publishes_genesis_with_the_request_as_second() {
    let p = path("genesis");
    let mut conn = open(&p, &KEY).unwrap();
    let (a, b) = (id(1), id(2));
    save(&mut conn, &b, ATT, T0);
    let out = publish(
        &mut conn,
        &key(&b, ATT),
        &a,
        Some(&settings()),
        &mut || T0 + 1,
        &mut ok,
    )
    .unwrap();
    assert!(matches!(out, Outcome::Published(_)), "{out:?}");
    assert_eq!(event_count(&conn).unwrap(), 1);
    // A second Genesis attempt (another attempt id) is not governance-valid.
    save(&mut conn, &b, [8; 16], T0 + 2);
    let out = publish(
        &mut conn,
        &key(&b, [8; 16]),
        &a,
        Some(&settings()),
        &mut || T0 + 3,
        &mut ok,
    )
    .unwrap();
    assert_eq!(out, Outcome::Cancelled(Why::NotGovernanceValid));
    assert_eq!(event_count(&conn).unwrap(), 1);
}

#[test]
fn sponsor_removed_before_publishing_cancels_and_deletes_bytes() {
    let (_p, mut conn, mut log) = world("removed");
    let (c, d) = (id(3), id(4));
    save(&mut conn, &d, ATT, T0);
    remove_sponsor(&conn, &mut log);
    let before = event_count(&conn).unwrap();
    let out = publish(&mut conn, &key(&d, ATT), &c, None, &mut || T0 + 1, &mut ok).unwrap();
    assert_eq!(out, Outcome::Cancelled(Why::NoAuthority));
    assert_eq!(event_count(&conn).unwrap(), before, "no event published");
    assert_eq!(saved_bytes(&conn, &key(&d, ATT)).unwrap().unwrap().len(), 0);
    assert_eq!(
        evidence(&conn, &key(&d, ATT), T0 + 2).unwrap(),
        Some(CANCELLED)
    );
    // Never published later.
    let again = publish(
        &mut conn,
        &key(&d, ATT),
        &id(1),
        None,
        &mut || T0 + 3,
        &mut ok,
    )
    .unwrap();
    assert_eq!(again, Outcome::Refused(Some(CANCELLED)));
}

#[test]
fn periods_are_end_exclusive() {
    let (_p, mut conn, _l) = world("exclusive");
    let (c, d) = (id(3), id(4));
    // Published at deadline - 1.
    save(&mut conn, &d, ATT, T0);
    let out = publish(
        &mut conn,
        &key(&d, ATT),
        &c,
        None,
        &mut || DEADLINE - 1,
        &mut ok,
    )
    .unwrap();
    assert!(matches!(out, Outcome::Published(_)));
    // Cancelled as expired at exactly the deadline.
    let e = id(5);
    save(&mut conn, &e, ATT, T0);
    let out = publish(
        &mut conn,
        &key(&e, ATT),
        &c,
        None,
        &mut || DEADLINE,
        &mut ok,
    )
    .unwrap();
    assert_eq!(out, Outcome::Cancelled(Why::Expired));
    // expire(): not at deadline - 1, yes at deadline.
    let f = id(6);
    save(&mut conn, &f, ATT, T0);
    assert_eq!(expire(&mut conn, DEADLINE - 1).unwrap(), 0);
    assert_eq!(count_state(&conn, PENDING), 1);
    assert_eq!(expire(&mut conn, DEADLINE).unwrap(), 1);
    assert_eq!(saved_bytes(&conn, &key(&f, ATT)).unwrap().unwrap().len(), 0);
    // Evidence alive at until - 1, gone at until; the sweep follows the same edge.
    let until = DEADLINE + EVIDENCE_MS;
    assert_eq!(
        evidence(&conn, &key(&f, ATT), until - 1).unwrap(),
        Some(CANCELLED)
    );
    assert_eq!(evidence(&conn, &key(&f, ATT), until).unwrap(), None);
    assert_eq!(sweep_evidence(&mut conn, until - 1).unwrap(), 0);
    assert_eq!(sweep_evidence(&mut conn, until).unwrap(), 3);
}

#[test]
fn replacement_cancels_the_old_job_and_keeps_its_evidence_window() {
    let (_p, mut conn, _l) = world("replace");
    let (c, d) = (id(3), id(4));
    save(&mut conn, &d, ATT, T0);
    let n = save_request(
        &mut conn,
        [10; 16],
        &JoinRequest::sign(&d, gid()),
        T0 + 60_000,
    )
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!(saved_bytes(&conn, &key(&d, ATT)).unwrap().unwrap().len(), 0);
    assert_eq!(
        evidence(&conn, &key(&d, ATT), DEADLINE + EVIDENCE_MS - 1).unwrap(),
        Some(CANCELLED)
    );
    assert_eq!(
        evidence(&conn, &key(&d, ATT), DEADLINE + EVIDENCE_MS).unwrap(),
        None
    );
    let before = event_count(&conn).unwrap();
    let old = publish(
        &mut conn,
        &key(&d, ATT),
        &c,
        None,
        &mut || T0 + 61_000,
        &mut ok,
    )
    .unwrap();
    assert_eq!(old, Outcome::Refused(Some(CANCELLED)));
    assert_eq!(event_count(&conn).unwrap(), before);
    let new = publish(
        &mut conn,
        &key(&d, [10; 16]),
        &c,
        None,
        &mut || T0 + 61_000,
        &mut ok,
    )
    .unwrap();
    assert!(matches!(new, Outcome::Published(_)));
    // Another candidate's pending job is untouched by a replacement.
    let e = id(5);
    save(&mut conn, &e, ATT, T0);
    save(&mut conn, &d, [11; 16], T0);
    assert_eq!(count_state(&conn, PENDING), 2);
}

/// Crash at `step`, restart, and say what the store looks like.
fn crash_then_restart(name: &str, step: Step, remove_first: bool) -> (Connection, Log, bool) {
    let (p, mut conn, mut log) = world(name);
    let (c, d) = (id(3), id(4));
    save(&mut conn, &d, ATT, T0);
    if remove_first {
        remove_sponsor(&conn, &mut log);
    }
    let mut hit = false;
    let r = publish(
        &mut conn,
        &key(&d, ATT),
        &c,
        None,
        &mut || T0 + 1,
        &mut |s| {
            if s == step {
                hit = true;
                Err(Err::Crash)
            } else {
                Ok(())
            }
        },
    );
    // Cancel path has no AfterEventWrite step.
    assert!(matches!(r, Err(Err::Crash)) || !hit, "{step:?} {r:?}");
    drop(conn);
    (open(&p, &KEY).unwrap(), log, hit)
}

#[test]
fn restart_before_and_after_each_commit_publish_path() {
    for step in ALL_STEPS {
        let (mut conn, log, hit) = crash_then_restart(&format!("pub-{step:?}"), step, false);
        assert!(hit);
        let (c, d) = (id(3), id(4));
        let base = log.len() as i64;
        let committed = step == Step::AfterCommit;
        if committed {
            assert_eq!(count_state(&conn, PUBLISHED), 1, "{step:?}");
            assert_eq!(event_count(&conn).unwrap(), base + 1);
            assert_eq!(saved_bytes(&conn, &key(&d, ATT)).unwrap().unwrap().len(), 0);
        } else {
            // Rolled back as one: still pending, bytes kept, no event.
            assert_eq!(count_state(&conn, PENDING), 1, "{step:?}");
            assert_eq!(event_count(&conn).unwrap(), base, "{step:?}");
            assert_eq!(
                saved_bytes(&conn, &key(&d, ATT)).unwrap().unwrap().len(),
                112
            );
        }
        // Resume: exactly one event ever, whichever side of the commit it died on.
        let out = publish(&mut conn, &key(&d, ATT), &c, None, &mut || T0 + 2, &mut ok).unwrap();
        if committed {
            assert_eq!(out, Outcome::Refused(Some(PUBLISHED)));
        } else {
            assert!(matches!(out, Outcome::Published(_)), "{step:?} {out:?}");
        }
        assert_eq!(event_count(&conn).unwrap(), base + 1, "{step:?}");
    }
}

#[test]
fn restart_before_and_after_each_commit_cancel_path() {
    for step in ALL_STEPS
        .into_iter()
        .filter(|s| *s != Step::AfterEventWrite)
    {
        let (mut conn, log, hit) = crash_then_restart(&format!("can-{step:?}"), step, true);
        assert!(hit);
        let (c, d) = (id(3), id(4));
        let base = log.len() as i64; // includes the removal event
        if step == Step::AfterCommit {
            assert_eq!(count_state(&conn, CANCELLED), 1);
            assert_eq!(saved_bytes(&conn, &key(&d, ATT)).unwrap().unwrap().len(), 0);
        } else {
            assert_eq!(count_state(&conn, PENDING), 1, "{step:?}");
            assert_eq!(
                saved_bytes(&conn, &key(&d, ATT)).unwrap().unwrap().len(),
                112
            );
        }
        let out = publish(&mut conn, &key(&d, ATT), &c, None, &mut || T0 + 2, &mut ok).unwrap();
        if step == Step::AfterCommit {
            assert_eq!(out, Outcome::Refused(Some(CANCELLED)));
        } else {
            assert_eq!(out, Outcome::Cancelled(Why::NoAuthority), "{step:?}");
        }
        assert_eq!(
            event_count(&conn).unwrap(),
            base,
            "nothing was published: {step:?}"
        );
        assert_eq!(count_state(&conn, CANCELLED), 1);
    }
}

#[test]
fn restart_after_expiry_and_replacement_commits() {
    let (p, mut conn, _l) = world("restart-expiry");
    let d = id(4);
    save(&mut conn, &d, ATT, T0);
    assert_eq!(expire(&mut conn, DEADLINE).unwrap(), 1);
    drop(conn);
    let mut conn = open(&p, &KEY).unwrap();
    assert_eq!(count_state(&conn, CANCELLED), 1);
    let out = publish(
        &mut conn,
        &key(&d, ATT),
        &id(3),
        None,
        &mut || DEADLINE + 1,
        &mut ok,
    )
    .unwrap();
    assert_eq!(out, Outcome::Refused(Some(CANCELLED)));
}

// ---- the recheck must sit inside the transaction ----------------------------------------

/// The world changes after the caller decided to publish but before the transaction begins:
/// another connection removes the sponsor, or the clock passes the deadline.
fn interfere(name: &str, placement: Recheck, expire_instead: bool) -> (Outcome, i64, i64) {
    let (p, mut conn, mut log) = world(name);
    let (c, d) = (id(3), id(4));
    save(&mut conn, &d, ATT, T0);
    let other = open(&p, &KEY).unwrap();
    let before_cell = std::cell::Cell::new(0);
    let now = std::cell::Cell::new(T0 + 1);
    let out = publish_with(
        &mut conn,
        &key(&d, ATT),
        &c,
        None,
        &mut || now.get(),
        Origin::Ordinary,
        placement,
        &mut |s| {
            if s == Step::BeforeTransaction {
                if expire_instead {
                    now.set(DEADLINE);
                } else {
                    remove_sponsor(&other, &mut log);
                }
                before_cell.set(event_count(&other).unwrap());
            }
            Ok(())
        },
    )
    .unwrap();
    let after = event_count(&conn).unwrap();
    (out, before_cell.get(), after)
}

#[test]
fn authority_is_rechecked_inside_the_transaction() {
    let (out, before, after) = interfere("inside-auth", Recheck::Inside, false);
    assert_eq!(out, Outcome::Cancelled(Why::NoAuthority));
    assert_eq!(after, before);
}

#[test]
fn deadline_is_rechecked_inside_the_transaction() {
    let (out, before, after) = interfere("inside-deadline", Recheck::Inside, true);
    assert_eq!(out, Outcome::Cancelled(Why::Expired));
    assert_eq!(after, before);
}

/// This is the test that fails if the recheck is moved outside: the same interference, with
/// the check done before the transaction, publishes an event from a removed sponsor.
#[test]
fn moving_the_recheck_outside_the_transaction_is_caught() {
    let (out, before, after) = interfere("outside-auth", Recheck::Outside, false);
    // The invariant the inside tests assert...
    let invariant_holds = out == Outcome::Cancelled(Why::NoAuthority) && after == before;
    // ...is broken by the outside placement, so those assertions would fail on it.
    assert!(
        !invariant_holds,
        "outside placement unexpectedly passed: {out:?}"
    );
    assert!(matches!(out, Outcome::Published(_)));
    let (out, _, _) = interfere("outside-deadline", Recheck::Outside, true);
    assert!(matches!(out, Outcome::Published(_)), "{out:?}");
}

fn genesis_with(name: &str, rejection_review: bool, origin: Origin) -> (Outcome, i64) {
    let mut conn = open(&path(name), &KEY).unwrap();
    let (a, b) = (id(1), id(2));
    save(&mut conn, &b, ATT, T0);
    let s = Settings::new(1, true, false, true, rejection_review).unwrap();
    let out = publish_genesis(
        &mut conn,
        &key(&b, ATT),
        &a,
        &s,
        origin,
        &mut || T0 + 1,
        &mut ok,
    )
    .unwrap();
    let n = event_count(&conn).unwrap();
    if !matches!(out, Outcome::Published(_)) {
        assert_eq!(count_state(&conn, CANCELLED), 1);
        assert_eq!(saved_bytes(&conn, &key(&b, ATT)).unwrap().unwrap().len(), 0);
    }
    (out, n)
}

#[test]
fn an_ordinary_genesis_as_a_collective_is_refused() {
    let (out, n) = genesis_with("g-ord-on", true, Origin::Ordinary);
    assert_eq!(out, Outcome::Cancelled(Why::NotGovernanceValid));
    assert_eq!(n, 0, "nothing published");
}

#[test]
fn an_ordinary_genesis_with_rejection_review_off_publishes() {
    let (out, n) = genesis_with("g-ord-off", false, Origin::Ordinary);
    assert!(matches!(out, Outcome::Published(_)), "{out:?}");
    assert_eq!(n, 1);
}

#[test]
fn a_temporary_genesis_as_a_collective_is_accepted() {
    let (out, n) = genesis_with("g-temp-on", true, Origin::Temporary);
    assert!(matches!(out, Outcome::Published(_)), "{out:?}");
    assert_eq!(n, 1);
}

#[test]
fn groups_itself_still_accepts_the_forbidden_case() {
    // Why the rule is checked in this layer: groups/ stores an ordinary-shaped Genesis with
    // rejection review on as valid. Needs a groups/ change at integration.
    let s = Settings::new(1, true, false, true, true).unwrap();
    let g = Event::create(
        &id(1),
        gid(),
        vec![],
        Body::Genesis {
            settings: s,
            second: JoinRequest::sign(&id(2), gid()),
        },
    )
    .unwrap();
    let mut log = Log::new(gid());
    let h = log.insert(g).unwrap();
    assert_eq!(log.is_valid(&h), Some(true));
}
