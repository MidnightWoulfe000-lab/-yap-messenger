//! Shared helpers: fixture media, engines, a posted flare, and a small network of engines.
#![allow(dead_code)]

use rand::SeedableRng;
use rand::rngs::StdRng;
use std::collections::{BTreeMap, VecDeque};
use yap_flare::frames::{self, Frame};
use yap_flare::host::{Flags, InspectFacts, InspectResult, Mime, PostRequest, Track, Transport};
use yap_flare::*;

pub const T0_MONO: u64 = 1_000_000;
pub const T0_WALL: u64 = 1_800_000_000_000;

pub fn clock(mono: u64, wall: u64) -> Clock {
    Clock {
        mono_ms: mono,
        wall_ms: wall,
    }
}

pub fn at(ms: u64) -> Clock {
    clock(T0_MONO + ms, T0_WALL + ms)
}

pub fn cfg() -> Config {
    Config {
        store_cap_bytes: 64 * 1024 * 1024,
        boot_count: 1,
    }
}

pub fn engine(seed: u64) -> Engine<StdRng> {
    Engine::new(cfg(), StdRng::seed_from_u64(seed))
}

pub fn settings(nearby: bool) -> Settings {
    Settings {
        flare_on: true,
        enhanced: false,
        nearby_on: nearby,
        internet_on: false,
    }
}

/// Switch nearby mode on.
pub fn start(e: &mut Engine<StdRng>, now: Clock) -> Vec<Action> {
    e.step(
        now,
        Input::Settings {
            settings: settings(true),
            flags: Flags::NONE,
        },
    )
}

pub fn link_up(e: &mut Engine<StdRng>, now: Clock, link: u64) -> Vec<Action> {
    e.step(
        now,
        Input::LinkUp {
            link,
            transport: Transport::Wifi,
        },
    )
}

// ----- fixture media that passes the structural gate -----

pub fn webp(total: usize) -> Vec<u8> {
    assert!(total >= 20 && total.is_multiple_of(2));
    let mut v = Vec::with_capacity(total);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((total - 8) as u32).to_le_bytes());
    v.extend_from_slice(b"WEBPVP8 ");
    v.extend_from_slice(&((total - 20) as u32).to_le_bytes());
    v.resize(total, 0x55);
    v
}

pub fn jpeg(total: usize) -> Vec<u8> {
    // SOI, APP0 (16), DQT (4 + 1), SOF0 (11), SOS (8), scan, EOI.
    let mut v = vec![0xFF, 0xD8];
    v.extend_from_slice(&[
        0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0,
    ]);
    v.extend_from_slice(&[0xFF, 0xDB, 0, 3, 0]);
    v.extend_from_slice(&[0xFF, 0xC0, 0, 9, 8, 0, 8, 0, 8, 1, 1]);
    v.extend_from_slice(&[0xFF, 0xDA, 0, 4, 1, 0]);
    assert!(total > v.len() + 2);
    while v.len() + 2 < total {
        v.push(0x33);
    }
    v.extend_from_slice(&[0xFF, 0xD9]);
    v
}

pub fn mp4(total: usize) -> Vec<u8> {
    assert!(total >= 16);
    let mut v = Vec::with_capacity(total);
    v.extend_from_slice(&16u32.to_be_bytes());
    v.extend_from_slice(b"ftypmp42");
    v.extend_from_slice(&0u32.to_be_bytes());
    v.resize(total, 0x11);
    v
}

pub const PHOTO_W: u16 = 640;
pub const PHOTO_H: u16 = 480;
pub const CLIP_W: u16 = 854;
pub const CLIP_H: u16 = 480;
pub const CLIP_MS: u16 = 5_000;

/// What an honest platform would report for the fixture media above.
pub fn honest_facts(media: &[u8]) -> InspectResult {
    if media.starts_with(b"RIFF") {
        InspectResult::Facts(InspectFacts {
            mime: Some(Mime::Webp),
            width: PHOTO_W.into(),
            height: PHOTO_H.into(),
            duration_ms: 0,
            tracks: vec![],
            location: false,
        })
    } else if media.starts_with(&[0xFF, 0xD8]) {
        InspectResult::Facts(InspectFacts {
            mime: Some(Mime::Jpeg),
            width: PHOTO_W.into(),
            height: PHOTO_H.into(),
            duration_ms: 0,
            tracks: vec![],
            location: false,
        })
    } else {
        InspectResult::Facts(InspectFacts {
            mime: None,
            width: CLIP_W.into(),
            height: CLIP_H.into(),
            duration_ms: CLIP_MS.into(),
            tracks: vec![Track::Hevc, Track::Aac],
            location: false,
        })
    }
}

pub fn photo_request(post_ref: u64, size: usize, captured_ago_s: u32, wall_ms: u64) -> PostRequest {
    PostRequest {
        post_ref,
        clip: false,
        jpeg: false,
        media: webp(size),
        width: PHOTO_W,
        height: PHOTO_H,
        duration_ms: 0,
        captured_at_s: (wall_ms / 1000) as u32 - captured_ago_s,
    }
}

pub fn clip_request(post_ref: u64, size: usize, captured_ago_s: u32, wall_ms: u64) -> PostRequest {
    PostRequest {
        post_ref,
        clip: true,
        jpeg: false,
        media: mp4(size),
        width: CLIP_W,
        height: CLIP_H,
        duration_ms: CLIP_MS,
        captured_at_s: (wall_ms / 1000) as u32 - captured_ago_s,
    }
}

/// A complete signed flare, as a poster's engine made it.
#[derive(Clone)]
pub struct Flare {
    pub id: FlareId,
    pub header: [u8; 86],
    pub sig: [u8; 64],
    pub media: Vec<u8>,
    pub size: u32,
}

impl Flare {
    pub fn head(&self, offer: [u8; 8], entry: u8) -> Vec<u8> {
        Frame::Head {
            offer,
            entry,
            header: self.header,
            signature: self.sig,
        }
        .encode()[1..]
            .to_vec()
    }

    pub fn chunk(&self, offer: [u8; 8], entry: u8, index: usize) -> Vec<u8> {
        let start = index * 16_384;
        let len = frames::chunk_len(self.size, index);
        Frame::Chunk {
            offer,
            entry,
            index: index as u8,
            data: self.media[start..start + len].to_vec(),
        }
        .encode()[1..]
            .to_vec()
    }

    pub fn offer_entry(&self) -> frames::OfferEntry {
        frames::OfferEntry {
            id: self.id,
            size: self.size,
        }
    }
}

/// Make a flare with a throwaway poster engine whose wall clock reads `wall_ms`.
pub fn make_flare(seed: u64, req: PostRequest, wall_ms: u64) -> Flare {
    let mut p = engine(seed);
    let now = clock(T0_MONO, wall_ms);
    start(&mut p, now);
    let acts = p.step(now, Input::Post(req));
    let (session, op, flare, media) = acts
        .iter()
        .find_map(|a| match a {
            Action::Inspect {
                session,
                op,
                flare,
                media,
            } => Some((*session, *op, *flare, media.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("post was refused: {acts:?}"));
    p.step(
        now,
        Input::Inspected {
            session,
            op,
            flare,
            result: honest_facts(&media),
        },
    );
    let h = p.held(&flare).expect("own post held");
    Flare {
        id: flare,
        header: h.header_bytes,
        sig: h.signature,
        media: h.media.clone(),
        size: h.header.media_size,
    }
}

#[allow(clippy::too_many_arguments)]
/// Forge a signed flare with full control of the header fields (for refusal tests).
pub fn forge(
    pair: &libsignal_protocol::KeyPair,
    rng_seed: u64,
    kind: header::Kind,
    container: header::Container,
    media: Vec<u8>,
    posted_at: u32,
    captured_at: u32,
    width: u16,
    height: u16,
    duration_ms: u16,
) -> Flare {
    let mut public = [0u8; 33];
    public.copy_from_slice(&pair.public_key.serialize());
    let h = header::Header {
        kind,
        container,
        public_key: public,
        posted_at,
        captured_at,
        media_size: media.len() as u32,
        media_hash: header::sha256(&media),
        duration_ms,
        width,
        height,
    };
    let hb = h.encode();
    let mut rng = StdRng::seed_from_u64(rng_seed);
    let sig = header::sign(pair, &hb, &mut rng);
    Flare {
        id: header::flare_id(&hb, &sig),
        header: hb,
        sig,
        size: media.len() as u32,
        media,
    }
}

/// A forged photo posted at `posted_at` seconds (wall), captured 5 seconds earlier.
pub fn forge_photo(seed: u64, size: usize, posted_at: u32) -> Flare {
    let mut rng = StdRng::seed_from_u64(seed);
    let pair = libsignal_protocol::KeyPair::generate(&mut rng);
    forge(
        &pair,
        seed,
        header::Kind::Photo,
        header::Container::Webp,
        webp(size),
        posted_at,
        posted_at - 5,
        PHOTO_W,
        PHOTO_H,
        0,
    )
}

pub fn now_s() -> u32 {
    (T0_WALL / 1000) as u32
}

/// A receiver driven by hand with one link open.
pub struct Rx {
    pub e: Engine<StdRng>,
    pub t: u64,
    pub offers: u64,
}

impl Rx {
    pub fn new(seed: u64) -> Rx {
        let mut e = engine(seed);
        start(&mut e, at(0));
        link_up(&mut e, at(0), 1);
        Rx { e, t: 0, offers: 0 }
    }
    pub fn now(&self) -> Clock {
        at(self.t)
    }
    pub fn adv(&mut self, ms: u64) -> Vec<Action> {
        self.t += ms;
        let n = self.now();
        let mut a = self.e.step(n, Input::Tick);
        let b = ack_all(&mut self.e, n, &a);
        a.extend(b);
        a
    }
    /// Offer, head, every chunk and an honest inspection. Returns every action produced.
    pub fn receive(&mut self, link: u64, f: &Flare) -> Vec<Action> {
        self.receive_with(link, f, None)
    }
    pub fn receive_with(
        &mut self,
        link: u64,
        f: &Flare,
        result: Option<InspectResult>,
    ) -> Vec<Action> {
        let (o, mut all) = self.offer(link, &[f]);
        all.extend(self.head(link, o, 0, f));
        let mut last = vec![];
        for i in 0..frames::chunk_count(f.size) {
            last = self.chunk(link, o, 0, f, i);
            all.extend(last.clone());
        }
        let n = self.now();
        for a in &last {
            if let Action::Inspect {
                session,
                op,
                flare,
                media,
            } = a
            {
                let r = result.clone().unwrap_or_else(|| honest_facts(media));
                let acts = self.e.step(
                    n,
                    Input::Inspected {
                        session: *session,
                        op: *op,
                        flare: *flare,
                        result: r,
                    },
                );
                let acks = ack_all(&mut self.e, n, &acts);
                all.extend(acts);
                all.extend(acks);
            }
        }
        all
    }
    pub fn fr(&mut self, link: u64, f: &Frame) -> Vec<Action> {
        let n = self.now();
        let a = feed_frame(&mut self.e, n, link, f);
        let b = ack_all(&mut self.e, n, &a);
        let mut a = a;
        a.extend(b);
        a
    }
    pub fn raw(&mut self, link: u64, ty: u8, p: Vec<u8>) -> Vec<Action> {
        let n = self.now();
        let mut a = feed(&mut self.e, n, link, ty, p);
        let b = ack_all(&mut self.e, n, &a);
        a.extend(b);
        a
    }
    /// Offer the flares on `link`; returns the offer ID and the actions (which hold the want).
    pub fn offer(&mut self, link: u64, flares: &[&Flare]) -> ([u8; 8], Vec<Action>) {
        self.offers += 1;
        let mut id = [0u8; 8];
        id[..8].copy_from_slice(&self.offers.to_be_bytes());
        let a = self.fr(
            link,
            &Frame::Offer {
                offer: id,
                entries: flares.iter().map(|f| f.offer_entry()).collect(),
            },
        );
        (id, a)
    }
    pub fn head(&mut self, link: u64, offer: [u8; 8], entry: u8, f: &Flare) -> Vec<Action> {
        let p = f.head(offer, entry);
        self.raw(link, frames::FLARE_HEAD, p)
    }
    pub fn chunk(
        &mut self,
        link: u64,
        offer: [u8; 8],
        entry: u8,
        f: &Flare,
        i: usize,
    ) -> Vec<Action> {
        let p = f.chunk(offer, entry, i);
        self.raw(link, frames::FLARE_CHUNK, p)
    }
    /// Head then every chunk. Returns the actions of the last frame.
    pub fn full(&mut self, link: u64, offer: [u8; 8], entry: u8, f: &Flare) -> Vec<Action> {
        self.head(link, offer, entry, f);
        let n = frames::chunk_count(f.size);
        let mut last = vec![];
        for i in 0..n {
            last = self.chunk(link, offer, entry, f, i);
        }
        last
    }
    /// Accept the inspection request in `actions` with honest facts.
    pub fn inspect_ok(&mut self, actions: &[Action]) -> Vec<Action> {
        let n = self.now();
        let mut out = vec![];
        for a in actions {
            if let Action::Inspect {
                session,
                op,
                flare,
                media,
            } = a
            {
                out.extend(self.e.step(
                    n,
                    Input::Inspected {
                        session: *session,
                        op: *op,
                        flare: *flare,
                        result: honest_facts(media),
                    },
                ));
            }
        }
        out
    }
}

pub fn sends(actions: &[Action]) -> Vec<(u64, u64, Vec<u8>)> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Send {
                link,
                frame_id,
                frame,
                ..
            } => Some((*link, *frame_id, frame.clone())),
            _ => None,
        })
        .collect()
}

pub fn sent_frames(actions: &[Action]) -> Vec<Frame> {
    sends(actions)
        .into_iter()
        .map(|(_, _, f)| frames::parse(f[0], &f[1..]).expect("engine sends valid frames"))
        .collect()
}

pub fn has_close(actions: &[Action]) -> bool {
    actions.iter().any(|a| matches!(a, Action::Close { .. }))
}

pub fn feed(
    e: &mut Engine<StdRng>,
    now: Clock,
    link: u64,
    ty: u8,
    payload: Vec<u8>,
) -> Vec<Action> {
    e.step(
        now,
        Input::Frame {
            link,
            frame_type: ty,
            bytes: payload,
        },
    )
}

pub fn feed_frame(e: &mut Engine<StdRng>, now: Clock, link: u64, f: &Frame) -> Vec<Action> {
    let b = f.encode();
    feed(e, now, link, b[0], b[1..].to_vec())
}

/// Return every credit by reporting each `Send` as written.
pub fn ack_all(e: &mut Engine<StdRng>, now: Clock, actions: &[Action]) -> Vec<Action> {
    let mut out = Vec::new();
    for (link, frame, _) in sends(actions) {
        out.extend(e.step(
            now,
            Input::Written {
                link,
                frame,
                millis: 0,
                ok: true,
            },
        ));
    }
    out
}

pub fn want(actions: &[Action]) -> Option<(frames::OfferId, u8, u32)> {
    sent_frames(actions).into_iter().find_map(|f| match f {
        Frame::Want { offer, status, map } => Some((offer, status, map)),
        _ => None,
    })
}

pub fn stop_reason(actions: &[Action]) -> Option<(frames::OfferId, u8, u8)> {
    sent_frames(actions).into_iter().find_map(|f| match f {
        Frame::Stop {
            offer,
            entry,
            reason,
        } => Some((offer, entry, reason)),
        _ => None,
    })
}

// ----- a small network of engines -----

pub struct Node {
    pub eng: Engine<StdRng>,
    pub delivered: Vec<(FlareId, bool)>,
    pub deleted: Vec<FlareId>,
    pub closed: Vec<u64>,
    pub frames_in: usize,
    pub frames_out: usize,
    pub inspects: usize,
    pub posted: Vec<(u64, FlareId)>,
    pub refused: Vec<(u64, host::PostRefusal)>,
    /// Frame types ever sent, for assertions.
    pub sent_types: Vec<u8>,
}

struct Wire {
    at: u64,
    to: usize,
    link: u64,
    ty: u8,
    bytes: Vec<u8>,
}

pub struct Net {
    pub nodes: Vec<Node>,
    /// `(node a, link id at a)` to `(node b, link id at b)`.
    peers: BTreeMap<(usize, u64), (usize, u64)>,
    wire: VecDeque<Wire>,
    pub mono: u64,
    pub latency_ms: u64,
    next_link: u64,
    /// Drop every frame (a dead link).
    pub drop_all: bool,
}

impl Net {
    pub fn new(n: usize, seed: u64) -> Net {
        let nodes = (0..n)
            .map(|i| Node {
                eng: engine(seed + i as u64),
                delivered: vec![],
                deleted: vec![],
                closed: vec![],
                frames_in: 0,
                frames_out: 0,
                inspects: 0,
                posted: vec![],
                refused: vec![],
                sent_types: vec![],
            })
            .collect();
        Net {
            nodes,
            peers: BTreeMap::new(),
            wire: VecDeque::new(),
            mono: T0_MONO,
            latency_ms: 20,
            next_link: 1,
            drop_all: false,
        }
    }

    pub fn now(&self) -> Clock {
        clock(self.mono, T0_WALL + (self.mono - T0_MONO))
    }

    pub fn start_all(&mut self) {
        for i in 0..self.nodes.len() {
            let now = self.now();
            let acts = self.nodes[i].eng.step(
                now,
                Input::Settings {
                    settings: settings(true),
                    flags: Flags::NONE,
                },
            );
            self.handle(i, acts);
        }
    }

    pub fn connect(&mut self, a: usize, b: usize) -> (u64, u64) {
        let la = self.next_link;
        let lb = self.next_link + 1;
        self.next_link += 2;
        self.peers.insert((a, la), (b, lb));
        self.peers.insert((b, lb), (a, la));
        let now = self.now();
        for (n, l) in [(a, la), (b, lb)] {
            let acts = self.nodes[n].eng.step(
                now,
                Input::LinkUp {
                    link: l,
                    transport: Transport::Wifi,
                },
            );
            self.handle(n, acts);
        }
        (la, lb)
    }

    pub fn disconnect(&mut self, a: usize, la: u64) {
        if let Some((b, lb)) = self.peers.remove(&(a, la)) {
            self.peers.remove(&(b, lb));
            let now = self.now();
            for (n, l) in [(a, la), (b, lb)] {
                let acts = self.nodes[n].eng.step(now, Input::LinkDown { link: l });
                self.handle(n, acts);
            }
        }
    }

    pub fn step_node(&mut self, i: usize, input: Input) {
        let now = self.now();
        let acts = self.nodes[i].eng.step(now, input);
        self.handle(i, acts);
    }

    pub fn post(&mut self, i: usize, req: PostRequest) {
        self.step_node(i, Input::Post(req));
    }

    fn handle(&mut self, i: usize, acts: Vec<Action>) {
        let now = self.now();
        let mut followups: Vec<Input> = Vec::new();
        for a in acts {
            match a {
                Action::Send {
                    link,
                    frame_id,
                    frame,
                    ..
                } => {
                    self.nodes[i].frames_out += 1;
                    self.nodes[i].sent_types.push(frame[0]);
                    if let Some(&(to, tl)) = self.peers.get(&(i, link))
                        && !self.drop_all
                    {
                        self.wire.push_back(Wire {
                            at: self.mono + self.latency_ms,
                            to,
                            link: tl,
                            ty: frame[0],
                            bytes: frame[1..].to_vec(),
                        });
                    }
                    followups.push(Input::Written {
                        link,
                        frame: frame_id,
                        millis: 1,
                        ok: true,
                    });
                }
                Action::Inspect {
                    session,
                    op,
                    flare,
                    media,
                } => {
                    self.nodes[i].inspects += 1;
                    followups.push(Input::Inspected {
                        session,
                        op,
                        flare,
                        result: honest_facts(&media),
                    });
                }
                Action::Deliver { flare, own } => self.nodes[i].delivered.push((flare, own)),
                Action::Delete { flare } => {
                    self.nodes[i].deleted.push(flare);
                    followups.push(Input::Release { flare });
                }
                Action::Close { link, .. } => {
                    self.nodes[i].closed.push(link);
                    // The host closes the link: both ends see it go down.
                    if let Some(&(to, tl)) = self.peers.get(&(i, link)) {
                        self.peers.remove(&(i, link));
                        self.peers.remove(&(to, tl));
                        let a1 = self.nodes[to].eng.step(now, Input::LinkDown { link: tl });
                        self.handle(to, a1);
                    }
                    followups.push(Input::LinkDown { link });
                }
                Action::Posted { post_ref, flare } => self.nodes[i].posted.push((post_ref, flare)),
                Action::PostRefused { post_ref, reason } => {
                    self.nodes[i].refused.push((post_ref, reason))
                }
                _ => {}
            }
        }
        for f in followups {
            let acts = self.nodes[i].eng.step(now, f);
            self.handle(i, acts);
        }
    }

    /// Advance by `ms` in 50 ms steps: deliver due frames, tick every engine.
    pub fn run(&mut self, ms: u64) {
        let end = self.mono + ms;
        while self.mono < end {
            self.mono += 50;
            while self.wire.front().is_some_and(|w| w.at <= self.mono) {
                let w = self.wire.pop_front().unwrap();
                self.nodes[w.to].frames_in += 1;
                let now = self.now();
                let acts = self.nodes[w.to].eng.step(
                    now,
                    Input::Frame {
                        link: w.link,
                        frame_type: w.ty,
                        bytes: w.bytes,
                    },
                );
                self.handle(w.to, acts);
            }
            for i in 0..self.nodes.len() {
                let now = self.now();
                let acts = self.nodes[i].eng.step(now, Input::Tick);
                self.handle(i, acts);
            }
        }
    }

    pub fn holds(&self, i: usize, id: &FlareId) -> bool {
        self.nodes[i].eng.held(id).is_some()
    }
}
