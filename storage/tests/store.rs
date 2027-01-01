use yap_sqlcipher::*;

const KEY: Key = [7u8; 32];

fn dir(name: &str) -> std::path::PathBuf {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("test-work")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn settings_match_gate_one_and_data_survives_reopen() {
    let d = dir("settings");
    let path = d.join("e.db");
    let c = open(&path, &KEY, ENDPOINT_SQL).unwrap();
    let get = |q: &str| -> String {
        c.query_row(q, [], |r| {
            r.get::<_, rusqlite::types::Value>(0)
                .map(|v| format!("{v:?}"))
        })
        .unwrap()
    };
    assert!(get("PRAGMA journal_mode").to_lowercase().contains("wal"));
    assert_eq!(get("PRAGMA synchronous"), "Integer(2)");
    assert_eq!(get("PRAGMA secure_delete"), "Integer(1)");
    assert_eq!(get("PRAGMA auto_vacuum"), "Integer(2)");
    assert_eq!(get("PRAGMA cipher_page_size"), "Text(\"4096\")");
    assert!(
        get("PRAGMA cipher_provider")
            .to_lowercase()
            .contains("libtomcrypt")
    );
    c.execute("INSERT INTO meta(key, bval) VALUES ('k', x'0102')", [])
        .unwrap();
    drop(c);
    let c = open(&path, &KEY, ENDPOINT_SQL).unwrap();
    let v: Vec<u8> = c
        .query_row("SELECT bval FROM meta WHERE key='k'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, [1, 2]);
}

#[test]
fn wrong_key_and_plain_text_files_are_refused() {
    let d = dir("wrongkey");
    let path = d.join("e.db");
    drop(open(&path, &KEY, ENDPOINT_SQL).unwrap());
    assert!(open(&path, &[8u8; 32], ENDPOINT_SQL).is_err());
    let junk = d.join("junk.db");
    std::fs::write(&junk, vec![0x41u8; 20_000]).unwrap();
    assert!(open(&junk, &KEY, ENDPOINT_SQL).is_err());
}

#[test]
fn nothing_readable_in_the_files() {
    let d = dir("plain");
    let path = d.join("e.db");
    let c = open(&path, &KEY, ENDPOINT_SQL).unwrap();
    c.execute(
        "INSERT INTO meta(key, bval) VALUES ('k', ?1)",
        [b"PLAINTEXT-MARKER-0123456789".to_vec()],
    )
    .unwrap();
    for f in ["e.db", "e.db-wal"] {
        let b = std::fs::read(d.join(f)).unwrap_or_default();
        assert!(!b.windows(14).any(|w| w == b"PLAINTEXT-MARK"), "{f}");
    }
}

#[test]
fn erasure_marker_is_cleared_only_after_a_truncating_checkpoint() {
    let d = dir("erasure");
    let c = open(&d.join("e.db"), &KEY, ENDPOINT_SQL).unwrap();
    assert!(finish_erasure(&c).unwrap());
    set_erasure_pending(&c, 5).unwrap();
    set_erasure_pending(&c, 99).unwrap();
    assert_eq!(erasure_pending_since(&c), Some(5));
    assert!(finish_erasure(&c).unwrap());
    assert_eq!(erasure_pending_since(&c), None);
    let wal = std::fs::metadata(d.join("e.db-wal"))
        .map(|m| m.len())
        .unwrap_or(0);
    assert!(wal < 8192);
}

/// Names of everything in the schema, and the auto-vacuum mode.
fn shape(c: &rusqlite::Connection) -> (Vec<String>, i64) {
    let names = c
        .prepare("SELECT name FROM sqlite_master ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let vacuum = c.query_row("PRAGMA auto_vacuum", [], |r| r.get(0)).unwrap();
    (names, vacuum)
}

#[test]
fn an_empty_file_left_behind_gets_its_tables() {
    let d = dir("emptyfile");
    let whole = shape(&open(&d.join("whole.db"), &KEY, ENDPOINT_SQL).unwrap());
    assert_eq!(whole.1, 2);
    let path = d.join("e.db");
    std::fs::write(&path, b"").unwrap();
    assert_eq!(shape(&open(&path, &KEY, ENDPOINT_SQL).unwrap()), whole);
}

#[test]
fn a_creation_cut_short_leaves_no_tables_and_is_finished_next_time() {
    let d = dir("cutshort");
    // The carrier schema holds a trigger, which has a BEGIN ... END of its own.
    for (name, schema) in [("e", ENDPOINT_SQL), ("c", CARRIER_SQL)] {
        let whole = shape(&open(&d.join(format!("{name}-whole.db")), &KEY, schema).unwrap());
        let path = d.join(format!("{name}.db"));
        assert!(open(&path, &KEY, &format!("{schema}\nNOT SQL;")).is_err());
        assert!(shape(&open(&path, &KEY, "").unwrap()).0.is_empty());
        assert_eq!(shape(&open(&path, &KEY, schema).unwrap()), whole);
    }
}

#[test]
fn an_existing_database_is_left_alone_and_a_wrong_key_changes_nothing() {
    let d = dir("untouched");
    let path = d.join("e.db");
    let c = open(&path, &KEY, ENDPOINT_SQL).unwrap();
    c.execute("INSERT INTO meta(key, ival) VALUES ('k', 1)", [])
        .unwrap();
    let before = shape(&c);
    drop(c);
    let bytes = std::fs::read(&path).unwrap();
    assert!(open(&path, &[8u8; 32], ENDPOINT_SQL).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let c = open(&path, &KEY, "CREATE TABLE extra(x);").unwrap();
    assert_eq!(shape(&c), before);
    let v: i64 = c
        .query_row("SELECT ival FROM meta WHERE key='k'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 1);
}
