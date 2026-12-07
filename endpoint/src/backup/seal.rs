//! The sealed container `YBS1` (spec sections 3.5 and 5.3).
//!
//! ```text
//! tag "YBS1" (4) | version 1 (1) | KDF id (1) | cipher id 1 (1) | reserved 0 (1)
//! | salt (16) | nonce (24) | body length (4) | ciphertext | Poly1305 tag (16)
//! ```
//!
//! The first 52 bytes are the associated data and are also bound into the key. The container is
//! opened before the body is parsed. Every failure to open is the same answer ([`CannotOpen`]):
//! a wrong code, a damaged file, a tampered header and a container of the wrong size are not told
//! apart, and nothing is counted.
use super::code::{self, RecoveryCode};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use rand::{TryRngCore, rngs::OsRng};
use std::fmt;

pub const TAG: &[u8; 4] = b"YBS1";
pub const HEADER: usize = 52;
pub const TAG_BYTES: usize = 16;
/// The overhead of a container over its body.
pub const OVERHEAD: usize = HEADER + TAG_BYTES;
/// A body is padded to a multiple of this.
pub const STEP: usize = 4096;
/// The largest body (spec 3.4).
pub const BODY_MAX: usize = 2_097_152;
/// The largest container: body cap plus the 68 bytes of overhead.
pub const CONTAINER_MAX: usize = BODY_MAX + OVERHEAD;
/// KDF identifier 1: HKDF from the code (version 1 containers).
pub const KDF_CODE: u8 = 1;
/// KDF identifier 2: HKDF from the retained root key (spec 5.3.1, option 1). Writers use this.
pub const KDF_ROOT: u8 = 2;
/// Cipher identifier 1: XChaCha20-Poly1305.
pub const CIPHER_XCHACHA: u8 = 1;

/// "That code does not open this backup."
#[derive(Debug, PartialEq, Eq)]
pub struct CannotOpen;

impl fmt::Display for CannotOpen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("That code does not open this backup.")
    }
}

impl std::error::Error for CannotOpen {}

/// Refusals when writing.
#[derive(Debug, PartialEq, Eq)]
pub enum SealError {
    /// The body is empty, not a multiple of 4,096, or over 2,097,152 bytes ("Backup too large").
    BodySize,
}

impl fmt::Display for SealError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Backup too large.")
    }
}

impl std::error::Error for SealError {}

/// What the key comes from when opening.
pub enum KeySource<'a> {
    /// The typed code. Opens KDF 1 and KDF 2.
    Code(&'a RecoveryCode),
    /// The retained root key. Opens KDF 2 only.
    Root(&'a [u8; 32]),
}

fn header(kdf: u8, salt: &[u8; 16], nonce: &[u8; 24], body_len: u32) -> [u8; HEADER] {
    let mut h = [0u8; HEADER];
    h[..4].copy_from_slice(TAG);
    h[4] = 1;
    h[5] = kdf;
    h[6] = CIPHER_XCHACHA;
    h[7] = 0;
    h[8..24].copy_from_slice(salt);
    h[24..48].copy_from_slice(nonce);
    h[48..52].copy_from_slice(&body_len.to_be_bytes());
    h
}

fn valid_body_len(n: usize) -> bool {
    (STEP..=BODY_MAX).contains(&n) && n.is_multiple_of(STEP)
}

fn fresh<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    OsRng
        .try_fill_bytes(&mut out)
        .expect("the operating system provides randomness");
    out
}

/// Seals a padded body with the retained root key (KDF 2), a fresh salt and a fresh nonce.
pub fn seal_with_root(root: &[u8; 32], padded_body: &[u8]) -> Result<Vec<u8>, SealError> {
    seal_with(KDF_ROOT, root, &fresh(), &fresh(), padded_body)
}

/// Seals with the version 1 derivation (KDF 1) straight from the code. Only for tests and
/// vectors: version 1.3 writers use [`seal_with_root`].
pub fn seal_with_code(code: &RecoveryCode, padded_body: &[u8]) -> Result<Vec<u8>, SealError> {
    if !valid_body_len(padded_body.len()) {
        return Err(SealError::BodySize);
    }
    let (salt, nonce) = (fresh::<16>(), fresh::<24>());
    let h = header(KDF_CODE, &salt, &nonce, padded_body.len() as u32);
    let key = code.key_v1(&salt, &h);
    Ok(finish(&h, &key, &nonce, padded_body))
}

/// The deterministic form, for vectors: the salt and nonce are given. `kdf` must be
/// [`KDF_ROOT`] (the key is made from `root`).
pub fn seal_with(
    kdf: u8,
    root: &[u8; 32],
    salt: &[u8; 16],
    nonce: &[u8; 24],
    padded_body: &[u8],
) -> Result<Vec<u8>, SealError> {
    debug_assert_eq!(kdf, KDF_ROOT);
    if !valid_body_len(padded_body.len()) {
        return Err(SealError::BodySize);
    }
    let h = header(kdf, salt, nonce, padded_body.len() as u32);
    let key = code::key_from_root(root, salt, &h);
    Ok(finish(&h, &key, nonce, padded_body))
}

fn finish(h: &[u8; HEADER], key: &[u8; 32], nonce: &[u8; 24], body: &[u8]) -> Vec<u8> {
    let sealed = XChaCha20Poly1305::new(key.into())
        .encrypt(XNonce::from_slice(nonce), Payload { msg: body, aad: h })
        .expect("in-memory encryption does not fail");
    let mut out = Vec::with_capacity(OVERHEAD + body.len());
    out.extend_from_slice(h);
    out.extend_from_slice(&sealed);
    out
}

/// Opens a container and returns the padded body (to be parsed by [`super::body::Body::decode`]).
/// Checks, with one answer for all of them: the size cap, the exact length, the tag, version,
/// KDF and cipher identifiers and the reserved byte, then the Poly1305 tag.
pub fn open(source: KeySource<'_>, container: &[u8]) -> Result<Vec<u8>, CannotOpen> {
    if container.len() > CONTAINER_MAX || container.len() < OVERHEAD + STEP {
        return Err(CannotOpen);
    }
    let h: [u8; HEADER] = container[..HEADER].try_into().expect("52 bytes");
    if &h[..4] != TAG || h[4] != 1 || h[6] != CIPHER_XCHACHA || h[7] != 0 {
        return Err(CannotOpen);
    }
    let body_len = u32::from_be_bytes(h[48..52].try_into().expect("4")) as usize;
    if !valid_body_len(body_len) || container.len() != OVERHEAD + body_len {
        return Err(CannotOpen);
    }
    let salt: [u8; 16] = h[8..24].try_into().expect("16");
    let nonce: [u8; 24] = h[24..48].try_into().expect("24");
    let key = match (h[5], source) {
        (KDF_CODE, KeySource::Code(c)) => c.key_v1(&salt, &h),
        (KDF_ROOT, KeySource::Code(c)) => code::key_from_root(&c.root(), &salt, &h),
        (KDF_ROOT, KeySource::Root(r)) => code::key_from_root(r, &salt, &h),
        _ => return Err(CannotOpen),
    };
    XChaCha20Poly1305::new((&key).into())
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &container[HEADER..],
                aad: &h,
            },
        )
        .map_err(|_| CannotOpen)
}

/// The KDF identifier of something that looks like a container, without opening it (for tests
/// and for the read-back of section 6.3).
pub fn kdf_of(container: &[u8]) -> Option<u8> {
    (container.len() >= HEADER && &container[..4] == TAG).then(|| container[5])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(fill: u8) -> Vec<u8> {
        vec![fill; STEP]
    }

    #[test]
    fn a_container_opens_with_the_code_and_with_the_root() {
        let c = RecoveryCode::generate();
        let sealed = seal_with_root(&c.root(), &body(5)).unwrap();
        assert_eq!(sealed.len(), STEP + OVERHEAD);
        assert_eq!(kdf_of(&sealed), Some(KDF_ROOT));
        assert_eq!(open(KeySource::Code(&c), &sealed).unwrap(), body(5));
        assert_eq!(open(KeySource::Root(&c.root()), &sealed).unwrap(), body(5));
        let v1 = seal_with_code(&c, &body(6)).unwrap();
        assert_eq!(kdf_of(&v1), Some(KDF_CODE));
        assert_eq!(open(KeySource::Code(&c), &v1).unwrap(), body(6));
        // The root cannot open a version 1 container.
        assert_eq!(open(KeySource::Root(&c.root()), &v1), Err(CannotOpen));
    }

    #[test]
    fn every_one_bit_change_is_refused_with_the_same_answer() {
        let c = RecoveryCode::generate();
        let sealed = seal_with_root(&c.root(), &body(1)).unwrap();
        for i in 0..sealed.len() {
            // Every header byte, the ciphertext at a sample of places, and the whole tag.
            let tag_start = sealed.len() - TAG_BYTES;
            if i >= HEADER && i < tag_start && i % 97 != 0 {
                continue;
            }
            let mut bad = sealed.clone();
            bad[i] ^= 1;
            assert_eq!(open(KeySource::Code(&c), &bad), Err(CannotOpen), "byte {i}");
        }
        // A swapped salt (the salt of another container) is refused too.
        let other = seal_with_root(&c.root(), &body(1)).unwrap();
        let mut swapped = sealed.clone();
        swapped[8..24].copy_from_slice(&other[8..24]);
        assert_eq!(open(KeySource::Code(&c), &swapped), Err(CannotOpen));
        // A wrong code.
        assert_eq!(
            open(KeySource::Code(&RecoveryCode::generate()), &sealed),
            Err(CannotOpen)
        );
    }

    #[test]
    fn size_rules() {
        let c = RecoveryCode::generate();
        let sealed = seal_with_root(&c.root(), &body(1)).unwrap();
        let mut long = sealed.clone();
        long.push(0);
        assert_eq!(open(KeySource::Code(&c), &long), Err(CannotOpen));
        assert_eq!(
            open(KeySource::Code(&c), &sealed[..sealed.len() - 1]),
            Err(CannotOpen)
        );
        assert_eq!(open(KeySource::Code(&c), &[]), Err(CannotOpen));
        // Above the cap, refused before any work.
        assert_eq!(
            open(KeySource::Code(&c), &vec![0u8; CONTAINER_MAX + 1]),
            Err(CannotOpen)
        );
        // Writing: not a multiple of 4,096, empty, over the cap.
        assert!(seal_with_root(&c.root(), &[0u8; 4095]).is_err());
        assert!(seal_with_root(&c.root(), &[]).is_err());
        assert!(seal_with_root(&c.root(), &vec![0u8; BODY_MAX + STEP]).is_err());
        let max = seal_with_root(&c.root(), &vec![3u8; BODY_MAX]).unwrap();
        assert_eq!(max.len(), CONTAINER_MAX);
        assert_eq!(
            open(KeySource::Root(&c.root()), &max).unwrap().len(),
            BODY_MAX
        );
    }

    #[test]
    fn two_containers_from_one_code_differ_in_salt_nonce_and_ciphertext() {
        let c = RecoveryCode::generate();
        let a = seal_with_root(&c.root(), &body(1)).unwrap();
        let b = seal_with_root(&c.root(), &body(1)).unwrap();
        assert_ne!(a[8..24], b[8..24]);
        assert_ne!(a[24..48], b[24..48]);
        assert_ne!(a[HEADER..], b[HEADER..]);
    }

    #[test]
    fn unknown_identifiers_are_refused() {
        let c = RecoveryCode::generate();
        let sealed = seal_with_root(&c.root(), &body(1)).unwrap();
        for (at, value) in [(4usize, 2u8), (5, 3), (5, 0), (6, 2), (7, 1)] {
            let mut bad = sealed.clone();
            bad[at] = value;
            assert_eq!(open(KeySource::Code(&c), &bad), Err(CannotOpen));
        }
    }
}
