//! The new phone notice `YNP1` (spec section 9.2), kinds 1 to 3, and the outer-layer content
//! type `0x04` they travel in.
//!
//! * Kind 1, notice (new phone to friend): exactly 1,934 bytes, signed by the restored identity.
//! * Kind 2, reply (friend to new phone): exactly 133 bytes, signed by the friend.
//! * Kind 3, superseded (friend to the old phone): exactly 1,939 bytes, `YNP1`, `03`, then the
//!   1,934 notice bytes.
//!
//! A notice carries a `YGK1` bundle of **purpose 3**. `crate::ygk1` keeps accepting only
//! purposes 1 and 2 on every other route (its decoder refuses 3); this module makes and reads the
//! purpose-3 form by setting the purpose byte, which sits outside the bundle's signatures.
//!
//! Content type `0x04` is not known to `yap_core::outer`, which refuses it; this module seals and
//! opens it with the same key derivation and the same wrapper layout (`YGO1`, nonce, ciphertext),
//! so `yap_core` needs no change. The envelope's own checks (label, binding) are the engine's.
use crate::ygk1::{self, Ygk1};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use libsignal_protocol::{IdentityKey, IdentityKeyPair, KyberPreKeyRecord, SignedPreKeyRecord};
use rand::{TryRngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use yap_core::outer;

pub const TAG: &[u8; 4] = b"YNP1";
pub const KIND_NOTICE: u8 = 1;
pub const KIND_REPLY: u8 = 2;
pub const KIND_SUPERSEDED: u8 = 3;
pub const NOTICE_LEN: usize = 1934;
pub const REPLY_LEN: usize = 133;
pub const SUPERSEDED_LEN: usize = 1939;
/// The outer-layer content type for a new phone notice.
pub const CT_NEW_PHONE: u8 = 0x04;
/// The bundle purpose of a returning phone.
pub const PURPOSE_RETURNING: u8 = 3;
/// A notice's `created` may be this long before the working time (30 days).
pub const WINDOW_MS: u64 = 30 * 86_400_000;
/// And this far after it (2 days).
pub const AHEAD_MS: u64 = 172_800_000;

const SIGN_NOTICE: &[u8] = b"Yap new phone notice v1\0";
const SIGN_REPLY: &[u8] = b"Yap new phone reply v1\0";
const DIGEST: &[u8] = b"Yap new phone notice digest v1\0";

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Length,
    Tag,
    Kind,
    /// The bundle is not a valid `YGK1`, or not of purpose 3.
    Bundle,
    /// An identity key that does not parse, or a hint or token of all zeros.
    Field,
    Signature,
}

/// Kind 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub epoch: u64,
    pub created: u64,
    /// The friend this notice is for (33 bytes): a notice cannot be forwarded to another friend.
    pub recipient: [u8; 33],
    /// The fresh hint the friend must put in messages to this phone.
    pub hint: [u8; 16],
    /// A `YGK1` of purpose 3, 1,784 bytes.
    pub bundle: Vec<u8>,
    /// The phone's new public destination token.
    pub token: [u8; 16],
    pub signature: [u8; 64],
}

impl Notice {
    fn unsigned(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(NOTICE_LEN);
        o.extend_from_slice(TAG);
        o.push(KIND_NOTICE);
        o.extend_from_slice(&self.epoch.to_be_bytes());
        o.extend_from_slice(&self.created.to_be_bytes());
        o.extend_from_slice(&self.recipient);
        o.extend_from_slice(&self.hint);
        o.extend_from_slice(&self.bundle);
        o.extend_from_slice(&self.token);
        o
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut o = self.unsigned();
        o.extend_from_slice(&self.signature);
        o
    }

    /// The exact bytes the signature covers: the domain separator, then every byte above it.
    pub fn signing_bytes(&self) -> Vec<u8> {
        [SIGN_NOTICE, &self.unsigned()].concat()
    }

    /// Reads the structure (length, tag, kind). It does not check the signature or the bundle:
    /// those are the later steps of section 9.3.
    pub fn decode(b: &[u8]) -> Result<Self, Refused> {
        if b.len() != NOTICE_LEN {
            return Err(Refused::Length);
        }
        if &b[..4] != TAG {
            return Err(Refused::Tag);
        }
        if b[4] != KIND_NOTICE {
            return Err(Refused::Kind);
        }
        let epoch = u64::from_be_bytes(b[5..13].try_into().expect("8"));
        let created = u64::from_be_bytes(b[13..21].try_into().expect("8"));
        let recipient: [u8; 33] = b[21..54].try_into().expect("33");
        let hint: [u8; 16] = b[54..70].try_into().expect("16");
        let bundle = b[70..70 + ygk1::LEN].to_vec();
        let token: [u8; 16] = b[70 + ygk1::LEN..86 + ygk1::LEN].try_into().expect("16");
        let signature: [u8; 64] = b[86 + ygk1::LEN..].try_into().expect("64");
        Ok(Self {
            epoch,
            created,
            recipient,
            hint,
            bundle,
            token,
            signature,
        })
    }

    /// Signs with the restored identity.
    pub fn sign(
        id: &IdentityKeyPair,
        epoch: u64,
        created: u64,
        recipient: [u8; 33],
        hint: [u8; 16],
        bundle: Vec<u8>,
        token: [u8; 16],
    ) -> Self {
        let mut n = Self {
            epoch,
            created,
            recipient,
            hint,
            bundle,
            token,
            signature: [0; 64],
        };
        let sig = id
            .private_key()
            .calculate_signature(&n.signing_bytes(), &mut OsRng.unwrap_err())
            .expect("signing does not fail");
        n.signature = sig.as_ref().try_into().expect("64");
        n
    }

    /// Does the signature verify under `signer`?
    pub fn verify(&self, signer: &[u8; 33]) -> Result<(), Refused> {
        let key = IdentityKey::decode(signer).map_err(|_| Refused::Field)?;
        if key
            .public_key()
            .verify_signature(&self.signing_bytes(), &self.signature)
        {
            Ok(())
        } else {
            Err(Refused::Signature)
        }
    }

    /// Step 6 of section 9.3: the bundle verifies (two signatures, the Kyber length, the purpose),
    /// its identity is `signer`, and the hint and token are not all zeros.
    pub fn checked_bundle(&self, signer: &[u8; 33]) -> Result<Ygk1, Refused> {
        if self.hint == [0; 16] || self.token == [0; 16] {
            return Err(Refused::Field);
        }
        let b = decode_bundle(&self.bundle).map_err(|_| Refused::Bundle)?;
        if &b.identity != signer {
            return Err(Refused::Bundle);
        }
        Ok(b)
    }

    /// `SHA-256("Yap new phone notice digest v1" || 0x00 || the 1,934 notice bytes)`.
    pub fn digest(&self) -> [u8; 32] {
        digest_of(&self.encode())
    }
}

pub fn digest_of(notice_bytes: &[u8]) -> [u8; 32] {
    Sha256::digest([DIGEST, notice_bytes].concat()).into()
}

/// A purpose-3 bundle: a `YGK1` made as purpose 1 and marked as purpose 3. The purpose byte is
/// outside both signatures, as for every `YGK1`; the route's check is the protection.
pub fn create_bundle(
    id: &IdentityKeyPair,
    bundle_id: u32,
    registration_id: u32,
    now_ms: u64,
) -> Result<(Ygk1, SignedPreKeyRecord, KyberPreKeyRecord), ygk1::Refused> {
    let (mut bundle, signed, kyber) = Ygk1::create(id, 1, bundle_id, registration_id, now_ms)?;
    bundle.purpose = PURPOSE_RETURNING;
    Ok((bundle, signed, kyber))
}

/// Decodes a bundle that must be purpose 3 (and only purpose 3).
pub fn decode_bundle(b: &[u8]) -> Result<Ygk1, ygk1::Refused> {
    if b.len() != ygk1::LEN {
        return Err(ygk1::Refused::Length);
    }
    if b[4] != PURPOSE_RETURNING {
        return Err(ygk1::Refused::WrongPurpose);
    }
    let mut as_one = b.to_vec();
    as_one[4] = 1;
    let mut bundle = Ygk1::decode(&as_one)?;
    bundle.purpose = PURPOSE_RETURNING;
    Ok(bundle)
}

/// Kind 2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub epoch: u64,
    pub digest: [u8; 32],
    /// The friend's fresh hint for the new phone to use.
    pub hint: [u8; 16],
    pub created: u64,
    pub signature: [u8; 64],
}

impl Reply {
    fn unsigned(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(REPLY_LEN);
        o.extend_from_slice(TAG);
        o.push(KIND_REPLY);
        o.extend_from_slice(&self.epoch.to_be_bytes());
        o.extend_from_slice(&self.digest);
        o.extend_from_slice(&self.hint);
        o.extend_from_slice(&self.created.to_be_bytes());
        o
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut o = self.unsigned();
        o.extend_from_slice(&self.signature);
        o
    }

    pub fn signing_bytes(&self) -> Vec<u8> {
        [SIGN_REPLY, &self.unsigned()].concat()
    }

    pub fn decode(b: &[u8]) -> Result<Self, Refused> {
        if b.len() != REPLY_LEN {
            return Err(Refused::Length);
        }
        if &b[..4] != TAG {
            return Err(Refused::Tag);
        }
        if b[4] != KIND_REPLY {
            return Err(Refused::Kind);
        }
        Ok(Self {
            epoch: u64::from_be_bytes(b[5..13].try_into().expect("8")),
            digest: b[13..45].try_into().expect("32"),
            hint: b[45..61].try_into().expect("16"),
            created: u64::from_be_bytes(b[61..69].try_into().expect("8")),
            signature: b[69..].try_into().expect("64"),
        })
    }

    pub fn sign(
        id: &IdentityKeyPair,
        epoch: u64,
        digest: [u8; 32],
        hint: [u8; 16],
        created: u64,
    ) -> Self {
        let mut r = Self {
            epoch,
            digest,
            hint,
            created,
            signature: [0; 64],
        };
        let sig = id
            .private_key()
            .calculate_signature(&r.signing_bytes(), &mut OsRng.unwrap_err())
            .expect("signing does not fail");
        r.signature = sig.as_ref().try_into().expect("64");
        r
    }

    pub fn verify(&self, signer: &[u8; 33]) -> Result<(), Refused> {
        let key = IdentityKey::decode(signer).map_err(|_| Refused::Field)?;
        if key
            .public_key()
            .verify_signature(&self.signing_bytes(), &self.signature)
        {
            Ok(())
        } else {
            Err(Refused::Signature)
        }
    }
}

/// Kind 3: `YNP1`, `03`, then the 1,934 notice bytes.
pub fn superseded(notice_bytes: &[u8]) -> Result<Vec<u8>, Refused> {
    if notice_bytes.len() != NOTICE_LEN {
        return Err(Refused::Length);
    }
    let mut o = Vec::with_capacity(SUPERSEDED_LEN);
    o.extend_from_slice(TAG);
    o.push(KIND_SUPERSEDED);
    o.extend_from_slice(notice_bytes);
    Ok(o)
}

/// Reads a kind 3 and returns the embedded notice bytes.
pub fn unwrap_superseded(b: &[u8]) -> Result<&[u8], Refused> {
    if b.len() != SUPERSEDED_LEN {
        return Err(Refused::Length);
    }
    if &b[..4] != TAG {
        return Err(Refused::Tag);
    }
    if b[4] != KIND_SUPERSEDED {
        return Err(Refused::Kind);
    }
    Ok(&b[5..])
}

/// Which kind a `YNP1` plaintext is, by its first five bytes (no other check).
pub fn kind_of(b: &[u8]) -> Option<u8> {
    (b.len() >= 5 && &b[..4] == TAG).then(|| b[4])
}

/// Seals a notice message in the outer layer under content type `0x04`.
pub fn seal_outer(key: &[u8; 32], ad: &[u8], body: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; outer::NONCE_BYTES];
    OsRng
        .try_fill_bytes(&mut nonce)
        .expect("the operating system provides randomness");
    outer::seal(key, &nonce, ad, CT_NEW_PHONE, body)
}

/// Opens an outer-layer wrapper and returns the body only if it authenticates under `key` and
/// carries content type `0x04`. A message of any other content type gives `None` here (the caller
/// opens those through `yap_core::outer`).
pub fn open_outer(key: &[u8; 32], ad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < outer::OVERHEAD + 1 || &sealed[..4] != outer::TAG {
        return None;
    }
    let plain = XChaCha20Poly1305::new(key.into())
        .decrypt(
            XNonce::from_slice(&sealed[4..28]),
            Payload {
                msg: &sealed[28..],
                aad: ad,
            },
        )
        .ok()?;
    let (&ct, body) = plain.split_first()?;
    (ct == CT_NEW_PHONE).then(|| body.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> IdentityKeyPair {
        IdentityKeyPair::generate(&mut OsRng.unwrap_err())
    }

    fn notice(me: &IdentityKeyPair, friend: &IdentityKeyPair) -> (Notice, Vec<u8>) {
        let (bundle, _, _) = create_bundle(me, 5, 77, 1_000).unwrap();
        let friend_key: [u8; 33] = friend
            .identity_key()
            .serialize()
            .as_ref()
            .try_into()
            .unwrap();
        let n = Notice::sign(
            me,
            1_800_000_000,
            1_800_000_000_123,
            friend_key,
            [3; 16],
            bundle.encode(),
            [4; 16],
        );
        let bytes = n.encode();
        (n, bytes)
    }

    #[test]
    fn the_three_messages_have_their_exact_sizes() {
        let (me, friend) = (id(), id());
        let (n, bytes) = notice(&me, &friend);
        assert_eq!(bytes.len(), 1934);
        assert_eq!(Notice::decode(&bytes).unwrap(), n);
        let me_key: [u8; 33] = me.identity_key().serialize().as_ref().try_into().unwrap();
        n.verify(&me_key).unwrap();
        assert!(n.checked_bundle(&me_key).is_ok());
        let reply = Reply::sign(&friend, n.epoch, n.digest(), [9; 16], n.created + 5);
        assert_eq!(reply.encode().len(), 133);
        assert_eq!(Reply::decode(&reply.encode()).unwrap(), reply);
        let friend_key: [u8; 33] = friend
            .identity_key()
            .serialize()
            .as_ref()
            .try_into()
            .unwrap();
        reply.verify(&friend_key).unwrap();
        assert!(reply.verify(&me_key).is_err());
        let three = superseded(&bytes).unwrap();
        assert_eq!(three.len(), 1939);
        assert_eq!(unwrap_superseded(&three).unwrap(), &bytes[..]);
        assert_eq!(kind_of(&three), Some(3));
    }

    #[test]
    fn the_signature_names_the_recipient_and_every_field() {
        let (me, friend) = (id(), id());
        let (_, bytes) = notice(&me, &friend);
        let me_key: [u8; 33] = me.identity_key().serialize().as_ref().try_into().unwrap();
        // Any one-byte change from the tag onward fails the structure or the signature.
        for i in [
            0usize, 4, 5, 12, 13, 20, 21, 53, 54, 69, 70, 1000, 1853, 1869, 1870, 1933,
        ] {
            let mut bad = bytes.clone();
            bad[i] ^= 1;
            let outcome = Notice::decode(&bad).and_then(|n| {
                n.verify(&me_key)?;
                n.checked_bundle(&me_key).map(|_| ())
            });
            assert!(outcome.is_err(), "byte {i} changed and nothing noticed");
        }
        // Wrong length either way.
        assert_eq!(Notice::decode(&bytes[..1933]), Err(Refused::Length));
        let mut long = bytes.clone();
        long.push(0);
        assert_eq!(Notice::decode(&long), Err(Refused::Length));
    }

    #[test]
    fn only_purpose_three_is_accepted_and_only_here() {
        let me = id();
        let (b3, _, _) = create_bundle(&me, 1, 1, 0).unwrap();
        let three = b3.encode();
        assert_eq!(three[4], 3);
        assert!(decode_bundle(&three).is_ok());
        // Every other route refuses purpose 3.
        for route in [
            ygk1::Route::JoinRequest,
            ygk1::Route::AcceptOffer,
            ygk1::Route::GenesisAuthor,
            ygk1::Route::ReplaceBundle,
            ygk1::Route::FriendMessage,
            ygk1::Route::Ygc1,
        ] {
            assert!(Ygk1::decode_on(&three, route).is_err());
        }
        // And this route refuses purposes 1 and 2.
        for p in [1u8, 2] {
            let (b, _, _) = Ygk1::create(&me, p, 1, 1, 0).unwrap();
            assert_eq!(decode_bundle(&b.encode()), Err(ygk1::Refused::WrongPurpose));
        }
        // A purpose-3 bundle with a damaged signature is refused.
        let mut bad = three.clone();
        bad[ygk1::LEN - 1] ^= 1;
        assert!(decode_bundle(&bad).is_err());
    }

    #[test]
    fn a_bundle_of_another_identity_or_zero_fields_is_refused() {
        let (me, other, friend) = (id(), id(), id());
        let (b, _, _) = create_bundle(&other, 1, 1, 0).unwrap();
        let friend_key: [u8; 33] = friend
            .identity_key()
            .serialize()
            .as_ref()
            .try_into()
            .unwrap();
        let me_key: [u8; 33] = me.identity_key().serialize().as_ref().try_into().unwrap();
        let n = Notice::sign(&me, 5, 5, friend_key, [1; 16], b.encode(), [2; 16]);
        assert_eq!(n.checked_bundle(&me_key).unwrap_err(), Refused::Bundle);
        let (b, _, _) = create_bundle(&me, 1, 1, 0).unwrap();
        let n = Notice::sign(&me, 5, 5, friend_key, [0; 16], b.encode(), [2; 16]);
        assert_eq!(n.checked_bundle(&me_key).unwrap_err(), Refused::Field);
    }

    #[test]
    fn the_outer_layer_carries_content_type_four_and_nothing_else_opens_it() {
        let key = [7u8; 32];
        let ad = [1u8; 70];
        let sealed = seal_outer(&key, &ad, b"hello notice");
        assert_eq!(open_outer(&key, &ad, &sealed).unwrap(), b"hello notice");
        assert!(open_outer(&[8u8; 32], &ad, &sealed).is_none());
        assert!(open_outer(&key, &[2u8; 70], &sealed).is_none());
        // yap_core refuses the type, so a notice can never be read as a message.
        assert_eq!(
            outer::open(&key, &ad, outer::KIND_CONTACT, false, &sealed),
            Err(outer::OpenError::ContentType(4))
        );
        // A normal message does not open as a notice.
        let mut nonce = [0u8; 24];
        OsRng.try_fill_bytes(&mut nonce).unwrap();
        let normal = outer::seal(&key, &nonce, &ad, outer::CT_MESSAGE, b"x");
        assert!(open_outer(&key, &ad, &normal).is_none());
    }
}
