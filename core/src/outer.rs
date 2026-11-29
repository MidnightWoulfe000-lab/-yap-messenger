//! The v3.1 outer layer (group encryption section 3.4, rotating address labels section 5):
//! every libsignal message and attachment piece is wrapped once more before it goes in an envelope.
//!
//! Byte rules, all integers big-endian:
//! - key = HKDF-SHA256(salt = `Yap outer layer v1`, ikm = label key,
//!   info = kind (1) ‖ group ID (16, zeros for a contact) ‖ sender key (32) ‖ recipient key
//!   (32, zeros for a group message) ‖ hour (8)), 32 bytes out;
//! - kind: `0x01` group (sender's label key), `0x02` inbox (recipient's inbox key), `0x03`
//!   contact (the pair's weekly label key);
//! - hour = floor(milliseconds since the Unix epoch / 3,600,000), from the envelope's creation time;
//! - associated data: for an envelope, the 70 bytes of `Header::binding()`; for a piece
//!   (inbox hand-over), its label (16) ‖ hour (8);
//! - output = `YGO1` ‖ nonce (24) ‖ XChaCha20-Poly1305 ciphertext and tag;
//! - the plaintext's first byte is the content type: `0x01` a libsignal message, `0x02` an
//!   attachment piece (allowed only under kinds `0x01` and `0x03`, and never in a `YGB1` batch).
//!
//! The nonce is passed in: callers use 24 random bytes from the operating system for every message.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;

pub const SALT: &[u8] = b"Yap outer layer v1";
pub const TAG: &[u8; 4] = b"YGO1";
pub const HOUR_MS: u64 = 3_600_000;
pub const KIND_GROUP: u8 = 0x01;
pub const KIND_INBOX: u8 = 0x02;
pub const KIND_CONTACT: u8 = 0x03;
pub const CT_MESSAGE: u8 = 0x01;
pub const CT_PIECE: u8 = 0x02;
pub const NONCE_BYTES: usize = 24;
/// `YGO1`, the nonce and the Poly1305 tag.
pub const OVERHEAD: usize = 4 + NONCE_BYTES + 16;

pub fn hour_of(ms: u64) -> u64 {
    ms / HOUR_MS
}

pub fn info(
    kind: u8,
    group: &[u8; 16],
    sender: &[u8; 32],
    recipient: &[u8; 32],
    hour: u64,
) -> Vec<u8> {
    let mut v = vec![kind];
    v.extend_from_slice(group);
    v.extend_from_slice(sender);
    v.extend_from_slice(recipient);
    v.extend_from_slice(&hour.to_be_bytes());
    v
}

pub fn derive_key(label_key: &[u8; 32], info: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(Some(SALT), label_key)
        .expand(info, &mut out)
        .expect("32 bytes is a valid HKDF-SHA256 length");
    out
}

/// Associated data of an inbox hand-over piece: its label (16) and hour (8).
pub fn piece_ad(label: &[u8; 16], hour: u64) -> Vec<u8> {
    let mut v = label.to_vec();
    v.extend_from_slice(&hour.to_be_bytes());
    v
}

/// Where a content type is allowed. `in_batch` is a `YGB1` batch.
pub fn content_type_allowed(kind: u8, content_type: u8, in_batch: bool) -> bool {
    match content_type {
        CT_MESSAGE => matches!(kind, KIND_GROUP | KIND_INBOX | KIND_CONTACT),
        CT_PIECE => !in_batch && matches!(kind, KIND_GROUP | KIND_CONTACT),
        _ => false,
    }
}

/// `YGO1 ‖ nonce ‖ ciphertext and tag`, over `content_type ‖ body`.
pub fn seal(
    key: &[u8; 32],
    nonce: &[u8; NONCE_BYTES],
    ad: &[u8],
    content_type: u8,
    body: &[u8],
) -> Vec<u8> {
    let mut plaintext = Vec::with_capacity(1 + body.len());
    plaintext.push(content_type);
    plaintext.extend_from_slice(body);
    let cipher = XChaCha20Poly1305::new(key.into());
    let sealed = cipher
        .encrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: &plaintext,
                aad: ad,
            },
        )
        .expect("in-memory encryption does not fail");
    let mut out = TAG.to_vec();
    out.extend_from_slice(nonce);
    out.extend_from_slice(&sealed);
    out
}

#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    Format,
    Authentication,
    /// The decrypted content type is unknown, or not allowed under this outer kind.
    ContentType(u8),
}

/// Opens a wrapper and returns `(content type, body)`, refusing a content type that is not
/// allowed under `kind` (`0x02` under an inbox key or in a batch, anything unknown).
pub fn open(
    key: &[u8; 32],
    ad: &[u8],
    kind: u8,
    in_batch: bool,
    sealed: &[u8],
) -> Result<(u8, Vec<u8>), OpenError> {
    if sealed.len() < OVERHEAD + 1 || &sealed[..4] != TAG {
        return Err(OpenError::Format);
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    let plain = cipher
        .decrypt(
            XNonce::from_slice(&sealed[4..28]),
            Payload {
                msg: &sealed[28..],
                aad: ad,
            },
        )
        .map_err(|_| OpenError::Authentication)?;
    let (&ct, body) = plain.split_first().ok_or(OpenError::Format)?;
    if !content_type_allowed(kind, ct, in_batch) {
        return Err(OpenError::ContentType(ct));
    }
    Ok((ct, body.to_vec()))
}
