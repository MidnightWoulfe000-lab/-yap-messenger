//! The recorded sequence. Bob is the phone that gets captured. Alice joins through a catch-up
//! pre-key; Dave and Carol set up through monthly pre-keys. Everything on the wire is recorded.
//!
//! Timeline (days from the start; "d4-1ms" is one millisecond before day 4):
//!
//! | when | event |
//! | --- | --- |
//! | d0 | Bob makes catch-up bundle 1 (C1) and monthly bundle 2 (M0) |
//! | d1 | Alice sets up through C1: initial payload, a hand-over before Bob's first reply, ratchet steps, a second hand-over, sender-key messages |
//! | d2 | capture P1. Then Bob receives the three messages still in flight |
//! | d3 | catch-up is done: C1 is marked replaced (assumption, see the notes) |
//! | d4-1ms, d4 | captures P1b, P2 (P2 is exactly 24 hours after replacement) |
//! | d5 | Bob erases Alice's sender keys, retires her session and deletes her history; capture P3 |
//! | d7 | Dave sets up through M0 with a hand-over in the set-up message |
//! | d8 | capture P5 |
//! | d10 | Bob publishes M1 and replaces M0 |
//! | d12 | Carol sets up through M1 with a hand-over in the set-up message |
//! | d13 | capture P6 |
//! | d30 | Bob publishes M2, replaces M1; a friend request pins M1 until d40 |
//! | d40-1ms, d40 | captures P7, P8 |
//! | d42 | Bob erases everything that is left; capture P9 |

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use libsignal_protocol::*;
use rand::rngs::OsRng;
use rand::{Rng, TryRngCore};
use uuid::Uuid;
use yap_gate2_last_resort::{DAY_MS, PURPOSE_CATCH_UP, PURPOSE_MONTHLY};

use crate::phone::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Who {
    Alice,
    Bob,
    Carol,
    Dave,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// libsignal set-up message (`PreKeySignalMessage`), also used until the first reply.
    Pre,
    /// Ordinary one-to-one message (`SignalMessage`).
    Sig,
    /// Sender-key group message (`SenderKeyMessage`).
    Skm,
}

pub struct Rec {
    pub id: &'static str,
    pub what: &'static str,
    pub from: Who,
    pub to: Who,
    pub kind: Kind,
    pub bytes: Vec<u8>,
    pub plain: Vec<u8>,
    /// Chat content that Bob's phone keeps in its history table. Hand-overs are control messages
    /// and are not kept there.
    pub in_history: bool,
}

pub struct Snap {
    pub name: &'static str,
    pub when: &'static str,
    pub what: &'static str,
    pub path: PathBuf,
}

pub struct World {
    pub recs: Vec<Rec>,
    pub snaps: Vec<Snap>,
    /// Bob's identity key pair. A captured phone gives the attacker this too.
    pub bob_ident: Vec<u8>,
    pub members: BTreeMap<Who, [u8; 32]>,
    pub dir: PathBuf,
}

impl World {
    pub fn member(&self, w: Who) -> [u8; 32] {
        self.members[&w]
    }
    pub fn snap(&self, name: &str) -> &Snap {
        self.snaps.iter().find(|s| s.name == name).unwrap()
    }
}

pub fn world() -> &'static World {
    static W: OnceLock<World> = OnceLock::new();
    W.get_or_init(build)
}

pub const HANDOVER: &[u8] = b"HANDOVER|";

fn marker(id: &str) -> Vec<u8> {
    format!("{id}|{:016x}", OsRng.unwrap_err().random::<u64>()).into_bytes()
}

fn handover(id: &str, skdm: &[u8]) -> Vec<u8> {
    let mut v = HANDOVER.to_vec();
    v.extend_from_slice(id.as_bytes());
    v.push(b'|');
    v.extend_from_slice(skdm);
    v
}

/// Splits a hand-over plaintext into its sender-key distribution message.
pub fn skdm_of(plain: &[u8]) -> Option<&[u8]> {
    let rest = plain.strip_prefix(HANDOVER)?;
    let at = rest.iter().position(|b| *b == b'|')?;
    Some(&rest[at + 1..])
}

fn dist_id() -> Uuid {
    Uuid::from_bytes(OsRng.unwrap_err().random::<[u8; 16]>())
}

struct B {
    recs: Vec<Rec>,
    snaps: Vec<Snap>,
    dir: PathBuf,
}

impl B {
    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        id: &'static str,
        what: &'static str,
        from: Who,
        to: Who,
        kind: Kind,
        bytes: Vec<u8>,
        plain: Vec<u8>,
        in_history: bool,
    ) {
        self.recs.push(Rec {
            id,
            what,
            from,
            to,
            kind,
            bytes,
            plain,
            in_history,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn push_ct(
        &mut self,
        id: &'static str,
        what: &'static str,
        from: Who,
        to: Who,
        m: &CiphertextMessage,
        plain: &[u8],
        in_history: bool,
    ) {
        let kind = match m {
            CiphertextMessage::PreKeySignalMessage(_) => Kind::Pre,
            _ => Kind::Sig,
        };
        self.push(
            id,
            what,
            from,
            to,
            kind,
            m.serialize().to_vec(),
            plain.to_vec(),
            in_history,
        );
    }

    fn snap(
        &mut self,
        bob: &Phone,
        name: &'static str,
        when: &'static str,
        what: &'static str,
        now: i64,
    ) {
        Keys::sweep(&bob.db, now).unwrap();
        bob.checkpoint();
        let d = self.dir.join("snaps");
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join(format!("{name}.db"));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
        std::fs::copy(&bob.path, &path).unwrap();
        self.snaps.push(Snap {
            name,
            when,
            what,
            path,
        });
    }
}

fn keep(bob: &Phone, id: &str, plain: &[u8]) {
    bob.db
        .execute(
            "INSERT OR REPLACE INTO sim_history(id, body) VALUES (?, ?)",
            rusqlite::params![id, plain],
        )
        .unwrap();
}

fn forget(bob: &Phone, ids: &[&str]) {
    for id in ids {
        bob.db
            .execute("DELETE FROM sim_history WHERE id = ?", [id])
            .unwrap();
    }
}

fn erase_member(bob: &Phone, member: &[u8; 32]) {
    bob.db
        .execute("DELETE FROM group_keys WHERE member = ?", [&member[..]])
        .unwrap();
    bob.db
        .execute("DELETE FROM group_sessions WHERE member = ?", [&member[..]])
        .unwrap();
}

fn build() -> World {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("work")
        .join("gate3");
    std::fs::create_dir_all(&dir).unwrap();
    let mut bob = Phone::new(&dir, "bob");
    let mut alice = Phone::new(&dir, "alice");
    let mut carol = Phone::new(&dir, "carol");
    let mut dave = Phone::new(&dir, "dave");
    let (a, b, c, d) = (alice.member(), bob.member(), carol.member(), dave.member());
    let mut w = B {
        recs: vec![],
        snaps: vec![],
        dir: dir.clone(),
    };

    // d0: Bob's retained pre-keys, kept in `group_prekeys` apart from sessions and sender keys.
    let c1 = bob.add_bundle(1, 11, 101, PURPOSE_CATCH_UP, 0);
    let m0 = bob.add_bundle(2, 12, 102, PURPOSE_MONTHLY, 0);
    let (d1, d2, d3, d4) = (dist_id(), dist_id(), dist_id(), dist_id());

    // d1: Alice, catch-up.
    alice.start_session(&b, &c1);
    let (sk1, sk2) = (alice.make_skdm(d1), alice.make_skdm(d2));
    let p = marker("PK1");
    let m = alice.encrypt(&b, &p);
    w.push_ct(
        "PK1",
        "catch-up set-up, initial payload (no hand-over)",
        Who::Alice,
        Who::Bob,
        &m,
        &p,
        true,
    );
    bob.receive(&a, &m).unwrap();
    keep(&bob, "PK1", &p);

    let p = handover("a1", &sk1);
    let m = alice.encrypt(&b, &p);
    w.push_ct(
        "a1",
        "hand-over of sender key 1, sent before Bob's first reply",
        Who::Alice,
        Who::Bob,
        &m,
        &p,
        false,
    );
    bob.receive(&a, &m).unwrap();
    bob.take_skdm(&a, &sk1).unwrap();

    let p = marker("b1");
    let m = bob.encrypt(&a, &p);
    w.push_ct(
        "b1",
        "Bob's first reply (first ratchet step)",
        Who::Bob,
        Who::Alice,
        &m,
        &p,
        true,
    );
    alice.receive(&b, &m).unwrap();
    keep(&bob, "b1", &p);

    let p = marker("a2");
    let m = alice.encrypt(&b, &p);
    w.push_ct(
        "a2",
        "ordinary message after the reply",
        Who::Alice,
        Who::Bob,
        &m,
        &p,
        true,
    );
    bob.receive(&a, &m).unwrap();
    keep(&bob, "a2", &p);

    let p = handover("a3", &sk2);
    let m = alice.encrypt(&b, &p);
    w.push_ct(
        "a3",
        "hand-over of sender key 2, after the reply",
        Who::Alice,
        Who::Bob,
        &m,
        &p,
        false,
    );
    bob.receive(&a, &m).unwrap();
    bob.take_skdm(&a, &sk2).unwrap();

    let p = marker("b2");
    let m = bob.encrypt(&a, &p);
    w.push_ct(
        "b2",
        "Bob's second reply (second ratchet step)",
        Who::Bob,
        Who::Alice,
        &m,
        &p,
        true,
    );
    alice.receive(&b, &m).unwrap();
    keep(&bob, "b2", &p);

    // In flight: recorded, but Bob has not received them yet.
    let p = marker("a4");
    let a4 = alice.encrypt(&b, &p);
    w.push_ct(
        "a4",
        "ordinary message, still in flight at capture P1",
        Who::Alice,
        Who::Bob,
        &a4,
        &p,
        true,
    );
    let mut grp = vec![];
    for (id, what, dist) in [
        ("g1", "sender-key message 1 (key 1)", d1),
        ("g2", "sender-key message 2 (key 1)", d1),
        ("g3", "sender-key message 3 (key 1), in flight at P1", d1),
        ("h1", "sender-key message 1 (key 2)", d2),
        ("h2", "sender-key message 2 (key 2), in flight at P1", d2),
    ] {
        let p = marker(id);
        let bytes = alice.group_send(dist, &p);
        w.push(
            id,
            what,
            Who::Alice,
            Who::Bob,
            Kind::Skm,
            bytes.clone(),
            p.clone(),
            true,
        );
        grp.push((id, bytes, p));
    }
    for (id, bytes, p) in grp.iter().filter(|(i, ..)| ["g1", "g2", "h1"].contains(i)) {
        assert_eq!(&bob.group_recv(&a, bytes).unwrap(), p);
        keep(&bob, id, p);
    }
    w.snap(
        &bob,
        "P1",
        "d2",
        "catch-up pre-key C1 kept; a4, g3 and h2 still in flight",
        2 * DAY_MS,
    );

    // d2+12h: the in-flight messages arrive.
    bob.receive(&a, &a4).unwrap();
    keep(
        &bob,
        "a4",
        &w.recs.iter().find(|r| r.id == "a4").unwrap().plain,
    );
    for (id, bytes, p) in grp.iter().filter(|(i, ..)| ["g3", "h2"].contains(i)) {
        assert_eq!(&bob.group_recv(&a, bytes).unwrap(), p);
        keep(&bob, id, p);
    }

    // d3: catch-up done. d4-1ms and d4: one millisecond either side of the 24-hour mark.
    Keys::mark_replaced(&bob.db, &GROUP, 1, 3 * DAY_MS).unwrap();
    w.snap(
        &bob,
        "P1b",
        "d4-1ms",
        "C1 replaced 24 hours less 1 ms ago, still held; all delivered",
        4 * DAY_MS - 1,
    );
    w.snap(
        &bob,
        "P2",
        "d4",
        "C1 deleted at exactly 24 hours; sessions, sender keys and history kept",
        4 * DAY_MS,
    );

    // d5: Bob deletes Alice's history, her sender keys and her session.
    forget(
        &bob,
        &["PK1", "b1", "a2", "b2", "a4", "g1", "g2", "g3", "h1", "h2"],
    );
    erase_member(&bob, &a);
    w.snap(
        &bob,
        "P3",
        "d5",
        "Alice's history, sender keys and session deleted; checkpoint run",
        5 * DAY_MS,
    );

    // d7: Dave, monthly set-up with the hand-over inside the set-up message.
    dave.start_session(&b, &m0);
    let sk3 = dave.make_skdm(d3);
    let p = handover("PKd", &sk3);
    let m = dave.encrypt(&b, &p);
    w.push_ct(
        "PKd",
        "monthly set-up carrying a hand-over of sender key 3",
        Who::Dave,
        Who::Bob,
        &m,
        &p,
        false,
    );
    bob.receive(&d, &m).unwrap();
    bob.take_skdm(&d, &sk3).unwrap();
    let mut dgrp = vec![];
    for (id, what) in [
        ("m1", "sender-key message 1 (key 3)"),
        ("m2", "sender-key message 2 (key 3), in flight at P5"),
    ] {
        let p = marker(id);
        let bytes = dave.group_send(d3, &p);
        w.push(
            id,
            what,
            Who::Dave,
            Who::Bob,
            Kind::Skm,
            bytes.clone(),
            p.clone(),
            true,
        );
        dgrp.push((id, bytes, p));
    }
    assert_eq!(bob.group_recv(&d, &dgrp[0].1).unwrap(), dgrp[0].2);
    keep(&bob, "m1", &dgrp[0].2);
    let p = marker("f1");
    let m = bob.encrypt(&d, &p);
    w.push_ct(
        "f1",
        "Bob's reply to Dave",
        Who::Bob,
        Who::Dave,
        &m,
        &p,
        true,
    );
    dave.receive(&b, &m).unwrap();
    keep(&bob, "f1", &p);
    let p = marker("e1");
    let m = dave.encrypt(&b, &p);
    w.push_ct(
        "e1",
        "Dave's message after the reply",
        Who::Dave,
        Who::Bob,
        &m,
        &p,
        true,
    );
    bob.receive(&d, &m).unwrap();
    keep(&bob, "e1", &p);
    w.snap(
        &bob,
        "P5",
        "d8",
        "M0 is still Bob's current monthly bundle; m2 in flight",
        8 * DAY_MS,
    );
    assert_eq!(bob.group_recv(&d, &dgrp[1].1).unwrap(), dgrp[1].2);
    keep(&bob, "m2", &dgrp[1].2);

    // d10: Bob publishes M1 and replaces M0.
    let m1 = bob.add_bundle(3, 13, 103, PURPOSE_MONTHLY, 10 * DAY_MS);
    Keys::mark_replaced(&bob.db, &GROUP, 2, 10 * DAY_MS).unwrap();

    // d12: Carol, monthly set-up through M1.
    carol.start_session(&b, &m1);
    let sk4 = carol.make_skdm(d4);
    let p = handover("PKc", &sk4);
    let m = carol.encrypt(&b, &p);
    w.push_ct(
        "PKc",
        "monthly set-up carrying a hand-over of sender key 4",
        Who::Carol,
        Who::Bob,
        &m,
        &p,
        false,
    );
    bob.receive(&c, &m).unwrap();
    bob.take_skdm(&c, &sk4).unwrap();
    let mut cgrp = vec![];
    for (id, what) in [
        ("n1", "sender-key message 1 (key 4)"),
        ("n2", "sender-key message 2 (key 4), in flight at P6"),
    ] {
        let p = marker(id);
        let bytes = carol.group_send(d4, &p);
        w.push(
            id,
            what,
            Who::Carol,
            Who::Bob,
            Kind::Skm,
            bytes.clone(),
            p.clone(),
            true,
        );
        cgrp.push((id, bytes, p));
    }
    assert_eq!(bob.group_recv(&c, &cgrp[0].1).unwrap(), cgrp[0].2);
    keep(&bob, "n1", &cgrp[0].2);
    let p = marker("r1");
    let m = bob.encrypt(&c, &p);
    w.push_ct(
        "r1",
        "Bob's reply to Carol",
        Who::Bob,
        Who::Carol,
        &m,
        &p,
        true,
    );
    carol.receive(&b, &m).unwrap();
    keep(&bob, "r1", &p);
    let p = marker("c1");
    let m = carol.encrypt(&b, &p);
    w.push_ct(
        "c1",
        "Carol's message after the reply",
        Who::Carol,
        Who::Bob,
        &m,
        &p,
        true,
    );
    bob.receive(&c, &m).unwrap();
    keep(&bob, "c1", &p);
    w.snap(
        &bob,
        "P6",
        "d13",
        "M0 deleted (replaced d10, swept); M1 current; n2 in flight",
        13 * DAY_MS,
    );
    assert_eq!(bob.group_recv(&c, &cgrp[1].1).unwrap(), cgrp[1].2);
    keep(&bob, "n2", &cgrp[1].2);

    // d30: Bob publishes M2 and replaces M1, which a friend request pins until d40
    // (request expiry d38 plus 2 days of allowed skew).
    bob.add_bundle(4, 14, 104, PURPOSE_MONTHLY, 30 * DAY_MS);
    Keys::mark_replaced(&bob.db, &GROUP, 3, 30 * DAY_MS).unwrap();
    Keys::pin(
        &bob.db,
        &GROUP,
        3,
        Keys::retention_end(38 * DAY_MS),
        30 * DAY_MS,
    )
    .unwrap();
    w.snap(
        &bob,
        "P7",
        "d40-1ms",
        "M1 replaced ten days ago but pinned until d40; one ms before the pin ends",
        40 * DAY_MS - 1,
    );
    w.snap(
        &bob,
        "P8",
        "d40",
        "pin ended: M1 deleted; sessions, sender keys and history kept",
        40 * DAY_MS,
    );

    // d42: Bob erases everything that is left.
    forget(&bob, &["f1", "e1", "m1", "m2", "r1", "c1", "n1", "n2"]);
    erase_member(&bob, &d);
    erase_member(&bob, &c);
    w.snap(
        &bob,
        "P9",
        "d42",
        "all sessions, sender keys and history deleted; checkpoint run",
        42 * DAY_MS,
    );

    let members = BTreeMap::from([
        (Who::Alice, a),
        (Who::Bob, b),
        (Who::Carol, c),
        (Who::Dave, d),
    ]);
    World {
        recs: w.recs,
        snaps: w.snaps,
        bob_ident: bob.ident.serialize().to_vec(),
        members,
        dir,
    }
}
