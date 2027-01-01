//! Settings, "Clear message history": one-to-one and group messages go with their files; friends'
//! profile pictures, groups and whatever is waiting to send stay. Runs through real vaults, because
//! the vault decides which files are deleted. Helpers follow `group_photo_sync.rs`.
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use yap_endpoint::{attachments::Store, bytes, vault::Vault};

const KEY: [u8; 32] = [5u8; 32];

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("clear-history")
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
        // Acknowledged, so that only what is newly queued is waiting next time.
        if let Ok(got) = to.try_call("receive", json!({"bytes": p["bytes"]}))
            && got["custody"].is_string()
        {
            from.call("ack", json!({"key": got["custody"]}));
        }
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

/// The envelopes `p` is waiting to send.
fn waiting(p: &mut P) -> Vec<Value> {
    p.call("pending", json!({"force":true}))["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "envelope")
        .cloned()
        .collect()
}

fn hand(from: &mut P, to: &mut P, packets: &[Value]) {
    for p in packets {
        let got = to.call("receive", json!({"bytes": p["bytes"]}));
        from.call("ack", json!({"key": got["custody"]}));
    }
}

fn data(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 + 7) as u8).collect()
}

/// Two friends who are also in a group together.
fn two(d: &std::path::Path) -> (P, P, String) {
    let (mut a, mut b) = (P::new(d, "a.db"), P::new(d, "b.db"));
    let made = a.call("group_create", json!({"minutes": 1, "name": "Walkers"}));
    let group = made["group"].as_str().unwrap().to_owned();
    // Friends first: a group join alone makes no contact.
    a.call("offer", json!({}));
    b.call("offer", json!({}));
    let (qa, qb) = (a.view["offer"]["qr"].clone(), b.view["offer"]["qr"].clone());
    a.call("scan", json!({"qr": qb, "name": "Bob"}));
    b.call("scan", json!({"qr": qa, "name": "Alice"}));
    link(&mut a, &mut b, 1);
    a.call("link_lost", json!({"link": 1}));
    b.call("link_lost", json!({"link": 1}));
    join(&mut a, &mut b, &group, 2);
    settle(&mut [&mut a, &mut b]);
    (a, b, group)
}

impl P {
    fn friend(&mut self) -> String {
        self.call("view", json!({}));
        self.view["contacts"][0]["id"].as_str().unwrap().to_owned()
    }
    fn messages(&mut self) -> Vec<Value> {
        self.call("view", json!({}));
        self.view["messages"].as_array().unwrap().clone()
    }
    fn group_chat(&mut self, group: &str) -> Vec<Value> {
        self.call("view", json!({}));
        self.view["groups"]["chats"][group]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
    /// The friend's or this phone's own profile picture message.
    fn avatar(&mut self, mine: bool) -> Option<String> {
        self.messages()
            .iter()
            .find(|m| m["attachment"]["name"] == "yap-avatar" && m["mine"] == mine)
            .map(|m| m["attachment"]["id"].as_str().unwrap().to_owned())
    }
    fn fetch(&mut self, id: &str) -> Vec<u8> {
        let got = self.call("attachment_get", json!({"id": id}));
        bytes::decode(got["bytes"].as_str().unwrap(), 300_000).unwrap()
    }
    fn set_photo(&mut self, photo: &[u8]) {
        self.call("profile_photo_set", json!({"data": bytes::encode(photo)}));
        // The picture is queued by the next ordinary request.
        self.call("view", json!({}));
    }
}

fn files(d: &std::path::Path, name: &str) -> usize {
    let folder = d.join(name).with_extension("attachments").join("files");
    std::fs::read_dir(folder).unwrap().count()
}

fn photo_args(mut to: Value, n: usize) -> Value {
    to["kind"] = json!(1);
    to["name"] = json!("p.jpg");
    to["mime"] = json!("image/jpeg");
    to["data"] = json!(bytes::encode(&data(n)));
    to
}

#[test]
fn group_messages_go_with_their_files_and_the_group_still_works() {
    let d = dir("group");
    let (mut a, mut b, group) = two(&d);
    a.call(
        "group_send_attachment",
        photo_args(json!({"group": group}), 70_000),
    );
    a.call("group_send", json!({"group": group, "text": "look"}));
    settle(&mut [&mut a, &mut b]);
    assert_eq!(b.group_chat(&group).len(), 2);
    assert_eq!(files(&d, "b.db"), 1);
    let members = b.view["groups"]["list"][0]["members"].clone();

    // One message of each kind is still waiting when b clears.
    let friend = b.friend();
    b.call("send", json!({"contact": friend, "text": "queued friend"}));
    b.call(
        "group_send",
        json!({"group": group, "text": "queued group"}),
    );
    b.call("clear_history", json!({}));

    assert!(b.group_chat(&group).is_empty(), "the group chat is empty");
    assert!(b.messages().is_empty());
    assert_eq!(files(&d, "b.db"), 0, "the group photo's file is deleted");
    assert_eq!(b.view["groups"]["list"][0]["members"], members);

    settle(&mut [&mut a, &mut b]);
    assert!(a.messages().iter().any(|m| m["body"] == "queued friend"));
    assert!(
        a.group_chat(&group)
            .iter()
            .any(|m| m["text"] == "queued group")
    );
    a.call("group_send", json!({"group": group, "text": "after"}));
    b.call("group_send", json!({"group": group, "text": "reply"}));
    settle(&mut [&mut a, &mut b]);
    assert!(b.group_chat(&group).iter().any(|m| m["text"] == "after"));
    assert!(a.group_chat(&group).iter().any(|m| m["text"] == "reply"));
}

#[test]
fn profile_pictures_stay_and_a_queued_one_of_our_own_still_goes() {
    let d = dir("avatar");
    let (mut a, mut b, _) = two(&d);
    let (theirs, ours) = (data(30_000), data(20_000));
    a.set_photo(&theirs);
    settle(&mut [&mut a, &mut b]);
    // b's own picture is queued and not yet delivered.
    b.set_photo(&ours);
    let friends = b.avatar(false).expect("the friend's picture");
    let own = b.avatar(true).expect("our queued picture");

    b.call("clear_history", json!({}));

    assert_eq!(b.avatar(false).as_ref(), Some(&friends));
    assert_eq!(b.fetch(&friends), theirs);
    assert_eq!(b.avatar(true).as_ref(), Some(&own));
    assert_eq!(b.fetch(&own), ours);
    settle(&mut [&mut a, &mut b]);
    let got = a.avatar(false).expect("our picture reached the friend");
    assert_eq!(a.fetch(&got), ours);
}

#[test]
fn a_profile_picture_still_arriving_finishes() {
    let d = dir("partial");
    let (mut a, mut b, _) = two(&d);
    let theirs = data(200_000);
    // The group leaves a few envelopes of its own waiting; only what the picture adds is handed on.
    let before = waiting(&mut a);
    a.set_photo(&theirs);
    let mut packets = waiting(&mut a);
    packets.retain(|p| before.iter().all(|old| old["bytes"] != p["bytes"]));
    assert_eq!(packets.len(), 5, "the manifest and four pieces");
    // The manifest is by far the smallest: it goes first, with one piece.
    packets.sort_by_key(|p| p["bytes"].as_str().unwrap().len());
    hand(&mut a, &mut b, &packets[..2]);
    let id = b.avatar(false).expect("the manifest arrived");
    assert_eq!(b.view["attachments"][&id]["state"], 1, "still arriving");

    b.call("clear_history", json!({}));

    hand(&mut a, &mut b, &packets[2..]);
    assert_eq!(b.avatar(false).as_ref(), Some(&id));
    assert_eq!(b.view["attachments"][&id]["state"], 3);
    assert_eq!(b.fetch(&id), theirs);
}

#[test]
fn a_chat_photo_and_a_file_with_no_message_are_deleted() {
    let d = dir("orphan");
    let (mut a, mut b, _) = two(&d);
    let friend = a.friend();
    a.call(
        "send_attachment",
        photo_args(json!({"contact": friend}), 70_000),
    );
    settle(&mut [&mut a, &mut b]);
    assert_eq!(files(&d, "b.db"), 1);
    // A stored file that no message names, as a stop part-way through a deletion leaves.
    let conn = yap_sqlcipher::open(&d.join("b.db"), &KEY, yap_sqlcipher::ENDPOINT_SQL).unwrap();
    let mut store = Store::attach(conn, &d.join("b.attachments"), u64::MAX / 2).unwrap();
    let friend = b.friend();
    store
        .admit(&[9; 16], friend.as_bytes(), 1, 10, 26, 1, b"x", 1)
        .unwrap();
    drop(store);
    assert_eq!(files(&d, "b.db"), 2);

    b.call("clear_history", json!({}));

    assert!(b.messages().is_empty());
    assert_eq!(files(&d, "b.db"), 0);
    assert!(b.view["attachments"].as_object().unwrap().is_empty());
}
