//! The attacker. Holds every recorded message, plus one copy of Bob's store file taken at a chosen
//! moment, plus the store key and Bob's identity key pair (a captured phone gives both).
//!
//! Routes (each is a letter in the result):
//! - `H` reads the plaintext chat history table in the store.
//! - `K` replays set-up messages with the pre-keys still in the store, on empty session state,
//!   then follows the session that replay builds (the attacker may ignore the used-base-key record).
//! - `S` uses only the session records and sender-key records the store holds (the "live state";
//!   the pre-keys are removed from this copy, so that `S` and `K` stay separate).
//! - `G` takes a hand-over that `K` or `S` could read and replays the sender key it carries over
//!   every recorded sender-key message.
//!
//! A message counts as readable only if the decrypted bytes equal what was sent.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use libsignal_protocol::*;

use crate::phone::*;
use crate::scenario::{Kind, Snap, Who, World, skdm_of};

static COPIES: AtomicUsize = AtomicUsize::new(0);

pub type Routes = BTreeMap<&'static str, String>;

/// Runs the attacker against `snap`. `edit` is applied (as SQL) to the attacker's copy before use,
/// to model a store from which a column was also removed; pass "" for the untouched capture.
pub fn attack(w: &World, snap: &Snap, edit: &str) -> Routes {
    let ident = IdentityKeyPair::try_from(&w.bob_ident[..]).unwrap();
    let work = w.dir.join("attack");
    std::fs::create_dir_all(&work).unwrap();
    let copy = |tag: &str| {
        // A unique name per call: the tests run in parallel and share this folder.
        let n = COPIES.fetch_add(1, Ordering::Relaxed);
        let p = work.join(format!("{}-{tag}-{n}.db", snap.name));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", p.display()));
        }
        std::fs::copy(&snap.path, &p).unwrap();
        p
    };
    let mut got: BTreeMap<&'static str, BTreeSet<char>> =
        w.recs.iter().map(|r| (r.id, BTreeSet::new())).collect();
    let mut plain: BTreeMap<&'static str, Vec<u8>> = BTreeMap::new();

    // H: the history table.
    let p = copy("H");
    let h = Phone::from_file(&p, ident);
    for r in &w.recs {
        let body: Option<Vec<u8>> =
            h.db.query_row("SELECT body FROM sim_history WHERE id = ?", [r.id], |x| {
                x.get(0)
            })
            .ok();
        if body.as_deref() == Some(&r.plain[..]) {
            got.get_mut(r.id).unwrap().insert('H');
        }
    }

    // K: pre-keys only. Sessions, sender keys and the used-base-key record are dropped.
    let p = copy("K");
    let mut k = Phone::from_file(&p, ident);
    k.db.execute_batch("DELETE FROM group_sessions; DELETE FROM sessions; DELETE FROM group_keys; DELETE FROM group_used_base_keys;").unwrap();
    if !edit.is_empty() {
        k.db.execute_batch(edit).unwrap();
    }
    try_all(w, &mut k, 'K', &mut got, &mut plain);

    // S: the store as it is.
    let p = copy("S");
    let mut s = Phone::from_file(&p, ident);
    s.db.execute_batch("DELETE FROM group_prekeys; DELETE FROM group_used_base_keys;")
        .unwrap();
    if !edit.is_empty() {
        s.db.execute_batch(edit).unwrap();
    }
    try_all(w, &mut s, 'S', &mut got, &mut plain);

    // G: hand-overs read by K or S, replayed over every sender-key message.
    let mut mem = InMemSenderKeyStore::new();
    let mut senders = BTreeSet::new();
    for r in &w.recs {
        if let Some(pl) = plain.get(r.id).and_then(|p| skdm_of(p)) {
            let m = SenderKeyDistributionMessage::try_from(pl).unwrap();
            run(process_sender_key_distribution_message(
                &addr(&w.member(r.from)),
                &m,
                &mut mem,
            ))
            .unwrap();
            senders.insert(r.from);
        }
    }
    for _pass in 0..3 {
        for r in w
            .recs
            .iter()
            .filter(|r| r.kind == Kind::Skm && senders.contains(&r.from))
        {
            if got[r.id].contains(&'G') {
                continue;
            }
            let from = w.member(r.from);
            if run(group_decrypt(&r.bytes, &mut mem, &addr(&from)))
                .ok()
                .as_deref()
                == Some(&r.plain[..])
            {
                got.get_mut(r.id).unwrap().insert('G');
            }
        }
    }
    got.into_iter()
        .map(|(k, v)| (k, v.into_iter().collect::<String>()))
        .collect()
}

/// Tries every recorded message against one attacker phone, repeating so that order does not matter.
fn try_all(
    w: &World,
    ph: &mut Phone,
    letter: char,
    got: &mut BTreeMap<&'static str, BTreeSet<char>>,
    plain: &mut BTreeMap<&'static str, Vec<u8>>,
) {
    for _pass in 0..3 {
        for r in &w.recs {
            if got[r.id].contains(&letter) {
                continue;
            }
            // The other end of the session (for Bob's own messages, the person they were sent to).
            let peer = w.member(if r.from == Who::Bob { r.to } else { r.from });
            let out = match r.kind {
                Kind::Skm => ph.group_recv(&peer, &r.bytes),
                Kind::Pre => ph.receive(&peer, &ciphertext_from(1, &r.bytes)),
                Kind::Sig => ph.receive(&peer, &ciphertext_from(0, &r.bytes)),
            };
            if let Ok(p) = out
                && p == r.plain
            {
                got.get_mut(r.id).unwrap().insert(letter);
                plain.entry(r.id).or_insert(p);
            }
        }
    }
}
