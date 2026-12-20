//! The in-memory held-media store (specification 1.8).
//!
//! A complete flare's media is held in memory, keyed by flare ID, for viewing and forwarding. The
//! cap is passed in (the lower of 195 MiB and a quarter of the app's heap, see
//! [`crate::limits::store_cap_for_heap`]) and counted in bytes. If full, the oldest flare not
//! currently being sent is deleted first; never a flare mid-transfer. Nothing here touches a file.

use crate::header::Header;
use crate::{FlareId, PubKey};
use std::collections::HashMap;

#[derive(Debug)]
pub struct Held {
    pub header: Header,
    pub header_bytes: [u8; 86],
    pub signature: [u8; 64],
    pub media: Vec<u8>,
    pub received_mono: u64,
    /// The link it came from (never offered back to it), or `None` for an own post.
    pub origin: Option<u64>,
    pub own: bool,
}

#[derive(Debug)]
pub struct HeldStore {
    cap: usize,
    used: usize,
    map: HashMap<FlareId, Held>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InsertError {
    /// Even after deleting every flare that may be deleted, it does not fit.
    TooBig,
}

impl HeldStore {
    pub fn new(cap: usize) -> Self {
        HeldStore {
            cap,
            used: 0,
            map: HashMap::new(),
        }
    }

    pub fn cap(&self) -> usize {
        self.cap
    }

    pub fn used(&self) -> usize {
        self.used
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn get(&self, id: &FlareId) -> Option<&Held> {
        self.map.get(id)
    }

    pub fn contains(&self, id: &FlareId) -> bool {
        self.map.contains_key(id)
    }

    pub fn ids(&self) -> Vec<FlareId> {
        self.map.keys().copied().collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&FlareId, &Held)> {
        self.map.iter()
    }

    /// Insert, first deleting the oldest flares for which `may_evict` is true until it fits.
    /// Returns the evicted IDs, oldest first. On `TooBig` nothing is evicted or inserted.
    /// `extra_used` is media held elsewhere that counts against the cap (a copy still held by a
    /// wedged inspector call, for example).
    pub fn insert(
        &mut self,
        id: FlareId,
        held: Held,
        extra_used: usize,
        may_evict: impl Fn(&FlareId) -> bool,
    ) -> Result<Vec<FlareId>, InsertError> {
        let need = held.media.len();
        if need + extra_used > self.cap {
            return Err(InsertError::TooBig);
        }
        let mut order: Vec<(u64, FlareId, usize)> = self
            .map
            .iter()
            .filter(|(k, _)| may_evict(k))
            .map(|(k, v)| (v.received_mono, *k, v.media.len()))
            .collect();
        order.sort();
        let mut free = self.cap - (self.used + extra_used).min(self.cap);
        let mut evict = Vec::new();
        for (_, k, len) in order {
            if free >= need {
                break;
            }
            free += len;
            evict.push(k);
        }
        if free < need {
            return Err(InsertError::TooBig);
        }
        for k in &evict {
            self.remove(k);
        }
        self.used += need;
        self.map.insert(id, held);
        Ok(evict)
    }

    pub fn remove(&mut self, id: &FlareId) -> Option<Held> {
        let h = self.map.remove(id)?;
        self.used -= h.media.len();
        Some(h)
    }

    /// Remove and return the IDs of flares whose 20 minutes are up.
    pub fn expired(&self, now_mono: u64, hold_ms: u64) -> Vec<FlareId> {
        self.map
            .iter()
            .filter(|(_, h)| now_mono.saturating_sub(h.received_mono) >= hold_ms)
            .map(|(k, _)| *k)
            .collect()
    }

    pub fn by_poster(&self, key: &PubKey) -> Vec<FlareId> {
        self.map
            .iter()
            .filter(|(_, h)| &h.header.public_key == key)
            .map(|(k, _)| *k)
            .collect()
    }

    pub fn drain(&mut self) -> Vec<FlareId> {
        let ids = self.ids();
        self.map.clear();
        self.used = 0;
        ids
    }
}
