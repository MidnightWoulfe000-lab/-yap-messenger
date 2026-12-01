//! Stage 5b: two phones exchange real OFFER / WANT / ENVELOPE / ACK frames through `Mesh`, with
//! real envelopes, on the real carrier and outbox tables. Fake clock; no radios.
use std::path::PathBuf;
use yap_core::envelope::{Envelope, Header};
use yap_endpoint::carrying::Limits;
use yap_endpoint::mesh::*;
use yap_endpoint::offers::Err;
use yap_sqlcipher::{CARRIER_SQL, ENDPOINT_SQL, open, rusqlite::params};

const KEY: [u8; 32] = [4u8; 32];
const NOW: u64 = 1_800_000_000_000;

struct P {
    dir: PathBuf,
    m: Mesh,
}
fn phone(name: &str) -> P {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("mesh-work")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let m = Mesh::open(
        &dir.join("carrier.db"),
        &KEY,
        &dir.join("endpoint.db"),
        &KEY,
        Limits::REAL,
    )
    .unwrap();
    P { dir, m }
}
fn reopen(p: P) -> P {
    let dir = p.dir.clone();
    drop(p.m);
    let m = Mesh::open(
        &dir.join("carrier.db"),
        &KEY,
        &dir.join("endpoint.db"),
        &KEY,
        Limits::REAL,
    )
    .unwrap();
    P { dir, m }
}
fn envelope(n: u8, class: u8, copies: u8, hops: u8) -> Envelope {
    let h = Header {
        class,
        copies,
        id: [n; 16],
        destination: [0x50 + n; 16],
        sender_hint: [3; 16],
        created_ms: NOW - 1_000,
        expires_ms: NOW + 3_600_000,
        hops,
    };
    Envelope::new(h, vec![n; 200]).unwrap()
}
/// What the vault does when the engine queues a message.
fn put_own(p: &P, e: &Envelope) {
    let h = e.header();
    let conn = p.m.conn_for_tests();
    conn.execute(
        "INSERT INTO outbox VALUES (?1,NULL,NULL,?2,?3,?4,?5,?6)",
        params![
            e.relay_key().as_slice(),
            h.class,
            h.copies,
            NOW as i64,
            h.expires_ms as i64,
            e.encode()
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO outbox_state VALUES (?1,?2,0,0,?3)",
        params![e.relay_key().as_slice(), h.copies, NOW as i64],
    )
    .unwrap();
}
fn q(p: &P, file: &str, schema: &str, sql: &str) -> i64 {
    let c = open(&p.dir.join(file), &KEY, schema).unwrap();
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}
fn out(p: &P, sql: &str) -> i64 {
    q(p, "endpoint.db", ENDPOINT_SQL, sql)
}

/// One full round from `a` to `b`: OFFER, WANT, data frames, ACKs. `mine` says whether `b` is the
/// recipient. Returns what `b` was asked to deliver.
fn round(a: &mut P, b: &mut P, now: u64, mine: bool) -> Vec<Vec<u8>> {
    let Some(offer) = a.m.next_offer(1, now).unwrap() else {
        return vec![];
    };
    let want = b.m.on_offer(1, &offer, now).unwrap();
    let frames = a.m.on_want(1, &want, now).unwrap();
    let mut delivered = Vec::new();
    for (t, payload) in frames {
        let got = b.m.on_envelope(1, t, &payload, mine, now).unwrap();
        if let Some(d) = got.deliver {
            delivered.push(d);
        }
        a.m.on_ack(1, &got.ack.unwrap()).unwrap();
    }
    delivered
}

fn pair(name: &str) -> (P, P) {
    let (mut a, mut b) = (phone(&format!("{name}-a")), phone(&format!("{name}-b")));
    a.m.link_open(1);
    b.m.link_open(1);
    (a, b)
}

#[test]
fn a_split_gives_half_the_copies_and_the_stranger_carries_them() {
    let (mut a, mut b) = pair("split");
    let e = envelope(1, 1, 96, 8);
    put_own(&a, &e);
    a.m.set_own_stamp(&e.relay_key(), [9; 8]);
    assert!(round(&mut a, &mut b, NOW, false).is_empty());
    assert_eq!(b.m.carrier_rows(), 1);
    assert_eq!(
        q(
            &b,
            "carrier.db",
            CARRIER_SQL,
            "SELECT copies_available FROM carrier_state"
        ),
        48
    );
    assert_eq!(
        q(
            &b,
            "carrier.db",
            CARRIER_SQL,
            "SELECT COUNT(*) FROM carrier_stamps"
        ),
        1
    );
    // The sender's 48 are spent after the ACK; 48 stay available; nothing is reserved.
    assert_eq!(out(&a, "SELECT copies_available FROM outbox_state"), 48);
    assert_eq!(out(&a, "SELECT copies_spent FROM outbox_state"), 48);
    assert_eq!(out(&a, "SELECT COUNT(*) FROM outbox_reservations"), 0);
}

#[test]
fn a_last_copy_is_dropped_by_a_stranger_acked_and_not_sent_again() {
    let (mut a, mut b) = pair("last");
    let e = envelope(2, 1, 1, 8);
    put_own(&a, &e);
    a.m.set_own_stamp(&e.relay_key(), [9; 8]);
    assert!(round(&mut a, &mut b, NOW, false).is_empty());
    assert_eq!(
        b.m.carrier_rows(),
        0,
        "a stranger drops a one-to-one last copy"
    );
    assert_eq!(
        out(&a, "SELECT copies_available FROM outbox_state"),
        1,
        "the holder keeps its own copy"
    );
    // The ACK settled it on this link: nothing more is offered here.
    assert!(a.m.next_offer(1, NOW + 1).unwrap().is_none());
    // On a new link the offer is made again, and the phone that already saw it declines.
    a.m.link_close(1, NOW + 2).unwrap();
    a.m.link_open(1);
    let offer = a.m.next_offer(1, NOW + 3).unwrap().unwrap();
    let want = b.m.on_offer(1, &offer, NOW + 3).unwrap();
    assert_eq!(
        &want[9..],
        &[0u8; 8],
        "declined: it has been sent a last copy in the last 24 hours"
    );
}

#[test]
fn the_recipient_is_asked_to_deliver_and_stores_nothing_for_a_last_copy() {
    let (mut a, mut b) = pair("mine");
    let e = envelope(3, 1, 1, 8);
    put_own(&a, &e);
    a.m.set_own_stamp(&e.relay_key(), [9; 8]);
    let delivered = round(&mut a, &mut b, NOW, true);
    assert_eq!(delivered, vec![e.encode()]);
    assert_eq!(b.m.carrier_rows(), 0);
}

#[test]
fn a_carried_envelope_goes_on_with_one_hop_less_and_its_stamp() {
    let (mut a, mut b) = pair("hops");
    let mut c = phone("hops-c");
    c.m.link_open(1);
    let e = envelope(4, 1, 96, 8);
    put_own(&a, &e);
    a.m.set_own_stamp(&e.relay_key(), [7; 8]);
    round(&mut a, &mut b, NOW, false);
    // b carries it on to c over its own link.
    let offer = b.m.next_offer(1, NOW + 1).unwrap().unwrap();
    let want = c.m.on_offer(1, &offer, NOW + 1).unwrap();
    let frames = b.m.on_want(1, &want, NOW + 1).unwrap();
    assert_eq!(frames.len(), 1);
    let payload = &frames[0].1;
    assert_eq!(
        &payload[10..18],
        &[7u8; 8],
        "the stamp is carried unchanged"
    );
    let sent = Envelope::decode(&payload[18..]).unwrap();
    assert_eq!(sent.header().hops, 7);
    assert_eq!(
        sent.relay_key(),
        e.relay_key(),
        "the hop byte is outside the relay key"
    );
}

#[test]
fn a_frame_that_disagrees_with_the_offer_is_refused_without_an_ack() {
    let (mut a, mut b) = pair("refuse");
    let e = envelope(5, 1, 96, 8);
    put_own(&a, &e);
    a.m.set_own_stamp(&e.relay_key(), [9; 8]);
    let offer = a.m.next_offer(1, NOW).unwrap().unwrap();
    let want = b.m.on_offer(1, &offer, NOW).unwrap();
    let frames = a.m.on_want(1, &want, NOW).unwrap();
    let (t, payload) = &frames[0];
    assert_eq!(*t, ENVELOPE);
    // Wrong frame type for the class.
    assert!(matches!(
        b.m.on_envelope(1, GROUP_ENVELOPE, payload, false, NOW),
        Err(Err::Refused(_))
    ));
    // A different given number.
    let mut bad = payload.clone();
    bad[9] += 1;
    assert!(matches!(
        b.m.on_envelope(1, *t, &bad, false, NOW),
        Err(Err::Refused(_))
    ));
    // A different envelope under the offered key.
    let mut other = payload[..18].to_vec();
    other.extend_from_slice(&envelope(6, 1, 96, 8).encode());
    assert!(matches!(
        b.m.on_envelope(1, *t, &other, false, NOW),
        Err(Err::Refused(_))
    ));
    assert_eq!(b.m.carrier_rows(), 0);
    // A frame for an offer that was never made is ignored.
    let mut unknown = payload.clone();
    unknown[0] ^= 0xff;
    assert!(matches!(
        b.m.on_envelope(1, *t, &unknown, false, NOW),
        Err(Err::Ignored)
    ));
}

#[test]
fn a_want_with_bits_past_the_entry_count_or_the_wrong_length_is_refused() {
    let (mut a, mut b) = pair("want");
    let e = envelope(7, 1, 96, 8);
    put_own(&a, &e);
    let offer = a.m.next_offer(1, NOW).unwrap().unwrap();
    let mut want = b.m.on_offer(1, &offer, NOW).unwrap();
    assert!(matches!(
        a.m.on_want(1, &want[..16], NOW),
        Err(Err::Refused(_))
    ));
    want[16] |= 0x02; // entry 1 does not exist
    assert!(matches!(a.m.on_want(1, &want, NOW), Err(Err::Refused(_))));
}

#[test]
fn a_crash_after_sending_counts_the_reservation_as_spent() {
    let (mut a, mut b) = pair("crash");
    let e = envelope(8, 1, 96, 8);
    put_own(&a, &e);
    a.m.set_own_stamp(&e.relay_key(), [9; 8]);
    let offer = a.m.next_offer(1, NOW).unwrap().unwrap();
    assert_eq!(out(&a, "SELECT COUNT(*) FROM outbox_reservations"), 1);
    let want = b.m.on_offer(1, &offer, NOW).unwrap();
    let _frames = a.m.on_want(1, &want, NOW).unwrap(); // data "sent", no ACK
    // The phone restarts before any ACK: the reservation counts as spent, never released.
    let a = reopen(a);
    assert_eq!(out(&a, "SELECT COUNT(*) FROM outbox_reservations"), 0);
    assert_eq!(out(&a, "SELECT copies_spent FROM outbox_state"), 48);
    assert_eq!(out(&a, "SELECT copies_available FROM outbox_state"), 48);
}

#[test]
fn an_offer_nobody_answers_is_released_after_ten_seconds_and_backs_off() {
    let (mut a, _b) = pair("silence");
    let e = envelope(9, 1, 96, 8);
    put_own(&a, &e);
    a.m.next_offer(1, NOW).unwrap().unwrap();
    a.m.tick(1, NOW + 9_999).unwrap();
    assert_eq!(out(&a, "SELECT COUNT(*) FROM outbox_reservations"), 1);
    a.m.tick(1, NOW + 10_000).unwrap();
    assert_eq!(out(&a, "SELECT COUNT(*) FROM outbox_reservations"), 0);
    assert_eq!(out(&a, "SELECT copies_available FROM outbox_state"), 96);
    assert!(
        a.m.next_offer(1, NOW + 10_001).unwrap().is_none(),
        "backing off for 30 s"
    );
    assert!(a.m.next_offer(1, NOW + 40_000).unwrap().is_some());
}

#[test]
fn a_group_envelope_uses_frame_9_and_an_expired_one_is_removed() {
    let (mut a, mut b) = pair("group");
    let e = envelope(10, 2, 255, 8);
    put_own(&a, &e);
    a.m.set_own_stamp(&e.relay_key(), [9; 8]);
    let offer = a.m.next_offer(1, NOW).unwrap().unwrap();
    let want = b.m.on_offer(1, &offer, NOW).unwrap();
    let frames = a.m.on_want(1, &want, NOW).unwrap();
    assert_eq!(frames[0].0, GROUP_ENVELOPE);
    a.m.tick(1, e.header().expires_ms).unwrap();
    assert_eq!(a.m.outbox_rows(), 0, "expired at exactly its expiry time");
}

#[test]
fn a_group_envelope_is_delivered_whole_only_to_its_recipient() {
    // The host says whether an envelope is its own; the carrier delivers the exact envelope bytes
    // when it is, and carries it without delivering when it is not.
    let (mut a, mut b) = pair("group-ours");
    let e = envelope(20, 2, 255, 8);
    put_own(&a, &e);
    a.m.set_own_stamp(&e.relay_key(), [9; 8]);
    assert!(
        round(&mut a, &mut b, NOW, false).is_empty(),
        "not ours: nothing is delivered"
    );

    let (mut a, mut b) = pair("group-ours-yes");
    put_own(&a, &e);
    a.m.set_own_stamp(&e.relay_key(), [9; 8]);
    let delivered = round(&mut a, &mut b, NOW, true);
    assert_eq!(delivered.len(), 1);
    assert_eq!(
        delivered[0],
        e.encode(),
        "the exact envelope bytes, no frame header"
    );
}
