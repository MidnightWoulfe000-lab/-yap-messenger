//! Rates, the passing-on budget and the forwarding snapshot queue (specification 1.7).
//!
//! * [`RateWindow`]: a sliding 60-second count, used for the per-link cap (40 a minute), the
//!   phone-wide new-ID quota (120 a minute), the own posting limit (2 a minute) and the passing-on
//!   budget (40 a minute).
//! * [`Forwarder`]: the queue of flares eligible for forwarding. Each entry holds a **snapshot**
//!   of the links open when it was queued, minus the link it came from. The set never grows.
//!   Link handles are never reused, so a link that closes and reopens is a new link and gets
//!   nothing. Offers go newest first by local receipt time, never by `posted at`.

use crate::FlareId;
use crate::limits::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Debug)]
pub struct RateWindow {
    limit: usize,
    stamps: VecDeque<u64>,
}

impl RateWindow {
    pub fn new(limit: usize) -> Self {
        RateWindow {
            limit,
            stamps: VecDeque::new(),
        }
    }

    fn prune(&mut self, now: u64) {
        while let Some(&t) = self.stamps.front() {
            if now.saturating_sub(t) >= RATE_WINDOW_MS {
                self.stamps.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn used(&mut self, now: u64) -> usize {
        self.prune(now);
        self.stamps.len()
    }

    pub fn has_room(&mut self, now: u64) -> bool {
        self.used(now) < self.limit
    }

    /// Charge one. Does not check the limit: call [`RateWindow::has_room`] first.
    pub fn charge(&mut self, now: u64) {
        self.prune(now);
        self.stamps.push_back(now);
    }

    /// Give one charge back (the entry that made it was replaced).
    pub fn refund(&mut self, stamp: u64) {
        if let Some(i) = self.stamps.iter().position(|&t| t == stamp) {
            self.stamps.remove(i);
        }
    }

    pub fn clear(&mut self) {
        self.stamps.clear();
    }
}

/// What a link's offer answer did to one flare on that link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkFwd {
    /// Eligible to be offered once `not_before` has passed; `busy` answers so far.
    Pending { not_before: u64, busy: u8 },
    /// In an offer awaiting its answer (`busy` answers so far).
    Out { busy: u8 },
    /// Wanted, declined, or given up: never offered again on this link.
    Settled,
}

#[derive(Debug)]
pub struct FwdEntry {
    pub flare: FlareId,
    pub receipt_mono: u64,
    pub enqueued_mono: u64,
    pub offered_any: bool,
    charged_at: u64,
    pub links: BTreeMap<u64, LinkFwd>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Enqueue {
    Queued,
    /// The budget was full; the oldest never-offered entry was dropped from forwarding for it.
    Replaced(FlareId),
    /// The budget was full and nothing could be replaced: not forwarded (still viewable).
    OverBudget,
    /// No link in the snapshot: nothing to forward to. Not charged.
    NoLinks,
}

#[derive(Debug)]
pub struct Forwarder {
    entries: Vec<FwdEntry>,
    budget: RateWindow,
}

impl Default for Forwarder {
    fn default() -> Self {
        Self::new(BUDGET_PER_MIN)
    }
}

impl Forwarder {
    pub fn new(budget_per_min: usize) -> Self {
        Forwarder {
            entries: Vec::new(),
            budget: RateWindow::new(budget_per_min),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, flare: &FlareId) -> bool {
        self.entries.iter().any(|e| &e.flare == flare)
    }

    pub fn entry(&self, flare: &FlareId) -> Option<&FwdEntry> {
        self.entries.iter().find(|e| &e.flare == flare)
    }

    /// Queue a flare. The budget is charged once per flare here (not per link) and includes the
    /// phone's own posts. When the minute's 40 are used, the newest flare takes the place of the
    /// oldest one that has not yet been offered to anyone; if there is none, it is not forwarded.
    pub fn enqueue(
        &mut self,
        flare: FlareId,
        receipt_mono: u64,
        now: u64,
        snapshot: &BTreeSet<u64>,
    ) -> Enqueue {
        if snapshot.is_empty() {
            return Enqueue::NoLinks;
        }
        let mk = |charged_at: u64| FwdEntry {
            flare,
            receipt_mono,
            enqueued_mono: now,
            offered_any: false,
            charged_at,
            links: snapshot
                .iter()
                .map(|l| {
                    (
                        *l,
                        LinkFwd::Pending {
                            not_before: 0,
                            busy: 0,
                        },
                    )
                })
                .collect(),
        };
        if self.budget.has_room(now) {
            self.budget.charge(now);
            self.entries.push(mk(now));
            return Enqueue::Queued;
        }
        let victim = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                !e.offered_any && e.links.values().all(|s| !matches!(s, LinkFwd::Out { .. }))
            })
            .min_by_key(|(_, e)| e.receipt_mono)
            .map(|(i, _)| i);
        match victim {
            Some(i) => {
                let old = self.entries.remove(i);
                self.budget.refund(old.charged_at);
                self.budget.charge(now);
                self.entries.push(mk(now));
                Enqueue::Replaced(old.flare)
            }
            None => Enqueue::OverBudget,
        }
    }

    /// Up to `max` flares eligible to be offered on `link` now, newest local receipt first.
    pub fn candidates(&self, link: u64, now: u64, max: usize) -> Vec<FlareId> {
        let mut v: Vec<(u64, FlareId)> = self
            .entries
            .iter()
            .filter(|e| {
                matches!(
                    e.links.get(&link),
                    Some(LinkFwd::Pending { not_before, .. }) if *not_before <= now
                )
            })
            .map(|e| (e.receipt_mono, e.flare))
            .collect();
        v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        v.into_iter().take(max).map(|(_, f)| f).collect()
    }

    fn slot(&mut self, flare: &FlareId, link: u64) -> Option<&mut LinkFwd> {
        self.entries
            .iter_mut()
            .find(|e| &e.flare == flare)
            .and_then(|e| e.links.get_mut(&link))
    }

    pub fn mark_out(&mut self, flare: &FlareId, link: u64) {
        if let Some(e) = self.entries.iter_mut().find(|e| &e.flare == flare) {
            e.offered_any = true;
            if let Some(s) = e.links.get_mut(&link) {
                let busy = match s {
                    LinkFwd::Pending { busy, .. } => *busy,
                    _ => 0,
                };
                *s = LinkFwd::Out { busy };
            }
        }
    }

    /// Wanted, declined, or an offer for it that cannot be repeated.
    pub fn settle(&mut self, flare: &FlareId, link: u64) {
        if let Some(s) = self.slot(flare, link) {
            *s = LinkFwd::Settled;
        }
    }

    /// An offer that got no answer: the entry is eligible again at once, with no busy count.
    pub fn unanswered(&mut self, flare: &FlareId, link: u64) {
        if let Some(s) = self.slot(flare, link)
            && let LinkFwd::Out { busy } = *s
        {
            *s = LinkFwd::Pending {
                not_before: 0,
                busy,
            };
        }
    }

    /// A busy answer (or a deferred bit): back off 5 seconds, doubling to at most 60, and give up
    /// on the link after 3 such answers.
    pub fn busy(&mut self, flare: &FlareId, link: u64, now: u64) {
        let prior = match self.entry(flare).and_then(|e| e.links.get(&link)) {
            Some(LinkFwd::Out { busy }) => *busy,
            Some(LinkFwd::Pending { busy, .. }) => *busy,
            _ => return,
        };
        let busy = prior + 1;
        let new = if busy >= BUSY_MAX_ANSWERS {
            LinkFwd::Settled
        } else {
            let wait = (BUSY_BACKOFF_START_MS << (busy - 1)).min(BUSY_BACKOFF_MAX_MS);
            LinkFwd::Pending {
                not_before: now + wait,
                busy,
            }
        };
        if let Some(s) = self.slot(flare, link) {
            *s = new;
        }
    }

    /// A link closed: it leaves every snapshot.
    pub fn link_closed(&mut self, link: u64) {
        for e in &mut self.entries {
            e.links.remove(&link);
        }
        self.entries.retain(|e| !e.links.is_empty());
    }

    pub fn remove(&mut self, flare: &FlareId) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| &e.flare != flare);
        self.entries.len() != before
    }

    /// Drop entries that are finished: every link settled, or 60 seconds in the queue without
    /// ever being offered. They stay viewable; only forwarding ends.
    pub fn expire(&mut self, now: u64) {
        self.entries.retain(|e| {
            let live = e.links.values().any(|s| !matches!(s, LinkFwd::Settled));
            let stale =
                !e.offered_any && now.saturating_sub(e.enqueued_mono) >= FORWARD_QUEUE_WAIT_MS;
            live && !stale
        });
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.budget.clear();
    }
}
