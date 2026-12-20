use sha2::{Digest, Sha256};
use std::fs;
use yap_endpoint::attachments::*;

const KEY: [u8; 32] = [0x42; 32];
const CHAT: [u8; 33] = [0x02; 33];
const CHAT2: [u8; 33] = [0x03; 33];

fn work(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("attachment-work")
        .join(name)
}
fn store(name: &str) -> Store {
    Store::create(&work(name), &KEY, 10_000_000)
}
fn id(n: u8) -> [u8; 16] {
    [n; 16]
}
fn enc_of(p: u64) -> u64 {
    p + 16 * p.div_ceil(65_536).max(1)
}
fn data(p: u64) -> Vec<u8> {
    (0..enc_of(p)).map(|i| (i * 13 + 5) as u8).collect()
}
fn sha(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}
fn admit(s: &mut Store, n: u8, chat: &[u8], p: u64) -> R {
    s.admit(
        &id(n),
        chat,
        3,
        p,
        enc_of(p),
        p.div_ceil(65_536).max(1),
        b"manifest",
        1,
    )
}
type R = Result<(), Err>;

/// Receive the whole file in three pieces out of order.
fn fill(s: &mut Store, n: u8, p: u64) {
    let d = data(p);
    let e = d.len() as u64;
    let (a, b) = (e / 3, 2 * e / 3);
    s.write_range(&id(n), b, &d[b as usize..], None).unwrap();
    s.write_range(&id(n), 0, &d[..a as usize], None).unwrap();
    let r = s
        .write_range(&id(n), a, &d[a as usize..b as usize], None)
        .unwrap();
    assert_eq!(r, vec![(0, e)]);
}

#[test]
fn admission_refusals_reserve_nothing() {
    let mut s = store("admission");
    // Broken equations, too big, duplicate.
    assert_eq!(
        s.admit(&id(1), &CHAT, 3, 100, 117, 1, b"m", 1),
        Err(Err::BadManifest)
    ); // 100 + 16 = 116
    assert_eq!(
        s.admit(&id(1), &CHAT, 3, 100, 116, 2, b"m", 1),
        Err(Err::BadManifest)
    );
    assert_eq!(admit(&mut s, 1, &CHAT, 262_081), Err(Err::TooBig)); // 262,145 encrypted
    assert_eq!(admit(&mut s, 1, &CHAT, 262_080), Ok(())); // exactly 262,144
    assert_eq!(admit(&mut s, 1, &CHAT, 262_080), Err(Err::Duplicate));
    assert_eq!(s.charged_total(), 262_144);
    assert_eq!(s.counter(&CHAT), Some(262_144));
    // No space: nothing is reserved and nothing is written.
    let mut small = Store::create(&work("admission-small"), &KEY, 1_000);
    assert_eq!(admit(&mut small, 1, &CHAT, 2_000), Err(Err::NoSpace));
    assert_eq!(small.charged_total(), 0);
    assert_eq!(small.counter(&CHAT), None);
    assert!(small.file_names().is_empty());
    assert_eq!(admit(&mut small, 2, &CHAT, 900), Ok(())); // 916 fits
    assert_eq!(admit(&mut small, 3, &CHAT, 100), Err(Err::NoSpace)); // 916 + 116 > 1,000
}

#[test]
fn at_most_8_per_chat_and_64_per_phone() {
    let mut s = store("limits");
    for n in 0..8 {
        assert_eq!(admit(&mut s, n, &CHAT, 10), Ok(()));
    }
    assert_eq!(admit(&mut s, 8, &CHAT, 10), Err(Err::TooManyInChat));
    assert_eq!(admit(&mut s, 8, &CHAT2, 10), Ok(())); // another chat is fine
    // A published attachment is not incomplete: finishing one frees a slot.
    fill(&mut s, 0, 10);
    let want = sha(&data(10));
    assert_eq!(s.finish(&id(0), |b| sha(b) == want, None), Ok(PUBLISHED));
    assert_eq!(admit(&mut s, 9, &CHAT, 10), Ok(()));
    // 64 per phone: fill up with many chats (8 each).
    let mut n = 10u8;
    let mut chats = 2u8;
    while s
        .conn
        .query_row("SELECT COUNT(*) FROM attachments WHERE state<>3", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
        < 64
    {
        let chat = [chats; 33];
        if admit(&mut s, n, &chat, 10).is_err() {
            chats += 1;
            continue;
        }
        n += 1;
    }
    assert_eq!(admit(&mut s, 200, &[250; 33], 10), Err(Err::TooManyOnPhone));
}

#[test]
fn ranges_merge_overlap_and_the_257th_is_dropped() {
    let mut s = store("ranges");
    let p = 5_000u64;
    admit(&mut s, 1, &CHAT, p).unwrap();
    let d = data(p);
    // Out of order, then merged when adjacent.
    assert_eq!(
        s.write_range(&id(1), 1_000, &d[1_000..2_000], None)
            .unwrap(),
        vec![(1_000, 2_000)]
    );
    assert_eq!(
        s.write_range(&id(1), 0, &d[..500], None).unwrap(),
        vec![(0, 500), (1_000, 2_000)]
    );
    assert_eq!(
        s.write_range(&id(1), 500, &d[500..1_000], None).unwrap(),
        vec![(0, 2_000)]
    );
    // Overlap with the same bytes is fine; with different bytes it is dropped and nothing changes.
    assert_eq!(
        s.write_range(&id(1), 1_500, &d[1_500..2_500], None)
            .unwrap(),
        vec![(0, 2_500)]
    );
    let mut other = d[1_800..2_200].to_vec();
    other[10] ^= 1;
    assert_eq!(
        s.write_range(&id(1), 1_800, &other, None),
        Err(Err::DroppedRange)
    );
    assert_eq!(s.ranges(&id(1)).unwrap(), vec![(0, 2_500)]);
    // Outside the encrypted size, empty, and past u64: dropped.
    assert_eq!(
        s.write_range(&id(1), 5_000, &d[..100], None),
        Err(Err::DroppedRange)
    );
    assert_eq!(s.write_range(&id(1), 0, &[], None), Err(Err::DroppedRange));
    assert_eq!(
        s.write_range(&id(1), u64::MAX, &[1], None),
        Err(Err::DroppedRange)
    );
    // 256 separate ranges are kept; a 257th separate one is dropped (and sent again later).
    let mut t = store("ranges-257");
    let p = 4_000u64;
    admit(&mut t, 1, &CHAT, p).unwrap();
    let d = data(p);
    for k in 0..256u64 {
        t.write_range(
            &id(1),
            k * 2,
            &d[(k * 2) as usize..(k * 2 + 1) as usize],
            None,
        )
        .unwrap();
    }
    assert_eq!(t.ranges(&id(1)).unwrap().len(), 256);
    assert_eq!(
        t.write_range(&id(1), 600, &d[600..601], None),
        Err(Err::TooManyRanges)
    );
    assert_eq!(t.ranges(&id(1)).unwrap().len(), 256);
    // But a range that merges two existing ones is fine (it makes fewer, not more).
    assert!(t.write_range(&id(1), 1, &d[1..2], None).is_ok());
    assert_eq!(t.ranges(&id(1)).unwrap().len(), 255);
    // 256 ranges is the 4,096-byte ceiling of the column.
    assert_eq!(encode_ranges(&vec![(0, 1); 256]).len(), 4_096);
}

#[test]
fn a_range_is_acknowledged_only_after_its_commit() {
    for crash in [Step::AfterBytesWritten, Step::AfterBytesSynced] {
        let mut s = store(&format!("ack-{crash:?}"));
        admit(&mut s, 1, &CHAT, 3_000).unwrap();
        let d = data(3_000);
        // The sender gets no ACK, and after a restart the range is not recorded: it is simply received again.
        assert_eq!(
            s.write_range(&id(1), 0, &d[..1_000], Some(crash)),
            Err(Err::Crashed(crash))
        );
        let mut s = s.restart(&KEY);
        s.recover().unwrap();
        assert_eq!(s.ranges(&id(1)).unwrap(), vec![]);
        assert_eq!(
            s.write_range(&id(1), 0, &d[..1_000], None).unwrap(),
            vec![(0, 1_000)]
        );
        // After the commit, a restart keeps the range.
        let mut s = s.restart(&KEY);
        s.recover().unwrap();
        assert_eq!(s.ranges(&id(1)).unwrap(), vec![(0, 1_000)]);
    }
}

#[test]
fn publication_and_the_charge_stays_exactly_once() {
    let mut s = store("publish");
    let p = 70_000u64;
    admit(&mut s, 1, &CHAT, p).unwrap();
    let e = enc_of(p);
    assert_eq!(s.charged_total(), e);
    fill(&mut s, 1, p);
    assert_eq!(s.charged_total(), e);
    let want = sha(&data(p));
    assert_eq!(s.finish(&id(1), |b| sha(b) == want, None), Ok(PUBLISHED));
    assert_eq!(s.state(&id(1)), Some(PUBLISHED));
    assert_eq!(s.charged_total(), e);
    assert_eq!(s.counter(&CHAT), Some(e as i64));
    let fin = s.final_path(&id(1)).unwrap();
    assert_eq!(fs::read(fin).unwrap(), data(p));
    assert_eq!(s.file_names().len(), 1); // the staging name is gone
    // Not complete: finishing is refused and nothing moves.
    admit(&mut s, 2, &CHAT, 500).unwrap();
    assert_eq!(
        s.finish(&id(2), |_: &[u8]| true, None),
        Err(Err::WrongState(RECEIVING))
    );
}

#[test]
fn failed_validation_resets_then_a_second_failure_ends_it() {
    let mut s = store("reset");
    let p = 1_000u64;
    admit(&mut s, 1, &CHAT, p).unwrap();
    fill(&mut s, 1, p);
    assert_eq!(s.finish(&id(1), |_: &[u8]| false, None), Ok(RESETTING));
    // Receiving again: ranges cleared, file emptied, reservation kept, failure counted.
    assert_eq!(s.state(&id(1)), Some(RECEIVING));
    assert_eq!(s.ranges(&id(1)).unwrap(), vec![]);
    assert_eq!(s.staging_len(&id(1)), Some(0));
    assert_eq!(s.failure_count(&id(1)), 1);
    assert_eq!(s.charged_total(), enc_of(p));
    // It receives again from copies still arriving, and succeeds.
    fill(&mut s, 1, p);
    let want = sha(&data(p));
    assert_eq!(s.finish(&id(1), |b| sha(b) == want, None), Ok(PUBLISHED));
    // A second attachment fails twice: the file is deleted, the reservation released.
    admit(&mut s, 2, &CHAT, p).unwrap();
    fill(&mut s, 2, p);
    assert_eq!(s.finish(&id(2), |_: &[u8]| false, None), Ok(RESETTING));
    fill(&mut s, 2, p);
    assert_eq!(s.finish(&id(2), |_: &[u8]| false, None), Ok(DELETING));
    assert_eq!(s.state(&id(2)), None);
    assert_eq!(s.charged_total(), enc_of(p)); // only attachment 1 is charged now
    assert_eq!(s.counter(&CHAT), Some(enc_of(p) as i64));
    assert_eq!(s.file_names().len(), 1);
}

#[test]
fn crash_at_each_step_of_resetting() {
    for crash in [
        Step::CheckingCommitted,
        Step::ResetRowCommitted,
        Step::ResetFileEmptied,
    ] {
        let mut s = store(&format!("crash-reset-{crash:?}"));
        let p = 2_000u64;
        admit(&mut s, 1, &CHAT, p).unwrap();
        fill(&mut s, 1, p);
        assert_eq!(
            s.finish(&id(1), |_: &[u8]| false, Some(crash)),
            Err(Err::Crashed(crash))
        );
        if crash == Step::ResetRowCommitted {
            // Ranges were cleared before the file was touched: stale full bytes cannot look complete.
            assert!(s.staging_len(&id(1)).unwrap() > 0);
            assert!(!s.complete(&id(1)).unwrap());
        }
        let mut s = s.restart(&KEY);
        assert!(s.recover().unwrap().is_empty());
        assert_eq!(s.state(&id(1)), Some(RECEIVING), "{crash:?}");
        assert_eq!(s.charged_total(), enc_of(p), "{crash:?}");
        assert_eq!(s.counter(&CHAT), Some(enc_of(p) as i64));
        if crash == Step::CheckingCommitted {
            // Checking goes back to Receiving and is checked again: the bytes are all still there.
            assert!(s.complete(&id(1)).unwrap());
            let want = sha(&data(p));
            assert_eq!(s.finish(&id(1), |b| sha(b) == want, None), Ok(PUBLISHED));
        } else {
            assert_eq!(s.staging_len(&id(1)), Some(0));
            assert_eq!(s.ranges(&id(1)).unwrap(), vec![]);
            assert_eq!(s.failure_count(&id(1)), 1);
            fill(&mut s, 1, p);
            let want = sha(&data(p));
            assert_eq!(s.finish(&id(1), |b| sha(b) == want, None), Ok(PUBLISHED));
        }
        assert_eq!(s.charged_total(), enc_of(p));
    }
}

#[test]
fn crash_at_each_step_of_publishing() {
    for crash in [Step::PublishRowCommitted, Step::PublishRenamed] {
        let mut s = store(&format!("crash-publish-{crash:?}"));
        let p = 2_000u64;
        admit(&mut s, 1, &CHAT, p).unwrap();
        fill(&mut s, 1, p);
        let want = sha(&data(p));
        assert_eq!(
            s.finish(&id(1), |b| sha(b) == want, Some(crash)),
            Err(Err::Crashed(crash))
        );
        assert_eq!(s.state(&id(1)), Some(PUBLISHING));
        // The charge stays through Publishing, and a restart finishes it.
        assert_eq!(s.charged_total(), enc_of(p));
        let mut s = s.restart(&KEY);
        s.recover().unwrap();
        assert_eq!(s.state(&id(1)), Some(PUBLISHED), "{crash:?}");
        assert_eq!(fs::read(s.final_path(&id(1)).unwrap()).unwrap(), data(p));
        assert_eq!(s.file_names().len(), 1);
        assert_eq!(s.charged_total(), enc_of(p));
        // Recovering again changes nothing.
        s.recover().unwrap();
        assert_eq!(s.state(&id(1)), Some(PUBLISHED));
    }
    // Publishing with neither file left: back to Receiving with a new empty staging file and no ranges.
    let mut s = store("crash-publish-neither");
    admit(&mut s, 1, &CHAT, 500).unwrap();
    fill(&mut s, 1, 500);
    let staging = s.staging_path(&id(1)).unwrap();
    let _ = s.finish(&id(1), |_: &[u8]| true, Some(Step::PublishRowCommitted));
    fs::remove_file(staging).unwrap();
    let mut s = s.restart(&KEY);
    s.recover().unwrap();
    assert_eq!(s.state(&id(1)), Some(RECEIVING));
    assert_eq!(s.staging_len(&id(1)), Some(0));
    assert_eq!(s.ranges(&id(1)).unwrap(), vec![]);
    assert_eq!(s.charged_total(), enc_of(500));
}

#[test]
fn crash_during_deletion_leaves_no_orphan_and_releases_the_charge() {
    for crash in [Step::DeleteMarkCommitted, Step::DeleteFileRemoved] {
        let mut s = store(&format!("crash-delete-{crash:?}"));
        let p = 1_500u64;
        admit(&mut s, 1, &CHAT, p).unwrap();
        admit(&mut s, 2, &CHAT, p).unwrap();
        fill(&mut s, 1, p);
        assert_eq!(s.delete(&id(1), Some(crash)), Err(Err::Crashed(crash)));
        assert_eq!(s.state(&id(1)), Some(DELETING));
        let marks: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM file_delete_intents", [], |r| r.get(0))
            .unwrap();
        assert_eq!(marks, 1);
        let mut s = s.restart(&KEY);
        s.recover().unwrap();
        assert_eq!(s.state(&id(1)), None);
        let marks: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM file_delete_intents", [], |r| r.get(0))
            .unwrap();
        assert_eq!(marks, 0);
        assert_eq!(s.file_names().len(), 1, "{crash:?}"); // only attachment 2's staging file
        assert_eq!(s.charged_total(), enc_of(p));
        assert_eq!(s.counter(&CHAT), Some(enc_of(p) as i64));
        assert_eq!(s.state(&id(2)), Some(RECEIVING)); // the sweep never touched a Receiving file
    }
    // A crash during the second failure's deletion, through finish().
    let mut s = store("crash-delete-second-failure");
    admit(&mut s, 1, &CHAT, 800).unwrap();
    fill(&mut s, 1, 800);
    assert_eq!(s.finish(&id(1), |_: &[u8]| false, None), Ok(RESETTING));
    fill(&mut s, 1, 800);
    assert_eq!(
        s.finish(&id(1), |_: &[u8]| false, Some(Step::DeleteMarkCommitted)),
        Err(Err::Crashed(Step::DeleteMarkCommitted))
    );
    let mut s = s.restart(&KEY);
    s.recover().unwrap();
    assert_eq!(s.state(&id(1)), None);
    assert!(s.file_names().is_empty());
    assert_eq!(s.charged_total(), 0);
}

#[test]
fn start_up_cleanup_orphans_missing_files_and_the_published_file_gone() {
    let mut s = store("startup");
    admit(&mut s, 1, &CHAT, 1_000).unwrap(); // Receiving, will lose its staging file
    admit(&mut s, 2, &CHAT, 1_000).unwrap(); // Receiving, keeps ranges
    admit(&mut s, 3, &CHAT, 1_000).unwrap(); // Published, will lose its file
    let d = data(1_000);
    s.write_range(&id(1), 0, &d[..400], None).unwrap();
    s.write_range(&id(2), 0, &d[..400], None).unwrap();
    fill(&mut s, 3, 1_000);
    s.finish(&id(3), |_: &[u8]| true, None).unwrap();
    // An orphan file (no reference) and a file for an attachment whose manifest was never accepted.
    fs::write(work("startup").join("files").join("deadbeef"), b"orphan").unwrap();
    fs::remove_file(s.staging_path(&id(1)).unwrap()).unwrap();
    fs::remove_file(s.final_path(&id(3)).unwrap()).unwrap();
    let mut s = s.restart(&KEY);
    let missing = s.recover().unwrap();
    assert_eq!(missing, vec![id(3)]); // "Attachment missing"
    assert_eq!(s.state(&id(3)), Some(PUBLISHED));
    // A missing staging file is recreated empty with its ranges reset; an existing one keeps its ranges.
    assert_eq!(s.staging_len(&id(1)), Some(0));
    assert_eq!(s.ranges(&id(1)).unwrap(), vec![]);
    assert_eq!(s.ranges(&id(2)).unwrap(), vec![(0, 400)]);
    assert!(!s.file_names().contains(&"deadbeef".to_string()));
    assert_eq!(s.charged_total(), 3 * enc_of(1_000));
}

#[test]
fn quota_counters_are_recounted_from_the_rows_at_every_start() {
    let mut s = store("quota");
    admit(&mut s, 1, &CHAT, 1_000).unwrap();
    admit(&mut s, 2, &CHAT2, 2_000).unwrap();
    // Damage the running counters (a crash between a counter write and its row could do this).
    s.conn
        .execute(
            "UPDATE meta SET ival=999999 WHERE key LIKE 'space.chat.%'",
            [],
        )
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO meta(key, ival) VALUES('space.chat.ffff', 5)",
            [],
        )
        .unwrap();
    let mut s = s.restart(&KEY);
    s.recover().unwrap();
    assert_eq!(s.counter(&CHAT), Some(enc_of(1_000) as i64));
    assert_eq!(s.counter(&CHAT2), Some(enc_of(2_000) as i64));
    assert_eq!(s.counter(&[0xff, 0xff]), None); // a counter with no rows is dropped
    assert_eq!(s.charged_total(), enc_of(1_000) + enc_of(2_000));
    // The charge is the same at every state and after every restart.
    fill(&mut s, 1, 1_000);
    let before = s.charged_total();
    let _ = s.finish(&id(1), |_: &[u8]| true, Some(Step::PublishRowCommitted));
    for _ in 0..3 {
        s = s.restart(&KEY);
        s.recover().unwrap();
        assert_eq!(s.charged_total(), before);
    }
    // Clearing a chat's attachment releases exactly its charge.
    s.delete(&id(2), None).unwrap();
    assert_eq!(s.charged_total(), enc_of(1_000));
    assert_eq!(s.counter(&CHAT2), Some(0));
    // Space freed by a deletion is available again.
    let limit_left = s.limit - s.charged_total();
    assert!(limit_left >= enc_of(2_000));
}

// ----------------------------------------------------------------- item B: deletion keeps both names

/// Makes a file impossible to unlink by putting a non-empty directory where it was. `remove_file`
/// then fails with a real error that is not "not found" on Linux and on Windows alike, without
/// needing open handles or permissions tricks.
fn block(path: &std::path::Path) {
    let _ = fs::remove_file(path);
    fs::create_dir_all(path).unwrap();
    fs::write(path.join("child"), b"x").unwrap();
}
fn unblock(path: &std::path::Path) {
    fs::remove_dir_all(path).unwrap();
}
fn marks(s: &Store) -> i64 {
    s.conn
        .query_row("SELECT COUNT(*) FROM file_delete_intents", [], |r| r.get(0))
        .unwrap()
}
fn is_io(r: R) -> bool {
    matches!(r, Err(Err::Io(_)))
}

/// Retries outstanding deletions either by calling `retry_deleting` directly (the public method a later
/// caller can use; nothing calls it periodically yet) or by reopening, where `recover` does it.
fn retry(s: Store, reopen: bool) -> (Store, usize) {
    if reopen {
        let mut s = s.restart(&KEY);
        s.recover().unwrap();
        let n = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM attachments WHERE state=?1",
                [DELETING],
                |r| r.get::<_, i64>(0),
            )
            .unwrap() as usize;
        (s, n)
    } else {
        let mut s = s;
        let n = s.retry_deleting().unwrap();
        (s, n)
    }
}

#[test]
fn failed_unlink_keeps_marks_and_charge_until_the_file_is_gone() {
    for reopen in [false, true] {
        let p = 1_500u64;
        let mut s = store(&format!("b-unlink-{reopen}"));
        admit(&mut s, 1, &CHAT, p).unwrap();
        fill(&mut s, 1, p);
        assert_eq!(s.finish(&id(1), |_: &[u8]| true, None), Ok(PUBLISHED));
        let fin = s.final_path(&id(1)).unwrap();
        let staging = s.staging_path(&id(1)).unwrap();
        assert!(!staging.exists()); // renamed away: only the final name holds the bytes
        block(&fin);

        assert!(is_io(s.delete(&id(1), None)));
        assert_eq!(s.state(&id(1)), Some(DELETING));
        assert_eq!(marks(&s), 2, "both names are marked");
        assert_eq!(s.charged_total(), enc_of(p));
        assert_eq!(s.counter(&CHAT), Some(enc_of(p) as i64));

        // Still blocked: a retry (or reopen) changes nothing and open does not fail.
        let (s2, outstanding) = retry(s, reopen);
        let mut s = s2;
        assert_eq!(outstanding, 1);
        assert_eq!(s.state(&id(1)), Some(DELETING));
        assert_eq!(marks(&s), 2);
        assert_eq!(s.charged_total(), enc_of(p));
        assert!(fin.exists());
        // A repeated delete is safe and also keeps everything.
        assert!(is_io(s.delete(&id(1), None)));
        assert_eq!(s.charged_total(), enc_of(p));

        // Unblocked: the next retry removes the row, the marks and the charge together.
        unblock(&fin);
        let (s, _) = retry(s, reopen);
        assert_eq!(s.state(&id(1)), None);
        assert_eq!(marks(&s), 0);
        assert_eq!(s.charged_total(), 0);
        assert_eq!(s.counter(&CHAT).unwrap_or(0), 0);
        assert!(
            s.file_names().is_empty(),
            "no untracked file: {:?}",
            s.file_names()
        );
    }
}

#[test]
fn delete_after_a_failed_publication_rename_removes_the_staging_file() {
    // Publication records the final name first; if the rename then fails, the bytes are still under
    // the staging name. The old delete targeted the missing final name and left staging behind.
    for reopen in [false, true] {
        for blocked in [false, true] {
            let p = 1_500u64;
            let mut s = store(&format!("b-rename-{reopen}-{blocked}"));
            admit(&mut s, 1, &CHAT, p).unwrap();
            admit(&mut s, 2, &CHAT, p).unwrap();
            fill(&mut s, 1, p);
            let staging = s.staging_path(&id(1)).unwrap();
            let _ = s.finish(&id(1), |_: &[u8]| true, Some(Step::PublishRowCommitted));
            assert_eq!(s.state(&id(1)), Some(PUBLISHING));
            assert!(staging.exists()); // the rename never happened
            if blocked {
                block(&staging);
            }
            let r = s.delete(&id(1), None);
            if !blocked {
                assert_eq!(r, Ok(()));
                assert_eq!(s.state(&id(1)), None);
                assert_eq!(s.file_names().len(), 1); // only attachment 2's staging file
                assert_eq!(s.charged_total(), enc_of(p));
                continue;
            }
            assert!(is_io(r));
            assert_eq!(s.state(&id(1)), Some(DELETING));
            assert_eq!(marks(&s), 2);
            assert_eq!(s.charged_total(), 2 * enc_of(p));
            let (s2, outstanding) = retry(s, reopen);
            let s = s2;
            assert_eq!(outstanding, 1);
            assert!(staging.exists());
            assert_eq!(s.charged_total(), 2 * enc_of(p));
            unblock(&staging);
            let (s, _) = retry(s, reopen);
            assert_eq!(s.state(&id(1)), None);
            assert_eq!(marks(&s), 0);
            assert_eq!(s.charged_total(), enc_of(p));
            assert_eq!(s.counter(&CHAT), Some(enc_of(p) as i64));
            assert_eq!(s.file_names().len(), 1, "no untracked file");
            assert_eq!(s.state(&id(2)), Some(RECEIVING));
        }
    }
}

#[test]
fn retry_deleting_is_bounded_and_every_row_gets_its_turn() {
    // 40 Deleting rows over several chats (the per-chat slot limit is 8); the first 16 by ID are
    // obstructed. Repeated calls without reopening must still clear the later ones.
    let p = 100u64;
    let mut s = store("b-batch");
    let mut ids = vec![];
    for n in 1..=40u8 {
        let chat = [n / 8 + 4; 33];
        admit(&mut s, n, &chat, p).unwrap();
        ids.push(n);
    }
    let paths: Vec<_> = ids
        .iter()
        .map(|&n| s.staging_path(&id(n)).unwrap())
        .collect();
    for (i, path) in paths.iter().enumerate() {
        if i < 16 {
            block(path);
        }
    }
    for &n in &ids {
        assert!(is_io(s.delete(&id(n), None)) || s.state(&id(n)).is_none());
    }
    // The 24 unobstructed rows were removed by delete itself; 16 are stuck and still charged.
    assert_eq!(s.charged_total(), 16 * enc_of(p));
    assert_eq!(marks(&s), 16);

    // Obstruct 24 more by hand so there are 40 stuck rows: re-admit and block them all.
    for n in 17..=40u8 {
        let chat = [n / 8 + 4; 33];
        admit(&mut s, n, &chat, p).unwrap();
        block(&s.staging_path(&id(n)).unwrap());
        assert!(is_io(s.delete(&id(n), None)));
    }
    assert_eq!(s.charged_total(), 40 * enc_of(p));

    // Free the last 24 only. The first 16 stay obstructed through every call.
    for n in 17..=40u8 {
        let path = s.staging_path(&id(n)).unwrap();
        unblock(&path);
    }
    let mut calls = 0;
    let mut left = 40;
    while left > 16 && calls < 5 {
        let new_left = s.retry_deleting().unwrap();
        // At most 16 rows are attempted per call, so at most 16 can go.
        assert!(left - new_left <= Store::RETRY_BATCH);
        left = new_left;
        calls += 1;
    }
    // ceil(40/16) = 3 calls reach every row even though the first 16 never succeed.
    assert!(calls <= 3, "took {calls} calls");
    assert_eq!(left, 16);
    assert_eq!(s.charged_total(), 16 * enc_of(p));
    assert_eq!(marks(&s), 16);
    for n in 1..=16u8 {
        assert_eq!(
            s.state(&id(n)),
            Some(DELETING),
            "row {n} is still obstructed"
        );
    }
    for n in 17..=40u8 {
        assert_eq!(s.state(&id(n)), None);
    }
    // Once the first 16 are free, they go too and the quota is fully released.
    for &n in &ids[..16] {
        unblock(&s.staging_path(&id(n)).unwrap());
    }
    assert_eq!(s.retry_deleting().unwrap(), 0);
    assert_eq!(s.charged_total(), 0);
    assert_eq!(marks(&s), 0);
    assert!(s.file_names().is_empty());
}
