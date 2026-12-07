//! Backup and restore through the vault (the real storage layer): one transaction, an empty store
//! or a complete one, and the profile name and photo that live outside the engine state
//! (spec section 7, steps 5 to 8, and B2 failure handling).
use serde_json::{Value, json};
use std::path::PathBuf;
use yap_endpoint::{backup::body::Body, bytes, vault::Vault};

const KEY: [u8; 32] = [9u8; 32];
const NOW: u64 = 1_800_000_000_000;

fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("vault-work")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn run(v: &mut Vault, op: &str, args: Value, now: u64) -> Value {
    serde_json::from_str(&v.execute(&json!({"op": op, "args": args}).to_string(), now)).unwrap()
}

fn ok(v: &mut Vault, op: &str, args: Value, now: u64) -> Value {
    let out = run(v, op, args, now);
    assert_eq!(out["ok"], true, "{op}: {out}");
    out
}

#[test]
fn a_restore_through_the_vault_is_one_commit_with_the_name_and_photo() {
    let d = dir("backup-restore");
    // The old phone: a profile name and photo, and a backup.
    let mut old = Vault::open(&d.join("old.db"), &KEY).unwrap();
    let made = ok(&mut old, "init", json!({}), NOW);
    ok(&mut old, "profile_name_set", json!({"name": "Ravi"}), NOW);
    ok(
        &mut old,
        "profile_photo_set",
        json!({"data": bytes::encode(b"a tiny photo")}),
        NOW,
    );
    let exported = ok(&mut old, "backup_export", json!({}), NOW + 1);
    let body_b64 = exported["data"]["body"].as_str().unwrap().to_owned();
    let body = Body::decode(&bytes::decode(&body_b64, 3_000_000).unwrap())
        .unwrap()
        .body;
    assert_eq!(body.name, "Ravi");
    assert_eq!(body.photo, b"a tiny photo");

    // A new phone: nothing is stored. A damaged body leaves it empty (and the same restore can be
    // tried again), and the refusal never locks anything.
    let path = d.join("new.db");
    let mut new = Vault::open(&path, &KEY).unwrap();
    let mut damaged = bytes::decode(&body_b64, 3_000_000).unwrap();
    damaged[0] = b'X';
    let out = run(
        &mut new,
        "backup_restore",
        json!({"body": bytes::encode(&damaged)}),
        NOW + 2,
    );
    assert_eq!(out["ok"], false);
    assert_eq!(out["storage"], false);
    assert!(
        run(&mut new, "view", json!({}), NOW + 2)["ok"] == false,
        "a failed restore stored nothing: there is no identity yet"
    );
    assert!(run(&mut new, "profile_photo_get", json!({}), NOW + 2)["data"]["photo"].is_null());

    // The real one: the identity, the photo and the notices are all there after one call.
    let out = ok(
        &mut new,
        "backup_restore",
        json!({"body": body_b64}),
        NOW + 3,
    );
    assert_eq!(out["view"]["identity"], made["view"]["identity"]);
    assert_eq!(out["data"]["name"], "Ravi");
    assert!(out["data"].get("_meta").is_none());
    assert_eq!(out["view"]["backup"]["epoch"], (NOW + 3) / 1000);
    let photo = run(&mut new, "profile_photo_get", json!({}), NOW + 3);
    assert_eq!(
        bytes::decode(photo["data"]["photo"].as_str().unwrap(), 1000).unwrap(),
        b"a tiny photo"
    );
    // No invitation and no contact come with a restore.
    assert!(out["view"]["offer"].is_null());
    assert!(out["view"]["contacts"].as_array().unwrap().is_empty());

    // A second restore is refused and changes nothing; "init" on a stored identity is a view.
    let again = run(
        &mut new,
        "backup_restore",
        json!({"body": body_b64}),
        NOW + 4,
    );
    assert_eq!(again["ok"], false);
    assert!(again["error"].as_str().unwrap().contains("already has"));
    assert_eq!(
        ok(&mut new, "init", json!({}), NOW + 4)["view"]["identity"],
        made["view"]["identity"]
    );

    // After a restart the restored state is what was committed (the epoch, the identity).
    drop(new);
    let mut reopened = Vault::open(&path, &KEY).unwrap();
    let view = ok(&mut reopened, "view", json!({}), NOW + 5);
    assert_eq!(view["view"]["identity"], made["view"]["identity"]);
    assert_eq!(view["view"]["backup"]["epoch"], (NOW + 3) / 1000);
    assert!(view.get("state").is_none());
    // The sealed route: a key, a sealed export, and a restore from the container and the code.
    let code = yap_endpoint::backup::code::RecoveryCode::generate().display();
    ok(
        &mut reopened,
        "backup_key_set",
        json!({"code": code}),
        NOW + 6,
    );
    let sealed = ok(
        &mut reopened,
        "backup_export",
        json!({"sealed": true}),
        NOW + 7,
    );
    assert!(sealed["data"].get("container").is_some());
    let mut third = Vault::open(&d.join("third.db"), &KEY).unwrap();
    let out = ok(
        &mut third,
        "backup_restore",
        json!({"container": sealed["data"]["container"], "code": code}),
        NOW + 8,
    );
    assert_eq!(out["view"]["identity"], made["view"]["identity"]);
}
