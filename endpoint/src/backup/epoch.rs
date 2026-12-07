//! The device epoch (spec section 8).
//!
//! The epoch is a time-ordered label, not a global counter and not a rollback authority. The
//! first phone has epoch 0. A restore sets
//! `max(backup.device_epoch + 1, floor(effective_time_ms / 1000))`, with the addition checked.
//! Each receiver keeps, per contact (and, in stage 3, per group member), the highest epoch it has
//! accepted and the digest of the notice that set it, and judges every notice by [`judge`].
use std::fmt;

/// How far ahead of a receiver's working time (in seconds) an epoch may be and still be accepted:
/// two days. Beyond it a notice is held, not applied.
pub const AHEAD_S: u64 = 172_800;

#[derive(Debug, PartialEq, Eq)]
pub struct Overflow;

impl fmt::Display for Overflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("This backup cannot be restored: its epoch cannot rise any further.")
    }
}

impl std::error::Error for Overflow {}

/// The epoch a restored phone takes. Never less than the backup's epoch plus one. A backup whose
/// epoch is `u64::MAX` cannot be restored.
pub fn restored(backup_epoch: u64, effective_time_ms: u64) -> Result<u64, Overflow> {
    let next = backup_epoch.checked_add(1).ok_or(Overflow)?;
    Ok(next.max(effective_time_ms / 1000))
}

/// What a receiver has recorded for a contact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub epoch: u64,
    pub digest: [u8; 32],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Greater than anything seen, and not more than two days ahead of the receiver.
    Accept,
    /// An exact repeat of the notice that set the epoch (same epoch, same digest): answer with
    /// the stored reply, at most once an hour.
    Repeat,
    /// Lower than the epoch seen. Refused without effect.
    Lower,
    /// The same epoch with a different digest. To be shown only after the signature has verified.
    Conflict,
    /// More than two days ahead. Held, not applied.
    Future,
    /// An epoch of 0, which no restore ever makes.
    Zero,
}

/// `now_s` is the receiver's working time in whole seconds.
pub fn judge(epoch: u64, digest: &[u8; 32], seen: Option<&Seen>, now_s: u64) -> Verdict {
    if epoch == 0 {
        return Verdict::Zero;
    }
    if let Some(s) = seen {
        if epoch < s.epoch {
            return Verdict::Lower;
        }
        if epoch == s.epoch {
            return if s.digest == *digest {
                Verdict::Repeat
            } else {
                Verdict::Conflict
            };
        }
    }
    if epoch > now_s.saturating_add(AHEAD_S) {
        return Verdict::Future;
    }
    Verdict::Accept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restore_takes_the_later_of_backup_plus_one_and_the_clock() {
        // A phone with a sound clock: the time in seconds wins.
        assert_eq!(restored(5, 1_800_000_000_000), Ok(1_800_000_000));
        // A clock set far in the past: the backup's epoch plus one is the floor.
        assert_eq!(restored(1_800_000_000, 1_000), Ok(1_800_000_001));
        assert_eq!(restored(0, 0), Ok(1));
        // Not rising from a stale backup under an arbitrary clock is the stated limit: no
        // universal ordering is claimed (spec 8), only the floor.
        assert_eq!(restored(10, 5_000), Ok(11));
    }

    #[test]
    fn the_epoch_cannot_overflow() {
        assert_eq!(restored(u64::MAX, 0), Err(Overflow));
        assert_eq!(restored(u64::MAX - 1, 0), Ok(u64::MAX));
    }

    #[test]
    fn judging_a_notice() {
        let d = [1u8; 32];
        let e = [2u8; 32];
        let seen = Seen {
            epoch: 100,
            digest: d,
        };
        let now = 1_000;
        assert_eq!(judge(101, &e, Some(&seen), now), Verdict::Accept);
        assert_eq!(judge(100, &d, Some(&seen), now), Verdict::Repeat);
        assert_eq!(judge(100, &e, Some(&seen), now), Verdict::Conflict);
        assert_eq!(judge(99, &e, Some(&seen), now), Verdict::Lower);
        assert_eq!(judge(99, &d, Some(&seen), now), Verdict::Lower);
        assert_eq!(judge(0, &e, None, now), Verdict::Zero);
        assert_eq!(judge(1, &e, None, now), Verdict::Accept);
        // The two-day bound is inclusive.
        assert_eq!(judge(now + AHEAD_S, &e, None, now), Verdict::Accept);
        assert_eq!(judge(now + AHEAD_S + 1, &e, None, now), Verdict::Future);
        // A future epoch is judged against what was seen first.
        assert_eq!(
            judge(
                now + AHEAD_S + 1,
                &e,
                Some(&Seen {
                    epoch: now + AHEAD_S + 5,
                    digest: d
                }),
                now
            ),
            Verdict::Lower
        );
    }

    #[test]
    fn two_restores_in_one_second_can_share_an_epoch() {
        // The limit stated in spec 8: equal epochs are a per-receiver conflict, not a winner.
        let a = restored(3, 1_800_000_000_500).unwrap();
        let b = restored(3, 1_800_000_000_900).unwrap();
        assert_eq!(a, b);
    }
}
