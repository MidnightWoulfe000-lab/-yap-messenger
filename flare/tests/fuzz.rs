//! Property tests (seeded loops, no extra dependency): frame round-trips, refusal of malformed,
//! oversized and out-of-order input, and the rogue-peer tests of 6.1 test 18.

mod common;

use common::*;
use rand::rngs::StdRng;
use rand::{Rng, RngCore, SeedableRng};
use yap_flare::frames::{self, Frame, FrameError, OfferEntry};
use yap_flare::gate::{FlareGate, Verdict};
use yap_flare::header;
use yap_flare::host::{Flags, HideTarget, InspectResult};
use yap_flare::limits::*;
use yap_flare::*;

fn random_frame(rng: &mut StdRng, sample: &Flare) -> Frame {
    let mut offer = [0u8; 8];
    rng.fill_bytes(&mut offer);
    match rng.random_range(0..5) {
        0 => {
            let n = rng.random_range(1..=OFFER_MAX_ENTRIES);
            Frame::Offer {
                offer,
                entries: (0..n)
                    .map(|_| {
                        let mut id = [0u8; 16];
                        rng.fill_bytes(&mut id);
                        OfferEntry {
                            id,
                            size: rng.random(),
                        }
                    })
                    .collect(),
            }
        }
        1 => Frame::Want {
            offer,
            status: rng.random(),
            map: rng.random(),
        },
        2 => Frame::Head {
            offer,
            entry: rng.random(),
            header: sample.header,
            signature: sample.sig,
        },
        3 => {
            let len = rng.random_range(1..=CHUNK_SIZE);
            let mut data = vec![0u8; len];
            rng.fill_bytes(&mut data);
            Frame::Chunk {
                offer,
                entry: rng.random(),
                index: rng.random(),
                data,
            }
        }
        _ => Frame::Stop {
            offer,
            entry: rng.random(),
            reason: rng.random(),
        },
    }
}

#[test]
fn every_frame_round_trips_and_its_lengths_follow_the_table() {
    let sample = make_flare(1, photo_request(1, 1_000, 5, T0_WALL), T0_WALL);
    let mut rng = StdRng::seed_from_u64(1);
    for _ in 0..3_000 {
        let f = random_frame(&mut rng, &sample);
        let b = f.encode();
        assert_eq!(b[0], f.frame_type());
        assert!(frames::payload_len_ok(b[0], b.len() - 1));
        assert!(b.len() <= frames::max_typed_len(b[0]));
        assert_eq!(frames::parse(b[0], &b[1..]).unwrap(), f);
        assert_eq!(f.wire_len(), b.len() + 4);
    }
}

#[test]
fn random_bytes_into_every_parser_never_panic_and_whatever_parses_is_canonical() {
    let mut rng = StdRng::seed_from_u64(2);
    let mut parsed = 0;
    for _ in 0..20_000 {
        let t = rng.random_range(30u8..=38);
        let len = match rng.random_range(0..4) {
            0 => rng.random_range(0..40),
            1 => rng.random_range(0..700),
            2 => *[9usize, 10, 13, 29, 49, 159, 649, 11, 16_394, 16_395]
                .get(rng.random_range(0..10))
                .unwrap(),
            _ => rng.random_range(0..20_000),
        };
        let mut p = vec![0u8; len];
        rng.fill_bytes(&mut p);
        match frames::parse(t, &p) {
            Ok(f) => {
                parsed += 1;
                assert!(frames::is_flare_type(t));
                assert!(frames::payload_len_ok(t, len));
                let mut again = vec![t];
                again.extend_from_slice(&p);
                assert_eq!(
                    f.encode(),
                    again,
                    "a parsed frame re-encodes to the same bytes"
                );
            }
            Err(FrameError::Type) => assert!(!frames::is_flare_type(t)),
            Err(FrameError::Length) => assert!(!frames::payload_len_ok(t, len)),
            Err(FrameError::Malformed) => assert!(frames::payload_len_ok(t, len)),
        }
    }
    assert!(
        parsed > 100,
        "the generator reaches the parsers' accept paths ({parsed})"
    );
}

#[test]
fn no_header_decodes_unless_every_rule_holds() {
    let mut rng = StdRng::seed_from_u64(3);
    let good = make_flare(2, photo_request(1, 1_000, 5, T0_WALL), T0_WALL).header;
    let mut ok = 0;
    for _ in 0..20_000 {
        let mut b = good;
        for _ in 0..rng.random_range(0..4) {
            let i = rng.random_range(0..86);
            b[i] = rng.random();
        }
        if let Ok(h) = header::Header::decode(&b) {
            ok += 1;
            assert_eq!(h.encode(), b, "canonical");
            assert!(h.captured_at <= h.posted_at && h.posted_at - h.captured_at <= 120);
            assert!(h.media_size >= 1 && h.media_size <= MAX_CLIP);
            assert!(h.width >= 1 && h.height >= 1);
        }
    }
    assert!(ok > 0);
}

// ---- out-of-order input ----

#[test]
fn out_of_order_head_and_chunks_never_produce_a_flare() {
    let f = make_flare(5, photo_request(1, 20_000, 5, T0_WALL), T0_WALL); // head + 2 chunks
    let perms = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for (n, perm) in perms.iter().enumerate() {
        let mut rx = Rx::new(100 + n as u64);
        let (o, _) = rx.offer(1, &[&f]);
        let mut inspected = false;
        for &i in perm {
            let a = match i {
                0 => rx.head(1, o, 0, &f),
                c => rx.chunk(1, o, 0, &f, c - 1),
            };
            inspected |= a.iter().any(|x| matches!(x, Action::Inspect { .. }));
            if has_close(&a) {
                break;
            }
        }
        assert_eq!(
            inspected,
            n == 0,
            "only the in-order sequence {perm:?} reaches inspection"
        );
        assert!(rx.e.held(&f.id).is_none());
        if n == 0 {
            assert_eq!(
                rx.e.reserved_slots(),
                1,
                "the in-order one awaits its inspection"
            );
        }
    }
}

#[test]
fn oversized_frames_and_media_are_never_stored() {
    let mut rx = Rx::new(7);
    // a chunk payload one byte over the maximum is a fatal framing error
    let a = rx.raw(1, frames::FLARE_CHUNK, vec![0; 10 + CHUNK_SIZE + 1]);
    assert!(has_close(&a));
    // an offer announcing 256,001 bytes is declined, a header announcing it is refused
    let mut rx = Rx::new(8);
    let a = rx.fr(
        1,
        &Frame::Offer {
            offer: [1; 8],
            entries: vec![OfferEntry {
                id: [3; 16],
                size: 256_001,
            }],
        },
    );
    assert_eq!(want(&a).map(|w| (w.1, w.2)), Some((0, 0)));
    assert_eq!(rx.e.reserved_slots(), 0);
    assert_eq!(rx.e.receiving_buffer_bytes(), 0);
    // a clip header with 256,001 bytes fails header validation
    let mut rng = StdRng::seed_from_u64(7);
    let pair = libsignal_protocol::KeyPair::generate(&mut rng);
    let big = forge(
        &pair,
        7,
        header::Kind::Clip,
        header::Container::Mp4,
        mp4(256_001),
        now_s(),
        now_s() - 5,
        CLIP_W,
        CLIP_H,
        CLIP_MS,
    );
    let mut rx = Rx::new(9);
    let o = [5u8; 8];
    // offered as 256,000 (the largest admissible) while the head says 256,001
    let a = rx.fr(
        1,
        &Frame::Offer {
            offer: o,
            entries: vec![OfferEntry {
                id: big.id,
                size: 256_000,
            }],
        },
    );
    assert!(want(&a).is_some());
    let a = rx.head(1, o, 0, &big);
    assert!(stop_reason(&a).is_some());
    assert_eq!(rx.e.receiving_buffer_bytes(), 0);
}

// ---- the engine under random input ----

fn check_invariants(e: &Engine<StdRng>) {
    assert!(e.reserved_slots() <= SLOTS_PHONE, "slots");
    assert!(e.reserved_bytes() <= RESERVED_BYTES_PHONE, "reserved bytes");
    assert!(
        e.receiving_buffer_bytes() as u64 <= RESERVED_BYTES_PHONE,
        "buffers never exceed what was reserved"
    );
    assert!(e.dedupe_len() <= DEDUPE_CAPACITY);
    for id in e.held_ids() {
        let h = e.held(&id).unwrap();
        assert_eq!(
            header::sha256(&h.media),
            h.header.media_hash,
            "never a flare whose hash is wrong"
        );
        assert!(header::verify(
            &h.header.public_key,
            &h.header_bytes,
            &h.signature
        ));
        assert_eq!(header::flare_id(&h.header_bytes, &h.signature), id);
        assert_eq!(h.media.len() as u32, h.header.media_size);
    }
    for l in 1..=4 {
        if let Some(c) = e.link_credits(l) {
            assert!(c <= CREDITS_PER_LINK);
        }
    }
}

#[test]
fn the_engine_survives_random_input_and_keeps_its_invariants() {
    let library: Vec<Flare> = (0..5)
        .map(|i| {
            make_flare(
                200 + i,
                photo_request(1, 10_000 + 7_000 * i as usize, 5, T0_WALL),
                T0_WALL,
            )
        })
        .chain([make_flare(
            210,
            clip_request(1, 60_000, 5, T0_WALL),
            T0_WALL,
        )])
        .collect();
    for seed in 0..40u64 {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut e = engine(1000 + seed);
        let mut t = 0u64;
        start(&mut e, at(0));
        let mut offers: Vec<([u8; 8], usize)> = vec![];
        let mut pending_sends: Vec<(u64, u64)> = vec![];
        let mut inspects: Vec<(u64, u64, FlareId, Vec<u8>)> = vec![];
        for _ in 0..600 {
            t += rng.random_range(0..2_000);
            let link = rng.random_range(1..=4u64);
            let flare = &library[rng.random_range(0..library.len())];
            let input = match rng.random_range(0..16) {
                0 => Input::LinkUp {
                    link,
                    transport: host::Transport::Wifi,
                },
                1 if rng.random_bool(0.2) => Input::LinkDown { link },
                2 | 3 => {
                    let mut o = [0u8; 8];
                    rng.fill_bytes(&mut o);
                    offers.push((o, rng.random_range(0..library.len())));
                    let n = rng.random_range(1..=3);
                    let es = (0..n)
                        .map(|_| library[rng.random_range(0..library.len())].offer_entry())
                        .collect();
                    Input::Frame {
                        link,
                        frame_type: 32,
                        bytes: Frame::Offer {
                            offer: o,
                            entries: es,
                        }
                        .encode()[1..]
                            .to_vec(),
                    }
                }
                4 | 5 => {
                    let (o, _) = offers
                        .get(rng.random_range(0..offers.len().max(1)))
                        .copied()
                        .unwrap_or(([0; 8], 0));
                    Input::Frame {
                        link,
                        frame_type: 34,
                        bytes: flare.head(o, rng.random_range(0..3)),
                    }
                }
                6..=8 => {
                    let (o, _) = offers
                        .get(rng.random_range(0..offers.len().max(1)))
                        .copied()
                        .unwrap_or(([0; 8], 0));
                    let idx = rng.random_range(0..frames::chunk_count(flare.size));
                    let mut p = flare.chunk(o, rng.random_range(0..3), idx);
                    if rng.random_bool(0.1) {
                        let i = rng.random_range(10..p.len());
                        p[i] ^= 1;
                    }
                    Input::Frame {
                        link,
                        frame_type: 35,
                        bytes: p,
                    }
                }
                9 => {
                    let ty = rng.random_range(32..=36u8);
                    let len = rng.random_range(0..400);
                    let mut p = vec![0u8; len];
                    rng.fill_bytes(&mut p);
                    Input::Frame {
                        link,
                        frame_type: ty,
                        bytes: p,
                    }
                }
                10 => {
                    let (o, _) = offers
                        .get(rng.random_range(0..offers.len().max(1)))
                        .copied()
                        .unwrap_or(([0; 8], 0));
                    Input::Frame {
                        link,
                        frame_type: 33,
                        bytes: Frame::Want {
                            offer: o,
                            status: rng.random_range(0..4),
                            map: rng.random_range(0..8),
                        }
                        .encode()[1..]
                            .to_vec(),
                    }
                }
                11 => Input::Post(photo_request(rng.random(), 5_000, 5, T0_WALL + t)),
                12 if !pending_sends.is_empty() => {
                    let (l, f) = pending_sends.remove(rng.random_range(0..pending_sends.len()));
                    if rng.random_bool(0.5) {
                        Input::Written {
                            link: l,
                            frame: f,
                            millis: rng.random_range(0..50),
                            ok: true,
                        }
                    } else {
                        Input::Dropped { link: l, frame: f }
                    }
                }
                13 if !inspects.is_empty() => {
                    let (s, op, fl, m) = inspects.remove(rng.random_range(0..inspects.len()));
                    let r = match rng.random_range(0..6) {
                        0 => InspectResult::Failed,
                        1 => InspectResult::Paused,
                        _ => honest_facts(&m),
                    };
                    Input::Inspected {
                        session: s,
                        op,
                        flare: fl,
                        result: r,
                    }
                }
                14 => match rng.random_range(0..4) {
                    0 => Input::Hide(HideTarget::Flare(flare.id)),
                    1 => Input::Overload { link },
                    2 => Input::Settings {
                        settings: settings(rng.random_bool(0.85)),
                        flags: Flags::NONE,
                    },
                    _ => Input::HideMeNow,
                },
                _ => Input::Tick,
            };
            let now = at(t);
            let acts = e.step(now, input);
            for a in &acts {
                match a {
                    Action::Send { link, frame_id, .. } => pending_sends.push((*link, *frame_id)),
                    Action::Inspect {
                        session,
                        op,
                        flare,
                        media,
                    } => inspects.push((*session, *op, *flare, media.clone())),
                    Action::Delete { flare } => {
                        e.step(now, Input::Release { flare: *flare });
                    }
                    _ => {}
                }
            }
            check_invariants(&e);
        }
        // switch everything off: nothing may be left behind
        e.step(at(t + 1), Input::HideMeNow);
        assert_eq!(e.held_ids().len(), 0);
        assert_eq!(e.reserved_slots(), 0);
        assert_eq!(e.receiving_buffer_bytes(), 0);
    }
}

// ---- rogues ----

#[test]
fn a_rogue_with_a_new_key_per_flare_is_limited_by_the_cap_not_the_signature() {
    let mut rx = Rx::new(300);
    let mut delivered = 0;
    let mut busy = 0;
    // 200 flares in one minute, each signed by a fresh key
    for i in 0..200u64 {
        let f = make_flare(5_000 + i, photo_request(i, 1_000, 5, T0_WALL), T0_WALL);
        let (o, a) = rx.offer(1, &[&f]);
        match want(&a).map(|w| w.2) {
            Some(1) => {
                rx.head(1, o, 0, &f);
                let last = rx.chunk(1, o, 0, &f, 0);
                let r = rx.inspect_ok(&last);
                delivered += r
                    .iter()
                    .filter(|x| matches!(x, Action::Deliver { .. }))
                    .count();
            }
            _ => busy += 1,
        }
        rx.adv(290);
    }
    // 200 offers over 58 seconds: no more than 40 got through
    assert_eq!(delivered, 40);
    assert_eq!(busy, 160);
    assert!(rx.e.held_ids().len() <= 40);
}

#[test]
fn one_link_inventing_two_hundred_maximum_flares_a_minute_is_held_to_its_gate() {
    let mut gate = FlareGate::new();
    let mut closed_at = None;
    let mut t = 0u64;
    'outer: for flare in 0..200u64 {
        for frame in 0..17 {
            let size = if frame == 0 { 164 } else { 16_399 };
            t += 2;
            if gate.charge(1, t, size) == Verdict::LinkOver {
                closed_at = Some(flare);
                break 'outer;
            }
        }
    }
    let n = closed_at.expect("the link is closed by its own allowance");
    assert!(n <= 45, "closed within the first flares past 40 ({n})");
}

#[test]
fn a_flood_of_garbage_closes_or_strikes_the_link_and_stores_nothing() {
    let mut rx = Rx::new(310);
    let mut rng = StdRng::seed_from_u64(31);
    let mut closed = false;
    for _ in 0..50 {
        let mut p = vec![0u8; 159];
        rng.fill_bytes(&mut p);
        let a = rx.raw(1, frames::FLARE_HEAD, p);
        if has_close(&a) {
            closed = true;
            break;
        }
    }
    assert!(
        closed,
        "unsolicited heads are strikes and three close the link"
    );
    assert!(rx.e.held_ids().is_empty());
    assert_eq!(rx.e.reserved_slots(), 0);
}
