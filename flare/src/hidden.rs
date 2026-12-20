//! The hidden-poster list (specification 1.8). Throwaway public keys and times only.
//!
//! A hide lasts 6 hours from the moment of hiding (owner, Q5), at most 256 are kept, and when the
//! list is full the entry hidden longest ago is dropped (owner-approved). In a running process
//! every hide ends on a monotonic deadline. The saved list records the boot count, the monotonic
//! time of the save and, for each entry, the remaining monotonic time and the wall-clock end. After
//! a reboot only the wall clock survives: the entry ends at its saved wall-clock end, clamped to at
//! most 6 hours from loading (owner decision, 20 December 2026: a changed clock can end a hide a
//! little early or late).

use crate::PubKey;
use crate::host::Clock;
use crate::limits::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedHidden {
    pub key: PubKey,
    /// Remaining monotonic time at the save.
    pub remaining_mono_ms: u64,
    /// Wall-clock time the hide ends.
    pub end_wall_ms: u64,
}

/// What the host stores (private storage, excluded from backup) and sends back at start.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HiddenList {
    pub boot_count: u32,
    pub saved_mono_ms: u64,
    /// Oldest hide first.
    pub entries: Vec<SavedHidden>,
}

#[derive(Clone, Debug)]
struct Live {
    key: PubKey,
    deadline_mono: u64,
}

#[derive(Debug, Default)]
pub struct HiddenPosters {
    live: Vec<Live>,
    boot_count: u32,
}

impl HiddenPosters {
    pub fn new(boot_count: u32) -> Self {
        HiddenPosters {
            live: Vec::new(),
            boot_count,
        }
    }

    pub fn len(&self) -> usize {
        self.live.len()
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    /// Drop entries past their 6 hours. Returns whether anything changed.
    pub fn expire(&mut self, now: Clock) -> bool {
        let before = self.live.len();
        self.live.retain(|e| now.mono_ms < e.deadline_mono);
        self.live.len() != before
    }

    pub fn is_hidden(&self, key: &PubKey, now: Clock) -> bool {
        self.live
            .iter()
            .any(|e| &e.key == key && now.mono_ms < e.deadline_mono)
    }

    /// Hide a poster for 6 hours from now. A repeat refreshes the deadline. When 256 are held the
    /// entry hidden longest ago is dropped.
    pub fn hide(&mut self, key: PubKey, now: Clock) {
        self.expire(now);
        self.live.retain(|e| e.key != key);
        if self.live.len() >= HIDDEN_MAX {
            self.live.remove(0);
        }
        self.live.push(Live {
            key,
            deadline_mono: now.mono_ms + HIDDEN_LIFETIME_MS,
        });
    }

    pub fn clear(&mut self) {
        self.live.clear();
    }

    /// The list to store, for the current moment.
    pub fn to_save(&self, now: Clock) -> HiddenList {
        HiddenList {
            boot_count: self.boot_count,
            saved_mono_ms: now.mono_ms,
            entries: self
                .live
                .iter()
                .filter(|e| now.mono_ms < e.deadline_mono)
                .map(|e| {
                    let remaining = e.deadline_mono - now.mono_ms;
                    SavedHidden {
                        key: e.key,
                        remaining_mono_ms: remaining,
                        end_wall_ms: now.wall_ms.saturating_add(remaining),
                    }
                })
                .collect(),
        }
    }

    /// Replace the list from a stored copy (at start). Entries past 6 hours are dropped.
    ///
    /// Same boot and the monotonic clock has not gone backwards: the remaining time is the saved
    /// remaining time less the monotonic time since the save, so the hide ends exactly 6 hours
    /// from the hide whatever the wall clock did. Otherwise (a reboot): the saved wall-clock end,
    /// clamped to at most 6 hours from now.
    pub fn load(&mut self, list: &HiddenList, now: Clock) {
        self.live.clear();
        let same_boot = list.boot_count == self.boot_count && now.mono_ms >= list.saved_mono_ms;
        for e in list.entries.iter().take(HIDDEN_MAX) {
            let remaining = if same_boot {
                e.remaining_mono_ms
                    .saturating_sub(now.mono_ms - list.saved_mono_ms)
            } else {
                e.end_wall_ms.saturating_sub(now.wall_ms)
            };
            let remaining = remaining.min(HIDDEN_LIFETIME_MS);
            if remaining == 0 {
                continue;
            }
            self.live.push(Live {
                key: e.key,
                deadline_mono: now.mono_ms + remaining,
            });
        }
    }
}
