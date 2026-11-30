use std::path::PathBuf;
use yap_endpoint::seen::*;
use yap_sqlcipher::{ENDPOINT_SQL, open};

fn db(name: &str) -> yap_sqlcipher::rusqlite::Connection {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("seen-work")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    open(&p.join("e.db"), &[3u8; 32], ENDPOINT_SQL).unwrap()
}
fn key(n: u32) -> Vec<u8> {
    let mut k = vec![5u8; 48];
    k[..4].copy_from_slice(&n.to_be_bytes());
    k
}

#[test]
fn a_last_copy_is_remembered_for_exactly_24_hours() {
    let c = db("life");
    assert!(record(&c, &key(1), 1_000).unwrap());
    assert!(seen(&c, &key(1), 1_000 + LIFE_MS - 1).unwrap());
    assert!(
        !seen(&c, &key(1), 1_000 + LIFE_MS).unwrap(),
        "ends at exactly seen + 24 hours"
    );
    assert!(
        record(&c, &key(1), 1_000 + LIFE_MS).unwrap(),
        "recorded afresh once it has ended"
    );
}

#[test]
fn recording_twice_inside_the_window_changes_nothing() {
    let c = db("twice");
    assert!(record(&c, &key(1), 10).unwrap());
    assert!(!record(&c, &key(1), 20).unwrap());
    let t: i64 = c
        .query_row("SELECT seen_ms FROM seen_last_copies", [], |r| r.get(0))
        .unwrap();
    assert_eq!(t, 10);
}

#[test]
fn when_full_the_oldest_record_is_dropped() {
    let c = db("cap");
    let tx = c.unchecked_transaction().unwrap();
    for i in 0..CAP as u32 {
        tx.execute(
            "INSERT INTO seen_last_copies VALUES (?1, ?2)",
            yap_sqlcipher::rusqlite::params![key(i), 1_000 + i as i64],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    assert!(record(&c, &key(CAP as u32), 500_000).unwrap());
    let n: i64 = c
        .query_row("SELECT COUNT(*) FROM seen_last_copies", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, CAP);
    assert!(!seen(&c, &key(0), 500_000).unwrap(), "the oldest went");
    assert!(seen(&c, &key(1), 500_000).unwrap());
}

#[test]
fn records_survive_a_restart() {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("seen-work")
        .join("restart");
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    {
        let c = open(&p.join("e.db"), &[3u8; 32], ENDPOINT_SQL).unwrap();
        record(&c, &key(9), 100).unwrap();
    }
    let c = open(&p.join("e.db"), &[3u8; 32], "").unwrap();
    assert!(seen(&c, &key(9), 200).unwrap());
}
