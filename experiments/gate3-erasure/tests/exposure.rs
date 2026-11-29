//! Where does a deleted key still sit, and for how long? Each stage scans the raw files for the
//! plaintext key and decrypts every page and log frame with the database key to look for an
//! encrypted old copy. Run with `--nocapture` to see the tables.

use std::time::{Duration, Instant};

use yap_gate3_erasure::*;

fn show(stage: &str, dir: &std::path::Path) -> Scan {
    let s = scan(dir);
    println!("  {stage:<44} {}", s.describe());
    s
}

#[test]
fn scan_works_and_files_hold_no_plaintext() {
    let dir = scratch("scan-works");
    let conn = open_store(&dir);
    insert_key(&conn, 1);
    let s = show("key committed, nothing checkpointed", &dir);
    assert_eq!(s.raw_hits, 0, "plaintext key bytes must never reach a file");
    assert!(
        !s.wal_frames.is_empty(),
        "the decrypting scan must find the encrypted copy in the log"
    );
    checkpoint(&conn, "TRUNCATE");
    let s = show("after truncating checkpoint", &dir);
    assert_eq!(s.raw_hits, 0);
    assert!(
        !s.db_pages.is_empty(),
        "the decrypting scan must find it in the main file too"
    );
    assert_eq!(s.wal_len, 0);
}

/// Case A: the key was checkpointed into the main file long ago; then it is erased.
#[test]
fn case_a_key_already_in_main_file() {
    println!("\nCase A: key already in the main file, then erased");
    let dir = scratch("case-a");
    let conn = open_store(&dir);
    insert_key(&conn, 1);
    insert_filler(&conn, 1);
    checkpoint(&conn, "TRUNCATE");
    erase_step(&conn, 5_000);
    let after_commit = show("after the erasing commit", &dir);
    assert!(
        !after_commit.db_pages.is_empty(),
        "old page still in the main file until a checkpoint"
    );
    assert!(
        after_commit.wal_frames.is_empty(),
        "secure_delete zeroed it in the new log frame"
    );
    checkpoint(&conn, "PASSIVE");
    let s = show("after PASSIVE checkpoint", &dir);
    assert!(
        !s.found(),
        "a passive checkpoint overwrites the main-file page in place"
    );
    checkpoint(&conn, "TRUNCATE");
    assert!(!show("after TRUNCATE checkpoint", &dir).found());
}

/// Case B: the key is created and erased inside one log window (never checkpointed between).
#[test]
fn case_b_key_created_and_erased_inside_the_log() {
    println!("\nCase B: key created and erased in the same log window");
    let dir = scratch("case-b");
    let conn = open_store(&dir);
    checkpoint(&conn, "TRUNCATE");
    insert_key(&conn, 1);
    insert_filler(&conn, 1);
    erase_step(&conn, 5_000);
    let s = show("after the erasing commit", &dir);
    assert!(
        !s.wal_frames.is_empty(),
        "the earlier frame still holds the key"
    );
    assert!(s.db_pages.is_empty());
    let t = Instant::now();
    checkpoint(&conn, "PASSIVE");
    let s = show("after PASSIVE checkpoint", &dir);
    assert!(
        !s.wal_frames.is_empty(),
        "PASSIVE does not shorten the file: the stale frame stays"
    );
    checkpoint(&conn, "FULL");
    let s = show("after FULL checkpoint", &dir);
    assert!(!s.wal_frames.is_empty());
    checkpoint(&conn, "RESTART");
    let s = show("after RESTART checkpoint", &dir);
    assert!(
        !s.wal_frames.is_empty(),
        "RESTART only rewinds; the bytes stay until overwritten"
    );
    let (busy, _, _) = checkpoint(&conn, "TRUNCATE");
    assert_eq!(busy, 0);
    let s = show("after TRUNCATE checkpoint", &dir);
    assert!(!s.found());
    assert_eq!(s.wal_len, 0);
    println!("  checkpoints took {:?} in all", t.elapsed());
}

/// How soon do ordinary writes overwrite a stale frame after a non-truncating checkpoint?
#[test]
fn case_b2_stale_frame_overwritten_by_later_commits() {
    println!("\nCase B2: stale frame after RESTART checkpoint, then ordinary commits");
    let dir = scratch("case-b2");
    let conn = open_store(&dir);
    checkpoint(&conn, "TRUNCATE");
    insert_key(&conn, 1);
    erase_step(&conn, 5_000);
    checkpoint(&conn, "RESTART");
    let mut gone_after = None;
    for n in 0..40 {
        if !scan(&dir).found() {
            gone_after = Some(n);
            break;
        }
        insert_filler(&conn, 100 + n);
    }
    println!(
        "  stale frame overwritten after {gone_after:?} further commits (None = still there after 40)"
    );
    // Whatever the number is, it depends on commit sizes, so it can never be a time bound.
    assert!(
        gone_after.is_some(),
        "this workload should overwrite it eventually"
    );
}

/// Case C: a long-lived reader stops the truncating checkpoint, so the key stays.
#[test]
fn case_c_reader_blocks_truncating_checkpoint() {
    println!("\nCase C: reader holds an old snapshot");
    let dir = scratch("case-c");
    let conn = open_store(&dir);
    checkpoint(&conn, "TRUNCATE");
    insert_key(&conn, 1);
    insert_filler(&conn, 1);
    let reader = open_store(&dir);
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM group_keys;")
        .unwrap();
    erase_step(&conn, 5_000);
    conn.busy_timeout(Duration::from_millis(1000)).unwrap();
    let t = Instant::now();
    let (busy, _, _) = checkpoint(&conn, "TRUNCATE");
    let waited = t.elapsed();
    let s = show("TRUNCATE with reader open (waited ~1 s)", &dir);
    println!("  busy = {busy}, waited {waited:?}");
    assert_eq!(busy, 1, "the reader must block the truncating checkpoint");
    assert!(
        s.found(),
        "the key is still readable with the store key while a reader blocks"
    );
    assert!(waited >= Duration::from_millis(900));
    // The key is still *there*, but the reader's own snapshot, not the key, is what holds it.
    reader.execute_batch("COMMIT;").unwrap();
    let (busy, _, _) = checkpoint(&conn, "TRUNCATE");
    assert_eq!(busy, 0);
    assert!(!show("TRUNCATE after the reader finished", &dir).found());
}

/// Case D: restart. A crash image is the files as they are, with no clean close.
#[test]
fn case_d_restart_and_clean_close() {
    println!("\nCase D: restart");
    let dir = scratch("case-d");
    let conn = open_store(&dir);
    checkpoint(&conn, "TRUNCATE");
    insert_key(&conn, 1);
    insert_filler(&conn, 1);
    erase_step(&conn, 5_000);
    let crash = snapshot(&dir, "case-d-crash");
    show("crash image right after the erasing commit", &crash);
    let c2 = open_store(&crash);
    assert_eq!(key_rows(&c2), 0, "recovery replays the committed delete");
    let s = show("recovered and open (marker not acted on)", &crash);
    assert!(
        !s.wal_frames.is_empty(),
        "opening alone does not remove the log"
    );
    drop(c2);
    let s = show("after that connection closed cleanly", &crash);
    println!("  (SQLite checkpoints and removes the log when the last connection closes)");
    assert!(
        !s.found(),
        "a clean close of the only connection checkpoints and deletes the log"
    );
    // The original connection, closed cleanly.
    drop(conn);
    assert!(!show("original store closed cleanly", &dir).found());
}

/// Whether `synchronous = FULL` and a clean close really are enough is a flash question this
/// harness cannot answer; it only reports what is left in the files.
#[test]
fn timeline_model_of_the_longest_stay() {
    println!("\nLongest stay under the configured rules (model, not a measurement of a phone):");
    println!("  app running, no reader : <= 60 s deadline + checkpoint time (measured in ms)");
    println!(
        "  app running, reader    : 60 s + retries every 60 s until the reader ends (unbounded by the rules)"
    );
    println!("  app stopped / killed   : until the next start, then before normal work");
    println!("  log over 64 MB         : writes pause until a checkpoint succeeds");
}
