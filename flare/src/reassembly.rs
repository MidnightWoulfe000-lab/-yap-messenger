//! The receive side: offers, reservations, heads, chunks and the refusal state machine
//! (specification 1.5 and 1.6).

use crate::FlareId;
use crate::dedupe::{Owner, State};
use crate::engine::*;
use crate::frames::{self, Frame, FrameError, OfferEntry, OfferId};
use crate::header::{self, Header};
use crate::host::*;
use crate::limits::*;
use crate::media;
use rand::{CryptoRng, Rng};

enum HeadVerdict {
    Accept(Box<HeadData>),
    Refuse {
        strike: bool,
        reason: u8,
        record_hidden: bool,
    },
}

impl<R: Rng + CryptoRng> Engine<R> {
    pub(crate) fn on_frame(&mut self, link: LinkId, frame_type: u8, bytes: Vec<u8>) {
        match self.links.get(&link) {
            Some(l) if !l.closing => {}
            _ => return,
        }
        // Nearby mode inactive: types 32 to 36 are dropped without an answer and without closing
        // the link (the gate has already charged them).
        if !self.nearby_running || !frames::is_flare_type(frame_type) {
            return;
        }
        let frame = match frames::parse(frame_type, &bytes) {
            Ok(f) => f,
            Err(FrameError::Length) => {
                self.close_link(link, CloseReason::Framing);
                return;
            }
            Err(FrameError::Malformed) => {
                self.strike(link);
                return;
            }
            Err(FrameError::Type) => return,
        };
        let now = self.now.mono_ms;
        if let Some(l) = self.links.get_mut(&link) {
            // Receiving any Flare frame clears the "no Flare" mark.
            if l.no_flare {
                l.no_flare = false;
                l.next_offer_at = l.next_offer_at.min(now);
            }
        }
        match frame {
            Frame::Offer { offer, entries } => self.on_offer(link, offer, &entries),
            Frame::Want { offer, status, map } => self.on_want(link, offer, status, map),
            Frame::Head {
                offer,
                entry,
                header,
                signature,
            } => self.on_head(link, offer, entry, header, signature),
            Frame::Chunk {
                offer,
                entry,
                index,
                data,
            } => self.on_chunk(link, offer, entry, index, data),
            Frame::Stop { offer, entry, .. } => self.on_stop(link, offer, entry),
        }
    }

    /// One engine step, no waiting: decide an outcome for every entry, create the reservations
    /// of the selected ones in the same step, and answer with one `FLARE_WANT`.
    fn on_offer(&mut self, link: LinkId, offer: OfferId, entries: &[OfferEntry]) {
        let now = self.now.mono_ms;
        let mut map = 0u32;
        let (mut selected, mut deferred) = (0usize, 0usize);
        let mut seen: Vec<FlareId> = Vec::with_capacity(entries.len());
        for (i, e) in entries.iter().enumerate() {
            let dup_in_offer = seen.contains(&e.id);
            seen.push(e.id);
            let state = self.dedupe.state(&e.id);
            let failed_here = self
                .links
                .get(&link)
                .is_some_and(|l| l.failed.contains(&e.id));
            // Declined (bit 0, settled).
            if dup_in_offer
                || matches!(state, Some(State::Received | State::Hidden))
                || e.size == 0
                || e.size > MAX_CLIP
                || failed_here
            {
                continue;
            }
            // Deferred (bit 0; answer busy or partial): reserved by another owner.
            if matches!(state, Some(State::Reserved(_))) {
                deferred += 1;
                continue;
            }
            let room = {
                let reserved_bytes = self.reserved_bytes();
                let paused = self.paused;
                let slots = self.reservations.len();
                let l = self.links.get_mut(&link).expect("link checked by caller");
                !paused
                    && l.quota.has_room(now)
                    && slots < SLOTS_PHONE
                    && reserved_bytes + u64::from(e.size) <= RESERVED_BYTES_PHONE
                    && l.recv.len() < SLOTS_LINK
            } && self.new_id_quota.has_room(now)
                && self.dedupe.has_room(now);
            if !room {
                deferred += 1;
                continue;
            }
            // Selected: the reservation exists from this step, with its owner.
            let owner = Owner::Link {
                link,
                offer,
                entry: i as u8,
            };
            if self.dedupe.reserve(e.id, owner, now).is_err() {
                deferred += 1;
                continue;
            }
            self.reservations.insert(
                e.id,
                Reservation {
                    owner,
                    size: e.size,
                    stage: Stage::Transfer,
                },
            );
            self.new_id_quota.charge(now);
            let l = self.links.get_mut(&link).expect("link checked by caller");
            l.quota.charge(now);
            l.recv.push(RecvEntry {
                frames: 0,
                offer,
                entry: i as u8,
                flare: e.id,
                size: e.size,
                state: RecvState::Queued,
                active_since: 0,
                head_at: 0,
                last_chunk: 0,
                next_chunk: 0,
                buf: Vec::new(),
                head: None,
            });
            map |= 1 << i;
            selected += 1;
        }
        let status = if deferred == 0 {
            frames::WANT_ANSWERED
        } else if selected == 0 {
            map = 0;
            frames::WANT_BUSY
        } else {
            frames::WANT_PARTIAL
        };
        // A reply is sent for every offer, even an all-zero one, so the sender can settle it.
        self.queue_control(link, Frame::Want { offer, status, map });
        self.promote(link);
    }

    /// The first reserved entry on a link becomes active; its 15-second head deadline starts now.
    pub(crate) fn promote(&mut self, link: LinkId) {
        let now = self.now.mono_ms;
        if let Some(l) = self.links.get_mut(&link) {
            if l.recv.iter().any(|e| e.state != RecvState::Queued) {
                return;
            }
            if let Some(e) = l.recv.iter_mut().find(|e| e.state == RecvState::Queued) {
                e.state = RecvState::Waiting;
                e.active_since = now;
            }
        }
    }

    fn find_entry(&self, link: LinkId, offer: &OfferId, entry: u8) -> Option<usize> {
        self.links
            .get(&link)?
            .recv
            .iter()
            .position(|e| &e.offer == offer && e.entry == entry)
    }

    /// A frame for an entry we stopped: tolerated with no strike for 120 seconds and at most the
    /// head plus the entry's chunk count; any more, or any later, is a strike. Returns whether the
    /// entry was in the stopped list.
    fn stopped_frame(&mut self, link: LinkId, offer: &OfferId, entry: u8) -> bool {
        let now = self.now.mono_ms;
        let verdict = match self.links.get_mut(&link) {
            Some(l) => match l
                .stopped
                .iter_mut()
                .find(|s| &s.offer == offer && s.entry == entry)
            {
                Some(s) => {
                    s.frames += 1;
                    Some(now.saturating_sub(s.since) > STOPPED_GRACE_MS || s.frames > s.max_frames)
                }
                None => None,
            },
            None => None,
        };
        match verdict {
            Some(true) => {
                self.strike(link);
                true
            }
            Some(false) => true,
            None => false,
        }
    }

    fn check_head(
        &self,
        flare: FlareId,
        size: u32,
        hb: &[u8; HEADER_LEN],
        sig: &[u8; SIGNATURE_LEN],
    ) -> HeadVerdict {
        let strike = HeadVerdict::Refuse {
            strike: true,
            reason: frames::STOP_REFUSED,
            record_hidden: false,
        };
        let quiet = HeadVerdict::Refuse {
            strike: false,
            reason: frames::STOP_REFUSED,
            record_hidden: false,
        };
        let h: Header = match Header::decode(hb) {
            Ok(h) => h,
            Err(_) => return strike,
        };
        if h.media_size != size
            || header::flare_id(hb, sig) != flare
            || !header::verify(&h.public_key, hb, sig)
        {
            return strike;
        }
        let posted_ms = u64::from(h.posted_at) * 1000;
        let wall = self.now.wall_ms;
        if wall.saturating_sub(posted_ms) > MAX_AGE_MS || posted_ms > wall + MAX_FUTURE_MS {
            return quiet;
        }
        if self.hidden.is_hidden(&h.public_key, self.now) {
            return HeadVerdict::Refuse {
                strike: false,
                reason: frames::STOP_HIDDEN_POSTER,
                record_hidden: true,
            };
        }
        // Duplicate rule: refused only if received or hidden, or reserved by another owner. A head
        // that matches its own reservation is the normal case and consumes it.
        let own_owner = self.reservations.get(&flare).map(|r| r.owner);
        match self.dedupe.state(&flare) {
            Some(State::Received | State::Hidden) | None => HeadVerdict::Refuse {
                strike: false,
                reason: frames::STOP_HAVE,
                record_hidden: false,
            },
            Some(State::Reserved(o)) if Some(o) != own_owner => HeadVerdict::Refuse {
                strike: false,
                reason: frames::STOP_HAVE,
                record_hidden: false,
            },
            Some(State::Reserved(_)) => HeadVerdict::Accept(Box::new(HeadData {
                header: h,
                header_bytes: *hb,
                signature: *sig,
            })),
        }
    }

    fn on_head(
        &mut self,
        link: LinkId,
        offer: OfferId,
        entry: u8,
        hb: [u8; HEADER_LEN],
        sig: [u8; SIGNATURE_LEN],
    ) {
        let now = self.now.mono_ms;
        let Some(i) = self.find_entry(link, &offer, entry) else {
            if !self.stopped_frame(link, &offer, entry) {
                // none or done: a head we did not ask for
                self.strike(link);
            }
            return;
        };
        let (state, flare, size) = {
            let e = &self.links[&link].recv[i];
            (e.state, e.flare, e.size)
        };
        match state {
            RecvState::Queued => {
                // Not its turn: refuse the head.
                self.strike(link);
            }
            RecvState::Receiving => {
                // A second head on the link: refuse the new one and stop it.
                self.queue_control(
                    link,
                    Frame::Stop {
                        offer,
                        entry,
                        reason: frames::STOP_REFUSED,
                    },
                );
                self.strike(link);
            }
            RecvState::Waiting => match self.check_head(flare, size, &hb, &sig) {
                HeadVerdict::Accept(head) => {
                    let e = &mut self.links.get_mut(&link).expect("link").recv[i];
                    e.state = RecvState::Receiving;
                    e.frames = 1;
                    e.head_at = now;
                    e.last_chunk = now;
                    e.buf = Vec::with_capacity(size as usize);
                    e.head = Some(*head);
                }
                HeadVerdict::Refuse {
                    strike,
                    reason,
                    record_hidden,
                } => {
                    // The head frame itself is the first frame of the entry.
                    self.stop_entry(link, offer, entry, reason, strike, false, 1);
                    if record_hidden {
                        self.dedupe.mark_hidden(flare, now);
                    }
                }
            },
        }
    }

    fn on_chunk(&mut self, link: LinkId, offer: OfferId, entry: u8, index: u8, data: Vec<u8>) {
        let now = self.now.mono_ms;
        let Some(i) = self.find_entry(link, &offer, entry) else {
            if !self.stopped_frame(link, &offer, entry) {
                self.strike(link);
            }
            return;
        };
        let (state, size, next) = {
            let e = &self.links[&link].recv[i];
            (e.state, e.size, e.next_chunk)
        };
        match state {
            // A chunk before its head, or for a queued entry: drop it.
            RecvState::Queued | RecvState::Waiting => self.strike(link),
            RecvState::Receiving => {
                let count = frames::chunk_count(size);
                let ok = usize::from(index) == next
                    && usize::from(index) < count
                    && data.len() == frames::chunk_len(size, usize::from(index));
                if !ok {
                    let seen = self.links[&link].recv[i].frames + 1;
                    self.stop_entry(link, offer, entry, frames::STOP_REFUSED, true, false, seen);
                    return;
                }
                let done = {
                    let e = &mut self.links.get_mut(&link).expect("link").recv[i];
                    e.frames += 1;
                    e.buf.extend_from_slice(&data);
                    e.next_chunk += 1;
                    e.last_chunk = now;
                    e.next_chunk == count
                };
                if done {
                    self.finish_transfer(link, i);
                }
            }
        }
    }

    /// The last chunk is processed: check the hash, then the structural gate, then hand over to
    /// the host's inspection. The next queued entry on the link becomes active.
    fn finish_transfer(&mut self, link: LinkId, i: usize) {
        let now = self.now.mono_ms;
        let e = self.links.get_mut(&link).expect("link").recv.remove(i);
        let head = e.head.expect("a receiving entry has its head");
        if header::sha256(&e.buf) != head.header.media_hash {
            // Hash mismatch: drop, STOP, release, remember on this link's failed list, strike.
            self.release_reservation(&e.flare);
            self.queue_control(
                link,
                Frame::Stop {
                    offer: e.offer,
                    entry: e.entry,
                    reason: frames::STOP_REFUSED,
                },
            );
            self.push_stopped(link, e.offer, e.entry, e.size, now, e.frames);
            if let Some(l) = self.links.get_mut(&link) {
                l.failed.push_back(e.flare);
                while l.failed.len() > FAILED_LIST_MAX {
                    l.failed.pop_front();
                }
            }
            self.strike(link);
            self.promote(link);
            return;
        }
        if media::structural_check(head.header.container, &e.buf).is_err() {
            // The data is already complete, so no STOP: delete, keep the ID as hidden, strike.
            self.release_reservation(&e.flare);
            self.dedupe.mark_hidden(e.flare, now);
            self.strike(link);
            self.promote(link);
            return;
        }
        if let Some(r) = self.reservations.get_mut(&e.flare) {
            r.stage = Stage::Inspecting;
        }
        let op = self.next_op;
        self.next_op += 1;
        self.out.push(Action::Inspect {
            session: self.session,
            op,
            flare: e.flare,
            media: e.buf.clone(),
        });
        self.inspects.insert(
            op,
            InspectPending {
                session: self.session,
                flare: e.flare,
                post_ref: None,
                origin: Some(link),
                held: crate::store::Held {
                    header: head.header,
                    header_bytes: head.header_bytes,
                    signature: head.signature,
                    media: e.buf,
                    received_mono: now,
                    origin: Some(link),
                    own: false,
                },
            },
        );
        self.promote(link);
    }

    fn push_stopped(
        &mut self,
        link: LinkId,
        offer: OfferId,
        entry: u8,
        size: u32,
        now: u64,
        frames_seen: u32,
    ) {
        if let Some(l) = self.links.get_mut(&link) {
            if l.stopped.len() >= FAILED_LIST_MAX {
                l.stopped.remove(0);
            }
            l.stopped.push(Stopped {
                offer,
                entry,
                since: now,
                frames: frames_seen,
                max_frames: 1 + frames::chunk_count(size) as u32,
            });
        }
    }

    /// Refuse an entry: release its reservation, send `FLARE_STOP`, move it to state `S`, and
    /// optionally strike. The next queued entry becomes active. `frames_seen` is how many head and
    /// chunk frames of the entry have already been processed, the frame that caused the stop
    /// included; the allowance after the stop counts from there.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn stop_entry(
        &mut self,
        link: LinkId,
        offer: OfferId,
        entry: u8,
        reason: u8,
        strike: bool,
        add_failed: bool,
        frames_seen: u32,
    ) {
        let now = self.now.mono_ms;
        let Some(i) = self.find_entry(link, &offer, entry) else {
            return;
        };
        let e = self.links.get_mut(&link).expect("link").recv.remove(i);
        self.release_reservation(&e.flare);
        self.queue_control(
            link,
            Frame::Stop {
                offer,
                entry,
                reason,
            },
        );
        self.push_stopped(link, offer, entry, e.size, now, frames_seen);
        if add_failed && let Some(l) = self.links.get_mut(&link) {
            l.failed.push_back(e.flare);
            while l.failed.len() > FAILED_LIST_MAX {
                l.failed.pop_front();
            }
        }
        if strike {
            self.strike(link);
        }
        self.promote(link);
    }

    /// Timers of the receive side and the credit watchdog.
    pub(crate) fn link_timers(&mut self) {
        let now = self.now.mono_ms;
        let ids: Vec<LinkId> = self.links.keys().copied().collect();
        for id in ids {
            let mut head_late: Vec<(OfferId, u8, u32)> = Vec::new();
            let mut stalled: Vec<(OfferId, u8, u32)> = Vec::new();
            let mut credit_stall = false;
            {
                let Some(l) = self.links.get_mut(&id) else {
                    continue;
                };
                if l.closing {
                    continue;
                }
                for e in &l.recv {
                    match e.state {
                        RecvState::Waiting
                            if now.saturating_sub(e.active_since) >= HEAD_DEADLINE_MS =>
                        {
                            head_late.push((e.offer, e.entry, e.frames));
                        }
                        RecvState::Receiving
                            if now.saturating_sub(e.last_chunk) >= CHUNK_IDLE_MS
                                || now.saturating_sub(e.head_at) >= TRANSFER_TOTAL_MS =>
                        {
                            stalled.push((e.offer, e.entry, e.frames));
                        }
                        _ => {}
                    }
                }
                l.stopped
                    .retain(|s| now.saturating_sub(s.since) <= STOPPED_GRACE_MS);
                while l
                    .strikes
                    .front()
                    .is_some_and(|&t| now.saturating_sub(t) >= STRIKE_WINDOW_MS)
                {
                    l.strikes.pop_front();
                }
                if let Some(o) = l.outstanding.values().map(|o| o.sent_mono).min() {
                    credit_stall = now.saturating_sub(o) >= CREDIT_STALL_MS;
                }
            }
            for (offer, entry, seen) in head_late {
                // No strike: a slow sender is not necessarily bad. The quota charges stay.
                self.stop_entry(id, offer, entry, frames::STOP_REFUSED, false, false, seen);
            }
            for (offer, entry, seen) in stalled {
                self.stop_entry(id, offer, entry, frames::STOP_REFUSED, true, false, seen);
            }
            if credit_stall {
                self.close_link(id, CloseReason::CreditStall);
                continue;
            }
            self.offer_timeout(id);
        }
    }
}
