//! One named test per rule. Fake clock (plain millisecond numbers) and real restarts: the
//! connection is dropped and the database file reopened. Test harness only; not an audit.

use std::path::PathBuf;

use yap_endpoint::carrying::*;
use yap_sqlcipher::rusqlite;
use yap_sqlcipher::{CARRIER_SQL, ENDPOINT_SQL, open};

const KEY: [u8; 32] = [0x42; 32];
const PLENTY: u64 = 10_000_000_000;
const T0: i64 = 100 * HOUR_MS; // an arbitrary starting hour boundary

fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("work")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn id(n: u32) -> Id {
    let mut k = [0x02u8; 33];
    k[1..5].copy_from_slice(&n.to_be_bytes());
    k
}
fn ids(r: std::ops::RangeInclusive<u32>) -> Vec<Id> {
    r.map(id).collect()
}
fn rk(n: u32) -> Vec<u8> {
    let mut k = vec![0x11u8; 48];
    k[..4].copy_from_slice(&n.to_be_bytes());
    k
}

// ----- the work gate -------------------------------------------------------------------------

struct GateFile(PathBuf);
impl GateFile {
    fn new(name: &str) -> (GateFile, Gate) {
        let p = dir(name).join("endpoint.db");
        let c = open(&p, &KEY, ENDPOINT_SQL).unwrap();
        (GateFile(p), Gate::new(c).unwrap())
    }
    /// A restart: everything in memory is dropped and rebuilt from the file.
    fn restart(&self, g: Gate) -> Gate {
        drop(g);
        Gate::new(open(&self.0, &KEY, "").unwrap()).unwrap()
    }
}

#[test]
fn share_is_sixty_or_floor_of_twelve_thousand_over_eligible() {
    for (n, share) in [(1u32, 60i64), (200, 60), (201, 59), (300, 40), (12_000, 1)] {
        let (_f, mut g) = GateFile::new(&format!("share-{n}"));
        g.enter(T0, &ids(1..=n)).unwrap();
        g.rollover_all().unwrap();
        assert_eq!(g.state().unwrap().share, share, "n={n}");
        assert_eq!(g.share_of(&id(1)).unwrap().unwrap().0, share);
    }
}

#[test]
fn reserved_outer_tries_are_two_per_unit_of_share() {
    let (_f, mut g) = GateFile::new("reserved-two");
    g.enter(T0, &ids(1..=50)).unwrap();
    g.rollover_all().unwrap();
    assert_eq!(g.share_of(&id(1)).unwrap().unwrap().2, 120);
    let (_f, mut g) = GateFile::new("reserved-two-small");
    g.enter(T0, &ids(1..=12_000)).unwrap();
    g.rollover_all().unwrap();
    assert_eq!(g.share_of(&id(1)).unwrap().unwrap().2, 2);
}

#[test]
fn reserved_tries_never_exceed_24000_an_hour_plus_6000_shared() {
    for n in [1u32, 100, 12_000, 12_001, 30_000] {
        let (_f, mut g) = GateFile::new(&format!("reserved-cap-{n}"));
        g.enter(T0, &ids(1..=n)).unwrap();
        g.rollover_all().unwrap();
        assert!(g.total_reserved().unwrap() <= 24_000, "n={n}");
        let sh: i64 = g
            .conn
            .query_row("SELECT COALESCE(SUM(share),0) FROM epoch_shares", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(sh <= 12_000, "shares together never exceed 12,000 (n={n})");
    }
}

#[test]
fn empty_epoch_allocates_nothing_and_keeps_the_cursor() {
    let (_f, mut g) = GateFile::new("empty-epoch");
    g.enter(T0, &ids(1..=12_001)).unwrap();
    g.rollover_all().unwrap();
    let cursor = g.state().unwrap().cursor;
    assert!(cursor.is_some());
    assert_eq!(g.enter(T0 + HOUR_MS, &[]).unwrap(), Entered::Allocated);
    let st = g.state().unwrap();
    assert_eq!((st.eligible_count, st.share), (0, 0));
    assert_eq!(st.cursor, cursor);
    let n: i64 = g
        .conn
        .query_row("SELECT COUNT(*) FROM epoch_shares", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    assert_eq!(
        g.charge_inner(T0 + HOUR_MS, &id(1)).unwrap(),
        Inner::Shared,
        "nothing allocated: shared gate only"
    );
}

#[test]
fn twelve_thousand_and_one_keys_smallest_leaves_a_larger_one_joins_each_hour() {
    let (_f, mut g) = GateFile::new("cursor-churn");
    let mut set = ids(1..=12_001);
    g.enter(T0, &set).unwrap();
    g.rollover_all().unwrap();
    assert_eq!(g.served().len(), 12_000);
    assert_eq!(g.state().unwrap().share, 1);
    assert_eq!(g.state().unwrap().cursor.unwrap(), id(12_000).to_vec());
    let mut served_ever: std::collections::HashSet<Id> = g.served().iter().copied().collect();
    for h in 1..=4u32 {
        set.remove(0); // the smallest leaves
        set.push(id(12_001 + h)); // a larger one joins
        g.enter(T0 + h as i64 * HOUR_MS, &set).unwrap();
        g.rollover_all().unwrap();
        assert_eq!(g.served().len(), 12_000, "hour {h}");
        // The window starts at the first eligible key after the cursor: the cursor sweeps the
        // key range in order, wrapping, whatever the churn.
        served_ever.extend(g.served().iter().copied());
    }
    assert!(
        served_ever.len() > 12_000,
        "the cursor moved on and served identities beyond the first window"
    );
}

#[test]
fn fixed_set_is_served_within_ceil_n_over_12000_allocated_epochs() {
    let (_f, mut g) = GateFile::new("fixed-set");
    let set = ids(1..=24_001);
    let mut seen = std::collections::HashSet::new();
    for h in 0..3 {
        g.enter(T0 + h * HOUR_MS, &set).unwrap();
        g.rollover_all().unwrap();
        seen.extend(g.served().iter().copied());
    }
    assert_eq!(
        seen.len(),
        24_001,
        "ceil(24,001 / 12,000) = 3 epochs serve everyone"
    );
}

#[test]
fn cursor_is_an_identity_key_not_a_position_when_it_leaves() {
    let (_f, mut g) = GateFile::new("cursor-leaves");
    let mut set = ids(1..=12_500);
    g.enter(T0, &set).unwrap();
    g.rollover_all().unwrap();
    let cur = g.state().unwrap().cursor.unwrap();
    assert_eq!(cur, id(12_000).to_vec());
    set.retain(|k| *k != id(12_000)); // the cursor identity itself leaves
    g.enter(T0 + HOUR_MS, &set).unwrap();
    assert_eq!(
        g.served()[0],
        id(12_001),
        "next window starts at the first key after the cursor"
    );
}

#[test]
fn joins_and_leaves_either_side_of_the_cursor() {
    let (_f, mut g) = GateFile::new("either-side");
    let mut set = ids(1..=12_500);
    g.enter(T0, &set).unwrap();
    g.rollover_all().unwrap(); // cursor at 12,000
    set.retain(|k| *k != id(5)); // leaves below the cursor
    set.retain(|k| *k != id(12_300)); // leaves above it
    set.push(id(20_000)); // joins above
    let mut low = id(0);
    low[1] = 0x00; // a key that sorts below everything: joins below
    low[0] = 0x02;
    set.push(low);
    g.enter(T0 + HOUR_MS, &set).unwrap();
    assert_eq!(g.served()[0], id(12_001));
    assert!(g.served().contains(&id(20_000)));
    assert_eq!(g.served().len(), 12_000);
}

#[test]
fn crossing_twelve_thousand_both_ways_keeps_the_cursor_for_later() {
    let (_f, mut g) = GateFile::new("crossing");
    g.enter(T0, &ids(1..=12_001)).unwrap();
    g.rollover_all().unwrap();
    let cursor = g.state().unwrap().cursor.clone();
    g.enter(T0 + HOUR_MS, &ids(1..=12_000)).unwrap(); // falls to 12,000: everyone, share 1
    g.rollover_all().unwrap();
    let st = g.state().unwrap();
    assert_eq!((st.share, g.served().len()), (1, 12_000));
    assert_eq!(st.cursor, cursor, "kept for the next time it goes over");
    g.enter(T0 + 2 * HOUR_MS, &ids(1..=100)).unwrap();
    assert_eq!(g.state().unwrap().share, 60);
    g.enter(T0 + 3 * HOUR_MS, &ids(1..=12_001)).unwrap(); // over again: carries on after the cursor
    assert_eq!(g.served()[0], id(12_001));
}

#[test]
fn only_allocated_epochs_move_the_cursor_forward_skips_do_not() {
    let (f, mut g) = GateFile::new("forward-skip");
    let set = ids(1..=12_001);
    g.enter(T0, &set).unwrap();
    g.rollover_all().unwrap();
    // 40 hours pass with the phone off or the clock jumped forward: one allocation, not 40.
    g.enter(T0 + 41 * HOUR_MS, &set).unwrap();
    g.rollover_all().unwrap();
    let st = g.state().unwrap();
    assert_eq!(st.epoch, epoch_of(T0 + 41 * HOUR_MS));
    assert_eq!(
        st.cursor.unwrap(),
        id(11_999).to_vec(),
        "moved by exactly one window beyond the first"
    );
    let g = f.restart(g);
    assert_eq!(g.state().unwrap().epoch, epoch_of(T0 + 41 * HOUR_MS));
}

#[test]
fn a_revisited_hour_and_a_restart_reuse_the_accounting() {
    let (f, mut g) = GateFile::new("revisit");
    let set = ids(1..=10);
    g.enter(T0, &set).unwrap();
    g.rollover_all().unwrap();
    for _ in 0..5 {
        assert_eq!(g.charge_inner(T0, &id(1)).unwrap(), Inner::OwnShare);
    }
    let mut g = f.restart(g);
    assert_eq!(g.enter(T0 + 10, &set).unwrap(), Entered::Reused);
    assert_eq!(
        g.share_of(&id(1)).unwrap().unwrap().1,
        5,
        "a restart never mints the epoch again"
    );
    // The clock moves back into an hour already visited.
    g.enter(T0 + HOUR_MS, &set).unwrap();
    g.rollover_all().unwrap();
    for _ in 0..3 {
        g.charge_inner(T0 + HOUR_MS, &id(1)).unwrap();
    }
    assert_eq!(g.enter(T0 + 5, &set).unwrap(), Entered::Reused);
    assert_eq!(
        g.share_of(&id(1)).unwrap().unwrap().1,
        3,
        "moved back: the current epoch's counts stay"
    );
    assert_eq!(
        g.state().unwrap().epoch,
        epoch_of(T0 + HOUR_MS),
        "and the epoch number does not go backwards"
    );
}

#[test]
fn an_hour_ends_at_exactly_start_plus_the_period() {
    let (_f, mut g) = GateFile::new("exact-hour");
    let set = ids(1..=3);
    assert_eq!(g.enter(T0, &set).unwrap(), Entered::Allocated);
    assert_eq!(g.enter(T0 + HOUR_MS - 1, &set).unwrap(), Entered::Reused);
    assert_eq!(
        g.enter(T0 + HOUR_MS, &set).unwrap(),
        Entered::Allocated,
        "start + period belongs to the next hour"
    );
}

#[test]
fn rollover_runs_in_batches_of_2000_and_resumes_after_a_restart() {
    let (f, mut g) = GateFile::new("rollover");
    let set = ids(1..=12_000);
    g.enter(T0, &set).unwrap();
    assert!(!g.rollover_step().unwrap());
    assert!(g.share_of(&id(1)).unwrap().is_some());
    assert!(
        g.share_of(&id(2_001)).unwrap().is_none(),
        "not yet rewritten: shared gate only"
    );
    assert_eq!(g.charge_inner(T0, &id(2_001)).unwrap(), Inner::Shared);
    let mut g = f.restart(g);
    g.enter(T0, &set).unwrap();
    assert!(g.share_of(&id(2_000)).unwrap().is_some() && g.share_of(&id(2_001)).unwrap().is_none());
    assert_eq!(
        g.state().unwrap().rollover_cursor.unwrap(),
        id(2_000).to_vec()
    );
    let mut batches = 0;
    while !g.rollover_step().unwrap() {
        batches += 1;
    }
    assert_eq!(
        batches + 2,
        6,
        "six batches of 2,000 in all (one before the restart)"
    );
    assert!(g.share_of(&id(12_000)).unwrap().is_some());
    assert!(g.state().unwrap().rollover_done);
}

#[test]
fn someone_eligible_mid_hour_uses_only_the_shared_gate_until_the_next_hour() {
    let (_f, mut g) = GateFile::new("mid-hour");
    let mut set = ids(1..=5);
    g.enter(T0, &set).unwrap();
    g.rollover_all().unwrap();
    set.push(id(99));
    g.enter(T0 + 1000, &set).unwrap(); // same hour
    assert!(g.share_of(&id(99)).unwrap().is_none());
    assert_eq!(g.charge_inner(T0 + 1000, &id(99)).unwrap(), Inner::Shared);
    g.enter(T0 + HOUR_MS, &set).unwrap();
    g.rollover_all().unwrap();
    assert_eq!(
        g.charge_inner(T0 + HOUR_MS, &id(99)).unwrap(),
        Inner::OwnShare
    );
}

#[test]
fn a_flooding_contact_spends_its_own_share_then_at_most_2000_shared_and_never_another_share() {
    let (_f, mut g) = GateFile::new("inner-flood");
    g.enter(T0, &ids(1..=10)).unwrap();
    g.rollover_all().unwrap();
    let (mut own, mut shared, mut refused) = (0, 0, 0);
    for _ in 0..3_000 {
        match g.charge_inner(T0, &id(1)).unwrap() {
            Inner::OwnShare => own += 1,
            Inner::Shared => shared += 1,
            Inner::Refused => refused += 1,
        }
    }
    assert_eq!((own, shared, refused), (60, 2_000, 940));
    assert_eq!(
        g.charge_inner(T0, &id(2)).unwrap(),
        Inner::OwnShare,
        "another contact's share is untouched"
    );
}

#[test]
fn shared_inner_gate_stops_at_6000_in_total() {
    let (_f, mut g) = GateFile::new("inner-total");
    g.enter(T0, &[]).unwrap();
    let mut shared = 0;
    for i in 0..4u32 {
        for _ in 0..2_000 {
            if g.charge_inner(T0, &id(i + 1)).unwrap() == Inner::Shared {
                shared += 1;
            }
        }
    }
    assert_eq!(shared, 6_000);
}

#[test]
fn inner_charges_survive_a_restart() {
    let (f, mut g) = GateFile::new("inner-durable");
    let set = ids(1..=3);
    g.enter(T0, &set).unwrap();
    g.rollover_all().unwrap();
    for _ in 0..60 {
        g.charge_inner(T0, &id(1)).unwrap();
    }
    let mut g = f.restart(g);
    g.enter(T0, &set).unwrap();
    assert_eq!(
        g.charge_inner(T0, &id(1)).unwrap(),
        Inner::Shared,
        "the share stays spent"
    );
}

#[test]
fn reserved_tries_a_flood_on_one_identity_never_uses_anothers_reserve() {
    let (_f, mut g) = GateFile::new("reserved-flood");
    g.enter(T0, &ids(1..=100)).unwrap(); // share 60, reserve 120 each
    g.rollover_all().unwrap();
    let a = id(1);
    let (mut res, mut sh, mut none) = (0, 0, 0);
    for _ in 0..7_000 {
        match g.take_outer(Some(&a)).unwrap() {
            Unit::Reserved => res += 1,
            Unit::Shared => sh += 1,
            Unit::None => none += 1,
        }
    }
    assert_eq!((res, sh, none), (120, 6_000, 880));
    assert_eq!(g.shared_outer_left(), 0);
    // The shared budget is gone, yet B still has its own 120.
    assert_eq!(g.reserved_left(&id(2)).unwrap(), 120);
    for _ in 0..120 {
        assert_eq!(g.take_outer(Some(&id(2))).unwrap(), Unit::Reserved);
    }
    assert_eq!(g.take_outer(Some(&id(2))).unwrap(), Unit::None);
}

#[test]
fn an_unknown_label_gets_no_reserve_only_the_shared_budget() {
    let (_f, mut g) = GateFile::new("reserved-unknown");
    g.enter(T0, &ids(1..=5)).unwrap();
    g.rollover_all().unwrap();
    assert_eq!(g.take_outer(None).unwrap(), Unit::Shared);
    assert_eq!(
        g.take_outer(Some(&id(77))).unwrap(),
        Unit::Shared,
        "an identity with no share this epoch"
    );
}

#[test]
fn outer_counts_are_saved_once_a_minute_and_a_crash_forgets_at_most_that_minute() {
    let (f, mut g) = GateFile::new("outer-save");
    g.enter(T0, &ids(1..=2)).unwrap();
    g.rollover_all().unwrap();
    let a = id(1);
    for _ in 0..10 {
        g.take_outer(Some(&a)).unwrap();
    }
    assert!(!g.tick(T0 + 59_999).unwrap(), "not yet a minute");
    assert!(g.tick(T0 + 60_000).unwrap(), "exactly a minute: saved");
    for _ in 0..7 {
        g.take_outer(Some(&a)).unwrap();
    }
    assert_eq!(g.reserved_left(&a).unwrap(), 120 - 17);
    // Crash: no shutdown save. The 7 trials since the last save are forgotten (approximate budget).
    let mut g = f.restart(g);
    g.enter(T0 + 61_000, &ids(1..=2)).unwrap();
    assert_eq!(g.reserved_left(&a).unwrap(), 120 - 10);
    // A clean shutdown keeps everything.
    for _ in 0..4 {
        g.take_outer(Some(&a)).unwrap();
    }
    g.save_outer(T0 + 62_000).unwrap();
    let mut g = f.restart(g);
    g.enter(T0 + 63_000, &ids(1..=2)).unwrap();
    assert_eq!(g.reserved_left(&a).unwrap(), 120 - 14);
}

#[test]
fn shared_outer_count_is_saved_and_reset_each_epoch() {
    let (f, mut g) = GateFile::new("outer-epoch");
    let set = ids(1..=2);
    g.enter(T0, &set).unwrap();
    for _ in 0..100 {
        g.take_outer(None).unwrap();
    }
    g.save_outer(T0 + 5).unwrap();
    let mut g = f.restart(g);
    g.enter(T0 + 6, &set).unwrap();
    assert_eq!(g.shared_outer_left(), 5_900);
    g.enter(T0 + HOUR_MS, &set).unwrap();
    assert_eq!(g.shared_outer_left(), 6_000, "a new epoch starts fresh");
}

fn shared_budget(left: i64) -> Gate {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let (_f, mut g) = GateFile::new(&format!("batch-{left}-{n}"));
    g.enter(T0, &[]).unwrap();
    g.set_shared_outer_left(left);
    g
}
fn cands(n: usize, opens_at: Option<usize>) -> Vec<(Option<Id>, bool)> {
    (0..n).map(|i| (None, Some(i) == opens_at)).collect()
}

#[test]
fn directory_batch_with_budget_0_makes_no_trial_and_is_acked_as_not_for_this_phone() {
    let mut g = shared_budget(0);
    let o = directory_batch(&mut g, &cands(1, Some(0))).unwrap();
    assert_eq!(
        o,
        BatchOutcome {
            trials: 0,
            opened: 0,
            kept: false,
            ack: true
        }
    );
}

#[test]
fn directory_batch_with_budget_1_keeps_only_if_the_first_trial_opens() {
    let mut g = shared_budget(1);
    let o = directory_batch(&mut g, &cands(3, Some(0))).unwrap();
    assert_eq!((o.trials, o.kept, o.ack), (1, true, true));
    let mut g = shared_budget(1);
    let o = directory_batch(&mut g, &cands(3, Some(1))).unwrap();
    assert_eq!(
        (o.trials, o.opened, o.kept, o.ack),
        (1, 0, false, true),
        "the opening candidate was never tried"
    );
}

#[test]
fn directory_batch_with_budget_32_tries_all_32() {
    let mut g = shared_budget(32);
    let o = directory_batch(&mut g, &cands(32, Some(31))).unwrap();
    assert_eq!((o.trials, o.kept, o.ack), (32, true, true));
    assert_eq!(g.shared_outer_left(), 0);
}

#[test]
fn directory_batch_with_33_candidates_stops_at_the_32_trial_ceiling() {
    let mut g = shared_budget(100);
    let o = directory_batch(&mut g, &cands(33, Some(32))).unwrap();
    assert_eq!((o.trials, o.opened, o.kept, o.ack), (32, 0, false, true));
    assert_eq!(g.shared_outer_left(), 68, "no refund for failed trials");
}

#[test]
fn directory_batch_where_every_trial_fails_is_not_for_this_phone_and_acked() {
    let mut g = shared_budget(40);
    let o = directory_batch(&mut g, &cands(10, None)).unwrap();
    assert_eq!((o.trials, o.kept, o.ack), (10, false, true));
}

// ----- the carrier store ---------------------------------------------------------------------

fn small() -> Limits {
    // The real limits are Limits::REAL (checked for the own quota below). The carrier side is
    // scaled down so each test stays fast; the rules are the same.
    Limits {
        carrier_rows: 20,
        carrier_bytes: 20 * 1000,
        own_rows: 5,
        own_bytes: 5 * 1000,
    }
}
struct World {
    dir: PathBuf,
    p: Phone,
}
impl World {
    fn new(name: &str, limits: Limits, fill: u32) -> World {
        let d = dir(name);
        let carrier = Carrier::create(
            open(&d.join("carrier.db"), &KEY, CARRIER_SQL).unwrap(),
            limits,
        )
        .unwrap();
        let p = Phone::new(
            open(&d.join("endpoint.db"), &KEY, ENDPOINT_SQL).unwrap(),
            carrier,
        )
        .unwrap();
        for i in 1..=fill {
            p.carrier
                .admit_transferable(&rk(i), 1, 1000, i as i64, None)
                .unwrap()
                .unwrap();
        }
        World { dir: d, p }
    }
    fn restart(self) -> World {
        let (d, limits) = (self.dir.clone(), self.p.carrier.limits);
        drop(self.p);
        let p = Phone {
            endpoint: open(&d.join("endpoint.db"), &KEY, "").unwrap(),
            carrier: Carrier::reopened(open(&d.join("carrier.db"), &KEY, "").unwrap(), limits),
        };
        World { dir: d, p }
    }
}
fn env(free: u64) -> Env {
    Env {
        free_bytes: free,
        refuse_when_full: false,
    }
}
fn owner() -> Owner {
    (1, vec![9u8; 33])
}
fn recv(w: &World, a: Arrival, key: u32, recognised: bool, free: u64, now: i64) -> Outcome {
    let o = owner();
    w.p.receive(
        Frame::Envelope4,
        a,
        &rk(key),
        1000,
        recognised.then_some(&o),
        &env(free),
        now,
    )
    .unwrap()
}

#[test]
fn canary_recognised_and_unknown_last_copy_look_the_same_to_another_phone() {
    // Plenty of real free space, carrier quota full of known envelopes.
    let a = World::new("canary-a", small(), 20);
    let b = World::new("canary-b", small(), 20);
    let oa = recv(&a, Arrival::Class1Last, 500, true, PLENTY, 1_000);
    let ob = recv(&b, Arrival::Class1Last, 500, false, PLENTY, 1_000);
    assert_eq!(oa.kept, Kept::Own);
    assert_eq!(ob.kept, Kept::Nothing);
    assert!(
        oa.evicted.is_empty() && ob.evicted.is_empty(),
        "the own row never evicts anything"
    );
    let (xa, xb) = (a.p.observe(oa.ack).unwrap(), b.p.observe(ob.ack).unwrap());
    assert_eq!(
        xa, xb,
        "ACK, onward offers, WANT for the oldest carried envelopes and carrier counters"
    );
    // The oldest carried envelope offered on another link: same WANT (not wanted, still held).
    assert_eq!(a.p.carrier.want(&[rk(1)]).unwrap(), vec![false]);
    assert_eq!(b.p.carrier.want(&[rk(1)]).unwrap(), vec![false]);
}

#[test]
fn canary_still_the_same_with_the_own_quota_full() {
    let a = World::new("canary-ownfull-a", small(), 20);
    let b = World::new("canary-ownfull-b", small(), 20);
    for w in [&a, &b] {
        for i in 0..5 {
            assert_eq!(
                recv(w, Arrival::Class1Last, 600 + i, true, PLENTY, 10).kept,
                Kept::Own
            );
        }
    }
    let oa = recv(&a, Arrival::Class1Last, 700, true, PLENTY, 20); // dropped, ACKed
    let ob = recv(&b, Arrival::Class1Last, 700, false, PLENTY, 20);
    assert_eq!((oa.kept.clone(), oa.ack), (Kept::Nothing, true));
    assert_eq!((ob.kept, ob.ack), (Kept::Nothing, true));
    assert_eq!(a.p.observe(true).unwrap(), b.p.observe(true).unwrap());
}

#[test]
fn canary_still_the_same_with_outer_budget_gone_and_the_work_queue_full() {
    let a = World::new("canary-busy-a", small(), 20);
    let b = World::new("canary-busy-b", small(), 20);
    for w in [&a, &b] {
        // 2,000 work records: the queue is full, so a new own row simply waits for a slot.
        let tx = w.p.endpoint.unchecked_transaction().unwrap();
        for i in 0..WORK_CAP as u32 {
            tx.execute(
                "INSERT INTO work_records VALUES(?1,1,0)",
                rusqlite::params![rk(10_000 + i)],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    // The outer budget is not an input to custody at all: spend it and nothing may change.
    let (_f, mut g) = GateFile::new("canary-busy-gate");
    g.enter(T0, &[]).unwrap();
    g.set_shared_outer_left(0);
    assert_eq!(g.take_outer(None).unwrap(), Unit::None);
    let oa = recv(&a, Arrival::Class1Last, 800, true, PLENTY, 5);
    let ob = recv(&b, Arrival::Class1Last, 800, false, PLENTY, 5);
    assert_eq!(
        oa.kept,
        Kept::Own,
        "kept and carried, only local opening waits"
    );
    assert_eq!(
        a.p.work_count().unwrap(),
        WORK_CAP,
        "no 2,001st work record"
    );
    assert_eq!(a.p.observe(oa.ack).unwrap(), b.p.observe(ob.ack).unwrap());
}

#[test]
fn the_ack_is_sent_whatever_the_outcome() {
    let w = World::new("ack-always", small(), 20);
    for (a, rec) in [
        (Arrival::Class1Last, true),
        (Arrival::Class1Last, false),
        (Arrival::Split, true),
        (Arrival::GroupLast, false),
    ] {
        for free in [PLENTY, 1024] {
            assert!(recv(&w, a, 900 + free as u32 % 7, rec, free, 50).ack);
        }
    }
}

#[test]
fn own_quota_full_drops_a_new_own_only_copy_and_never_touches_the_carrier_quota() {
    let w = World::new("ownquota-rows", small(), 20);
    let before = w.p.carrier.counters().unwrap();
    for i in 0..5 {
        assert_eq!(
            recv(
                &w,
                Arrival::Class1Last,
                100 + i,
                true,
                PLENTY,
                10 + i as i64
            )
            .kept,
            Kept::Own
        );
    }
    let o = recv(&w, Arrival::Class1Last, 106, true, PLENTY, 99);
    assert_eq!((o.kept, o.ack), (Kept::Nothing, true));
    let c = w.p.carrier.counters().unwrap();
    assert_eq!((c.own_rows, c.own_bytes), (5, 5_000));
    assert_eq!(
        (c.carrier_rows, c.carrier_bytes),
        (before.carrier_rows, before.carrier_bytes)
    );
    assert!(
        (1..=20).all(|i| w.p.carrier.has(&rk(i)).unwrap()),
        "no carried envelope pushed out"
    );
}

#[test]
fn own_quota_byte_limit_applies_as_well_as_the_row_limit() {
    let l = Limits {
        own_rows: 1_000,
        own_bytes: 2_500,
        ..small()
    };
    let w = World::new("ownquota-bytes", l, 0);
    assert_eq!(
        recv(&w, Arrival::Class1Last, 1, true, PLENTY, 1).kept,
        Kept::Own
    );
    assert_eq!(
        recv(&w, Arrival::Class1Last, 2, true, PLENTY, 2).kept,
        Kept::Own
    );
    assert_eq!(
        recv(&w, Arrival::Class1Last, 3, true, PLENTY, 3).kept,
        Kept::Nothing,
        "3,000 > 2,500"
    );
}

#[test]
fn own_quota_real_limits_hold_1000_rows_and_no_more() {
    let w = World::new("ownquota-real", Limits::REAL, 0);
    let tx = w.p.carrier.conn.unchecked_transaction().unwrap();
    drop(tx); // (rows are added one carrier transaction each, as in the app)
    for i in 0..1_000u32 {
        assert!(
            w.p.carrier
                .admit_own_only(&rk(i), 1, 100, i as i64, &owner())
                .unwrap()
        );
    }
    assert!(
        !w.p.carrier
            .admit_own_only(&rk(5_000), 1, 100, 9, &owner())
            .unwrap()
    );
    let c = w.p.carrier.counters().unwrap();
    assert_eq!(
        (c.own_rows, c.own_bytes, c.carrier_rows),
        (1_000, 100_000, 0)
    );
}

#[test]
fn own_quota_survives_a_restart_and_the_counters_agree_with_the_rows() {
    let w = World::new("ownquota-restart", small(), 20);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7);
    let before = w.p.carrier.counters().unwrap();
    let w = w.restart();
    assert_eq!(w.p.carrier.counters().unwrap(), before);
    assert!(
        !w.p.carrier.recount().unwrap(),
        "recount at start finds nothing to correct"
    );
    assert_eq!(w.p.carrier.kind_of(&rk(100)).unwrap(), Some(KIND_OWN_ONLY));
}

#[test]
fn a_wrong_counter_is_corrected_by_the_recount_at_start() {
    let w = World::new("recount", small(), 3);
    w.p.carrier
        .conn
        .execute(
            "UPDATE carrier_counters SET own_rows=4, carrier_bytes=1",
            [],
        )
        .unwrap();
    assert!(w.p.carrier.recount().unwrap());
    let c = w.p.carrier.counters().unwrap();
    assert_eq!((c.carrier_rows, c.carrier_bytes, c.own_rows), (3, 3_000, 0));
}

#[test]
fn an_own_only_row_is_never_offered_onward() {
    let w = World::new("own-not-offered", small(), 2);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7);
    assert_eq!(w.p.carrier.offerable().unwrap(), vec![rk(1), rk(2)]);
}

#[test]
fn promotion_moves_the_row_to_the_carrier_quota_in_one_commit_with_the_arrival_time() {
    let w = World::new("promote", small(), 3);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7);
    let o = recv(&w, Arrival::Split, 100, true, PLENTY, 5_000);
    assert!(o.promoted);
    assert_eq!(o.kept, Kept::Carrier);
    let c = w.p.carrier.counters().unwrap();
    assert_eq!(
        (c.own_rows, c.own_bytes, c.carrier_rows, c.carrier_bytes),
        (0, 0, 4, 4_000)
    );
    let t: i64 =
        w.p.carrier
            .conn
            .query_row(
                "SELECT accepted_ms FROM carrier_state WHERE relay_key=?1",
                [rk(100)],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(t, 5_000, "arrival time, not the earlier own-row time");
    assert_eq!(
        w.p.carrier.offerable().unwrap().last().unwrap(),
        &rk(100),
        "newest in the eviction order"
    );
}

#[test]
fn promotion_does_not_skip_eviction_when_the_carrier_quota_is_full() {
    let w = World::new("promote-evict", small(), 20);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7);
    let o = recv(&w, Arrival::Split, 100, true, PLENTY, 5_000);
    assert_eq!(
        o.evicted,
        vec![rk(1)],
        "the oldest carried envelope goes, as for a stranger's split"
    );
    let c = w.p.carrier.counters().unwrap();
    assert_eq!(
        (c.own_rows, c.carrier_rows, c.carrier_bytes),
        (0, 20, 20_000)
    );
}

#[test]
fn promotion_on_a_restarted_phone_gives_the_same_result() {
    let w = World::new("promote-restart", small(), 20);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7);
    let w = w.restart();
    let o = recv(&w, Arrival::Split, 100, true, PLENTY, 5_000);
    assert!(o.promoted && o.evicted == vec![rk(1)]);
}

#[test]
fn low_storage_keeps_a_recognised_envelope_of_every_class_as_own_only_and_never_offers_it() {
    for (name, a) in [
        ("c1", Arrival::Class1Last),
        ("split", Arrival::Split),
        ("group", Arrival::GroupLast),
    ] {
        let w = World::new(&format!("low-{name}"), small(), 2);
        let free = CARRIER_LINE - 1;
        let o = recv(&w, a, 100, true, free, 7);
        assert_eq!((o.kept, o.ack), (Kept::Own, true), "{name}");
        assert_eq!(w.p.carrier.kind_of(&rk(100)).unwrap(), Some(KIND_OWN_ONLY));
        assert_eq!(
            w.p.carrier.offerable().unwrap(),
            vec![rk(1), rk(2)],
            "{name}: not offered onward"
        );
        let c = w.p.carrier.counters().unwrap();
        assert_eq!((c.own_rows, c.carrier_rows), (1, 2));
    }
}

#[test]
fn low_storage_does_not_keep_an_unrecognised_envelope_and_still_acks() {
    for a in [Arrival::Class1Last, Arrival::Split, Arrival::GroupLast] {
        let w = World::new("low-unknown", small(), 2);
        let o = recv(&w, a, 100, false, CARRIER_LINE - 1, 7);
        assert_eq!((o.kept, o.ack), (Kept::Nothing, true));
        assert!(!w.p.carrier.has(&rk(100)).unwrap());
    }
}

#[test]
fn low_storage_with_the_own_quota_full_drops_and_acks() {
    let w = World::new("low-ownfull", small(), 0);
    for i in 0..5 {
        recv(&w, Arrival::Split, 100 + i, true, CARRIER_LINE - 1, 7);
    }
    let o = recv(&w, Arrival::GroupLast, 200, true, CARRIER_LINE - 1, 8);
    assert_eq!((o.kept, o.ack), (Kept::Nothing, true));
}

#[test]
fn the_carrier_line_is_exactly_one_and_a_half_gigabytes_free() {
    let w = World::new("low-line", small(), 0);
    assert_eq!(
        recv(&w, Arrival::Split, 1, false, CARRIER_LINE, 1).kept,
        Kept::Carrier,
        "at the line: carrying is on"
    );
    assert_eq!(
        recv(&w, Arrival::Split, 2, false, CARRIER_LINE - 1, 1).kept,
        Kept::Nothing,
        "one byte below: off"
    );
}

#[test]
fn when_free_space_returns_an_own_only_row_stays_own_only_until_a_later_split_promotes_it() {
    let w = World::new("low-return", small(), 3);
    recv(&w, Arrival::GroupLast, 100, true, CARRIER_LINE - 1, 7);
    // Free space is back, and the same row is seen again as a last copy: it stays own-only.
    let o = recv(&w, Arrival::GroupLast, 100, true, PLENTY, 8);
    assert_eq!(o.kept, Kept::Own);
    assert_eq!(w.p.carrier.kind_of(&rk(100)).unwrap(), Some(KIND_OWN_ONLY));
    let o = recv(&w, Arrival::Split, 100, true, PLENTY, 9_000);
    assert!(o.promoted);
    assert_eq!(
        w.p.carrier.kind_of(&rk(100)).unwrap(),
        Some(KIND_TRANSFERABLE)
    );
}

#[test]
fn below_the_line_a_later_split_does_not_promote() {
    let w = World::new("low-nopromote", small(), 3);
    recv(&w, Arrival::Class1Last, 100, true, CARRIER_LINE - 1, 7);
    let o = recv(&w, Arrival::Split, 100, true, CARRIER_LINE - 1, 9);
    assert!(!o.promoted);
    assert_eq!(w.p.carrier.kind_of(&rk(100)).unwrap(), Some(KIND_OWN_ONLY));
}

#[test]
fn the_low_storage_switch_refuses_ordinary_envelope_intake_only() {
    let on = Env {
        free_bytes: 1024,
        refuse_when_full: true,
    };
    let off = Env {
        free_bytes: 1024,
        refuse_when_full: false,
    };
    for f in [Frame::Envelope4, Frame::Envelope9] {
        assert!(!intake_allowed(&on, f));
        assert!(intake_allowed(&off, f));
    }
    for f in [
        Frame::Hello,
        Frame::Keepalive,
        Frame::Probe,
        Frame::QrPairing,
    ] {
        assert!(
            intake_allowed(&on, f),
            "{f:?} keeps its own admission rules"
        );
    }
    let w = World::new("switch", small(), 0);
    let o =
        w.p.receive(Frame::Envelope9, Arrival::Split, &rk(1), 1000, None, &on, 1)
            .unwrap();
    assert!(o.refused);
    assert!(!w.p.carrier.has(&rk(1)).unwrap());
}

#[test]
fn local_delivery_deletes_the_own_only_row_and_its_charge() {
    let w = World::new("deliver", small(), 0);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7);
    assert_eq!(w.p.work_count().unwrap(), 1);
    w.p.carrier.finish_own(&rk(100)).unwrap();
    let c = w.p.carrier.counters().unwrap();
    assert_eq!((c.own_rows, c.own_bytes), (0, 0));
    assert!(!w.p.carrier.has(&rk(100)).unwrap());
}

#[test]
fn a_crash_between_completion_and_row_deletion_is_repaired_at_start() {
    let w = World::new("deliver-crash", small(), 0);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7);
    // The work record was removed with the completion record, then power was lost before the
    // carrier transaction that deletes the row.
    w.p.endpoint
        .execute("DELETE FROM work_records", [])
        .unwrap();
    let w = w.restart();
    let (_, made) = w.p.startup_reconcile().unwrap();
    assert_eq!(
        made, 1,
        "the row has no work record at start, so one is made"
    );
    // Opening finds the completion record; the row and its charge are then deleted.
    w.p.carrier.finish_own(&rk(100)).unwrap();
    w.p.endpoint
        .execute("DELETE FROM work_records WHERE relay_key=?1", [rk(100)])
        .unwrap();
    let c = w.p.carrier.counters().unwrap();
    assert_eq!((c.own_rows, c.own_bytes), (0, 0));
}

#[test]
fn expiry_removes_the_row_and_charge_at_exactly_creation_plus_24_hours_and_stale_work_goes_at_start()
 {
    let w = World::new("expiry", small(), 0);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 1_000);
    assert_eq!(w.p.carrier.expire(1_000 + ENVELOPE_LIFE_MS - 1).unwrap(), 0);
    assert_eq!(w.p.carrier.expire(1_000 + ENVELOPE_LIFE_MS).unwrap(), 1);
    let c = w.p.carrier.counters().unwrap();
    assert_eq!((c.own_rows, c.own_bytes), (0, 0));
    assert_eq!(
        w.p.work_count().unwrap(),
        1,
        "the work record outlived the row"
    );
    let w = w.restart();
    w.p.startup_reconcile().unwrap();
    assert_eq!(
        w.p.work_count().unwrap(),
        0,
        "a work record pointing at a missing row is deleted at start"
    );
}

#[test]
fn eviction_of_a_carried_row_leaves_the_own_quota_alone() {
    let w = World::new("evict-own", small(), 20);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7);
    let o = recv(&w, Arrival::Split, 300, false, PLENTY, 8);
    assert_eq!(o.evicted, vec![rk(1)]);
    let c = w.p.carrier.counters().unwrap();
    assert_eq!((c.own_rows, c.carrier_rows), (1, 20));
}

#[test]
fn retirement_deletes_own_only_rows_in_the_own_counter_and_marked_rows_in_the_carrier_counters() {
    let w = World::new("retire", small(), 2);
    let o = owner();
    let other: Owner = (1, vec![7u8; 33]);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7); // own-only, owner o
    recv(&w, Arrival::Split, 101, true, PLENTY, 8); // transferable, marked, owner o
    w.p.carrier
        .admit_own_only(&rk(102), 1, 1000, 9, &other)
        .unwrap();
    let before = w.p.carrier.counters().unwrap();
    assert_eq!((before.own_rows, before.carrier_rows), (2, 3));
    assert_eq!(w.p.carrier.retire_owner(&o).unwrap(), 2);
    let c = w.p.carrier.counters().unwrap();
    assert_eq!(
        (c.own_rows, c.own_bytes, c.carrier_rows, c.carrier_bytes),
        (1, 1_000, 2, 2_000)
    );
    assert!(
        w.p.carrier.has(&rk(102)).unwrap(),
        "another owner's row is untouched"
    );
    assert!(
        w.p.carrier.has(&rk(1)).unwrap(),
        "an unmarked carried row is untouched"
    );
}

#[test]
fn a_recreated_carrier_store_loses_own_rows_and_charges_together() {
    let w = World::new("recreate", small(), 2);
    recv(&w, Arrival::Class1Last, 100, true, PLENTY, 7);
    let (d, limits) = (w.dir.clone(), w.p.carrier.limits);
    let Phone { endpoint, carrier } = w.p;
    drop(carrier);
    for f in ["carrier.db", "carrier.db-wal", "carrier.db-shm"] {
        let _ = std::fs::remove_file(d.join(f));
    }
    let carrier = Carrier::create(
        open(&d.join("carrier.db"), &KEY, CARRIER_SQL).unwrap(),
        limits,
    )
    .unwrap();
    let p = Phone { endpoint, carrier };
    assert_eq!(p.work_count().unwrap(), 1);
    p.startup_reconcile().unwrap();
    assert_eq!(
        p.work_count().unwrap(),
        0,
        "work records pointing at lost rows are deleted; senders retry"
    );
    let c = p.carrier.counters().unwrap();
    assert_eq!((c.own_rows, c.own_bytes, c.carrier_rows), (0, 0, 0));
}

#[test]
fn start_up_work_records_are_made_oldest_first_in_batches_of_128_up_to_2000() {
    let l = Limits {
        carrier_rows: 100_000,
        carrier_bytes: 1 << 40,
        own_rows: 1_000,
        own_bytes: 1 << 40,
    };
    let w = World::new("startup-batches", l, 0);
    // 2,100 own-marked transferable rows (raw, in one transaction: harness setup only).
    let tx = w.p.carrier.conn.unchecked_transaction().unwrap();
    for i in 0..2_100u32 {
        tx.execute(
            "INSERT INTO carrier_rows VALUES(?1,1,1,?2,x'00')",
            rusqlite::params![rk(i), 9_999_999_999i64],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO carrier_state VALUES(?1,1,1,0,1,?2,1,1,x'09',1)",
            rusqlite::params![rk(i), 5_000 - i as i64],
        )
        .unwrap();
    }
    tx.execute(
        "UPDATE carrier_counters SET carrier_rows=2100, carrier_bytes=2100",
        [],
    )
    .unwrap();
    tx.commit().unwrap();
    let w = w.restart();
    let (batches, made) = w.p.startup_reconcile().unwrap();
    assert_eq!(made as i64, WORK_CAP);
    assert_eq!(
        batches, 16,
        "ceil(2,000 / 128) transactions, each committed on its own"
    );
    assert_eq!(w.p.work_count().unwrap(), WORK_CAP);
    // Oldest acceptance time first: rows with the smallest accepted_ms (largest i) got records.
    let has = |i: u32| -> bool {
        w.p.endpoint
            .query_row(
                "SELECT 1 FROM work_records WHERE relay_key=?1",
                [rk(i)],
                |_| Ok(()),
            )
            .is_ok()
    };
    assert!(has(2_099) && has(100) && !has(99) && !has(0));
}
