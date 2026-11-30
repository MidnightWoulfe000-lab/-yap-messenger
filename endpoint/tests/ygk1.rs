//! `YGK1` bundle record (group encryption section 3.2): 1,784 bytes, purpose rule, signatures.
use libsignal_protocol::IdentityKeyPair;
use rand::{TryRngCore, rngs::OsRng};
use yap_endpoint::ygk1::{LEN, Refused, Route, Ygk1};

fn pair() -> IdentityKeyPair {
    IdentityKeyPair::generate(&mut OsRng.unwrap_err())
}

#[test]
fn a_new_bundle_is_1784_bytes_and_decodes_back() {
    let id = pair();
    let (bundle, signed, kyber) = Ygk1::create(&id, 1, 7, 99, 1_000).unwrap();
    let bytes = bundle.encode();
    assert_eq!(bytes.len(), LEN);
    assert_eq!(&bytes[..4], b"YGK1");
    assert_eq!(Ygk1::decode(&bytes).unwrap(), bundle);
    use libsignal_protocol::GenericSignedPreKey;
    assert!(!signed.serialize().unwrap().is_empty());
    assert!(!kyber.serialize().unwrap().is_empty());
}

#[test]
fn each_route_accepts_exactly_one_purpose() {
    let id = pair();
    let one = Ygk1::create(&id, 1, 1, 1, 0).unwrap().0.encode();
    let two = Ygk1::create(&id, 2, 2, 1, 0).unwrap().0.encode();
    for route in [Route::JoinRequest, Route::AcceptOffer, Route::GenesisAuthor] {
        assert!(Ygk1::decode_on(&one, route).is_ok());
        assert_eq!(Ygk1::decode_on(&two, route), Err(Refused::WrongPurpose));
    }
    for route in [Route::ReplaceBundle, Route::FriendMessage, Route::Ygc1] {
        assert!(Ygk1::decode_on(&two, route).is_ok());
        assert_eq!(Ygk1::decode_on(&one, route), Err(Refused::WrongPurpose));
    }
}

#[test]
fn damage_and_wrong_signers_are_refused() {
    let id = pair();
    let good = Ygk1::create(&id, 1, 3, 5, 0).unwrap().0.encode();
    assert_eq!(Ygk1::decode(&good[..LEN - 1]), Err(Refused::Length));
    let mut bad = good.clone();
    bad[0] = b'X';
    assert_eq!(Ygk1::decode(&bad), Err(Refused::Tag));
    let mut bad = good.clone();
    bad[4] = 3;
    assert_eq!(Ygk1::decode(&bad), Err(Refused::Purpose));
    let mut bad = good.clone();
    bad[5..9].copy_from_slice(&[0; 4]);
    assert_eq!(Ygk1::decode(&bad), Err(Refused::ZeroId));
    let mut bad = good.clone();
    bad[LEN - 1] ^= 1; // the Kyber signature
    assert_eq!(Ygk1::decode(&bad), Err(Refused::KyberSignature));
    let mut bad = good.clone();
    bad[13 + 33 + 4 + 33 + 3] ^= 1; // the signed pre-key signature
    assert_eq!(Ygk1::decode(&bad), Err(Refused::SignedPreKeySignature));
    let other = pair().identity_key().serialize();
    assert_eq!(
        Ygk1::decode_for(&good, other.as_ref().try_into().unwrap()),
        Err(Refused::Identity)
    );
}

#[test]
fn zero_ids_and_other_purposes_are_not_made() {
    let id = pair();
    assert!(Ygk1::create(&id, 1, 0, 1, 0).is_err());
    assert!(Ygk1::create(&id, 1, 1, 0, 0).is_err());
    assert!(Ygk1::create(&id, 3, 1, 1, 0).is_err());
}
