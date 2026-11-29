//! B12, part 1: offers, wants, reservations and paging on gate 1's real tables (fake clock, real restarts).
use std::collections::HashSet;
use yap_endpoint::offers::*;

const KEY: [u8; 32] = [0x42; 32];

fn store(name: &str, f: Flavour) -> Store {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("work")
        .join(name)
        .join("db.sqlite");
    Store::create(&p, &KEY, f)
}
fn k(n: u32) -> Key {
    let mut v = vec![0u8; 48];
    v[..4].copy_from_slice(&n.to_be_bytes());
    v[4..8].copy_from_slice(&n.to_le_bytes());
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
fn busy(o: &Offer) -> Vec<u8> {
    encode_want(&Want {
        offer: o.id,
        busy: true,
        map: 0,
    })
}
const DAY: i64 = 86_400_000;

fn carrier(name: &str) -> Store {
    store(name, Flavour::Carrier)
}

// ---------------------------------------------------------------------------- reserving copies

#[test]
fn twelve_offers_from_96_copies_promise_48_24_12_and_so_on() {
    let mut s = carrier("twelve");
    s.add(&k(1), 1, 96, 96, 1000, DAY).unwrap();
    let mut links: Vec<Link> = (0..12).map(|_| Link::new()).collect();
    let mut given = Vec::new();
    for (i, l) in links.iter_mut().enumerate() {
        let o = l.next_offer(&mut s, oid(i as u64), 0).unwrap().unwrap();
        given.push(o.entries[0].entry.given);
        s.check_invariants();
    }
    assert_eq!(given, vec![48, 24, 12, 6, 3, 1, 1, 0, 0, 0, 0, 0]);
    let c = s.copies(&k(1)).unwrap();
    assert_eq!((c.available, c.reserved, c.spent), (1, 95, 0));
    assert_eq!(s.reservation_rows(), 7, "a last copy (0) reserves nothing");
}

#[test]
fn two_and_three_copies_split_one_given_and_a_last_copy_reserves_nothing() {
    let mut s = carrier("split");
    s.add(&k(1), 1, 2, 2, 1, DAY).unwrap();
    s.add(&k(2), 1, 3, 3, 2, DAY).unwrap();
    s.add(&k(3), 1, 1, 1, 3, DAY).unwrap();
    let o = Link::new().next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    let g: Vec<u8> = o.entries.iter().map(|e| e.entry.given).collect();
    assert_eq!(g, vec![1, 1, 0]);
    assert_eq!(s.copies(&k(1)).unwrap().available, 1); // kept 1
    assert_eq!(s.copies(&k(2)).unwrap().available, 2); // kept 2
    assert_eq!(s.copies(&k(3)).unwrap().available, 1); // the holder keeps its last copy
    assert_eq!(s.reservation_rows(), 2);
}

#[test]
fn an_offer_holds_at_most_64_entries_and_a_link_has_one_offer_outstanding() {
    let mut s = carrier("cap64");
    let keys: Vec<Key> = (0..200).map(k).collect();
    s.add_many(&keys, 1, 8, 8, 1000, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    assert_eq!(o.entries.len(), 64);
    assert!(
        l.next_offer(&mut s, oid(2), 0).unwrap().is_none(),
        "one offer at a time"
    );
    assert_eq!(s.reservation_rows(), 64);
}

#[test]
fn twelve_links_of_64_entries_make_exactly_768_reservations_and_no_more() {
    // 768 envelopes of 255 copies. Link i first walks past i pages (declining them, which settles them on that
    // link only), so every link holds a different 64 entries and all 768 can be reserved at once.
    let mut s = carrier("res768");
    let keys: Vec<Key> = (0..768).map(k).collect();
    s.add_many(&keys, 1, 255, 255, 1000, DAY).unwrap();
    let mut links: Vec<Link> = (0..12).map(|_| Link::new()).collect();
    for (i, l) in links.iter_mut().enumerate() {
        for j in 0..i {
            let o = l
                .next_offer(&mut s, oid((i * 100 + j) as u64), 0)
                .unwrap()
                .unwrap();
            l.on_want(&mut s, &want(&o, 0), 0, false).unwrap();
        }
        let o = l
            .next_offer(&mut s, oid(9000 + i as u64), 0)
            .unwrap()
            .unwrap();
        assert_eq!(o.entries.len(), 64);
    }
    assert_eq!(s.reservation_rows(), MAX_RESERVATIONS);
    s.check_invariants();
}

#[test]
fn an_ack_turns_the_reservation_into_spent_and_deletes_the_record() {
    let mut s = carrier("ack");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    assert_eq!(
        l.on_want(&mut s, &want(&o, 1), 100, false).unwrap(),
        vec![0]
    );
    l.on_ack(&mut s, &encode_ack(&o.id, 0)).unwrap();
    let c = s.copies(&k(1)).unwrap();
    assert_eq!((c.available, c.reserved, c.spent), (5, 0, 5));
    assert_eq!(
        s.reservation_rows(),
        0,
        "spent reservation records are deleted once settled"
    );
    assert!(l.is_settled(&k(1)));
    s.check_invariants();
}

#[test]
fn a_duplicate_unknown_or_out_of_range_ack_changes_nothing() {
    let mut s = carrier("ack-dup");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    l.on_want(&mut s, &want(&o, 1), 1, false).unwrap();
    l.on_ack(&mut s, &encode_ack(&o.id, 0)).unwrap();
    let before = s.copies(&k(1)).unwrap();
    assert_eq!(l.on_ack(&mut s, &encode_ack(&o.id, 0)), Err(Err::Ignored)); // duplicate
    assert_eq!(
        l.on_ack(&mut s, &encode_ack(&oid(99), 0)),
        Err(Err::Ignored)
    ); // unknown
    assert_eq!(s.copies(&k(1)).unwrap(), before);
    // Index at or above the entry count is refused; wrong lengths are refused.
    let mut l2 = Link::new();
    s.add(&k(2), 1, 10, 10, 2, DAY).unwrap();
    let o2 = l2.next_offer(&mut s, oid(2), 0).unwrap().unwrap();
    l2.on_want(&mut s, &want(&o2, 1), 1, false).unwrap();
    assert_eq!(o2.entries.len(), 2);
    assert_eq!(
        l2.on_ack(&mut s, &encode_ack(&o2.id, 2)),
        Err(Err::Refused("ACK index"))
    );
    assert_eq!(
        l2.on_ack(&mut s, &[0u8; 8]),
        Err(Err::Refused("ACK length"))
    );
    assert_eq!(
        l2.on_ack(&mut s, &[0u8; 10]),
        Err(Err::Refused("ACK length"))
    );
}

#[test]
fn a_row_with_no_available_and_no_reserved_copies_is_deleted_with_its_counter_charge() {
    let mut s = carrier("zero");
    s.add(&k(1), 1, 4, 4, 1, DAY).unwrap();
    s.add(&k(2), 1, 4, 4, 2, DAY).unwrap();
    assert_eq!(s.counters(), (2, 128));
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap(); // gives 2 of each
    // Nothing in the rules empties "available" (the holder always keeps one); force the case the rule names.
    s.conn
        .execute(
            "UPDATE carrier_state SET copies_available = 0 WHERE relay_key = ?1",
            [k(1)],
        )
        .unwrap();
    assert!(s.exists(&k(1)), "reserved copies keep the row");
    l.on_want(&mut s, &want(&o, 0b11), 1, false).unwrap();
    l.on_ack(&mut s, &encode_ack(&o.id, 0)).unwrap();
    assert!(
        !s.exists(&k(1)),
        "available and reserved both zero: deleted"
    );
    assert!(s.exists(&k(2)));
    assert_eq!(s.counters(), (1, 64));
    s.check_invariants();
}

// ------------------------------------------------------------------------------- releasing

#[test]
fn an_unwanted_entry_is_released_and_settled_and_a_wanted_one_is_sent() {
    let mut s = carrier("unwanted");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    s.add(&k(2), 1, 10, 10, 2, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    let send = l.on_want(&mut s, &want(&o, 0b10), 5, false).unwrap();
    assert_eq!(send, vec![1]);
    assert_eq!(s.copies(&k(1)).unwrap().available, 10, "released in full");
    assert!(l.is_settled(&k(1)) && !l.is_settled(&k(2)));
    assert_eq!(s.copies(&k(2)).unwrap().reserved, 5);
}

#[test]
fn a_busy_want_releases_everything_settles_nothing_and_backs_off_30_seconds() {
    let mut s = carrier("busy");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 1000).unwrap().unwrap();
    assert_eq!(
        l.on_want(&mut s, &busy(&o), 2000, false).unwrap(),
        Vec::<usize>::new()
    );
    let c = s.copies(&k(1)).unwrap();
    assert_eq!((c.available, c.reserved, c.spent), (10, 0, 0));
    assert!(!l.is_settled(&k(1)));
    assert!(l.next_offer(&mut s, oid(2), 31_999).unwrap().is_none());
    assert!(
        l.next_offer(&mut s, oid(2), 32_000).unwrap().is_some(),
        "retry at exactly busy time + 30 s"
    );
}

#[test]
fn no_want_for_10_seconds_releases_and_the_boundary_is_exact() {
    let mut s = carrier("nowant");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut l = Link::new();
    l.next_offer(&mut s, oid(1), 5000).unwrap().unwrap();
    l.tick(&mut s, 14_999, false).unwrap();
    assert_eq!(
        s.copies(&k(1)).unwrap().reserved,
        5,
        "still waiting at start + 10 s - 1 ms"
    );
    l.tick(&mut s, 15_000, false).unwrap();
    let c = s.copies(&k(1)).unwrap();
    assert_eq!(
        (c.available, c.reserved, c.spent),
        (10, 0, 0),
        "released at exactly start + 10 s"
    );
    assert_eq!(l.retry_at, 45_000);
}

#[test]
fn back_off_doubles_from_30_seconds_up_to_10_minutes() {
    let mut s = carrier("backoff");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut l = Link::new();
    let mut now = 0u64;
    let mut delays = Vec::new();
    for i in 0..8 {
        let o = l.next_offer(&mut s, oid(i), now).unwrap().unwrap();
        assert!(l.next_offer(&mut s, oid(100 + i), now).unwrap().is_none());
        l.on_want(&mut s, &busy(&o), now, false).unwrap();
        delays.push(l.retry_at - now);
        assert!(
            l.next_offer(&mut s, oid(200), l.retry_at - 1)
                .unwrap()
                .is_none()
        );
        now = l.retry_at;
    }
    assert_eq!(
        delays,
        vec![
            30_000, 60_000, 120_000, 240_000, 480_000, 600_000, 600_000, 600_000
        ]
    );
}

#[test]
fn a_waiting_link_retries_every_5_seconds_instead_of_backing_off() {
    let mut s = carrier("lineretry");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    l.on_want(&mut s, &busy(&o), 100, true).unwrap();
    assert_eq!(l.retry_at, 5_100);
}

#[test]
fn a_want_with_bits_past_the_count_a_bad_length_or_a_bad_status_is_refused() {
    let mut s = carrier("wantbad");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    s.add(&k(2), 1, 10, 10, 2, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    assert!(
        matches!(
            l.on_want(&mut s, &want(&o, 0b100), 1, false),
            Err(Err::Refused(_))
        ),
        "bit 2 of a 2-entry offer"
    );
    assert!(matches!(
        l.on_want(&mut s, &want(&o, 1 << 63), 1, false),
        Err(Err::Refused(_))
    ));
    assert!(matches!(
        l.on_want(&mut s, &want(&o, 0b11)[..16], 1, false),
        Err(Err::Refused(_))
    ));
    let mut long = want(&o, 0b11);
    long.push(0);
    assert!(matches!(
        l.on_want(&mut s, &long, 1, false),
        Err(Err::Refused(_))
    ));
    let mut status = want(&o, 0b11);
    status[8] = 2;
    assert!(matches!(
        l.on_want(&mut s, &status, 1, false),
        Err(Err::Refused(_))
    ));
    assert_eq!(
        s.copies(&k(1)).unwrap().reserved,
        5,
        "a refused frame changes nothing"
    );
    // The map is big-endian: bit i is the value 1 << i, so the last byte holds entries 0 to 7.
    let w = decode_want(&want(&o, 0b01)).unwrap();
    assert_eq!(encode_want(&w)[16], 0b01);
    assert_eq!(
        l.on_want(&mut s, &want(&o, 0b01), 1, false).unwrap(),
        vec![0]
    );
}

#[test]
fn a_want_for_an_unknown_offer_or_a_second_want_is_ignored() {
    let mut s = carrier("wantdup");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    let ghost = encode_want(&Want {
        offer: oid(77),
        busy: false,
        map: 1,
    });
    assert_eq!(l.on_want(&mut s, &ghost, 1, false), Err(Err::Ignored));
    assert_eq!(l.on_want(&mut s, &want(&o, 1), 1, false).unwrap(), vec![0]);
    assert_eq!(
        l.on_want(&mut s, &want(&o, 0), 2, false),
        Err(Err::Ignored),
        "the second WANT does not release anything"
    );
    assert_eq!(s.copies(&k(1)).unwrap().reserved, 5);
}

// -------------------------------------------------------------------------------- uncertain

#[test]
fn no_ack_for_30_seconds_is_uncertain_spent_and_offered_again_with_an_exact_boundary() {
    let mut s = carrier("uncertain");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    l.on_want(&mut s, &want(&o, 1), 1000, false).unwrap();
    l.tick(&mut s, 30_999, false).unwrap();
    assert_eq!(
        s.copies(&k(1)).unwrap().reserved,
        5,
        "live at answer + 30 s - 1 ms"
    );
    l.tick(&mut s, 31_000, false).unwrap();
    let c = s.copies(&k(1)).unwrap();
    assert_eq!(
        (c.available, c.reserved, c.spent),
        (5, 0, 5),
        "spent, never released"
    );
    assert!(!l.is_settled(&k(1)));
    let again = l.next_offer(&mut s, oid(2), 31_000).unwrap().unwrap();
    assert_eq!(again.entries[0].entry.key, k(1), "offered again later");
    assert_eq!(
        again.entries[0].entry.given, 2,
        "from what is still available (5 -> 2 given)"
    );
    s.check_invariants();
}

#[test]
fn a_late_ack_after_the_30_seconds_changes_nothing() {
    let mut s = carrier("lateack");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    l.on_want(&mut s, &want(&o, 1), 0, false).unwrap();
    l.tick(&mut s, 30_000, false).unwrap();
    let before = s.copies(&k(1)).unwrap();
    assert_eq!(l.on_ack(&mut s, &encode_ack(&o.id, 0)), Err(Err::Ignored));
    assert_eq!(s.copies(&k(1)).unwrap(), before);
}

#[test]
fn a_link_closing_mid_send_spends_and_one_closing_before_a_want_releases() {
    let mut s = carrier("closemid");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    s.add(&k(2), 1, 10, 10, 2, DAY).unwrap();
    let mut a = Link::new();
    let oa = a.next_offer(&mut s, oid(1), 0).unwrap().unwrap(); // both entries, 5 each reserved
    assert_eq!(oa.entries.len(), 2);
    a.on_want(&mut s, &want(&oa, 0b01), 1, false).unwrap(); // k(1) sending, k(2) released and settled
    a.close(&mut s).unwrap();
    let c = s.copies(&k(1)).unwrap();
    assert_eq!(
        (c.available, c.reserved, c.spent),
        (5, 0, 5),
        "sent and not acknowledged: spent"
    );
    let c = s.copies(&k(2)).unwrap();
    assert_eq!((c.available, c.reserved, c.spent), (10, 0, 0));
    let mut b = Link::new();
    b.next_offer(&mut s, oid(2), 0).unwrap().unwrap();
    b.close(&mut s).unwrap();
    let c = s.copies(&k(2)).unwrap();
    assert_eq!(
        (c.available, c.reserved, c.spent),
        (10, 0, 0),
        "never sent: released"
    );
    s.check_invariants();
}

#[test]
fn a_new_link_starts_afresh_after_a_close() {
    let mut s = carrier("fresh");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    let mut a = Link::new();
    let o = a.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    a.on_want(&mut s, &want(&o, 0), 1, false).unwrap(); // unwanted: settled on this link
    assert!(a.is_settled(&k(1)));
    assert!(a.next_offer(&mut s, oid(2), 2).unwrap().is_none());
    a.close(&mut s).unwrap();
    assert!(
        Link::new().next_offer(&mut s, oid(3), 3).unwrap().is_some(),
        "settled state was memory only"
    );
}

// ----------------------------------------------------------------------------------- restarts

#[test]
fn a_restart_with_a_reservation_outstanding_counts_it_as_spent_and_never_adds_copies() {
    let mut s = carrier("restart");
    s.add(&k(1), 1, 96, 96, 1, DAY).unwrap();
    let mut l = Link::new();
    l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    assert_eq!(s.total_accounted(), 96);
    let s = s.reopen();
    let c = s.copies(&k(1)).unwrap();
    assert_eq!((c.available, c.reserved, c.spent), (48, 0, 48));
    assert_eq!(s.total_accounted(), 96);
    assert_eq!(s.reservation_rows(), 0);
    s.check_invariants();
}

#[test]
fn a_crash_at_each_step_leaves_counts_no_higher_than_before() {
    // Steps: 0 reserved, 1 wanted, 2 acknowledged, 3 uncertain. A restart after each, on both databases.
    for flavour in [Flavour::Carrier, Flavour::Outbox] {
        for step in 0..4 {
            let mut s = store(&format!("crash-{flavour:?}-{step}"), flavour);
            s.add(&k(1), 1, 20, 20, 1, DAY).unwrap();
            s.add(&k(2), 1, 20, 20, 2, DAY).unwrap();
            let mut l = Link::new();
            let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
            if step >= 1 {
                l.on_want(&mut s, &want(&o, 0b11), 1, false).unwrap();
            }
            if step == 2 {
                l.on_ack(&mut s, &encode_ack(&o.id, 0)).unwrap();
            }
            if step == 3 {
                l.tick(&mut s, 30_001, false).unwrap();
            }
            let spent_before = s.copies(&k(1)).unwrap().spent + s.copies(&k(2)).unwrap().spent;
            let s = s.reopen();
            assert!(s.total_accounted() <= 40, "{flavour:?} step {step}");
            let spent_after = s.copies(&k(1)).unwrap().spent + s.copies(&k(2)).unwrap().spent;
            assert!(
                spent_after >= spent_before,
                "a restart never turns spent copies back into available ones"
            );
            s.check_invariants();
        }
    }
}

#[test]
fn a_lost_want_and_a_second_link_delivering_between_want_and_data_never_raise_the_total() {
    let mut s = carrier("twolinks");
    s.add(&k(1), 1, 16, 16, 1, DAY).unwrap();
    let (mut a, mut b) = (Link::new(), Link::new());
    let oa = a.next_offer(&mut s, oid(1), 0).unwrap().unwrap(); // 8
    let ob = b.next_offer(&mut s, oid(2), 0).unwrap().unwrap(); // 4
    // a's WANT is lost: no WANT in 10 s, released. b is wanted and acknowledged.
    b.on_want(&mut s, &want(&ob, 1), 1, false).unwrap();
    b.on_ack(&mut s, &encode_ack(&ob.id, 0)).unwrap();
    a.tick(&mut s, 10_000, false).unwrap();
    let _ = oa;
    let c = s.copies(&k(1)).unwrap();
    assert_eq!((c.available, c.reserved, c.spent), (12, 0, 4));
    assert_eq!(s.total_accounted(), 16);
}

// ------------------------------------------------------------------------ eviction and expiry

#[test]
fn an_envelope_evicted_while_offered_is_answered_as_unavailable_and_nothing_is_sent() {
    let mut s = carrier("evict");
    s.add(&k(1), 1, 10, 10, 1, DAY).unwrap();
    s.add(&k(2), 1, 10, 10, 2, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    s.evict(&k(1)).unwrap();
    assert_eq!(
        s.reservation_rows(),
        1,
        "its reservation is released with it"
    );
    let send = l.on_want(&mut s, &want(&o, 0b11), 1, false).unwrap();
    assert_eq!(send, vec![1], "no data for the evicted entry");
    assert!(l.offer.as_ref().unwrap().entries[0].unavailable);
    s.check_invariants();
}

#[test]
fn expiry_ends_at_exactly_start_plus_period_and_takes_reservations_with_it() {
    let mut s = carrier("expiry");
    s.add(&k(1), 1, 10, 10, 1000, 1000 + DAY).unwrap();
    let mut l = Link::new();
    l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    assert_eq!(s.expire(1000 + DAY - 1).unwrap(), 0);
    assert_eq!(s.expire(1000 + DAY).unwrap(), 1);
    assert_eq!(s.reservation_rows(), 0);
    assert_eq!(s.counters(), (0, 0));
}

// ------------------------------------------------------------------------------------- paging

/// Drive one link through a whole store, answering "not wanted" so every offered key settles.
fn walk(
    s: &mut Store,
    l: &mut Link,
    seen: &mut Vec<Key>,
    mut between: impl FnMut(&mut Store, usize),
) {
    let mut n = 0u64;
    while let Some(o) = l.next_offer(s, oid(n), 0).unwrap() {
        seen.extend(o.entries.iter().map(|e| e.entry.key.clone()));
        l.on_want(s, &want(&o, 0), 0, false).unwrap();
        n += 1;
        between(s, n as usize);
    }
}

#[test]
fn a_link_sees_every_eligible_envelope_in_a_store_of_more_than_128_settled_ones_while_others_come_and_go()
 {
    let mut s = carrier("paging");
    let first: Vec<Key> = (0..300).map(k).collect();
    s.add_many(&first, 1, 8, 8, 1000, DAY).unwrap();
    let mut l = Link::new();
    let mut seen = Vec::new();
    let mut removed: Vec<Key> = Vec::new();
    walk(&mut s, &mut l, &mut seen, |s, n| {
        if n == 2 {
            // 128 are now settled. Add 20 later ones and expire 10 not yet reached.
            let more: Vec<Key> = (1000..1020).map(k).collect();
            s.add_many(&more, 1, 8, 8, 5000, DAY).unwrap();
            for i in 250..260 {
                s.evict(&k(i)).unwrap();
                removed.push(k(i));
            }
        }
    });
    let seen_set: HashSet<Key> = seen.iter().cloned().collect();
    assert_eq!(seen.len(), seen_set.len(), "no key offered twice");
    for i in (0..300).filter(|i| !(250..260).contains(i)) {
        assert!(seen_set.contains(&k(i)), "envelope {i} was never offered");
    }
    for i in 1000..1020 {
        assert!(
            seen_set.contains(&k(i)),
            "late envelope {i} was never offered"
        );
    }
    for r in &removed {
        assert!(!seen_set.contains(r), "an expired envelope was offered");
    }
    assert!(
        l.next_offer(&mut s, oid(9999), 0).unwrap().is_none(),
        "everything is settled"
    );
}

#[test]
fn the_page_order_is_acceptance_time_then_relay_key_and_a_boundary_does_not_move() {
    let mut s = carrier("pageorder");
    s.add(&k(3), 1, 2, 2, 100, DAY).unwrap();
    s.add(&k(1), 1, 2, 2, 100, DAY).unwrap();
    s.add(&k(2), 1, 2, 2, 50, DAY).unwrap();
    let p: Vec<Key> = s.page(&None, 10).into_iter().map(|c| c.1).collect();
    assert_eq!(p, vec![k(2), k(1), k(3)]);
    let first = s.page(&None, 1);
    s.add(&k(9), 1, 2, 2, 10, DAY).unwrap(); // earlier than the boundary: behind the cursor, does not shift it
    s.evict(&k(2)).unwrap();
    let next: Vec<Key> = s
        .page(&Some(first[0].clone()), 10)
        .into_iter()
        .map(|c| c.1)
        .collect();
    assert_eq!(next, vec![k(1), k(3)]);
}

#[test]
fn two_envelopes_sharing_the_first_16_bytes_are_settled_separately() {
    let mut s = carrier("prefix");
    let mut a = k(1);
    let mut b = k(1);
    a[47] = 1;
    b[47] = 2;
    s.add(&a, 1, 8, 8, 1, DAY).unwrap();
    s.add(&b, 1, 8, 8, 2, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    l.on_want(&mut s, &want(&o, 0b10), 0, false).unwrap(); // a unwanted, b wanted
    assert!(l.is_settled(&a) && !l.is_settled(&b));
    assert_eq!(a[..16], b[..16]);
}

#[test]
fn a_settled_list_keeps_20000_keys_forgets_the_oldest_and_offers_a_forgotten_one_once_more() {
    let mut s = carrier("cap20000");
    let total = SETTLED_CAP + 64;
    let keys: Vec<Key> = (0..total as u32).map(k).collect();
    s.add_many(&keys, 1, 1, 1, 1000, DAY).unwrap(); // one copy each: a last copy reserves nothing, so this is cheap
    let mut l = Link::new();
    let mut seen = Vec::new();
    walk(&mut s, &mut l, &mut seen, |_, _| {});
    assert_eq!(seen.len(), total);
    assert_eq!(l.settled_len(), SETTLED_CAP);
    assert!(
        !l.is_settled(&k(0)) && !l.is_settled(&k(63)),
        "the oldest 64 are forgotten"
    );
    assert!(l.is_settled(&k(64)) && l.is_settled(&k((total - 1) as u32)));
    // A new pass offers exactly the forgotten ones, once.
    let o = l.next_offer(&mut s, oid(1_000_000), 0).unwrap().unwrap();
    let again: Vec<Key> = o.entries.iter().map(|e| e.entry.key.clone()).collect();
    assert_eq!(again, (0..64).map(k).collect::<Vec<_>>());
    l.on_want(&mut s, &want(&o, 0), 0, false).unwrap(); // declined by the other phone: settled again
    // Settling them again pushes out the next oldest 64: with more keys than the cap, a pass keeps rotating
    // through the forgotten ones (one extra offer entry each), as the proposal accepts.
    assert_eq!(l.settled_len(), SETTLED_CAP);
    let o = l.next_offer(&mut s, oid(1_000_001), 0).unwrap().unwrap();
    let rotated: Vec<Key> = o.entries.iter().map(|e| e.entry.key.clone()).collect();
    assert_eq!(rotated, (64..128).map(k).collect::<Vec<_>>());
}

// ------------------------------------------------------------------------------- the outbox

#[test]
fn the_outbox_tables_keep_the_same_accounting_and_never_delete_the_envelope() {
    let mut s = store("outbox", Flavour::Outbox);
    s.add(&k(1), 1, 6, 6, 1, DAY).unwrap();
    let mut l = Link::new();
    let o = l.next_offer(&mut s, oid(1), 0).unwrap().unwrap();
    assert_eq!(o.entries[0].entry.given, 3);
    l.on_want(&mut s, &want(&o, 1), 1, false).unwrap();
    l.on_ack(&mut s, &encode_ack(&o.id, 0)).unwrap();
    let c = s.copies(&k(1)).unwrap();
    assert_eq!((c.available, c.reserved, c.spent), (3, 0, 3));
    let mut l2 = Link::new();
    let o2 = l2.next_offer(&mut s, oid(2), 2).unwrap().unwrap();
    l2.on_want(&mut s, &want(&o2, 1), 3, false).unwrap();
    l2.on_ack(&mut s, &encode_ack(&o2.id, 0)).unwrap();
    s.conn
        .execute("UPDATE outbox_state SET copies_available = 0", [])
        .unwrap();
    s.release(&oid(5), 0).unwrap();
    assert!(
        s.exists(&k(1)),
        "the sender's own envelope stays until expiry or receipt (open question)"
    );
    s.check_invariants();
}
