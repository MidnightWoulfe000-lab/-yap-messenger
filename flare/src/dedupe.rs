//! The dedupe table (specification 1.8). In memory only.
//!
//! Three states: *reserved* (created at the `FLARE_WANT`, or when an own post is made), *received*
//! and *hidden*. Retention is 25 minutes from creation on the monotonic clock, so a wall-clock
//! change cannot shorten it. **No unexpired entry is ever evicted**: when the table is full, it
//! refuses new entries and the engine answers busy.

use crate::limits::*;
use crate::{FlareId, frames::OfferId};
use std::collections::HashMap;

/// Who holds a reservation: a link's offer entry, or the phone's own post.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Link {
        link: u64,
        offer: OfferId,
        entry: u8,
    },
    Own {
        post_ref: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Reserved(Owner),
    Received,
    Hidden,
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub state: State,
    pub created_mono: u64,
}

#[derive(Debug, Default)]
pub struct DedupeTable {
    map: HashMap<FlareId, Entry>,
    capacity: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

impl DedupeTable {
    pub fn new() -> Self {
        Self::with_capacity(DEDUPE_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        DedupeTable {
            map: HashMap::new(),
            capacity,
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn get(&self, id: &FlareId) -> Option<&Entry> {
        self.map.get(id)
    }

    pub fn state(&self, id: &FlareId) -> Option<State> {
        self.map.get(id).map(|e| e.state)
    }

    /// Remove received and hidden entries older than the retention. Reserved entries are removed
    /// only by their owner's release.
    pub fn purge(&mut self, now_mono: u64) {
        self.map.retain(|_, e| match e.state {
            State::Reserved(_) => true,
            // Kept through exactly 25 minutes: a copy whose age is exactly 20 minutes still
            // passes the age rule, and 25 minutes from first sighting is its last moment.
            _ => now_mono.saturating_sub(e.created_mono) <= DEDUPE_RETAIN_MS,
        });
    }

    /// Is there room for a new entry? Purges expired entries first; never evicts a live one.
    pub fn has_room(&mut self, now_mono: u64) -> bool {
        self.purge(now_mono);
        self.map.len() < self.capacity
    }

    /// Create a new reserved entry. Fails if the ID is already present or the table is full.
    pub fn reserve(&mut self, id: FlareId, owner: Owner, now_mono: u64) -> Result<(), Full> {
        if self.map.contains_key(&id) || !self.has_room(now_mono) {
            return Err(Full);
        }
        self.map.insert(
            id,
            Entry {
                state: State::Reserved(owner),
                created_mono: now_mono,
            },
        );
        Ok(())
    }

    /// Reserved to received. The creation time is kept: retention counts from first sighting.
    pub fn mark_received(&mut self, id: &FlareId) {
        if let Some(e) = self.map.get_mut(id) {
            e.state = State::Received;
        }
    }

    /// Mark hidden, creating the entry (with `now_mono`) if there is none and there is room.
    /// A *received* entry keeps its original creation time.
    pub fn mark_hidden(&mut self, id: FlareId, now_mono: u64) {
        if let Some(e) = self.map.get_mut(&id) {
            e.state = State::Hidden;
        } else if self.has_room(now_mono) {
            self.map.insert(
                id,
                Entry {
                    state: State::Hidden,
                    created_mono: now_mono,
                },
            );
        }
    }

    /// Delete a reserved entry (on any failure, timeout, refusal or link closure) so the flare can
    /// be wanted again. Entries in other states are untouched.
    pub fn release_reserved(&mut self, id: &FlareId) {
        if matches!(self.map.get(id).map(|e| e.state), Some(State::Reserved(_))) {
            self.map.remove(id);
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }
}
