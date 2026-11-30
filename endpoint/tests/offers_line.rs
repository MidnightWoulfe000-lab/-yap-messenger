//! B12, part 2: the 600-entries-a-minute budget, the waiting line and a removal burst (fake clock).
use yap_endpoint::offers::*;

const KEY: [u8; 32] = [0x42; 32];
const DAY: i64 = 86_400_000;

fn store(name: &str) -> Store {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("work")
        .join(name)
        .join("db.sqlite");
    Store::create(&p, &KEY, Flavour::Carrier)
}
fn k(n: u32) -> Key {
    let mut v = vec![0u8; 48];
    v[..4].copy_from_slice(&n.to_be_bytes());
    v
}
fn oid(n: u64) -> OfferId {
    n.to_be_bytes()
}
fn want(o: &Offer, map: u64) -> Vec<u8> {
    encode_want(&Want {
        offer: o.id,
        busy: false,
        map,
    })
}

/// Use the whole budget at t = 0: ten answered offers of 60 entries from a link that is not in the test.
fn exhaust(r: &mut Responder) {
    for _ in 0..10 {
        assert_eq!(r.offer(1000, 60, 0), Answer::Answered);
    }
    assert_eq!(r.free(0), 0);
}

// ----------------------------------------------------------------------------------- budget

#[test]
fn the_budget_is_600_entries_over_a_rolling_minute_and_an_answer_drops_out_at_exactly_60_seconds() {
    let mut r = Responder::new();
    exhaust(&mut r);
    assert_eq!(r.free(59_999), 0);
    assert_eq!(r.free(60_000), 600);
    // A second batch at t = 30 s ages out on its own clock.
    let mut r = Responder::new();
    assert_eq!(r.offer(1, 64, 0), Answer::Answered);
    assert_eq!(r.offer(1, 64, 30_000), Answer::Answered);
    assert_eq!(
        (
            r.used(59_999),
            r.used(60_000),
            r.used(89_999),
            r.used(90_000)
        ),
        (128, 64, 64, 0)
    );
}

#[test]
fn an_offer_is_answered_whole_or_not_at_all() {
    let mut r = Responder::new();
    for _ in 0..9 {
        assert_eq!(r.offer(1, 64, 0), Answer::Answered); // 576
    }
    assert_eq!(r.free(0), 24);
    assert_eq!(
        r.offer(2, 64, 0),
        Answer::Busy,
        "24 free is not enough for 64: no partial answer"
    );
    assert_eq!(r.free(0), 24, "a busy answer counts nothing");
    assert_eq!(r.line(), vec![2]);
}

// ------------------------------------------------------------------------------ the line

#[test]
fn the_front_link_keeps_its_place_while_budget_is_short_and_is_answered_at_the_first_instant_it_is_enough()
 {
    let mut r = Responder::new();
    exhaust(&mut r);
    assert_eq!(r.offer(1, 64, 100), Answer::Busy); // A joins
    assert_eq!(r.offer(2, 10, 200), Answer::Busy); // B joins behind
    for t in (5_100..60_000).step_by(5_000) {
        assert_eq!(r.offer(1, 64, t), Answer::Busy, "short at {t}");
        assert_eq!(r.line(), vec![1, 2], "the front keeps its place");
    }
    assert_eq!(r.offer(1, 64, 59_999), Answer::Busy);
    assert_eq!(
        r.offer(1, 64, 60_000),
        Answer::Answered,
        "everything answered at 0 stops counting at exactly 60,000"
    );
    assert_eq!(r.line(), vec![2]);
}

#[test]
fn budget_that_comes_free_is_held_for_the_front_link_and_others_get_busy() {
    let mut r = Responder::new();
    exhaust(&mut r);
    assert_eq!(r.offer(1, 64, 100), Answer::Busy); // A, the front
    // At 60 s the whole budget is free, but it is held for A: a small offer from C is busy, and C joins.
    assert_eq!(r.offer(3, 1, 60_000), Answer::Busy);
    assert_eq!(r.line(), vec![1, 3]);
    assert_eq!(r.free(60_000), 600);
    assert_eq!(r.offer(1, 64, 60_005), Answer::Answered);
}

#[test]
fn the_front_link_has_10_seconds_from_when_enough_is_held_and_exactly_10_seconds_is_too_late() {
    let mut r = Responder::new();
    exhaust(&mut r);
    r.offer(1, 64, 100); // A
    r.offer(2, 10, 200); // B
    r.advance(60_000); // window for A: [60,000, 70,000)
    assert_eq!(r.line(), vec![1, 2]);
    r.advance(69_999);
    assert_eq!(
        r.line(),
        vec![1, 2],
        "A is still inside its window at start + 10 s - 1 ms"
    );
    // B retrying meanwhile gets busy.
    assert_eq!(r.offer(2, 10, 65_000), Answer::Busy);
    r.advance(70_000);
    assert_eq!(
        r.line(),
        vec![2, 1],
        "A did not retry in time: it goes to the back"
    );
    assert_eq!(
        r.offer(2, 10, 70_000),
        Answer::Answered,
        "B's turn starts when A's ended"
    );
}

#[test]
fn a_retry_at_exactly_the_end_of_the_window_is_busy_and_the_link_is_now_at_the_back() {
    let mut r = Responder::new();
    exhaust(&mut r);
    r.offer(1, 64, 100);
    r.offer(2, 10, 200);
    assert_eq!(r.offer(1, 64, 70_000), Answer::Busy);
    assert_eq!(r.line(), vec![2, 1]);
}

#[test]
fn a_retry_one_millisecond_before_the_end_of_the_window_is_answered() {
    let mut r = Responder::new();
    exhaust(&mut r);
    r.offer(1, 64, 100);
    r.offer(2, 10, 200);
    assert_eq!(r.offer(1, 64, 69_999), Answer::Answered);
    assert_eq!(r.line(), vec![2]);
}

#[test]
fn the_front_link_closing_while_budget_is_held_passes_the_turn_to_the_next() {
    let mut r = Responder::new();
    exhaust(&mut r);
    r.offer(1, 64, 100);
    r.offer(2, 10, 200);
    r.advance(60_000); // A holds the budget
    r.close(1, 62_000);
    assert_eq!(r.line(), vec![2]);
    assert_eq!(
        r.offer(2, 10, 62_000),
        Answer::Answered,
        "B's window opened when A left, and the budget was already there"
    );
}

#[test]
fn a_link_that_closes_in_the_middle_of_the_line_just_leaves_it() {
    let mut r = Responder::new();
    exhaust(&mut r);
    r.offer(1, 64, 100);
    r.offer(2, 10, 200);
    r.offer(3, 10, 300);
    r.close(2, 400);
    assert_eq!(r.line(), vec![1, 3]);
}

#[test]
fn a_link_not_in_the_line_gets_busy_while_anyone_waits_and_joins_at_the_back_once() {
    let mut r = Responder::new();
    exhaust(&mut r);
    r.offer(1, 64, 100);
    for t in [5_000, 10_000, 15_000] {
        assert_eq!(r.offer(9, 1, t), Answer::Busy);
    }
    assert_eq!(r.line(), vec![1, 9], "joined once, not three times");
}

#[test]
fn a_fast_link_and_a_slow_link_both_get_their_turn() {
    let mut r = Responder::new();
    exhaust(&mut r);
    let (slow, fast) = (1u32, 2u32);
    assert_eq!(r.offer(slow, 64, 100), Answer::Busy);
    assert_eq!(r.offer(fast, 64, 200), Answer::Busy);
    // The slow link retries every 40 s (it comes back at 80 s and 120 s); the fast one every 5 s.
    let mut answered: Vec<(LinkId, u64)> = Vec::new();
    let mut t = 5_000u64;
    while t <= 130_000 {
        if answered.iter().all(|(l, _)| *l != fast) && r.offer(fast, 64, t) == Answer::Answered {
            answered.push((fast, t));
        }
        if answered.iter().all(|(l, _)| *l != slow)
            && (t == 80_000 || t == 120_000)
            && r.offer(slow, 64, t) == Answer::Answered
        {
            answered.push((slow, t));
        }
        t += 5_000;
    }
    // Slow's window was [60,000, 70,000): missed, so the fast link was answered at 70,000 and slow at 80,000.
    assert_eq!(answered, vec![(fast, 70_000), (slow, 80_000)]);
}

#[test]
fn twelve_links_each_offering_64_entries_are_all_answered_in_turn() {
    let mut r = Responder::new();
    let mut done: Vec<(LinkId, u64)> = Vec::new();
    let mut t = 0u64;
    while done.len() < 12 && t <= 300_000 {
        for l in 0..12u32 {
            if done.iter().all(|(d, _)| *d != l) && r.offer(l, 64, t) == Answer::Answered {
                done.push((l, t));
            }
        }
        t += 5_000;
    }
    let at0: Vec<LinkId> = done
        .iter()
        .filter(|(_, t)| *t == 0)
        .map(|(l, _)| *l)
        .collect();
    assert_eq!(at0, (0..9).collect::<Vec<_>>(), "576 of 600 at once");
    let later: Vec<(LinkId, u64)> = done.iter().filter(|(_, t)| *t > 0).copied().collect();
    assert_eq!(
        later,
        vec![(9, 60_000), (10, 60_000), (11, 60_000)],
        "in the order they joined, as soon as the minute rolls over"
    );
    assert!(r.line().is_empty());
}

#[test]
fn links_arriving_and_leaving_while_others_wait() {
    let mut r = Responder::new();
    exhaust(&mut r);
    r.offer(1, 64, 0);
    r.offer(2, 64, 1_000);
    r.offer(3, 64, 2_000);
    r.close(2, 10_000);
    r.offer(4, 64, 20_000);
    assert_eq!(r.line(), vec![1, 3, 4]);
    assert_eq!(r.offer(1, 64, 60_000), Answer::Answered);
    assert_eq!(
        r.offer(3, 64, 60_000),
        Answer::Answered,
        "free (536) covers the next link's whole offer at once"
    );
    r.close(4, 61_000);
    assert!(r.line().is_empty());
}

// ------------------------------------------------------------------------ removal burst

/// A removal burst: 127 senders' removal pieces (class 2) all reach one carrier. The carrier offers them
/// to a phone in pages of 64 against that phone's budget, and the copies never rise.
#[test]
fn a_removal_burst_from_127_senders_through_one_carrier_is_offered_in_two_pages_with_exact_accounting()
 {
    let mut s = store("burst");
    let keys: Vec<Key> = (0..127).map(k).collect();
    s.add_many(&keys, 2, 8, 8, 1000, DAY).unwrap();
    let mut link = Link::new();
    let mut phone = Responder::new();
    let mut offered = 0;
    for n in 0..2u64 {
        let o = link.next_offer(&mut s, oid(n), 0).unwrap().unwrap();
        assert_eq!(phone.offer(7, o.entries.len(), 0), Answer::Answered);
        let map = if o.entries.len() == 64 {
            u64::MAX
        } else {
            (1u64 << o.entries.len()) - 1
        };
        let send = link.on_want(&mut s, &want(&o, map), 1, false).unwrap();
        assert_eq!(send.len(), o.entries.len());
        for i in send {
            link.on_ack(&mut s, &encode_ack(&o.id, i as u8)).unwrap();
        }
        offered += o.entries.len();
        s.check_invariants();
    }
    assert_eq!(offered, 127);
    assert_eq!(phone.used(0), 127);
    assert!(
        link.next_offer(&mut s, oid(3), 0).unwrap().is_none(),
        "every piece is settled on this link"
    );
    for key in &keys {
        let c = s.copies(key).unwrap();
        assert_eq!((c.available, c.spent, c.reserved), (4, 4, 0));
    }
    assert_eq!(s.total_accounted(), 127 * 8);
}

#[test]
fn a_removal_burst_across_a_restart_never_raises_the_copy_total() {
    let mut s = store("burst-restart");
    let keys: Vec<Key> = (0..127).map(k).collect();
    s.add_many(&keys, 2, 8, 8, 1000, DAY).unwrap();
    let mut link = Link::new();
    let o = link.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    link.on_want(&mut s, &want(&o, u64::MAX), 1, false).unwrap();
    for i in 0..30u8 {
        link.on_ack(&mut s, &encode_ack(&o.id, i)).unwrap();
    }
    // The phone restarts with 34 entries sent and not yet acknowledged: they count as spent.
    let mut s = s.reopen();
    assert_eq!(s.total_accounted(), 127 * 8);
    let spent: i64 = keys.iter().map(|x| s.copies(x).unwrap().spent).sum();
    assert_eq!(
        spent,
        64 * 4,
        "all 64 reserved copies-of-4 are spent, none came back"
    );
    s.check_invariants();
    // A new link after the restart starts afresh: it is offered the whole burst again, from what is left.
    let mut link2 = Link::new();
    let o2 = link2.next_offer(&mut s, oid(2), 100).unwrap().unwrap();
    assert_eq!(o2.entries.len(), 64);
    assert_eq!(o2.entries[0].entry.given, 2, "4 available -> 2 given");
    s.check_invariants();
}

#[test]
fn twelve_carriers_pushing_a_burst_into_one_phone_are_delayed_by_the_budget_not_lost() {
    // Each of 12 links brings a page of 64 removal pieces to one phone. The phone answers 9 at once and the
    // other 3 as soon as the minute rolls over; nothing is released or spent for the delayed ones meanwhile.
    let mut phone = Responder::new();
    let mut stores: Vec<Store> = (0..12).map(|i| store(&format!("burst-12-{i}"))).collect();
    let mut links: Vec<Link> = (0..12).map(|_| Link::new()).collect();
    for (i, s) in stores.iter_mut().enumerate() {
        let keys: Vec<Key> = (0..64).map(|n| k(i as u32 * 1000 + n)).collect();
        s.add_many(&keys, 2, 8, 8, 1000, DAY).unwrap();
    }
    let mut delivered = [false; 12];
    let mut at = [0u64; 12];
    let mut t = 0u64;
    while delivered.iter().any(|d| !d) && t <= 300_000 {
        for i in 0..12 {
            if delivered[i] {
                continue;
            }
            links[i].tick(&mut stores[i], t, true).unwrap();
            let Some(o) = links[i].offer.clone().or_else(|| {
                links[i]
                    .next_offer(&mut stores[i], oid(t * 16 + i as u64), t)
                    .unwrap()
            }) else {
                continue;
            };
            if o.answered_ms.is_some() {
                continue;
            }
            if o.sent_ms == t || t >= links[i].retry_at {
                match phone.offer(i as u32, 64, t) {
                    Answer::Answered => {
                        let send = links[i]
                            .on_want(&mut stores[i], &want(&o, u64::MAX), t, false)
                            .unwrap();
                        for j in send {
                            links[i]
                                .on_ack(&mut stores[i], &encode_ack(&o.id, j as u8))
                                .unwrap();
                        }
                        delivered[i] = true;
                        at[i] = t;
                    }
                    Answer::Busy => {
                        // A busy WANT: the sender releases and retries in 5 s (it is in the line).
                        links[i]
                            .on_want(
                                &mut stores[i],
                                &encode_want(&Want {
                                    offer: o.id,
                                    busy: true,
                                    map: 0,
                                }),
                                t,
                                true,
                            )
                            .unwrap();
                        let c = stores[i].copies(&k(i as u32 * 1000)).unwrap();
                        assert_eq!(
                            (c.available, c.reserved, c.spent),
                            (8, 0, 0),
                            "a busy answer costs nothing"
                        );
                    }
                }
            }
        }
        t += 5_000;
    }
    assert!(delivered.iter().all(|d| *d));
    assert_eq!(at[..9], [0; 9]);
    assert_eq!(at[9..], [60_000; 3]);
    for s in &stores {
        s.check_invariants();
        assert_eq!(s.total_accounted(), 64 * 8);
    }
}
