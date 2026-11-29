//! Gate 1 (storage schema, question 5): serialised sizes of the libsignal records the Yap
//! schema stores as opaque blobs, on the pinned libsignal revision. Prints a Markdown report.
//! A largest-seen value is evidence, not a proven maximum; where the library has a cap the
//! report says which scenario was built to reach it.
//!
//! Test harness only. Not linked into the app. Not reviewed. Not an audit.

use libsignal_protocol::*;
use rand::{TryRngCore, rngs::OsRng};
use std::fmt::Write as _;
use std::time::SystemTime;

fn addr(n: &str) -> ProtocolAddress {
    ProtocolAddress::new(n.into(), DeviceId::new(1).unwrap())
}

struct Side {
    store: InMemSignalProtocolStore,
}

fn zero() -> Timestamp {
    Timestamp::from_epoch_millis(0)
}

/// Bob's published records (signed + Kyber last-resort) saved in his store; returns the bundle.
async fn make_bundle(
    bob: &mut InMemSignalProtocolStore,
    ids: u32,
) -> Result<PreKeyBundle, SignalProtocolError> {
    let mut rng = OsRng.unwrap_err();
    let id = bob.identity_store.get_identity_key_pair().await?;
    let signed = KeyPair::generate(&mut rng);
    let sig = id
        .private_key()
        .calculate_signature(&signed.public_key.serialize(), &mut rng)?;
    let pq = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut rng);
    let pq_sig = id
        .private_key()
        .calculate_signature(&pq.public_key.serialize(), &mut rng)?;
    bob.signed_pre_key_store
        .save_signed_pre_key(
            ids.into(),
            &SignedPreKeyRecord::new(ids.into(), zero(), &signed, &sig),
        )
        .await?;
    bob.kyber_pre_key_store
        .save_kyber_pre_key(
            ids.into(),
            &KyberPreKeyRecord::new(ids.into(), zero(), &pq, &pq_sig),
        )
        .await?;
    PreKeyBundle::new(
        2,
        DeviceId::new(1).unwrap(),
        None,
        ids.into(),
        signed.public_key,
        sig.to_vec(),
        ids.into(),
        pq.public_key.clone(),
        pq_sig.to_vec(),
        *id.identity_key(),
    )
}

async fn open_session(
    alice: &mut Side,
    bob: &mut Side,
    ids: u32,
) -> Result<(), SignalProtocolError> {
    let mut rng = OsRng.unwrap_err();
    let bundle = make_bundle(&mut bob.store, ids).await?;
    process_prekey_bundle(
        &addr("bob"),
        &addr("alice"),
        &mut alice.store.session_store,
        &mut alice.store.identity_store,
        &bundle,
        SystemTime::now(),
        &mut rng,
    )
    .await
}

async fn encrypt(
    from: &mut Side,
    me: &str,
    them: &str,
    body: &[u8],
) -> Result<CiphertextMessage, SignalProtocolError> {
    let mut rng = OsRng.unwrap_err();
    message_encrypt(
        body,
        &addr(them),
        &addr(me),
        &mut from.store.session_store,
        &mut from.store.identity_store,
        SystemTime::now(),
        &mut rng,
    )
    .await
}

async fn decrypt(
    to: &mut Side,
    me: &str,
    them: &str,
    m: &CiphertextMessage,
) -> Result<Vec<u8>, SignalProtocolError> {
    let mut rng = OsRng.unwrap_err();
    message_decrypt(
        m,
        &addr(them),
        &addr(me),
        &mut to.store.session_store,
        &mut to.store.identity_store,
        &mut to.store.pre_key_store,
        &to.store.signed_pre_key_store,
        &mut to.store.kyber_pre_key_store,
        &mut rng,
    )
    .await
}

async fn session_len(s: &Side, other: &str) -> usize {
    s.store
        .session_store
        .load_session(&addr(other))
        .await
        .unwrap()
        .unwrap()
        .serialize()
        .unwrap()
        .len()
}

fn main() {
    futures::executor::block_on(run()).unwrap();
}

async fn run() -> Result<(), SignalProtocolError> {
    let mut rng = OsRng.unwrap_err();
    let mut md = String::new();
    macro_rules! row { ($($t:tt)*) => {{ writeln!(md, $($t)*).unwrap(); }} }
    row!("# libsignal record sizes (gate 1, question 5)\n");
    row!(
        "Pinned libsignal `257105c55a7389ca6b1e85185e2769465e6729f1` (v0.104.0). Desktop, `x86_64-pc-windows-msvc`."
    );
    row!("Sizes are `serialize()` lengths in bytes. Largest seen, not proven maxima.\n");

    // ---- key and pre-key records -------------------------------------------------
    row!("## Keys and pre-key records\n");
    row!("| Record | Bytes |\n| --- | ---: |");
    let idp = IdentityKeyPair::generate(&mut rng);
    row!(
        "| identity public key (`serialize`) | {} |",
        idp.identity_key().serialize().len()
    );
    row!(
        "| identity private key (`serialize`) | {} |",
        idp.private_key().serialize().len()
    );
    row!(
        "| identity key pair (`IdentityKeyPair::serialize`) | {} |",
        idp.serialize().len()
    );
    let kp = KeyPair::generate(&mut rng);
    row!(
        "| EC public key (base key, signed pre-key public) | {} |",
        kp.public_key.serialize().len()
    );
    row!(
        "| one-time `PreKeyRecord` | {} |",
        PreKeyRecord::new(1.into(), &kp).serialize()?.len()
    );
    let sig = idp
        .private_key()
        .calculate_signature(&kp.public_key.serialize(), &mut rng)?;
    row!(
        "| `SignedPreKeyRecord` | {} |",
        SignedPreKeyRecord::new(1.into(), zero(), &kp, &sig)
            .serialize()?
            .len()
    );
    let pq = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut rng);
    let pq_sig = idp
        .private_key()
        .calculate_signature(&pq.public_key.serialize(), &mut rng)?;
    row!(
        "| Kyber 1024 public key | {} |",
        pq.public_key.serialize().len()
    );
    row!(
        "| `KyberPreKeyRecord` | {} |",
        KyberPreKeyRecord::new(1.into(), zero(), &pq, &pq_sig)
            .serialize()?
            .len()
    );

    // ---- sessions -----------------------------------------------------------------
    row!("\n## Session records (contact or group-member one-to-one)\n");
    row!("| Scenario | Bytes | Of the 524,288 limit |\n| --- | ---: | ---: |");
    let pct = |n: usize| format!("{:.1}%", n as f64 * 100.0 / 512_000.0);
    let mut alice = Side {
        store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 1)?,
    };
    let mut bob = Side {
        store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 2)?,
    };
    open_session(&mut alice, &mut bob, 1).await?;
    let l = session_len(&alice, "bob").await;
    row!(
        "| initiator, after set-up, before any message | {l} | {} |",
        pct(l)
    );
    let m = encrypt(&mut alice, "alice", "bob", b"hi").await?;
    row!(
        "| first message (`PreKeySignalMessage` incl. Kyber ciphertext), 2-byte body | wire {} | |",
        m.serialize().len()
    );
    decrypt(&mut bob, "bob", "alice", &m).await?;
    let l = session_len(&bob, "alice").await;
    row!("| responder, after the first message | {l} | {} |", pct(l));
    let r = encrypt(&mut bob, "bob", "alice", b"ok").await?;
    row!(
        "| reply (`SignalMessage`), 2-byte body | wire {} | |",
        r.serialize().len()
    );
    decrypt(&mut alice, "alice", "bob", &r).await?;
    for _ in 0..200 {
        let m = encrypt(&mut alice, "alice", "bob", b"x").await?;
        decrypt(&mut bob, "bob", "alice", &m).await?;
        let r = encrypt(&mut bob, "bob", "alice", b"y").await?;
        decrypt(&mut alice, "alice", "bob", &r).await?;
    }
    let l = session_len(&bob, "alice").await;
    row!("| after 200 alternating exchanges | {l} | {} |", pct(l));

    // Skipped message keys: Alice sends 2,001, Bob decrypts only the last (2,000 skipped).
    let mut msgs = Vec::new();
    for _ in 0..2001 {
        msgs.push(encrypt(&mut alice, "alice", "bob", b"z").await?);
    }
    decrypt(&mut bob, "bob", "alice", msgs.last().unwrap()).await?;
    let l = session_len(&bob, "alice").await;
    row!(
        "| receiver after a gap of 2,000 skipped keys (one chain) | {l} | {} |",
        pct(l)
    );

    // Archived states: repeated set-ups by Alice, each followed by a 2,001 message gap.
    let mut worst = l;
    let mut rounds = 0;
    for ids in 2..=44u32 {
        open_session(&mut alice, &mut bob, ids).await?;
        let first = encrypt(&mut alice, "alice", "bob", b"a").await?;
        decrypt(&mut bob, "bob", "alice", &first).await?;
        let mut last = None;
        for _ in 0..2001 {
            last = Some(encrypt(&mut alice, "alice", "bob", b"z").await?);
        }
        decrypt(&mut bob, "bob", "alice", last.as_ref().unwrap()).await?;
        worst = worst.max(session_len(&bob, "alice").await);
        rounds = ids - 1;
        if matches!(ids, 6 | 11 | 21 | 41 | 44) {
            let l = session_len(&bob, "alice").await;
            row!(
                "| responder after {rounds} further set-ups, each with a 2,000-key gap | {l} | {} |",
                pct(l)
            );
        }
    }
    row!(
        "| **largest session seen in this run** (after {rounds} set-ups) | **{worst}** | **{}** |",
        pct(worst)
    );

    // ---- sender-key records -----------------------------------------------------------
    row!("\n## Sender-key records (one per distribution ID)\n");
    row!("| Scenario | Bytes |\n| --- | ---: |");
    let dist = uuid::Uuid::from_bytes([7; 16]);
    let mut a_keys = InMemSenderKeyStore::new();
    let skdm =
        create_sender_key_distribution_message(&addr("alice"), dist, &mut a_keys, &mut rng).await?;
    row!(
        "| distribution message (`SenderKeyDistributionMessage`) | {} |",
        skdm.serialized().len()
    );
    let own = a_keys
        .load_sender_key(&addr("alice"), dist)
        .await?
        .unwrap()
        .serialize()?
        .len();
    row!("| sender's own record, fresh | {own} |");
    let mut b_keys = InMemSenderKeyStore::new();
    process_sender_key_distribution_message(&addr("alice"), &skdm, &mut b_keys).await?;
    row!(
        "| receiver's record, fresh | {} |",
        b_keys
            .load_sender_key(&addr("alice"), dist)
            .await?
            .unwrap()
            .serialize()?
            .len()
    );
    let mut gm = Vec::new();
    for _ in 0..2001 {
        gm.push(group_encrypt(&mut a_keys, &addr("alice"), dist, b"m", &mut rng).await?);
    }
    group_decrypt(gm.last().unwrap().serialized(), &mut b_keys, &addr("alice")).await?;
    let l = b_keys
        .load_sender_key(&addr("alice"), dist)
        .await?
        .unwrap()
        .serialize()?
        .len();
    row!("| receiver's record after a gap of 2,000 skipped keys | {l} |");
    row!(
        "| group message wire size, 1-byte text | {} |",
        gm[0].serialized().len()
    );
    // Several chains under one distribution ID (libsignal keeps up to 5 states).
    let mut worst = l;
    for n in 1..=7u8 {
        let mut a2 = InMemSenderKeyStore::new();
        let s2 =
            create_sender_key_distribution_message(&addr("alice"), dist, &mut a2, &mut rng).await?;
        process_sender_key_distribution_message(&addr("alice"), &s2, &mut b_keys).await?;
        let mut last = None;
        for _ in 0..2001 {
            last = Some(group_encrypt(&mut a2, &addr("alice"), dist, b"m", &mut rng).await?);
        }
        group_decrypt(last.unwrap().serialized(), &mut b_keys, &addr("alice")).await?;
        let l = b_keys
            .load_sender_key(&addr("alice"), dist)
            .await?
            .unwrap()
            .serialize()?
            .len();
        worst = worst.max(l);
        if matches!(n, 2 | 4 | 5 | 7) {
            row!(
                "| receiver's record with {} chains, each with a 2,000-key gap | {l} |",
                n + 1
            );
        }
    }
    row!("| **largest sender-key record seen** | **{worst}** |");

    // ---- what makes a session record grow --------------------------------------------------------------
    row!("
## What makes a session record grow (libsignal caps: 40 archived states, 5 receiver chains per state, 2,000 kept skipped keys per chain)
");
    row!(
        "| Scenario (receiver side) | Bytes |
| --- | ---: |"
    );
    // (a) archived states with no gaps
    let mut a = Side {
        store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 1)?,
    };
    let mut b = Side {
        store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 2)?,
    };
    open_session(&mut a, &mut b, 1).await?;
    let m = encrypt(&mut a, "alice", "bob", b"a").await?;
    decrypt(&mut b, "bob", "alice", &m).await?;
    let r = encrypt(&mut b, "bob", "alice", b"b").await?;
    decrypt(&mut a, "alice", "bob", &r).await?;
    let base = session_len(&b, "alice").await;
    row!("| one live state, one exchange, no gaps | {base} |");
    for ids in 2..=42u32 {
        open_session(&mut a, &mut b, ids).await?;
        let m = encrypt(&mut a, "alice", "bob", b"a").await?;
        decrypt(&mut b, "bob", "alice", &m).await?;
        let r = encrypt(&mut b, "bob", "alice", b"b").await?;
        decrypt(&mut a, "alice", "bob", &r).await?;
        if matches!(ids, 6 | 21 | 41 | 42) {
            row!(
                "| {} archived states, each one exchange, **no skipped keys** | {} |",
                ids - 1,
                session_len(&b, "alice").await
            );
        }
    }
    // (b) one state, k receiver chains each with a 2,000-key gap
    let mut a = Side {
        store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 1)?,
    };
    let mut b = Side {
        store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 2)?,
    };
    open_session(&mut a, &mut b, 1).await?;
    let m = encrypt(&mut a, "alice", "bob", b"a").await?;
    decrypt(&mut b, "bob", "alice", &m).await?;
    let mut one_chain = 0;
    for chain in 1..=7u32 {
        let r = encrypt(&mut b, "bob", "alice", b"b").await?;
        decrypt(&mut a, "alice", "bob", &r).await?;
        let mut last = None;
        for _ in 0..2001 {
            last = Some(encrypt(&mut a, "alice", "bob", b"z").await?);
        }
        decrypt(&mut b, "bob", "alice", last.as_ref().unwrap()).await?;
        let l = session_len(&b, "alice").await;
        if chain == 1 {
            one_chain = l;
        }
        if matches!(chain, 1 | 2 | 5 | 6 | 7) {
            row!("| one state, {chain} receiver chain(s) each with a 2,000-key gap | {l} |");
        }
    }
    let per_key = (one_chain.saturating_sub(base)) as f64 / 2000.0;
    row!("| **per skipped key (derived from one chain)** | about {per_key:.1} |");
    // (c) the largest the caps allow: 41 states, each with 5 gapped chains
    let mut a = Side {
        store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 1)?,
    };
    let mut b = Side {
        store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 2)?,
    };
    let mut mark = Vec::new();
    for ids in 1..=42u32 {
        open_session(&mut a, &mut b, ids).await?;
        let m = encrypt(&mut a, "alice", "bob", b"a").await?;
        decrypt(&mut b, "bob", "alice", &m).await?;
        for _ in 0..5 {
            let r = encrypt(&mut b, "bob", "alice", b"b").await?;
            decrypt(&mut a, "alice", "bob", &r).await?;
            let mut last = None;
            for _ in 0..2001 {
                last = Some(encrypt(&mut a, "alice", "bob", b"z").await?);
            }
            decrypt(&mut b, "bob", "alice", last.as_ref().unwrap()).await?;
        }
        if matches!(ids, 1 | 2 | 11 | 21 | 41 | 42) {
            mark.push((ids, session_len(&b, "alice").await));
        }
    }
    for (ids, l) in &mark {
        row!(
            "| {ids} state(s) (current plus {} archived), each with 5 chains x 2,000 skipped keys | {l} |",
            ids - 1
        );
    }
    row!(
        "| **largest the library caps allow, as built here** | **{}** |",
        mark.last().unwrap().1
    );

    // ---- exact-byte messages ------------------------------------------------------------------
    row!("\n## libsignal message overhead on a session\n");
    row!(
        "The libsignal message bytes stored as exact-byte records (cached replies, pending pieces) are the plaintext plus this overhead.\n"
    );
    row!(
        "| Plaintext bytes | `PreKeySignalMessage` (first message, with Kyber) | `SignalMessage` (open session) |\n| ---: | ---: | ---: |"
    );
    for body in [0usize, 100, 1_784 + 40, 4_000, 8_192, 16_384, 65_000] {
        let mut a = Side {
            store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 1)?,
        };
        let mut b = Side {
            store: InMemSignalProtocolStore::new(IdentityKeyPair::generate(&mut rng), 2)?,
        };
        open_session(&mut a, &mut b, 1).await?;
        let pk = encrypt(&mut a, "alice", "bob", &vec![5u8; body]).await?;
        let pk_len = pk.serialize().len();
        decrypt(&mut b, "bob", "alice", &pk).await?;
        let reply = encrypt(&mut b, "bob", "alice", b"o").await?;
        decrypt(&mut a, "alice", "bob", &reply).await?;
        let sm = encrypt(&mut a, "alice", "bob", &vec![5u8; body]).await?;
        row!("| {body} | {pk_len} | {} |", sm.serialize().len());
    }

    print!("{md}");
    std::fs::write(
        concat!(env!("CARGO_MANIFEST_DIR"), "/results/record-sizes.md"),
        &md,
    )
    .unwrap();
    Ok(())
}
