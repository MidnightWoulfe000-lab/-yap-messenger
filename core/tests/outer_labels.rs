use yap_core::envelope::{Envelope, Header};
use yap_core::labels::*;
use yap_core::outer::{
    derive_key, open, seal, OpenError, CT_MESSAGE, KIND_CONTACT, KIND_GROUP, KIND_INBOX, OVERHEAD,
};

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

struct V {
    name: String,
    kind: u8,
    info: Vec<u8>,
    key: Vec<u8>,
    nonce: Vec<u8>,
    ad: Vec<u8>,
    plaintext: Vec<u8>,
    sealed: Vec<u8>,
}

/// The v3.1 vectors built by `experiments/outer-layer-vectors` (its own implementation).
fn vectors() -> Vec<V> {
    let text = include_str!("outer-v3.1-vectors.txt").replace("\r\n", "\n");
    let mut out: Vec<V> = vec![];
    for line in text.lines() {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push(V {
                name: name.into(),
                kind: 0,
                info: vec![],
                key: vec![],
                nonce: vec![],
                ad: vec![],
                plaintext: vec![],
                sealed: vec![],
            });
        } else if let (Some(v), Some((k, val))) = (out.last_mut(), line.split_once(" = ")) {
            let k = k.trim();
            let b = unhex(val.trim());
            match k {
                "kind" => v.kind = b[0],
                "info" => v.info = b,
                "key" => v.key = b,
                "nonce" => v.nonce = b,
                "ad" => v.ad = b,
                "plaintext" => v.plaintext = b,
                "sealed" => v.sealed = b,
                _ => panic!("{k}"),
            }
        }
    }
    out
}

const LABEL_KEY: [u8; 32] = [0x11; 32];

#[test]
fn core_reproduces_the_v3_1_vectors_byte_for_byte() {
    let vs = vectors();
    assert_eq!(vs.len(), 7);
    for v in &vs {
        let key = derive_key(&LABEL_KEY, &v.info);
        assert_eq!(key.to_vec(), v.key, "{}", v.name);
        let sealed = seal(
            &key,
            v.nonce.as_slice().try_into().unwrap(),
            &v.ad,
            v.plaintext[0],
            &v.plaintext[1..],
        );
        assert_eq!(sealed, v.sealed, "{}", v.name);
        // It opens under its own kind, with the content type back, and only there for pieces.
        let (ct, body) = open(&key, &v.ad, v.kind, false, &v.sealed).unwrap();
        assert_eq!(
            (ct, body.as_slice()),
            (v.plaintext[0], &v.plaintext[1..]),
            "{}",
            v.name
        );
        // The associated data is bound: a changed byte fails.
        let mut bad = v.ad.clone();
        bad[5] ^= 1;
        assert_eq!(
            open(&key, &bad, v.kind, false, &v.sealed),
            Err(OpenError::Authentication),
            "{}",
            v.name
        );
        assert!(v.sealed.len() > OVERHEAD);
    }
}

#[test]
fn the_70_byte_binding_matches_the_vectors_associated_data() {
    // The group envelope vector: class 2, 40 starting copies, noon on 27 November 2026.
    let v = &vectors()[0];
    let noon = 1_795_780_800_000u64;
    let h = Header {
        class: 2,
        copies: 40,
        id: [1; 16],
        destination: [0x33; 16],
        sender_hint: [0x44; 16],
        created_ms: noon,
        expires_ms: noon + 86_400_000,
        hops: 8,
    };
    assert_eq!(h.binding().to_vec(), v.ad);
    // The binding goes into a real envelope unchanged, and the hop byte is outside it.
    let e = Envelope::new(h, vec![1; 10]).unwrap();
    assert_eq!(&e.encode()[..70], &h.binding()[..]);
}

#[test]
fn content_types_are_placed_and_refused_as_written() {
    let vs = vectors();
    let key = derive_key(&LABEL_KEY, &vs[1].info); // group attachment piece, kind 0x01
                                                   // 0x02 is refused in a batch, and under an inbox key.
    assert_eq!(
        open(&key, &vs[1].ad, KIND_GROUP, true, &vs[1].sealed),
        Err(OpenError::ContentType(0x02))
    );
    assert_eq!(
        open(&key, &vs[1].ad, KIND_INBOX, false, &vs[1].sealed),
        Err(OpenError::ContentType(0x02))
    );
    // Unknown content types and wrong formats.
    for ct in [0x00u8, 0x03, 0xff] {
        let s = seal(&key, &[7; 24], b"ad", ct, b"x");
        assert_eq!(
            open(&key, b"ad", KIND_CONTACT, false, &s),
            Err(OpenError::ContentType(ct))
        );
    }
    let good = seal(&key, &[7; 24], b"ad", CT_MESSAGE, b"x");
    assert!(open(&key, b"ad", KIND_INBOX, false, &good).is_ok());
    assert_eq!(
        open(&key, b"ad", KIND_CONTACT, false, &good[..good.len() - 1]),
        Err(OpenError::Authentication)
    );
    for n in 0..OVERHEAD + 1 {
        assert_eq!(
            open(&key, b"ad", KIND_CONTACT, false, &good[..n]),
            Err(OpenError::Format),
            "{n}"
        );
    }
    let mut tagged = good.clone();
    tagged[0] = b'X';
    assert_eq!(
        open(&key, b"ad", KIND_CONTACT, false, &tagged),
        Err(OpenError::Format)
    );
    // Each part of the sealed bytes is checked: flip every byte.
    for i in 4..good.len() {
        let mut b = good.clone();
        b[i] ^= 1;
        assert!(
            open(&key, b"ad", KIND_CONTACT, false, &b).is_err(),
            "byte {i}"
        );
    }
}

#[test]
fn weekly_step_label_key_and_tag() {
    let secret = [0x5a; 32];
    // Stepping is a chain, and never backwards.
    let w1 = step(&secret, 100);
    let w2 = step(&w1, 101);
    assert_eq!(secret_for(&secret, 100, 100), Ok(secret));
    assert_eq!(secret_for(&secret, 100, 101), Ok(w1));
    assert_eq!(secret_for(&secret, 100, 102), Ok(w2));
    assert_eq!(secret_for(&secret, 100, 99), Err(StepError::BeforeStart));
    assert!(secret_for(&secret, 100, 100 + MAX_STEPS).is_ok());
    assert_eq!(
        secret_for(&secret, 100, 101 + MAX_STEPS),
        Err(StepError::TooManySteps)
    );
    assert_ne!(step(&secret, 100), step(&secret, 101)); // the week number is in the info
                                                        // Separate salts: the secret is never used directly for two jobs.
    let (lk, nk) = (label_key(&secret), link_key(&secret));
    assert_ne!(lk, nk);
    assert_ne!(lk, secret);
    assert_ne!(label_key(&w1), lk);
    // Tags: direction, epoch and key each change it; the same inputs give the same tag.
    let t = tag(&lk, 1, 491_000);
    assert_eq!(t, tag(&lk, 1, 491_000));
    assert_ne!(t, tag(&lk, 2, 491_000));
    assert_ne!(t, tag(&lk, 1, 491_001));
    assert_ne!(t, tag(&label_key(&w1), 1, 491_000));
    // Direction by the smaller canonical identity key (unsigned bytes).
    let (mut a, mut b) = ([5u8; 33], [5u8; 33]);
    a[0] = 0x05;
    b[0] = 0x05;
    b[32] = 6;
    assert_eq!(direction(&a, &b), 1);
    assert_eq!(direction(&b, &a), 2);
    // Regression pins (made by this code, not an independent known answer).
    assert_eq!(
        hex(&w1),
        "bf1ecdd77370c175562d899c2b36339b41a6356ee05e2eddd4a7e54856258dbc"
    );
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn the_recipient_indexes_27_epochs_and_saturates_near_zero() {
    let now = 491_000u64 * HOUR_MS + 123;
    let e = indexed_epochs(now);
    assert_eq!(e.len(), 27);
    assert_eq!((e[0], *e.last().unwrap()), (491_000 - 25, 491_000 + 1));
    // Near zero: each clamped epoch is listed once, nothing wraps.
    let e = indexed_epochs(3 * HOUR_MS);
    assert_eq!(e, vec![0, 1, 2, 3, 4]);
    assert_eq!(indexed_epochs(0), vec![0, 1]);
}
