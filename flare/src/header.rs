//! The flare header, signature and flare ID (specification 1.3). **Proposal, needs review.**
//!
//! The 86-byte header is the signed part. The signature is a libsignal XEdDSA signature by the
//! throwaway private key over `"Yap flare sig v1\0" || header`. The flare ID is the first 16 bytes
//! of `SHA-256("Yap flare id v1\0" || header || signature)`. The signature stops a passing phone
//! altering a flare; it does not say who posted, and it does not stop a flood of new keys.
//! No cryptographic review has happened and none is claimed.

use crate::limits::*;
use crate::{FlareId, PubKey};
use libsignal_protocol::{KeyPair, PublicKey};
use rand::{CryptoRng, Rng};
use sha2::{Digest, Sha256};

pub const SIG_PREFIX: &[u8] = b"Yap flare sig v1\0";
pub const ID_PREFIX: &[u8] = b"Yap flare id v1\0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Photo = 1,
    Clip = 2,
}

/// The container byte: 1 WebP photo, 2 MP4 clip, 3 JPEG photo (the owner's fallback).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Webp = 1,
    Mp4 = 2,
    Jpeg = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderError {
    /// The header is not exactly 86 bytes (a trailing byte is refused).
    Length,
    Version,
    Kind,
    Container,
    /// A photo needs container 1 or 3, a clip needs 2.
    KindContainer,
    /// The public key does not parse.
    Key,
    /// `captured at` is after `posted at`, or more than 120 seconds before it.
    CaptureTime,
    Size,
    Duration,
    Dimensions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: Kind,
    pub container: Container,
    pub public_key: PubKey,
    pub posted_at: u32,
    pub captured_at: u32,
    pub media_size: u32,
    pub media_hash: [u8; 32],
    pub duration_ms: u16,
    pub width: u16,
    pub height: u16,
}

impl Header {
    /// Serialise the 86 bytes. Big-endian throughout.
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut out = [0u8; HEADER_LEN];
        out[0] = 1;
        out[1] = self.kind as u8;
        out[2] = self.container as u8;
        out[3..36].copy_from_slice(&self.public_key);
        out[36..40].copy_from_slice(&self.posted_at.to_be_bytes());
        out[40..44].copy_from_slice(&self.captured_at.to_be_bytes());
        out[44..48].copy_from_slice(&self.media_size.to_be_bytes());
        out[48..80].copy_from_slice(&self.media_hash);
        out[80..82].copy_from_slice(&self.duration_ms.to_be_bytes());
        out[82..84].copy_from_slice(&self.width.to_be_bytes());
        out[84..86].copy_from_slice(&self.height.to_be_bytes());
        out
    }

    /// Parse and check every field rule. Does not check the signature or any clock.
    pub fn decode(bytes: &[u8]) -> Result<Header, HeaderError> {
        if bytes.len() != HEADER_LEN {
            return Err(HeaderError::Length);
        }
        if bytes[0] != 1 {
            return Err(HeaderError::Version);
        }
        let kind = match bytes[1] {
            1 => Kind::Photo,
            2 => Kind::Clip,
            _ => return Err(HeaderError::Kind),
        };
        let container = match bytes[2] {
            1 => Container::Webp,
            2 => Container::Mp4,
            3 => Container::Jpeg,
            _ => return Err(HeaderError::Container),
        };
        let mut public_key = [0u8; PUBKEY_LEN];
        public_key.copy_from_slice(&bytes[3..36]);
        let u32_at = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().expect("4 bytes"));
        let u16_at = |i: usize| u16::from_be_bytes(bytes[i..i + 2].try_into().expect("2 bytes"));
        let mut media_hash = [0u8; 32];
        media_hash.copy_from_slice(&bytes[48..80]);
        let h = Header {
            kind,
            container,
            public_key,
            posted_at: u32_at(36),
            captured_at: u32_at(40),
            media_size: u32_at(44),
            media_hash,
            duration_ms: u16_at(80),
            width: u16_at(82),
            height: u16_at(84),
        };
        h.validate()?;
        Ok(h)
    }

    /// The field rules of 1.3.
    pub fn validate(&self) -> Result<(), HeaderError> {
        match (self.kind, self.container) {
            (Kind::Photo, Container::Webp | Container::Jpeg) => {}
            (Kind::Clip, Container::Mp4) => {}
            _ => return Err(HeaderError::KindContainer),
        }
        if PublicKey::deserialize(&self.public_key).is_err() {
            return Err(HeaderError::Key);
        }
        if self.captured_at > self.posted_at
            || self.posted_at - self.captured_at > MAX_CAPTURE_GAP_S
        {
            return Err(HeaderError::CaptureTime);
        }
        let (w, h) = (u32::from(self.width), u32::from(self.height));
        match self.kind {
            Kind::Photo => {
                if !(MIN_PHOTO..=MAX_PHOTO).contains(&self.media_size) {
                    return Err(HeaderError::Size);
                }
                if self.duration_ms != 0 {
                    return Err(HeaderError::Duration);
                }
                if !(1..=1_280).contains(&w) || !(1..=1_280).contains(&h) {
                    return Err(HeaderError::Dimensions);
                }
            }
            Kind::Clip => {
                if !(1..=MAX_CLIP).contains(&self.media_size) {
                    return Err(HeaderError::Size);
                }
                if !(1..=15_000).contains(&self.duration_ms) {
                    return Err(HeaderError::Duration);
                }
                // Per-field limits are 1 to 854; the orientation rule is stricter: the longer
                // side at most 854 and the shorter at most 480, whichever way round.
                if w == 0 || h == 0 || w.max(h) > 854 || w.min(h) > 480 {
                    return Err(HeaderError::Dimensions);
                }
            }
        }
        Ok(())
    }
}

/// The bytes the signature covers.
pub fn signing_input(header: &[u8; HEADER_LEN]) -> Vec<u8> {
    let mut m = Vec::with_capacity(SIG_PREFIX.len() + HEADER_LEN);
    m.extend_from_slice(SIG_PREFIX);
    m.extend_from_slice(header);
    m
}

/// Sign an encoded header with the throwaway pair.
pub fn sign<R: Rng + CryptoRng>(
    pair: &KeyPair,
    header: &[u8; HEADER_LEN],
    rng: &mut R,
) -> [u8; SIGNATURE_LEN] {
    let sig = pair
        .private_key
        .calculate_signature(&signing_input(header), rng)
        .expect("signing a short message does not fail");
    let mut out = [0u8; SIGNATURE_LEN];
    out.copy_from_slice(&sig);
    out
}

/// Does `signature` verify for `header` under the public key inside it? A key that does not parse
/// fails.
pub fn verify(public_key: &PubKey, header: &[u8; HEADER_LEN], signature: &[u8]) -> bool {
    if signature.len() != SIGNATURE_LEN {
        return false;
    }
    match PublicKey::deserialize(public_key) {
        Ok(k) => k.verify_signature(&signing_input(header), signature),
        Err(_) => false,
    }
}

/// The 16-byte flare ID. Not sent with the head; both sides compute it.
pub fn flare_id(header: &[u8; HEADER_LEN], signature: &[u8; SIGNATURE_LEN]) -> FlareId {
    let mut h = Sha256::new();
    h.update(ID_PREFIX);
    h.update(header);
    h.update(signature);
    let d = h.finalize();
    let mut id = [0u8; 16];
    id.copy_from_slice(&d[..16]);
    id
}

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
