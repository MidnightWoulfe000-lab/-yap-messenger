//! The throwaway name (specification 1.1). **Proposal, needs review.**
//!
//! The name is never stored or sent. Everyone computes it from the public key:
//! `h = SHA-256("Yap flare name v1\0" || public key)`, adjective `h[0]`, noun `h[1]`, number
//! `h[2] mod 100` with two digits. Each list has exactly 256 entries in a fixed order; a change to
//! either list needs a new version prefix. The name is a label for people only. Two different keys
//! can share a name, and no rule may assume names are unique.

use crate::lists::{ADJECTIVES, NOUNS};
use sha2::{Digest, Sha256};

pub use crate::lists::{ADJECTIVES as ADJECTIVE_LIST, NOUNS as NOUN_LIST};

pub const NAME_PREFIX: &[u8] = b"Yap flare name v1\0";

/// The digest the name is read from.
pub fn name_digest_with_prefix(prefix: &[u8], public_key: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(prefix);
    h.update(public_key);
    h.finalize().into()
}

/// The words and number for a digest. Bytes 0 and 1 index the lists directly (0 to 255).
pub fn name_from_digest(h: &[u8; 32]) -> String {
    format!(
        "{} {} {:02}",
        capitalise(ADJECTIVES[usize::from(h[0])]),
        capitalise(NOUNS[usize::from(h[1])]),
        h[2] % 100
    )
}

/// The throwaway name for a serialised public key, such as "Quiet Heron 41".
pub fn name_from_key(public_key: &[u8]) -> String {
    name_from_digest(&name_digest_with_prefix(NAME_PREFIX, public_key))
}

fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}
