//! Engines wired together through a small in-memory network. These exercise the whole path
//! (offer, want, head, chunks, hash, structural gate, inspection, delivery, forwarding) without
//! claiming anything about real radios.

mod common;

use common::*;

#[test]
fn a_photo_crosses_one_link() {
    let mut net = Net::new(2, 100);
    net.start_all();
    net.connect(0, 1);
    net.post(0, photo_request(1, 40_000, 5, net.now().wall_ms));
    net.run(5_000);
    let (_, id) = net.nodes[0].posted[0];
    assert!(net.holds(1, &id), "receiver holds the photo");
    let held = net.nodes[1].eng.held(&id).unwrap();
    assert_eq!(held.media, net.nodes[0].eng.held(&id).unwrap().media);
    assert!(net.nodes[1].delivered.contains(&(id, false)));
    assert!(net.nodes[0].delivered.contains(&(id, true)));
    // Never offered back to the link it came from, so the poster is not asked again.
    assert_eq!(net.nodes[0].eng.reserved_slots(), 0);
    assert_eq!(net.nodes[1].eng.reserved_slots(), 0);
}

#[test]
fn a_maximum_clip_crosses_and_chunks_assemble() {
    let mut net = Net::new(2, 200);
    net.start_all();
    net.connect(0, 1);
    net.post(0, clip_request(1, 256_000, 5, net.now().wall_ms));
    net.run(20_000);
    let (_, id) = net.nodes[0].posted[0];
    assert!(net.holds(1, &id));
    assert_eq!(net.nodes[1].eng.held(&id).unwrap().media.len(), 256_000);
}

#[test]
fn a_flare_is_passed_on_along_a_chain_but_only_to_links_in_its_snapshot() {
    // 0 - 1 - 2, with 2 joining after 1 has the flare: 2 is never offered it.
    let mut net = Net::new(3, 300);
    net.start_all();
    net.connect(0, 1);
    net.post(0, photo_request(1, 20_000, 5, net.now().wall_ms));
    net.run(3_000);
    let (_, id) = net.nodes[0].posted[0];
    assert!(net.holds(1, &id));
    net.connect(1, 2);
    net.run(10_000);
    assert!(
        !net.holds(2, &id),
        "a link opened later is never offered the flare"
    );
}

#[test]
fn a_chain_of_links_open_at_the_time_carries_a_flare_two_hops() {
    let mut net = Net::new(3, 400);
    net.start_all();
    net.connect(0, 1);
    net.connect(1, 2);
    net.post(0, photo_request(1, 20_000, 5, net.now().wall_ms));
    net.run(10_000);
    let (_, id) = net.nodes[0].posted[0];
    assert!(net.holds(1, &id));
    assert!(
        net.holds(2, &id),
        "passed on at once to the phones it is linked to"
    );
    // And node 2 never offers it back to node 1: node 1 got no second copy.
    assert_eq!(
        net.nodes[1]
            .delivered
            .iter()
            .filter(|(f, _)| *f == id)
            .count(),
        1
    );
}

#[test]
fn a_flare_is_never_accepted_twice_across_a_triangle() {
    let mut net = Net::new(3, 500);
    net.start_all();
    net.connect(0, 1);
    net.connect(1, 2);
    net.connect(0, 2);
    net.post(0, photo_request(1, 20_000, 5, net.now().wall_ms));
    net.run(15_000);
    let (_, id) = net.nodes[0].posted[0];
    for (n, node) in net.nodes.iter().enumerate() {
        let count = node.delivered.iter().filter(|(f, _)| *f == id).count();
        assert_eq!(count, 1, "node {n}");
    }
}

#[test]
fn a_flare_is_deleted_twenty_minutes_after_receipt_and_not_offered_after() {
    let mut net = Net::new(2, 600);
    net.start_all();
    net.connect(0, 1);
    net.post(0, photo_request(1, 20_000, 5, net.now().wall_ms));
    net.run(3_000);
    let (_, id) = net.nodes[0].posted[0];
    assert!(net.holds(1, &id));
    net.run(19 * 60 * 1000);
    assert!(net.holds(1, &id), "still held at 19 minutes");
    net.run(2 * 60 * 1000);
    assert!(!net.holds(1, &id), "deleted at 20 minutes");
    assert!(net.nodes[1].deleted.contains(&id));
    assert_eq!(
        net.nodes[1].eng.pending_releases(),
        0,
        "Delete produced its Release"
    );
    // The dedupe entry outlives the media (25 minutes), so a replay is declined.
    assert!(net.nodes[1].eng.dedupe_state(&id).is_some());
}

#[test]
fn nothing_is_sent_while_flare_is_off() {
    let mut net = Net::new(2, 700);
    net.connect(0, 1); // nearby never started
    net.run(5_000);
    assert!(net.nodes[0].sent_types.is_empty());
    assert!(net.nodes[1].sent_types.is_empty());
}

#[test]
fn two_empty_feeds_exchange_nothing() {
    let mut net = Net::new(2, 800);
    net.start_all();
    net.connect(0, 1);
    net.run(30_000);
    assert!(net.nodes[0].sent_types.is_empty());
    assert!(net.nodes[1].sent_types.is_empty());
}

#[test]
fn a_dead_link_marks_no_flare_and_probes_once_a_minute() {
    let mut net = Net::new(2, 900);
    net.start_all();
    net.connect(0, 1);
    net.drop_all = true;
    net.post(0, photo_request(1, 20_000, 5, net.now().wall_ms));
    net.run(5_000);
    let first = net.nodes[0].sent_types.len();
    assert_eq!(first, 1, "one offer");
    net.run(10_000); // the 10-second answer wait passes
    net.run(60_000);
    let after_minute = net.nodes[0].sent_types.len();
    assert!(
        after_minute >= 2,
        "a probe goes again about 60 seconds after the timeout"
    );
    // ... but only about one a minute
    assert!(after_minute <= 3, "{after_minute}");
    // No flare data is ever sent without a FLARE_WANT.
    assert!(net.nodes[0].sent_types.iter().all(|t| *t == 32));
}
