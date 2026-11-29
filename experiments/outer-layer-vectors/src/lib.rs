//! Reference implementation of the outer encryption layer proposed in
//! `docs/proposals/group-encryption-v1.md` §3.4, written only to produce test
//! vectors. **Not reviewed and not for use in the app.**
//!
//! Byte rules, all integers big-endian:
//! - key = HKDF-SHA256(salt = `Yap outer layer v1`, ikm = label key,
//!   info = kind ‖ group ID (16) ‖ sender member key (32) ‖ recipient member
//!   key (32, zeros for a group message) ‖ hour (8)), 32 bytes out;
//! - kind: `0x01` group message, `0x02` one-to-one piece;
//! - hour = floor(milliseconds since the Unix epoch / 3,600,000);
//! - associated data: for an envelope, `Header::binding()`, which already
//!   holds the label as `destination` and leaves out the hop count; for a
//!   piece, its label (16) ‖ hour (8);
//! - output = `YGO1` ‖ nonce (24) ‖ XChaCha20-Poly1305 ciphertext and tag.
//!   In use the nonce is random; vectors fix it.

pub mod policy;
pub mod v31;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;

pub const SALT: &[u8] = b"Yap outer layer v1";
pub const TAG: &[u8; 4] = b"YGO1";
pub const HOUR_MS: u64 = 3_600_000;
pub const KIND_GROUP: u8 = 0x01;
pub const KIND_PAIR: u8 = 0x02;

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

pub fn piece_ad(label: &[u8; 16], hour: u64) -> Vec<u8> {
    let mut v = label.to_vec();
    v.extend_from_slice(&hour.to_be_bytes());
    v
}

pub fn seal(key: &[u8; 32], nonce: &[u8; 24], ad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let body = cipher
        .encrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: plaintext,
                aad: ad,
            },
        )
        .expect("in-memory encryption does not fail");
    let mut out = TAG.to_vec();
    out.extend_from_slice(nonce);
    out.extend_from_slice(&body);
    out
}

pub fn open(key: &[u8; 32], ad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < 4 + 24 + 16 || &sealed[..4] != TAG {
        return None;
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(
            XNonce::from_slice(&sealed[4..28]),
            Payload {
                msg: &sealed[28..],
                aad: ad,
            },
        )
        .ok()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Fixed inputs shared by every vector.
pub const LABEL_KEY: [u8; 32] = [0x11; 32];
pub const GROUP: [u8; 16] = [0x22; 16];
pub const ALICE: [u8; 32] = [0xaa; 32];
pub const BOB: [u8; 32] = [0xbb; 32];
pub const NOBODY: [u8; 32] = [0; 32];
/// 2026-11-27 12:00:00 UTC.
pub const NOON_MS: u64 = 1_795_780_800_000;
