//! A group's picture reaches every member (group mechanics 2a): the phone that set it sends it as a
//! hidden group attachment, members keep it only if it matches the signed info, a member who joins
//! later gets it too, and it never shows as a chat message. Runs through real vaults, because the
//! vault sends and adopts the picture. Helpers follow `group_info.rs`.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::path::PathBuf;
use yap_endpoint::{bytes, vault::Vault};

const KEY: [u8; 32] = [5u8; 32];
const NAME: &str = "yap-group-photo";

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("group-photo-sync")
        .join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

struct P {
    v: Vault,
    view: Value,
    /// Milliseconds added to the clock, to let time pass.
    skew: u64,
}

impl P {
    fn new(d: &std::path::Path, name: &str) -> Self {
        let mut v = Vault::open(&d.join(name), &KEY).unwrap();
        let out: Value =
            serde_json::from_str(&v.execute(&json!({"op":"init","args":{}}).to_string(), now()))
                .unwrap();
        Self {
            v,
            view: out["view"].clone(),
            skew: 0,
        }
    }
    fn try_call(&mut self, op: &str, args: Value) -> Result<Value, String> {
        let out: Value = serde_json::from_str(
            &self
                .v
                .execute(&json!({"op":op,"args":args}).to_string(), now() + self.skew),
        )
        .unwrap();
        if out["ok"] != true {
            return Err(out["error"].to_string());
        }
        if out["view"].is_object() {
            self.view = out["view"].clone();
        }
        Ok(out["data"].clone())
    }
    fn call(&mut self, op: &str, args: Value) -> Value {
        self.try_call(op, args)
            .unwrap_or_else(|e| panic!("{op}: {e}"))
    }
    fn group(&self) -> Value {
        self.view["groups"]["list"][0].clone()
    }
    fn chat(&self, group: &str) -> Vec<Value> {
        self.view["groups"]["chats"][group]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
}

fn link(a: &mut P, b: &mut P, n: u32) {
    let mut to_b: VecDeque<Value> = VecDeque::new();
    let mut to_a: VecDeque<Value> = VecDeque::new();
    to_b.extend(
        a.call("pair_tick", json!({"links":[n],"my_name":"A"}))["frames"]
            .as_array()
            .unwrap()
            .clone(),
    );
    to_a.extend(
        b.call("pair_tick", json!({"links":[n],"my_name":"B"}))["frames"]
            .as_array()
            .unwrap()
            .clone(),
    );
    let mut guard = 0;
    while !to_a.is_empty() || !to_b.is_empty() {
        guard += 1;
        assert!(guard < 300, "frames did not settle");
        if let Some(f) = to_b.pop_front()
            && let Ok(r) = b.try_call(
                "link_frame",
                json!({"link":n,"kind":f["kind"],"bytes":f["bytes"],"my_name":"B"}),
            )
        {
            to_a.extend(r["frames"].as_array().unwrap().clone());
        }
        if let Some(f) = to_a.pop_front()
            && let Ok(r) = a.try_call(
                "link_frame",
                json!({"link":n,"kind":f["kind"],"bytes":f["bytes"],"my_name":"A"}),
            )
        {
            to_b.extend(r["frames"].as_array().unwrap().clone());
        }
    }
}

fn join(inviter: &mut P, joiner: &mut P, group: &str, n: u32) {
    inviter.call("offer", json!({}));
    joiner.call("offer", json!({}));
    inviter.call("group_invite", json!({"group": group}));
    let (qa, qb) = (
        inviter.view["offer"]["qr"].clone(),
        joiner.view["offer"]["qr"].clone(),
    );
    inviter.call("scan", json!({"qr": qb, "name": "Joiner"}));
    joiner.call(
        "scan",
        json!({"qr": qa, "name": "Inviter", "join_group": true}),
    );
    link(inviter, joiner, n);
    let attempt = joiner.view["groups"]["joins"][0]["attempt"].clone();
    let out = joiner.call("group_join_send", json!({"attempt": attempt}));
    for f in out["frames"].as_array().unwrap() {
        inviter.call(
            "link_frame",
            json!({"link":n,"kind":f["kind"],"bytes":f["bytes"]}),
        );
    }
    inviter.call("link_lost", json!({"link": n}));
    joiner.call("link_lost", json!({"link": n}));
}

/// Moves every queued envelope from `from` to `to`.
fn carry(from: &mut P, to: &mut P) {
    let packets: Vec<Value> = from.call("pending", json!({"force":true}))["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "envelope")
        .cloned()
        .collect();
    for p in packets {
        let _ = to.try_call("receive", json!({"bytes": p["bytes"]}));
    }
}

fn settle(phones: &mut [&mut P]) {
    for _ in 0..6 {
        for p in phones.iter_mut() {
            p.call("group_tick", json!({}));
        }
        let n = phones.len();
        for i in 0..n {
            for j in 0..n {
                if i != j {
                    let (a, b) = if i < j {
                        let (l, r) = phones.split_at_mut(j);
                        (&mut *l[i], &mut *r[0])
                    } else {
                        let (l, r) = phones.split_at_mut(i);
                        (&mut *r[0], &mut *l[j])
                    };
                    carry(a, b);
                }
            }
        }
    }
}

fn admit(sponsor: &mut P, approver: &mut P, others: &mut [&mut P], group: &str) {
    let mut all: Vec<&mut P> = vec![&mut *sponsor, &mut *approver];
    all.append(&mut others.iter_mut().map(|p| &mut **p).collect());
    settle(&mut all);
    let open = approver.group()["requests"][0].clone();
    let proposal = open["proposal"].clone();
    assert!(proposal.is_string(), "one open request: {open}");
    approver.call(
        "group_approve",
        json!({"group": group, "proposal": proposal, "age_ms": 1_000}),
    );
    let mut all: Vec<&mut P> = vec![&mut *sponsor, &mut *approver];
    all.append(&mut others.iter_mut().map(|p| &mut **p).collect());
    settle(&mut all);
    sponsor.call(
        "group_admit",
        json!({"group": group, "proposal": proposal, "age_ms": 60_000}),
    );
}

fn picture(n: usize, seed: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 + seed) as u8).collect()
}

/// Sets `photo` as the group's picture from `p` (the info needs its hash and size).
fn set_photo(p: &mut P, group: &str, photo: &[u8]) {
    let put = p.call("group_photo_put", json!({"bytes": bytes::encode(photo)}));
    p.call(
        "group_info_set",
        json!({"group": group, "name": "Walkers", "photo_hash": put["hash"], "photo_size": put["size"]}),
    );
}

fn have(p: &P) -> Value {
    p.group()["info"]["photo"]["have"].clone()
}

fn held(p: &mut P, hash: &Value) -> Option<Vec<u8>> {
    let got = p.call("group_photo_get", json!({"hash": hash}));
    got["bytes"]
        .as_str()
        .map(|b| bytes::decode(b, 300_000).unwrap())
}

fn two(name: &str) -> (P, P, String) {
    let d = dir(name);
    let (mut a, mut b) = (P::new(&d, "a.db"), P::new(&d, "b.db"));
    let made = a.call("group_create", json!({"minutes": 1, "name": "Walkers"}));
    let group = made["group"].as_str().unwrap().to_owned();
    join(&mut a, &mut b, &group, 1);
    settle(&mut [&mut a, &mut b]);
    (a, b, group)
}

#[test]
fn a_picture_set_on_one_phone_reaches_the_other_member_and_is_not_a_chat_message() {
    let (mut a, mut b, group) = two("two");
    let photo = picture(200_000, 7);
    set_photo(&mut a, &group, &photo);
    assert!(
        b.group()["info"]["photo"].is_null(),
        "not yet sent to the other phone"
    );
    settle(&mut [&mut a, &mut b]);
    assert_eq!(have(&a), true);
    assert_eq!(have(&b), true, "the picture arrived: {}", b.group()["info"]);
    let hash = b.group()["info"]["photo"]["hash"].clone();
    assert_eq!(held(&mut b, &hash).unwrap(), photo);
    // It is a hidden attachment: neither phone shows it as a chat message.
    for p in [&a, &b] {
        assert!(
            p.chat(&group)
                .iter()
                .all(|m| m["attachment"]["name"] != NAME)
        );
    }
    // Settling again sends nothing more: the picture is sent once for this member set.
    let before = a.view["attachments"].as_object().unwrap().len();
    settle(&mut [&mut a, &mut b]);
    assert_eq!(a.view["attachments"].as_object().unwrap().len(), before);
    // The other phone, which is not the author, never sends it.
    assert_eq!(b.view["attachments"].as_object().unwrap().len(), before);
}

#[test]
fn a_member_who_joins_later_gets_the_current_picture() {
    let (mut a, mut b, group) = two("late");
    let photo = picture(150_000, 3);
    set_photo(&mut a, &group, &photo);
    settle(&mut [&mut a, &mut b]);
    assert_eq!(have(&b), true);
    let d = dir("late-c");
    let mut c = P::new(&d, "c.db");
    join(&mut a, &mut c, &group, 2);
    admit(&mut a, &mut b, &mut [&mut c], &group);
    settle(&mut [&mut a, &mut b, &mut c]);
    assert_eq!(c.group()["members"], 3);
    assert_eq!(have(&c), true, "the joiner has it: {}", c.group()["info"]);
    let hash = c.group()["info"]["photo"]["hash"].clone();
    assert_eq!(held(&mut c, &hash).unwrap(), photo);
    assert!(
        c.chat(&group)
            .iter()
            .all(|m| m["attachment"]["name"] != NAME)
    );
}

#[test]
fn a_file_that_does_not_match_the_signed_picture_is_ignored() {
    let (mut a, mut b, group) = two("wrong");
    // The info names a picture this phone does not hold, so nobody sends it.
    let real = picture(100_000, 1);
    let hash = bytes::encode(&Sha256::digest(&real));
    a.call(
        "group_info_set",
        json!({"group": group, "name": "Walkers", "photo_hash": hash, "photo_size": real.len()}),
    );
    settle(&mut [&mut a, &mut b]);
    assert_eq!(have(&b), false);
    // A member sends another file under the picture's name, same size: it is not adopted.
    let fake = picture(100_000, 2);
    b.call(
        "group_send_attachment",
        json!({"group": group, "kind": 1, "name": NAME, "mime": "image/jpeg", "data": bytes::encode(&fake)}),
    );
    settle(&mut [&mut a, &mut b]);
    assert_eq!(have(&a), false);
    assert_eq!(have(&b), false);
    // The real one, from any member, is adopted.
    b.call(
        "group_send_attachment",
        json!({"group": group, "kind": 1, "name": NAME, "mime": "image/jpeg", "data": bytes::encode(&real)}),
    );
    settle(&mut [&mut a, &mut b]);
    assert_eq!(have(&a), true);
    assert_eq!(held(&mut a, &json!(hash)).unwrap(), real);
}

/// The key can reach a member after the picture, which is then dropped and nobody is told, so the
/// author sends it again after 5 minutes, 1 hour and 1 day, and then stops.
#[test]
fn the_author_sends_the_picture_again_after_a_while_and_then_stops() {
    let (mut a, mut b, group) = two("again");
    set_photo(&mut a, &group, &picture(100_000, 9));
    settle(&mut [&mut a, &mut b]);
    let count = |a: &P| a.view["attachments"].as_object().unwrap().len();
    let first = count(&a);
    let minute = 60_000u64;
    // (time passed since the start, sends so far after ticking at that time)
    for (at, extra) in [
        (minute, 0),
        (6 * minute, 1),
        (10 * minute, 1),
        (70 * minute, 2),
        (24 * 60 * minute, 2),
        (24 * 60 * minute + 71 * minute, 3),
        (10 * 24 * 60 * minute, 3),
    ] {
        a.skew = at;
        a.call("group_tick", json!({}));
        assert_eq!(count(&a), first + extra, "at {} minutes", at / minute);
    }
}

#[test]
fn a_picture_chosen_when_the_group_is_made_reaches_the_other_founder() {
    let d = dir("made");
    let (mut a, mut b) = (P::new(&d, "a.db"), P::new(&d, "b.db"));
    let photo = picture(240_000, 5);
    let put = a.call("group_photo_put", json!({"bytes": bytes::encode(&photo)}));
    let made = a.call(
        "group_create",
        json!({"minutes": 1, "name": "Walkers", "photo_hash": put["hash"], "photo_size": put["size"]}),
    );
    let group = made["group"].as_str().unwrap().to_owned();
    join(&mut a, &mut b, &group, 1);
    settle(&mut [&mut a, &mut b]);
    assert_eq!(have(&a), true, "{}", a.group()["info"]);
    assert_eq!(have(&b), true, "{}", b.group()["info"]);
}
