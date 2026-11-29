//! Rotating address labels (docs/proposals/rotating-address-labels.md sections 1, 3 and 4):
//! the weekly pair-secret step, `labelKey` and `linkKey`, and the hourly label `tag`.
//!
//! READING (flagged, not chosen): the step's `info = week + 1` is taken as the new week number
//! as 8 bytes, unsigned big-endian, the width the same section gives for `week`.
//! Nothing here stores or installs a pair secret; that belongs to pairing.

use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub const WEEK_MS: u64 = 604_800_000;
pub const HOUR_MS: u64 = 3_600_000;
/// Hours kept in the recipient's table: 25 back to 1 ahead, inclusive.
pub const HOURS_BACK: u64 = 25;
pub const HOURS_AHEAD: u64 = 1;
/// At most this many weekly steps are taken (ten years); more is treated as a clock error.
pub const MAX_STEPS: u64 = 520;

pub type Secret = [u8; 32];

pub fn week_of(ms: u64) -> u64 {
    ms / WEEK_MS
}

pub fn epoch_of(ms: u64) -> u64 {
    ms / HOUR_MS
}

fn hkdf(ikm: &[u8; 32], salt: &[u8], info: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(Some(salt), ikm)
        .expand(info, &mut out)
        .expect("32 bytes is a valid HKDF-SHA256 length");
    out
}

/// `pairSecret[week + 1] = HKDF-SHA256(ikm = pairSecret[week], salt = "Yap pair secret step v1", info = week + 1)`.
pub fn step(secret: &Secret, week: u64) -> Secret {
    hkdf(
        secret,
        b"Yap pair secret step v1",
        &week.saturating_add(1).to_be_bytes(),
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum StepError {
    /// The target week is before the starting week (no secret exists).
    BeforeStart,
    /// More than 520 steps: a clock error.
    TooManySteps,
}

/// The secret for `target_week`, stepped forward from the secret held for `from_week`.
/// It never steps backwards.
pub fn secret_for(secret: &Secret, from_week: u64, target_week: u64) -> Result<Secret, StepError> {
    if target_week < from_week {
        return Err(StepError::BeforeStart);
    }
    if target_week - from_week > MAX_STEPS {
        return Err(StepError::TooManySteps);
    }
    let mut s = *secret;
    for w in from_week..target_week {
        s = step(&s, w);
    }
    Ok(s)
}

/// `labelKey = HKDF-SHA256(ikm = pairSecret[week], salt = "Yap address labels v1", info = "")`.
pub fn label_key(week_secret: &Secret) -> [u8; 32] {
    hkdf(week_secret, b"Yap address labels v1", b"")
}

/// `linkKey = HKDF-SHA256(ikm = pairSecret[week], salt = "Yap link key v1", info = "")`.
pub fn link_key(week_secret: &Secret) -> [u8; 32] {
    hkdf(week_secret, b"Yap link key v1", b"")
}

/// `direction` is `0x01` when the sender's identity key is the smaller of the two (the canonical
/// 33-byte keys compared as unsigned bytes), `0x02` otherwise.
pub fn direction(sender: &[u8; 33], recipient: &[u8; 33]) -> u8 {
    if sender < recipient {
        0x01
    } else {
        0x02
    }
}

/// `tag = HMAC-SHA256(labelKey, "dest" || direction || epoch)[0..16]`, epoch 8 bytes big-endian.
pub fn tag(label_key: &[u8; 32], direction: u8, epoch: u64) -> [u8; 16] {
    let mut m = Hmac::<Sha256>::new_from_slice(label_key).expect("HMAC takes any key length");
    m.update(b"dest");
    m.update(&[direction]);
    m.update(&epoch.to_be_bytes());
    m.finalize().into_bytes()[..16].try_into().unwrap()
}

/// The epochs a recipient indexes for a contact: 25 before its current hour to 1 after,
/// inclusive (27), saturating and listed once near zero.
pub fn indexed_epochs(now_ms: u64) -> Vec<u64> {
    let now = epoch_of(now_ms);
    let (lo, hi) = (
        now.saturating_sub(HOURS_BACK),
        now.saturating_add(HOURS_AHEAD),
    );
    (lo..=hi).collect()
}
