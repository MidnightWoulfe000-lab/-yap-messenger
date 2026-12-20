//! The send side: offers, wants, the forwarding snapshot, heads and chunks out, credits and
//! pacing (specification 1.5, 1.7, 5.2).

use crate::FlareId;
use crate::engine::*;
use crate::frames::{self, Frame, OfferEntry, OfferId};
use crate::host::*;
use crate::limits::*;
use rand::{CryptoRng, Rng};

impl<R: Rng + CryptoRng> Engine<R> {
    /// Queue a control frame (offer, want, stop) for the link. It goes out ahead of data frames
    /// as soon as a credit is free. A link whose backlog overflows is closed.
    pub(crate) fn queue_control(&mut self, link: LinkId, frame: Frame) {
        let over = match self.links.get_mut(&link) {
            Some(l) if !l.closing => {
                l.out_queue.push_back(frame.encode());
                l.out_queue.len() > LINK_OUT_QUEUE_MAX
            }
            _ => false,
        };
        if over {
            self.close_link(link, CloseReason::Backlog);
        }
    }

    fn emit_send(
        &mut self,
        link: LinkId,
        frame: Vec<u8>,
        tag: Option<(OfferId, u8, FlareId)>,
        data: bool,
    ) {
        let frame_id = self.next_frame;
        self.next_frame += 1;
        let now = self.now.mono_ms;
        if let Some(l) = self.links.get_mut(&link) {
            l.credits -= 1;
            l.outstanding.insert(
                frame_id,
                Outstanding {
                    sent_mono: now,
                    data,
                    tag,
                },
            );
        }
        self.out.push(Action::Send {
            link,
            frame_id,
            tag: tag.map(|(o, e, _)| (o, e)),
            frame,
        });
    }

    /// The sender's side of `FLARE_WANT`.
    pub(crate) fn on_want(&mut self, link: LinkId, offer: OfferId, status: u8, map: u32) {
        let now = self.now.mono_ms;
        let matching = self
            .links
            .get(&link)
            .and_then(|l| l.out_offer.as_ref())
            .is_some_and(|o| o.id == offer);
        if status > frames::WANT_PARTIAL {
            // Unknown status, in any state: ignore it, treat the offer as busy, strike.
            if matching {
                self.settle_busy(link, now);
            }
            self.strike(link);
            return;
        }
        if !matching {
            // An offer we did not send, or one already answered.
            return;
        }
        let count = self.links[&link]
            .out_offer
            .as_ref()
            .map_or(0, |o| o.entries.len());
        if status != frames::WANT_BUSY && u64::from(map) >> count != 0 {
            // A bit at or above the count: drop the answer, the offer stays unsettled.
            self.strike(link);
            return;
        }
        let o = {
            let l = self.links.get_mut(&link).expect("link");
            let o = l.out_offer.take().expect("matching offer");
            l.next_offer_at = l.next_offer_at.max(o.sent_mono + OFFER_MIN_GAP_MS);
            o
        };
        if status == frames::WANT_BUSY {
            for f in &o.entries {
                self.fwd.busy(f, link, now);
            }
            return;
        }
        for (i, f) in o.entries.iter().enumerate() {
            if map & (1 << i) != 0 {
                self.fwd.settle(f, link);
                if let Some(l) = self.links.get_mut(&link) {
                    l.jobs.push_back(SendJob {
                        offer,
                        entry: i as u8,
                        flare: *f,
                        next: 0,
                    });
                }
            } else if status == frames::WANT_ANSWERED {
                // Declined and settled: never offered again on this link.
                self.fwd.settle(f, link);
            } else {
                // Possibly only deferred: retried with the busy back-off, at most three times.
                self.fwd.busy(f, link, now);
            }
        }
    }

    fn settle_busy(&mut self, link: LinkId, now: u64) {
        if let Some(o) = self.links.get_mut(&link).and_then(|l| l.out_offer.take()) {
            for f in &o.entries {
                self.fwd.busy(f, link, now);
            }
        }
    }

    /// `FLARE_STOP` from the peer for an entry we are sending: stop, and cancel its queued frames.
    pub(crate) fn on_stop(&mut self, link: LinkId, offer: OfferId, entry: u8) {
        // Frames already handed to the host but not yet reported are cancelled too.
        let found = match self.links.get_mut(&link) {
            Some(l) => {
                let before = l.jobs.len();
                l.jobs.retain(|j| !(j.offer == offer && j.entry == entry));
                l.jobs.len() != before
                    || l.outstanding
                        .values()
                        .any(|o| matches!(o.tag, Some((of, en, _)) if of == offer && en == entry))
            }
            None => false,
        };
        if found {
            self.out.push(Action::CancelEntry { link, offer, entry });
        }
    }

    /// Hiding, expiry or deletion of a flare: stop sending it on every link.
    pub(crate) fn cancel_jobs_for(&mut self, flare: &FlareId) {
        let mut cancel: Vec<(LinkId, OfferId, u8)> = Vec::new();
        for (id, l) in self.links.iter_mut() {
            l.jobs.retain(|j| {
                if &j.flare == flare {
                    if !cancel.contains(&(*id, j.offer, j.entry)) {
                        cancel.push((*id, j.offer, j.entry));
                    }
                    false
                } else {
                    true
                }
            });
            for o in l.outstanding.values() {
                if let Some((of, en, f)) = o.tag
                    && &f == flare
                    && !cancel.contains(&(*id, of, en))
                {
                    cancel.push((*id, of, en));
                }
            }
        }
        for (link, offer, entry) in cancel {
            self.out.push(Action::CancelEntry { link, offer, entry });
        }
    }

    /// An offer that got no `FLARE_WANT` in 10 seconds marks the link "no Flare"; one probe offer
    /// goes again 60 seconds later, then every 60 seconds while there is something to offer.
    pub(crate) fn offer_timeout(&mut self, link: LinkId) {
        let now = self.now.mono_ms;
        let late = self
            .links
            .get(&link)
            .and_then(|l| l.out_offer.as_ref())
            .is_some_and(|o| now.saturating_sub(o.sent_mono) >= OFFER_ANSWER_WAIT_MS);
        if !late {
            return;
        }
        let o = {
            let l = self.links.get_mut(&link).expect("link");
            l.no_flare = true;
            l.next_offer_at = now + PROBE_INTERVAL_MS;
            l.out_offer.take().expect("late offer")
        };
        for f in &o.entries {
            self.fwd.unanswered(f, link);
        }
    }

    pub(crate) fn pump_all(&mut self) {
        let ids: Vec<LinkId> = self.links.keys().copied().collect();
        for id in ids {
            self.pump_link(id);
        }
    }

    fn pump_link(&mut self, id: LinkId) {
        let now = self.now.mono_ms;
        // 1. A new offer, if the link is free for one.
        let can_offer = self.nearby_running
            && self
                .links
                .get(&id)
                .is_some_and(|l| !l.closing && l.out_offer.is_none() && now >= l.next_offer_at);
        if can_offer {
            let cands: Vec<FlareId> = self
                .fwd
                .candidates(id, now, OFFER_SEND_ENTRIES)
                .into_iter()
                .filter(|f| self.store.contains(f))
                .collect();
            if !cands.is_empty() {
                let mut oid: OfferId = [0u8; 8];
                self.rng.fill(&mut oid);
                let entries: Vec<OfferEntry> = cands
                    .iter()
                    .map(|f| OfferEntry {
                        id: *f,
                        size: self.store.get(f).expect("held").header.media_size,
                    })
                    .collect();
                for f in &cands {
                    self.fwd.mark_out(f, id);
                }
                if let Some(l) = self.links.get_mut(&id) {
                    l.out_offer = Some(OutOffer {
                        id: oid,
                        entries: cands,
                        sent_mono: now,
                    });
                    l.next_offer_at = now + OFFER_MIN_GAP_MS;
                }
                self.queue_control(
                    id,
                    Frame::Offer {
                        offer: oid,
                        entries,
                    },
                );
            }
        }
        // 2. Send what credits allow: control frames first, then data, one entry at a time.
        loop {
            let (closing, credits) = match self.links.get(&id) {
                Some(l) => (l.closing, l.credits),
                None => return,
            };
            if closing || credits == 0 {
                return;
            }
            let ctl = self
                .links
                .get_mut(&id)
                .and_then(|l| l.out_queue.pop_front());
            if let Some(frame) = ctl {
                self.emit_send(id, frame, None, false);
                continue;
            }
            if !self.nearby_running {
                return;
            }
            if self.links.get(&id).is_some_and(|l| now < l.pace_until) {
                return;
            }
            match self.next_data_frame(id) {
                Some((frame, tag)) => self.emit_send(id, frame, Some(tag), true),
                None => return,
            }
        }
    }

    /// The next head or chunk of the first job. Generated only when a credit is free, so a
    /// `FLARE_STOP` that has arrived is always seen before another chunk is produced.
    fn next_data_frame(&mut self, id: LinkId) -> Option<(Vec<u8>, (OfferId, u8, FlareId))> {
        loop {
            let (offer, entry, flare, next) = {
                let j = self.links.get(&id)?.jobs.front()?;
                (j.offer, j.entry, j.flare, j.next)
            };
            let Some(held) = self.store.get(&flare) else {
                // Hidden, expired or deleted since it was wanted.
                self.links.get_mut(&id)?.jobs.pop_front();
                self.out.push(Action::CancelEntry {
                    link: id,
                    offer,
                    entry,
                });
                continue;
            };
            let count = frames::chunk_count(held.header.media_size);
            let frame = if next == 0 {
                Frame::Head {
                    offer,
                    entry,
                    header: held.header_bytes,
                    signature: held.signature,
                }
            } else {
                let k = next - 1;
                let start = k * CHUNK_SIZE;
                let len = frames::chunk_len(held.header.media_size, k);
                Frame::Chunk {
                    offer,
                    entry,
                    index: k as u8,
                    data: held.media[start..start + len].to_vec(),
                }
            };
            let bytes = frame.encode();
            let l = self.links.get_mut(&id)?;
            let j = l.jobs.front_mut()?;
            j.next += 1;
            if j.next > count {
                l.jobs.pop_front();
            }
            return Some((bytes, (offer, entry, flare)));
        }
    }
}
