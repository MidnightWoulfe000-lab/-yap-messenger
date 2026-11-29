//! Gate 2 slice 2 (B5): real libsignal sessions on gate 1's SQLCipher store.
//! Host only. No emulator, phone or audit claim.

use std::future::Future;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use futures_util::FutureExt;
use libsignal_protocol::*;
use rand::TryRngCore;
use rand::rngs::OsRng;
use rusqlite::Connection;
use yap_gate2_last_resort::*;

const KEY: [u8; 32] = [0x42; 32];
const G1: [u8; 16] = [1; 16];
const G2: [u8; 16] = [2; 16];

fn run<F: Future>(f: F) -> F::Output {
    f.now_or_never().expect("store calls are synchronous")
}

fn work(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("work");
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(format!("{name}.db"));
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", p.display()));
    }
    p
}

fn fresh_db(name: &str) -> (PathBuf, Rc<Connection>) {
    let p = work(name);
    let c = open(&p, &KEY).unwrap();
    c.execute_batch(ENDPOINT_SQL).unwrap();
    (p, Rc::new(c))
}

/// 32-byte member key: the identity key without its type byte (storage schema key width rule).
fn member_of(id: &IdentityKey) -> [u8; 32] {
    id.serialize()[1..].try_into().unwrap()
}

/// One phone. Identity, signed pre-key and pre-key store are held in memory and rebuilt on
/// restart; everything else lives in the SQLCipher file.
struct Peer {
    path: PathBuf,
    db: Rc<Connection>,
    ident: IdentityKeyPair,
    reg: u32,
    signed: SignedPreKeyRecord,
    ids: InMemIdentityKeyStore,
    prekeys: InMemPreKeyStore,
    signed_store: InMemSignedPreKeyStore,
    sessions: SqlSessions,
    kyber: SqlKyber,
}

impl Peer {
    fn new(name: &str, group: [u8; 16], scope: Scope, ident: IdentityKeyPair) -> Peer {
        let (path, db) = fresh_db(name);
        let mut rng = OsRng.unwrap_err();
        let reg = 7;
        let pair = KeyPair::generate(&mut rng);
        let sig = ident.private_key().calculate_signature(&pair.public_key.serialize(), &mut rng).unwrap();
        let signed = SignedPreKeyRecord::new(SignedPreKeyId::from(1), Timestamp::from_epoch_millis(0), &pair, &sig);
        let mut p = Peer {
            path,
            db: db.clone(),
            ids: InMemIdentityKeyStore::new(ident, reg),
            prekeys: InMemPreKeyStore::new(),
            signed_store: InMemSignedPreKeyStore::new(),
            sessions: SqlSessions { db: db.clone(), scope },
            kyber: SqlKyber { db, group, member: None },
            ident,
            reg,
            signed,
        };
        run(p.signed_store.save_signed_pre_key(SignedPreKeyId::from(1), &p.signed)).unwrap();
        p
    }

    fn identity(&self) -> IdentityKey {
        *self.ident.identity_key()
    }

    /// A fresh kyber record signed by this identity, stored under `bundle_id` with the shared signed pre-key.
    fn add_bundle(&mut self, bundle_id: u32, kyber_id: u32, purpose: i64) -> PreKeyBundle {
        let rec = KyberPreKeyRecord::generate(kem::KeyType::Kyber1024, KyberPreKeyId::from(kyber_id), self.ident.private_key()).unwrap();
        Keys::add_bundle(&self.db, &self.kyber.group, bundle_id, purpose, 1, &self.signed.serialize().unwrap(), kyber_id, &rec.serialize().unwrap(), 0).unwrap();
        self.bundle_for(&rec)
    }

    fn bundle_for(&self, rec: &KyberPreKeyRecord) -> PreKeyBundle {
        PreKeyBundle::new(
            self.reg,
            DeviceId::new(1).unwrap(),
            None,
            SignedPreKeyId::from(1),
            self.signed.public_key().unwrap(),
            self.signed.signature().unwrap(),
            rec.id().unwrap(),
            rec.public_key().unwrap(),
            rec.signature().unwrap(),
            self.identity(),
        )
        .unwrap()
    }

    /// Power loss and restart: the connection is closed and reopened, sessions and stores
    /// are rebuilt from the file. Only the file survives.
    fn restart(&mut self) {
        let group = self.kyber.group;
        let scope = self.sessions.scope.clone();
        self.db = Rc::new(reopen(&self.path, &KEY).unwrap());
        self.sessions = SqlSessions { db: self.db.clone(), scope };
        self.kyber = SqlKyber { db: self.db.clone(), group, member: None };
        self.ids = InMemIdentityKeyStore::new(self.ident, self.reg);
        self.prekeys = InMemPreKeyStore::new();
        self.signed_store = InMemSignedPreKeyStore::new();
        run(self.signed_store.save_signed_pre_key(SignedPreKeyId::from(1), &self.signed)).unwrap();
    }

    /// Session loss: every session record is deleted, the used-base-key record is not touched.
    fn lose_sessions(&self) {
        self.db.execute_batch("DELETE FROM sessions; DELETE FROM group_sessions;").unwrap();
    }

    fn remote(&self, other: &IdentityKey) -> ProtocolAddress {
        match self.sessions.scope {
            Scope::Contact => addr(&other.serialize()),
            Scope::Group(_) => addr(&member_of(other)),
        }
    }
    fn local(&self) -> ProtocolAddress {
        addr(&self.ident.identity_key().serialize())
    }

    /// Opens a session to `bundle` of `to` and encrypts `text`; returns the serialised set-up message.
    fn open_to(&mut self, to: &IdentityKey, bundle: &PreKeyBundle, text: &[u8]) -> Vec<u8> {
        let mut rng = OsRng.unwrap_err();
        let (remote, local) = (self.remote(to), self.local());
        run(process_prekey_bundle(&remote, &local, &mut self.sessions, &mut self.ids, bundle, SystemTime::now(), &mut rng)).unwrap();
        match self.encrypt(to, text) {
            CiphertextMessage::PreKeySignalMessage(m) => m.serialized().to_vec(),
            _ => panic!("first message must be a set-up message"),
        }
    }

    fn encrypt(&mut self, to: &IdentityKey, text: &[u8]) -> CiphertextMessage {
        let mut rng = OsRng.unwrap_err();
        let (remote, local) = (self.remote(to), self.local());
        run(message_encrypt(text, &remote, &local, &mut self.sessions, &mut self.ids, SystemTime::now(), &mut rng)).unwrap()
    }

    /// One store transaction around a set-up message, as the proposal requires. Returns the
    /// plaintext, or the error with nothing written (rolled back).
    fn receive_setup(&mut self, from: &IdentityKey, bytes: &[u8], commit_on_err: bool) -> Result<Vec<u8>, SignalProtocolError> {
        let mut rng = OsRng.unwrap_err();
        let msg = PreKeySignalMessage::try_from(bytes).unwrap();
        let (remote, local) = (self.remote(from), self.local());
        self.kyber.member = Some(member_of(from));
        begin(&self.db);
        let r = run(message_decrypt_prekey(&msg, &remote, &local, &mut self.sessions, &mut self.ids, &mut self.prekeys, &self.signed_store, &mut self.kyber, &mut rng));
        if r.is_ok() || commit_on_err { commit(&self.db) } else { rollback(&self.db) }
        r
    }

    /// Like `receive_setup`, but the caller decides afterwards (selection). The transaction stays open.
    fn receive_setup_open(&mut self, from: &IdentityKey, bytes: &[u8]) -> Result<Vec<u8>, SignalProtocolError> {
        let mut rng = OsRng.unwrap_err();
        let msg = PreKeySignalMessage::try_from(bytes).unwrap();
        let (remote, local) = (self.remote(from), self.local());
        self.kyber.member = Some(member_of(from));
        begin(&self.db);
        run(message_decrypt_prekey(&msg, &remote, &local, &mut self.sessions, &mut self.ids, &mut self.prekeys, &self.signed_store, &mut self.kyber, &mut rng))
    }

    fn receive_signal(&mut self, from: &IdentityKey, m: &CiphertextMessage) -> Result<Vec<u8>, SignalProtocolError> {
        let mut rng = OsRng.unwrap_err();
        let (remote, local) = (self.remote(from), self.local());
        run(message_decrypt(m, &remote, &local, &mut self.sessions, &mut self.ids, &mut self.prekeys, &self.signed_store, &mut self.kyber, &mut rng))
    }

    fn used(&self, member: &IdentityKey) -> i64 {
        Keys::used_rows(&self.db, &self.kyber.group, &member_of(member)).unwrap()
    }
}

fn ident() -> IdentityKeyPair {
    IdentityKeyPair::generate(&mut OsRng.unwrap_err())
}

fn is_reused(e: &SignalProtocolError) -> bool {
    matches!(e, SignalProtocolError::InvalidMessage(CiphertextMessageType::PreKey, m) if m == "reused base key")
}

// ---------------------------------------------------------------- replay and restart

#[test]
fn replayed_first_message_is_refused_after_session_loss_and_after_restart() {
    let mut bob = Peer::new("replay_bob", G1, Scope::Group(G1), ident());
    let mut alice = Peer::new("replay_alice", G1, Scope::Group(G1), ident());
    let bundle = bob.add_bundle(1, 10, PURPOSE_CATCH_UP);
    let setup = alice.open_to(&bob.identity(), &bundle, b"first");

    assert_eq!(bob.receive_setup(&alice.identity(), &setup, false).unwrap(), b"first");
    assert_eq!(bob.used(&alice.identity()), 1);

    // Session loss only: the used record is in the file and still refuses.
    bob.lose_sessions();
    let e = bob.receive_setup(&alice.identity(), &setup, false).unwrap_err();
    assert!(is_reused(&e), "{e:?}");

    // Restart: file reopened, in-memory state gone. Still refused.
    bob.restart();
    let e = bob.receive_setup(&alice.identity(), &setup, false).unwrap_err();
    assert!(is_reused(&e), "{e:?}");
    assert_eq!(bob.used(&alice.identity()), 1, "a refusal writes nothing");
    // And the kyber private key itself came back from the file.
    assert!(run(bob.kyber.get_kyber_pre_key(KyberPreKeyId::from(10))).is_ok());
}

#[test]
fn control_libsignal_in_memory_record_accepts_the_replay_after_restart() {
    // Why the durable record matters: libsignal's own in-memory store forgets on restart.
    let mut bob = Peer::new("control_bob", G1, Scope::Group(G1), ident());
    let mut alice = Peer::new("control_alice", G1, Scope::Group(G1), ident());
    let bundle = bob.add_bundle(1, 10, PURPOSE_CATCH_UP);
    let setup = alice.open_to(&bob.identity(), &bundle, b"first");
    let rec = run(bob.kyber.get_kyber_pre_key(KyberPreKeyId::from(10))).unwrap();

    let mut mem = InMemKyberPreKeyStore::new();
    run(mem.save_kyber_pre_key(KyberPreKeyId::from(10), &rec)).unwrap();
    let msg = PreKeySignalMessage::try_from(&setup[..]).unwrap();
    let mut rng = OsRng.unwrap_err();
    let (remote, local) = (bob.remote(&alice.identity()), bob.local());
    let mut run_once = |mem: &mut InMemKyberPreKeyStore, s: &mut InMemSessionStore| {
        run(message_decrypt_prekey(&msg, &remote, &local, s, &mut bob.ids, &mut bob.prekeys, &bob.signed_store, mem, &mut rng))
    };
    let mut sessions = InMemSessionStore::new();
    assert_eq!(run_once(&mut mem, &mut sessions).unwrap(), b"first");
    // "Restart": new in-memory kyber store (same private key, record of used base keys gone).
    let mut mem2 = InMemKyberPreKeyStore::new();
    run(mem2.save_kyber_pre_key(KyberPreKeyId::from(10), &rec)).unwrap();
    let mut sessions2 = InMemSessionStore::new();
    assert_eq!(run_once(&mut mem2, &mut sessions2).unwrap(), b"first", "in-memory record lets the replay through");
}

// ---------------------------------------------------------------- replay after loss of the message

#[test]
fn a_set_up_message_that_never_arrived_is_accepted_when_sent_again() {
    let mut bob = Peer::new("lost_bob", G1, Scope::Group(G1), ident());
    let mut alice = Peer::new("lost_alice", G1, Scope::Group(G1), ident());
    let bundle = bob.add_bundle(1, 10, PURPOSE_CATCH_UP);
    let setup = alice.open_to(&bob.identity(), &bundle, b"first");

    // The message is lost: Bob never saw it. Bob restarts meanwhile. Alice sends the same bytes again.
    bob.restart();
    assert_eq!(bob.used(&alice.identity()), 0);
    assert_eq!(bob.receive_setup(&alice.identity(), &setup, false).unwrap(), b"first");
    assert_eq!(bob.used(&alice.identity()), 1);
}

#[test]
fn a_failed_decrypt_must_not_leave_the_base_key_marked_used() {
    let mut bob = Peer::new("tamper_bob", G1, Scope::Group(G1), ident());
    let mut alice = Peer::new("tamper_alice", G1, Scope::Group(G1), ident());
    let bundle = bob.add_bundle(1, 10, PURPOSE_CATCH_UP);
    let setup = alice.open_to(&bob.identity(), &bundle, b"first");
    let mut bad = setup.clone();
    *bad.last_mut().unwrap() ^= 1; // inner message MAC

    // Inside one transaction that rolls back on failure: the genuine message still works.
    assert!(bob.receive_setup(&alice.identity(), &bad, false).is_err());
    assert_eq!(bob.used(&alice.identity()), 0);
    assert_eq!(bob.receive_setup(&alice.identity(), &setup, false).unwrap(), b"first");

    // Control: the same sequence with the mark committed anyway locks the genuine message out.
    let mut bob2 = Peer::new("tamper_bob2", G1, Scope::Group(G1), ident());
    let bundle2 = bob2.add_bundle(1, 10, PURPOSE_CATCH_UP);
    let setup2 = alice.open_to(&bob2.identity(), &bundle2, b"first");
    let mut bad2 = setup2.clone();
    *bad2.last_mut().unwrap() ^= 1;
    assert!(bob2.receive_setup(&alice.identity(), &bad2, true).is_err());
    let marked = bob2.used(&alice.identity());
    println!("tampered set-up, committed anyway: used rows = {marked}");
    if marked == 1 {
        let e = bob2.receive_setup(&alice.identity(), &setup2, false).unwrap_err();
        assert!(is_reused(&e), "genuine message locked out by a forged one when the mark is kept");
    }
}

// ---------------------------------------------------------------- selection

fn selection(a_smaller: bool) {
    // Two identities, ordered by their serialised key (group 3.2: the smaller key's session wins).
    let (i1, i2) = (ident(), ident());
    let (small, large) = if i1.identity_key().serialize() < i2.identity_key().serialize() { (i1, i2) } else { (i2, i1) };
    let (ia, ib) = if a_smaller { (small, large) } else { (large, small) };
    let tag = if a_smaller { "a" } else { "b" };
    let mut a = Peer::new(&format!("sel_a_{tag}"), G1, Scope::Group(G1), ia);
    let mut b = Peer::new(&format!("sel_b_{tag}"), G1, Scope::Group(G1), ib);
    let (ida, idb) = (a.identity(), b.identity());
    let (ba, bb) = (a.add_bundle(1, 10, PURPOSE_CATCH_UP), b.add_bundle(1, 10, PURPOSE_CATCH_UP));

    // Both are behind at once: each opens a provisional session to the other's catch-up bundle.
    let from_a = a.open_to(&idb, &bb, b"a opens");
    let from_b = b.open_to(&ida, &ba, b"b opens");

    // Each receives the other's set-up while its own provisional session exists.
    // Compare by identity key; incoming wins only if the sender's key is the smaller one.
    let a_sender_wins = ida.serialize() < idb.serialize();
    let (smaller, larger, small_msg, large_msg) = if a_sender_wins { (&mut a, &mut b, &from_a, &from_b) } else { (&mut b, &mut a, &from_b, &from_a) };
    let (small_id, large_id) = (smaller.identity(), larger.identity());

    // Larger phone: authenticate, compare, incoming (from the smaller key) wins -> install, commit.
    assert_eq!(larger.receive_setup_open(&small_id, small_msg).unwrap(), if a_sender_wins { b"a opens".to_vec() } else { b"b opens".to_vec() });
    commit(&larger.db);
    assert_eq!(larger.used(&small_id), 1);

    // Smaller phone: the incoming one (from the larger key) loses -> commit nothing.
    let before = run(smaller.sessions.load_session(&smaller.remote(&large_id))).unwrap().unwrap().serialize().unwrap();
    smaller.receive_setup_open(&large_id, large_msg).unwrap();
    rollback(&smaller.db);
    assert_eq!(smaller.used(&large_id), 0, "a discarded set-up leaves no used-base-key row");
    let after = run(smaller.sessions.load_session(&smaller.remote(&large_id))).unwrap().unwrap().serialize().unwrap();
    assert_eq!(before, after, "provisional session untouched");

    // Delayed losing traffic and repeated set-ups: discarded each time, nothing written.
    for _ in 0..3 {
        smaller.receive_setup_open(&large_id, large_msg).unwrap();
        rollback(&smaller.db);
    }
    assert_eq!(smaller.used(&large_id), 0);

    // The winner (the smaller key's session) now carries traffic both ways.
    let reply = larger.encrypt(&small_id, b"reply");
    assert!(matches!(reply, CiphertextMessage::SignalMessage(_)), "accepting side replies on the installed session");
    assert_eq!(smaller.receive_signal(&large_id, &reply).unwrap(), b"reply");
    let next = smaller.encrypt(&large_id, b"next");
    assert_eq!(larger.receive_signal(&small_id, &next).unwrap(), b"next");
}

#[test]
fn selection_when_the_first_phone_has_the_smaller_identity() {
    selection(true);
}
#[test]
fn selection_when_the_first_phone_has_the_larger_identity() {
    selection(false);
}

// ---------------------------------------------------------------- recovery past 2,000 steps

#[test]
fn receiver_more_than_2000_steps_behind_recovers_through_a_fresh_distribution() {
    let alice_id = ident();
    let mut alice_pair = Peer::new("rec_alice", G1, Scope::Group(G1), alice_id);
    let mut bob = Peer::new("rec_bob", G1, Scope::Group(G1), ident());
    let (ida, idb) = (alice_pair.identity(), bob.identity());
    let bundle = bob.add_bundle(1, 10, PURPOSE_CATCH_UP);
    let mut rng = OsRng.unwrap_err();

    // One-to-one session carries the key distributions.
    let setup = alice_pair.open_to(&idb, &bundle, b"hello");
    bob.receive_setup(&ida, &setup, false).unwrap();
    let reply = bob.encrypt(&ida, b"ok");
    alice_pair.receive_signal(&idb, &reply).unwrap();

    let sender_addr = addr(&member_of(&ida));
    let mut a_keys = InMemSenderKeyStore::new();
    let mut b_keys = InMemSenderKeyStore::new();
    let dist1 = uuid::Uuid::from_u128(1);
    let skdm = run(create_sender_key_distribution_message(&sender_addr, dist1, &mut a_keys, &mut rng)).unwrap();
    // Carry it over the real session.
    let carried = alice_pair.encrypt(&idb, skdm.serialized());
    let plain = match carried {
        CiphertextMessage::SignalMessage(_) => bob.receive_signal(&ida, &carried).unwrap(),
        CiphertextMessage::PreKeySignalMessage(m) => bob.receive_setup(&ida, m.serialized(), false).unwrap(),
        _ => unreachable!(),
    };
    let got = SenderKeyDistributionMessage::try_from(&plain[..]).unwrap();
    run(process_sender_key_distribution_message(&sender_addr, &got, &mut b_keys)).unwrap();

    // 4,002 messages on chain 1, steps 0..=4001.
    let mut msgs: Vec<Vec<u8>> = Vec::new();
    for i in 0..=4001u32 {
        let m = run(group_encrypt(&mut a_keys, &sender_addr, dist1, format!("m{i}").as_bytes(), &mut rng)).unwrap();
        assert_eq!(m.iteration(), i);
        msgs.push(m.serialized().to_vec());
    }
    let it = |i: usize| SenderKeyMessage::try_from(&msgs[i][..]).unwrap().iteration();

    // Receiver reads step 0, so last seen = 0.
    assert_eq!(run(group_decrypt(&msgs[0], &mut b_keys, &sender_addr)).unwrap(), b"m0");
    let mut last_seen = 0u32;

    // Exactly 2,000 ahead passes the gate and decrypts; 2,001 ahead is dropped by the gate.
    assert!(within_step_limit(last_seen, it(2000)));
    assert!(!within_step_limit(last_seen, it(2001)));
    // The gate is Yap's: libsignal alone would have done the work for step 2,001.
    let mut probe = InMemSenderKeyStore::new();
    run(process_sender_key_distribution_message(&sender_addr, &got, &mut probe)).unwrap();
    assert_eq!(run(group_decrypt(&msgs[2001], &mut probe, &sender_addr)).unwrap(), b"m2001");

    assert_eq!(run(group_decrypt(&msgs[2000], &mut b_keys, &sender_addr)).unwrap(), b"m2000");
    last_seen = 2000;

    // Held back: the sender is now at step 4,001, 2,001 ahead of the receiver. Dropped.
    assert!(!within_step_limit(last_seen, it(4001)));
    assert!(within_step_limit(last_seen, it(4000)));

    // Recovery: a fresh distribution over the one-to-one session; new chain, new last-seen.
    let dist2 = uuid::Uuid::from_u128(2);
    let skdm2 = run(create_sender_key_distribution_message(&sender_addr, dist2, &mut a_keys, &mut rng)).unwrap();
    let carried2 = alice_pair.encrypt(&idb, skdm2.serialized());
    let plain2 = match carried2 {
        CiphertextMessage::SignalMessage(_) => bob.receive_signal(&ida, &carried2).unwrap(),
        CiphertextMessage::PreKeySignalMessage(m) => bob.receive_setup(&ida, m.serialized(), false).unwrap(),
        _ => unreachable!(),
    };
    run(process_sender_key_distribution_message(&sender_addr, &SenderKeyDistributionMessage::try_from(&plain2[..]).unwrap(), &mut b_keys)).unwrap();
    let fresh = run(group_encrypt(&mut a_keys, &sender_addr, dist2, b"after", &mut rng)).unwrap();
    assert!(within_step_limit(0, fresh.iteration()));
    assert_eq!(run(group_decrypt(fresh.serialized(), &mut b_keys, &sender_addr)).unwrap(), b"after");
}

// ---------------------------------------------------------------- 25 pins and retention

fn add_dummy(db: &Connection, group: &[u8; 16], id: u32) {
    Keys::add_bundle(db, group, id, PURPOSE_MONTHLY, 1, b"s", 1000 + id, b"k", 0).unwrap();
}
fn used_row(db: &Connection, group: &[u8; 16], bundle: u32, member: u8, base: u8) {
    db.execute(
        "INSERT INTO group_used_base_keys(group_id, bundle_id, member, base_key, used_ms) VALUES (?,?,?,?,0)",
        rusqlite::params![&group[..], bundle, vec![member; 32], vec![base; 33]],
    )
    .unwrap();
}

#[test]
fn the_26th_pin_is_refused_and_no_pin_is_released_early() {
    let (_p, db) = fresh_db("pins_cap");
    for id in 1..=26 {
        add_dummy(&db, &G1, id);
        Keys::mark_replaced(&db, &G1, id, 0).unwrap();
    }
    let end = Keys::retention_end(10 * DAY_MS);
    assert_eq!(end, 12 * DAY_MS, "signed expiry plus 2 days");
    for id in 1..=25 {
        Keys::pin(&db, &G1, id, end, DAY_MS / 2).unwrap();
    }
    assert_eq!(Keys::pins_active(&db, DAY_MS / 2).unwrap(), 25);
    assert_eq!(Keys::pin(&db, &G1, 26, end, DAY_MS / 2), Err(StateErr::TooManyPins));
    // Re-pinning one that is already pinned does not need a new slot, and can only extend.
    Keys::pin(&db, &G1, 3, end + DAY_MS, DAY_MS / 2).unwrap();
    Keys::pin(&db, &G1, 3, DAY_MS, DAY_MS / 2).unwrap();
    let until: i64 = db.query_row("SELECT pinned_until_ms FROM group_prekeys WHERE bundle_id = 3", [], |r| r.get(0)).unwrap();
    assert_eq!(until, end + DAY_MS, "a shorter pin never shortens");
    // Sweeping long after the 24-hour grace, before retention end, releases nothing.
    Keys::sweep(&db, 5 * DAY_MS).unwrap();
    assert_eq!(Keys::pins_active(&db, 5 * DAY_MS).unwrap(), 25);
    assert_eq!(Keys::pin(&db, &G2, 1, end, 5 * DAY_MS), Err(StateErr::NoSuchBundle));
    // Only the unpinned bundle 26 was swept.
    assert_eq!(Keys::bundle_count(&db).unwrap(), 25);
    // After the retention end the slots free up.
    let later = end + 1;
    assert_eq!(Keys::pins_active(&db, later).unwrap(), 1, "only bundle 3, extended by a day, is still held");
    add_dummy(&db, &G1, 30);
    Keys::pin(&db, &G1, 30, later + DAY_MS, later).unwrap();
}

#[test]
fn replaced_bundles_are_kept_for_24_hours_or_until_the_pin_ends_with_their_used_rows() {
    let (_p, db) = fresh_db("pins_retention");
    // 1: unpinned. 2: pinned to a 7-day expiry (retention end 9 days). 3: catch-up, never replaced. 4: current monthly.
    for id in 1..=4 {
        add_dummy(&db, &G1, id);
        used_row(&db, &G1, id, 9, id as u8);
    }
    db.execute("UPDATE group_prekeys SET purpose = 1 WHERE bundle_id = 3", []).unwrap();
    Keys::mark_replaced(&db, &G1, 1, 0).unwrap();
    Keys::mark_replaced(&db, &G1, 2, 0).unwrap();
    Keys::pin(&db, &G1, 2, Keys::retention_end(7 * DAY_MS), 0).unwrap();

    assert_eq!(Keys::sweep(&db, DAY_MS - 1).unwrap(), 0);
    assert_eq!(Keys::sweep(&db, DAY_MS).unwrap(), 1, "bundle 1: 24 hours over");
    assert_eq!(Keys::used_total(&db).unwrap(), 3, "its used rows went with it");
    assert_eq!(Keys::sweep(&db, 9 * DAY_MS - 1).unwrap(), 0, "pinned until retention end");
    assert_eq!(Keys::sweep(&db, 9 * DAY_MS).unwrap(), 1, "bundle 2 released at its retention end");
    assert_eq!(Keys::sweep(&db, 400 * DAY_MS).unwrap(), 0, "catch-up and current bundles stay");
    assert_eq!(Keys::bundle_count(&db).unwrap(), 2);
    assert_eq!(Keys::used_total(&db).unwrap(), 2);
}

#[test]
fn a_pinned_bundle_still_opens_a_late_set_up_but_an_unpinned_one_does_not() {
    let mut bob = Peer::new("pinreal_bob", G1, Scope::Group(G1), ident());
    let mut alice = Peer::new("pinreal_alice", G1, Scope::Group(G1), ident());
    let mut carol = Peer::new("pinreal_carol", G1, Scope::Group(G1), ident());
    let pinned = bob.add_bundle(1, 10, PURPOSE_MONTHLY);
    let unpinned = bob.add_bundle(2, 11, PURPOSE_MONTHLY);
    let late_a = alice.open_to(&bob.identity(), &pinned, b"late");
    let late_c = carol.open_to(&bob.identity(), &unpinned, b"late");
    // Monthly replacement at day 0; Bob pins bundle 1 (friend request expiring day 7).
    Keys::mark_replaced(&bob.db, &G1, 1, 0).unwrap();
    Keys::mark_replaced(&bob.db, &G1, 2, 0).unwrap();
    Keys::pin(&bob.db, &G1, 1, Keys::retention_end(7 * DAY_MS), 0).unwrap();
    Keys::sweep(&bob.db, 5 * DAY_MS).unwrap();
    bob.restart();

    assert_eq!(bob.receive_setup(&alice.identity(), &late_a, false).unwrap(), b"late");
    assert!(bob.receive_setup(&carol.identity(), &late_c, false).is_err(), "deleted pre-key: the set-up fails");
}

#[test]
fn catch_up_used_rows_are_counted_per_member_and_per_group() {
    let (_p, db) = fresh_db("rows256");
    add_dummy(&db, &G1, 1);
    add_dummy(&db, &G2, 1);
    for n in 0..=255u8 {
        used_row(&db, &G1, 1, 5, n);
    }
    used_row(&db, &G1, 1, 6, 0);
    used_row(&db, &G2, 1, 5, 0);
    assert_eq!(Keys::used_rows(&db, &G1, &[5; 32]).unwrap(), 256);
    assert_eq!(Keys::used_rows(&db, &G1, &[6; 32]).unwrap(), 1);
    assert_eq!(Keys::used_rows(&db, &G2, &[5; 32]).unwrap(), 1);
    // What happens on a 257th row is not decided in the proposals; nothing is enforced here.
}

// ---------------------------------------------------------------- session separation

#[test]
fn contact_and_group_sessions_with_the_same_person_are_kept_separate() {
    let bob_id = ident();
    let alice_id = ident();
    let (ida, idb) = (*alice_id.identity_key(), *bob_id.identity_key());
    // Bob's phone: one file, three session scopes, bundles in two groups.
    let mut bob = Peer::new("sep_bob", G1, Scope::Contact, bob_id);
    let g1_catch = bob.add_bundle(1, 10, PURPOSE_CATCH_UP);
    let g1_month = bob.add_bundle(2, 11, PURPOSE_MONTHLY);
    bob.kyber.group = G2;
    let g2_catch = bob.add_bundle(1, 10, PURPOSE_CATCH_UP);

    // Alice has one independent session store per context.
    let mut alice_contact = Peer::new("sep_alice_c", G1, Scope::Contact, alice_id);
    let mut alice_g1 = Peer::new("sep_alice_g1", G1, Scope::Group(G1), alice_id);
    let mut alice_g2 = Peer::new("sep_alice_g2", G2, Scope::Group(G2), alice_id);
    let s_contact = alice_contact.open_to(&idb, &g1_month, b"contact");
    let s_g1 = alice_g1.open_to(&idb, &g1_catch, b"g1");
    let s_g2 = alice_g2.open_to(&idb, &g2_catch, b"g2");

    // Bob accepts each into its own scope.
    bob.sessions.scope = Scope::Contact;
    bob.kyber.group = G1;
    assert_eq!(bob.receive_setup(&ida, &s_contact, false).unwrap(), b"contact");
    bob.sessions.scope = Scope::Group(G1);
    assert_eq!(bob.receive_setup(&ida, &s_g1, false).unwrap(), b"g1");
    bob.sessions.scope = Scope::Group(G2);
    bob.kyber.group = G2;
    assert_eq!(bob.receive_setup(&ida, &s_g2, false).unwrap(), b"g2");
    assert_eq!(count_sessions(&bob.db), (1, 2));

    // Each scope's session decrypts only its own traffic.
    bob.sessions.scope = Scope::Group(G1);
    let r_g1 = bob.encrypt(&ida, b"to g1");
    bob.sessions.scope = Scope::Group(G2);
    let r_g2 = bob.encrypt(&ida, b"to g2");
    bob.sessions.scope = Scope::Contact;
    let r_c = bob.encrypt(&ida, b"to contact");
    assert_eq!(alice_g1.receive_signal(&idb, &r_g1).unwrap(), b"to g1");
    assert_eq!(alice_g2.receive_signal(&idb, &r_g2).unwrap(), b"to g2");
    assert_eq!(alice_contact.receive_signal(&idb, &r_c).unwrap(), b"to contact");
    assert!(alice_g1.receive_signal(&idb, &r_g2).is_err(), "a group 2 message does not open under group 1's session");
    assert!(alice_contact.receive_signal(&idb, &r_g1).is_err(), "nor under the contact session");

    // A set-up for group 1's pre-key replayed into group 2's context finds no such key or fails to open.
    bob.kyber.group = G2;
    bob.sessions.scope = Scope::Group(G2);
    assert!(bob.receive_setup(&ida, &s_g1, false).is_err());

    // Used-base-key rows are kept per group and bundle.
    for (g, b, n) in [(G1, 1, 1), (G1, 2, 1), (G2, 1, 1)] {
        let c: i64 = bob.db.query_row("SELECT COUNT(*) FROM group_used_base_keys WHERE group_id = ? AND bundle_id = ?", rusqlite::params![&g[..], b], |r| r.get(0)).unwrap();
        assert_eq!(c, n);
    }

    // Removing one group's session leaves the others.
    bob.db.execute("DELETE FROM group_sessions WHERE group_id = ?", [&G1[..]]).unwrap();
    assert_eq!(count_sessions(&bob.db), (1, 1), "the contact session and group 2's session are untouched");
}

// ---------------------------------------------------------------- owner-approved rules (29 November 2026)

#[test]
fn unknown_sender_is_refused_and_nothing_is_stored() {
    let mut bob = Peer::new("unk_bob", G1, Scope::Group(G1), ident());
    let mut alice = Peer::new("unk_alice", G1, Scope::Group(G1), ident());
    let bundle = bob.add_bundle(1, 10, PURPOSE_CATCH_UP);
    let setup = alice.open_to(&bob.identity(), &bundle, b"first");
    let msg = PreKeySignalMessage::try_from(&setup[..]).unwrap();
    let mut rng = OsRng.unwrap_err();
    let (remote, local) = (bob.remote(&alice.identity()), bob.local());
    bob.kyber.member = None;
    begin(&bob.db);
    let r = run(message_decrypt_prekey(&msg, &remote, &local, &mut bob.sessions, &mut bob.ids, &mut bob.prekeys, &bob.signed_store, &mut bob.kyber, &mut rng));
    rollback(&bob.db);
    assert!(r.is_err());
    assert_eq!(Keys::used_total(&bob.db).unwrap(), 0);
    assert_eq!(count_sessions(&bob.db), (0, 0));
    // With the sender known, the same message is accepted.
    assert_eq!(bob.receive_setup(&alice.identity(), &setup, false).unwrap(), b"first");
}

#[test]
fn the_257th_catch_up_set_up_from_one_member_is_refused() {
    let mut bob = Peer::new("cap_bob", G1, Scope::Group(G1), ident());
    let mut alice = Peer::new("cap_alice", G1, Scope::Group(G1), ident());
    let mut carol = Peer::new("cap_carol", G1, Scope::Group(G1), ident());
    let bundle = bob.add_bundle(1, 10, PURPOSE_CATCH_UP);
    let a = alice.identity();
    for n in 0..256u32 {
        let mut base = vec![5u8; 33];
        base[1..5].copy_from_slice(&n.to_be_bytes());
        bob.db
            .execute("INSERT INTO group_used_base_keys(group_id, bundle_id, member, base_key, used_ms) VALUES (?,1,?,?,0)", rusqlite::params![&G1[..], &member_of(&a)[..], base])
            .unwrap();
    }
    let setup = alice.open_to(&bob.identity(), &bundle, b"257th");
    assert!(bob.receive_setup(&a, &setup, false).is_err());
    assert_eq!(bob.used(&a), 256, "refused: no row added");
    assert_eq!(count_sessions(&bob.db), (0, 0), "and no session installed");
    // Another member is unaffected, and a monthly bundle has no such cap.
    let setup_c = carol.open_to(&bob.identity(), &bundle, b"carol");
    assert_eq!(bob.receive_setup(&carol.identity(), &setup_c, false).unwrap(), b"carol");
}

#[test]
fn keys_are_gone_at_exactly_start_plus_24_hours_and_pins_end_exactly_at_retention_end() {
    let (_p, db) = fresh_db("exact");
    for id in 1..=3 {
        add_dummy(&db, &G1, id);
        used_row(&db, &G1, id, 9, id as u8);
        Keys::mark_replaced(&db, &G1, id, 1_000).unwrap();
    }
    let end = Keys::retention_end(7 * DAY_MS);
    Keys::pin(&db, &G1, 3, end, 1_000).unwrap();
    assert_eq!(Keys::sweep(&db, 1_000 + DAY_MS - 1).unwrap(), 0);
    assert_eq!(Keys::sweep(&db, 1_000 + DAY_MS).unwrap(), 2, "unpinned bundles gone at exactly +24 h");
    assert_eq!(Keys::used_total(&db).unwrap(), 1);
    assert_eq!(Keys::pins_active(&db, end - 1).unwrap(), 1);
    assert_eq!(Keys::pins_active(&db, end).unwrap(), 0, "a pin is not in force at its retention end");
    assert_eq!(Keys::sweep(&db, end - 1).unwrap(), 0);
    assert_eq!(Keys::sweep(&db, end).unwrap(), 1, "pinned bundle gone at exactly the retention end");
    assert_eq!(Keys::bundle_count(&db).unwrap(), 0);
}
