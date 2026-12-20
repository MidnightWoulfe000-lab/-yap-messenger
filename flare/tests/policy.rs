//! Specification 6.1 tests 15, 20 and 21: the switch policy of 1.9, the host contract (credits,
//! cancellation, the control lane, latched transitions) and the hidden-poster list.

mod common;

use common::*;
use rand::SeedableRng;
use rand::rngs::StdRng;
use yap_flare::dedupe::State;
use yap_flare::frames::Frame;
use yap_flare::gate::{FlareGate, Verdict};
use yap_flare::hidden::HiddenList;
use yap_flare::host::{Flags, HideTarget, InspectResult, Transport};
use yap_flare::lane::ControlLane;
use yap_flare::limits::*;
use yap_flare::*;

fn s(flare_on: bool, enhanced: bool, nearby_on: bool, internet_on: bool) -> Settings {
    Settings {
        flare_on,
        enhanced,
        nearby_on,
        internet_on,
    }
}

fn set(e: &mut Engine<StdRng>, t: u64, st: Settings) -> Vec<Action> {
    e.step(
        at(t),
        Input::Settings {
            settings: st,
            flags: Flags::NONE,
        },
    )
}

fn friends(actions: &[Action]) -> Option<host::FriendsEffects> {
    actions.iter().find_map(|a| match a {
        Action::Friends(f) => Some(*f),
        _ => None,
    })
}

fn saved(actions: &[Action]) -> Option<HiddenList> {
    actions.iter().rev().find_map(|a| match a {
        Action::HiddenSave(l) => Some(l.clone()),
        _ => None,
    })
}

// ======== test 15: the policy table ========

#[test]
fn flare_is_on_by_default_and_start_follows_the_stored_choice() {
    assert!(Settings::default().flare_on, "on by default");
    for (stored, expect) in [(true, true), (false, false)] {
        let mut e = engine(1);
        set(&mut e, 0, s(stored, false, true, true));
        assert_eq!(e.nearby_active(), expect, "stored flare_on {stored}");
        assert_eq!(e.public_key().is_some(), expect);
    }
}

#[test]
fn enhanced_overrides_the_stored_choice_without_changing_it_and_off_returns_to_it() {
    // on and off, with the stored value unchanged throughout
    for stored in [true, false] {
        let mut e = engine(2);
        set(&mut e, 0, s(stored, false, true, true));
        let before = e.nearby_active();
        set(&mut e, 10, s(stored, true, true, true));
        assert!(!e.nearby_active(), "Enhanced on: off in both modes");
        assert_eq!(e.settings().flare_on, stored, "stored choice unchanged");
        set(&mut e, 20, s(stored, false, true, true));
        assert_eq!(
            e.nearby_active(),
            before,
            "returns to the stored choice (stored {stored})"
        );
        assert_eq!(e.settings().flare_on, stored);
    }
    // Enhanced on at start with a stored true leaves Flare off and the stored value true
    let mut e = engine(3);
    let a = set(&mut e, 0, s(true, true, true, true));
    assert!(!e.nearby_active());
    assert!(e.settings().flare_on);
    assert!(friends(&a).is_none_or(|f| !f.active));
    assert!(!e.settings().friends_active());
}

#[test]
fn hide_me_now_sets_flare_off_so_enhanced_off_afterwards_leaves_it_off() {
    let mut e = engine(4);
    set(&mut e, 0, s(true, false, true, true));
    assert!(e.nearby_active());
    let a = e.step(at(10), Input::HideMeNow);
    assert!(!e.nearby_active());
    assert!(!e.settings().flare_on, "flare_on is set off");
    assert!(e.public_key().is_none());
    assert_eq!(
        saved(&a).map(|l| l.entries.len()),
        Some(0),
        "an empty list is saved"
    );
    // the host stores flare_on off and tells the engine; Enhanced on then off leaves it off
    set(&mut e, 20, s(false, false, true, true));
    set(&mut e, 30, s(false, true, true, true));
    set(&mut e, 40, s(false, false, true, true));
    assert!(
        !e.nearby_active(),
        "stays off until the user switches Flare on"
    );
    set(&mut e, 50, s(true, false, true, true));
    assert!(e.nearby_active());
}

#[test]
fn the_nearby_switch_affects_nearby_mode_only() {
    let mut e = engine(5);
    set(&mut e, 0, s(true, false, true, true));
    let a = set(&mut e, 10, s(true, false, false, true));
    assert!(!e.nearby_active());
    assert!(e.settings().friends_active(), "friends mode unaffected");
    assert!(friends(&a).is_none(), "no friends effect at all");
    let a = set(&mut e, 20, s(true, false, true, true));
    assert!(e.nearby_active());
    assert!(friends(&a).is_none());
}

#[test]
fn both_orders_of_switching_flare_and_enhanced() {
    for order in 0..2 {
        let mut e = engine(6);
        set(&mut e, 0, s(true, false, true, true));
        if order == 0 {
            set(&mut e, 10, s(false, false, true, true)); // Flare off
            set(&mut e, 20, s(false, true, true, true)); // Enhanced on
            set(&mut e, 30, s(false, false, true, true)); // Enhanced off: still off
            assert!(!e.nearby_active());
            set(&mut e, 40, s(true, false, true, true));
            assert!(e.nearby_active());
        } else {
            set(&mut e, 10, s(true, true, true, true)); // Enhanced on
            set(&mut e, 20, s(false, true, true, true)); // Flare off underneath
            set(&mut e, 30, s(false, false, true, true)); // Enhanced off: off
            assert!(!e.nearby_active());
            set(&mut e, 40, s(true, false, true, true));
            assert!(e.nearby_active());
        }
    }
}

#[test]
fn friends_effects_follow_each_row_of_the_table() {
    let mut e = engine(7);
    set(&mut e, 0, s(true, false, true, true));
    // Flare off by the user: sends cancelled, held flares hidden
    let a = set(&mut e, 10, s(false, false, true, true));
    let f = friends(&a).unwrap();
    assert!(f.cancel_sends && f.hide_held && !f.delete_held && !f.active);
    // Flare on: shown again
    let a = set(&mut e, 20, s(true, false, true, true));
    let f = friends(&a).unwrap();
    assert!(f.show_again && f.active && !f.cancel_sends);
    // Enhanced on: as Hide me now except flare_on is left alone
    let a = set(&mut e, 30, s(true, true, true, true));
    let f = friends(&a).unwrap();
    assert!(f.cancel_sends && f.delete_held && !f.active);
    assert!(e.settings().flare_on);
    // Enhanced off: active again if the stored value is on; nothing deleted is restored
    let a = set(&mut e, 40, s(true, false, true, true));
    let f = friends(&a).unwrap();
    assert!(f.active && !f.show_again && !f.delete_held);
    // Hide me now: everything cleared in both modes
    let a = e.step(at(50), Input::HideMeNow);
    let f = friends(&a).unwrap();
    assert!(f.cancel_sends && f.delete_held && !f.active);
    // Internet messages setting off: no friends effect (the vault stops posting by itself)
    let mut e = engine(8);
    set(&mut e, 0, s(true, false, true, true));
    let a = set(&mut e, 10, s(true, false, true, false));
    let f = friends(&a).unwrap();
    assert!(!f.active && !f.cancel_sends && !f.delete_held && !f.hide_held);
}

#[test]
fn a_new_key_each_time_nearby_mode_becomes_active() {
    let mut e = engine(9);
    set(&mut e, 0, s(true, false, true, false));
    let k1 = e.public_key().unwrap();
    set(&mut e, 10, s(true, false, false, false));
    assert!(e.public_key().is_none(), "discarded when nearby stops");
    set(&mut e, 20, s(true, false, true, false));
    let k2 = e.public_key().unwrap();
    assert_ne!(k1, k2);
    set(&mut e, 30, s(false, false, true, false));
    assert!(e.public_key().is_none());
    set(&mut e, 40, s(true, false, true, false));
    let k3 = e.public_key().unwrap();
    assert!(k3 != k1 && k3 != k2);
    e.step(at(50), Input::HideMeNow);
    assert!(e.public_key().is_none(), "discarded on Hide me now");
    set(&mut e, 60, s(true, false, true, false));
    let k4 = e.public_key().unwrap();
    set(&mut e, 70, s(true, true, true, false));
    assert!(e.public_key().is_none(), "discarded on Enhanced security");
    set(&mut e, 80, s(true, false, true, false));
    assert_ne!(e.public_key().unwrap(), k4);
    // the throwaway name is computed from the key
    assert_eq!(
        e.name().unwrap(),
        names::name_from_key(&e.public_key().unwrap())
    );
}

#[test]
fn the_key_is_replaced_at_six_hours_exactly_on_the_monotonic_clock() {
    let six_h = 6 * 60 * 60 * 1000u64;
    let mut e = engine(10);
    set(&mut e, 0, s(true, false, true, false));
    let k1 = e.public_key().unwrap();
    // hold a flare of our own across the rotation: the store is kept
    let early = six_h - 60_000;
    let a = e.step(
        at(early),
        Input::Post(photo_request(1, 1_000, 5, T0_WALL + early)),
    );
    for x in &a {
        if let Action::Inspect {
            session,
            op,
            flare,
            media,
        } = x
        {
            e.step(
                at(early),
                Input::Inspected {
                    session: *session,
                    op: *op,
                    flare: *flare,
                    result: honest_facts(media),
                },
            );
        }
    }
    assert_eq!(e.held_ids().len(), 1);
    // a wall clock a day off changes nothing
    e.step(
        clock(T0_MONO + six_h - 1, T0_WALL + 86_400_000),
        Input::Tick,
    );
    assert_eq!(e.public_key().unwrap(), k1, "not yet at 6 h less 1 ms");
    let sess = e.session();
    e.step(clock(T0_MONO + six_h, 5), Input::Tick);
    assert_ne!(e.public_key().unwrap(), k1, "replaced at exactly 6 hours");
    assert_eq!(
        e.session(),
        sess,
        "the session number is not bumped by a rotation"
    );
    assert_eq!(
        e.held_ids().len(),
        1,
        "the store is kept; own old posts remain"
    );
}

#[test]
fn no_timer_ends_flare() {
    let mut e = engine(11);
    set(&mut e, 0, s(true, false, true, false));
    for h in 1..=30u64 {
        e.step(at(h * 3_600_000), Input::Tick);
        assert!(e.nearby_active(), "still active after {h} hours");
    }
}

#[test]
fn switching_off_clears_the_store_queue_and_key_but_keeps_hidden_posters_and_dedupe() {
    let f = make_flare(1, photo_request(1, 20_000, 5, T0_WALL), T0_WALL);
    let mut rx = Rx::new(12);
    link_up(&mut rx.e, at(0), 2);
    rx.receive(1, &f);
    let key = [9u8; 33];
    let n = rx.now();
    rx.e.step(n, Input::Hide(HideTarget::Poster(key)));
    assert!(rx.e.held(&f.id).is_some());
    assert!(rx.e.is_queued_for_forwarding(&f.id));
    let a = set(&mut rx.e, 1_000, s(false, false, true, false));
    assert!(rx.e.held(&f.id).is_none());
    assert!(
        a.iter()
            .any(|x| matches!(x, Action::Delete { flare } if *flare == f.id))
    );
    assert!(!rx.e.is_queued_for_forwarding(&f.id));
    assert!(rx.e.public_key().is_none());
    assert_eq!(rx.e.hidden_len(), 1, "the hidden list is kept");
    assert_eq!(
        rx.e.dedupe_state(&f.id),
        Some(State::Received),
        "dedupe is kept"
    );
    // off and on again: the hidden poster does not come back
    set(&mut rx.e, 2_000, s(true, false, true, false));
    assert!(rx.e.is_poster_hidden(&key, at(2_000)));
}

#[test]
fn hide_me_now_and_enhanced_clear_everything_including_the_hidden_list_and_its_stored_copy() {
    for use_enhanced in [false, true] {
        let f = make_flare(2, photo_request(1, 20_000, 5, T0_WALL), T0_WALL);
        let mut rx = Rx::new(13);
        rx.receive(1, &f);
        let n = rx.now();
        rx.e.step(n, Input::Hide(HideTarget::Poster([9u8; 33])));
        let a = if use_enhanced {
            set(&mut rx.e, 1_000, s(true, true, true, false))
        } else {
            rx.e.step(at(1_000), Input::HideMeNow)
        };
        assert!(rx.e.held(&f.id).is_none());
        assert_eq!(rx.e.hidden_len(), 0);
        assert_eq!(rx.e.dedupe_len(), 0);
        assert_eq!(
            saved(&a).map(|l| l.entries.len()),
            Some(0),
            "stored copy cleared too"
        );
        assert!(a.iter().any(|x| matches!(x, Action::Session(_))));
        if use_enhanced {
            assert!(
                a.iter()
                    .any(|x| matches!(x, Action::Notice(host::Notice::Enhanced)))
            );
        }
    }
}

#[test]
fn the_session_number_changes_on_every_clearing_event() {
    let mut e = engine(14);
    let mut seen = vec![e.session()];
    let steps: Vec<Settings> = vec![
        s(true, false, true, false),  // start
        s(true, false, false, false), // nearby stops
        s(true, false, true, false),  // starts
        s(false, false, true, false), // Flare off
        s(true, false, true, false),  // on
        s(true, true, true, false),   // Enhanced on
        s(true, false, true, false),  // Enhanced off
    ];
    for (i, st) in steps.into_iter().enumerate() {
        set(&mut e, i as u64 * 10, st);
        seen.push(e.session());
    }
    for w in seen.windows(2) {
        assert!(w[1] > w[0], "{seen:?}");
    }
}

// ======== test 20: the host contract ========

#[test]
fn never_more_than_four_sends_outstanding_per_link_and_each_report_returns_one_credit() {
    let big = make_flare(3, clip_request(1, 256_000, 5, T0_WALL), T0_WALL);
    let mut e = engine(20);
    start(&mut e, at(0));
    link_up(&mut e, at(0), 1);
    // an own post offered to link 1; link 1 wants it
    let a = e.step(at(0), Input::Post(clip_request(1, 256_000, 5, T0_WALL)));
    let acts = a
        .iter()
        .find_map(|x| match x {
            Action::Inspect {
                session,
                op,
                flare,
                media,
            } => Some(e.step(
                at(0),
                Input::Inspected {
                    session: *session,
                    op: *op,
                    flare: *flare,
                    result: honest_facts(media),
                },
            )),
            _ => None,
        })
        .unwrap();
    let _ = big;
    let o = sent_frames(&acts)
        .into_iter()
        .find_map(|f| match f {
            Frame::Offer { offer, .. } => Some(offer),
            _ => None,
        })
        .unwrap();
    // the offer used one credit; return it
    let first = sends(&acts)[0].1;
    e.step(
        at(0),
        Input::Written {
            link: 1,
            frame: first,
            millis: 0,
            ok: true,
        },
    );
    assert_eq!(e.link_credits(1), Some(4));
    let w = feed_frame(
        &mut e,
        at(1),
        1,
        &Frame::Want {
            offer: o,
            status: 0,
            map: 1,
        },
    );
    let out = sends(&w);
    assert_eq!(
        out.len(),
        4,
        "head and three chunks, no more than 4 credits"
    );
    assert_eq!(e.link_credits(1), Some(0));
    // a Written returns one credit and the next frame follows (pacing aside: millis 0)
    let r = e.step(
        at(2),
        Input::Written {
            link: 1,
            frame: out[0].1,
            millis: 0,
            ok: true,
        },
    );
    assert_eq!(sends(&r).len(), 1);
    // a Dropped returns one too
    let r = e.step(
        at(3),
        Input::Dropped {
            link: 1,
            frame: out[1].1,
        },
    );
    assert_eq!(sends(&r).len(), 1);
    // a report for an unknown frame returns nothing, and each credit returns once
    let r = e.step(
        at(4),
        Input::Written {
            link: 1,
            frame: out[0].1,
            millis: 0,
            ok: true,
        },
    );
    assert!(sends(&r).is_empty());
    let r = e.step(
        at(5),
        Input::Written {
            link: 1,
            frame: 99_999,
            millis: 0,
            ok: true,
        },
    );
    assert!(sends(&r).is_empty());
    assert_eq!(e.link_credits(1), Some(0));
}

#[test]
fn a_credit_that_does_not_come_back_for_30_seconds_closes_the_link() {
    let mut e = engine(21);
    start(&mut e, at(0));
    link_up(&mut e, at(0), 1);
    let a = e.step(at(0), Input::Post(photo_request(1, 20_000, 5, T0_WALL)));
    for x in &a {
        if let Action::Inspect {
            session,
            op,
            flare,
            media,
        } = x
        {
            e.step(
                at(0),
                Input::Inspected {
                    session: *session,
                    op: *op,
                    flare: *flare,
                    result: honest_facts(media),
                },
            );
        }
    }
    let r = e.step(at(29_999), Input::Tick);
    assert!(!has_close(&r));
    let r = e.step(at(30_000), Input::Tick);
    assert!(r.iter().any(|x| matches!(
        x,
        Action::Close {
            reason: host::CloseReason::CreditStall,
            ..
        }
    )));
}

#[test]
fn cancel_entry_emits_no_further_frames_for_that_entry() {
    let mut e = engine(22);
    start(&mut e, at(0));
    link_up(&mut e, at(0), 1);
    let a = e.step(at(0), Input::Post(clip_request(1, 256_000, 5, T0_WALL)));
    let acts = a
        .iter()
        .find_map(|x| match x {
            Action::Inspect {
                session,
                op,
                flare,
                media,
            } => Some(e.step(
                at(0),
                Input::Inspected {
                    session: *session,
                    op: *op,
                    flare: *flare,
                    result: honest_facts(media),
                },
            )),
            _ => None,
        })
        .unwrap();
    let o = sent_frames(&acts)
        .into_iter()
        .find_map(|f| match f {
            Frame::Offer { offer, .. } => Some(offer),
            _ => None,
        })
        .unwrap();
    e.step(
        at(0),
        Input::Written {
            link: 1,
            frame: sends(&acts)[0].1,
            millis: 0,
            ok: true,
        },
    );
    let w = feed_frame(
        &mut e,
        at(1),
        1,
        &Frame::Want {
            offer: o,
            status: 0,
            map: 1,
        },
    );
    let out = sends(&w);
    let stop = feed_frame(
        &mut e,
        at(2),
        1,
        &Frame::Stop {
            offer: o,
            entry: 0,
            reason: 0,
        },
    );
    assert!(stop.iter().any(|x| matches!(x, Action::CancelEntry { .. })));
    // the host drops the queued frames and reports each Dropped: no more frames for the entry
    let mut more = 0;
    for (l, id, _) in out {
        let r = e.step(at(3), Input::Dropped { link: l, frame: id });
        more += sends(&r).len();
    }
    assert_eq!(more, 0);
}

#[test]
fn delete_always_produces_an_expected_release() {
    let f = make_flare(4, photo_request(1, 20_000, 5, T0_WALL), T0_WALL);
    let mut rx = Rx::new(23);
    rx.receive(1, &f);
    let n = rx.now();
    let a = rx.e.step(n, Input::Hide(HideTarget::Flare(f.id)));
    assert!(
        a.iter()
            .any(|x| matches!(x, Action::Delete { flare } if *flare == f.id))
    );
    assert_eq!(rx.e.pending_releases(), 1);
    rx.e.step(n, Input::Release { flare: f.id });
    assert_eq!(rx.e.pending_releases(), 0);
}

#[test]
fn an_up_for_a_handle_already_live_does_not_reset_it() {
    let mut e = engine(24);
    start(&mut e, at(0));
    link_up(&mut e, at(0), 1);
    let mut rx = Rx { e, t: 0, offers: 0 };
    let f = make_flare(5, photo_request(1, 20_000, 5, T0_WALL), T0_WALL);
    let (_, _) = rx.offer(1, &[&f]);
    assert_eq!(rx.e.reserved_slots(), 1);
    let n = rx.now();
    rx.e.step(
        n,
        Input::LinkUp {
            link: 1,
            transport: Transport::Wifi,
        },
    );
    assert_eq!(
        rx.e.reserved_slots(),
        1,
        "handles are never reused; a repeat is ignored"
    );
}

// ---- the control lane ----

#[test]
fn a_thousand_handles_opened_and_closed_while_the_engine_is_held_up_leave_the_lane_bounded() {
    let mut lane = ControlLane::new(s(true, false, true, false));
    for h in 1..=1_000u64 {
        lane.link_up(h, Transport::Bluetooth);
        lane.frame(h, 35, vec![0; 20]);
        lane.written(h, 1, 5, true);
        lane.overload(h);
        lane.link_down(h);
        assert!(lane.record_count() <= 24);
        assert!(lane.entry_count() <= 144 + 1);
    }
    assert_eq!(
        lane.record_count(),
        0,
        "a handle closed before its LinkUp was consumed is deleted outright"
    );
    assert_eq!(lane.queued_frames(), 0);
    assert!(lane.drain().is_empty(), "it never reaches the engine");
    // 12 live handles with churn on top
    for h in 2_000..2_012u64 {
        lane.link_up(h, Transport::Wifi);
    }
    for r in 0..50u64 {
        for h in 2_000..2_012u64 {
            for f in 0..10 {
                lane.written(h, r * 10 + f, 1, true);
            }
            lane.overload(h);
        }
    }
    assert_eq!(lane.record_count(), 12);
    assert!(lane.entry_count() <= 12 * (1 + 1 + 4));
    assert!(lane.entry_count() <= 144);
}

#[test]
fn a_late_written_for_a_finished_handle_is_ignored_and_each_credit_returns_once() {
    let mut e = engine(25);
    start(&mut e, at(0));
    let mut lane = ControlLane::new(e.settings());
    lane.link_up(1, Transport::Wifi);
    for i in lane.drain() {
        e.step(at(0), i);
    }
    lane.link_down(1);
    for i in lane.drain() {
        e.step(at(1), i);
    }
    assert_eq!(e.link_count(), 0);
    lane.written(1, 7, 1, true); // late: the handle is gone
    assert!(lane.drain().is_empty());
    // two reports for one frame become one
    lane.link_up(2, Transport::Wifi);
    for i in lane.drain() {
        e.step(at(2), i);
    }
    lane.written(2, 5, 1, true);
    lane.written(2, 5, 9, true);
    let d = lane.drain();
    assert_eq!(d.len(), 1);
}

#[test]
fn a_full_frame_queue_still_delivers_the_overload() {
    let mut lane = ControlLane::new(s(true, false, true, false));
    lane.link_up(1, Transport::Wifi);
    lane.drain();
    for _ in 0..64 {
        assert!(lane.frame(1, 35, vec![0; 100]));
    }
    assert!(!lane.frame(1, 35, vec![0; 100]), "the 65th does not fit");
    let d = lane.drain();
    assert!(d.iter().any(|i| matches!(i, Input::Overload { link: 1 })));
    assert_eq!(
        d.iter()
            .filter(|i| matches!(i, Input::Frame { .. }))
            .count(),
        64
    );
    // and by bytes: 4 MiB
    for _ in 0..50 {
        lane.frame(1, 35, vec![0; 100_000]);
    }
    let d = lane.drain();
    assert!(d.iter().any(|i| matches!(i, Input::Overload { .. })));
    let bytes: usize = d
        .iter()
        .map(|i| match i {
            Input::Frame { bytes, .. } => bytes.len(),
            _ => 0,
        })
        .sum();
    assert!(bytes <= 4 * 1024 * 1024);
}

#[test]
fn a_settings_record_with_clear_nearby_discards_earlier_numbered_queued_frames() {
    let mut lane = ControlLane::new(s(true, false, true, false));
    lane.link_up(1, Transport::Wifi);
    lane.drain();
    lane.frame(1, 35, vec![1]);
    lane.frame(1, 35, vec![2]);
    lane.set_settings(s(false, false, true, false)); // Flare off
    lane.frame(1, 35, vec![3]); // after the change: kept
    let d = lane.drain();
    let frames: Vec<&Input> = d
        .iter()
        .filter(|i| matches!(i, Input::Frame { .. }))
        .collect();
    assert_eq!(frames.len(), 1);
    assert!(
        matches!(d[0], Input::Settings { .. }),
        "the settings record comes first"
    );
}

/// The observable state after a series of switch changes.
#[derive(Debug, PartialEq)]
struct Snapshot {
    nearby: bool,
    has_key: bool,
    held: usize,
    queued: usize,
    reserved: usize,
    inspects: usize,
    hidden: usize,
    dedupe: usize,
    settings: Settings,
    cancel: bool,
    delete: bool,
    hide: bool,
    friends_active: bool,
}

fn loaded(seed: u64) -> (Engine<StdRng>, u64) {
    // An engine with media held, a key, a queued forward, a pending inspection and a hidden poster.
    let mut rx = Rx::new(seed);
    link_up(&mut rx.e, at(0), 2);
    let (a, b) = (
        make_flare(seed * 10, photo_request(1, 20_000, 5, T0_WALL), T0_WALL),
        make_flare(seed * 10 + 1, photo_request(1, 20_000, 5, T0_WALL), T0_WALL),
    );
    rx.receive(1, &a);
    let (o, _) = rx.offer(1, &[&b]);
    rx.head(1, o, 0, &b);
    rx.chunk(1, o, 0, &b, 0);
    rx.chunk(1, o, 0, &b, 1); // inspection pending
    let n = rx.now();
    rx.e.step(n, Input::Hide(HideTarget::Poster([7u8; 33])));
    assert_eq!(rx.e.held_ids().len(), 1);
    assert_eq!(rx.e.inspect_pending(), 1);
    (rx.e, rx.t)
}

fn snapshot(e: &Engine<StdRng>, acts: &[Action]) -> Snapshot {
    let mut cancel = false;
    let mut delete = false;
    let mut hide = false;
    let mut active = e.settings().friends_active();
    for a in acts {
        if let Action::Friends(f) = a {
            cancel |= f.cancel_sends;
            delete |= f.delete_held;
            hide |= f.hide_held;
            active = f.active;
        }
    }
    Snapshot {
        nearby: e.nearby_active(),
        has_key: e.public_key().is_some(),
        held: e.held_ids().len(),
        queued: e.forward_len(),
        reserved: e.reserved_slots(),
        inspects: e.inspect_pending(),
        hidden: e.hidden_len(),
        dedupe: e.dedupe_len(),
        settings: e.settings(),
        cancel,
        delete,
        hide,
        friends_active: active,
    }
}

type Change = Box<dyn Fn(&mut ControlLane)>;

fn transitions() -> Vec<(&'static str, Vec<Settings>, bool)> {
    let on = s(true, false, true, true);
    vec![
        (
            "Flare off then on",
            vec![s(false, false, true, true), on],
            false,
        ),
        (
            "nearby off then on",
            vec![s(true, false, false, true), on],
            false,
        ),
        (
            "Enhanced on then off",
            vec![s(true, true, true, true), on],
            false,
        ),
        // "Hide me now" then Flare on
        ("Hide me now then Flare on", vec![on], true),
    ]
}

#[test]
fn latched_transitions_leave_the_clearing_done_and_merged_equals_one_by_one() {
    let _unused: Option<Change> = None;
    for (name, changes, hide_now) in transitions() {
        // One by one.
        let (mut e1, t) = loaded(30);
        let mut acts1 = vec![];
        let mut now_t = t;
        if hide_now {
            now_t += 1;
            acts1.extend(e1.step(at(now_t), Input::HideMeNow));
        }
        for st in &changes {
            now_t += 1;
            acts1.extend(set(&mut e1, now_t, *st));
        }
        // Merged through the lane, with the consumer held up (every change before one drain).
        let (mut e2, t2) = loaded(30);
        let mut lane = ControlLane::new(e2.settings());
        let mut acts2 = vec![];
        if hide_now {
            lane.hide_me_now();
        }
        for st in &changes {
            lane.set_settings(*st);
        }
        for i in lane.drain() {
            acts2.extend(e2.step(at(t2 + 1), i));
        }
        let (s1, s2) = (snapshot(&e1, &acts1), snapshot(&e2, &acts2));
        assert_eq!(s1, s2, "{name}: merged equals one by one");
        // Whatever the order, the clearing is done and the final value applied.
        assert_eq!(s2.held, 0, "{name}: media gone");
        assert_eq!(s2.queued, 0, "{name}: queue gone");
        assert_eq!(s2.inspects, 0, "{name}: no pending inspection");
        assert_eq!(s2.reserved, 0, "{name}");
        assert!(
            s2.nearby && s2.has_key,
            "{name}: final value applied with a new key"
        );
        assert!(s2.settings.flare_on, "{name}");
        // the hidden list as the table says
        let cleared_list = name.contains("Enhanced") || name.contains("Hide me now");
        assert_eq!(s2.hidden, usize::from(!cleared_list), "{name}: hidden list");
        // sends cancelled in the flare-off, Enhanced and Hide me now cases; held flares deleted
        // or hidden accordingly
        match name {
            "Flare off then on" => assert!(s2.cancel && s2.hide && !s2.delete, "{name}"),
            "nearby off then on" => assert!(!s2.cancel && !s2.hide && !s2.delete, "{name}"),
            _ => assert!(s2.cancel && s2.delete, "{name}"),
        }
        // a stale Inspected is ignored
        assert!(e2.held_ids().is_empty());
    }
}

#[test]
fn a_stale_inspected_after_a_merged_clearing_is_ignored() {
    let (mut e, t) = loaded(31);
    // the pending inspection's op is 2 (the received flare took op 1 earlier)
    let sess = e.session();
    let mut lane = ControlLane::new(e.settings());
    lane.set_settings(s(false, false, true, true));
    lane.set_settings(s(true, false, true, true));
    for i in lane.drain() {
        e.step(at(t + 1), i);
    }
    assert!(e.session() > sess);
    for op in 1..5 {
        let a = e.step(
            at(t + 2),
            Input::Inspected {
                session: sess,
                op,
                flare: [0; 16],
                result: InspectResult::Failed,
            },
        );
        assert!(a.is_empty());
    }
    assert!(e.held_ids().is_empty());
}

// ======== the flare gate ========

#[test]
fn gate_verdicts_ok_link_over_and_shared_over() {
    // small limits: 3 frames a link, 5 frames phone-wide
    let mut g = FlareGate::with_limits(3, 1_000, 5, 10_000);
    assert_eq!(g.charge(1, 0, 10), Verdict::Ok);
    assert_eq!(g.charge(1, 1, 10), Verdict::Ok);
    assert_eq!(g.charge(1, 2, 10), Verdict::Ok);
    assert_eq!(
        g.charge(1, 3, 10),
        Verdict::LinkOver,
        "this link used its own allowance"
    );
    assert_eq!(g.charge(2, 4, 10), Verdict::Ok);
    assert_eq!(g.charge(2, 5, 10), Verdict::Ok);
    // the phone-wide allowance (5) is used up by links 1 and 2 together; link 3 is within its own
    assert_eq!(
        g.charge(3, 6, 10),
        Verdict::SharedOver,
        "nothing is blamed on link 3"
    );
    // closing a link does not give the phone-wide allowance back
    g.forget(1);
    g.forget(2);
    assert_eq!(g.charge(4, 7, 10), Verdict::SharedOver);
    // the window rolls after 60 seconds
    assert_eq!(g.charge(5, 61_000, 10), Verdict::Ok);
    // bytes count too
    let mut g = FlareGate::with_limits(100, 100, 100, 1_000);
    assert_eq!(g.charge(1, 0, 60), Verdict::Ok);
    assert_eq!(g.charge(1, 1, 60), Verdict::LinkOver);
    let mut g = FlareGate::new();
    assert_eq!(g.charge(1, 0, MAX_FLARE_WIRE_BYTES), Verdict::Ok);
}

#[test]
fn gate_figures_hold_a_maximum_worst_case_minute_with_a_few_per_cent_to_spare() {
    // 40 maximum flares a minute per link plus the control frames of 1.10
    let mut g = FlareGate::new();
    let mut t = 0;
    let mut verdicts = vec![];
    for _ in 0..40 {
        verdicts.push(g.charge(1, t, 164));
        for _ in 0..16 {
            verdicts.push(g.charge(1, t, 16_399));
        }
        t += 10;
    }
    for _ in 0..30 {
        verdicts.push(g.charge(1, t, 654));
        verdicts.push(g.charge(1, t, 18));
    }
    for _ in 0..40 {
        verdicts.push(g.charge(1, t, 15));
    }
    assert!(
        verdicts.iter().all(|v| *v == Verdict::Ok),
        "an honest worst case fits"
    );
    // 200 flares a minute from one link is held to its gate
    let mut g = FlareGate::new();
    let mut over = 0;
    for i in 0..(200 * 17) {
        if g.charge(1, i / 100, 16_399) == Verdict::LinkOver {
            over += 1;
        }
    }
    assert!(over > 0);
}

// ======== test 21: the hidden-poster list ========

fn hid(e: &mut Engine<StdRng>, t: Clock, key: PubKey) -> Option<HiddenList> {
    saved(&e.step(t, Input::Hide(HideTarget::Poster(key))))
}

fn at_boot(boot: u32, seed: u64) -> Engine<StdRng> {
    Engine::new(
        Config {
            store_cap_bytes: 1 << 20,
            boot_count: boot,
        },
        StdRng::seed_from_u64(seed),
    )
}

const SIX_H: u64 = 6 * 60 * 60 * 1000;

#[test]
fn hidden_load_keeps_only_the_live_entries() {
    let mut e = at_boot(1, 1);
    let list = HiddenList {
        boot_count: 1,
        saved_mono_ms: 1_000,
        entries: vec![
            hidden::SavedHidden {
                key: [1; 33],
                remaining_mono_ms: 500,
                end_wall_ms: 0,
            },
            hidden::SavedHidden {
                key: [2; 33],
                remaining_mono_ms: 10_000,
                end_wall_ms: 0,
            },
            hidden::SavedHidden {
                key: [3; 33],
                remaining_mono_ms: 3_000,
                end_wall_ms: 0,
            },
        ],
    };
    let a = e.step(clock(2_000, T0_WALL), Input::HiddenLoad(list));
    // 1,000 ms have passed since the save: entry 1 (500 left) is gone, 2 and 3 remain
    assert!(!e.is_poster_hidden(&[1; 33], clock(2_000, T0_WALL)));
    assert!(e.is_poster_hidden(&[2; 33], clock(2_000, T0_WALL)));
    assert!(e.is_poster_hidden(&[3; 33], clock(2_000, T0_WALL)));
    assert_eq!(
        saved(&a).unwrap().entries.len(),
        2,
        "the shorter list is saved"
    );
}

#[test]
fn a_hide_survives_a_restart_for_its_full_six_hours_and_ends_at_six_hours() {
    let key = [4u8; 33];
    let t0 = clock(100_000, T0_WALL);
    let mut e = at_boot(1, 2);
    let list = hid(&mut e, t0, key).unwrap();
    // restart 2 hours later in the same boot
    let t1 = clock(100_000 + 2 * 3_600_000, T0_WALL + 2 * 3_600_000);
    let mut e2 = at_boot(1, 3);
    e2.step(t1, Input::HiddenLoad(list));
    assert!(e2.is_poster_hidden(&key, t1));
    let end = 100_000 + SIX_H;
    assert!(e2.is_poster_hidden(&key, clock(end - 1, 0)));
    assert!(
        !e2.is_poster_hidden(&key, clock(end, 0)),
        "ends at 6 hours from the hide"
    );
}

#[test]
fn the_257th_hide_drops_the_one_hidden_longest_ago() {
    let mut e = at_boot(1, 4);
    let mut last = None;
    for i in 0..256u32 {
        let mut k = [0u8; 33];
        k[..4].copy_from_slice(&i.to_be_bytes());
        last = hid(&mut e, clock(1_000 + u64::from(i), T0_WALL), k);
    }
    assert_eq!(e.hidden_len(), 256);
    assert_eq!(last.unwrap().entries.len(), 256);
    let mut k = [0u8; 33];
    k[..4].copy_from_slice(&256u32.to_be_bytes());
    let l = hid(&mut e, clock(2_000, T0_WALL), k).unwrap();
    assert_eq!(l.entries.len(), 256);
    let now = clock(2_000, T0_WALL);
    let mut first = [0u8; 33];
    first[..4].copy_from_slice(&0u32.to_be_bytes());
    assert!(!e.is_poster_hidden(&first, now), "the oldest was dropped");
    for i in 1..257u32 {
        let mut k = [0u8; 33];
        k[..4].copy_from_slice(&i.to_be_bytes());
        assert!(e.is_poster_hidden(&k, now), "entry {i} kept");
    }
    // hiding the same poster again refreshes it instead of adding another
    let n = e.hidden_len();
    hid(&mut e, clock(3_000, T0_WALL), k);
    assert_eq!(e.hidden_len(), n);
}

#[test]
fn a_wall_clock_rolled_back_and_a_restart_in_the_same_boot_still_ends_at_real_six_hours() {
    // a hide made at 12:00 with the wall clock moved back to 10:00 at real 14:00 and the process
    // restarted (same boot) still ends at real 18:00
    let key = [5u8; 33];
    let h = 3_600_000u64;
    let hide_at = clock(12 * h, 12 * h);
    let mut e = at_boot(1, 5);
    let list = hid(&mut e, hide_at, key).unwrap();
    let restart = clock(14 * h, 10 * h); // real 14:00, wall says 10:00
    let mut e2 = at_boot(1, 6);
    e2.step(restart, Input::HiddenLoad(list));
    assert!(e2.is_poster_hidden(&key, clock(18 * h - 1, 0)));
    assert!(!e2.is_poster_hidden(&key, clock(18 * h, 0)));
    // a forward jump does not end it early
    let list = {
        let mut e3 = at_boot(1, 7);
        hid(&mut e3, hide_at, key).unwrap()
    };
    let mut e4 = at_boot(1, 8);
    e4.step(clock(13 * h, 40 * h), Input::HiddenLoad(list));
    assert!(e4.is_poster_hidden(&key, clock(13 * h, 40 * h)));
    assert!(e4.is_poster_hidden(&key, clock(18 * h - 1, 90 * h)));
}

#[test]
fn saving_and_loading_repeatedly_never_moves_the_end() {
    let key = [6u8; 33];
    let h = 3_600_000u64;
    let mut e = at_boot(1, 9);
    let mut list = hid(&mut e, clock(10 * h, 10 * h), key).unwrap();
    for i in 1..=8u64 {
        // each round: load into a new process, then save again, with a different wall clock
        let now = clock(10 * h + i * 20 * 60_000, (i * 7_919) % 1_000 * h);
        let mut p = at_boot(1, 20 + i);
        let acts = p.step(now, Input::HiddenLoad(list.clone()));
        list = saved(&acts).unwrap();
        assert!(p.is_poster_hidden(&key, clock(16 * h - 1, 0)));
        assert!(!p.is_poster_hidden(&key, clock(16 * h, 0)));
    }
}

#[test]
fn after_a_reboot_the_saved_wall_end_is_used_clamped_to_six_hours_from_loading() {
    let key = [7u8; 33];
    let h = 3_600_000u64;
    let w0 = T0_WALL;
    let mut e = at_boot(1, 10);
    let list = hid(&mut e, clock(5 * h, w0), key).unwrap(); // saved end: w0 + 6 h
    // reboot (boot count 2); mono restarts small. Two hours later by the wall clock: 4 h left.
    let now = clock(5_000, w0 + 2 * h);
    let mut p = at_boot(2, 11);
    p.step(now, Input::HiddenLoad(list.clone()));
    assert!(p.is_poster_hidden(&key, clock(5_000 + 4 * h - 1, 0)));
    assert!(!p.is_poster_hidden(&key, clock(5_000 + 4 * h, 0)));
    // a clock moved back before the reboot makes the hide run longer than 6 h from the hide,
    // but never beyond 6 hours from loading
    let now = clock(5_000, w0 - 10 * h);
    let mut p = at_boot(2, 12);
    p.step(now, Input::HiddenLoad(list.clone()));
    assert!(p.is_poster_hidden(&key, clock(5_000 + 6 * h - 1, 0)));
    assert!(
        !p.is_poster_hidden(&key, clock(5_000 + 6 * h, 0)),
        "a bound, not a promise of exactness"
    );
    // a clock moved forward past the end ends it early
    let now = clock(5_000, w0 + 7 * h);
    let mut p = at_boot(2, 13);
    p.step(now, Input::HiddenLoad(list));
    assert!(!p.is_poster_hidden(&key, now));
    assert_eq!(p.hidden_len(), 0);
}

#[test]
fn a_monotonic_clock_that_went_backwards_is_treated_like_a_reboot() {
    let key = [8u8; 33];
    let h = 3_600_000u64;
    let mut e = at_boot(1, 14);
    let list = hid(&mut e, clock(10 * h, T0_WALL), key).unwrap();
    // same boot count but mono is earlier than the saved mono: only the wall clock is trusted
    let mut p = at_boot(1, 15);
    p.step(clock(5 * h, T0_WALL + h), Input::HiddenLoad(list));
    assert!(p.is_poster_hidden(&key, clock(5 * h + 5 * h - 1, 0)));
    assert!(!p.is_poster_hidden(&key, clock(5 * h + 5 * h, 0)));
}
