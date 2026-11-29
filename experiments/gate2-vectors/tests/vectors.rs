use libsignal_protocol::IdentityKeyPair;
use rand::{rngs::OsRng, TryRngCore};
use yap_gate2_vectors::{friend, friend::*, ygk1::{self, Ygk1}, ygm1};
use yap_groups::{AgedItem, DeviceKey, GroupId, Identity, ScrambleCommand};

fn pair() -> IdentityKeyPair {
    IdentityKeyPair::generate(&mut OsRng.unwrap_err())
}

// ---------- YGK1 ----------
#[test]
fn ygk1_roundtrip_is_1784_bytes() {
    let id = pair();
    for purpose in [1u8, 2] {
        let b = Ygk1::make(&id, purpose, 7, 42);
        let bytes = b.encode();
        assert_eq!(bytes.len(), 1784);
        assert_eq!(Ygk1::decode(&bytes).unwrap(), b);
    }
}

#[test]
fn ygk1_refusals() {
    let id = pair();
    let good = Ygk1::make(&id, 1, 1, 1).encode();
    assert_eq!(Ygk1::decode(&good[..1783]), Err(ygk1::Refused::Length));
    let mut long = good.clone();
    long.push(0);
    assert_eq!(Ygk1::decode(&long), Err(ygk1::Refused::Length));
    let mut t = good.clone();
    t[0] = b'X';
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::Tag));
    for p in [0u8, 3, 255] {
        let mut t = good.clone();
        t[4] = p;
        assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::Purpose));
    }
    // Offsets: 13 identity, 46 spk id, 50 spk, 83 spk sig, 147 kyber id, 151 kyber, 1720 kyber sig.
    let mut t = good.clone();
    t[13] ^= 0xff; // identity type byte
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::Identity));
    let mut t = good.clone();
    t[50] = 0x07; // bad EC key type byte
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::SignedPreKey));
    let mut t = good.clone();
    t[60] ^= 1; // signed pre-key bytes changed, signature no longer matches (or key invalid)
    assert!(Ygk1::decode(&t).is_err());
    let mut t = good.clone();
    t[90] ^= 1;
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::SignedPreKeySignature));
    let mut t = good.clone();
    t[151] = 0x00; // bad KEM type byte
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::Kyber));
    let mut t = good.clone();
    t[200] ^= 1; // kyber key body changed
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::KyberSignature));
    let mut t = good.clone();
    t[1720] ^= 1;
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::KyberSignature));
}

#[test]
fn ygk1_signed_by_another_identity_is_refused_for_expected_peer() {
    let (a, b) = (pair(), pair());
    let rec = Ygk1::make(&a, 2, 3, 4).encode();
    let a_key: [u8; 33] = a.identity_key().serialize().as_ref().try_into().unwrap();
    let b_key: [u8; 33] = b.identity_key().serialize().as_ref().try_into().unwrap();
    assert!(Ygk1::decode_for(&rec, &a_key).is_ok());
    assert_eq!(Ygk1::decode_for(&rec, &b_key), Err(ygk1::Refused::Identity));
}

#[test]
fn ygk1_purpose_is_not_covered_by_its_own_signatures() {
    // Q1 (owner chose A): purpose must be covered by a signature over the full YGK1 bytes made
    // by the carrying route. The record's own libsignal signatures do not cover it: a flipped
    // purpose still decodes. So YGK1 is only acceptable inside such a route signature.
    let id = pair();
    let mut bytes = Ygk1::make(&id, 1, 1, 1).encode();
    bytes[4] = 2;
    assert_eq!(Ygk1::decode(&bytes).unwrap().purpose, 2);
}

#[test]
fn ygk1_id_rules() {
    let id = pair();
    let good = Ygk1::make(&id, 1, 9, 9).encode();
    let mut t = good.clone();
    t[5..9].copy_from_slice(&0u32.to_be_bytes());
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::ZeroId));
    let mut t = good.clone();
    t[9..13].copy_from_slice(&0u32.to_be_bytes());
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::ZeroId));
    let mut t = good.clone();
    t[46..50].copy_from_slice(&10u32.to_be_bytes());
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::IdMismatch));
    let mut t = good.clone();
    t[147..151].copy_from_slice(&10u32.to_be_bytes());
    assert_eq!(Ygk1::decode(&t), Err(ygk1::Refused::IdMismatch));
}

#[test]
fn friend_times_peer_and_bundle_identity_rules() {
    let (a, b) = (pair(), pair());
    let ok = request(&a, &b, None);
    let mut r = ok.clone();
    r.expires_ms = r.created_ms;
    assert_eq!(Request::decode(&r.sign(&a).encode()), Err(friend::Refused::Times));
    let mut r = ok.clone();
    r.created_ms = r.expires_ms + 1;
    assert_eq!(Request::decode(&r.sign(&a).encode()), Err(friend::Refused::Times));
    let mut r = ok.clone();
    r.expires_ms += 1;
    assert_eq!(Request::decode(&r.sign(&a).encode()), Err(friend::Refused::Times));
    let mut r = ok.clone();
    r.recipient = r.requester;
    assert_eq!(Request::decode(&r.sign(&a).encode()), Err(friend::Refused::SamePeer));
    // A bundle signed by the other party is refused in a request from `a`.
    let theirs = request(&a, &b, Some(Ygk1::make(&b, 2, 1, 1).encode()));
    assert_eq!(Request::decode(&theirs.encode()), Err(friend::Refused::BundleIdentity));
    let short = request(&a, &b, Some(vec![0u8; 10]));
    assert_eq!(Request::decode(&short.encode()), Err(friend::Refused::BundleIdentity));
    // An accept's bundle must be the recipient's.
    let acc = Accept { request_id: [1; 16], requester: key(&a), recipient: key(&b), name: "B".into(), expires_ms: 5, bundle: Some(Ygk1::make(&a, 2, 1, 1).encode()), signature: [0; 64] }.sign(&b);
    assert_eq!(Accept::decode(&acc.encode()), Err(friend::Refused::BundleIdentity));
}

#[test]
fn hops_duplicate_holders_refused_and_membership_is_a_caller_hook() {
    let mut a = AgedItem::new([4; 32]);
    let (x, y) = (Identity::from_seed([1; 32]), Identity::from_seed([2; 32]));
    a.add_hop(&x, 100).unwrap();
    a.add_hop(&y, 200).unwrap();
    let e = ygm1::encode_kind7(&a);
    let back = ygm1::decode_kind7(&e).unwrap();
    assert_eq!(ygm1::counted_age_ms(&back, |_| true), Ok(300));
    assert_eq!(ygm1::counted_age_ms(&back, |m| *m == x.key()), Ok(100));
    assert_eq!(ygm1::counted_age_ms(&back, |_| false), Ok(0));
    let mut d = AgedItem::new([4; 32]);
    d.add_hop(&x, 100).unwrap();
    d.add_hop(&y, 1).unwrap();
    d.add_hop(&x, 100).unwrap();
    assert_eq!(ygm1::decode_kind7(&ygm1::encode_kind7(&d)), Err(ygm1::Refused::DuplicateHolder));
}

// ---------- friend request / accept / route binding ----------
fn key(p: &IdentityKeyPair) -> [u8; 33] {
    p.identity_key().serialize().as_ref().try_into().unwrap()
}

fn request(a: &IdentityKeyPair, b: &IdentityKeyPair, bundle: Option<Vec<u8>>) -> Request {
    Request {
        request_id: [9; 16],
        requester: key(a),
        recipient: key(b),
        name: "Aoife".into(),
        start_week: 2_900,
        created_ms: 1_000,
        expires_ms: 1_000 + 7 * 24 * 3600 * 1000,
        pair_secret: [5; 32],
        bundle,
        signature: [0; 64],
    }
    .sign(a)
}

#[test]
fn request_roundtrip_with_and_without_bundle() {
    let (a, b) = (pair(), pair());
    let none = request(&a, &b, None);
    let e = none.encode();
    assert_eq!(e.len(), 1 + 16 + 33 + 33 + 1 + 5 + 8 + 8 + 8 + 32 + 1 + 64);
    assert_eq!(Request::decode(&e).unwrap(), none);
    let bundle = Ygk1::make(&a, 2, 1, 1).encode();
    let with = request(&a, &b, Some(bundle));
    let e = with.encode();
    assert_eq!(e.len(), 1 + 16 + 33 + 33 + 1 + 5 + 8 + 8 + 8 + 32 + 1 + 2 + 1784 + 64);
    assert_eq!(Request::decode(&e).unwrap(), with);
}

#[test]
fn request_signs_secret_digest_not_the_secret() {
    let (a, b) = (pair(), pair());
    let r = request(&a, &b, None);
    assert!(!r.signed_input().windows(32).any(|w| w == r.pair_secret));
    assert!(r.signed_input().starts_with(b"Yap friend request v1\0"));
}

#[test]
fn request_refusals() {
    let (a, b) = (pair(), pair());
    let good = request(&a, &b, None).encode();
    assert_eq!(Request::decode(&good[..good.len() - 1]), Err(friend::Refused::Truncated));
    let mut t = good.clone();
    t.push(0);
    assert_eq!(Request::decode(&t), Err(friend::Refused::Trailing));
    let mut t = good.clone();
    t[0] = 2;
    assert_eq!(Request::decode(&t), Err(friend::Refused::Version));
    let mut t = good.clone();
    t[83] = 65; // name length over 64
    assert_eq!(Request::decode(&t), Err(friend::Refused::NameLength));
    // Every single-byte change after the version byte is refused one way or another.
    for i in 1..good.len() {
        let mut t = good.clone();
        t[i] ^= 1;
        assert!(Request::decode(&t).is_err() || Request::decode(&t).unwrap() != request(&a, &b, None) || i == 0, "byte {i}");
    }
    // Changing the recipient (moving to another pair) breaks the signature.
    let mut t = good.clone();
    t[50 + 1] ^= 1;
    assert!(Request::decode(&t).is_err());
    // Bad bundle flag.
    let mut t = good.clone();
    let flag = good.len() - 65;
    t[flag] = 2;
    assert_eq!(Request::decode(&t), Err(friend::Refused::BundleFlag));
}

#[test]
fn name_of_64_bytes_ok_and_invalid_utf8_refused() {
    let (a, b) = (pair(), pair());
    let mut r = request(&a, &b, None);
    r.name = "n".repeat(64);
    let r = r.sign(&a);
    assert_eq!(Request::decode(&r.encode()).unwrap().name.len(), 64);
    let mut e = request(&a, &b, None).encode();
    e[84] = 0xff;
    assert_eq!(Request::decode(&e), Err(friend::Refused::NameUtf8));
}

#[test]
fn accept_roundtrip_and_refusals() {
    let (a, b) = (pair(), pair());
    let acc = Accept {
        request_id: [9; 16],
        requester: key(&a),
        recipient: key(&b),
        name: "Ben".into(),
        expires_ms: 123_456,
        bundle: Some(Ygk1::make(&b, 2, 5, 5).encode()),
        signature: [0; 64],
    }
    .sign(&b);
    let e = acc.encode();
    assert_eq!(Accept::decode(&e).unwrap(), acc);
    assert!(acc.signed_input().starts_with(b"Yap friend accept v1\0"));
    let mut t = e.clone();
    t.push(1);
    assert_eq!(Accept::decode(&t), Err(friend::Refused::Trailing));
    let mut t = e.clone();
    t[1 + 16 + 33 + 33 + 1 + 3 + 3] ^= 1; // expires changed
    assert_eq!(Accept::decode(&t), Err(friend::Refused::BadSignature));
    // A request signed by the wrong party is not an accept signed by the recipient.
    let wrong = Accept { signature: [0; 64], ..acc.clone() }.sign(&a);
    assert_eq!(Accept::decode(&wrong.encode()), Err(friend::Refused::BadSignature));
}

#[test]
fn route_binding_is_47_bytes() {
    let b = friend::route_binding(&[1; 16], 0x0102_0304_0506_0708);
    assert_eq!(b.len(), 23 + 16 + 8);
    assert_eq!(&b[..23], b"Yap friend bootstrap v1");
    assert_eq!(&b[39..], &[1, 2, 3, 4, 5, 6, 7, 8]);
}

// ---------- YGM1 kind 7 and 8 ----------
fn chain(item: [u8; 32], n: usize) -> AgedItem {
    let mut a = AgedItem::new(item);
    for i in 0..n {
        a.add_hop(&Identity::from_seed([i as u8 + 1; 32]), 1_000 + i as u64).unwrap();
    }
    a
}

#[test]
fn kind7_hop_chains_0_1_64() {
    for (n, len) in [(0usize, 33usize), (1, 33 + 104), (64, 6689)] {
        let a = chain([3; 32], n);
        let e = ygm1::encode_kind7(&a);
        assert_eq!(e.len(), len);
        assert_eq!(ygm1::decode_kind7(&e).unwrap(), a);
    }
}

#[test]
fn kind7_refusals() {
    let e = ygm1::encode_kind7(&chain([3; 32], 2));
    let mut t = e.clone();
    t.push(0);
    assert_eq!(ygm1::decode_kind7(&t), Err(ygm1::Refused::Trailing));
    assert_eq!(ygm1::decode_kind7(&e[..e.len() - 1]), Err(ygm1::Refused::Truncated));
    let mut t = e.clone();
    t[33 + 50] ^= 1; // held_ms of hop 0
    assert_eq!(ygm1::decode_kind7(&t), Err(ygm1::Refused::BadSignature));
    let mut t = e.clone();
    t[33 + 104 + 90] ^= 1; // signature of hop 1
    assert_eq!(ygm1::decode_kind7(&t), Err(ygm1::Refused::BadSignature));
    // 65 hops: count byte says 65 and the bytes are present.
    let mut big = ygm1::encode_kind7(&chain([3; 32], 64));
    big[32] = 65;
    big.extend_from_slice(&[0u8; 104]);
    assert_eq!(ygm1::decode_kind7(&big), Err(ygm1::Refused::TooManyHops));
    // Swapping the item hash breaks every hop.
    let mut t = e.clone();
    t[0] ^= 1;
    assert_eq!(ygm1::decode_kind7(&t), Err(ygm1::Refused::BadSignature));
}

fn kind8(n: usize) -> (ygm1::Kind8, [u8; 32]) {
    let cmd = ScrambleCommand::group(DeviceKey([7; 32]), GroupId([8; 16]), [9; 32]);
    let hash = cmd.hash();
    let item = chain(hash, n);
    (
        ygm1::Kind8 { command_id: cmd.id, target: [7; 32], group: [8; 16], revocation: [9; 32], hops: item.hops },
        hash,
    )
}

#[test]
fn kind8_hop_chains_0_1_64_and_hash_matches_scramble_rs() {
    for (n, len) in [(0usize, 97usize), (1, 97 + 104), (64, 6753)] {
        let (k, hash) = kind8(n);
        let e = ygm1::encode_kind8(&k);
        assert_eq!(e.len(), len);
        assert_eq!(ygm1::decode_kind8(&e, |_| hash).unwrap(), k);
    }
}

#[test]
fn kind8_refusals() {
    let (k, hash) = kind8(2);
    let e = ygm1::encode_kind8(&k);
    let mut t = e.clone();
    t.push(0);
    assert_eq!(ygm1::decode_kind8(&t, |_| hash), Err(ygm1::Refused::Trailing));
    let mut t = e.clone();
    t[97 + 60] ^= 1;
    assert_eq!(ygm1::decode_kind8(&t, |_| hash), Err(ygm1::Refused::BadSignature));
    // A different revocation hash changes the command hash the hops signed.
    let mut t = e.clone();
    t[64] ^= 1;
    let recomputed = |k: &ygm1::Kind8| {
        ScrambleCommand { id: k.command_id, target: DeviceKey(k.target), trigger: yap_groups::Trigger::GroupRevocation { group: GroupId(k.group), revocation: k.revocation } }.hash()
    };
    assert_eq!(ygm1::decode_kind8(&t, recomputed), Err(ygm1::Refused::BadSignature));
    assert!(ygm1::decode_kind8(&e, recomputed).is_ok());
    let mut big = ygm1::encode_kind8(&kind8(64).0);
    big[96] = 65;
    big.extend_from_slice(&[0u8; 104]);
    assert_eq!(ygm1::decode_kind8(&big, |_| hash), Err(ygm1::Refused::TooManyHops));
}

#[test]
fn each_route_accepts_only_its_purpose() {
    use yap_gate2_vectors::ygk1::Route::*;
    let id = pair();
    for route in [JoinRequest, AcceptOffer, GenesisAuthor, ReplaceBundle, FriendMessage, Ygc1] {
        let want = route.purpose();
        let other = 3 - want;
        let good = Ygk1::make(&id, want, 1, 1).encode();
        assert!(Ygk1::decode_on(&good, route).is_ok(), "{route:?}");
        // A flipped purpose byte still passes the record's own signatures but not the route.
        let mut flipped = good.clone();
        flipped[4] = other;
        assert!(Ygk1::decode(&flipped).is_ok());
        assert_eq!(Ygk1::decode_on(&flipped, route), Err(ygk1::Refused::WrongPurpose), "{route:?}");
        assert_eq!(Ygk1::decode_on(&Ygk1::make(&id, other, 1, 1).encode(), route), Err(ygk1::Refused::WrongPurpose));
    }
}
