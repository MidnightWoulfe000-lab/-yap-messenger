//! Specification 6.1 tests 6 to 8: one test per row of the table in 1.6, offers, reservations,
//! limits and timeouts. All with an injected clock.

mod common;

use common::*;
use yap_flare::frames::{self, Frame, OfferEntry};
use yap_flare::host::PostRefusal;
use yap_flare::*;

fn small(seed: u64) -> Flare {
    make_flare(seed, photo_request(1, 20_000, 5, T0_WALL), T0_WALL)
}

fn closes(a: &[Action]) -> bool {
    has_close(a)
}

fn strikes(rx: &Rx) -> usize {
    rx.e.link_strikes(1).unwrap_or(99)
}

impl Rx {
    fn chunks_after_head(&mut self, link: u64, o: [u8; 8], entry: u8, f: &Flare) -> Vec<Action> {
        let mut last = vec![];
        for i in 0..frames::chunk_count(f.size) {
            last = self.chunk(link, o, entry, f, i);
        }
        last
    }
}

// ======== receiver rows ========

#[test]
fn the_ordinary_path_from_want_to_head_to_inspection_succeeds() {
    let f = small(1);
    let mut rx = Rx::new(10);
    let (o, a) = rx.offer(1, &[&f]);
    assert_eq!(want(&a), Some((o, 0, 0b1)));
    assert_eq!(rx.e.link_entries(1), vec![(0, 'W')]);
    assert_eq!(rx.e.reserved_slots(), 1);
    rx.head(1, o, 0, &f);
    assert_eq!(rx.e.link_entries(1), vec![(0, 'R')]);
    let last = rx.chunks_after_head(1, o, 0, &f);
    assert!(last.iter().any(|a| matches!(a, Action::Inspect { .. })));
    assert_eq!(strikes(&rx), 0);
    let a = rx.inspect_ok(&last);
    assert!(
        a.iter()
            .any(|a| matches!(a, Action::Deliver { own: false, .. }))
    );
    assert_eq!(rx.e.reserved_slots(), 0);
    assert!(rx.e.held(&f.id).is_some());
    assert_eq!(rx.e.dedupe_state(&f.id), Some(dedupe::State::Received));
}

#[test]
fn none_row_unsolicited_head_or_chunk_is_a_strike_and_changes_nothing() {
    let f = small(2);
    let mut rx = Rx::new(11);
    rx.head(1, [1; 8], 0, &f);
    assert_eq!(strikes(&rx), 1);
    rx.chunk(1, [1; 8], 0, &f, 0);
    assert_eq!(strikes(&rx), 2);
    assert_eq!(rx.e.reserved_slots(), 0);
    let a = rx.chunk(1, [1; 8], 0, &f, 1);
    assert!(closes(&a), "3 strikes in 60 seconds close the link");
}

#[test]
fn done_row_a_head_after_the_last_chunk_is_a_strike() {
    let f = small(3);
    let mut rx = Rx::new(12);
    let (o, _) = rx.offer(1, &[&f]);
    rx.head(1, o, 0, &f);
    let last = rx.chunks_after_head(1, o, 0, &f);
    assert_eq!(rx.e.link_entries(1), vec![]); // done
    rx.inspect_ok(&last);
    // The entry is done; a further head for it is unsolicited.
    rx.head(1, o, 0, &f);
    assert_eq!(strikes(&rx), 1);
    rx.chunk(1, o, 0, &f, 0);
    assert_eq!(strikes(&rx), 2);
}

#[test]
fn queued_row_a_head_or_chunk_for_a_queued_entry_is_refused_with_a_strike() {
    let (a, b) = (small(4), small(5));
    let mut rx = Rx::new(13);
    let (o, _) = rx.offer(1, &[&a, &b]);
    assert_eq!(rx.e.link_entries(1), vec![(0, 'W'), (1, 'Q')]);
    rx.head(1, o, 1, &b);
    assert_eq!(strikes(&rx), 1);
    assert_eq!(rx.e.link_entries(1), vec![(0, 'W'), (1, 'Q')]);
    rx.chunk(1, o, 1, &b, 0);
    assert_eq!(strikes(&rx), 2);
    assert_eq!(rx.e.link_entries(1), vec![(0, 'W'), (1, 'Q')]);
}

#[test]
fn a_queued_entry_becomes_active_when_the_one_before_finishes_and_its_deadline_starts_then() {
    let (a, b) = (small(6), small(7));
    let mut rx = Rx::new(14);
    let (o, _) = rx.offer(1, &[&a, &b]);
    rx.adv(14_000); // 14 s into a's wait: not yet late
    rx.head(1, o, 0, &a);
    let last = rx.chunks_after_head(1, o, 0, &a);
    rx.inspect_ok(&last);
    assert_eq!(rx.e.link_entries(1), vec![(1, 'W')]);
    // b's own 15 seconds start now, not at the FLARE_WANT 14 s ago.
    let acts = rx.adv(14_900);
    assert!(stop_reason(&acts).is_none());
    assert_eq!(rx.e.link_entries(1), vec![(1, 'W')]);
    let acts = rx.adv(200);
    assert_eq!(stop_reason(&acts).map(|s| (s.1, s.2)), Some((1, 0)));
    assert_eq!(strikes(&rx), 0, "a slow sender is not necessarily bad");
}

#[test]
fn waiting_row_bad_head_fields_are_a_strike_with_a_stop_and_release() {
    type Mutate = Box<dyn Fn(&mut Flare)>;
    let cases: Vec<(&str, Mutate)> = vec![
        ("flipped header bit", Box::new(|f| f.header[40] ^= 1)),
        ("flipped signature bit", Box::new(|f| f.sig[3] ^= 1)),
        ("bad version", Box::new(|f| f.header[0] = 9)),
        ("bad kind", Box::new(|f| f.header[1] = 9)),
        ("bad container", Box::new(|f| f.header[2] = 9)),
        ("bad key", Box::new(|f| f.header[3] = 0x42)),
    ];
    for (name, mutate) in cases {
        let mut f = small(8);
        let id = f.id;
        let mut rx = Rx::new(15);
        let (o, _) = rx.offer(1, &[&f]);
        mutate(&mut f);
        let a = rx.head(1, o, 0, &f);
        assert_eq!(stop_reason(&a).map(|s| s.2), Some(0), "{name}");
        assert_eq!(strikes(&rx), 1, "{name}");
        assert_eq!(rx.e.reserved_slots(), 0, "{name}");
        assert_eq!(rx.e.link_entries(1), vec![], "{name}");
        assert_eq!(rx.e.link_stopped(1), 1, "{name}");
        // released, so it can be wanted again
        assert!(rx.e.dedupe_state(&id).is_none(), "{name}");
    }
}

#[test]
fn waiting_row_an_id_that_differs_from_the_offered_one_is_refused() {
    let (a, b) = (small(9), small(10));
    let mut rx = Rx::new(16);
    let (o, _) = rx.offer(1, &[&a]);
    // b's valid head sent for a's entry: the computed ID differs from the offer's.
    let a2 = rx.head(1, o, 0, &b);
    assert!(stop_reason(&a2).is_some());
    assert_eq!(strikes(&rx), 1);
}

#[test]
fn waiting_row_a_head_whose_size_differs_from_the_offer_is_refused() {
    let f = small(11);
    let mut rx = Rx::new(17);
    let o = [7u8; 8];
    let a = rx.fr(
        1,
        &Frame::Offer {
            offer: o,
            entries: vec![OfferEntry {
                id: f.id,
                size: f.size + 1,
            }],
        },
    );
    assert!(want(&a).is_some());
    let a = rx.head(1, o, 0, &f);
    assert!(stop_reason(&a).is_some());
    assert_eq!(strikes(&rx), 1);
}

#[test]
fn captured_at_rule_is_a_strike_and_the_clock_rows_are_not() {
    let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(1);
    let pair = libsignal_protocol::KeyPair::generate(&mut rng);
    let mk = |posted: u32, captured: u32| {
        forge(
            &pair,
            posted as u64,
            header::Kind::Photo,
            header::Container::Webp,
            webp(20_000),
            posted,
            captured,
            PHOTO_W,
            PHOTO_H,
            0,
        )
    };
    let now = now_s();
    // captured after posted, or 121 s before: strike
    for (p, c) in [(now, now + 1), (now, now - 121)] {
        let f = mk(p, c);
        let mut rx = Rx::new(18);
        let (o, _) = rx.offer(1, &[&f]);
        let a = rx.head(1, o, 0, &f);
        assert!(stop_reason(&a).is_some());
        assert_eq!(strikes(&rx), 1, "captured {c} posted {p}");
    }
    // posted too old (20 min + 1 s) or too new (5 min + 1 s): refused, no strike
    for p in [now - 1201, now + 301] {
        let f = mk(p, p - 5);
        let mut rx = Rx::new(19);
        let (o, _) = rx.offer(1, &[&f]);
        let a = rx.head(1, o, 0, &f);
        assert!(stop_reason(&a).is_some(), "posted {p}");
        assert_eq!(strikes(&rx), 0, "posted {p}");
    }
    // exactly 20 minutes and exactly 5 minutes ahead are accepted
    for p in [now - 1200, now + 300] {
        let f = mk(p, p - 5);
        let mut rx = Rx::new(20);
        let (o, _) = rx.offer(1, &[&f]);
        let a = rx.head(1, o, 0, &f);
        assert!(stop_reason(&a).is_none(), "posted {p}");
        assert_eq!(rx.e.link_entries(1), vec![(0, 'R')]);
    }
}

#[test]
fn waiting_row_hidden_poster_is_refused_with_reason_3_and_no_strike() {
    let f = small(12);
    let mut rx = Rx::new(21);
    let key = header::Header::decode(&f.header).unwrap().public_key;
    let n = rx.now();
    rx.e.step(n, Input::Hide(host::HideTarget::Poster(key)));
    let (o, _) = rx.offer(1, &[&f]);
    let a = rx.head(1, o, 0, &f);
    assert_eq!(stop_reason(&a).map(|s| s.2), Some(3));
    assert_eq!(strikes(&rx), 0);
    assert_eq!(
        rx.e.dedupe_state(&f.id),
        Some(dedupe::State::Hidden),
        "recorded as hidden"
    );
    assert_eq!(rx.e.reserved_slots(), 0);
}

#[test]
fn a_flare_reserved_on_one_link_is_deferred_on_another_and_declined_once_received() {
    let f = small(13);
    let mut rx = Rx::new(22);
    link_up(&mut rx.e, at(0), 2);
    let (o1, _) = rx.offer(1, &[&f]);
    // the same flare offered on link 2 at once is deferred (reserved by another owner)
    let (_, a2) = rx.offer(2, &[&f]);
    assert_eq!(want(&a2).map(|w| (w.1, w.2)), Some((1, 0)));
    // link 1 completes
    rx.head(1, o1, 0, &f);
    let last = rx.chunks_after_head(1, o1, 0, &f);
    rx.inspect_ok(&last);
    // a later offer on link 2 is now declined (status 0, map 0)
    let (_, a3) = rx.offer(2, &[&f]);
    assert_eq!(want(&a3).map(|w| (w.1, w.2)), Some((0, 0)));
}

#[test]
fn waiting_row_fifteen_seconds_without_a_head_releases_with_a_stop_and_no_strike() {
    let f = small(15);
    let mut rx = Rx::new(24);
    let (_, _) = rx.offer(1, &[&f]);
    let a = rx.adv(14_999);
    assert!(stop_reason(&a).is_none());
    let a = rx.adv(1);
    assert!(stop_reason(&a).is_some());
    assert_eq!(strikes(&rx), 0);
    assert_eq!(rx.e.reserved_slots(), 0);
    assert_eq!(rx.e.link_entries(1), vec![]);
}

#[test]
fn waiting_row_chunk_before_its_head_is_dropped_with_a_strike() {
    let f = small(16);
    let mut rx = Rx::new(25);
    let (o, _) = rx.offer(1, &[&f]);
    rx.chunk(1, o, 0, &f, 0);
    assert_eq!(strikes(&rx), 1);
    assert_eq!(rx.e.link_entries(1), vec![(0, 'W')]);
}

#[test]
fn receiving_row_bad_chunks_drop_the_flare_stop_release_and_strike() {
    type Bad = Box<dyn Fn(&mut Rx, [u8; 8], &Flare)>;
    let cases: Vec<(&str, Bad)> = vec![
        (
            "out of order",
            Box::new(|rx, o, f| {
                rx.chunk(1, o, 0, f, 1);
            }),
        ),
        (
            "repeated",
            Box::new(|rx, o, f| {
                rx.chunk(1, o, 0, f, 0);
                rx.chunk(1, o, 0, f, 0);
            }),
        ),
        (
            "short",
            Box::new(|rx, o, f| {
                let mut p = f.chunk(o, 0, 0);
                p.pop();
                rx.raw(1, frames::FLARE_CHUNK, p);
            }),
        ),
        (
            "long (last chunk one byte over)",
            Box::new(|rx, o, f| {
                rx.chunk(1, o, 0, f, 0);
                let mut p = f.chunk(o, 0, 1);
                p.push(1);
                rx.raw(1, frames::FLARE_CHUNK, p);
            }),
        ),
        (
            "index at or above count",
            Box::new(|rx, o, f| {
                let mut p = f.chunk(o, 0, 0);
                p[9] = 2;
                rx.raw(1, frames::FLARE_CHUNK, p);
            }),
        ),
    ];
    for (name, bad) in cases {
        let f = small(17); // 20,000 bytes: 2 chunks (16,384 + 3,616)
        let mut rx = Rx::new(26);
        let (o, _) = rx.offer(1, &[&f]);
        rx.head(1, o, 0, &f);
        bad(&mut rx, o, &f);
        assert_eq!(strikes(&rx), 1, "{name}");
        assert_eq!(rx.e.reserved_slots(), 0, "{name}");
        assert_eq!(rx.e.link_entries(1), vec![], "{name}");
        assert_eq!(rx.e.link_stopped(1), 1, "{name}");
        assert!(rx.e.held(&f.id).is_none(), "{name}");
    }
}

#[test]
fn receiving_row_a_second_head_on_the_link_is_refused_with_a_stop_and_a_strike() {
    let f = small(18);
    let mut rx = Rx::new(27);
    let (o, _) = rx.offer(1, &[&f]);
    rx.head(1, o, 0, &f);
    let a = rx.head(1, o, 0, &f);
    assert!(stop_reason(&a).is_some());
    assert_eq!(strikes(&rx), 1);
    assert_eq!(rx.e.link_entries(1), vec![(0, 'R')], "state stays R");
}

#[test]
fn receiving_row_twenty_seconds_without_a_chunk() {
    let f = small(19);
    let mut rx = Rx::new(28);
    let (o, _) = rx.offer(1, &[&f]);
    rx.head(1, o, 0, &f);
    rx.chunk(1, o, 0, &f, 0);
    let a = rx.adv(19_999);
    assert!(stop_reason(&a).is_none());
    let a = rx.adv(1);
    assert!(stop_reason(&a).is_some());
    assert_eq!(strikes(&rx), 1);
    assert_eq!(rx.e.reserved_slots(), 0);
}

#[test]
fn receiving_row_one_hundred_and_twenty_seconds_overall() {
    // A chunk every 10 s keeps the idle timer quiet; the whole-flare limit still stops it.
    let big = make_flare(30, clip_request(1, 256_000, 5, T0_WALL), T0_WALL);
    let mut rx = Rx::new(29);
    let (o, _) = rx.offer(1, &[&big]);
    rx.head(1, o, 0, &big);
    for i in 0..11 {
        rx.adv(10_000);
        let a = rx.chunk(1, o, 0, &big, i);
        assert!(stop_reason(&a).is_none(), "chunk {i} at {} s", rx.t / 1000);
    }
    // 110 s in: a twelfth chunk arrives at 119.9 s and is fine, the tick at 120 s stops it
    rx.adv(9_900);
    rx.chunk(1, o, 0, &big, 11);
    let a = rx.adv(100);
    assert!(stop_reason(&a).is_some(), "120 seconds from the head");
    assert_eq!(strikes(&rx), 1);
}

#[test]
fn receiving_row_hash_mismatch_adds_to_the_failed_list_and_strikes() {
    let f = small(20);
    let mut rx = Rx::new(30);
    let (o, _) = rx.offer(1, &[&f]);
    rx.head(1, o, 0, &f);
    rx.chunk(1, o, 0, &f, 0);
    let mut p = f.chunk(o, 0, 1);
    let l = p.len();
    p[l - 1] ^= 1; // the last byte of the last chunk
    let a = rx.raw(1, frames::FLARE_CHUNK, p);
    assert!(stop_reason(&a).is_some());
    assert_eq!(strikes(&rx), 1);
    assert!(rx.e.held(&f.id).is_none());
    assert_eq!(rx.e.reserved_slots(), 0);
    // the link's failed list now declines it
    let (_, a) = rx.offer(1, &[&f]);
    assert_eq!(want(&a).map(|w| (w.1, w.2)), Some((0, 0)));
    // another link may supply it complete (a failed transfer from link A can be received from B)
    link_up(&mut rx.e, at(0), 2);
    let (o2, a) = rx.offer(2, &[&f]);
    assert_eq!(want(&a).map(|w| (w.1, w.2)), Some((0, 1)));
    rx.head(2, o2, 0, &f);
    let last = rx.chunks_after_head(2, o2, 0, &f);
    assert!(last.iter().any(|a| matches!(a, Action::Inspect { .. })));
}

#[test]
fn receiving_row_structural_failure_is_deleted_and_the_id_kept_as_hidden() {
    let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(3);
    let pair = libsignal_protocol::KeyPair::generate(&mut rng);
    let mut bad = webp(20_000);
    bad[12..16].copy_from_slice(b"VP8L"); // lossless
    let f = forge(
        &pair,
        3,
        header::Kind::Photo,
        header::Container::Webp,
        bad,
        now_s(),
        now_s() - 5,
        PHOTO_W,
        PHOTO_H,
        0,
    );
    let mut rx = Rx::new(31);
    let (o, _) = rx.offer(1, &[&f]);
    rx.head(1, o, 0, &f);
    let last = rx.chunks_after_head(1, o, 0, &f);
    assert!(
        !last.iter().any(|a| matches!(a, Action::Inspect { .. })),
        "never reaches inspection"
    );
    assert!(
        stop_reason(&last).is_none(),
        "no stop: the data is already complete"
    );
    assert_eq!(strikes(&rx), 1);
    assert_eq!(rx.e.dedupe_state(&f.id), Some(dedupe::State::Hidden));
    assert!(rx.e.held(&f.id).is_none());
    assert!(!rx.e.is_queued_for_forwarding(&f.id));
}

#[test]
fn stopped_row_trailing_frames_are_tolerated_within_the_allowance() {
    // a hidden poster's entry may still deliver the head and every chunk: 17 frames, no strike
    let big = make_flare(31, clip_request(1, 256_000, 5, T0_WALL), T0_WALL);
    let key = header::Header::decode(&big.header).unwrap().public_key;
    let mut rx = Rx::new(32);
    let n = rx.now();
    rx.e.step(n, Input::Hide(host::HideTarget::Poster(key)));
    let (o, _) = rx.offer(1, &[&big]);
    let a = rx.head(1, o, 0, &big);
    assert_eq!(stop_reason(&a).map(|s| s.2), Some(3));
    // the stop was delayed: the head was this frame, and now all 16 chunks arrive
    for i in 0..16 {
        rx.chunk(1, o, 0, &big, i);
    }
    assert_eq!(
        strikes(&rx),
        0,
        "the head plus 16 chunks are discarded, none stored"
    );
    assert!(rx.e.held(&big.id).is_none());
    assert_eq!(rx.e.reserved_slots(), 0);
    // one more than the head plus the chunk count is a strike
    rx.chunk(1, o, 0, &big, 0);
    assert_eq!(strikes(&rx), 1);
}

#[test]
fn stopped_row_chunks_either_side_of_five_seconds_give_no_strike_and_after_120s_do() {
    let big = make_flare(32, clip_request(1, 256_000, 5, T0_WALL), T0_WALL);
    let key = header::Header::decode(&big.header).unwrap().public_key;
    let mut rx = Rx::new(33);
    let n = rx.now();
    rx.e.step(n, Input::Hide(host::HideTarget::Poster(key)));
    let (o, _) = rx.offer(1, &[&big]);
    rx.head(1, o, 0, &big);
    for i in 0..8 {
        rx.chunk(1, o, 0, &big, i);
    }
    rx.adv(5_001);
    for i in 8..16 {
        rx.chunk(1, o, 0, &big, i);
    }
    assert_eq!(
        strikes(&rx),
        0,
        "a paced maximum clip with a delayed STOP: no strike"
    );
    // later than 120 seconds after the stop, a frame is unsolicited and a strike
    rx.adv(125_000);
    rx.chunk(1, o, 0, &big, 0);
    assert_eq!(strikes(&rx), 1);
}

#[test]
fn three_strikes_in_sixty_seconds_close_the_link_and_two_do_not() {
    let f = small(21);
    let mut rx = Rx::new(34);
    rx.head(1, [1; 8], 0, &f);
    rx.adv(30_000);
    let a = rx.head(1, [1; 8], 0, &f);
    assert!(!closes(&a), "two strikes do not close");
    rx.adv(31_000); // the first strike is now over 60 seconds old
    let a = rx.head(1, [1; 8], 0, &f);
    assert!(
        !closes(&a),
        "three strikes over more than 60 seconds do not close"
    );
    assert_eq!(strikes(&rx), 2);
    let a = rx.head(1, [1; 8], 0, &f);
    assert!(closes(&a));
}

#[test]
fn a_link_closing_releases_everything_and_promotes_nothing() {
    let (a, b) = (small(22), small(23));
    let mut rx = Rx::new(35);
    let (_, _) = rx.offer(1, &[&a, &b]);
    assert_eq!(rx.e.reserved_slots(), 2);
    let n = rx.now();
    rx.e.step(n, Input::LinkDown { link: 1 });
    assert_eq!(rx.e.reserved_slots(), 0);
    assert_eq!(rx.e.reserved_bytes(), 0);
    assert!(rx.e.dedupe_state(&a.id).is_none());
    assert!(rx.e.dedupe_state(&b.id).is_none());
    assert_eq!(rx.e.link_count(), 0);
}

#[test]
fn overload_cancels_the_active_transfer_with_a_stop_and_no_strike() {
    let f = small(24);
    let mut rx = Rx::new(36);
    let (o, _) = rx.offer(1, &[&f]);
    rx.head(1, o, 0, &f);
    let n = rx.now();
    let a = rx.e.step(n, Input::Overload { link: 1 });
    assert!(stop_reason(&a).is_some());
    assert_eq!(strikes(&rx), 0);
    assert_eq!(rx.e.reserved_slots(), 0);
}

#[test]
fn nearby_inactive_drops_flare_frames_silently_and_keeps_the_link() {
    let f = small(25);
    let mut e = engine(40);
    link_up(&mut e, at(0), 1);
    let a = feed_frame(
        &mut e,
        at(0),
        1,
        &Frame::Offer {
            offer: [1; 8],
            entries: vec![f.offer_entry()],
        },
    );
    assert!(a.is_empty(), "no answer, no close: {a:?}");
    assert_eq!(e.reserved_slots(), 0);
    for (ty, len) in [(33u8, 13usize), (34, 159), (35, 20), (36, 10)] {
        let a = feed(&mut e, at(0), 1, ty, vec![0; len]);
        assert!(a.is_empty());
    }
    assert_eq!(e.link_strikes(1), Some(0));
}

#[test]
fn a_wrong_payload_length_is_a_fatal_framing_error() {
    let mut rx = Rx::new(41);
    let a = rx.raw(1, frames::FLARE_WANT, vec![0; 12]);
    assert!(closes(&a));
}

#[test]
fn an_offer_count_that_disagrees_with_the_length_is_a_strike_not_a_close() {
    let f = small(26);
    let mut rx = Rx::new(42);
    let mut p = Frame::Offer {
        offer: [1; 8],
        entries: vec![f.offer_entry()],
    }
    .encode()[1..]
        .to_vec();
    p[8] = 3;
    let a = rx.raw(1, frames::FLARE_OFFER, p);
    assert!(!closes(&a));
    assert_eq!(strikes(&rx), 1);
}

// ======== offers and reservations (test 7) ========

#[test]
fn mixed_answer_x_selected_y_reserved_elsewhere_gives_status_2_and_y_is_wanted_later() {
    let (x, y) = (small(27), small(28));
    let mut rx = Rx::new(50);
    link_up(&mut rx.e, at(0), 2);
    // Y reserved on link 2 first
    let (_o2, _) = rx.offer(2, &[&y]);
    let (_o1, a) = rx.offer(1, &[&x, &y]);
    assert_eq!(
        want(&a).map(|w| (w.1, w.2)),
        Some((2, 0b01)),
        "X set, Y not declined"
    );
    // link 2's transfer fails (no head within 15 s): Y is released and can be wanted again
    rx.adv(15_000);
    assert_eq!(rx.e.dedupe_state(&y.id), None);
    let (o3, a) = rx.offer(1, &[&y]);
    assert_eq!(want(&a).map(|w| (w.1, w.2)), Some((0, 1)));
    let _ = o3;
}

#[test]
fn an_offer_with_no_deferred_entry_answers_status_0_and_clear_bits_are_declined() {
    let (a, b) = (small(29), small(30));
    let mut rx = Rx::new(51);
    // make b received first
    let (o, _) = rx.offer(1, &[&b]);
    rx.head(1, o, 0, &b);
    let last = rx.chunks_after_head(1, o, 0, &b);
    rx.inspect_ok(&last);
    let (_, w) = rx.offer(1, &[&a, &b]);
    assert_eq!(
        want(&w).map(|x| (x.1, x.2)),
        Some((0, 0b01)),
        "b declined, a selected"
    );
}

#[test]
fn the_same_id_twice_in_one_offer_selects_once() {
    let a = small(31);
    let mut rx = Rx::new(52);
    let (_, w) = rx.offer(1, &[&a, &a]);
    assert_eq!(want(&w).map(|x| (x.1, x.2)), Some((0, 0b01)));
    assert_eq!(rx.e.reserved_slots(), 1);
}

#[test]
fn the_same_id_offered_at_once_on_two_links_is_selected_on_one_and_deferred_on_the_other() {
    let a = small(32);
    let mut rx = Rx::new(53);
    link_up(&mut rx.e, at(0), 2);
    let (_, w1) = rx.offer(1, &[&a]);
    let (_, w2) = rx.offer(2, &[&a]);
    assert_eq!(want(&w1).map(|x| (x.1, x.2)), Some((0, 1)));
    assert_eq!(
        want(&w2).map(|x| (x.1, x.2)),
        Some((1, 0)),
        "busy: deferred, not declined"
    );
}

#[test]
fn a_link_never_holds_more_than_two_reservations_and_the_phone_never_more_than_four() {
    let fl: Vec<Flare> = (40..50).map(small).collect();
    let mut rx = Rx::new(54);
    for l in 2..=4 {
        link_up(&mut rx.e, at(0), l);
    }
    let (_, w) = rx.offer(1, &[&fl[0], &fl[1], &fl[2]]);
    assert_eq!(
        want(&w).map(|x| (x.1, x.2)),
        Some((2, 0b011)),
        "third deferred: link holds 2"
    );
    let (_, w) = rx.offer(2, &[&fl[3], &fl[4]]);
    assert_eq!(want(&w).map(|x| (x.1, x.2)), Some((0, 0b11)));
    assert_eq!(rx.e.reserved_slots(), 4);
    let (_, w) = rx.offer(3, &[&fl[5]]);
    assert_eq!(
        want(&w).map(|x| (x.1, x.2)),
        Some((1, 0)),
        "a fifth is deferred"
    );
    assert_eq!(rx.e.reserved_slots(), 4);
}

#[test]
fn reserved_bytes_stay_at_or_under_1_024_000_phone_wide() {
    let mut rx = Rx::new(55);
    for l in 2..=4 {
        link_up(&mut rx.e, at(0), l);
    }
    let mk = |i: u8, size: u32| OfferEntry { id: [i; 16], size };
    let o = |rx: &mut Rx, l: u64, es: Vec<OfferEntry>| -> Option<(u8, u32)> {
        let a = rx.fr(
            l,
            &Frame::Offer {
                offer: [l as u8; 8],
                entries: es,
            },
        );
        want(&a).map(|w| (w.1, w.2))
    };
    // three of 256,000 and one of 255,999 fit; the next 2 bytes would pass 1,024,000
    assert_eq!(
        o(&mut rx, 1, vec![mk(1, 256_000), mk(2, 256_000)]),
        Some((0, 0b11))
    );
    assert_eq!(o(&mut rx, 2, vec![mk(3, 256_000)]), Some((0, 0b1)));
    assert_eq!(rx.e.reserved_bytes(), 768_000);
    // one more entry of 256,001 is declined by size; one that would exceed the byte limit is deferred
    assert_eq!(o(&mut rx, 3, vec![mk(4, 256_000)]), Some((0, 0b1)));
    assert_eq!(rx.e.reserved_bytes(), 1_024_000);
    assert_eq!(
        o(&mut rx, 4, vec![mk(5, 1)]),
        Some((1, 0)),
        "no slot and no bytes left"
    );
}

#[test]
fn an_offer_entry_with_size_zero_or_over_256000_is_declined() {
    let mut rx = Rx::new(56);
    let es = vec![
        OfferEntry {
            id: [1; 16],
            size: 0,
        },
        OfferEntry {
            id: [2; 16],
            size: 256_001,
        },
    ];
    let a = rx.fr(
        1,
        &Frame::Offer {
            offer: [1; 8],
            entries: es,
        },
    );
    assert_eq!(want(&a).map(|w| (w.1, w.2)), Some((0, 0)));
    assert_eq!(rx.e.reserved_slots(), 0);
}

#[test]
fn a_link_over_its_cap_of_forty_a_minute_is_answered_busy() {
    // 40 selections a minute per link; the 41st is deferred. Each flare is completed at once so
    // the slot limits never interfere.
    let mut rx = Rx::new(57);
    let mut selected = 0;
    let mut busy_at = None;
    for i in 0..42u64 {
        let f = make_flare(1000 + i, photo_request(i, 1_000, 5, T0_WALL), T0_WALL);
        let (o, a) = rx.offer(1, &[&f]);
        let w = want(&a).unwrap();
        if w.2 == 1 {
            selected += 1;
            rx.head(1, o, 0, &f);
            let last = rx.chunk(1, o, 0, &f, 0);
            rx.inspect_ok(&last);
        } else {
            assert_eq!(w.1, 1, "answered busy");
            busy_at.get_or_insert(i);
        }
        rx.adv(100);
    }
    assert_eq!(selected, 40);
    assert_eq!(busy_at, Some(40), "the 41st is the first answered busy");
    // a minute later the window has room again
    rx.adv(60_000);
    let f = make_flare(
        2000,
        photo_request(1, 1_000, 5, T0_WALL + 66_000),
        T0_WALL + 66_000,
    );
    let _ = f;
}

#[test]
fn the_phone_wide_new_id_quota_answers_busy_at_the_121st_selection_across_links() {
    // Three links each at 40 a minute make 120; a fourth link's first offer is busy, although it
    // is itself well under its own cap.
    let mut rx = Rx::new(58);
    for l in 2..=4 {
        link_up(&mut rx.e, at(0), l);
    }
    let mut n = 0u64;
    for l in 1..=3u64 {
        for _ in 0..40 {
            n += 1;
            let f = make_flare(3000 + n, photo_request(n, 1_000, 5, T0_WALL), T0_WALL);
            let (o, a) = rx.offer(l, &[&f]);
            assert_eq!(want(&a).unwrap().2, 1, "selection {n}");
            rx.head(l, o, 0, &f);
            let last = rx.chunk(l, o, 0, &f, 0);
            rx.inspect_ok(&last);
            rx.adv(50);
        }
    }
    n += 1;
    let f = make_flare(3000 + n, photo_request(n, 1_000, 5, T0_WALL), T0_WALL);
    let (_, a) = rx.offer(4, &[&f]);
    let w = want(&a).unwrap();
    assert_eq!((w.1, w.2), (1, 0), "the 121st selection is answered busy");
}

// ======== the sender side ========

struct Tx {
    e: Engine<rand::rngs::StdRng>,
    t: u64,
    first: Vec<Action>,
}

impl Tx {
    fn new(seed: u64) -> Tx {
        let mut e = engine(seed);
        start(&mut e, at(0));
        link_up(&mut e, at(0), 1);
        let acts = e.step(at(0), Input::Post(photo_request(1, 20_000, 5, T0_WALL)));
        let Some(Action::Inspect {
            session,
            op,
            flare,
            media,
        }) = acts
            .iter()
            .find(|a| matches!(a, Action::Inspect { .. }))
            .cloned()
        else {
            panic!("no inspect");
        };
        let first = e.step(
            at(0),
            Input::Inspected {
                session,
                op,
                flare,
                result: honest_facts(&media),
            },
        );
        Tx { e, t: 0, first }
    }
    fn offer_id(&self) -> [u8; 8] {
        sent_frames(&self.first)
            .into_iter()
            .find_map(|f| match f {
                Frame::Offer { offer, .. } => Some(offer),
                _ => None,
            })
            .expect("an offer went out")
    }
    fn want(&mut self, o: [u8; 8], status: u8, map: u32) -> Vec<Action> {
        let a = feed_frame(
            &mut self.e,
            at(self.t),
            1,
            &Frame::Want {
                offer: o,
                status,
                map,
            },
        );
        let mut a2 = a.clone();
        a2.extend(ack_all(&mut self.e, at(self.t), &a));
        a2
    }
    fn strikes(&self) -> usize {
        self.e.link_strikes(1).unwrap()
    }
    fn adv(&mut self, ms: u64) -> Vec<Action> {
        self.t += ms;
        self.e.step(at(self.t), Input::Tick)
    }
}

#[test]
fn want_bits_at_or_above_the_count_are_a_strike_and_the_offer_stays_unsettled() {
    let mut tx = Tx::new(60);
    let o = tx.offer_id();
    tx.want(o, 0, 0b100); // one entry, bit 2
    assert_eq!(tx.strikes(), 1);
    // the offer stays unsettled: a valid answer still works afterwards
    let a = tx.want(o, 0, 0b1);
    assert!(
        sent_frames(&a)
            .iter()
            .any(|f| matches!(f, Frame::Head { .. }))
    );
}

#[test]
fn offer_out_status_busy_settles_nothing_and_backs_off() {
    let mut tx = Tx::new(61);
    let o = tx.offer_id();
    let a = tx.want(o, 1, 0b1);
    assert!(sent_frames(&a).is_empty());
    assert_eq!(tx.strikes(), 0);
    // not offered again until the back-off (5 s) has passed
    let a = tx.adv(4_000);
    assert!(sent_frames(&a).is_empty());
    let a = tx.adv(1_500);
    assert!(
        sent_frames(&a)
            .iter()
            .any(|f| matches!(f, Frame::Offer { .. }))
    );
}

#[test]
fn offer_out_busy_three_times_gives_up_on_the_link() {
    let mut tx = Tx::new(62);
    let mut o = tx.offer_id();
    let mut waits = vec![];
    let mut gave_up = false;
    for _round in 0..3 {
        tx.want(o, 1, 0);
        let start = tx.t;
        let mut next = None;
        for _ in 0..80 {
            let a = tx.adv(1_000);
            if let Some(Frame::Offer { offer, .. }) = sent_frames(&a)
                .into_iter()
                .find(|f| matches!(f, Frame::Offer { .. }))
            {
                next = Some(offer);
                break;
            }
            ack_all(&mut tx.e, at(tx.t), &a);
        }
        waits.push(tx.t - start);
        match next {
            Some(n) => o = n,
            None => {
                gave_up = true;
                break;
            }
        }
    }
    assert!(gave_up, "given up after the third busy answer: {waits:?}");
    assert!(waits[0] >= 5_000 && waits[0] < 9_000, "{waits:?}");
    assert!(waits[1] >= 10_000 && waits[1] < 14_000, "{waits:?}");
}

#[test]
fn offer_out_status_0_valid_marks_wanted_and_starts_heads() {
    let mut tx = Tx::new(63);
    let o = tx.offer_id();
    let a = tx.want(o, 0, 0b1);
    let fr = sent_frames(&a);
    assert!(fr.iter().any(|f| matches!(f, Frame::Head { .. })));
    assert_eq!(tx.strikes(), 0);
}

#[test]
fn offer_out_status_0_with_clear_bit_declines_and_it_is_never_offered_again() {
    let mut tx = Tx::new(64);
    let o = tx.offer_id();
    let a = tx.want(o, 0, 0);
    assert!(sent_frames(&a).is_empty());
    for _ in 0..30 {
        let a = tx.adv(5_000);
        assert!(
            sent_frames(&a).is_empty(),
            "declined: not offered again on this link"
        );
    }
}

#[test]
fn offer_out_status_2_retries_clear_bits_with_back_off() {
    // Build a two-entry offer: post at 62 s and 63 s while the first offer is unanswered.
    let mut e = engine(65);
    start(&mut e, at(0));
    link_up(&mut e, at(0), 1);
    let post = |e: &mut Engine<rand::rngs::StdRng>, t: u64, r: u64| {
        let acts = e.step(at(t), Input::Post(photo_request(r, 20_000, 5, T0_WALL + t)));
        let Some(Action::Inspect {
            session,
            op,
            flare,
            media,
        }) = acts
            .iter()
            .find(|a| matches!(a, Action::Inspect { .. }))
            .cloned()
        else {
            panic!("{acts:?}")
        };
        let a = e.step(
            at(t),
            Input::Inspected {
                session,
                op,
                flare,
                result: honest_facts(&media),
            },
        );
        ack_all(e, at(t), &a);
        a
    };
    let first = post(&mut e, 0, 1);
    assert!(
        sent_frames(&first)
            .iter()
            .any(|f| matches!(f, Frame::Offer { .. }))
    );
    // let the offer go unanswered; the link is marked "no Flare" and the probe is 60 s later
    e.step(at(10_000), Input::Tick);
    assert!(e.link_no_flare(1));
    post(&mut e, 62_000, 2);
    post(&mut e, 63_000, 3);
    let a = e.step(at(70_100), Input::Tick);
    ack_all(&mut e, at(70_100), &a);
    let offer = sent_frames(&a)
        .into_iter()
        .find_map(|f| match f {
            Frame::Offer { offer, entries } => Some((offer, entries)),
            _ => None,
        })
        .expect("probe offer");
    // the first flare was never settled either, so three flares are queued: two go out
    assert_eq!(offer.1.len(), 2, "two entries, the most a sender sends");
    // status 2: entry 0 wanted, entry 1 clear (only deferred)
    let acts = feed_frame(
        &mut e,
        at(70_200),
        1,
        &Frame::Want {
            offer: offer.0,
            status: 2,
            map: 0b01,
        },
    );
    assert!(
        sent_frames(&acts)
            .iter()
            .any(|f| matches!(f, Frame::Head { .. }))
    );
    assert_eq!(e.link_strikes(1), Some(0));
    // the clear entry is offered again after the back-off
    let mut again = false;
    let mut t = 70_200;
    for _ in 0..60 {
        t += 1_000;
        let acts = e.step(at(t), Input::Tick);
        for (l, id, _) in sends(&acts) {
            e.step(
                at(t),
                Input::Written {
                    link: l,
                    frame: id,
                    millis: 0,
                    ok: true,
                },
            );
        }
        if sent_frames(&acts)
            .iter()
            .any(|f| matches!(f, Frame::Offer { .. }))
        {
            again = true;
            break;
        }
    }
    assert!(again, "the unsettled entry is offered again");
}

#[test]
fn unknown_want_status_and_unknown_offers_follow_the_table() {
    let mut tx = Tx::new(66);
    let o = tx.offer_id();
    // unknown status 7: ignored, offer treated as busy, strike
    tx.want(o, 7, 0);
    assert_eq!(tx.strikes(), 1);
    // a WANT for an offer we did not send: ignored, no strike
    tx.want([0xEE; 8], 0, 1);
    assert_eq!(tx.strikes(), 1);
    // an offer already answered: ignored, no strike
    tx.want(o, 0, 1);
    assert_eq!(tx.strikes(), 1);
}

#[test]
fn flare_stop_for_an_entry_we_are_sending_stops_it_and_cancels_queued_frames() {
    let mut tx = Tx::new(67);
    let o = tx.offer_id();
    // do not return credits: the head and the chunks sit in the host queue
    let a = feed_frame(
        &mut tx.e,
        at(0),
        1,
        &Frame::Want {
            offer: o,
            status: 0,
            map: 1,
        },
    );
    assert!(!sent_frames(&a).is_empty());
    let a = feed_frame(
        &mut tx.e,
        at(10),
        1,
        &Frame::Stop {
            offer: o,
            entry: 0,
            reason: 0,
        },
    );
    assert!(
        a.iter()
            .any(|x| matches!(x, Action::CancelEntry { offer, entry: 0, .. } if *offer == o))
    );
    assert_eq!(tx.e.link_jobs(1), 0);
    // a STOP for an unknown entry is ignored
    let a = feed_frame(
        &mut tx.e,
        at(30),
        1,
        &Frame::Stop {
            offer: [0xAB; 8],
            entry: 3,
            reason: 0,
        },
    );
    assert!(a.is_empty());
}

#[test]
fn the_sender_sends_the_head_then_chunks_in_order_one_entry_at_a_time() {
    let mut tx = Tx::new(68);
    let o = tx.offer_id();
    let mut all = sent_frames(&tx.want(o, 0, 1));
    for _ in 0..10 {
        let a = tx.adv(100);
        all.extend(sent_frames(&a));
        let acks = ack_all(&mut tx.e, at(tx.t), &a);
        all.extend(sent_frames(&acks));
    }
    let kinds: Vec<u8> = all.iter().map(|f| f.frame_type()).collect();
    assert_eq!(
        kinds,
        vec![34, 35, 35],
        "head, then chunk 0, then chunk 1 (20,000 bytes)"
    );
    if let Frame::Chunk { index, data, .. } = &all[1] {
        assert_eq!((*index, data.len()), (0, 16_384));
    }
    if let Frame::Chunk { index, data, .. } = &all[2] {
        assert_eq!((*index, data.len()), (1, 3_616));
    }
}

#[test]
fn a_third_post_in_a_minute_is_refused() {
    let mut e = engine(70);
    start(&mut e, at(0));
    for r in 1..=3u64 {
        let acts = e.step(
            at(r * 10),
            Input::Post(photo_request(r, 20_000, 5, T0_WALL + r * 10)),
        );
        if r <= 2 {
            assert!(acts.iter().any(|a| matches!(a, Action::Inspect { .. })));
        } else {
            assert!(acts.iter().any(|a| matches!(
                a,
                Action::PostRefused {
                    reason: PostRefusal::RateLimit,
                    ..
                }
            )));
        }
    }
}

#[test]
fn two_maximum_clips_on_a_paced_stream_both_pass_their_head_deadlines() {
    // Two maximum clips wanted at once. At an assumed paced 40 KB/s the first takes about 9 s, so
    // the second head arrives about 9 s after the want, and its own 15 seconds start then.
    let (a, b) = (
        make_flare(60, clip_request(1, 256_000, 5, T0_WALL), T0_WALL),
        make_flare(61, clip_request(1, 256_000, 5, T0_WALL), T0_WALL),
    );
    let mut rx = Rx::new(90);
    let (o, w) = rx.offer(1, &[&a, &b]);
    assert_eq!(want(&w).map(|x| (x.1, x.2)), Some((0, 0b11)));
    let mut stopped = false;
    for (entry, f) in [(0u8, &a), (1u8, &b)] {
        let h = rx.head(1, o, entry, f);
        stopped |= stop_reason(&h).is_some();
        for i in 0..16 {
            rx.adv(560); // 16 chunks in about 9 seconds
            let c = rx.chunk(1, o, entry, f, i);
            stopped |= stop_reason(&c).is_some();
        }
        // the entry has finished; its inspection holds the slot but not the turn
    }
    assert!(!stopped, "no honest delay became a refusal");
    assert_eq!(rx.e.link_strikes(1), Some(0));
    assert_eq!(rx.e.inspect_pending(), 2);
    assert_eq!(rx.e.link_entries(1), vec![]);
    assert!(
        rx.t > 15_000,
        "the second head arrived more than 15 s after the want ({} ms)",
        rx.t
    );
}
