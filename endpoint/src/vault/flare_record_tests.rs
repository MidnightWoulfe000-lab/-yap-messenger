//! What outlives a flare's media: its record (6.3.5), the receipts' route (6.3.1) and the Flare
//! switches (6.3.6).
use super::flare_support::*;
use super::*;

/// Empties both outbox tables and the engine's outbox, so the next receipt stands alone.
fn clear_outbox(v: &mut Vault) {
    edit_snapshot(v, |s| s["outbox"] = json!({}));
    v.store
        .conn
        .execute_batch("DELETE FROM outbox; DELETE FROM outbox_internet; DELETE FROM outbox_state;")
        .unwrap();
}

/// (mesh rows, internet rows) waiting to be sent.
fn rows(v: &Vault) -> (i64, i64) {
    (count(v, "outbox"), count(v, "outbox_internet"))
}

/// The packet is acknowledged, its receipt is for the internet only, the vault is told nothing
/// and nothing is held for it.
fn swallowed(b: &mut Vault, p: &Packet, now: u64) {
    clear_outbox(b);
    let out = must_deliver(b, p, now);
    assert_eq!(out["data"]["duplicate"], false, "{out}");
    assert!(out["data"]["attachment"].is_null(), "{out}");
    assert_eq!(rows(b), (0, 1));
    assert!(early(b).is_empty());
}

/// An exact replay, made again ten seconds later, is answered the same way.
fn regenerated_internet_only(b: &mut Vault, p: &Packet, now: u64) {
    clear_outbox(b);
    let out = must_deliver(b, p, now);
    assert_eq!(out["data"]["duplicate"], true);
    assert_eq!(rows(b), (0, 1));
}

struct Gone {
    d: std::path::PathBuf,
    a: Vault,
    b: Vault,
    m: Media,
    from: String,
    /// Undelivered pieces of the first envelopes.
    late: Vec<Packet>,
    /// Undelivered envelopes made again for the same ID.
    fresh: Vec<Packet>,
}

/// A clip with its manifest and one piece taken (none for a refusal before the manifest).
fn partly(name: &str, refused: bool) -> Gone {
    let (d, mut a, mut b) = duo(name);
    let m = Media::clip(1);
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let sent = send_flare(&mut a, &b, &to, &m, T0);
    let fresh = vec![
        send_flare(&mut a, &b, &to, &m, T0).manifest,
        send_flare(&mut a, &b, &to, &m, T0).manifest,
    ];
    if refused {
        ok(&mut b, "flare_policy", json!({"allowed":false}), T0);
    }
    must_deliver(&mut b, &sent.manifest, T0);
    must_deliver(&mut b, &sent.pieces[0], T0);
    Gone {
        d,
        a,
        b,
        m,
        from,
        late: sent.pieces[1..].to_vec(),
        fresh,
    }
}

/// The record holds in `state` through a late piece, a fresh manifest, a restart and a replay.
fn stays_suppressed(mut g: Gone, state: &str) {
    let before = record(&g.b, &g.from, &g.m);
    assert_eq!(before["state"], state);
    let now = T0 + 20_000;
    swallowed(&mut g.b, &g.late[0], now);
    swallowed(&mut g.b, &g.fresh[0], now);
    assert_eq!(record(&g.b, &g.from, &g.m), before);
    let mut b = reopen(g.b, &g.d, "f0", now);
    let before = record(&b, &g.from, &g.m);
    swallowed(&mut b, &g.late[1], now);
    swallowed(&mut b, &g.fresh[1], now);
    regenerated_internet_only(&mut b, &g.late[1], now + 20_000);
    assert_eq!(record(&b, &g.from, &g.m), before);
    assert_eq!(before["wire"], T0 + DAY);
    drop(g.a);
}

#[test]
fn a_deleted_flare_stays_suppressed() {
    // Enhanced security and "Hide me now" both delete what is held.
    let mut g = partly("gone-delete", false);
    ok(
        &mut g.b,
        "flare_policy",
        json!({"allowed":false,"delete_held":true,"cancel_sends":true}),
        T0,
    );
    assert_gone(&g.b, &g.d, "f0");
    stays_suppressed(g, "deleted");
}

#[test]
fn a_flare_deleted_by_hand_stays_suppressed() {
    let mut g = partly("gone-hand", false);
    ok(
        &mut g.b,
        "flare_delete",
        json!({"id":g.m.hex(),"contact":g.from}),
        T0,
    );
    assert_gone(&g.b, &g.d, "f0");
    stays_suppressed(g, "deleted");
}

#[test]
fn a_flare_cut_off_by_the_switch_stays_suppressed() {
    // Still receiving when Flare is switched off: deleted, not hidden.
    let mut g = partly("gone-switch", false);
    ok(
        &mut g.b,
        "flare_policy",
        json!({"allowed":false,"hide_held":true,"cancel_sends":true}),
        T0,
    );
    assert_gone(&g.b, &g.d, "f0");
    stays_suppressed(g, "deleted");
}

#[test]
fn a_refused_flare_stays_suppressed() {
    let g = partly("gone-refused", true);
    assert_gone(&g.b, &g.d, "f0");
    stays_suppressed(g, "refused");
}

#[test]
fn the_ninth_flare_evicts_the_oldest_and_it_stays_suppressed() {
    let mut g = partly("gone-cap", false);
    let to = contact(&mut g.a, "Friend 0");
    for n in 1..=8u8 {
        let now = T0 + u64::from(n) * 1_000;
        let sent = send_flare(&mut g.a, &g.b, &to, &Media::photo(10 + n, 500), now);
        for p in sent.all() {
            must_deliver(&mut g.b, &p, now);
        }
        // The first eight are all held; only the ninth (n == 8) evicts.
        let oldest = record(&g.b, &g.from, &g.m)["state"].clone();
        assert_eq!(oldest, if n < 8 { "live" } else { "deleted" }, "after {n}");
    }
    assert_eq!(count(&g.b, "flare_items"), 8);
    assert_eq!(state_of(&g.b, &g.m.id), None);
    stays_suppressed(g, "deleted");
}

#[test]
fn a_hidden_flare_still_receiving_never_uses_the_early_store() {
    let mut g = partly("hidden", false);
    ok(
        &mut g.b,
        "flare_hide",
        json!({"id":g.m.hex(),"contact":g.from}),
        T0,
    );
    for p in &g.late {
        must_deliver(&mut g.b, p, T0);
    }
    assert!(early(&g.b).is_empty());
    assert!(!served(&mut g.b, &g.m, T0));
    swallowed(&mut g.b, &g.fresh[0], T0 + 1);
    assert_eq!(record(&g.b, &g.from, &g.m)["hidden"], true);
}

#[test]
fn a_record_lasts_to_the_wire_expiry_however_many_others_come_and_go() {
    const AHEAD: u64 = 300_000;
    let (_d, mut a, mut b) = duo("wire");
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let m = Media::clip(1);
    let sent = send_flare(&mut a, &b, &to, &m, T0 + AHEAD);
    let spare = send_flare(&mut a, &b, &to, &m, T0 + AHEAD);
    must_deliver(&mut b, &sent.manifest, T0);
    // Twelve more, of which eight stay held and the rest are evicted, and ten refused ones.
    for n in 1..=12u8 {
        let now = T0 + AHEAD + u64::from(n) * 1_000;
        // `pending` hands out only so many at once.
        clear_outbox(&mut a);
        let s = send_flare(&mut a, &b, &to, &Media::photo(10 + n, 500), now);
        for p in s.all() {
            must_deliver(&mut b, &p, now - AHEAD);
        }
        // Nobody is taking B's receipts, and flare ones stop at 32.
        clear_outbox(&mut b);
    }
    ok(
        &mut b,
        "flare_policy",
        json!({"allowed":false}),
        T0 + 20_000,
    );
    for n in 0..10u8 {
        let now = T0 + AHEAD + 30_000;
        clear_outbox(&mut a);
        let s = send_flare(&mut a, &b, &to, &Media::photo(40 + n, 500), now);
        must_deliver(&mut b, &s.manifest, T0 + 30_000);
        clear_outbox(&mut b);
    }
    ok(&mut b, "flare_policy", json!({"allowed":true}), T0 + 30_000);
    assert_eq!(
        snapshot(&b)["flares"]["records"].as_object().unwrap().len(),
        23
    );

    // At the local expiry: still there, still refusing.
    let e = T0 + DAY;
    swallowed(&mut b, &sent.pieces[0], e);
    assert_eq!(record(&b, &from, &m)["state"], "deleted");
    swallowed(&mut b, &spare.manifest, e);
    swallowed(&mut b, &sent.pieces[1], e + AHEAD - 1);

    // At the wire expiry: gone, and the envelope check refuses without acknowledgement.
    clear_outbox(&mut b);
    assert!(turned_away(&mut b, &sent.pieces[2], e + AHEAD));
    assert_eq!(rows(&b), (0, 0));
    ok(&mut b, "view", json!({}), e + AHEAD);
    assert!(record(&b, &from, &m).is_null());
}

#[test]
fn a_piece_with_no_manifest_is_gone_within_the_hour() {
    let (_d, mut a, mut b) = duo("hour");
    let m = Media::clip(1);
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let sent = send_flare(&mut a, &b, &to, &m, T0);
    must_deliver(&mut b, &sent.pieces[0], T0);
    ok(&mut b, "mark_read", json!({"contact":from}), T0 + 3_600_000);
    assert_eq!(early(&b).len(), 1);
    ok(&mut b, "mark_read", json!({"contact":from}), T0 + 3_600_001);
    assert!(early(&b).is_empty());
}

fn fill_early(v: &Vault, n: usize) {
    for i in 0..n {
        v.store
            .conn
            .execute(
                "INSERT INTO meta(key, ival, bval) VALUES (?1, ?2, ?3)",
                params![format!("early.pad.{i:032x}.0"), T0 as i64, vec![0u8; 8]],
            )
            .unwrap();
    }
}

/// The limit of the ordinary early store: a piece acknowledged while it is full is lost, and its
/// replay does not bring it back. This is the existing limit, not a guarantee.
#[test]
fn a_piece_dropped_by_a_full_early_store_is_not_restored_by_a_replay() {
    let (_d, mut a, mut b) = duo("overflow");
    let m = Media::clip(1);
    let to = contact(&mut a, "Friend 0");
    let sent = send_flare(&mut a, &b, &to, &m, T0);
    fill_early(&b, 38);
    for p in &sent.pieces {
        must_deliver(&mut b, p, T0);
    }
    assert_eq!(early(&b).len(), 40);
    // The engine counts all five, whatever the early store kept.
    assert_eq!(accepted(&b, &m), vec![(2, 0); 5]);
    b.store
        .conn
        .execute("DELETE FROM meta WHERE key LIKE 'early.pad.%'", [])
        .unwrap();
    let out = must_deliver(&mut b, &sent.pieces[4], T0 + 20_000);
    assert_eq!(out["data"]["duplicate"], true);
    assert_eq!(early(&b).len(), 2);
}

#[test]
fn a_receipts_route_is_fixed_when_it_is_made_whatever_the_class_becomes() {
    let (d, mut a, mut b) = duo("route-class");
    let m = Media::clip(1);
    let to = contact(&mut a, "Friend 0");
    let sent = send_flare(&mut a, &b, &to, &m, T0);
    clear_outbox(&mut b);
    // The one exception: the receipt of an early piece may use the mesh.
    must_deliver(&mut b, &sent.pieces[0], T0);
    assert_eq!(rows(&b), (1, 0));
    assert_eq!(accepted(&b, &m), vec![(2, 0)]);
    clear_outbox(&mut b);
    must_deliver(&mut b, &sent.manifest, T0);
    assert_eq!(rows(&b), (0, 1));
    assert_eq!(accepted(&b, &m), vec![(1, 0), (1, 1)]);
    clear_outbox(&mut b);
    must_deliver(&mut b, &sent.pieces[1], T0);
    assert_eq!(rows(&b), (0, 1));
    let mut b = reopen(b, &d, "f0", T0);
    for (p, expected) in [
        (&sent.pieces[0], (1, 0)),
        (&sent.manifest, (0, 1)),
        (&sent.pieces[1], (0, 1)),
    ] {
        clear_outbox(&mut b);
        let out = must_deliver(&mut b, p, T0 + 20_000);
        assert_eq!(out["data"]["duplicate"], true);
        assert_eq!(rows(&b), expected);
    }
}

#[test]
fn the_posters_rows_stay_off_the_mesh_across_retries_and_a_restart() {
    let (d, mut a, mut b) = duo("poster-route");
    clear_outbox(&mut a);
    ok(
        &mut a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":bytes::encode(&Media::photo(1, 90_000).plain)}),
        T0,
    );
    ok(&mut a, "flare_pump", json!({"internet":true}), T0);
    assert_eq!(rows(&a), (0, 3));
    let first = packets(&mut a, T0);
    assert!(first.iter().all(|p| p.internet));
    assert_eq!(packets(&mut a, T0 + 60_000), first);
    let mut a = reopen(a, &d, "a", T0 + 60_000);
    // Refilled from `outbox_internet`, byte for byte.
    assert_eq!(packets(&mut a, T0 + 120_000), first);
    assert_eq!(rows(&a), (0, 3));
    // The manifest (much the smallest) goes first: a piece that arrives before it is answered on
    // the ordinary route for good, which is B's business and not what this test is about.
    let mut ordered = first.clone();
    ordered.sort_by_key(|p| p.bytes.len());
    for p in &ordered {
        let r = must_deliver(&mut b, p, T0 + 120_000);
        ok(
            &mut a,
            "ack",
            json!({"key":r["data"]["custody"]}),
            T0 + 120_000,
        );
    }
    // And the receipts made again for replays.
    clear_outbox(&mut b);
    for p in &ordered {
        must_deliver(&mut b, p, T0 + 140_000);
    }
    assert_eq!(rows(&b), (0, 3));
}

// ------------------------------------------------------------------- the shared budget (6.3.5)

#[test]
fn own_posts_add_no_record_while_received_flares_fill_the_budget() {
    let (_d, _a, mut b) = duo("own-budget");
    edit_snapshot(&mut b, |s| {
        for n in 0..2_048 {
            s["texts"][format!("pad:{n}")] = json!({"digest":"","response":"",
                "expires":T0 + DAY,"last_scheduled":0,"class":1});
        }
    });
    let before = snapshot(&b)["texts"].as_object().unwrap().len();
    ok(
        &mut b,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":bytes::encode(&Media::photo(1, 500).plain)}),
        T0,
    );
    ok(&mut b, "flare_pump", json!({"internet":true}), T0);
    assert_eq!(snapshot(&b)["texts"].as_object().unwrap().len(), before);
    assert_eq!(count(&b, "outbox_internet"), 2);
}

// ------------------------------------------------------------------- policy (6.3.6)

#[test]
fn with_flare_off_a_manifest_is_acknowledged_recorded_and_not_stored() {
    let (d, mut a, mut b) = duo("policy-off");
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let m = Media::photo(1, 90_000);
    let sent = send_flare(&mut a, &b, &to, &m, T0);
    ok(&mut b, "flare_policy", json!({"allowed":false}), T0);
    let out = must_deliver(&mut b, &sent.manifest, T0);
    assert_eq!(out["data"]["duplicate"], false);
    assert!(out["data"]["attachment"].is_null());
    assert_eq!(out["view"]["flares"]["items"], json!([]));
    assert_eq!(record(&b, &from, &m)["state"], "refused");
    assert_eq!(record(&b, &from, &m)["wire"], T0 + DAY);
    assert_gone(&b, &d, "f0");
    // Switching on again does not reopen it.
    ok(
        &mut b,
        "flare_policy",
        json!({"allowed":true,"show_again":true}),
        T0,
    );
    let again = send_flare(&mut a, &b, &to, &m, T0);
    swallowed(&mut b, &again.manifest, T0);
    swallowed(&mut b, &sent.pieces[0], T0);
    swallowed(&mut b, &sent.pieces[1], T0);
    assert_gone(&b, &d, "f0");
}

#[test]
fn an_ordinary_attachment_piece_first_completes_with_flare_off_or_on() {
    for on in [false, true] {
        let (_d, mut a, mut b) = duo(&format!("policy-ordinary-{on}"));
        ok(&mut b, "flare_policy", json!({"allowed":on}), T0);
        let to = contact(&mut a, "Friend 0");
        let m = Media::file(1, 90_000);
        let sent = send_ordinary(&mut a, &b, &to, &m, T0);
        must_deliver(&mut b, &sent.pieces[1], T0);
        must_deliver(&mut b, &sent.manifest, T0);
        must_deliver(&mut b, &sent.pieces[0], T0);
        assert!(fetched(&mut b, &m, T0), "flare on: {on}");
    }
}

/// B holds a flare from A and has posted two of its own: one that reached A and one it cancelled.
struct Switches {
    d: std::path::PathBuf,
    b: Vault,
    received: Media,
    sent_own: String,
    cancelled_own: String,
}

fn switches(name: &str) -> Switches {
    let (d, mut a, mut b) = duo(name);
    let to = contact(&mut a, "Friend 0");
    let received = Media::photo(1, 500);
    let sent = send_flare(&mut a, &b, &to, &received, T0);
    for p in sent.all() {
        must_deliver(&mut b, &p, T0);
    }
    let post = |b: &mut Vault, now: u64| {
        let data = bytes::encode(&Media::photo(2, 500).plain);
        ok(
            b,
            "flare_post",
            json!({"kind":1,"mime":"image/webp","data":data}),
            now,
        )["data"]["flare"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let sent_own = post(&mut b, T0);
    ok(&mut b, "flare_pump", json!({"internet":true}), T0);
    settle(&mut a, &mut b, T0);
    ok(&mut b, "flare_pump", json!({"internet":true}), T0);
    let cancelled_own = post(&mut b, T0 + 61_000);
    ok(
        &mut b,
        "flare_cancel",
        json!({"flare":cancelled_own}),
        T0 + 61_000,
    );
    Switches {
        d,
        b,
        received,
        sent_own,
        cancelled_own,
    }
}

const NOW: u64 = T0 + 120_000;

fn off(b: &mut Vault) -> Value {
    ok(
        b,
        "flare_policy",
        json!({"allowed":false,"hide_held":true,"cancel_sends":true}),
        NOW,
    )
}

fn on(b: &mut Vault, now: u64) -> Value {
    ok(
        b,
        "flare_policy",
        json!({"allowed":true,"show_again":true}),
        now,
    )
}

/// Which of the three flares are served.
fn visible(s: &mut Switches, now: u64) -> [bool; 3] {
    let ids = [
        s.received.hex(),
        s.sent_own.clone(),
        s.cancelled_own.clone(),
    ];
    ids.map(|id| run(&mut s.b, "flare_media", json!({"id":id}), now)["ok"] == true)
}

fn listed(v: &Value, name: &str) -> Vec<String> {
    let mut out: Vec<String> = v["data"][name]
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect();
    out.sort();
    out
}

fn all_ids(s: &Switches) -> Vec<String> {
    let mut all = vec![
        s.received.hex(),
        s.sent_own.clone(),
        s.cancelled_own.clone(),
    ];
    all.sort();
    all
}

#[test]
fn switching_off_hides_everything_held_and_switching_on_shows_it_again() {
    for restart in [false, true] {
        let mut s = switches(&format!("switch-{restart}"));
        assert_eq!(visible(&mut s, NOW), [true; 3]);
        assert_eq!(listed(&off(&mut s.b), "flare_gone"), all_ids(&s));
        assert_eq!(visible(&mut s, NOW), [false; 3]);
        if restart {
            s.b = reopen(s.b, &s.d, "f0", NOW);
            assert_eq!(visible(&mut s, NOW), [false; 3]);
        }
        assert_eq!(listed(&on(&mut s.b, NOW), "flare_shown"), all_ids(&s));
        assert_eq!(visible(&mut s, NOW), [true; 3]);
        // No job and no unsent row comes back.
        ok(&mut s.b, "flare_pump", json!({"internet":true}), NOW);
        assert_eq!(snapshot(&s.b)["flares"]["jobs"], json!([]));
        assert!(
            snapshot(&s.b)["outbox"]
                .as_object()
                .unwrap()
                .values()
                .all(|row| row["flare"] == "")
        );
    }
}

#[test]
fn a_flare_that_expires_while_off_is_swept_and_never_shown() {
    let mut s = switches("switch-expiry");
    off(&mut s.b);
    let later = T0 + DAY + 120_000;
    let shown = on(&mut s.b, later);
    assert!(listed(&shown, "flare_shown").is_empty(), "{shown}");
    ok(&mut s.b, "flare_pump", json!({"internet":true}), later);
    assert_eq!(visible(&mut s, later), [false; 3]);
    assert_gone(&s.b, &s.d, "f0");
}

#[test]
fn a_flare_hidden_by_hand_stays_hidden_through_the_switch() {
    let mut s = switches("switch-hidden");
    for id in all_ids(&s) {
        ok(&mut s.b, "flare_hide", json!({"id":id}), NOW);
    }
    off(&mut s.b);
    assert!(listed(&on(&mut s.b, NOW), "flare_shown").is_empty());
    assert_eq!(visible(&mut s, NOW), [false; 3]);
}

#[test]
fn enhanced_security_deletes_every_flare_and_nothing_comes_back() {
    let mut s = switches("switch-enhanced");
    // A third post, with its sends still waiting.
    let later = T0 + 125_000;
    let data = bytes::encode(&Media::photo(3, 500).plain);
    let pending = ok(
        &mut s.b,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":data}),
        later,
    )["data"]["flare"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&mut s.b, "flare_pump", json!({"internet":true}), later);
    assert_ne!(snapshot(&s.b)["flares"]["jobs"], json!([]));
    // Also what "Hide me now" asks for.
    let out = ok(
        &mut s.b,
        "flare_policy",
        json!({"allowed":false,"delete_held":true,"cancel_sends":true}),
        later,
    );
    let mut gone = all_ids(&s);
    gone.push(pending);
    gone.sort();
    assert_eq!(listed(&out, "flare_gone"), gone);
    assert_eq!(snapshot(&s.b)["flares"]["jobs"], json!([]));
    assert_gone(&s.b, &s.d, "f0");
    let post = run(
        &mut s.b,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":bytes::encode(b"x")}),
        later,
    );
    assert_eq!(post["ok"], false, "posting is disabled");
    assert!(listed(&on(&mut s.b, later), "flare_shown").is_empty());
    assert_eq!(visible(&mut s, later), [false; 3]);
}

// ------------------------------------------------------------------- clearing history and chats

/// Every flare kind B can hold: received (whole, hidden, still receiving) and its own (sent, and
/// with sends still waiting).
struct Everything {
    s: Switches,
    ids: Vec<String>,
}

fn everything(name: &str) -> Everything {
    let mut s = switches(name);
    let mut a = super::flare_support::open(&s.d, "a", NOW);
    let to = contact(&mut a, "Friend 0");
    let hidden = Media::photo(5, 500);
    for p in send_flare(&mut a, &s.b, &to, &hidden, NOW).all() {
        must_deliver(&mut s.b, &p, NOW);
    }
    ok(&mut s.b, "flare_hide", json!({"id":hidden.hex()}), NOW);
    let receiving = Media::clip(6);
    let sent = send_flare(&mut a, &s.b, &to, &receiving, NOW);
    must_deliver(&mut s.b, &sent.manifest, NOW);
    let data = bytes::encode(&Media::photo(3, 500).plain);
    let pending = ok(
        &mut s.b,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":data}),
        NOW + 5_000,
    )["data"]["flare"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(
        &mut s.b,
        "flare_pump",
        json!({"internet":true}),
        NOW + 5_000,
    );
    let mut ids = all_ids(&s);
    ids.extend([hidden.hex(), receiving.hex(), pending]);
    ids.sort();
    Everything { s, ids }
}

const CLEAR: u64 = NOW + 10_000;

/// Outbox rows of flares, and of anything else.
fn queued_rows(v: &Vault) -> (usize, usize) {
    let outbox = snapshot(v)["outbox"].as_object().unwrap().clone();
    let flare = outbox.values().filter(|r| r["flare"] != "").count();
    (flare, outbox.len() - flare)
}

fn nothing_left(e: &mut Everything, now: u64) {
    assert_gone(&e.s.b, &e.s.d, "f0");
    let view = ok(&mut e.s.b, "view", json!({}), now)["view"].clone();
    assert_eq!(view["flares"]["held"], json!([]), "{view}");
    assert_eq!(view["flares"]["items"], json!([]), "{view}");
    assert_eq!(view["flares"]["jobs"], json!([]), "{view}");
    assert_eq!(queued_rows(&e.s.b).0, 0);
    for r in snapshot(&e.s.b)["flares"]["records"]
        .as_object()
        .unwrap()
        .values()
    {
        assert_eq!(r["state"], "deleted");
        assert_eq!(r["wire"].as_u64().unwrap() / DAY, (T0 + DAY) / DAY);
    }
}

#[test]
fn clear_history_removes_every_flare_and_leaves_ordinary_messages_queued() {
    let mut e = everything("clear-all");
    let alice = contact(&mut e.s.b, "Alice");
    ok(
        &mut e.s.b,
        "send",
        json!({"contact":alice,"text":"still on its way"}),
        CLEAR,
    );
    let (flare_rows, ordinary) = queued_rows(&e.s.b);
    assert!(flare_rows > 0 && ordinary > 0);
    let records = snapshot(&e.s.b)["flares"]["records"]
        .as_object()
        .unwrap()
        .len();
    let out = ok(&mut e.s.b, "clear_history", json!({}), CLEAR);
    assert_eq!(listed(&out, "flare_gone"), e.ids, "{out}");
    nothing_left(&mut e, CLEAR);
    assert_eq!(queued_rows(&e.s.b), (0, ordinary));
    assert_eq!(
        snapshot(&e.s.b)["flares"]["records"]
            .as_object()
            .unwrap()
            .len(),
        records
    );
    e.s.b = reopen(e.s.b, &e.s.d, "f0", CLEAR);
    nothing_left(&mut e, CLEAR);
}

#[test]
fn a_clear_history_stopped_after_the_snapshot_is_finished_at_open() {
    for point in ["committed", "cleanup_marked", "cleanup_deleted"] {
        let mut e = everything(&format!("clear-{point}"));
        e.s.b.hooks.crash = Some(point.into());
        let out = run(&mut e.s.b, "clear_history", json!({}), CLEAR);
        assert_eq!(out["ok"], false, "{point}: {out}");
        e.s.b = reopen(e.s.b, &e.s.d, "f0", CLEAR);
        nothing_left(&mut e, CLEAR);
    }
}

#[test]
fn a_flare_cleared_with_history_stays_suppressed() {
    let mut g = partly("gone-clear", false);
    ok(&mut g.b, "clear_history", json!({}), T0);
    assert_gone(&g.b, &g.d, "f0");
    stays_suppressed(g, "deleted");
}

#[test]
fn clearing_a_chat_or_deleting_a_message_leaves_flares_alone() {
    let mut s = switches("clear-chat");
    let mut a = super::flare_support::open(&s.d, "a", NOW);
    let alice = contact(&mut s.b, "Alice");
    let friend = contact(&mut a, "Friend 0");
    ok(
        &mut a,
        "send",
        json!({"contact":friend,"text":"hello"}),
        NOW,
    );
    settle(&mut a, &mut s.b, NOW);
    let view = ok(&mut s.b, "view", json!({}), NOW)["view"].clone();
    let message = view["messages"][0]["ui_id"].clone();
    for (op, args) in [
        ("delete_message", json!({"contact":alice,"ui_id":message})),
        ("clear_chat", json!({"contact":alice})),
    ] {
        let out = ok(&mut s.b, op, args, NOW);
        assert!(out["data"]["flare_gone"].is_null(), "{op}: {out}");
        assert_eq!(visible(&mut s, NOW), [true; 3], "{op}");
        assert_eq!(record(&s.b, &alice, &s.received)["state"], "live", "{op}");
    }
    assert_eq!(
        ok(&mut s.b, "view", json!({}), NOW)["view"]["messages"],
        json!([])
    );
}
