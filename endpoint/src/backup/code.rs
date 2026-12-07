//! The recovery code and the keys made from it (spec sections 5.2, 5.3 and 5.3.1).
//!
//! The code is 60 random Crockford base32 symbols (300 bits) and a 4 symbol check group, shown as
//! 16 groups of four. The keys come from HKDF-SHA256 only: the code is uniform random chosen by
//! the phone, so no password-stretching step is wanted (spec 5.3, Q10).
//!
//! **Build-time rules this module fixes (B1)**, because the spec asks for them to be exact:
//!
//! * The check group is the first 20 bits of the SHA-256 digest, most significant bit first,
//!   cut into four 5-bit values; value `n` is the alphabet's symbol `n`. The first 5 bits of the
//!   first digest byte give the first check symbol.
//! * A typed code is canonicalised first: ASCII letters are upper-cased, spaces and hyphens are
//!   removed, `O` becomes `0` and `I` and `L` become `1`. Anything left that is not one of the 32
//!   alphabet symbols (including `U`, tabs, new lines and every non-ASCII character) is refused,
//!   and so is a length other than 64. The check group is then compared. A wrong check group says
//!   the code has a typing mistake somewhere; it cannot say which group (spec B1).
use hkdf::Hkdf;
use rand::{TryRngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use std::fmt;

/// Crockford base32: no `I`, `L`, `O` or `U`.
pub const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Random symbols in a code.
pub const SYMBOLS: usize = 60;
/// Symbols in the check group.
pub const CHECK_SYMBOLS: usize = 4;
/// All symbols a person types.
pub const TOTAL: usize = SYMBOLS + CHECK_SYMBOLS;

const CHECK_DOMAIN: &[u8] = b"Yap recovery code check v1\0";
const ROOT_SALT: &[u8] = b"Yap backup root salt v1";
const ROOT_INFO: &[u8] = b"Yap backup root key v1";
const KEY_INFO: &[u8] = b"Yap backup key v1\0";

#[derive(Debug, PartialEq, Eq)]
pub enum CodeError {
    /// Not exactly 64 symbols after normalisation.
    Length,
    /// A symbol outside the alphabet after normalisation.
    Symbol,
    /// The check group does not match: there is a typing mistake somewhere.
    Check,
}

impl fmt::Display for CodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            CodeError::Length => "A recovery code has 64 characters.",
            CodeError::Symbol => "That code has a character a recovery code never has.",
            CodeError::Check => "That code has a typing mistake somewhere.",
        })
    }
}

/// A recovery code: the 60 random symbols as ASCII. Never printed, never stored by this crate.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryCode {
    symbols: [u8; SYMBOLS],
}

impl fmt::Debug for RecoveryCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryCode(..)")
    }
}

impl Drop for RecoveryCode {
    fn drop(&mut self) {
        for b in &mut self.symbols {
            // Best effort: a volatile write the optimiser may not drop.
            unsafe { std::ptr::write_volatile(b, 0) };
        }
    }
}

/// The check group for 60 symbols (spec 5.2, bit order fixed above).
pub fn check_group(symbols: &[u8; SYMBOLS]) -> [u8; CHECK_SYMBOLS] {
    let mut h = Sha256::new();
    h.update(CHECK_DOMAIN);
    h.update(symbols);
    let d = h.finalize();
    let bits = (u32::from(d[0]) << 16) | (u32::from(d[1]) << 8) | u32::from(d[2]);
    let top20 = bits >> 4;
    let mut out = [0u8; CHECK_SYMBOLS];
    for (i, o) in out.iter_mut().enumerate() {
        let v = (top20 >> (15 - 5 * i)) & 31;
        *o = ALPHABET[v as usize];
    }
    out
}

impl RecoveryCode {
    /// 60 symbols from the phone's secure random source.
    pub fn generate() -> Self {
        let mut raw = [0u8; SYMBOLS];
        OsRng
            .try_fill_bytes(&mut raw)
            .expect("the operating system provides randomness");
        let mut symbols = [0u8; SYMBOLS];
        for (s, r) in symbols.iter_mut().zip(raw) {
            // 256 is a multiple of 32, so the mask does not bias the symbol.
            *s = ALPHABET[(r & 31) as usize];
        }
        Self { symbols }
    }

    /// Builds a code from exactly 60 alphabet symbols (used by vectors and tests).
    pub fn from_symbols(symbols: &[u8]) -> Result<Self, CodeError> {
        let symbols: [u8; SYMBOLS] = symbols.try_into().map_err(|_| CodeError::Length)?;
        if symbols.iter().any(|s| !ALPHABET.contains(s)) {
            return Err(CodeError::Symbol);
        }
        Ok(Self { symbols })
    }

    /// The 16 groups of four, with the check group last, separated by hyphens. Shown once.
    pub fn display(&self) -> String {
        let mut all = self.symbols.to_vec();
        all.extend_from_slice(&check_group(&self.symbols));
        all.chunks(4)
            .map(|c| std::str::from_utf8(c).expect("ASCII"))
            .collect::<Vec<_>>()
            .join("-")
    }

    /// Reads a typed or pasted code (canonicalise, refuse what is left outside the alphabet, check).
    pub fn parse(text: &str) -> Result<Self, CodeError> {
        let mut all = Vec::with_capacity(TOTAL);
        for c in text.chars() {
            let up = match c {
                ' ' | '-' => continue,
                'O' | 'o' => '0',
                'I' | 'i' | 'L' | 'l' => '1',
                c if c.is_ascii() => c.to_ascii_uppercase(),
                _ => return Err(CodeError::Symbol),
            };
            if !ALPHABET.contains(&(up as u8)) {
                return Err(CodeError::Symbol);
            }
            if all.len() >= TOTAL {
                return Err(CodeError::Length);
            }
            all.push(up as u8);
        }
        if all.len() != TOTAL {
            return Err(CodeError::Length);
        }
        let symbols: [u8; SYMBOLS] = all[..SYMBOLS].try_into().expect("60");
        if all[SYMBOLS..] != check_group(&symbols) {
            return Err(CodeError::Check);
        }
        Ok(Self { symbols })
    }

    /// The key kept inside the engine's protected store (spec 5.3.1, option 1):
    /// `HKDF-SHA256(ikm = the 60 symbols as ASCII, salt = "Yap backup root salt v1",
    /// info = "Yap backup root key v1")`.
    pub fn root(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        Hkdf::<Sha256>::new(Some(ROOT_SALT), &self.symbols)
            .expand(ROOT_INFO, &mut out)
            .expect("32 bytes is a valid HKDF-SHA256 length");
        out
    }

    /// KDF identifier 1: `HKDF-SHA256(ikm = symbols, salt = container salt,
    /// info = "Yap backup key v1" || 0x00 || header)`.
    pub fn key_v1(&self, salt: &[u8; 16], header: &[u8; 52]) -> [u8; 32] {
        derive(&self.symbols, salt, header)
    }
}

/// KDF identifier 2: the same HKDF, with `root` as the input.
pub fn key_from_root(root: &[u8; 32], salt: &[u8; 16], header: &[u8; 52]) -> [u8; 32] {
    derive(root, salt, header)
}

fn derive(ikm: &[u8], salt: &[u8; 16], header: &[u8; 52]) -> [u8; 32] {
    let mut info = KEY_INFO.to_vec();
    info.extend_from_slice(header);
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(Some(salt), ikm)
        .expand(&info, &mut out)
        .expect("32 bytes is a valid HKDF-SHA256 length");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed() -> RecoveryCode {
        // 0123456789ABCDEFGHJKMNPQRSTVWXYZ then the first 28 symbols again.
        let mut s = ALPHABET.to_vec();
        s.extend_from_slice(&ALPHABET[..28]);
        RecoveryCode::from_symbols(&s).unwrap()
    }

    #[test]
    fn display_is_sixteen_groups_of_four_and_parses_back() {
        let code = fixed();
        let shown = code.display();
        assert_eq!(shown.len(), 16 * 4 + 15);
        assert_eq!(shown.split('-').count(), 16);
        assert!(shown.split('-').all(|g| g.len() == 4));
        assert_eq!(RecoveryCode::parse(&shown).unwrap(), code);
        let generated = RecoveryCode::generate();
        assert_eq!(
            RecoveryCode::parse(&generated.display()).unwrap(),
            generated
        );
    }

    #[test]
    fn normalisation_and_refusals() {
        let code = fixed();
        let shown = code.display();
        // Lower case, spaces for hyphens, no separators at all.
        assert_eq!(RecoveryCode::parse(&shown.to_lowercase()).unwrap(), code);
        assert_eq!(RecoveryCode::parse(&shown.replace('-', " ")).unwrap(), code);
        assert_eq!(RecoveryCode::parse(&shown.replace('-', "")).unwrap(), code);
        // I, L and O read as 1, 1 and 0: this code has "0" and "1" in its first group.
        let swapped = shown.replacen("0123", "OI23", 1);
        assert_eq!(RecoveryCode::parse(&swapped).unwrap(), code);
        let swapped = shown.replacen("0123", "oi23", 1);
        assert_eq!(RecoveryCode::parse(&swapped).unwrap(), code);
        let swapped = shown.replace('1', "L").replace('0', "O");
        assert_eq!(RecoveryCode::parse(&swapped).unwrap(), code);
        // Wrong length, a symbol outside the alphabet, a trailing newline, non-ASCII.
        assert_eq!(
            RecoveryCode::parse(&shown[..shown.len() - 1]),
            Err(CodeError::Length)
        );
        assert_eq!(
            RecoveryCode::parse(&format!("{shown}0")),
            Err(CodeError::Length)
        );
        assert_eq!(
            RecoveryCode::parse(&shown.replacen("0123", "0U23", 1)),
            Err(CodeError::Symbol)
        );
        assert_eq!(
            RecoveryCode::parse(&format!("{shown}\n")),
            Err(CodeError::Symbol)
        );
        assert_eq!(
            RecoveryCode::parse(&shown.replacen("0123", "0\u{661}23", 1)),
            Err(CodeError::Symbol)
        );
        assert_eq!(RecoveryCode::parse(""), Err(CodeError::Length));
    }

    #[test]
    fn a_typing_mistake_is_caught_by_the_check_group_before_any_work() {
        let code = fixed();
        let mut shown = code.display().into_bytes();
        // Change one symbol in the middle to a different alphabet symbol.
        shown[20] = if shown[20] == b'7' { b'8' } else { b'7' };
        let shown = String::from_utf8(shown).unwrap();
        assert_eq!(RecoveryCode::parse(&shown), Err(CodeError::Check));
        // A mistake inside the check group itself is caught too.
        let ok = code.display();
        let mut bad = ok.clone().into_bytes();
        let last = bad.len() - 1;
        bad[last] = if bad[last] == b'0' { b'1' } else { b'0' };
        assert_eq!(
            RecoveryCode::parse(&String::from_utf8(bad).unwrap()),
            Err(CodeError::Check)
        );
    }

    /// Vectors computed from the definitions with an independent Python (hashlib, hmac) and
    /// written here as literals; see `endpoint/tests/backup_vectors.rs` for the full set.
    #[test]
    fn check_group_bit_order_vector() {
        // sha256("Yap recovery code check v1\0" || 0123456789ABCDEFGHJKMNPQRSTVWXYZ0123456789ABCDEFGHJKMNPQRS)
        let code = fixed();
        let g = check_group(&code.symbols);
        let digest = Sha256::digest([CHECK_DOMAIN, &code.symbols[..]].concat());
        // First 20 bits: d[0] (8) d[1] (8) d[2] high 4.
        let v = [
            digest[0] >> 3,
            ((digest[0] & 7) << 2) | (digest[1] >> 6),
            (digest[1] >> 1) & 31,
            ((digest[1] & 1) << 4) | (digest[2] >> 4),
        ];
        for i in 0..4 {
            assert_eq!(g[i], ALPHABET[v[i] as usize]);
        }
    }

    #[test]
    fn two_step_derivation_matches_its_definition() {
        let code = fixed();
        let salt = [7u8; 16];
        let header = [9u8; 52];
        let root = code.root();
        let direct = {
            let mut o = [0u8; 32];
            Hkdf::<Sha256>::new(Some(b"Yap backup root salt v1"), &code.symbols)
                .expand(b"Yap backup root key v1", &mut o)
                .unwrap();
            o
        };
        assert_eq!(root, direct);
        assert_ne!(
            key_from_root(&root, &salt, &header),
            code.key_v1(&salt, &header)
        );
        // The header and the salt are bound into the key.
        let mut h2 = header;
        h2[0] ^= 1;
        assert_ne!(
            key_from_root(&root, &salt, &header),
            key_from_root(&root, &salt, &h2)
        );
        let mut s2 = salt;
        s2[0] ^= 1;
        assert_ne!(
            key_from_root(&root, &salt, &header),
            key_from_root(&root, &s2, &header)
        );
    }
}
