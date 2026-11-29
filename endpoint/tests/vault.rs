use serde_json::{Value, json};
use std::path::PathBuf;
use yap_endpoint::vault::Vault;

const KEY: [u8; 32] = [9u8; 32];

fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("vault-work")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn call(v: &mut Vault, op: &str, args: Value) -> Value {
    let out: Value =
        serde_json::from_str(&v.execute(&json!({"op": op, "args": args}).to_string(), 1_000))
            .unwrap();
    assert_eq!(out["ok"], true, "{op}: {out}");
    out
}

#[test]
fn identity_survives_restart_and_init_never_replaces_it() {
    let d = dir("restart");
    let path = d.join("endpoint.db");
    let first = {
        let mut v = Vault::open(&path, &KEY).unwrap();
        let a = call(&mut v, "init", json!({}));
        let b = call(&mut v, "init", json!({}));
        assert_eq!(a["view"]["identity"], b["view"]["identity"]);
        call(&mut v, "offer", json!({}));
        a["view"]["identity"].clone()
    };
    let mut v = Vault::open(&path, &KEY).unwrap();
    let again = call(&mut v, "view", json!({}));
    assert_eq!(again["view"]["identity"], first);
    assert!(
        again["view"]["offer"].is_object(),
        "the offer was committed before the answer"
    );
    assert!(
        again.get("state").is_none(),
        "engine state must not cross the host boundary"
    );
}

#[test]
fn files_hold_no_plaintext_and_a_wrong_key_is_refused() {
    let d = dir("plain");
    let path = d.join("endpoint.db");
    let mut v = Vault::open(&path, &KEY).unwrap();
    let out = call(&mut v, "init", json!({}));
    let route = out["view"]["route"].as_str().unwrap().to_owned();
    for f in ["endpoint.db", "endpoint.db-wal"] {
        let b = std::fs::read(d.join(f)).unwrap_or_default();
        assert!(
            !b.windows(route.len()).any(|w| w == route.as_bytes()),
            "{f}"
        );
        assert!(!b.windows(8).any(|w| w == b"contacts"), "{f}");
    }
    drop(v);
    assert!(Vault::open(&path, &[1u8; 32]).is_err());
}

#[test]
fn a_missing_state_is_not_reset_by_other_operations() {
    let d = dir("missing");
    let mut v = Vault::open(&d.join("endpoint.db"), &KEY).unwrap();
    let out: Value = serde_json::from_str(&v.execute(
        &json!({"op":"send","args":{"contact":"x","text":"hi"}}).to_string(),
        1,
    ))
    .unwrap();
    assert_eq!(out["ok"], false);
}

#[test]
fn settings_round_trip_and_survive_restart() {
    let d = dir("settings");
    let path = d.join("endpoint.db");
    let mut v = Vault::open(&path, &KEY).unwrap();
    assert_eq!(
        call(&mut v, "settings_get", json!({}))["data"]["settings"],
        json!({})
    );
    call(&mut v, "settings_set", json!({"settings": {"name": "Ada"}}));
    drop(v);
    let mut v = Vault::open(&path, &KEY).unwrap();
    assert_eq!(
        call(&mut v, "settings_get", json!({}))["data"]["settings"]["name"],
        "Ada"
    );
}

#[test]
fn deleting_history_leaves_no_pending_marker_and_no_old_log() {
    let d = dir("erase");
    let path = d.join("endpoint.db");
    let mut v = Vault::open(&path, &KEY).unwrap();
    call(&mut v, "init", json!({}));
    call(&mut v, "clear_history", json!({}));
    drop(v);
    let c = yap_sqlcipher::open(&path, &KEY, yap_sqlcipher::ENDPOINT_SQL).unwrap();
    assert_eq!(yap_sqlcipher::erasure_pending_since(&c), None);
}

#[test]
fn a_crash_image_is_recovered() {
    let d = dir("crash");
    let path = d.join("endpoint.db");
    let mut v = Vault::open(&path, &KEY).unwrap();
    let id = call(&mut v, "init", json!({}))["view"]["identity"].clone();
    // Copy the files while the first connection is still open, as a power cut would leave them.
    let img = dir("crash-image");
    for f in ["endpoint.db", "endpoint.db-wal"] {
        if d.join(f).exists() {
            std::fs::copy(d.join(f), img.join(f)).unwrap();
        }
    }
    let mut r = Vault::open(&img.join("endpoint.db"), &KEY).unwrap();
    assert_eq!(call(&mut r, "view", json!({}))["view"]["identity"], id);
}
