use yap_gate2_group_keys::*;

const S: &[u8] = b"sender-A";
const G: &[u8] = b"group-1";
const T0: i64 = 1_000 * HOUR;

fn db(name: &str) -> Db {
    let dir = std::env::temp_dir().join(format!("yap-gate2-group-keys-{name}"));
    Db::create(dir, [7u8; 32])
}
fn piece(digest: u8, generation: i64, dist: u8, signing: u8) -> Piece {
    Piece { sender: S.to_vec(), group: G.to_vec(), digest: [digest; 32], generation, dist: vec![dist; 16], signing: vec![signing; 33], creation: T0, libsignal_dup: false }
}
fn dup(mut p: Piece) -> Piece { p.libsignal_dup = true; p }

#[test]
fn exact_digest_only_takes_the_fast_path() {
    let mut d = db("exact");
    assert_eq!(d.receive(T0, &piece(1, 1, 1, 1)), Outcome::Installed);
    let steps = d.session_steps(S);
    // Exact digest: no libsignal step even if libsignal would refuse it, no cap use.
    assert_eq!(d.receive(T0 + 2 * HOUR, &dup(piece(1, 1, 1, 1))), Outcome::ExactResent);
    assert_eq!(d.session_steps(S), steps);
    assert_eq!(d.cap_used(S, T0 + 2 * HOUR), 0);
    // Resend limited to once an hour; allowed again at exactly +1 hour.
    assert_eq!(d.receive(T0 + 2 * HOUR + HOUR - 1, &piece(1, 1, 1, 1)), Outcome::ExactNoResend);
    assert_eq!(d.receive(T0 + 3 * HOUR, &piece(1, 1, 1, 1)), Outcome::ExactResent);
    // A different digest that merely CLAIMS the known generation goes through libsignal:
    // as a libsignal duplicate with no matching digest it is dropped, never trusted.
    assert_eq!(d.receive(T0 + 4 * HOUR, &dup(piece(9, 1, 1, 1))), Outcome::DroppedDuplicate);
    assert_eq!(d.digest_count(G, S, 1), Some(1));
    // The same digest for another sender never takes the fast path.
    let mut other = piece(1, 1, 1, 1);
    other.sender = b"sender-B".to_vec();
    assert_eq!(d.receive(T0 + 4 * HOUR, &other), Outcome::Installed);
}

#[test]
fn full_set_replacement_newest_replaces_oldest() {
    let mut d = db("fullset");
    assert_eq!(d.receive(T0, &piece(1, 1, 1, 1)), Outcome::Installed);
    for (i, dg) in [2u8, 3, 4].into_iter().enumerate() {
        assert_eq!(d.receive(T0 + (i as i64 + 1) * HOUR, &piece(dg, 1, 1, 1)), Outcome::ReAcked);
    }
    assert_eq!(d.digest_count(G, S, 1), Some(4));
    assert_eq!(d.digests(G, S, 1), vec![[1; 32], [2; 32], [3; 32], [4; 32]]);
    // Fifth distinct digest (a day-28-style reissue): replaces the oldest, re-acked, not reinstalled.
    assert_eq!(d.receive(T0 + 5 * HOUR, &piece(5, 1, 1, 1)), Outcome::ReAcked);
    assert_eq!(d.digests(G, S, 1), vec![[2; 32], [3; 32], [4; 32], [5; 32]]);
    assert_eq!(d.installed(G, S).len(), 1);
    // The replaced oldest digest no longer takes the fast path.
    assert_eq!(d.receive(T0 + 6 * HOUR, &dup(piece(1, 1, 1, 1))), Outcome::DroppedDuplicate);
    assert_eq!(d.receive(T0 + 6 * HOUR, &piece(5, 1, 1, 1)), Outcome::ExactResent);
}

#[test]
fn different_key_for_one_generation_is_refused_without_ack() {
    let mut d = db("differs");
    assert_eq!(d.receive(T0, &piece(1, 1, 1, 1)), Outcome::Installed);
    let before = d.installed(G, S);
    for (dist, signing) in [(2u8, 1u8), (1, 2), (2, 2)] {
        assert_eq!(d.receive(T0 + HOUR, &piece(50 + dist + signing, 1, dist, signing)), Outcome::RefusedDiffers);
    }
    assert_eq!(d.installed(G, S), before, "installed key kept");
    assert_eq!(d.digest_count(G, S, 1), Some(1), "record kept, digest not added");
    assert_eq!(d.highest(G, S), Some(1));
}

#[test]
fn lower_generation_with_no_record_is_dropped_and_lost() {
    let mut d = db("lower");
    assert_eq!(d.receive(T0, &piece(1, 3, 3, 3)), Outcome::Installed);
    let steps = d.session_steps(S);
    assert_eq!(d.receive(T0 + 1, &piece(2, 2, 2, 2)), Outcome::DroppedLost);
    assert_eq!(d.receive(T0 + 2, &piece(3, 3, 9, 9)), Outcome::RefusedDiffers); // equal generation WITH a record
    assert_eq!(d.session_steps(S), steps + 2, "libsignal steps stay committed");
    assert_eq!(d.records(G, S), 1);
    assert_eq!(d.installed(G, S).len(), 1);
    // Still dropped after its record is gone: the highest survives record deletion.
    d.conn.execute("DELETE FROM group_accepted", []).unwrap();
    let mut d = d.restart();
    assert_eq!(d.receive(T0 + HOUR, &piece(4, 3, 3, 3)), Outcome::DroppedLost, "at highest, no record: lost");
    assert_eq!(d.receive(T0 + HOUR, &piece(5, 4, 4, 4)), Outcome::Installed);
}

#[test]
fn rejoin_starts_again_from_none() {
    let mut d = db("rejoin");
    assert_eq!(d.receive(T0, &piece(1, 5, 5, 5)), Outcome::Installed);
    assert_eq!(d.receive(T0 + HOUR, &piece(2, 1, 1, 1)), Outcome::DroppedLost);
    d.rejoin(G, S);
    assert_eq!(d.highest(G, S), None);
    assert_eq!(d.records(G, S), 0);
    assert!(d.installed(G, S).is_empty());
    // Fresh sender keys after rejoining: generation 1 is accepted again.
    assert_eq!(d.receive(T0 + 2 * HOUR, &piece(3, 1, 8, 8)), Outcome::Installed);
    assert_eq!(d.installed(G, S).len(), 1);
    // Another group is not touched.
    let mut other = piece(4, 1, 1, 1);
    other.group = b"group-2".to_vec();
    assert_eq!(d.receive(T0 + 2 * HOUR, &other), Outcome::Installed);
    d.rejoin(G, S);
    assert_eq!(d.highest(b"group-2", S), Some(1));
}

#[test]
fn reissue_after_keys_erased_matching_data_is_reacked_not_reinstalled() {
    let mut d = db("reissue-match");
    assert_eq!(d.receive(T0, &piece(1, 1, 1, 1)), Outcome::Installed);
    assert_eq!(d.receive(T0 + HOUR, &piece(2, 2, 2, 2)), Outcome::Installed);
    d.erase_keys(G, S, 1); // generation 1 retired and erased
    assert_eq!(d.installed(G, S).iter().map(|k| k.0).collect::<Vec<_>>(), vec![2]);
    // Day-28 reissue of generation 1: new libsignal message, same distribution ID and signing key.
    let day28 = T0 + 28 * 24 * HOUR;
    assert_eq!(d.receive(day28, &piece(7, 1, 1, 1)), Outcome::ReAcked);
    assert_eq!(d.installed(G, S).iter().map(|k| k.0).collect::<Vec<_>>(), vec![2], "nothing installed again");
    assert_eq!(d.digests(G, S, 1), vec![[1; 32], [7; 32]]);
    assert_eq!(d.highest(G, S), Some(2));
}

#[test]
fn reissue_after_keys_erased_differing_data_is_refused() {
    let mut d = db("reissue-differ");
    assert_eq!(d.receive(T0, &piece(1, 1, 1, 1)), Outcome::Installed);
    assert_eq!(d.receive(T0 + HOUR, &piece(2, 2, 2, 2)), Outcome::Installed);
    d.erase_keys(G, S, 1);
    let day28 = T0 + 28 * 24 * HOUR;
    assert_eq!(d.receive(day28, &piece(7, 1, 1, 9)), Outcome::RefusedDiffers);
    assert_eq!(d.receive(day28, &piece(8, 1, 9, 1)), Outcome::RefusedDiffers);
    assert_eq!(d.digests(G, S, 1), vec![[1; 32]], "record kept unchanged");
    assert_eq!(d.installed(G, S).iter().map(|k| k.0).collect::<Vec<_>>(), vec![2]);
}

#[test]
fn excess_pieces_over_four_an_hour_are_dropped_and_the_count_survives_restart() {
    let mut d = db("cap");
    for g in 1..=3 {
        assert_eq!(d.receive(T0 + g, &piece(g as u8, g, g as u8, g as u8)), Outcome::Installed);
    }
    let mut d = d.restart(); // count must be durable
    assert_eq!(d.cap_used(S, T0 + 3), 3);
    assert_eq!(d.receive(T0 + 4, &piece(4, 4, 4, 4)), Outcome::Installed);
    let steps = d.session_steps(S);
    // Fifth: dropped whatever its generation (even a much higher one), no record, no key.
    assert_eq!(d.receive(T0 + 5, &piece(5, 99, 5, 5)), Outcome::DroppedOverCap);
    assert_eq!(d.session_steps(S), steps + 1, "session step committed with the drop");
    assert_eq!(d.records(G, S), 4);
    assert_eq!(d.highest(G, S), Some(4));
    assert_eq!(d.installed(G, S).iter().map(|k| k.0).max(), Some(4));
    // Restart, then still capped within the same hour.
    let mut d = d.restart();
    assert_eq!(d.receive(T0 + 6, &piece(6, 5, 6, 6)), Outcome::DroppedOverCap);
    // An exact resend of the dropped piece is a libsignal duplicate: refused, so it does not return.
    assert_eq!(d.receive(T0 + 7, &dup(piece(5, 99, 5, 5))), Outcome::DroppedDuplicate);
    // Exact saved digests never use the allowance, even when capped.
    assert_eq!(d.receive(T0 + HOUR - 1, &piece(4, 4, 4, 4)), Outcome::ExactNoResend); // acked at T0+4, so hourly resend not yet due
    assert_eq!(d.cap_used(S, T0 + 10), 4, "no allowance used");
    // Another sender has its own allowance.
    let mut b = piece(40, 1, 1, 1);
    b.sender = b"sender-B".to_vec();
    assert_eq!(d.receive(T0 + 8, &b), Outcome::Installed);
    // The next hour (a period ends at exactly start + 1 hour) gives a fresh allowance.
    let next = T0 + HOUR;
    assert_eq!(d.receive(next - 1, &piece(7, 6, 7, 7)), Outcome::DroppedOverCap);
    assert_eq!(d.receive(next, &piece(8, 6, 8, 8)), Outcome::Installed);
}

#[test]
fn two_pieces_in_reverse_generation_order_keep_only_the_higher() {
    let mut d = db("reverse");
    assert_eq!(d.receive(T0, &piece(2, 2, 2, 2)), Outcome::Installed);
    assert_eq!(d.receive(T0 + 1, &piece(1, 1, 1, 1)), Outcome::DroppedLost);
    assert_eq!(d.installed(G, S).iter().map(|k| k.0).collect::<Vec<_>>(), vec![2]);
    assert_eq!(d.records(G, S), 1, "no record for the lower piece");
    assert_eq!(d.highest(G, S), Some(2));
    // Both within the cap: both libsignal steps were committed and counted.
    assert_eq!(d.session_steps(S), 2);
    assert_eq!(d.cap_used(S, T0), 2);
    // Survives a restart; the lower piece cannot be re-sent into acceptance.
    let mut d = d.restart();
    assert_eq!(d.receive(T0 + 2, &dup(piece(1, 1, 1, 1))), Outcome::DroppedDuplicate);
    assert_eq!(d.receive(T0 + 3, &piece(3, 1, 1, 1)), Outcome::DroppedLost);
    // In-order delivery for comparison: both installed, lower one superseded.
    let mut e = db("in-order");
    assert_eq!(e.receive(T0, &piece(1, 1, 1, 1)), Outcome::Installed);
    assert_eq!(e.receive(T0 + 1, &piece(2, 2, 2, 2)), Outcome::Installed);
    assert_eq!(e.installed(G, S).len(), 2);
}
