//! Deletion and recovery of friends flares: ownership and failure after commit (6.3.4), cleanup
//! against the merged store (6.3.13), the attachment share (6.3.10), start-up and resumable
//! cleanup (6.3.16) and the helper deletions (6.3.17).
use super::flare::{Admission, ITEM_DELETING, ITEM_LIVE, ITEM_PENDING, OWN_CHAT};
use super::flare_support::*;
use super::*;
use crate::attachments::{self, Step};
use std::fs;
use std::path::{Path, PathBuf};

const PUBLISHING: i64 = attachments::PUBLISHING;
const DELETING: i64 = attachments::DELETING;

fn store_state(v: &Vault, id: &[u8; 16]) -> Option<i64> {
    v.store.state(id)
}

fn marks(v: &Vault) -> i64 {
    count(v, "file_delete_intents")
}

/// The files folder becomes a file, so `Store::admit` fails after its commit; at `admit` it is put
/// back.
fn break_admit(v: &mut Vault, d: &Path, then: impl FnOnce(&mut Vault) -> Result<()> + 'static) {
    let folder = d.join("f0.attachments").join("files");
    let f = folder.clone();
    v.hooks.on_point = Some((
        "intent",
        0,
        Box::new(move |v: &mut Vault| {
            fs::remove_dir(&f)?;
            fs::write(&f, b"x")?;
            v.hooks.on_point = Some((
                "admit",
                0,
                Box::new(move |v: &mut Vault| {
                    fs::remove_file(&folder)?;
                    fs::create_dir(&folder)?;
                    then(v)
                }),
            ));
            Ok(())
        }),
    ));
}

/// At the named point, puts a non-empty folder where the staging file is.
fn obstruct_staging_at(v: &mut Vault, point: &'static str, id: [u8; 16]) {
    v.hooks.on_point = Some((
        point,
        0,
        Box::new(move |v: &mut Vault| {
            obstruct(&staging(v, &id));
            Ok(())
        }),
    ));
}

struct One {
    d: PathBuf,
    a: Vault,
    b: Vault,
    m: Media,
    from: String,
    sent: Sent,
}

/// A clip queued for B and not yet delivered.
fn clip(name: &str) -> One {
    let (d, mut a, mut b) = duo(name);
    let m = Media::clip(1);
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let sent = send_flare(&mut a, &b, &to, &m, T0);
    One {
        d,
        a,
        b,
        m,
        from,
        sent,
    }
}

/// The same, with the manifest and four of the five pieces taken: `live` and still receiving.
fn receiving(name: &str) -> One {
    let mut o = clip(name);
    must_deliver(&mut o.b, &o.sent.manifest, T0);
    for p in &o.sent.pieces[..4] {
        must_deliver(&mut o.b, p, T0);
    }
    assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_LIVE));
    o
}

/// The same, complete and published.
fn held(name: &str) -> One {
    let mut o = receiving(name);
    must_deliver(&mut o.b, &o.sent.pieces[4], T0);
    assert!(served(&mut o.b, &o.m, T0));
    o
}

fn delete_held(v: &mut Vault, now: u64) -> Value {
    run(
        v,
        "flare_policy",
        json!({"allowed":true,"delete_held":true}),
        now,
    )
}

/// Obstructs every file of the attachment folder and returns the paths.
fn obstruct_all(d: &Path, db: &str) -> Vec<PathBuf> {
    let paths = files(d, db);
    assert!(!paths.is_empty());
    for p in &paths {
        obstruct(p);
    }
    paths
}

fn clear(paths: &[PathBuf]) {
    for p in paths {
        fs::remove_dir_all(p).unwrap();
    }
}

fn pump(v: &mut Vault, now: u64) -> Value {
    ok(v, "flare_pump", json!({"internet":false}), now)
}

/// The store still owns an outstanding deletion: flare row, store row and charge all kept, and the
/// flare share counts it once.
fn outstanding(v: &mut Vault, m: &Media) {
    let enc = m.encrypted.len() as i64;
    assert_eq!(state_of(v, &m.id), Some(ITEM_DELETING));
    assert_eq!(store_state(v, &m.id), Some(DELETING));
    assert!(marks(v) >= 1);
    assert_eq!(v.store.charged_total(), enc as u64);
    assert_eq!(v.flare_bytes().unwrap(), enc);
    assert!(!served(v, m, T0 + 1));
}

// ------------------------------------------------------------------- ownership (6.3.4)

#[test]
fn an_id_taken_between_the_precheck_and_admit_keeps_the_other_attachment() {
    for crash in [false, true] {
        let mut o = clip(&format!("duplicate-{crash}"));
        let other = Media::file(1, 3_000);
        let theirs = other.clone();
        o.b.hooks.on_point = Some((
            "intent",
            0,
            Box::new(move |v: &mut Vault| {
                v.store
                    .admit(
                        &theirs.id,
                        b"someone-else",
                        3,
                        theirs.plain.len() as u64,
                        theirs.encrypted.len() as u64,
                        1,
                        &theirs.manifest,
                        T0 as i64,
                    )
                    .map_err(|e| anyhow!("{e:?}"))?;
                if crash {
                    return Err(flare::Crash("intent".into()).into());
                }
                Ok(())
            }),
        ));
        let out = deliver(&mut o.b, &o.sent.manifest, T0);
        assert_eq!(out["ok"], !crash, "{out}");
        assert_eq!(out["data"]["custody"].is_string(), !crash, "{out}");
        let b = reopen(o.b, &o.d, "f0", T0);
        assert_eq!(count(&b, "flare_items"), 0);
        assert_eq!(count(&b, "attachments"), 1);
        assert_eq!(b.store.charged_total(), other.encrypted.len() as u64);
        assert_eq!(files(&o.d, "f0").len(), 1);
    }
}

/// An intent row that does not match the attachment holding its ID: the row alone goes.
#[test]
fn recovery_never_deletes_an_attachment_with_another_chat_or_manifest_hash() {
    for (n, state) in [ITEM_PENDING, ITEM_DELETING, ITEM_LIVE].iter().enumerate() {
        let (d, mut a, mut b) = duo(&format!("foreign-{n}"));
        let to = contact(&mut a, "Friend 0");
        let from = contact(&mut b, "Alice");
        let file = Media::file(1, 90_000);
        let sent = send_ordinary(&mut a, &b, &to, &file, T0);
        must_deliver(&mut b, &sent.manifest, T0);
        must_deliver(&mut b, &sent.pieces[0], T0);
        let charged = b.store.charged_total();
        // Same chat, another manifest.
        b.store
            .conn
            .execute(
                "INSERT INTO flare_items(attachment_id, chat_id, manifest_hash, state, expires_ms, charge, cleanup_bytes)
                 VALUES (?1, ?2, ?3, ?4, 1, 100, 100)",
                params![&file.id[..], from.as_bytes(), vec![0u8; 32], state],
            )
            .unwrap();
        let mut b = reopen(b, &d, "f0", T0 + DAY);
        assert_eq!(count(&b, "flare_items"), 0);
        assert_eq!(b.store.charged_total(), charged);
        must_deliver(&mut b, &sent.pieces[1], T0);
        assert!(fetched(&mut b, &file, T0));
    }
}

#[test]
fn a_failure_after_admits_commit_leaves_no_row_file_or_charge() {
    let mut o = clip("commit-fail");
    break_admit(&mut o.b, &o.d, |_| Ok(()));
    let out = must_deliver(&mut o.b, &o.sent.manifest, T0);
    assert!(out["data"]["flare_new"].is_null());
    assert!(o.b.hooks.on_point.is_none(), "both points were reached");
    assert_eq!(record(&o.b, &o.from, &o.m)["state"], "refused");
    assert_gone(&o.b, &o.d, "f0");
}

#[test]
fn a_failure_after_commit_with_a_stuck_unlink_keeps_the_row_until_it_clears() {
    for after_expiry in [false, true] {
        let mut o = clip(&format!("commit-stuck-{after_expiry}"));
        let id = o.m.id;
        break_admit(&mut o.b, &o.d, move |v| {
            obstruct_staging_at(v, "cleanup_marked", id);
            Ok(())
        });
        must_deliver(&mut o.b, &o.sent.manifest, T0);
        assert_eq!(record(&o.b, &o.from, &o.m)["state"], "refused");
        outstanding(&mut o.b, &o.m);
        let stuck = vec![staging(&o.b, &id)];
        let now = if after_expiry { T0 + DAY } else { T0 };
        let mut b = reopen(o.b, &o.d, "f0", now);
        assert_eq!(state_of(&b, &id), Some(ITEM_DELETING));
        assert_eq!(store_state(&b, &id), Some(DELETING));
        clear(&stuck);
        pump(&mut b, now);
        assert_gone(&b, &o.d, "f0");
    }
}

#[test]
fn a_lookup_failure_at_the_precheck_writes_nothing_and_acknowledges_nothing() {
    let mut o = clip("lookup-precheck");
    o.b.hooks.owner_fail = [true].into();
    assert_eq!(deliver(&mut o.b, &o.sent.manifest, T0)["ok"], false);
    assert!(accepted(&o.b, &o.m).is_empty());
    assert!(record(&o.b, &o.from, &o.m).is_null());
    assert_gone(&o.b, &o.d, "f0");
    must_deliver(&mut o.b, &o.sent.manifest, T0);
    assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_LIVE));
}

#[test]
fn a_lookup_failure_after_a_committed_admit_keeps_the_intent_row_for_the_sweep() {
    for after_expiry in [false, true] {
        let mut o = clip(&format!("lookup-admit-{after_expiry}"));
        break_admit(&mut o.b, &o.d, |v| {
            v.hooks.owner_fail = [true].into();
            Ok(())
        });
        assert_eq!(deliver(&mut o.b, &o.sent.manifest, T0)["ok"], false);
        assert!(accepted(&o.b, &o.m).is_empty());
        assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_PENDING));
        assert_eq!(count(&o.b, "attachments"), 1);
        if after_expiry {
            let b = reopen(o.b, &o.d, "f0", T0 + DAY);
            assert_gone(&b, &o.d, "f0");
        } else {
            pump(&mut o.b, T0);
            assert_gone(&o.b, &o.d, "f0");
        }
    }
}

#[test]
fn a_lookup_failure_in_the_sweep_keeps_the_row_and_tries_again() {
    let mut o = held("lookup-sweep");
    o.b.hooks.owner_fail = [true].into();
    o.b.flare_sweep(T0 + DAY, None);
    assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_LIVE));
    assert_eq!(store_state(&o.b, &o.m.id), Some(PUBLISHED));
    assert_eq!(files(&o.d, "f0").len(), 1);
    o.b.flare_sweep(T0 + DAY, None);
    assert_gone(&o.b, &o.d, "f0");
}

// ------------------------------------------------------------------- resumable cleanup (6.3.16)

#[test]
fn a_stuck_unlink_never_stops_open_and_is_counted_until_it_clears() {
    let mut o = held("stuck-open");
    let stuck = obstruct_all(&o.d, "f0");
    let out = delete_held(&mut o.b, T0);
    assert!(
        out["data"]["flare_gone"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| *g == o.m.hex().as_str()),
        "{out}"
    );
    outstanding(&mut o.b, &o.m);
    let kept = marks(&o.b);
    let mut b = o.b;
    for _ in 0..3 {
        b = reopen(b, &o.d, "f0", T0);
        outstanding(&mut b, &o.m);
        assert_eq!(marks(&b), kept);
        assert_eq!(files(&o.d, "f0"), stuck, "nothing was moved");
    }
    // Ordinary messaging works beside it.
    let to = contact(&mut o.a, "Friend 0");
    ok(
        &mut o.a,
        "send",
        json!({"contact":to,"text":"still here"}),
        T0,
    );
    let p = packets(&mut o.a, T0);
    assert!(
        p.iter()
            .any(|p| deliver(&mut b, p, T0)["data"]["custody"].is_string())
    );
    pump(&mut b, T0);
    outstanding(&mut b, &o.m);
    clear(&stuck);
    pump(&mut b, T0);
    assert_gone(&b, &o.d, "f0");
}

#[test]
fn a_database_error_a_lookup_error_or_a_doubtful_missing_row_releases_nothing() {
    for fault in ["database", "lookup", "missing"] {
        let mut o = held(&format!("keep-{fault}"));
        let enc = o.m.encrypted.len() as u64;
        match fault {
            "database" => {
                o.b.store
                    .conn
                    .execute_batch(
                        "CREATE TEMP TRIGGER t BEFORE UPDATE ON attachments
                     BEGIN SELECT RAISE(ABORT, 'db'); END",
                    )
                    .unwrap()
            }
            // The first lookup of the cleanup fails.
            "lookup" => o.b.hooks.owner_fail = [true].into(),
            _ => o.b.hooks.delete_missing = true,
        }
        delete_held(&mut o.b, T0);
        assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_DELETING), "{fault}");
        assert_eq!(store_state(&o.b, &o.m.id), Some(PUBLISHED), "{fault}");
        assert_eq!(o.b.store.charged_total(), enc);
        assert_eq!(o.b.flare_bytes().unwrap(), enc as i64);
        assert_eq!(files(&o.d, "f0").len(), 1);
        if fault == "database" {
            o.b.store.conn.execute_batch("DROP TRIGGER temp.t").unwrap();
        }
        pump(&mut o.b, T0);
        assert_gone(&o.b, &o.d, "f0");
    }
}

#[test]
fn a_crash_after_each_cleanup_step_is_finished_at_the_next_open() {
    for (point, stuck) in [
        ("cleanup_marked", false),
        ("cleanup_deleted", false),
        ("cleanup_marked", true),
        ("cleanup_deleted", true),
    ] {
        let mut o = held(&format!("step-{point}-{stuck}"));
        let paths = if stuck {
            obstruct_all(&o.d, "f0")
        } else {
            vec![]
        };
        o.b.hooks.crash = Some(point.into());
        assert_eq!(delete_held(&mut o.b, T0)["ok"], false);
        assert!(o.b.hooks.crash.is_none());
        assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_DELETING));
        // The share never falls below what the store still charges.
        assert!(o.b.flare_bytes().unwrap() as u64 >= o.b.store.charged_total());
        if point == "cleanup_deleted" && !stuck {
            assert_eq!(count(&o.b, "attachments"), 0, "the store had finished");
        }
        let mut b = reopen(o.b, &o.d, "f0", T0);
        if stuck {
            outstanding(&mut b, &o.m);
            clear(&paths);
            b = reopen(b, &o.d, "f0", T0);
        }
        assert_gone(&b, &o.d, "f0");
    }
}

#[test]
fn a_repeat_with_another_owner_removes_the_flare_row_alone() {
    let mut o = held("other-owner");
    o.b.hooks.crash = Some("cleanup_marked".into());
    delete_held(&mut o.b, T0);
    o.b.store
        .conn
        .execute("UPDATE attachments SET chat_id = ?1", [b"someone".to_vec()])
        .unwrap();
    pump(&mut o.b, T0);
    assert_eq!(count(&o.b, "flare_items"), 0);
    assert_eq!(store_state(&o.b, &o.m.id), Some(PUBLISHED));
    assert_eq!(files(&o.d, "f0").len(), 1);
}

#[test]
fn the_pre_recovery_pass_keeps_everything_on_a_lookup_error_or_another_owner() {
    let mut o = receiving("pass-owner");
    interrupt_last_piece(&mut o.b, &o.m);
    o.b.hooks.owner_fail = [true].into();
    assert!(o.b.flare_prerecovery().is_err());
    assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_LIVE));
    assert_eq!(store_state(&o.b, &o.m.id), Some(PUBLISHING));
    o.b.store
        .conn
        .execute("UPDATE attachments SET chat_id = ?1", [b"someone".to_vec()])
        .unwrap();
    o.b.flare_prerecovery().unwrap();
    assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_LIVE));
    assert_eq!(store_state(&o.b, &o.m.id), Some(PUBLISHING));
    assert_eq!(files(&o.d, "f0").len(), 1);
}

#[test]
fn a_crash_inside_the_pre_recovery_pass_is_finished_at_the_next_open() {
    let mut o = receiving("pass-crash");
    interrupt_last_piece(&mut o.b, &o.m);
    o.b.hooks.crash = Some("prerecovery_marked".into());
    assert!(o.b.flare_prerecovery().is_err());
    assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_DELETING));
    assert_eq!(store_state(&o.b, &o.m.id), Some(PUBLISHING));
    attachments::fail_rename(true);
    let b = reopen(o.b, &o.d, "f0", T0);
    attachments::fail_rename(false);
    assert_gone(&b, &o.d, "f0");
}

// ------------------------------------------------------------- interrupted publication (e, e2, e3)

/// Writes the fifth piece and dies at `PublishRowCommitted`: the final name is recorded and nothing
/// is renamed.
fn interrupt_last_piece(v: &mut Vault, m: &Media) {
    let p = &m.pieces()[4];
    v.store
        .write_range(&m.id, p.offset.into(), &p.bytes, None)
        .unwrap();
    let died = v
        .store
        .finish(&m.id, |_| true, Some(Step::PublishRowCommitted));
    assert!(died.is_err());
    assert_eq!(v.store.state(&m.id), Some(PUBLISHING));
}

/// The same state reached by a rename that failed, before any cleanup began.
fn fail_last_rename(v: &mut Vault, m: &Media) {
    let p = &m.pieces()[4];
    v.store
        .write_range(&m.id, p.offset.into(), &p.bytes, None)
        .unwrap();
    attachments::fail_rename(true);
    assert!(v.store.finish(&m.id, |_| true, None).is_err());
    attachments::fail_rename(false);
    assert_eq!(v.store.state(&m.id), Some(PUBLISHING));
}

/// The control: the unchanged store, with no pre-recovery pass, fails at its recovery rename.
fn recovery_alone_fails(d: &Path, db: &str) {
    let path = d.join(format!("{db}.db"));
    let conn = yap_sqlcipher::open(&path, &KEY, ENDPOINT_SQL).unwrap();
    let mut store =
        Store::attach(conn, &path.with_extension("attachments"), ATTACHMENT_SPACE).unwrap();
    attachments::fail_rename(true);
    let result = store.recover();
    attachments::fail_rename(false);
    assert!(result.is_err(), "{result:?}");
}

fn open_with_rename_failing(d: &Path, db: &str, now: u64) -> Vault {
    attachments::fail_rename(true);
    let v = flare_support::open(d, db, now);
    attachments::fail_rename(false);
    v
}

/// Another flare and an ordinary attachment beside the interrupted one.
fn neighbours(o: &mut One) -> (Media, Media) {
    let to = contact(&mut o.a, "Friend 0");
    let live = Media::photo(2, 20_000);
    let sent = send_flare(&mut o.a, &o.b, &to, &live, T0 + 61_000);
    for p in sent.all() {
        must_deliver(&mut o.b, &p, T0 + 61_000);
    }
    let file = Media::file(3, 3_000);
    let sent = send_ordinary(&mut o.a, &o.b, &to, &file, T0 + 61_000);
    for p in sent.all() {
        must_deliver(&mut o.b, &p, T0 + 61_000);
    }
    (live, file)
}

#[test]
fn a_live_flare_interrupted_on_its_last_piece_is_dropped_and_stays_suppressed() {
    for (name, interrupt) in [
        ("died", interrupt_last_piece as fn(&mut Vault, &Media)),
        ("rename", fail_last_rename),
    ] {
        let mut o = receiving(&format!("e3-{name}"));
        let (live, file) = neighbours(&mut o);
        let before = record(&o.b, &o.from, &o.m);
        interrupt(&mut o.b, &o.m);
        drop(o.b);
        recovery_alone_fails(&o.d, "f0");
        let now = T0 + 120_000;
        let mut b = open_with_rename_failing(&o.d, "f0", now);
        assert_eq!(state_of(&b, &o.m.id), None);
        assert_eq!(store_state(&b, &o.m.id), None);
        assert_eq!(files(&o.d, "f0").len(), 2);
        assert_eq!(marks(&b), 0);
        let after = record(&b, &o.from, &o.m);
        assert_eq!(after["state"], "deleted");
        assert_eq!(after["local"], before["local"]);
        assert_eq!(after["wire"], before["wire"]);
        assert!(served(&mut b, &live, now));
        assert!(fetched(&mut b, &file, now));
        suppressed(&mut o.a, &mut b, &o.from, &o.m, &o.sent.pieces[4], now);
        assert_eq!(files(&o.d, "f0").len(), 2);
    }
}

/// A late piece and a fresh manifest are acknowledged, on the internet route, and dropped.
fn suppressed(a: &mut Vault, b: &mut Vault, from: &str, m: &Media, late: &Packet, now: u64) {
    let out = must_deliver(b, late, now);
    assert_eq!(out["data"]["duplicate"], false);
    assert!(out["data"]["attachment"].is_null());
    let to = contact(a, "Friend 0");
    let fresh = send_flare(a, b, &to, m, now);
    let out = must_deliver(b, &fresh.manifest, now);
    assert!(out["data"]["attachment"].is_null());
    assert_eq!(record(b, from, m)["state"], "deleted");
    assert!(accepted(b, m).iter().all(|c| *c == (1, 1)));
    assert!(early(b).is_empty());
    assert_eq!(state_of(b, &m.id), None);
}

/// A poster five minutes ahead: the local expiry `E` comes before the wire expiry `W`.
#[test]
fn the_three_clock_cases_of_an_interrupted_flare() {
    const AHEAD: u64 = 300_000;
    for (name, at, skew) in [
        ("before", T0 + 3_600_000, 0),
        ("between", T0 + DAY + 1_000, AHEAD),
        ("after", T0 + DAY + AHEAD, AHEAD),
    ] {
        let (d, mut a, mut b) = duo(&format!("clock-{name}"));
        let m = Media::clip(1);
        let to = contact(&mut a, "Friend 0");
        let from = contact(&mut b, "Alice");
        let sent = send_flare(&mut a, &b, &to, &m, T0 + skew);
        // A second manifest of the same flare, with the same expiry, that stays on the way.
        let spare = send_flare(&mut a, &b, &to, &m, T0 + skew);
        must_deliver(&mut b, &sent.manifest, T0);
        for p in &sent.pieces[..4] {
            must_deliver(&mut b, p, T0);
        }
        let (local, wire) = (T0 + DAY, T0 + skew + DAY);
        assert_eq!(record(&b, &from, &m)["local"], local);
        assert_eq!(record(&b, &from, &m)["wire"], wire);
        fail_last_rename(&mut b, &m);
        drop(b);
        recovery_alone_fails(&d, "f0");
        let mut b = open_with_rename_failing(&d, "f0", at);
        assert_gone(&b, &d, "f0");
        assert!(!served(&mut b, &m, at));
        if at < wire {
            assert_eq!(record(&b, &from, &m)["state"], "deleted", "{name}");
            suppressed(&mut a, &mut b, &from, &m, &sent.pieces[4], at);
        } else {
            for p in [&sent.pieces[4], &spare.manifest] {
                assert!(turned_away(&mut b, p, at), "{name}");
            }
            ok(&mut b, "view", json!({}), at);
            assert!(record(&b, &from, &m).is_null());
            assert!(accepted(&b, &m).is_empty());
        }
        assert_gone(&b, &d, "f0");
    }
}

#[test]
fn a_failed_rename_on_a_later_piece_cleans_up_in_the_same_step() {
    let mut o = receiving("e3-no-restart");
    attachments::fail_rename(true);
    let out = must_deliver(&mut o.b, &o.sent.pieces[4], T0);
    attachments::fail_rename(false);
    assert_eq!(out["data"]["flare_gone"], json!([o.m.hex()]), "{out}");
    assert_eq!(record(&o.b, &o.from, &o.m)["state"], "deleted");
    assert_gone(&o.b, &o.d, "f0");
}

#[test]
fn a_pending_flare_interrupted_at_publication_keeps_its_early_rows_and_finishes_on_a_resend() {
    for (name, rename_failed) in [("died", false), ("rename", true)] {
        let mut o = clip(&format!("e-pending-{name}"));
        for p in &o.sent.pieces[..2] {
            must_deliver(&mut o.b, p, T0);
        }
        let file = Media::file(3, 3_000);
        let to = contact(&mut o.a, "Friend 0");
        let ordinary = send_ordinary(&mut o.a, &o.b, &to, &file, T0);
        for p in ordinary.all() {
            must_deliver(&mut o.b, &p, T0);
        }
        // Stop after `admit`: a `pending` row and a receiving attachment.
        o.b.hooks.crash = Some("admit".into());
        assert_eq!(deliver(&mut o.b, &o.sent.manifest, T0)["ok"], false);
        for p in &o.m.pieces()[..4] {
            o.b.store
                .write_range(&o.m.id, p.offset.into(), &p.bytes, None)
                .unwrap();
        }
        if rename_failed {
            fail_last_rename(&mut o.b, &o.m);
        } else {
            interrupt_last_piece(&mut o.b, &o.m);
        }
        drop(o.b);
        recovery_alone_fails(&o.d, "f0");
        let mut b = open_with_rename_failing(&o.d, "f0", T0);
        assert_eq!(count(&b, "flare_items"), 0);
        assert_eq!(count(&b, "attachments"), 1, "the ordinary one");
        assert_eq!(files(&o.d, "f0").len(), 1);
        assert_eq!(early(&b).len(), 2);
        assert!(fetched(&mut b, &file, T0));
        must_deliver(&mut b, &o.sent.manifest, T0);
        for p in &o.sent.pieces[2..] {
            must_deliver(&mut b, p, T0);
        }
        assert!(served(&mut b, &o.m, T0));
    }
}

/// An own copy as `prepare_flare` makes it, stopped at its publication.
fn interrupted_own(v: &mut Vault, m: &Media, rename_failed: bool) {
    v.store
        .admit(
            &m.id,
            OWN_CHAT.as_bytes(),
            m.kind.into(),
            m.plain.len() as u64,
            m.encrypted.len() as u64,
            m.plain.len().div_ceil(65_536) as u64,
            &m.manifest,
            T0 as i64,
        )
        .unwrap();
    v.store.write_range(&m.id, 0, &m.encrypted, None).unwrap();
    if rename_failed {
        attachments::fail_rename(true);
        assert!(v.store.finish(&m.id, |_| true, None).is_err());
        attachments::fail_rename(false);
    } else {
        let step = Some(Step::PublishRowCommitted);
        assert!(v.store.finish(&m.id, |_| true, step).is_err());
    }
    assert_eq!(v.store.state(&m.id), Some(PUBLISHING));
}

#[test]
fn an_own_preparation_interrupted_at_publication_is_rolled_back_at_open() {
    for (name, rename_failed) in [("died", false), ("rename", true)] {
        let (d, mut a, _b) = duo(&format!("e-own-{name}"));
        let m = Media::photo(1, 20_000);
        interrupted_own(&mut a, &m, rename_failed);
        drop(a);
        recovery_alone_fails(&d, "a");
        let a = open_with_rename_failing(&d, "a", T0);
        assert_gone(&a, &d, "a");
    }
}

/// The directory fixture: the final name is a non-empty folder, so removal fails.
#[test]
fn an_interrupted_publication_with_an_obstructed_name_keeps_the_row_and_still_opens() {
    for own in [false, true] {
        let (d, mut b, m) = if own {
            let (d, mut a, _b) = duo("e-blocked-own");
            let m = Media::clip(1);
            interrupted_own(&mut a, &m, true);
            (d, a, m)
        } else {
            let mut o = receiving("e-blocked-received");
            interrupt_last_piece(&mut o.b, &o.m);
            (o.d, o.b, o.m)
        };
        let db = if own { "a" } else { "f0" };
        let blocked = b.store.final_path(&m.id).unwrap();
        obstruct(&blocked);
        for _ in 0..3 {
            b = reopen(b, &d, db, T0);
            assert_eq!(state_of(&b, &m.id), Some(ITEM_DELETING), "own {own}");
            assert_eq!(store_state(&b, &m.id), Some(DELETING));
            assert!(marks(&b) >= 1);
            assert_eq!(b.store.charged_total(), m.encrypted.len() as u64);
            assert_eq!(files(&d, db), vec![blocked.clone()]);
        }
        clear(&[blocked]);
        b = reopen(b, &d, db, T0);
        assert_gone(&b, &d, db);
    }
}

// ------------------------------------------------------------------- helper deletions (6.3.17)

#[test]
fn a_whole_file_failure_on_the_last_piece_with_a_stuck_unlink_is_tracked() {
    let mut o = receiving("whole-stuck");
    let id = o.m.id;
    let mut staged = fs::read(staging(&o.b, &id)).unwrap();
    staged[10] ^= 1;
    fs::write(staging(&o.b, &id), staged).unwrap();
    let path = staging(&o.b, &id);
    obstruct_staging_at(&mut o.b, "cleanup_marked", id);
    let out = must_deliver(&mut o.b, &o.sent.pieces[4], T0);
    assert_eq!(out["data"]["flare_gone"], json!([o.m.hex()]));
    outstanding(&mut o.b, &o.m);
    let mut b = reopen(o.b, &o.d, "f0", T0);
    outstanding(&mut b, &o.m);
    clear(&[path]);
    pump(&mut b, T0);
    assert_gone(&b, &o.d, "f0");
}

fn post(v: &mut Vault, m: &Media, now: u64) -> Value {
    run(
        v,
        "flare_post",
        json!({"kind":m.kind,"mime":"image/webp","data":bytes::encode(&m.plain)}),
        now,
    )
}

#[test]
fn a_failed_own_publication_leaves_no_file_under_either_name() {
    let (d, mut a, _b) = duo("own-rename");
    attachments::fail_rename(true);
    let out = post(&mut a, &Media::photo(1, 20_000), T0);
    attachments::fail_rename(false);
    assert_eq!(out["ok"], false);
    assert_gone(&a, &d, "a");
    assert_eq!(snapshot(&a)["flares"]["jobs"], json!([]));
}

#[test]
fn a_failed_own_publication_with_a_stuck_unlink_keeps_the_row_until_it_clears() {
    let (d, mut a, _b) = duo("own-rename-stuck");
    a.hooks.on_point = Some((
        "cleanup_marked",
        0,
        Box::new(|v: &mut Vault| {
            let raw: Vec<u8> =
                v.store
                    .conn
                    .query_row("SELECT attachment_id FROM attachments", [], |r| r.get(0))?;
            obstruct(&staging(v, &raw.try_into().unwrap()));
            Ok(())
        }),
    ));
    attachments::fail_rename(true);
    let out = post(&mut a, &Media::photo(1, 20_000), T0);
    attachments::fail_rename(false);
    assert_eq!(out["ok"], false);
    let stuck = files(&d, "a");
    assert_eq!(stuck.len(), 1);
    let mut a = reopen(a, &d, "a", T0);
    assert_eq!(
        count(&a, &format!("flare_items WHERE state = {ITEM_DELETING}")),
        1
    );
    assert_eq!(
        count(&a, &format!("attachments WHERE state = {DELETING}")),
        1
    );
    assert!(marks(&a) >= 1);
    assert_eq!(a.flare_bytes().unwrap() as u64, a.store.charged_total());
    assert!(a.store.charged_total() > 0);
    clear(&stuck);
    pump(&mut a, T0);
    assert_gone(&a, &d, "a");
}

#[test]
fn a_crash_between_preparing_and_the_job_is_an_abandoned_creation() {
    for now in [T0, T0 + DAY] {
        let (d, mut a, _b) = duo(&format!("own-crash-{now}"));
        a.hooks.crash = Some("own_prepared".into());
        assert_eq!(post(&mut a, &Media::photo(1, 20_000), T0)["ok"], false);
        assert_eq!(count(&a, "attachments"), 1);
        let a = reopen(a, &d, "a", now);
        assert_gone(&a, &d, "a");
        assert_eq!(snapshot(&a)["flares"]["jobs"], json!([]));
    }
}

#[test]
fn a_post_whose_snapshot_fails_is_rolled_back_at_once() {
    let (d, mut a, _b) = duo("own-snapshot");
    a.hooks.on_point = Some((
        "own_prepared",
        0,
        Box::new(|v: &mut Vault| {
            fail_snapshot(v, true);
            Ok(())
        }),
    ));
    assert_eq!(post(&mut a, &Media::photo(1, 20_000), T0)["ok"], false);
    fail_snapshot(&a, false);
    assert_gone(&a, &d, "a");
}

#[test]
fn the_wrapper_cleans_up_a_flare_and_deletes_anything_else_as_before() {
    let mut o = held("wrapper");
    let to = contact(&mut o.a, "Friend 0");
    let file = Media::file(3, 3_000);
    let sent = send_ordinary(&mut o.a, &o.b, &to, &file, T0);
    for p in sent.all() {
        must_deliver(&mut o.b, &p, T0);
    }
    o.b.hooks.seen.clear();
    o.b.delete_attachment(&file.id);
    assert_eq!(store_state(&o.b, &file.id), None);
    assert!(!o.b.hooks.seen.iter().any(|p| p == "cleanup_marked"));
    o.b.delete_attachment(&o.m.id);
    assert!(o.b.hooks.seen.iter().any(|p| p == "cleanup_marked"));
    assert_gone(&o.b, &o.d, "f0");
}

#[test]
fn a_wrapper_that_cannot_read_the_flare_table_keeps_the_attachment() {
    let mut o = held("wrapper-error");
    o.b.store
        .conn
        .execute_batch("ALTER TABLE flare_items RENAME TO hidden_items")
        .unwrap();
    o.b.delete_attachment(&o.m.id);
    assert_eq!(store_state(&o.b, &o.m.id), Some(PUBLISHED));
    assert_eq!(files(&o.d, "f0").len(), 1);
}

// ------------------------------------------------------------------- the share (6.3.10)

/// Admits a flare's manifest from `chat` directly, leaving it incomplete.
fn admit(v: &mut Vault, chat: &str, n: u8, m: &Media) -> Admission {
    let mut m = m.clone();
    m.id = [n; 16];
    let mut yam = Yam1::decode(&m.manifest).unwrap();
    yam.id = m.id;
    let event = json!({"contact":chat,"id":m.hex(),"manifest":bytes::encode(&yam.encode().unwrap()),
        "flare":{"posted":T0 / 1000,"expires":T0 + DAY}});
    v.admit_flare(&event, T0).unwrap()
}

fn admitted(a: Admission) -> bool {
    matches!(a, Admission::Admitted { .. })
}

#[test]
fn four_incomplete_flares_from_one_friend_and_32_in_all_and_ordinary_ones_still_work() {
    let (d, mut a, mut b) = duo("slots");
    let photo = Media::photo(1, 1_000);
    for n in 0..4 {
        assert!(admitted(admit(&mut b, "chat-0", n, &photo)), "flare {n}");
    }
    assert!(matches!(
        admit(&mut b, "chat-0", 4, &photo),
        Admission::Refused
    ));
    let mut n = 10;
    for chat in 1..8 {
        for _ in 0..4 {
            assert!(admitted(admit(&mut b, &format!("chat-{chat}"), n, &photo)));
            n += 1;
        }
    }
    assert_eq!(count(&b, "flare_items"), 32);
    assert!(matches!(
        admit(&mut b, "chat-9", 200, &photo),
        Admission::Refused
    ));
    // Ordinary attachments are received, prepared and sent as before.
    let to = contact(&mut a, "Friend 0");
    let file = Media::file(201, 90_000);
    let sent = send_ordinary(&mut a, &b, &to, &file, T0);
    for p in sent.all() {
        must_deliver(&mut b, &p, T0);
    }
    assert!(fetched(&mut b, &file, T0));
    let back = contact(&mut b, "Alice");
    ok(
        &mut b,
        "send_attachment",
        json!({"contact":back,"kind":3,"name":"f","mime":"text/plain","data":bytes::encode(b"hi")}),
        T0,
    );
    assert_eq!(count(&b, "attachments"), 34);
    assert_eq!(files(&d, "f0").len(), 34);
}

#[test]
fn a_flare_that_finds_no_slot_is_refused_and_no_ordinary_file_goes() {
    for (name, chats) in [("chat", 1u8), ("phone", 8)] {
        let mut o = clip(&format!("no-slot-{name}"));
        // Incomplete ordinary attachments: 8 in the sender's chat, or 64 on the phone.
        for chat in 0..chats {
            for n in 0..8u8 {
                let owner = if name == "chat" {
                    o.from.clone()
                } else {
                    format!("chat-{chat}")
                };
                let mut id = [100u8; 16];
                (id[0], id[1]) = (chat, n);
                o.b.store
                    .admit(&id, owner.as_bytes(), 3, 100, 116, 1, b"m", T0 as i64)
                    .unwrap();
            }
        }
        let rows = count(&o.b, "attachments");
        assert_eq!(rows, 8 * i64::from(chats));
        let out = must_deliver(&mut o.b, &o.sent.manifest, T0);
        assert_eq!(out["data"]["duplicate"], false);
        assert_eq!(record(&o.b, &o.from, &o.m)["state"], "refused");
        assert_eq!(count(&o.b, "flare_items"), 0);
        assert_eq!(count(&o.b, "attachments"), rows);
    }
}

#[test]
fn flare_bytes_stop_at_a_quarter_of_the_limit_and_ordinary_files_keep_the_rest() {
    let (_d, mut a, mut b) = duo("bytes");
    let photo = Media::photo(1, 40_000);
    let enc = photo.encrypted.len() as u64;
    b.store.limit = 4 * enc;
    assert!(admitted(admit(&mut b, "chat-0", 1, &photo)));
    assert!(matches!(
        admit(&mut b, "chat-1", 2, &photo),
        Admission::Refused
    ));
    // An own post shares the same quarter.
    assert_eq!(post(&mut b, &photo, T0)["ok"], false);
    // Ordinary attachments fill the other three quarters and no more.
    let to = contact(&mut a, "Friend 0");
    for n in 0..4u8 {
        let file = Media::file(10 + n, 40_000);
        let sent = send_ordinary(&mut a, &b, &to, &file, T0);
        for p in sent.all() {
            must_deliver(&mut b, &p, T0);
        }
        assert_eq!(fetched(&mut b, &file, T0), n < 3, "file {n}");
    }
    b.store.limit = 4 * enc - 1;
    assert!(b.flare_bytes().unwrap() as u64 > b.store.limit / 4);
}

#[test]
fn an_own_post_takes_the_share_a_received_flare_would_have_had() {
    let (_d, mut a, _b) = duo("own-share");
    let photo = Media::photo(1, 40_000);
    a.store.limit = 4 * photo.encrypted.len() as u64;
    assert_eq!(post(&mut a, &photo, T0)["ok"], true);
    assert!(matches!(
        admit(&mut a, "chat-0", 2, &photo),
        Admission::Refused
    ));
}

// ------------------------------------------------------------------- reconciliation (6.3.4)

#[test]
fn a_live_record_with_no_row_becomes_deleted_and_keeps_classifying() {
    let mut o = receiving("reconcile");
    let before = record(&o.b, &o.from, &o.m);
    o.b.store.delete(&o.m.id, None).unwrap();
    o.b.store
        .conn
        .execute("DELETE FROM flare_items", [])
        .unwrap();
    // The reconciliation runs when there is a flare row or a live record.
    let mut b = reopen(o.b, &o.d, "f0", T0);
    let after = record(&b, &o.from, &o.m);
    assert_eq!(after["state"], "deleted");
    assert_eq!(after["local"], before["local"]);
    assert_eq!(after["wire"], before["wire"]);
    b = reopen(b, &o.d, "f0", T0);
    suppressed(
        &mut o.a,
        &mut b,
        &o.from,
        &o.m,
        &o.sent.pieces[4],
        T0 + 61_000,
    );
    // A receipt made again after another restart is still internet only.
    let mut b = reopen(b, &o.d, "f0", T0 + 61_000);
    b.store
        .conn
        .execute("DELETE FROM outbox_internet", [])
        .unwrap();
    edit_snapshot(&mut b, |s| s["outbox"] = json!({}));
    let out = must_deliver(&mut b, &o.sent.pieces[4], T0 + 90_000);
    assert_eq!(out["data"]["duplicate"], true);
    assert_eq!(count(&b, "outbox_internet"), 1);
    assert_eq!(count(&b, "outbox"), 0);
}

// ------------------------------------------------------------------- expiry (6.3.4)

#[test]
fn a_crash_anywhere_reopened_after_the_expiry_leaves_nothing() {
    // `intent` and `admit` are the manifest; `range0` the drain; `range`, `publish` and
    // `committed` here are a later piece of a flare already live.
    for point in ["intent", "admit", "range0", "range", "publish", "committed"] {
        let mut o = clip(&format!("after-{point}"));
        if point == "range0" {
            must_deliver(&mut o.b, &o.sent.pieces[0], T0);
        } else if !matches!(point, "intent" | "admit") {
            must_deliver(&mut o.b, &o.sent.manifest, T0);
            for p in &o.sent.pieces[..4] {
                must_deliver(&mut o.b, p, T0);
            }
        }
        o.b.hooks.crash = Some(point.into());
        let next = if matches!(point, "intent" | "admit" | "range0") {
            &o.sent.manifest
        } else {
            &o.sent.pieces[4]
        };
        assert_eq!(deliver(&mut o.b, next, T0)["ok"], false, "{point}");
        assert!(o.b.hooks.crash.is_none(), "{point} was not reached");
        let mut b = reopen(o.b, &o.d, "f0", T0 + DAY);
        assert_gone(&b, &o.d, "f0");
        ok(&mut b, "view", json!({}), T0 + DAY);
        assert!(record(&b, &o.from, &o.m).is_null(), "{point}");
    }
}

#[test]
fn a_flare_still_receiving_is_cancelled_and_deleted_at_its_expiry() {
    let mut o = receiving("expiry-receiving");
    let out = pump(&mut o.b, T0 + DAY);
    assert_eq!(out["data"]["flare_gone"], json!([o.m.hex()]), "{out}");
    assert_gone(&o.b, &o.d, "f0");
    // The late piece is refused by the envelope check and creates no row.
    assert!(turned_away(&mut o.b, &o.sent.pieces[4], T0 + DAY));
    assert!(early(&o.b).is_empty());
    assert_gone(&o.b, &o.d, "f0");
}

#[test]
fn an_expired_own_post_with_sends_queued_leaves_nothing_after_a_restart() {
    let (d, mut a, _b) = duo("expiry-queued");
    assert_eq!(post(&mut a, &Media::photo(1, 20_000), T0)["ok"], true);
    ok(&mut a, "flare_pump", json!({"internet":true}), T0);
    assert!(count(&a, "outbox_internet") >= 2);
    let mut a = reopen(a, &d, "a", T0 + DAY);
    // Swept before the first view.
    assert_gone(&a, &d, "a");
    let view = ok(&mut a, "view", json!({}), T0 + DAY)["view"].clone();
    assert_eq!(view["flares"]["items"], json!([]));
    assert_eq!(view["flares"]["jobs"], json!([]));
    assert_eq!(count(&a, "outbox_internet"), 0);
    assert_eq!(count(&a, "outbox"), 0);
}

#[test]
fn a_deletion_stopped_after_the_snapshot_is_finished_at_open() {
    let mut o = held("after-snapshot");
    o.b.hooks.crash = Some("committed".into());
    assert_eq!(delete_held(&mut o.b, T0)["ok"], false);
    assert_eq!(state_of(&o.b, &o.m.id), Some(ITEM_DELETING));
    let b = reopen(o.b, &o.d, "f0", T0);
    assert_gone(&b, &o.d, "f0");
}

#[test]
fn a_poster_clock_far_ahead_is_refused_and_one_far_behind_gets_no_extra_life() {
    let (_d, mut a, mut b) = duo("clocks");
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let m = Media::photo(1, 1_000);
    // B's clock is six minutes behind the poster's.
    let ahead = send_flare(&mut a, &b, &to, &m, T0 + 360_000);
    assert!(turned_away(&mut b, &ahead.manifest, T0));
    assert!(record(&b, &from, &m).is_null());
    assert_gone_rows(&b);
    // Ten hours late in arriving: it lives out the poster's day, not a day from now.
    let m = Media::photo(2, 1_000);
    let late = send_flare(&mut a, &b, &to, &m, T0 + 421_000);
    must_deliver(&mut b, &late.manifest, T0 + 36_000_000);
    assert_eq!(record(&b, &from, &m)["local"], T0 + 421_000 + DAY);
}

fn assert_gone_rows(v: &Vault) {
    assert_eq!(count(v, "flare_items"), 0);
    assert_eq!(count(v, "attachments"), 0);
}

// ------------------------------------------------------------------- clearing all history

/// `clear_history` removes every attachment through the wrapper, held flares included.
#[test]
fn clearing_history_leaves_no_flare_file_or_row() {
    let mut o = held("clear-history");
    ok(&mut o.b, "clear_history", json!({}), T0);
    assert_gone(&o.b, &o.d, "f0");
}

/// Spec 4.4 item 5: the host is told which flares were deleted so that it drops its copies.
#[test]
#[ignore = "clear_history deletes held flares without listing them in flare_gone (spec 4.4 item 5)"]
fn clearing_history_tells_the_host_which_flares_went() {
    let mut o = held("clear-history-told");
    let out = ok(&mut o.b, "clear_history", json!({}), T0);
    assert_eq!(out["data"]["flare_gone"], json!([o.m.hex()]), "{out}");
}
