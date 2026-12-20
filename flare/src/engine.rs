//! The engine: one deterministic state machine fed from one thread (specification 1.5, 5.2).
//!
//! Time and random numbers are passed in. [`Engine::step`] takes one typed [`Input`] with the
//! clock and returns the typed [`Action`]s the host must carry out. Nothing here does I/O.
//!
//! The receive side (offers, wants, reservations, heads, chunks, the refusal state machine) is in
//! `reassembly.rs`, and the send side (offers, the forwarding snapshot, heads and chunks out,
//! credits and pacing) is in `sender.rs`.

use crate::budget::{Enqueue, Forwarder, RateWindow};
use crate::dedupe::{DedupeTable, Owner, State};
use crate::frames::OfferId;
use crate::header::{self, Container, Header, Kind};
use crate::hidden::HiddenPosters;
use crate::host::*;
use crate::limits::*;
use crate::media;
use crate::names;
use crate::policy::{flags_for_transition, friends_effects, hide_me_now_flags};
use crate::store::{Held, HeldStore};
use crate::{FlareId, PubKey};
use libsignal_protocol::KeyPair;
use rand::{CryptoRng, Rng};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// Fixed at start.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// The held-media cap in bytes: the lower of 195 MiB and a quarter of the app's heap limit
    /// (see [`crate::limits::store_cap_for_heap`]). Passed in, never read from the platform here.
    pub store_cap_bytes: usize,
    /// `Settings.Global.BOOT_COUNT`, recorded in every saved hidden-poster list.
    pub boot_count: u32,
}

pub(crate) struct ThrowawayKey {
    pub pair: KeyPair,
    pub public: PubKey,
    pub made_mono: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecvState {
    Queued,
    Waiting,
    Receiving,
}

pub(crate) struct HeadData {
    pub header: Header,
    pub header_bytes: [u8; HEADER_LEN],
    pub signature: [u8; SIGNATURE_LEN],
}

pub(crate) struct RecvEntry {
    /// Head and chunk frames processed so far (for the allowance after a stop).
    pub frames: u32,
    pub offer: OfferId,
    pub entry: u8,
    pub flare: FlareId,
    pub size: u32,
    pub state: RecvState,
    pub active_since: u64,
    pub head_at: u64,
    pub last_chunk: u64,
    pub next_chunk: usize,
    pub buf: Vec<u8>,
    pub head: Option<HeadData>,
}

pub(crate) struct Stopped {
    pub offer: OfferId,
    pub entry: u8,
    pub since: u64,
    pub frames: u32,
    pub max_frames: u32,
}

pub(crate) struct OutOffer {
    pub id: OfferId,
    pub entries: Vec<FlareId>,
    pub sent_mono: u64,
}

pub(crate) struct SendJob {
    pub offer: OfferId,
    pub entry: u8,
    pub flare: FlareId,
    /// 0 is the head, `k + 1` is chunk `k`.
    pub next: usize,
}

pub(crate) struct Outstanding {
    pub sent_mono: u64,
    pub data: bool,
    /// The offer, entry and flare of a data frame, so cancelling finds what is still queued.
    pub tag: Option<(OfferId, u8, FlareId)>,
}

pub(crate) struct Link {
    pub closing: bool,
    pub credits: usize,
    pub outstanding: BTreeMap<u64, Outstanding>,
    pub out_queue: VecDeque<Vec<u8>>,
    pub pace_until: u64,
    pub strikes: VecDeque<u64>,
    pub failed: VecDeque<FlareId>,
    pub quota: RateWindow,
    pub recv: Vec<RecvEntry>,
    pub stopped: Vec<Stopped>,
    pub out_offer: Option<OutOffer>,
    pub next_offer_at: u64,
    pub no_flare: bool,
    pub jobs: VecDeque<SendJob>,
}

impl Link {
    fn new() -> Self {
        Link {
            closing: false,
            credits: CREDITS_PER_LINK,
            outstanding: BTreeMap::new(),
            out_queue: VecDeque::new(),
            pace_until: 0,
            strikes: VecDeque::new(),
            failed: VecDeque::new(),
            quota: RateWindow::new(LINK_CAP_PER_MIN),
            recv: Vec::new(),
            stopped: Vec::new(),
            out_offer: None,
            next_offer_at: 0,
            no_flare: false,
            jobs: VecDeque::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Transfer,
    Inspecting,
}

pub(crate) struct Reservation {
    pub owner: Owner,
    pub size: u32,
    pub stage: Stage,
}

pub(crate) struct InspectPending {
    pub session: u64,
    pub flare: FlareId,
    pub post_ref: Option<u64>,
    pub origin: Option<LinkId>,
    pub held: Held,
}

pub struct Engine<R: Rng + CryptoRng> {
    pub(crate) rng: R,
    pub(crate) settings: Settings,
    pub(crate) nearby_running: bool,
    pub(crate) session: u64,
    pub(crate) next_op: u64,
    pub(crate) next_frame: u64,
    pub(crate) key: Option<ThrowawayKey>,
    pub(crate) links: BTreeMap<LinkId, Link>,
    pub(crate) dedupe: DedupeTable,
    pub(crate) store: HeldStore,
    pub(crate) hidden: HiddenPosters,
    pub(crate) hidden_dirty: bool,
    pub(crate) reservations: HashMap<FlareId, Reservation>,
    pub(crate) inspects: HashMap<u64, InspectPending>,
    pub(crate) fwd: Forwarder,
    pub(crate) new_id_quota: RateWindow,
    pub(crate) posts: RateWindow,
    pub(crate) paused: bool,
    pub(crate) releases: HashSet<FlareId>,
    pub(crate) out: Vec<Action>,
    pub(crate) now: Clock,
}

impl<R: Rng + CryptoRng> Engine<R> {
    /// A new engine. Flare is on by default; nothing is active until [`Input::Settings`] says the
    /// nearby switch is on.
    pub fn new(cfg: Config, rng: R) -> Self {
        Engine {
            rng,
            settings: Settings::default(),
            nearby_running: false,
            session: 0,
            next_op: 1,
            next_frame: 1,
            key: None,
            links: BTreeMap::new(),
            dedupe: DedupeTable::new(),
            store: HeldStore::new(cfg.store_cap_bytes),
            hidden: HiddenPosters::new(cfg.boot_count),
            hidden_dirty: false,
            reservations: HashMap::new(),
            inspects: HashMap::new(),
            fwd: Forwarder::default(),
            new_id_quota: RateWindow::new(NEW_ID_QUOTA_PER_MIN),
            posts: RateWindow::new(POSTS_PER_MIN),
            paused: false,
            releases: HashSet::new(),
            out: Vec::new(),
            now: Clock::default(),
        }
    }

    /// Use a smaller dedupe table. For tests that need to see the table full; the real capacity
    /// is [`DEDUPE_CAPACITY`].
    pub fn with_dedupe_capacity(mut self, capacity: usize) -> Self {
        self.dedupe = DedupeTable::with_capacity(capacity);
        self
    }

    // ----- read-only views for the host and the tests -----

    pub fn settings(&self) -> Settings {
        self.settings
    }
    pub fn nearby_active(&self) -> bool {
        self.nearby_running
    }
    pub fn session(&self) -> u64 {
        self.session
    }
    pub fn public_key(&self) -> Option<PubKey> {
        self.key.as_ref().map(|k| k.public)
    }
    /// The throwaway name for the current key.
    pub fn name(&self) -> Option<String> {
        self.public_key().map(|k| names::name_from_key(&k))
    }
    pub fn held_ids(&self) -> Vec<FlareId> {
        self.store.ids()
    }
    pub fn held(&self, id: &FlareId) -> Option<&Held> {
        self.store.get(id)
    }
    /// `flare_media(flare)`: a copy for the host to own. The host deletes it when the engine sends
    /// `Delete` or the viewer closes.
    pub fn media(&self, id: &FlareId) -> Option<Vec<u8>> {
        self.store.get(id).map(|h| h.media.clone())
    }
    pub fn store_used(&self) -> usize {
        self.store.used()
    }
    pub fn dedupe_len(&self) -> usize {
        self.dedupe.len()
    }
    pub fn dedupe_state(&self, id: &FlareId) -> Option<State> {
        self.dedupe.state(id)
    }
    pub fn hidden_len(&self) -> usize {
        self.hidden.len()
    }
    pub fn is_poster_hidden(&self, key: &PubKey, now: Clock) -> bool {
        self.hidden.is_hidden(key, now)
    }
    pub fn reserved_slots(&self) -> usize {
        self.reservations.len()
    }
    pub fn reserved_bytes(&self) -> u64 {
        self.reservations.values().map(|r| u64::from(r.size)).sum()
    }
    pub fn forward_len(&self) -> usize {
        self.fwd.len()
    }
    pub fn is_queued_for_forwarding(&self, id: &FlareId) -> bool {
        self.fwd.contains(id)
    }
    pub fn link_credits(&self, link: LinkId) -> Option<usize> {
        self.links.get(&link).map(|l| l.credits)
    }
    pub fn link_count(&self) -> usize {
        self.links.len()
    }
    /// Flares the engine has told the host to delete and not yet heard `Release` for.
    pub fn pending_releases(&self) -> usize {
        self.releases.len()
    }
    /// Bytes allocated for flares being received (never more than the reservations).
    pub fn receiving_buffer_bytes(&self) -> usize {
        self.links
            .values()
            .flat_map(|l| l.recv.iter())
            .map(|e| e.buf.capacity())
            .sum()
    }
    pub fn inspect_pending(&self) -> usize {
        self.inspects.len()
    }
    /// Strikes against the link in the last 60 seconds.
    pub fn link_strikes(&self, link: LinkId) -> Option<usize> {
        let now = self.now.mono_ms;
        self.links.get(&link).map(|l| {
            l.strikes
                .iter()
                .filter(|&&t| now.saturating_sub(t) < STRIKE_WINDOW_MS)
                .count()
        })
    }
    /// The receive entries of a link as `(entry index, state)`: `'Q'` queued, `'W'` waiting for
    /// its head, `'R'` receiving. Entries in state `S` are counted by [`Engine::link_stopped`].
    pub fn link_entries(&self, link: LinkId) -> Vec<(u8, char)> {
        self.links.get(&link).map_or(vec![], |l| {
            l.recv
                .iter()
                .map(|e| {
                    let c = match e.state {
                        RecvState::Queued => 'Q',
                        RecvState::Waiting => 'W',
                        RecvState::Receiving => 'R',
                    };
                    (e.entry, c)
                })
                .collect()
        })
    }
    pub fn link_stopped(&self, link: LinkId) -> usize {
        self.links.get(&link).map_or(0, |l| l.stopped.len())
    }
    /// Is the link marked "no Flare" (an offer went unanswered)?
    pub fn link_no_flare(&self, link: LinkId) -> bool {
        self.links.get(&link).is_some_and(|l| l.no_flare)
    }
    /// Entries of a link's send queue (heads and chunks still to be produced).
    pub fn link_jobs(&self, link: LinkId) -> usize {
        self.links.get(&link).map_or(0, |l| l.jobs.len())
    }

    // ----- the one entry point -----

    pub fn step(&mut self, now: Clock, input: Input) -> Vec<Action> {
        self.now = now;
        let session_before = self.session;
        match input {
            Input::Settings { settings, flags } => self.apply_settings(settings, flags),
            Input::HideMeNow => {
                let mut s = self.settings;
                s.flare_on = false;
                self.apply_settings(s, hide_me_now_flags());
            }
            Input::LinkUp { link, .. } => {
                self.links.entry(link).or_insert_with(Link::new);
            }
            Input::LinkDown { link } => self.link_down(link),
            Input::Frame {
                link,
                frame_type,
                bytes,
            } => self.on_frame(link, frame_type, bytes),
            Input::Overload { link } => self.on_overload(link),
            Input::Written {
                link,
                frame,
                millis,
                ok,
            } => self.on_report(link, frame, Some((millis, ok))),
            Input::Dropped { link, frame } => self.on_report(link, frame, None),
            Input::Tick => {}
            Input::Post(req) => self.on_post(req),
            Input::Inspected {
                session,
                op,
                flare,
                result,
            } => self.on_inspected(session, op, flare, result),
            Input::InspectorPaused(p) => self.paused = p,
            Input::Hide(t) => self.on_hide(t),
            Input::HiddenLoad(list) => {
                self.hidden.load(&list, now);
                self.hidden_dirty = true;
            }
            Input::Reject { session, flare } => self.on_reject(session, flare),
            Input::Release { flare } => {
                self.releases.remove(&flare);
            }
        }
        self.housekeeping();
        self.pump_all();
        if self.hidden_dirty {
            self.hidden_dirty = false;
            self.out.push(Action::HiddenSave(self.hidden.to_save(now)));
        }
        if self.session != session_before {
            self.out.push(Action::Session(self.session));
        }
        std::mem::take(&mut self.out)
    }

    // ----- switches (1.9) -----

    fn apply_settings(&mut self, new: Settings, extra: crate::host::Flags) {
        let prev = self.settings;
        let flags = extra | flags_for_transition(&prev, &new);
        let mut bumped = false;
        // Flags first, in the fixed order: clear nearby, cancel friends sends, delete, hide, clear
        // hidden list, new session. Then the value. The final value never undoes a cancellation.
        let clear_hidden = flags.contains(crate::host::Flags::CLEAR_HIDDEN_LIST);
        if flags.contains(crate::host::Flags::CLEAR_NEARBY) || (clear_hidden && self.nearby_running)
        {
            bumped |= self.clear_nearby();
        }
        if clear_hidden {
            if !self.hidden.is_empty() {
                self.hidden.clear();
            }
            self.hidden_dirty = true;
            self.dedupe.clear();
            if !self.nearby_running {
                self.drain_store();
            }
        }
        if flags.contains(crate::host::Flags::NEW_SESSION) && !bumped {
            self.session += 1;
        }
        self.settings = new;
        let eff = friends_effects(&prev, &new, flags);
        if new.nearby_active() && !self.nearby_running {
            self.start_nearby();
        } else if !new.nearby_active() && self.nearby_running {
            self.clear_nearby();
        }
        if eff.any() || eff.active != prev.friends_active() {
            self.out.push(Action::Friends(eff));
        }
        if !prev.enhanced && new.enhanced {
            self.out.push(Action::Notice(Notice::Enhanced));
        }
    }

    fn start_nearby(&mut self) {
        let pair = KeyPair::generate(&mut self.rng);
        self.set_key(pair);
        self.nearby_running = true;
        self.session += 1;
    }

    fn set_key(&mut self, pair: KeyPair) {
        let mut public = [0u8; PUBKEY_LEN];
        public.copy_from_slice(&pair.public_key.serialize());
        self.key = Some(ThrowawayKey {
            pair,
            public,
            made_mono: self.now.mono_ms,
        });
    }

    /// Nearby mode stops: key, store, forwarding queue and every transfer are cleared. The
    /// hidden-poster list and dedupe are kept (the caller clears them when the flags say so).
    /// Returns whether the session number was bumped.
    fn clear_nearby(&mut self) -> bool {
        let was_running = self.nearby_running;
        self.nearby_running = false;
        self.key = None;
        let ids: Vec<LinkId> = self.links.keys().copied().collect();
        for id in ids {
            self.release_link_state(id);
            if let Some(l) = self.links.get_mut(&id) {
                l.out_queue.clear();
                l.out_offer = None;
                l.no_flare = false;
                l.next_offer_at = 0;
                l.jobs.clear();
                l.stopped.clear();
            }
            self.out.push(Action::Cancel { link: id });
        }
        for (_, p) in std::mem::take(&mut self.inspects) {
            self.dedupe.release_reserved(&p.flare);
            if let Some(post_ref) = p.post_ref {
                self.out.push(Action::PostRefused {
                    post_ref,
                    reason: PostRefusal::NotActive,
                });
            }
        }
        self.reservations.clear();
        self.fwd.clear();
        self.new_id_quota.clear();
        self.drain_store();
        let _ = was_running;
        self.session += 1;
        true
    }

    fn drain_store(&mut self) {
        for id in self.store.drain() {
            self.out.push(Action::Delete { flare: id });
            self.releases.insert(id);
        }
    }

    // ----- links -----

    fn link_down(&mut self, link: LinkId) {
        self.release_link_state(link);
        self.fwd.link_closed(link);
        self.links.remove(&link);
    }

    /// Release everything held for a link: reservations, partial flares, strikes, failed list.
    pub(crate) fn release_link_state(&mut self, link: LinkId) {
        let entries: Vec<FlareId> = match self.links.get_mut(&link) {
            Some(l) => {
                let v = l.recv.iter().map(|e| e.flare).collect();
                l.recv.clear();
                l.stopped.clear();
                l.strikes.clear();
                l.failed.clear();
                v
            }
            None => return,
        };
        for f in entries {
            self.release_reservation(&f);
        }
    }

    pub(crate) fn release_reservation(&mut self, flare: &FlareId) {
        self.reservations.remove(flare);
        self.dedupe.release_reserved(flare);
    }

    pub(crate) fn close_link(&mut self, link: LinkId, reason: CloseReason) {
        match self.links.get_mut(&link) {
            Some(l) if !l.closing => l.closing = true,
            _ => return,
        }
        self.release_link_state(link);
        if let Some(l) = self.links.get_mut(&link) {
            l.jobs.clear();
            l.out_queue.clear();
            l.out_offer = None;
        }
        self.fwd.link_closed(link);
        self.out.push(Action::Close { link, reason });
    }

    pub(crate) fn strike(&mut self, link: LinkId) {
        let now = self.now.mono_ms;
        let over = match self.links.get_mut(&link) {
            Some(l) => {
                l.strikes.push_back(now);
                while l
                    .strikes
                    .front()
                    .is_some_and(|&t| now.saturating_sub(t) >= STRIKE_WINDOW_MS)
                {
                    l.strikes.pop_front();
                }
                l.strikes.len() >= STRIKES_TO_CLOSE
            }
            None => false,
        };
        if over {
            self.close_link(link, CloseReason::Strikes);
        }
    }

    fn on_overload(&mut self, link: LinkId) {
        // Cancel the link's active transfer and send FLARE_STOP, with no strike (1.6).
        let active: Option<(OfferId, u8, u32)> = self.links.get(&link).and_then(|l| {
            l.recv
                .iter()
                .find(|e| e.state != RecvState::Queued)
                .map(|e| (e.offer, e.entry, e.frames))
        });
        if let Some((offer, entry, frames)) = active {
            self.stop_entry(
                link,
                offer,
                entry,
                crate::frames::STOP_BUSY,
                false,
                false,
                frames,
            );
        }
    }

    fn on_report(&mut self, link: LinkId, frame: u64, written: Option<(u64, bool)>) {
        let now = self.now.mono_ms;
        if let Some(l) = self.links.get_mut(&link)
            && let Some(o) = l.outstanding.remove(&frame)
        {
            l.credits = (l.credits + 1).min(CREDITS_PER_LINK);
            if let (Some((millis, true)), true) = (written, o.data) {
                l.pace_until = now + millis * PACING_NUM / PACING_DEN;
            }
        }
    }

    // ----- hiding -----

    fn on_hide(&mut self, target: HideTarget) {
        let now = self.now;
        match target {
            HideTarget::Flare(id) => {
                if self.store.contains(&id) {
                    self.delete_held(&id);
                    self.dedupe.mark_hidden(id, now.mono_ms);
                    self.out.push(Action::Notice(Notice::Hidden));
                }
            }
            HideTarget::Poster(key) => {
                self.hidden.hide(key, now);
                self.hidden_dirty = true;
                for id in self.store.by_poster(&key) {
                    self.delete_held(&id);
                    self.dedupe.mark_hidden(id, now.mono_ms);
                }
                self.out.push(Action::Notice(Notice::Hidden));
            }
        }
    }

    /// Remove a held flare: media, forwarding entry and any sending of it, and tell the host.
    pub(crate) fn delete_held(&mut self, id: &FlareId) {
        if self.store.remove(id).is_none() {
            return;
        }
        self.fwd.remove(id);
        self.cancel_jobs_for(id);
        self.out.push(Action::Delete { flare: *id });
        self.releases.insert(*id);
    }

    fn on_reject(&mut self, session: u64, flare: FlareId) {
        if session != self.session || !self.store.contains(&flare) {
            return;
        }
        self.delete_held(&flare);
        self.dedupe.mark_hidden(flare, self.now.mono_ms);
    }

    // ----- own posts -----

    fn on_post(&mut self, req: PostRequest) {
        let post_ref = req.post_ref;
        let refuse = |s: &mut Self, reason| {
            s.out.push(Action::PostRefused { post_ref, reason });
        };
        let mono = self.now.mono_ms;
        if !self.nearby_running {
            return refuse(self, PostRefusal::NotActive);
        }
        if self.paused {
            return refuse(self, PostRefusal::InspectorPaused);
        }
        if !self.posts.has_room(mono) {
            return refuse(self, PostRefusal::RateLimit);
        }
        let Ok(posted_at) = u32::try_from(self.now.wall_ms / 1000) else {
            return refuse(self, PostRefusal::ClockRange);
        };
        let Ok(size) = u32::try_from(req.media.len()) else {
            return refuse(self, PostRefusal::BadHeader);
        };
        let (kind, container) = match (req.clip, req.jpeg) {
            (true, _) => (Kind::Clip, Container::Mp4),
            (false, true) => (Kind::Photo, Container::Jpeg),
            (false, false) => (Kind::Photo, Container::Webp),
        };
        let public = match &self.key {
            Some(k) => k.public,
            None => return refuse(self, PostRefusal::NotActive),
        };
        let header = Header {
            kind,
            container,
            public_key: public,
            posted_at,
            captured_at: req.captured_at_s,
            media_size: size,
            media_hash: header::sha256(&req.media),
            duration_ms: req.duration_ms,
            width: req.width,
            height: req.height,
        };
        if let Err(e) = header.validate() {
            let reason = if e == header::HeaderError::CaptureTime {
                PostRefusal::CaptureTooOld
            } else {
                PostRefusal::BadHeader
            };
            return refuse(self, reason);
        }
        if media::structural_check(container, &req.media).is_err() {
            return refuse(self, PostRefusal::BadMedia);
        }
        if self.reservations.len() >= SLOTS_PHONE
            || self.reserved_bytes() + u64::from(size) > RESERVED_BYTES_PHONE
        {
            return refuse(self, PostRefusal::NoSlot);
        }
        let header_bytes = header.encode();
        let signature = {
            let pair = &self.key.as_ref().expect("key present while running").pair;
            header::sign(pair, &header_bytes, &mut self.rng)
        };
        let id = header::flare_id(&header_bytes, &signature);
        if self
            .dedupe
            .reserve(id, Owner::Own { post_ref }, mono)
            .is_err()
        {
            return refuse(self, PostRefusal::TableFull);
        }
        self.posts.charge(mono);
        self.reservations.insert(
            id,
            Reservation {
                owner: Owner::Own { post_ref },
                size,
                stage: Stage::Inspecting,
            },
        );
        let op = self.next_op;
        self.next_op += 1;
        let media = req.media;
        self.out.push(Action::Inspect {
            session: self.session,
            op,
            flare: id,
            media: media.clone(),
        });
        self.inspects.insert(
            op,
            InspectPending {
                session: self.session,
                flare: id,
                post_ref: Some(post_ref),
                origin: None,
                held: Held {
                    header,
                    header_bytes,
                    signature,
                    media,
                    received_mono: mono,
                    origin: None,
                    own: true,
                },
            },
        );
    }

    // ----- inspection (section 3) -----

    fn on_inspected(&mut self, session: u64, op: u64, flare: FlareId, result: InspectResult) {
        // Stale results are ignored and create nothing: the host frees what it made.
        match self.inspects.get(&op) {
            Some(p) if p.session == session && p.flare == flare && self.session == session => {}
            _ => return,
        }
        let p = self.inspects.remove(&op).expect("checked above");
        let mono = self.now.mono_ms;
        let passed = match &result {
            InspectResult::Paused => {
                self.release_reservation(&flare);
                if let Some(post_ref) = p.post_ref {
                    self.out.push(Action::PostRefused {
                        post_ref,
                        reason: PostRefusal::InspectorPaused,
                    });
                }
                return;
            }
            InspectResult::Failed => false,
            InspectResult::Facts(f) => facts_match(&p.held.header, f),
        };
        if !passed {
            self.reservations.remove(&flare);
            self.dedupe.mark_hidden(flare, mono);
            if let Some(origin) = p.origin {
                self.strike(origin);
            }
            if let Some(post_ref) = p.post_ref {
                self.out.push(Action::PostRefused {
                    post_ref,
                    reason: PostRefusal::InspectionFailed,
                });
            }
            return;
        }
        // Received. Make room if the cap needs it (oldest first, never mid-transfer).
        self.reservations.remove(&flare);
        let sending: HashSet<FlareId> = self
            .links
            .values()
            .flat_map(|l| l.jobs.iter().map(|j| j.flare))
            .collect();
        let extra: usize = self.inspects.values().map(|i| i.held.media.len()).sum();
        let own = p.held.own;
        let origin = p.held.origin;
        match self
            .store
            .insert(flare, p.held, extra, |id| !sending.contains(id))
        {
            Err(_) => {
                self.dedupe.mark_hidden(flare, mono);
                if let Some(post_ref) = p.post_ref {
                    self.out.push(Action::PostRefused {
                        post_ref,
                        reason: PostRefusal::NoSlot,
                    });
                }
                return;
            }
            Ok(evicted) => {
                for id in evicted {
                    self.fwd.remove(&id);
                    self.out.push(Action::Delete { flare: id });
                    self.releases.insert(id);
                }
            }
        }
        self.dedupe.mark_received(&flare);
        self.out.push(Action::Deliver { flare, own });
        if let Some(post_ref) = p.post_ref {
            self.out.push(Action::Posted { post_ref, flare });
        }
        let snapshot: BTreeSet<LinkId> = self
            .links
            .iter()
            .filter(|(id, l)| !l.closing && Some(**id) != origin)
            .map(|(id, _)| *id)
            .collect();
        match self.fwd.enqueue(flare, mono, mono, &snapshot) {
            Enqueue::Queued | Enqueue::Replaced(_) | Enqueue::OverBudget | Enqueue::NoLinks => {}
        }
    }

    // ----- timers -----

    fn housekeeping(&mut self) {
        let now = self.now;
        if self.hidden.expire(now) {
            self.hidden_dirty = true;
        }
        self.dedupe.purge(now.mono_ms);
        if self.nearby_running {
            let rotate = self
                .key
                .as_ref()
                .is_some_and(|k| now.mono_ms.saturating_sub(k.made_mono) >= KEY_LIFETIME_MS);
            if rotate {
                // Replaced after 6 hours (monotonic). The store is kept; own old posts remain.
                let pair = KeyPair::generate(&mut self.rng);
                self.set_key(pair);
            }
        }
        for id in self.store.expired(now.mono_ms, HOLD_MS) {
            self.delete_held(&id);
        }
        self.fwd.expire(now.mono_ms);
        self.link_timers();
    }
}

/// The comparison of platform facts with the signed header (section 3, step 2).
pub fn facts_match(h: &Header, f: &InspectFacts) -> bool {
    if f.width != u32::from(h.width) || f.height != u32::from(h.height) {
        return false;
    }
    match h.kind {
        Kind::Photo => {
            let want = match h.container {
                Container::Webp => crate::host::Mime::Webp,
                _ => crate::host::Mime::Jpeg,
            };
            f.mime == Some(want)
        }
        Kind::Clip => {
            let header_ms = u32::from(h.duration_ms);
            if f.duration_ms > MAX_INSPECT_DURATION_MS
                || f.duration_ms.abs_diff(header_ms) > INSPECT_DURATION_TOLERANCE_MS
            {
                return false;
            }
            let video = f
                .tracks
                .iter()
                .filter(|t| matches!(t, Track::Avc | Track::Hevc))
                .count();
            let audio = f.tracks.iter().filter(|t| matches!(t, Track::Aac)).count();
            let other = f
                .tracks
                .iter()
                .filter(|t| matches!(t, Track::Other))
                .count();
            video == 1 && audio <= 1 && other == 0 && !f.location
        }
    }
}
