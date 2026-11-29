//! The erasure-pending marker: a crash image at each step of the erasure, recovery on restart,
//! and the below-floor case. A "crash image" is a copy of the store files at that instant (no
//! clean close). It cannot reproduce a crash *inside* SQLite's own checkpoint; see the notes.

use std::fs;
use std::path::Path;

use yap_gate3_erasure::*;

#[derive(Clone, Copy, Debug)]
enum Step {
    BeforeErase,
    TxOpenAfterDelete,
    TxOpenAfterMarker,
    AfterCommit,
    AfterCheckpoint,
    AfterMarkerClear,
}

const STEPS: [Step; 6] = [
    Step::BeforeErase,
    Step::TxOpenAfterDelete,
    Step::TxOpenAfterMarker,
    Step::AfterCommit,
    Step::AfterCheckpoint,
    Step::AfterMarkerClear,
];

/// Runs the erasure step by step and returns a crash image at `crash_at`.
/// `key_in_log`: the key was written in the same log window (true) or already checkpointed (false).
fn crash_image(name: &str, crash_at: Step, key_in_log: bool) -> std::path::PathBuf {
    let dir = scratch(&format!("{name}-live"));
    let conn = open_store(&dir);
    checkpoint(&conn, "TRUNCATE");
    insert_key(&conn, 1);
    insert_filler(&conn, 1);
    if !key_in_log {
        checkpoint(&conn, "TRUNCATE");
    }
    let image = |at: Step| snapshot(&dir, &format!("{name}-image-{at:?}"));
    let mut out = None;
    if matches!(crash_at, Step::BeforeErase) {
        out = Some(image(crash_at));
    }
    conn.execute_batch("BEGIN;").unwrap();
    conn.execute("DELETE FROM group_keys", []).unwrap();
    if matches!(crash_at, Step::TxOpenAfterDelete) {
        out = Some(image(crash_at));
    }
    conn.execute(
        "INSERT OR IGNORE INTO meta(key, ival) VALUES (?1, ?2)",
        rusqlite::params![MARKER_KEY, 5_000],
    )
    .unwrap();
    if matches!(crash_at, Step::TxOpenAfterMarker) {
        out = Some(image(crash_at));
    }
    conn.execute_batch("COMMIT;").unwrap();
    if matches!(crash_at, Step::AfterCommit) {
        out = Some(image(crash_at));
    }
    assert_eq!(checkpoint(&conn, "TRUNCATE").0, 0);
    if matches!(crash_at, Step::AfterCheckpoint) {
        out = Some(image(crash_at));
    }
    clear_marker(&conn);
    if matches!(crash_at, Step::AfterMarkerClear) {
        out = Some(image(crash_at));
    }
    out.unwrap()
}

fn assert_final_state(dir: &Path, committed_erase: bool, label: &str) {
    let conn = open_store(dir);
    assert_eq!(
        marker(&conn),
        None,
        "{label}: marker must be clear after recovery"
    );
    assert_eq!(
        key_rows(&conn),
        if committed_erase { 0 } else { 1 },
        "{label}: key rows"
    );
    let s = scan(dir);
    println!("    {label:<34} {}", s.describe());
    assert_eq!(s.raw_hits, 0);
    if committed_erase {
        assert!(
            !s.found(),
            "{label}: erased key still in a file after recovery"
        );
    }
}

#[test]
fn crash_at_every_step_then_restart_recovery() {
    for key_in_log in [true, false] {
        println!(
            "\nCrash at each step, key {}",
            if key_in_log {
                "in the log window"
            } else {
                "already in the main file"
            }
        );
        for step in STEPS {
            let name = format!("m-{}-{step:?}", if key_in_log { "log" } else { "main" });
            let img = crash_image(&name, step, key_in_log);
            // What the crash image holds, before recovery. Delete and marker must be all or nothing.
            let (rows, mark) = {
                let c = open_store(&img);
                (key_rows(&c), marker(&c))
            };
            // Opening the image closed its only connection, which checkpoints and removes the log
            // by itself, so look at an untouched copy for the "before" scan.
            let committed_erase = rows == 0;
            let atomic = match step {
                Step::AfterMarkerClear => rows == 0 && mark.is_none(),
                _ => (rows == 0) == mark.is_some(),
            };
            assert!(
                atomic,
                "{step:?}: keys deleted without a marker, or marker without deletion (rows {rows}, marker {mark:?})"
            );
            println!("  {step:?}: rows after replay {rows}, marker {mark:?}");
            // Recovery proper, on a fresh copy so the connection above did not tidy anything.
            let img2 = crash_image(&format!("{name}-b"), step, key_in_log);
            let before = scan(&img2);
            println!(
                "    before restart (files as left)     {}",
                before.describe()
            );
            let conn = open_store(&img2);
            let (_, cleared) = recover(&conn);
            drop(conn);
            let was_pending = mark.is_some();
            assert_eq!(
                cleared, was_pending,
                "{step:?}: recovery should clear exactly when the marker was set"
            );
            assert_final_state(&img2, committed_erase, &format!("{step:?} after restart"));
            // Recovering again changes nothing.
            let conn = open_store(&img2);
            assert_eq!(recover(&conn), (false, false));
        }
    }
}

#[test]
fn crash_during_recovery_between_checkpoint_and_clear() {
    println!("\nCrash during recovery");
    let img = crash_image("rec-crash", Step::AfterCommit, true);
    // First restart: the checkpoint runs, then the app dies before the marker is cleared.
    let conn = open_store(&img);
    assert_eq!(checkpoint(&conn, "TRUNCATE").0, 0);
    let again = snapshot(&img, "rec-crash-second");
    drop(conn);
    let conn = open_store(&again);
    assert!(
        marker(&conn).is_some(),
        "the marker survived because it is cleared last"
    );
    assert_eq!(recover(&conn), (true, true));
    drop(conn);
    assert_final_state(&again, true, "second restart");
}

#[test]
fn marker_keeps_first_set_time_and_status_line_after_ten_minutes() {
    let dir = scratch("marker-time");
    let conn = open_store(&dir);
    insert_key(&conn, 1);
    insert_key(&conn, 2);
    conn.execute("DELETE FROM group_keys WHERE generation = 1", [])
        .unwrap();
    erase_step(&conn, 1_000);
    insert_key(&conn, 3);
    erase_step(&conn, 400_000); // a second erasure while the first is still pending
    assert_eq!(
        marker(&conn),
        Some(1_000),
        "the first set time must be kept"
    );
    assert_eq!(
        status_line(&conn, 1_000 + 600_000),
        None,
        "exactly 10 minutes: not yet"
    );
    assert_eq!(
        status_line(&conn, 1_000 + 600_001),
        Some("Finishing deleting old keys")
    );
    recover(&conn);
    assert_eq!(status_line(&conn, 9_999_999), None);
}

#[test]
fn blocked_recovery_keeps_marker_and_retries() {
    println!("\nReader blocks the restart checkpoint");
    let img = crash_image("rec-blocked", Step::AfterCommit, true);
    let conn = open_store(&img);
    let reader = open_store(&img);
    // A reader that opened a snapshot of the log before recovery's checkpoint, as a screen
    // read would.
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM group_keys;")
        .unwrap();
    conn.busy_timeout(std::time::Duration::from_millis(200))
        .unwrap();
    let r1 = recover(&conn);
    println!(
        "  first attempt with an open reader: {r1:?}, marker {:?}",
        marker(&conn)
    );
    // The reader blocks the truncating checkpoint, so the marker must stay set.
    assert_eq!(r1, (true, false));
    assert!(marker(&conn).is_some());
    reader.execute_batch("COMMIT;").unwrap();
    assert_eq!(recover(&conn), (true, true));
    assert_eq!(marker(&conn), None);
}

#[test]
fn below_the_floor_the_marker_is_held_not_lost() {
    println!("\nBelow-floor cases (storage rule modelled; no real disk is filled)");
    let img = crash_image("floor", Step::AfterCommit, true);
    let conn = open_store(&img);
    let m = 1024 * 1024;
    // Between the 1 GB + 32 MB line and 64 MB free: cleanup is allowed, so recovery runs.
    // Below 64 MB free: nothing is written; the marker stays set and the key stays in the log.
    let held = recover_with_free_space(&conn, 63 * m);
    println!(
        "  63 MB free: {held:?}, marker {:?}, key in files: {}",
        marker(&conn),
        scan(&img).found()
    );
    assert_eq!(held, Recovery::HeldBelowFloor);
    assert!(marker(&conn).is_some());
    assert!(
        scan(&img).found(),
        "the key stays in the log for as long as writes are refused"
    );
    assert_eq!(
        status_line(&conn, 5_000 + 600_001),
        Some("Finishing deleting old keys")
    );
    // Space comes back (the user frees storage): recovery completes on the next try.
    assert_eq!(recover_with_free_space(&conn, 64 * m), Recovery::Done);
    assert!(!scan(&img).found());
    assert_eq!(recover_with_free_space(&conn, 0), Recovery::NothingPending);
}

#[test]
fn how_much_space_the_recovery_needs() {
    println!("\nSpace the recovery itself writes");
    // Key in the log window: the main file may have to grow by the pages the log added.
    let dir = scratch("space");
    let conn = open_store(&dir);
    checkpoint(&conn, "TRUNCATE");
    insert_key(&conn, 1);
    insert_filler(&conn, 1);
    erase_step(&conn, 5_000);
    let before = fs::metadata(db_path(&dir)).unwrap().len();
    let wal_before = fs::metadata(dir.join("store.db-wal")).unwrap().len();
    assert_eq!(checkpoint(&conn, "TRUNCATE").0, 0);
    let grown = fs::metadata(db_path(&dir)).unwrap().len() - before;
    clear_marker(&conn);
    let wal_after_clear = fs::metadata(dir.join("store.db-wal")).unwrap().len();
    println!(
        "  log before {wal_before} B; main file grew by {grown} B; clearing the marker leaves a log of {wal_after_clear} B"
    );
    // Clearing the marker is one small commit: header + a few frames, not a rewrite.
    assert!(
        wal_after_clear <= 32 + 4 * (24 + 4096),
        "clear commit should touch a handful of pages"
    );
}
