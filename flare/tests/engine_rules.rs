//! Specification 6.1 tests 8 to 14: memory cap, age and deletion, dedupe, the forwarding snapshot,
//! the budget, hiding, and the media and inspection checks.

mod common;

use common::*;
use rand::SeedableRng;
use rand::rngs::StdRng;
use yap_flare::budget::{Enqueue, Forwarder};
use yap_flare::dedupe::{DedupeTable, Owner, State};
use yap_flare::frames::{Frame, OfferEntry};
use yap_flare::host::{HideTarget, InspectFacts, InspectResult, Mime, PostRefusal, Track};
use yap_flare::limits::*;
use yap_flare::*;

fn small(seed: u64) -> Flare {
    make_flare(seed, photo_request(1, 20_000, 5, T0_WALL), T0_WALL)
}

fn tiny(seed: u64) -> Flare {
    make_flare(seed, photo_request(1, 1_000, 5, T0_WALL), T0_WALL)
}

fn offers_to(actions: &[Action], link: u64) -> Vec<Vec<FlareId>> {
    sends(actions)
        .into_iter()
        .filter(|(l, _, _)| *l == link)
        .filter_map(|(_, _, f)| match frames::parse(f[0], &f[1..]).ok()? {
            Frame::Offer { entries, .. } => Some(entries.iter().map(|e| e.id).collect()),
            _ => None,
        })
        .collect()
}

fn count_sends(actions: &[Action], link: u64) -> usize {
    sends(actions).iter().filter(|(l, _, _)| *l == link).count()
}

// ======== test 8: the memory cap ========

#[test]
fn the_store_cap_is_the_lower_of_195_mib_and_a_quarter_of_the_heap() {
    assert_eq!(store_cap(256 * 1024 * 1024), 64 * 1024 * 1024);
    assert_eq!(store_cap(1024 * 1024 * 1024), STORE_WORST_CASE_BYTES);
    assert_eq!(store_cap(0), 0);
}

fn store_cap(heap: u64) -> usize {
    limits::store_cap_for_heap(heap)
}

#[test]
fn a_full_store_deletes_the_oldest_flare_first_and_never_one_mid_transfer() {
    let cfg = Config {
        store_cap_bytes: 50_000,
        boot_count: 1,
    };
    let mut e = Engine::new(cfg, StdRng::seed_from_u64(1));
    start(&mut e, at(0));
    link_up(&mut e, at(0), 1);
    link_up(&mut e, at(0), 2);
    let mut rx = Rx { e, t: 0, offers: 0 };
    let (a, b, c) = (small(1), small(2), small(3)); // 20,000 bytes each
    rx.receive(1, &a);
    rx.adv(1_000);
    rx.receive(1, &b);
    assert!(rx.e.held(&a.id).is_some() && rx.e.held(&b.id).is_some());
    rx.adv(1_000);
    let acts = rx.receive(1, &c);
    // 60,000 would not fit in 50,000: the oldest (a) is deleted to make room
    assert!(rx.e.held(&a.id).is_none(), "oldest deleted first");
    assert!(rx.e.held(&b.id).is_some());
    assert!(rx.e.held(&c.id).is_some());
    assert!(
        acts.iter()
            .any(|x| matches!(x, Action::Delete { flare } if *flare == a.id))
    );
    assert!(rx.e.store_used() <= 50_000);
    // its dedupe entry stays: it is not accepted again
    assert_eq!(rx.e.dedupe_state(&a.id), Some(State::Received));
}

#[test]
fn a_flare_that_is_being_sent_is_not_evicted() {
    let cfg = Config {
        store_cap_bytes: 600_000,
        boot_count: 1,
    };
    let mut e = Engine::new(cfg, StdRng::seed_from_u64(2));
    start(&mut e, at(0));
    link_up(&mut e, at(0), 1);
    link_up(&mut e, at(0), 2);
    let mut rx = Rx { e, t: 0, offers: 0 };
    let clip = |seed: u64| make_flare(seed, clip_request(1, 256_000, 5, T0_WALL), T0_WALL);
    let (a, b, c) = (clip(4), clip(5), clip(6));
    // a arrives on link 1 and is offered to link 2, which wants it
    let acts = rx.receive(1, &a);
    let o = sent_frames(&acts)
        .into_iter()
        .find_map(|f| match f {
            Frame::Offer { offer, .. } => Some(offer),
            _ => None,
        })
        .unwrap();
    // do not return any credit after the want: the head and three chunks sit in the host queue and
    // the job for the rest stays open, so a is being sent
    let n = rx.now();
    let w = feed_frame(
        &mut rx.e,
        n,
        2,
        &Frame::Want {
            offer: o,
            status: 0,
            map: 1,
        },
    );
    assert_eq!(sent_frames(&w).len(), 4);
    assert_eq!(rx.e.link_jobs(2), 1);
    rx.adv(1_000);
    rx.receive(1, &b);
    rx.adv(1_000);
    // c needs room: the oldest is a, but it is mid-transfer, so b is deleted instead
    rx.receive(1, &c);
    assert!(rx.e.held(&a.id).is_some(), "a is being sent: never evicted");
    assert!(
        rx.e.held(&b.id).is_none(),
        "b, the oldest not being sent, goes"
    );
    assert!(rx.e.held(&c.id).is_some());
}

// ======== test 9: age and deletion ========

#[test]
fn a_wall_clock_that_does_not_fit_a_u32_of_seconds_refuses_to_post() {
    let mut e = engine(9);
    let wall = (u64::from(u32::MAX) + 1) * 1000;
    let now = clock(T0_MONO, wall);
    start(&mut e, now);
    let mut req = photo_request(1, 1_000, 5, T0_WALL);
    req.captured_at_s = u32::MAX;
    let a = e.step(now, Input::Post(req));
    assert!(a.iter().any(|x| matches!(
        x,
        Action::PostRefused {
            reason: PostRefusal::ClockRange,
            ..
        }
    )));
}

#[test]
fn a_wall_clock_that_jumps_does_not_change_any_retention() {
    let f = small(7);
    let mut rx = Rx::new(60);
    rx.receive(1, &f);
    assert!(rx.e.held(&f.id).is_some());
    // 10 minutes of monotonic time pass while the wall clock jumps forward a day
    let n = clock(T0_MONO + 10 * 60_000, T0_WALL + 86_400_000);
    rx.e.step(n, Input::Tick);
    assert!(
        rx.e.held(&f.id).is_some(),
        "a forward jump does not delete early"
    );
    // 20 minutes of monotonic time pass while the wall clock jumps back a day
    let n = clock(T0_MONO + 20 * 60_000, T0_WALL - 86_400_000);
    rx.e.step(n, Input::Tick);
    assert!(
        rx.e.held(&f.id).is_none(),
        "a backward jump does not keep it longer"
    );
    // dedupe keeps going on the monotonic clock too
    assert_eq!(rx.e.dedupe_state(&f.id), Some(State::Received));
    let n = clock(T0_MONO + 25 * 60_000, T0_WALL - 99);
    rx.e.step(n, Input::Tick);
    assert_eq!(
        rx.e.dedupe_state(&f.id),
        Some(State::Received),
        "kept through 25:00"
    );
    let n = clock(T0_MONO + 25 * 60_000 + 1, T0_WALL + 7);
    rx.e.step(n, Input::Tick);
    assert_eq!(rx.e.dedupe_state(&f.id), None, "gone just after 25 minutes");
}

#[test]
fn a_flare_is_deleted_at_twenty_minutes_exactly_and_not_before() {
    let f = small(8);
    let mut rx = Rx::new(61);
    rx.receive(1, &f);
    rx.adv(20 * 60_000 - 1);
    assert!(rx.e.held(&f.id).is_some());
    let a = rx.adv(1);
    assert!(rx.e.held(&f.id).is_none());
    assert!(
        a.iter()
            .any(|x| matches!(x, Action::Delete { flare } if *flare == f.id))
    );
    assert_eq!(rx.e.pending_releases(), 1);
    let n = rx.now();
    rx.e.step(n, Input::Release { flare: f.id });
    assert_eq!(rx.e.pending_releases(), 0);
}

// ======== test 10: dedupe ========

#[test]
fn a_flare_is_never_offered_back_to_the_link_it_came_from_nor_twice_to_one_link() {
    let f = small(9);
    let mut rx = Rx::new(62);
    link_up(&mut rx.e, at(0), 2);
    let acts = rx.receive(1, &f);
    assert!(
        offers_to(&acts, 1).is_empty(),
        "never back to the link it came from"
    );
    let to2 = offers_to(&acts, 2);
    assert_eq!(to2.len(), 1);
    let o = sent_frames(&acts)
        .into_iter()
        .find_map(|x| match x {
            Frame::Offer { offer, .. } => Some(offer),
            _ => None,
        })
        .unwrap();
    // link 2 declines it; it is never offered to link 2 again
    let n = rx.now();
    feed_frame(
        &mut rx.e,
        n,
        2,
        &Frame::Want {
            offer: o,
            status: 0,
            map: 0,
        },
    );
    for _ in 0..40 {
        let a = rx.adv(5_000);
        assert!(offers_to(&a, 2).is_empty());
    }
}

#[test]
fn received_and_hidden_entries_survive_a_hide_and_a_delete_and_end_25_minutes_after_creation() {
    let (a, b) = (small(10), small(11));
    let mut rx = Rx::new(63);
    rx.receive(1, &a);
    rx.adv(60_000);
    rx.receive(1, &b);
    let n = rx.now();
    rx.e.step(n, Input::Hide(HideTarget::Flare(a.id)));
    assert!(rx.e.held(&a.id).is_none());
    assert_eq!(
        rx.e.dedupe_state(&a.id),
        Some(State::Hidden),
        "hiding keeps the entry"
    );
    // a is declined, not accepted again, even after its media is gone
    let (_, w) = rx.offer(1, &[&a]);
    assert_eq!(want(&w).map(|x| (x.1, x.2)), Some((0, 0)));
    // a was created at 0: gone just after 25:00; b was created at 1:00 and lives to 26:00
    rx.adv(25 * 60_000 - 60_000);
    assert!(rx.e.dedupe_state(&a.id).is_some());
    rx.adv(1);
    assert_eq!(rx.e.dedupe_state(&a.id), None);
    assert!(rx.e.dedupe_state(&b.id).is_some());
}

#[test]
fn link_turnover_is_limited_by_the_phone_wide_quota_and_no_entry_is_evicted() {
    // Every minute for 25 minutes, 25 new link handles each offer a flare; the phone-wide quota
    // of 120 selections a minute holds the table to at most 3,000 entries.
    let mut rx = Rx::new(64);
    let mut rng = StdRng::seed_from_u64(77);
    let pair = libsignal_protocol::KeyPair::generate(&mut rng);
    let mut next_link = 100u64;
    let mut seq = 0u64;
    let mut max_table = 0;
    let mut selected_in_minute = [0usize; 25];
    for selected in selected_in_minute.iter_mut() {
        for _ in 0..6 {
            // 6 batches of 25 attempts: 150 attempts a minute, more than the quota
            for _ in 0..25 {
                next_link += 1;
                let link = next_link;
                {
                    let n = rx.now();
                    link_up(&mut rx.e, n, link);
                }
                seq += 1;
                let f = forge(
                    &pair,
                    seq,
                    header::Kind::Photo,
                    header::Container::Webp,
                    {
                        let mut m = webp(20);
                        m[19] = (seq % 251) as u8;
                        m[18] = (seq / 251) as u8;
                        m
                    },
                    now_s() + (rx.t / 1000) as u32,
                    now_s() + (rx.t / 1000) as u32 - 5,
                    PHOTO_W,
                    PHOTO_H,
                    0,
                );
                let (o, a) = rx.offer(link, &[&f]);
                if want(&a).map(|x| x.2) == Some(1) {
                    *selected += 1;
                    rx.head(link, o, 0, &f);
                    let last = rx.chunk(link, o, 0, &f, 0);
                    rx.inspect_ok(&last);
                }
                let n = rx.now();
                rx.e.step(n, Input::LinkDown { link });
                max_table = max_table.max(rx.e.dedupe_len());
                rx.adv(100);
            }
        }
        // finish the minute
        let used = 6 * 25 * 100;
        rx.adv(60_000 - used);
    }
    assert!(
        selected_in_minute.iter().take(25).all(|&n| n <= 120),
        "{selected_in_minute:?}"
    );
    assert!(max_table <= 3_054, "table peaked at {max_table}");
    assert!(max_table <= DEDUPE_CAPACITY);
}

#[test]
fn a_table_forced_full_refuses_new_entries_and_never_forgets_one() {
    let mut t = DedupeTable::with_capacity(3);
    let o = Owner::Own { post_ref: 1 };
    for i in 0..3u8 {
        assert!(t.reserve([i; 16], o, 0).is_ok());
    }
    assert!(
        t.reserve([9; 16], o, 1).is_err(),
        "full: busy, nothing evicted"
    );
    for i in 0..3u8 {
        assert!(t.get(&[i; 16]).is_some(), "entry {i} still there");
    }
    t.mark_received(&[0; 16]);
    // still full before expiry
    assert!(!t.has_room(25 * 60_000));
    assert!(
        t.has_room(25 * 60_000 + 1),
        "room once an entry has expired"
    );
    assert!(
        t.get(&[1; 16]).is_some(),
        "reserved entries are not expired by time"
    );
    // and through the engine
    let mut e = engine(65).with_dedupe_capacity(2);
    start(&mut e, at(0));
    link_up(&mut e, at(0), 1);
    let mut rx = Rx { e, t: 0, offers: 0 };
    let (a, b, c) = (tiny(1), tiny(2), tiny(3));
    rx.receive(1, &a);
    rx.receive(1, &b);
    let (_, w) = rx.offer(1, &[&c]);
    assert_eq!(
        want(&w).map(|x| (x.1, x.2)),
        Some((1, 0)),
        "full table: answered busy"
    );
    assert!(rx.e.dedupe_state(&a.id).is_some());
    assert!(rx.e.dedupe_state(&b.id).is_some());
}

#[test]
fn a_replay_at_24_minutes_of_a_flare_first_seen_five_minutes_ahead_is_still_caught() {
    let mut rng = StdRng::seed_from_u64(5);
    let pair = libsignal_protocol::KeyPair::generate(&mut rng);
    let posted = now_s() + 300; // five minutes in the future when first seen
    let f = forge(
        &pair,
        5,
        header::Kind::Photo,
        header::Container::Webp,
        webp(1_000),
        posted,
        posted - 5,
        PHOTO_W,
        PHOTO_H,
        0,
    );
    let mut rx = Rx::new(66);
    rx.receive(1, &f);
    assert!(rx.e.held(&f.id).is_some());
    rx.adv(24 * 60_000);
    assert!(rx.e.held(&f.id).is_none(), "the media went at 20 minutes");
    // at 24 minutes the poster's clock says 19 minutes old: the age rule alone would pass it
    let (_, w) = rx.offer(1, &[&f]);
    assert_eq!(
        want(&w).map(|x| (x.1, x.2)),
        Some((0, 0)),
        "the dedupe entry catches it"
    );
}

// ======== test 11: the forwarding snapshot ========

#[test]
fn a_flare_goes_to_the_links_open_when_it_entered_the_queue_and_never_to_later_ones() {
    let f = small(12);
    let mut rx = Rx::new(67);
    link_up(&mut rx.e, at(0), 2);
    link_up(&mut rx.e, at(0), 3);
    // answer link 2 and 3 with "no": nothing should ever reach link 4, 5 below
    let acts = rx.receive(1, &f);
    assert_eq!(offers_to(&acts, 1).len(), 0);
    assert_eq!(offers_to(&acts, 2).len(), 1);
    assert_eq!(offers_to(&acts, 3).len(), 1);
    // link C opens after it entered the queue
    {
        let n = rx.now();
        link_up(&mut rx.e, n, 4);
    }
    // a link in the set that closes and reopens (a new handle) is never offered it
    let n = rx.now();
    rx.e.step(n, Input::LinkDown { link: 3 });
    {
        let n = rx.now();
        link_up(&mut rx.e, n, 5);
    }
    let mut later = 0;
    for _ in 0..200 {
        let a = rx.adv(1_000);
        later += offers_to(&a, 4).len() + offers_to(&a, 5).len();
    }
    assert_eq!(
        later, 0,
        "links opened after the flare was queued are never offered it"
    );
}

#[test]
fn the_sixty_second_wait_drops_forwarding_but_not_viewing_and_rotation_ends_pending_forwards() {
    let (a, b, c) = (small(13), small(14), small(15));
    let mut rx = Rx::new(68);
    link_up(&mut rx.e, at(0), 2);
    let acts = rx.receive(1, &a);
    assert_eq!(
        offers_to(&acts, 2).len(),
        1,
        "a is offered; link 2 does not answer"
    );
    // b and c queue behind the unanswered offer
    rx.adv(100);
    rx.receive(1, &b);
    rx.adv(100);
    rx.receive(1, &c);
    assert!(rx.e.is_queued_for_forwarding(&b.id));
    assert!(rx.e.is_queued_for_forwarding(&c.id));
    // 60 seconds later b has never been offered: dropped from forwarding, still held for viewing
    rx.adv(60_000);
    assert!(!rx.e.is_queued_for_forwarding(&b.id));
    assert!(rx.e.held(&b.id).is_some());
    // link rotation: every link closes and the pending forwards end
    let (d,) = (small(16),);
    rx.receive(1, &d);
    let n = rx.now();
    rx.e.step(n, Input::LinkDown { link: 2 });
    assert!(!rx.e.is_queued_for_forwarding(&d.id));
    assert!(rx.e.held(&d.id).is_some());
}

// ======== test 12: the budget ========

#[test]
fn forty_one_flares_in_a_minute_pass_forty_newest_first_by_receipt_time() {
    let mut f = Forwarder::new(BUDGET_PER_MIN);
    let snap: std::collections::BTreeSet<u64> = [1u64].into_iter().collect();
    for i in 0..40u8 {
        assert_eq!(
            f.enqueue([i; 16], 1_000 + u64::from(i), 1_000 + u64::from(i), &snap),
            Enqueue::Queued
        );
    }
    // the 41st: the budget is full, so the newest takes the place of the oldest not yet offered
    assert_eq!(
        f.enqueue([40; 16], 2_000, 2_000, &snap),
        Enqueue::Replaced([0; 16])
    );
    assert_eq!(f.len(), 40);
    assert!(!f.contains(&[0; 16]));
    // newest first by local receipt time
    assert_eq!(f.candidates(1, 3_000, 2), vec![[40; 16], [39; 16]]);
    // once every queued flare has been offered, a new one cannot replace any: it is not forwarded
    for i in 1..=40u8 {
        f.mark_out(&[i; 16], 1);
    }
    assert_eq!(
        f.enqueue([41; 16], 2_500, 2_500, &snap),
        Enqueue::OverBudget
    );
    // a minute after the first charge, room comes back
    assert_eq!(
        f.enqueue([42; 16], 2_000 + 60_000, 62_000, &snap),
        Enqueue::Queued
    );
    // no links to forward to: not charged
    assert_eq!(
        f.enqueue([43; 16], 1, 62_100, &Default::default()),
        Enqueue::NoLinks
    );
}

#[test]
fn a_posted_at_that_looks_newest_does_not_jump_the_queue() {
    let mut rng = StdRng::seed_from_u64(9);
    let pair = libsignal_protocol::KeyPair::generate(&mut rng);
    let mk = |seed: u64, posted: u32| {
        forge(
            &pair,
            seed,
            header::Kind::Photo,
            header::Container::Webp,
            {
                let mut m = webp(100);
                m[50] = seed as u8;
                m
            },
            posted,
            posted - 5,
            PHOTO_W,
            PHOTO_H,
            0,
        )
    };
    let now = now_s();
    let first = mk(1, now); // offered at once, no answer
    let older_looking = mk(2, now - 600); // received second
    let newest_looking = mk(3, now + 290); // received third, but posted_at is the furthest ahead
    let latest_received = mk(4, now - 10); // received fourth
    let mut rx = Rx::new(69);
    link_up(&mut rx.e, at(0), 2);
    let acts = rx.receive(1, &first);
    let o = sent_frames(&acts)
        .into_iter()
        .find_map(|x| match x {
            Frame::Offer { offer, .. } => Some(offer),
            _ => None,
        })
        .unwrap();
    for f in [&older_looking, &newest_looking, &latest_received] {
        rx.adv(100);
        rx.receive(1, f);
    }
    // link 2 answers the first offer with "declined"; the next offer lists the newest received
    let n = rx.now();
    let a = feed_frame(
        &mut rx.e,
        n,
        2,
        &Frame::Want {
            offer: o,
            status: 0,
            map: 0,
        },
    );
    let mut b = rx.adv(2_500);
    b.extend(a);
    let offered: Vec<FlareId> = offers_to(&b, 2).into_iter().flatten().collect();
    assert_eq!(
        offered,
        vec![latest_received.id, newest_looking.id],
        "by receipt time, not posted-at"
    );
}

// ======== test 13: hiding ========

#[test]
fn a_hidden_flare_is_never_offered_or_passed_on() {
    let (a, b) = (small(17), small(18));
    let mut rx = Rx::new(70);
    link_up(&mut rx.e, at(0), 2);
    let acts = rx.receive(1, &a);
    let o = sent_frames(&acts)
        .into_iter()
        .find_map(|x| match x {
            Frame::Offer { offer, .. } => Some(offer),
            _ => None,
        })
        .unwrap();
    rx.adv(100);
    rx.receive(1, &b); // queued behind the unanswered offer
    // hide both: the offered one, whose want then arrives, and the one still queued
    let n = rx.now();
    rx.e.step(n, Input::Hide(HideTarget::Flare(a.id)));
    rx.e.step(n, Input::Hide(HideTarget::Flare(b.id)));
    assert!(!rx.e.is_queued_for_forwarding(&b.id));
    let w = feed_frame(
        &mut rx.e,
        n,
        2,
        &Frame::Want {
            offer: o,
            status: 0,
            map: 1,
        },
    );
    assert!(
        !sent_frames(&w)
            .iter()
            .any(|f| matches!(f, Frame::Head { .. } | Frame::Chunk { .. })),
        "nothing of a hidden flare is sent"
    );
    let mut offered = vec![];
    for _ in 0..30 {
        let a2 = rx.adv(5_000);
        offered.extend(offers_to(&a2, 2));
    }
    assert!(offered.is_empty(), "hidden flares are not offered");
}

#[test]
fn hiding_a_poster_deletes_that_posters_held_flares_and_refuses_further_ones() {
    let (a, b) = (small(19), small(20));
    let key = header::Header::decode(&a.header).unwrap().public_key;
    let mut rx = Rx::new(71);
    rx.receive(1, &a);
    rx.receive(1, &b);
    let n = rx.now();
    let acts = rx.e.step(n, Input::Hide(HideTarget::Poster(key)));
    assert!(rx.e.held(&a.id).is_none());
    assert!(rx.e.held(&b.id).is_some(), "another poster's flare stays");
    assert!(
        acts.iter()
            .any(|x| matches!(x, Action::Delete { flare } if *flare == a.id))
    );
    assert!(
        acts.iter()
            .any(|x| matches!(x, Action::HiddenSave(l) if l.entries.len() == 1))
    );
    assert_eq!(rx.e.dedupe_state(&a.id), Some(State::Hidden));
}

#[test]
fn hiding_lasts_six_hours_from_the_hide() {
    let mut e = engine(72);
    start(&mut e, at(0));
    let key = [5u8; 33];
    let h = 6 * 60 * 60 * 1000u64;
    e.step(at(1_000), Input::Hide(HideTarget::Poster(key)));
    assert!(e.is_poster_hidden(&key, at(1_000 + h - 1)));
    assert!(!e.is_poster_hidden(&key, at(1_000 + h)));
    // the tick drops it and saves the shorter list
    let a = e.step(at(1_000 + h), Input::Tick);
    assert!(
        a.iter()
            .any(|x| matches!(x, Action::HiddenSave(l) if l.entries.is_empty()))
    );
    assert_eq!(e.hidden_len(), 0);
}

// ======== test 14: media checks and inspection ========

fn facts_for(media: &[u8]) -> InspectFacts {
    match honest_facts(media) {
        InspectResult::Facts(f) => f,
        _ => unreachable!(),
    }
}

#[test]
fn an_unfinished_inspection_means_not_offered_not_delivered() {
    let f = small(21);
    let mut rx = Rx::new(73);
    link_up(&mut rx.e, at(0), 2);
    let (o, _) = rx.offer(1, &[&f]);
    rx.head(1, o, 0, &f);
    let last = rx.chunk(1, o, 0, &f, 0);
    let all = rx.chunk(1, o, 0, &f, 1);
    let _ = last;
    assert!(all.iter().any(|a| matches!(a, Action::Inspect { .. })));
    assert!(!all.iter().any(|a| matches!(a, Action::Deliver { .. })));
    assert!(offers_to(&all, 2).is_empty());
    assert!(rx.e.held(&f.id).is_none());
    assert_eq!(rx.e.reserved_slots(), 1, "the inspection holds its slot");
    assert_eq!(rx.e.inspect_pending(), 1);
}

#[test]
fn every_inspection_failure_refuses_deletes_and_marks_hidden() {
    let f = small(22);
    let clip = make_flare(23, clip_request(1, 40_000, 5, T0_WALL), T0_WALL);
    type Mut = Box<dyn Fn(&mut InspectFacts)>;
    let photo_cases: Vec<(&str, Mut)> = vec![
        ("wrong width", Box::new(|f| f.width += 1)),
        ("wrong height", Box::new(|f| f.height += 1)),
        ("wrong mime", Box::new(|f| f.mime = Some(Mime::Jpeg))),
        ("other mime", Box::new(|f| f.mime = Some(Mime::Other))),
    ];
    for (name, m) in photo_cases {
        let mut rx = Rx::new(74);
        let mut facts = facts_for(&f.media);
        m(&mut facts);
        let acts = rx.receive_with(1, &f, Some(InspectResult::Facts(facts)));
        assert!(
            !acts.iter().any(|a| matches!(a, Action::Deliver { .. })),
            "{name}"
        );
        assert!(rx.e.held(&f.id).is_none(), "{name}");
        assert_eq!(rx.e.dedupe_state(&f.id), Some(State::Hidden), "{name}");
        assert_eq!(rx.e.reserved_slots(), 0, "{name}");
        assert_eq!(
            rx.e.link_strikes(1),
            Some(1),
            "{name}: a signed header that disagrees is a strike"
        );
        assert!(!rx.e.is_queued_for_forwarding(&f.id), "{name}");
    }
    let clip_cases: Vec<(&str, Mut)> = vec![
        ("duration over 15,500", Box::new(|f| f.duration_ms = 15_501)),
        ("duration 501 ms off", Box::new(|f| f.duration_ms += 501)),
        ("extra audio track", Box::new(|f| f.tracks.push(Track::Aac))),
        ("extra video track", Box::new(|f| f.tracks.push(Track::Avc))),
        ("other track", Box::new(|f| f.tracks.push(Track::Other))),
        ("no video track", Box::new(|f| f.tracks = vec![Track::Aac])),
        ("reported location", Box::new(|f| f.location = true)),
        ("wrong dimensions", Box::new(|f| f.width = 480)),
    ];
    for (name, m) in clip_cases {
        let mut rx = Rx::new(75);
        let mut facts = facts_for(&clip.media);
        m(&mut facts);
        let acts = rx.receive_with(1, &clip, Some(InspectResult::Facts(facts)));
        assert!(
            !acts.iter().any(|a| matches!(a, Action::Deliver { .. })),
            "{name}"
        );
        assert!(rx.e.held(&clip.id).is_none(), "{name}");
        assert_eq!(rx.e.dedupe_state(&clip.id), Some(State::Hidden), "{name}");
    }
    // within tolerance passes: 500 ms off, exactly 15,000, an HEVC or AVC video with or without AAC
    let mut rx = Rx::new(76);
    let mut facts = facts_for(&clip.media);
    facts.duration_ms = u32::from(CLIP_MS) + 500;
    facts.tracks = vec![Track::Avc];
    let acts = rx.receive_with(1, &clip, Some(InspectResult::Facts(facts)));
    assert!(acts.iter().any(|a| matches!(a, Action::Deliver { .. })));
    // a failure or a 3-second timeout (the host answers Failed) refuses the same way
    let mut rx = Rx::new(77);
    let acts = rx.receive_with(1, &f, Some(InspectResult::Failed));
    assert!(!acts.iter().any(|a| matches!(a, Action::Deliver { .. })));
    assert_eq!(rx.e.dedupe_state(&f.id), Some(State::Hidden));
}

#[test]
fn a_paused_inspector_releases_without_a_strike_and_the_flare_can_be_wanted_again() {
    let f = small(24);
    let mut rx = Rx::new(78);
    rx.receive_with(1, &f, Some(InspectResult::Paused));
    assert_eq!(rx.e.reserved_slots(), 0);
    assert!(rx.e.held(&f.id).is_none());
    assert_eq!(rx.e.dedupe_state(&f.id), None, "not hidden");
    assert_eq!(rx.e.link_strikes(1), Some(0));
    let (_, w) = rx.offer(1, &[&f]);
    assert_eq!(want(&w).map(|x| (x.1, x.2)), Some((0, 1)));
}

#[test]
fn while_the_inspector_is_paused_offers_are_busy_and_posts_are_refused() {
    let f = small(25);
    let mut rx = Rx::new(79);
    let n = rx.now();
    rx.e.step(n, Input::InspectorPaused(true));
    let (_, w) = rx.offer(1, &[&f]);
    assert_eq!(want(&w).map(|x| (x.1, x.2)), Some((1, 0)));
    let a =
        rx.e.step(n, Input::Post(photo_request(1, 1_000, 5, T0_WALL)));
    assert!(a.iter().any(|x| matches!(
        x,
        Action::PostRefused {
            reason: PostRefusal::InspectorPaused,
            ..
        }
    )));
    rx.e.step(n, Input::InspectorPaused(false));
    let (_, w) = rx.offer(1, &[&f]);
    assert_eq!(want(&w).map(|x| (x.1, x.2)), Some((0, 1)));
}

#[test]
fn stale_inspection_results_are_ignored_and_create_nothing() {
    let f = small(26);
    // an old session
    let mut rx = Rx::new(80);
    let (o, _) = rx.offer(1, &[&f]);
    rx.head(1, o, 0, &f);
    rx.chunk(1, o, 0, &f, 0);
    let last = rx.chunk(1, o, 0, &f, 1);
    let (session, op, flare, media) = last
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
        .unwrap();
    let off = Settings {
        flare_on: true,
        enhanced: false,
        nearby_on: false,
        internet_on: false,
    };
    let on = Settings {
        nearby_on: true,
        ..off
    };
    let n = rx.now();
    rx.e.step(
        n,
        Input::Settings {
            settings: off,
            flags: host::Flags::NONE,
        },
    );
    rx.e.step(
        n,
        Input::Settings {
            settings: on,
            flags: host::Flags::NONE,
        },
    );
    assert!(rx.e.session() > session);
    let a = rx.e.step(
        n,
        Input::Inspected {
            session,
            op,
            flare,
            result: honest_facts(&media),
        },
    );
    assert!(a.is_empty());
    assert!(rx.e.held(&flare).is_none());
    assert_eq!(rx.e.reserved_slots(), 0);

    // an answered operation
    let mut rx = Rx::new(81);
    let acts = rx.receive(1, &f);
    let _ = acts;
    let n = rx.now();
    let a = rx.e.step(
        n,
        Input::Inspected {
            session: rx.e.session(),
            op: 1,
            flare: f.id,
            result: honest_facts(&f.media),
        },
    );
    assert!(a.is_empty(), "already answered: nothing created twice");
    assert_eq!(rx.e.held_ids().len(), 1);

    // a deleted flare: the result for a flare that no longer has an operation
    let mut rx = Rx::new(82);
    let (o, _) = rx.offer(1, &[&f]);
    rx.head(1, o, 0, &f);
    rx.chunk(1, o, 0, &f, 0);
    let last = rx.chunk(1, o, 0, &f, 1);
    let (session, op, flare, media) = last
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
        .unwrap();
    let n = rx.now();
    rx.e.step(n, Input::LinkDown { link: 1 });
    // Hide me now clears everything, including pending inspections
    rx.e.step(n, Input::HideMeNow);
    let a = rx.e.step(
        n,
        Input::Inspected {
            session,
            op,
            flare,
            result: honest_facts(&media),
        },
    );
    assert!(a.is_empty());
    assert!(rx.e.held(&flare).is_none());
}

#[test]
fn reject_after_viewing_deletes_emits_delete_and_removes_it_from_the_queue() {
    let f = small(27);
    let mut rx = Rx::new(83);
    link_up(&mut rx.e, at(0), 2);
    let acts = rx.receive(1, &f);
    assert_eq!(offers_to(&acts, 2).len(), 1);
    assert!(rx.e.is_queued_for_forwarding(&f.id));
    let n = rx.now();
    let a = rx.e.step(
        n,
        Input::Reject {
            session: rx.e.session(),
            flare: f.id,
        },
    );
    assert!(rx.e.held(&f.id).is_none());
    assert!(
        a.iter()
            .any(|x| matches!(x, Action::Delete { flare } if *flare == f.id))
    );
    assert!(!rx.e.is_queued_for_forwarding(&f.id));
    assert_eq!(rx.e.dedupe_state(&f.id), Some(State::Hidden));
    // a Reject for an old session is ignored
    let g = small(28);
    rx.receive(1, &g);
    let a = rx.e.step(
        n,
        Input::Reject {
            session: rx.e.session() + 5,
            flare: g.id,
        },
    );
    assert!(a.is_empty());
    assert!(rx.e.held(&g.id).is_some());
}

#[test]
fn own_posts_go_through_the_same_two_steps_and_are_forwarded() {
    let mut e = engine(84);
    start(&mut e, at(0));
    link_up(&mut e, at(0), 1);
    let a = e.step(at(0), Input::Post(photo_request(7, 20_000, 5, T0_WALL)));
    let (session, op, flare, media) = a
        .iter()
        .find_map(|x| match x {
            Action::Inspect {
                session,
                op,
                flare,
                media,
            } => Some((*session, *op, *flare, media.clone())),
            _ => None,
        })
        .unwrap();
    assert!(e.held(&flare).is_none(), "not held until inspected");
    // an own post that fails inspection is refused
    let mut bad = facts_for(&media);
    bad.width += 1;
    let r = e.step(
        at(0),
        Input::Inspected {
            session,
            op,
            flare,
            result: InspectResult::Facts(bad),
        },
    );
    assert!(r.iter().any(|x| matches!(
        x,
        Action::PostRefused {
            reason: PostRefusal::InspectionFailed,
            post_ref: 7
        }
    )));
    assert!(e.held(&flare).is_none());
    // post refusals at the door
    let mut req = photo_request(8, 20_000, 200, T0_WALL);
    req.captured_at_s = (T0_WALL / 1000) as u32 - 121;
    let r = e.step(at(10), Input::Post(req));
    assert!(r.iter().any(|x| matches!(
        x,
        Action::PostRefused {
            reason: PostRefusal::CaptureTooOld,
            ..
        }
    )));
    let mut req = photo_request(9, 20_000, 5, T0_WALL);
    req.media[12..16].copy_from_slice(b"VP8L");
    let r = e.step(at(20), Input::Post(req));
    assert!(r.iter().any(|x| matches!(
        x,
        Action::PostRefused {
            reason: PostRefusal::BadMedia,
            ..
        }
    )));
    // a switched-off phone cannot post
    let mut off = engine(85);
    let r = off.step(at(0), Input::Post(photo_request(1, 1_000, 5, T0_WALL)));
    assert!(r.iter().any(|x| matches!(
        x,
        Action::PostRefused {
            reason: PostRefusal::NotActive,
            ..
        }
    )));
    let _ = count_sends(&[], 1);
    let _ = OfferEntry {
        id: [0; 16],
        size: 1,
    };
}
