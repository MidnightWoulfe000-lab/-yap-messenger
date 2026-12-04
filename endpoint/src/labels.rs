//! Rotating address labels for one-to-one messages (docs/proposals/rotating-address-labels.md).
//!
//! Each contact has a pair secret that is stepped forward one week at a time with HKDF, so two
//! phones that never meet again still agree. Labels and outer keys come from the secret of the
//! week an envelope was created in. Everything here is pure: no state, no clock.
use crate::bytes::Bytes;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::collections::BTreeMap;

pub const WEEK_MS: u64 = 604_800_000;
pub const HOUR_MS: u64 = 3_600_000;
/// A week's secret is deleted this long after the week ends.
pub const KEEP_AFTER_WEEK_MS: u64 = 26 * HOUR_MS;
/// The most weeks one catch-up steps (ten years); more is a clock error.
pub const MAX_STEPS: u64 = 520;

const STEP_SALT: &[u8] = b"Yap pair secret step v1";
const LABEL_SALT: &[u8] = b"Yap address labels v1";

pub fn week_of(ms: u64) -> u64 {
    ms / WEEK_MS
}

/// `secret[week] = HKDF-SHA256(ikm = secret[week - 1], salt = "Yap pair secret step v1",
/// info = week as 8 bytes big-endian)`.
pub fn step(previous: &[u8; 32], week: u64) -> [u8; 32] {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(Some(STEP_SALT), previous)
        .expand(&week.to_be_bytes(), &mut out)
        .expect("32 bytes is a valid HKDF-SHA256 length");
    out
}

/// `labelKey = HKDF-SHA256(ikm = secret, salt = "Yap address labels v1", info = "")`.
pub fn label_key(secret: &[u8; 32]) -> [u8; 32] {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(Some(LABEL_SALT), secret)
        .expand(&[], &mut out)
        .expect("32 bytes is a valid HKDF-SHA256 length");
    out
}

/// `0x01` when the sender's identity key is the smaller of the two (unsigned bytes), else `0x02`.
pub fn direction(sender: &[u8], recipient: &[u8]) -> u8 {
    if sender < recipient { 0x01 } else { 0x02 }
}

/// `HMAC-SHA256(labelKey, "dest" || direction || epoch)[0..16]`, epoch the hour of the creation time.
pub fn tag(label_key: &[u8; 32], direction: u8, epoch: u64) -> [u8; 16] {
    let mut mac = Hmac::<Sha256>::new_from_slice(label_key).expect("HMAC takes any key length");
    mac.update(b"dest");
    mac.update(&[direction]);
    mac.update(&epoch.to_be_bytes());
    let full = mac.finalize().into_bytes();
    let mut out = [0u8; 16];
    out.copy_from_slice(&full[..16]);
    out
}

fn array(b: &Bytes) -> Option<[u8; 32]> {
    b.0.as_slice().try_into().ok()
}

/// The secret for `week`: a stored one, or stepped forward from the newest stored week below it.
/// Never backwards: a week below the oldest stored (or between stored weeks) has none.
pub fn secret_for(secrets: &BTreeMap<u64, Bytes>, week: u64) -> Option<[u8; 32]> {
    if let Some(s) = secrets.get(&week) {
        return array(s);
    }
    let (&newest, secret) = secrets.iter().next_back()?;
    if week < newest || week - newest > MAX_STEPS {
        return None;
    }
    let mut current = array(secret)?;
    for w in newest + 1..=week {
        current = step(&current, w);
    }
    Some(current)
}

#[derive(Debug, PartialEq, Eq)]
pub struct ClockError;

/// Steps `secrets` forward to the week of `now` (never backwards, at most [`MAX_STEPS`]) and
/// deletes every week that ended more than 26 hours ago, except the newest.
pub fn advance(secrets: &mut BTreeMap<u64, Bytes>, now: u64) -> Result<(), ClockError> {
    let Some((&newest, _)) = secrets.iter().next_back() else {
        return Ok(());
    };
    let current = week_of(now);
    if current > newest {
        if current - newest > MAX_STEPS {
            return Err(ClockError);
        }
        // Every week on the way is kept until the retention rule below drops it, so a message
        // made in the week just ended can still be read after a long gap.
        let mut walk = array(&secrets[&newest]).ok_or(ClockError)?;
        for w in newest + 1..=current {
            walk = step(&walk, w);
            secrets.insert(w, Bytes(walk.to_vec()));
        }
    }
    let newest = *secrets.keys().next_back().expect("not empty");
    secrets.retain(|&w, _| {
        w == newest
            || (w + 1)
                .saturating_mul(WEEK_MS)
                .saturating_add(KEEP_AFTER_WEEK_MS)
                > now
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Vectors from independent Python (hashlib, hmac), not from this code:
    //
    //   def hkdf(ikm, salt, info):
    //       prk = hmac.new(salt, ikm, hashlib.sha256).digest()
    //       return hmac.new(prk, info + b"\x01", hashlib.sha256).digest()
    //   s = bytes(range(32))
    //   next = hkdf(s, b"Yap pair secret step v1", (2901).to_bytes(8, "big"))
    //   lk   = hkdf(s, b"Yap address labels v1", b"")
    //   tag1 = hmac.new(lk, b"dest" + b"\x01" + (1234567).to_bytes(8, "big"), hashlib.sha256).digest()[:16]
    //   tag2 = the same with b"\x02"
    const NEXT: &str = "ba5d11dedce10c51b635b2c27a9b642c808bf8b800d927fd9e49661e88d30205";
    const LABEL_KEY: &str = "9918ad24ab453492d87fbc8cd1a7175516cc71150709d004dd3f441ee9cc6633";
    const TAG_1: &str = "3ebcc88c90261d5aa2b24fefc24a6764";
    const TAG_2: &str = "5bc66570e21c2c1c2d5b8421e2dcec5c";

    fn secret() -> [u8; 32] {
        std::array::from_fn(|i| i as u8)
    }

    #[test]
    fn matches_the_python_vectors() {
        assert_eq!(crate::bytes::hex(&step(&secret(), 2901)), NEXT);
        let lk = label_key(&secret());
        assert_eq!(crate::bytes::hex(&lk), LABEL_KEY);
        assert_eq!(crate::bytes::hex(&tag(&lk, 1, 1_234_567)), TAG_1);
        assert_eq!(crate::bytes::hex(&tag(&lk, 2, 1_234_567)), TAG_2);
    }

    #[test]
    fn direction_follows_the_smaller_key() {
        let (low, high) = ([5u8; 33], [6u8; 33]);
        assert_eq!(direction(&low, &high), 1);
        assert_eq!(direction(&high, &low), 2);
    }

    #[test]
    fn hours_and_directions_give_different_tags() {
        let lk = label_key(&secret());
        assert_eq!(tag(&lk, 1, 7), tag(&lk, 1, 7));
        assert_ne!(tag(&lk, 1, 7), tag(&lk, 1, 8));
        assert_ne!(tag(&lk, 1, 7), tag(&lk, 2, 7));
    }

    #[test]
    fn secret_for_steps_forward_only() {
        let mut m = BTreeMap::new();
        m.insert(2900, Bytes(secret().to_vec()));
        assert_eq!(
            crate::bytes::hex(&secret_for(&m, 2901).unwrap()),
            "ba5d11dedce10c51b635b2c27a9b642c808bf8b800d927fd9e49661e88d30205"
        );
        let two = secret_for(&m, 2902).unwrap();
        assert_eq!(two, step(&step(&secret(), 2901), 2902));
        assert!(secret_for(&m, 2899).is_none());
        assert!(secret_for(&m, 2900 + MAX_STEPS + 1).is_none());
    }

    #[test]
    fn advance_steps_and_deletes_after_twenty_six_hours() {
        let mut m = BTreeMap::new();
        m.insert(2900, Bytes(secret().to_vec()));
        // In week 2902: 2900 ended long ago, but 2901 ended just now, so it is kept for 26 hours.
        let start_of_2902 = 2902 * WEEK_MS;
        advance(&mut m, start_of_2902 + 1000).unwrap();
        assert_eq!(m.keys().copied().collect::<Vec<_>>(), vec![2901, 2902]);
        assert_eq!(
            array(&m[&2902]).unwrap(),
            step(&step(&secret(), 2901), 2902)
        );
        advance(&mut m, start_of_2902 + KEEP_AFTER_WEEK_MS - 1).unwrap();
        assert_eq!(m.len(), 2);
        advance(&mut m, start_of_2902 + KEEP_AFTER_WEEK_MS).unwrap();
        assert_eq!(m.keys().copied().collect::<Vec<_>>(), vec![2902]);
        // Never backwards, never deletes the newest.
        advance(&mut m, 2800 * WEEK_MS).unwrap();
        assert_eq!(m.keys().copied().collect::<Vec<_>>(), vec![2902]);
    }

    #[test]
    fn too_many_weeks_is_a_clock_error() {
        let mut m = BTreeMap::new();
        m.insert(1, Bytes(secret().to_vec()));
        assert_eq!(advance(&mut m, (2 + MAX_STEPS) * WEEK_MS), Err(ClockError));
        assert_eq!(m.len(), 1);
    }
}
