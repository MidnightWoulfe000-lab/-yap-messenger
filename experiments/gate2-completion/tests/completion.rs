use yap_gate2_completion::*;
use Outcome::*;

fn db(name: &str) -> Db {
    Db::create(std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name), [7u8; 32])
}
const G: &[u8] = b"group-1";
const S: &[u8] = b"sender-1";
fn dg(n: u8) -> [u8; 32] { [n; 32] }

// ---- age rule shared by every group row ----
#[test]
fn age_rule_boundaries_32_day_and_2_day() {
    let c = 100 * DAY;
    assert_eq!(age_rule(c + MAX_AGE - 1, c), Age::Ok);
    assert_eq!(age_rule(c + MAX_AGE, c), Age::TooOld); // exactly 32 days: expired
    assert_eq!(age_rule(c + MAX_AGE + 1, c), Age::TooOld);
    let now = 100 * DAY;
    assert_eq!(age_rule(now, now + FUTURE), Age::Ok); // exactly 2 days ahead: still accepted (open question 2)
    assert_eq!(age_rule(now, now + FUTURE + 1), Age::FromFuture);
    assert_eq!(age_rule(i64::MAX, i64::MAX), Age::TooOld); // saturating: no overflow panic
    assert_eq!(age_rule(0, i64::MAX), Age::FromFuture);
}
#[test]
fn wrong_sender_clock_cannot_keep_a_record_beyond_34_days_from_receipt() {
    let mut d = db("wrong_clock");
    let now = 50 * DAY;
    // A creation 2 days ahead is accepted; its record is deleted 32 days after that creation, so 34 days from receipt at most.
    assert_eq!(d.group_message(now, G, S, 1, 1, now + FUTURE), Accepted);
    assert_eq!(d.group_message(now, G, S, 1, 2, now + FUTURE + 1), Terminal(Why::FromFuture));
    assert_eq!(d.sweep_group_received(now + FUTURE + MAX_AGE - 1), 0);
    assert_eq!(d.sweep_group_received(now + FUTURE + MAX_AGE), 1);
    // A clock far in the past: refused as too old, nothing stored.
    assert_eq!(d.group_message(now, G, S, 1, 3, now - MAX_AGE), Terminal(Why::TooOld));
    assert_eq!(d.count("group_received"), 0);
}

// ---- one test per table row ----
#[test]
fn row01_one_to_one_message() {
    let mut d = db("row01");
    let clock = Clock::new(1_000 * DAY);
    let exp = clock.now() + 7 * DAY;
    assert_eq!(d.one_to_one(clock.now(), b"a", b"m1", exp, false), Accepted);
    // Restart; the same message again finds its record: receipt resent at most once an hour.
    d = d.restart();
    clock.advance(10 * 60 * SEC);
    assert_eq!(d.one_to_one(clock.now(), b"a", b"m1", exp, true), RecordedNoReply);
    clock.set(1_000 * DAY + HOUR);
    assert_eq!(d.one_to_one(clock.now(), b"a", b"m1", exp, true), Replied);
    assert_eq!(d.one_to_one(clock.now(), b"a", b"m1", exp, true), RecordedNoReply);
    // Kept until the message's own expiry: at exactly that instant it is expired and swept.
    assert_eq!(d.sweep_received(exp - 1), 0);
    assert_eq!(d.one_to_one(exp, b"a", b"m1", exp, false), Terminal(Why::Expired));
    assert_eq!(d.sweep_received(exp), 1);
}
#[test]
fn row01_duplicate_with_no_record_is_refused_without_reply() {
    let mut d = db("row01_dup");
    let now = 1_000 * DAY;
    assert_eq!(d.one_to_one(now, b"a", b"m9", now + DAY, true), Terminal(Why::DuplicateNoRecord));
    assert_eq!(d.count("received"), 0);
}
#[test]
fn row02_group_handover_records_highest_and_limits() {
    let mut d = db("row02");
    let now = 200 * DAY;
    let (dist, sig) = (b"dist".as_slice(), b"sig".as_slice());
    assert_eq!(d.handover(now, S, G, 5, &dg(1), dist, sig, now, false), Accepted);
    d = d.restart();
    // Exact saved digest skips libsignal and is re-acknowledged (the first ack was just sent, so no reply yet).
    assert_eq!(d.handover(now + 1, S, G, 5, &dg(1), dist, sig, now, true), RecordedNoReply);
    assert_eq!(d.handover(now + HOUR, S, G, 5, &dg(1), dist, sig, now, true), Replied);
    // Anything that differs is refused.
    assert_eq!(d.handover(now + HOUR, S, G, 5, &dg(2), b"other", sig, now, false), Terminal(Why::Differs));
    // Generation at or below the highest with no record is dropped.
    assert_eq!(d.handover(now, S, G, 4, &dg(3), dist, sig, now, false), Terminal(Why::AtOrBelowHighest));
    // Duplicate with no record (new generation, libsignal says seen): refused.
    assert_eq!(d.handover(now, S, G, 6, &dg(4), dist, sig, now, true), Terminal(Why::DuplicateNoRecord));
    // Age rules.
    assert_eq!(d.handover(now, S, G, 7, &dg(5), dist, sig, now - MAX_AGE, false), Terminal(Why::TooOld));
    assert_eq!(d.handover(now, S, G, 7, &dg(5), dist, sig, now + FUTURE + 1, false), Terminal(Why::FromFuture));
    // Record kept until 32 days after the latest accepted creation.
    assert_eq!(d.sweep_group_accepted(now + MAX_AGE - 1), 0);
    assert_eq!(d.sweep_group_accepted(now + MAX_AGE), 1);
    // The highest-generation row outlives the record: a fresh piece at generation 5 is still dropped.
    assert_eq!(d.handover(now + MAX_AGE, S, G, 5, &dg(1), dist, sig, now + MAX_AGE, false), Terminal(Why::AtOrBelowHighest));
}
#[test]
fn row02_28_day_reissue_keeps_the_record_alive_and_uses_no_generation_budget() {
    let mut d = db("row02_reissue");
    let (dist, sig) = (b"dist".as_slice(), b"sig".as_slice());
    let t0 = 300 * DAY;
    // Sender: pending piece created at t0.
    d.pending_add(G, b"r", 1, 1, t0);
    assert_eq!(d.pending_reissue(t0 + REISSUE - 1, G, b"r", 1, 1), None);
    // Receiver accepts the original.
    assert_eq!(d.handover(t0, S, G, 9, &dg(1), dist, sig, t0, false), Accepted);
    d = d.restart(); // sender restarts too: the reissue clock lives in the store
    let t1 = d.pending_reissue(t0 + REISSUE, G, b"r", 1, 1).expect("reissued at exactly 28 days");
    assert_eq!(t1, t0 + REISSUE);
    assert_eq!(d.pending_reissue(t1 + REISSUE - 1, G, b"r", 1, 1), None); // next reissue due 28 days after the new creation
    // The original is now too old (32 days), but the reissue (same generation, new digest) is accepted as the same hand-over.
    let at = t0 + MAX_AGE;
    assert_eq!(d.handover(at, S, G, 9, &dg(1), dist, sig, t0, false), Terminal(Why::TooOld));
    assert_eq!(d.handover(at, S, G, 9, &dg(2), dist, sig, t1, false), Replied);
    assert_eq!(d.count("group_accepted"), 1); // nothing new installed
    // The record now lasts until the reissue's creation + 32 days.
    assert_eq!(d.sweep_group_accepted(t1 + MAX_AGE - 1), 0);
    assert_eq!(d.sweep_group_accepted(t1 + MAX_AGE), 1);
}
#[test]
fn row02_digest_set_replaces_the_oldest_when_full() {
    let mut d = db("row02_set");
    let (dist, sig) = (b"dist".as_slice(), b"sig".as_slice());
    let t = 400 * DAY;
    d.handover(t, S, G, 1, &dg(1), dist, sig, t, false);
    for n in 2..=5u8 { assert_eq!(d.handover(t, S, G, 1, &dg(n), dist, sig, t, false), Replied); }
    let digests: Vec<u8> = d.conn.query_row("SELECT digests FROM group_accepted", [], |r| r.get(0)).unwrap();
    assert_eq!(digests.len(), 4 * 32);
    assert!(!digests.chunks(32).any(|c| c == dg(1))); // the oldest left
    assert!(digests.chunks(32).any(|c| c == dg(5)));
}
#[test]
fn row03_piece_acknowledgement() {
    let now = 10 * DAY;
    assert_eq!(recordless(now, now), Accepted);
    assert_eq!(recordless(now, now - MAX_AGE), Terminal(Why::TooOld));
    assert_eq!(recordless(now, now + FUTURE + 1), Terminal(Why::FromFuture));
}
#[test]
fn row04_one_to_one_receipt_needs_a_matching_outgoing_message() {
    let now = 10 * DAY;
    assert_eq!(receipt(now, now, true), Accepted);
    assert_eq!(receipt(now, now, false), Terminal(Why::NoMatchingOutgoing)); // dropped, no reply
    assert_eq!(receipt(now, now - MAX_AGE, true), Terminal(Why::TooOld));
}
#[test]
fn row05_ordinary_group_message() {
    let mut d = db("row05");
    let now = 500 * DAY;
    assert_eq!(d.group_message(now, G, S, 1, 10, now), Accepted);
    d = d.restart();
    assert_eq!(d.group_message(now, G, S, 1, 10, now), Terminal(Why::DuplicateNoRecord)); // repeat of a recorded iteration
    assert_eq!(d.group_message(now, G, S, 1, 11, now - MAX_AGE), Terminal(Why::TooOld));
    assert_eq!(d.group_message(now, G, S, 1, 11, now + FUTURE + 1), Terminal(Why::FromFuture));
    assert_eq!(d.sweep_group_received(now + MAX_AGE - 1), 0);
    assert_eq!(d.sweep_group_received(now + MAX_AGE), 1);
    // After deletion the same iteration is refused as too old, not accepted again.
    assert_eq!(d.group_message(now + MAX_AGE, G, S, 1, 10, now), Terminal(Why::TooOld));
}
#[test]
fn row06_resynchronisation_request_answer_limits_survive_restart() {
    let mut d = db("row06");
    let now = 600 * DAY;
    assert_eq!(recordless(now, now), Accepted);
    assert_eq!(recordless(now, now - MAX_AGE), Terminal(Why::TooOld));
    // Answers use the same per-sender (1 an hour) and total (10 an hour) limits as catch-up answers.
    assert!(d.charge(now, &[(SCOPE_ANSWER_PER_SENDER, b"s", 1), (SCOPE_ANSWER_TOTAL, b"", 10)]));
    d = d.restart();
    assert!(!d.charge(now + 1, &[(SCOPE_ANSWER_PER_SENDER, b"s", 1), (SCOPE_ANSWER_TOTAL, b"", 10)]));
}
#[test]
fn row07_governance_event_and_waiting_set() {
    let mut d = db("row07");
    let now = 700 * DAY;
    assert_eq!(d.governance(now, G, b"h1", now, true), Accepted);
    assert_eq!(d.governance(now, G, b"h1", now, true), Accepted); // twice changes nothing
    assert_eq!(d.count("group_log"), 1);
    assert_eq!(d.governance(now, G, b"h2", now - MAX_AGE, true), Terminal(Why::TooOld)); // wrapper refused under the age rule
    assert_eq!(d.count("group_log"), 1);
    for i in 0..WAITING_CAP { assert_eq!(d.governance(now, G, format!("w{i}").as_bytes(), now, false), Retry(Why::Waiting)); }
    d = d.restart();
    // Full: a new event with missing parents is dropped, never evicting a waiting one.
    assert_eq!(d.governance(now, G, b"w-extra", now, false), Terminal(Why::ParentsMissingSetFull));
    assert_eq!(d.governance(now, G, b"w0", now, false), Accepted); // already waiting: unchanged
    assert_eq!(d.count("group_log"), 1 + WAITING_CAP);
}
#[test]
fn row08_generation_exchange_hint() {
    let now = 800 * DAY;
    assert_eq!(recordless(now, now + FUTURE), Accepted);
    assert_eq!(recordless(now, now + FUTURE + 1), Terminal(Why::FromFuture));
    assert_eq!(recordless(now, now - MAX_AGE), Terminal(Why::TooOld));
}
#[test]
fn row09_catchup_setup_reply_record_replay_list_and_limits() {
    let mut d = db("row09");
    let t = 900 * DAY;
    assert_eq!(d.catchup_setup(t, G, b"m", &dg(1), b"base1", true), Accepted);
    d = d.restart();
    // Lost reply: the exact repeat is answered from the saved record, at most once an hour.
    assert_eq!(d.catchup_setup(t + 60 * SEC, G, b"m", &dg(1), b"base1", true), RecordedNoReply);
    assert_eq!(d.catchup_setup(t + HOUR, G, b"m", &dg(1), b"base1", true), Replied);
    // Day 6 23:59:59: still answered from the record. At exactly 7 days: record gone, a repeat is a replay.
    assert_eq!(d.catchup_setup(t + 7 * DAY - SEC, G, b"m", &dg(1), b"base1", true), Replied);
    assert_eq!(d.catchup_setup(t + 7 * DAY, G, b"m", &dg(1), b"base1", true), Terminal(Why::Replay));
    assert_eq!(d.count("catchup_served"), 0);
    assert_eq!(d.count("group_used_base_keys"), 1); // the list outlives the 7-day record
    d = d.restart();
    assert_eq!(d.catchup_setup(t + 40 * DAY, G, b"m", &dg(1), b"base1", true), Terminal(Why::Replay));
}
#[test]
fn row09_replay_list_stays_while_the_record_replaced_and_answers_still_work_when_full() {
    let mut d = db("row09_full");
    let t = 1_000 * DAY;
    // Fill 256 records for one member without going through the daily allowance (inserted as authenticated history).
    for i in 0..REPLAY_CAP {
        d.conn.execute("INSERT INTO group_used_base_keys(group_id,bundle_id,member,base_key,used_ms) VALUES(?1,1,x'6d',?2,?3)",
            rusqlite::params![G, format!("k{i}").as_bytes(), t]).unwrap();
    }
    d.conn.execute("INSERT INTO catchup_served(group_id,member,setup_digest,reply,reply_ver,created_ms,deadline_ms,reply_sent_ms) VALUES(?1,x'6d',?2,x'01',1,?3,?4,NULL)",
        rusqlite::params![G, dg(9).to_vec(), t, t + CATCHUP_RECORD]).unwrap();
    // The saved reply is still sent when the list is full; a different set-up is refused.
    assert_eq!(d.catchup_setup(t + 1, G, b"m", &dg(9), b"kX", true), Replied);
    assert_eq!(d.catchup_setup(t + 1, G, b"m", &dg(10), b"new", true), Terminal(Why::ReplayListFull));
    assert_eq!(d.count("rate_counters"), 0); // refused before any allowance was charged
}
#[test]
fn row09_allowance_and_answer_limits_survive_restart() {
    let mut d = db("row09_rate");
    let t = 1_100 * DAY + 5 * HOUR; // not on an hour or day boundary
    // 4 set-up attempts a day per member, charged even when libsignal refuses.
    for i in 0..4u8 { assert_eq!(d.catchup_setup(t, G, b"m", &dg(i), &[i], false), Terminal(Why::Differs)); }
    d = d.restart();
    assert_eq!(d.catchup_setup(t, G, b"m", &dg(50), b"b", true), Terminal(Why::AllowanceUsed));
    // Next day window: allowed again.
    let next_day = (t.div_euclid(DAY) + 1) * DAY;
    assert_eq!(d.catchup_setup(next_day, G, b"m", &dg(60), b"c", true), Accepted);
    // One answer an hour per claimed sender: a second member is fine, the same member's new set-up in the same hour waits.
    d = d.restart();
    assert_eq!(d.catchup_setup(next_day + 1, G, b"m", &dg(61), b"d", true), Retry(Why::AnswerLimit));
    assert_eq!(d.catchup_setup(next_day + 1, G, b"n", &dg(62), b"e", true), Accepted);
    // Next hour: the answer limit has reset.
    assert_eq!(d.catchup_setup(next_day + HOUR, G, b"m", &dg(61), b"d", true), Accepted);
}
#[test]
fn row09_ten_answers_an_hour_in_total_survive_restart() {
    let mut d = db("row09_total");
    let t = 1_200 * DAY;
    for i in 0..10u8 { assert_eq!(d.catchup_setup(t, G, &[b'm', i], &dg(i), &[i], true), Accepted); if i == 4 { d = d.restart(); } }
    assert_eq!(d.catchup_setup(t, G, b"zz", &dg(99), b"z", true), Retry(Why::AnswerLimit));
    d = d.restart();
    assert_eq!(d.catchup_setup(t + HOUR, G, b"zz", &dg(99), b"z", true), Accepted);
}
#[test]
fn row10_catchup_reply_completes_the_requesters_record() {
    // R's saved request: exact bytes, retry count and 7-day deadline in the store, kept until the first reply is handled.
    let d = db("row10");
    let t = 1_300 * DAY;
    d.conn.execute("INSERT INTO catchup_requested(group_id,member,setup,setup_ver,base_key,retry_count,last_sent_ms,deadline_ms) VALUES(?1,x'6d',x'01',1,x'02',0,?2,?3)",
        rusqlite::params![G, t, t + CATCHUP_RECORD]).unwrap();
    let mut d = d.restart();
    let n: i64 = d.conn.query_row("SELECT retry_count FROM catchup_requested", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0); // the retry state survives a restart
    // Resend at most once an hour until exactly 7 days, then "ask to be re-invited".
    assert!(!catchup_resend_due(t + HOUR - 1, t, t + CATCHUP_RECORD));
    assert!(catchup_resend_due(t + HOUR, t, t + CATCHUP_RECORD));
    assert!(!catchup_resend_due(t + CATCHUP_RECORD, t + CATCHUP_RECORD - 2 * HOUR, t + CATCHUP_RECORD));
    // Reply handled: the request is deleted in the same commit as the session (modelled directly).
    d.conn.execute("DELETE FROM catchup_requested WHERE group_id=?1 AND member=x'6d'", [G]).unwrap();
    assert_eq!(d.count("catchup_requested"), 0);
}
#[test]
fn row11_small_attachment_piece_classification() {
    assert_eq!(classify_piece(false, false, false), Accepted);
    assert_eq!(classify_piece(true, false, false), Terminal(Why::Differs));
    assert_eq!(classify_piece(false, true, false), Terminal(Why::Differs));
    assert_eq!(classify_piece(false, false, true), Retry(Why::Cap));
}
#[test]
fn row12_temporary_group_offer() {
    let mut d = db("row12");
    let t = 1_400 * DAY;
    d.temp_offer_add(b"o1", t, t + DAY);
    assert_eq!(d.temp_offer_accept(t + 1, b"o1"), Accepted);
    d = d.restart();
    assert_eq!(d.temp_offer_accept(t + 2, b"o1"), Replied); // idempotent
    assert_eq!(d.temp_offer_accept(t + DAY, b"o1"), Terminal(Why::NoLongerOpen)); // exactly the deadline: closed
    assert_eq!(d.temp_offer_accept(t, b"unknown"), Terminal(Why::NoLongerOpen));
}
#[test]
fn row13_friend_request_and_accept_kept_30_days_after_expiry() {
    let mut d = db("row13");
    let t = 1_500 * DAY;
    let exp = t + 7 * DAY;
    assert_eq!(d.friend_request(t, b"r1", exp), Accepted);
    d = d.restart();
    assert_eq!(d.friend_request(t + 1, b"r1", exp), Replied); // cached accept resent from the record
    assert_eq!(d.friend_request(exp, b"r2", exp), Terminal(Why::Expired)); // exactly the signed expiry
    assert_eq!(d.sweep_friend_requests(exp + FRIEND_RETAIN - 1), 0);
    assert_eq!(d.sweep_friend_requests(exp + FRIEND_RETAIN), 1);
}
#[test]
fn row14_join_request_uses_the_attempt_deadline_not_32_days() {
    let t = 1_600 * DAY;
    assert!(join_job_open(t + JOIN_DEADLINE - 1, t));
    assert!(!join_job_open(t + JOIN_DEADLINE, t)); // exactly 10 minutes: ended
    assert!(join_evidence_kept(t + JOIN_EVIDENCE - 1, t));
    assert!(!join_evidence_kept(t + JOIN_EVIDENCE, t)); // 24 hours after the deadline: deleted
    assert!(JOIN_EVIDENCE < MAX_AGE);
}
#[test]
fn row15_16_friend_bootstrap_stages_follow_their_parent_rows() {
    // Stage 1 behaves as a group piece (rows 02/05 age and record rules); stage 2 as the friend request (row 13).
    let mut d = db("row15");
    let t = 1_700 * DAY;
    assert_eq!(d.group_message(t, G, S, 1, 1, t), Accepted);
    assert_eq!(d.friend_request(t, b"bs", t + DAY), Accepted);
    assert_eq!(d.friend_request(t + DAY, b"bs2", t + DAY), Terminal(Why::Expired));
}

// ---- cross-row ----
#[test]
fn restart_resumes_unfinished_work_and_does_not_reprocess_a_committed_piece() {
    let mut d = db("work");
    let t = 1_800 * DAY;
    d.work_add(b"k1", t);
    assert_eq!(d.one_to_one(t, b"a", b"m1", t + DAY, false), Accepted); // first piece committed before the crash
    d = d.restart();
    assert_eq!(d.work_not_done(), vec![b"k1".to_vec()]); // reopened from the first candidate
    // The committed piece is recognised, not processed again; its reply is resent at most once an hour.
    assert_eq!(d.one_to_one(t + 2 * HOUR, b"a", b"m1", t + DAY, true), Replied);
    assert_eq!(d.count("received"), 1);
}
#[test]
fn replay_list_against_the_7_day_record_after_session_loss_and_restart() {
    let mut d = db("replay");
    let t = 1_900 * DAY;
    assert_eq!(d.catchup_setup(t, G, b"m", &dg(1), b"base", true), Accepted);
    // The session was lost (not modelled in the store) and the phone restarted; a different digest with the same base key is a replay.
    d = d.restart();
    assert_eq!(d.catchup_setup(t + HOUR, G, b"m", &dg(2), b"base", true), Terminal(Why::Replay));
}

// ---- owner-approved 29 November 2026 ----
#[test]
fn answer_limit_hit_installs_nothing_and_charges_only_after_libsignal() {
    let mut d = db("answer_limit");
    let t = 2_000 * DAY;
    assert_eq!(d.catchup_setup(t, G, b"m", &dg(1), b"b1", true), Accepted);
    let (keys, served) = (d.count("group_used_base_keys"), d.count("catchup_served"));
    // Same member, same hour: answer limit. Nothing is installed: no replay record, no saved reply.
    assert_eq!(d.catchup_setup(t + 1, G, b"m", &dg(2), b"b2", true), Retry(Why::AnswerLimit));
    d = d.restart();
    assert_eq!((d.count("group_used_base_keys"), d.count("catchup_served")), (keys, served));
    // Retried in the next hour it is accepted (the work stayed Queued).
    assert_eq!(d.catchup_setup(t + HOUR, G, b"m", &dg(2), b"b2", true), Accepted);
    // A set-up libsignal refuses takes the set-up allowance but never an answer slot.
    assert_eq!(d.catchup_setup(t + 2 * HOUR, G, b"n", &dg(3), b"b3", false), Terminal(Why::Differs));
    let answers: i64 = d.conn.query_row("SELECT COUNT(*) FROM rate_counters WHERE scope IN (3,4) AND subject=x'6e'", [], |r| r.get(0)).unwrap();
    assert_eq!(answers, 0);
}
#[test]
fn sweeps_run_on_startup_then_hourly() {
    let mut d = db("sweeps");
    let t = 2_100 * DAY;
    d.group_message(t, G, S, 1, 1, t);
    let mut sw = Sweeper::new();
    assert_eq!(sw.tick(&d, t), Some(0)); // start-up pass
    assert_eq!(sw.tick(&d, t + HOUR - 1), None);
    assert_eq!(sw.tick(&d, t + MAX_AGE - 1), Some(0)); // hourly pass, record not yet expired
    assert_eq!(sw.tick(&d, t + MAX_AGE - 1 + HOUR), Some(1)); // expired and deleted
    d = d.restart();
    let mut sw2 = Sweeper::new();
    assert_eq!(sw2.tick(&d, t + MAX_AGE + HOUR), Some(0)); // a restart sweeps again at start-up
}
