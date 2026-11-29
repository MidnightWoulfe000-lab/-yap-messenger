//! Gate 4: the `Yap pairing confirm v2` bytes signed and verified with a real libsignal
//! identity key (the same calls as `endpoint/src/pairing.rs`: `calculate_signature` and
//! `verify_signature` on the identity key). The `YPC1` record is `YPC1` + 33-byte identity
//! + 64-byte signature = 101 bytes. Test code only; not linked into the app; not reviewed.

use libsignal_protocol::{IdentityKey, IdentityKeyPair};
use rand::{TryRngCore, rngs::OsRng};
use yap_noise_pairing::pair::confirm_v2_bytes;

pub fn generate() -> IdentityKeyPair {
    IdentityKeyPair::generate(&mut OsRng.unwrap_err())
}

pub fn sign(pair: &IdentityKeyPair, signed_bytes: &[u8]) -> [u8; 101] {
    let sig = pair
        .private_key()
        .calculate_signature(signed_bytes, &mut OsRng.unwrap_err())
        .expect("signing does not fail");
    let mut out = [0u8; 101];
    out[..4].copy_from_slice(b"YPC1");
    out[4..37].copy_from_slice(&pair.identity_key().serialize());
    out[37..].copy_from_slice(&sig);
    out
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Length,
    Tag,
    /// The record is not from the peer this phone paired with.
    WrongSigner,
    BadIdentity,
    BadSignature,
}

pub fn verify(record: &[u8], expected_peer: &[u8; 33], signed_bytes: &[u8]) -> Result<(), Refused> {
    if record.len() != 101 {
        return Err(Refused::Length);
    }
    if &record[..4] != b"YPC1" {
        return Err(Refused::Tag);
    }
    if &record[4..37] != expected_peer {
        return Err(Refused::WrongSigner);
    }
    let id = IdentityKey::decode(&record[4..37]).map_err(|_| Refused::BadIdentity)?;
    if id.public_key().verify_signature(signed_bytes, &record[37..]) {
        Ok(())
    } else {
        Err(Refused::BadSignature)
    }
}

pub fn signed_bytes_for(
    a: (&IdentityKey, &[u8]),
    b: (&IdentityKey, &[u8]),
    hash: &[u8; 32],
    week: u64,
    secret: &[u8; 32],
) -> Vec<u8> {
    let (ka, kb): ([u8; 33], [u8; 33]) =
        (a.0.serialize().as_ref().try_into().unwrap(), b.0.serialize().as_ref().try_into().unwrap());
    confirm_v2_bytes((&ka, a.1), (&kb, b.1), hash, week, secret)
}
