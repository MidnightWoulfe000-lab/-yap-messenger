use yap_noise_pairing_signature::*;

fn ser(p: &libsignal_protocol::IdentityKeyPair) -> [u8; 33] {
    p.identity_key().serialize().as_ref().try_into().unwrap()
}

struct World {
    a: libsignal_protocol::IdentityKeyPair,
    b: libsignal_protocol::IdentityKeyPair,
    ba: Vec<u8>,
    bb: Vec<u8>,
    hash: [u8; 32],
    secret: [u8; 32],
    week: u64,
}

fn world() -> World {
    World { a: generate(), b: generate(), ba: vec![0xa1; 1_883], bb: vec![0xb2; 1_883], hash: [0xcc; 32], secret: [0xdd; 32], week: 2_912 }
}

fn bytes(w: &World) -> Vec<u8> {
    signed_bytes_for((w.a.identity_key(), &w.ba), (w.b.identity_key(), &w.bb), &w.hash, w.week, &w.secret)
}

#[test]
fn both_phones_sign_and_verify_each_other() {
    let w = world();
    let s = bytes(&w);
    // Whichever phone builds the bytes gets the same ones.
    let s2 = signed_bytes_for((w.b.identity_key(), &w.bb), (w.a.identity_key(), &w.ba), &w.hash, w.week, &w.secret);
    assert_eq!(s, s2);
    let from_a = sign(&w.a, &s);
    let from_b = sign(&w.b, &s);
    assert_eq!(from_a.len(), 101);
    assert_eq!(&from_a[..4], b"YPC1");
    assert_eq!(&from_a[4..37], &ser(&w.a));
    assert_eq!(verify(&from_a, &ser(&w.a), &s), Ok(()));
    assert_eq!(verify(&from_b, &ser(&w.b), &s), Ok(()));
}

#[test]
fn a_signature_covers_every_part_of_the_bytes() {
    let w = world();
    let rec = sign(&w.a, &bytes(&w));
    let ok = |w2: &World| verify(&rec, &ser(&w.a), &bytes(w2));
    assert_eq!(ok(&w), Ok(()));
    // Another channel (handshake hash), week, secret, or bundle: the old signature does not verify.
    let mut x = world();
    x.a = libsignal_protocol::IdentityKeyPair::new(*w.a.identity_key(), *w.a.private_key());
    x.b = libsignal_protocol::IdentityKeyPair::new(*w.b.identity_key(), *w.b.private_key());
    x.hash = [0xcd; 32];
    assert_eq!(ok(&x), Err(Refused::BadSignature));
    x.hash = w.hash;
    x.week += 1;
    assert_eq!(ok(&x), Err(Refused::BadSignature));
    x.week = w.week;
    x.secret = [0xde; 32];
    assert_eq!(ok(&x), Err(Refused::BadSignature));
    x.secret = w.secret;
    x.bb[5] ^= 1;
    assert_eq!(ok(&x), Err(Refused::BadSignature));
}

#[test]
fn damaged_wrong_signer_and_v1_style_records_are_refused() {
    let w = world();
    let s = bytes(&w);
    let rec = sign(&w.a, &s);
    // Every single-bit flip of the signature is refused.
    for bit in 0..(64 * 8) {
        let mut r = rec;
        r[37 + bit / 8] ^= 1 << (bit % 8);
        assert!(verify(&r, &ser(&w.a), &s).is_err(), "bit {bit}");
    }
    // A record from the other phone does not pass as the expected peer's.
    let from_b = sign(&w.b, &s);
    assert_eq!(verify(&from_b, &ser(&w.a), &s), Err(Refused::WrongSigner));
    // Length and tag.
    assert_eq!(verify(&rec[..100], &ser(&w.a), &s), Err(Refused::Length));
    assert_eq!(verify(&rec[4..], &ser(&w.a), &s), Err(Refused::Length)); // the 97-byte reading
    let mut r = rec;
    r[0] = b'X';
    assert_eq!(verify(&r, &ser(&w.a), &s), Err(Refused::Tag));
    // A signature made under the v1 context ("Yap pairing confirmation v1" NUL, two bundles) does not
    // verify as a v2 confirmation, because the signed bytes differ.
    let mut v1 = b"Yap pairing confirmation v1\0".to_vec();
    v1.extend_from_slice(&(w.ba.len() as u32).to_be_bytes());
    v1.extend_from_slice(&w.ba);
    v1.extend_from_slice(&(w.bb.len() as u32).to_be_bytes());
    v1.extend_from_slice(&w.bb);
    let v1_rec = sign(&w.a, &v1);
    assert_eq!(verify(&v1_rec, &ser(&w.a), &s), Err(Refused::BadSignature));
    // Identity bytes that are not a key: refused as a bad identity, not a panic.
    let mut junk = rec;
    junk[4] = 0x09;
    let peer: [u8; 33] = junk[4..37].try_into().unwrap();
    assert_eq!(verify(&junk, &peer, &s), Err(Refused::BadIdentity));
}
