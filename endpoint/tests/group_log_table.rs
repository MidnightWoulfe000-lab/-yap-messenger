//! Group events live in the typed `group_log` table, committed with the snapshot, and come back
//! after a restart (stage 7b, typed storage slice).
use serde_json::{Value, json};
use std::path::PathBuf;
use yap_endpoint::{bytes, vault::Vault};
use yap_groups::{BUNDLE_LEN, Body, Event, GroupId, Identity, JoinRequest, Origin, Settings};
use yap_sqlcipher::open;

const KEY: [u8; 32] = [9u8; 32];

fn call(v: &mut Vault, op: &str, args: Value) -> Value {
    let out: Value =
        serde_json::from_str(&v.execute(&json!({"op": op, "args": args}).to_string(), 1_000))
            .unwrap();
    assert_eq!(out["ok"], true, "{op}: {out}");
    out
}

fn request(who: &Identity, group: GroupId) -> JoinRequest {
    let k = who.key().0;
    JoinRequest::sign(who, group, vec![k[0]; BUNDLE_LEN], [k[1]; 32]).unwrap()
}

fn genesis(group: GroupId) -> Event {
    let (a, b) = (Identity::from_seed([1; 32]), Identity::from_seed([2; 32]));
    let k = a.key().0;
    Event::create(
        &a,
        group,
        vec![],
        Body::Genesis {
            settings: Settings::new(1, true, true, true, false).unwrap(),
            second: request(&b, group),
            author_bundle: vec![k[0]; BUNDLE_LEN],
            author_fallback: [k[1]; 32],
            origin: Origin::Ordinary,
        },
    )
    .unwrap()
}

#[test]
fn events_are_rows_in_group_log_and_survive_a_restart() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/vault-work/group-log-table");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("endpoint.db");
    let group = GroupId([5; 16]);
    let event = genesis(group);
    {
        let mut v = Vault::open(&path, &KEY).unwrap();
        call(&mut v, "init", json!({}));
        call(
            &mut v,
            "group_event",
            json!({"event": bytes::encode(&event.encode())}),
        );
    }
    let conn = open(&path, &KEY, "").unwrap();
    let (n, valid, depth, active, by_super): (i64, i64, i64, i64, i64) = conn
        .query_row(
            "SELECT count(*), min(valid), min(depth), min(active_count_before), min(by_super_admin) FROM group_log WHERE group_id = ?1",
            [group.0.as_slice()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap();
    assert_eq!(
        (n, valid, depth),
        (1, 1, 0),
        "the genesis is one valid row at depth 0"
    );
    let _ = (active, by_super);
    let snapshot: Vec<u8> = conn
        .query_row(
            "SELECT bval FROM meta WHERE key = 'endpoint.state.v1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&snapshot).contains(&bytes::encode(&event.encode())),
        "the snapshot no longer carries the event bytes"
    );
    drop(conn);

    let mut v = Vault::open(&path, &KEY).unwrap();
    let view = call(&mut v, "view", json!({}));
    assert_eq!(view["view"]["groups"]["list"][0]["events"], 1);
    assert_eq!(view["view"]["groups"]["list"][0]["members"], 2);
}
