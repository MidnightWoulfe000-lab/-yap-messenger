//! Admission of a received flare: the whole path (6.3.3), the early-piece drain (6.3.14) and ID
//! collisions with ordinary attachments (6.3.15).
use super::flare::{ITEM_LIVE, PieceResult, Stage};
use super::flare_support::*;
use super::*;
use std::fs;

/// Another chat's early piece for the same ID, which nothing about this flare may touch.
fn other_chats_row(v: &Vault, m: &Media) -> String {
    let key = format!("early.someone-else.{}.0", m.hex());
    v.store
        .conn
        .execute(
            "INSERT INTO meta(key, ival, bval) VALUES (?1, ?2, ?3)",
            params![key, T0 as i64, vec![0u8, 0, 0, 40, 1, 2, 3]],
        )
        .unwrap();
    key
}

struct Early {
    d: std::path::PathBuf,
    a: Vault,
    b: Vault,
    m: Media,
    from: String,
    sent: Sent,
    other: String,
}

/// A clip queued for B, whose first `n` pieces B has taken before the manifest.
fn pieces_first(name: &str, n: usize) -> Early {
    let (d, mut a, mut b) = duo(name);
    let m = Media::clip(1);
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let sent = send_flare(&mut a, &b, &to, &m, T0);
    assert_eq!(sent.pieces.len(), 5);
    let other = other_chats_row(&b, &m);
    for p in &sent.pieces[..n] {
        must_deliver(&mut b, p, T0);
    }
    assert_eq!(early(&b).len(), n + 1);
    assert_eq!(count(&b, "flare_items"), 0);
    Early {
        d,
        a,
        b,
        m,
        from,
        sent,
        other,
    }
}

#[test]
fn every_piece_before_the_manifest_is_drained_and_the_flare_is_viewable() {
    let mut e = pieces_first("drain-all", 5);
    let out = must_deliver(&mut e.b, &e.sent.manifest, T0);
    assert_eq!(out["data"]["flare_new"], json!([e.m.hex()]), "{out}");
    assert!(served(&mut e.b, &e.m, T0));
    assert_eq!(state_of(&e.b, &e.m.id), Some(ITEM_LIVE));
    assert_eq!(e.b.store.state(&e.m.id), Some(PUBLISHED));
    assert_eq!(early(&e.b), vec![e.other.clone()]);
    // The other chat's row was never drained and ages out like any early row.
    ok(
        &mut e.b,
        "mark_read",
        json!({"contact":"x"}),
        T0 + 3_600_001,
    );
    assert!(early(&e.b).is_empty());
}

#[test]
fn two_early_pieces_then_the_manifest_then_three_late_ones() {
    let mut e = pieces_first("drain-mixed", 2);
    let out = must_deliver(&mut e.b, &e.sent.manifest, T0);
    assert!(out["data"]["flare_new"].is_null());
    assert_eq!(early(&e.b), vec![e.other.clone()]);
    for p in &e.sent.pieces[2..4] {
        must_deliver(&mut e.b, p, T0);
    }
    assert!(!served(&mut e.b, &e.m, T0));
    let out = must_deliver(&mut e.b, &e.sent.pieces[4], T0);
    assert_eq!(out["data"]["flare_new"], json!([e.m.hex()]));
    assert!(served(&mut e.b, &e.m, T0));
}

#[test]
fn a_restart_after_the_drain_published_but_before_the_snapshot_drains_the_same_rows_again() {
    let mut e = pieces_first("drain-crash", 5);
    e.b.hooks.crash = Some("publish".into());
    assert_eq!(deliver(&mut e.b, &e.sent.manifest, T0)["ok"], false);
    assert!(e.b.hooks.crash.is_none(), "the drain did not publish");
    let mut b = reopen(e.b, &e.d, "f0", T0);
    assert_gone(&b, &e.d, "f0");
    assert_eq!(early(&b).len(), 6);
    // Only the manifest comes again: no piece event completes the flare.
    let out = must_deliver(&mut b, &e.sent.manifest, T0);
    assert_eq!(out["data"]["flare_new"], json!([e.m.hex()]));
    assert!(served(&mut b, &e.m, T0));
    assert_eq!(early(&b), vec![e.other]);
}

/// After a failed admission: nothing acknowledged, nothing left, all five early rows kept, and the
/// same manifest packet then finishes the flare from them.
fn retried_cleanly(e: &mut Early) {
    assert_eq!(accepted(&e.b, &e.m), vec![(2, 0); 5]);
    assert!(record(&e.b, &e.from, &e.m).is_null());
    assert_eq!(early(&e.b).len(), 6);
    assert_gone(&e.b, &e.d, "f0");
    let out = must_deliver(&mut e.b, &e.sent.manifest, T0);
    assert_eq!(out["data"]["duplicate"], false);
    assert_eq!(out["data"]["flare_new"], json!([e.m.hex()]));
    assert!(served(&mut e.b, &e.m, T0));
    assert_eq!(e.b.store.charged_total(), e.m.encrypted.len() as u64);
    assert_eq!(files(&e.d, "f0").len(), 1);
    assert_eq!(early(&e.b), vec![e.other.clone()]);
}

#[test]
fn a_storage_error_on_the_third_drained_piece_leaves_every_early_row() {
    let mut e = pieces_first("drain-third", 5);
    e.b.hooks.on_point = Some(("range", 2, Box::new(|_| Err(anyhow!("disk error")))));
    assert_eq!(deliver(&mut e.b, &e.sent.manifest, T0)["ok"], false);
    assert!(e.b.hooks.on_point.is_none(), "three pieces were written");
    retried_cleanly(&mut e);
}

#[test]
fn a_snapshot_that_fails_after_publication_leaves_every_early_row() {
    let mut e = pieces_first("drain-snapshot", 5);
    fail_snapshot(&e.b, true);
    assert_eq!(deliver(&mut e.b, &e.sent.manifest, T0)["ok"], false);
    fail_snapshot(&e.b, false);
    assert!(e.b.hooks.seen.iter().any(|p| p == "publish"));
    retried_cleanly(&mut e);
}

#[test]
fn a_write_error_is_told_apart_from_a_dropped_piece_and_a_failed_whole_file() {
    let (_d, mut a, mut b) = duo("results");
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let write = |b: &mut Vault, m: &Media, chat: &str, n: usize| {
        let p = &m.pieces()[n];
        b.write_flare_piece(chat, &m.id, p.offset.into(), p.total.into(), &p.bytes)
    };

    let m = Media::clip(1);
    let sent = send_flare(&mut a, &b, &to, &m, T0);
    must_deliver(&mut b, &sent.manifest, T0);
    assert_eq!(
        write(&mut b, &m, "not-the-sender", 0).unwrap(),
        PieceResult::Dropped
    );
    assert_eq!(write(&mut b, &m, &from, 0).unwrap(), PieceResult::Written);
    b.hooks.on_point = Some(("range", 0, Box::new(|_| Err(anyhow!("disk error")))));
    assert!(matches!(
        write(&mut b, &m, &from, 1),
        Err((Stage::Range, _))
    ));
    for n in 2..4 {
        assert_eq!(write(&mut b, &m, &from, n).unwrap(), PieceResult::Written);
    }
    crate::attachments::fail_rename(true);
    let failed = write(&mut b, &m, &from, 4);
    crate::attachments::fail_rename(false);
    assert!(matches!(failed, Err((Stage::Publish, _))), "{failed:?}");

    // The same five pieces with one byte of the file wrong on the disk.
    let m = Media::clip(2);
    let sent = send_flare(&mut a, &b, &to, &m, T0 + 61_000);
    must_deliver(&mut b, &sent.manifest, T0 + 61_000);
    for n in 0..4 {
        assert_eq!(write(&mut b, &m, &from, n).unwrap(), PieceResult::Written);
    }
    let mut staged = fs::read(staging(&b, &m.id)).unwrap();
    staged[10] ^= 1;
    fs::write(staging(&b, &m.id), staged).unwrap();
    assert_eq!(
        write(&mut b, &m, &from, 4).unwrap(),
        PieceResult::WholeFileFailed
    );
    // The check ran before `Store::finish`, so the store neither reset nor deleted anything.
    assert_eq!(b.store.state(&m.id), Some(crate::attachments::RECEIVING));
}

#[test]
fn a_drain_that_completes_a_bad_file_refuses_the_flare_and_purges_that_chat_only() {
    let mut e = pieces_first("drain-bad", 5);
    let key = early(&e.b)
        .into_iter()
        .find(|k| k.ends_with(".0") && !k.contains("someone-else"))
        .unwrap();
    let mut held = e.b.meta_get(&key).unwrap();
    held[10] ^= 1;
    e.b.store
        .conn
        .execute(
            "UPDATE meta SET bval = ?2 WHERE key = ?1",
            params![key, held],
        )
        .unwrap();
    let out = must_deliver(&mut e.b, &e.sent.manifest, T0);
    assert!(out["data"]["flare_new"].is_null());
    assert_eq!(record(&e.b, &e.from, &e.m)["state"], "refused");
    assert_eq!(early(&e.b), vec![e.other.clone()]);
    assert_gone(&e.b, &e.d, "f0");
}

#[test]
fn an_admission_at_or_past_the_local_expiry_is_refused_and_purges_that_chat_only() {
    let mut e = pieces_first("drain-expired", 3);
    let posted = T0 / 1000;
    let event = json!({"contact":e.from,"id":e.m.hex(),"manifest":bytes::encode(&e.m.manifest),
        "flare":{"posted":posted,"expires":T0 + DAY}});
    let out = e.b.admit_flare(&event, T0 + DAY).unwrap();
    assert!(matches!(out, super::flare::Admission::Refused));
    assert_eq!(early(&e.b), vec![e.other.clone()]);
    assert_gone(&e.b, &e.d, "f0");
}

/// The manifest is refused for a reason made by `refuse`; the chat's early rows must go and no
/// other chat's.
fn a_refusal_purges(name: &str, refuse: impl FnOnce(&mut Vault, &str)) {
    let mut e = pieces_first(name, 2);
    refuse(&mut e.b, &e.from);
    let out = must_deliver(&mut e.b, &e.sent.manifest, T0);
    assert!(out["data"]["flare_new"].is_null());
    assert_eq!(record(&e.b, &e.from, &e.m)["state"], "refused");
    assert_eq!(count(&e.b, "flare_items WHERE state = 1"), 0);
    assert_eq!(early(&e.b), vec![e.other.clone()]);
    // The remaining pieces are caught by the record and never reach the early store.
    must_deliver(&mut e.b, &e.sent.pieces[2], T0);
    assert_eq!(early(&e.b), vec![e.other.clone()]);
    let _ = (e.a, e.d);
}

#[test]
fn a_manifest_refused_for_no_room_purges_that_chats_early_rows_only() {
    a_refusal_purges("refuse-room", |b, _| b.store.limit = 1_000);
}

#[test]
fn a_manifest_refused_with_flare_off_purges_that_chats_early_rows_only() {
    a_refusal_purges("refuse-off", |b, _| {
        ok(b, "flare_policy", json!({"allowed":false}), T0);
    });
}

#[test]
fn a_manifest_refused_at_the_cap_purges_that_chats_early_rows_only() {
    a_refusal_purges("refuse-cap", |b, _| {
        // 64 flares already held from other people.
        edit_snapshot(b, |s| {
            for n in 0..64 {
                s["flares"]["records"][format!("{n:032x}:other-{n}")] = json!({
                    "contact":format!("other-{n}"),"attachment":format!("{n:032x}"),
                    "state":"live","posted":T0,"local":T0 + DAY,"wire":T0 + DAY});
            }
        });
    });
}

#[test]
fn a_replayed_piece_makes_no_second_piece_event() {
    let mut e = pieces_first("replay", 1);
    let out = must_deliver(&mut e.b, &e.sent.pieces[0], T0 + 20_000);
    assert_eq!(out["data"]["duplicate"], true);
    assert!(out["data"]["attachment"].is_null());
    assert_eq!(early(&e.b).len(), 2);
}

// ------------------------------------------------------------------- the whole path (6.3.3)

#[test]
fn one_prepared_flare_reaches_two_friends_and_never_takes_the_ordinary_path() {
    let mut w = world("path", 2);
    let plain = Media::photo(1, 90_000).plain;
    let flare = ok(
        &mut w.a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":bytes::encode(&plain)}),
        T0,
    )["data"]["flare"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
    assert_eq!(count(&w.a, "attachments"), 1, "one prepared file for all");
    // Newest first, so for each friend some pieces arrive before the manifest and some after.
    let all = packets(&mut w.a, T0);
    assert_eq!(all.len(), 6);
    for f in &mut w.friends {
        // Each takes only what is addressed to it.
        for p in all.iter().rev() {
            let _ = deliver(f, p, T0);
        }
    }
    let id = id_of(&flare).unwrap();
    for f in &w.friends {
        assert_eq!(state_of(f, &id), Some(ITEM_LIVE));
        assert_eq!(f.store.state(&id), Some(PUBLISHED));
        assert_eq!(f.hooks.flare_admissions, 1);
        assert_eq!(f.hooks.ordinary_manifests, 0, "apply_event took a flare");
        assert_eq!(f.hooks.ordinary_writes, 0, "write_piece took a flare");
    }
    let mut b = reopen(w.friends.remove(0), &w.d, "f0", T0);
    for op in ["flare_media", "attachment_get"] {
        let got = ok(&mut b, op, json!({"id":flare}), T0);
        assert_eq!(
            bytes::decode(got["data"]["bytes"].as_str().unwrap(), 300_000).unwrap(),
            plain,
            "{op}"
        );
    }
    // The ordinary control, whose first piece comes early, goes as before.
    let m = Media::file(2, 90_000);
    let to = contact(&mut w.a, "Friend 0");
    let sent = send_ordinary(&mut w.a, &b, &to, &m, T0);
    must_deliver(&mut b, &sent.pieces[0], T0);
    must_deliver(&mut b, &sent.manifest, T0);
    must_deliver(&mut b, &sent.pieces[1], T0);
    assert!(fetched(&mut b, &m, T0));
    assert_eq!(b.hooks.flare_admissions, 0);
    assert_eq!(b.hooks.ordinary_manifests, 1);
    assert!(b.hooks.ordinary_writes >= 2);
}

// ------------------------------------------------------------------- ID collisions (6.3.15)

#[test]
fn a_flare_reusing_an_ordinary_id_is_acknowledged_and_changes_nothing() {
    let (d, mut a, mut b) = duo("collide-after");
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let file = Media::file(7, 200_000);
    let ordinary = send_ordinary(&mut a, &b, &to, &file, T0);
    let flare = send_flare(&mut a, &b, &to, &Media::photo(7, 30_000), T0);
    must_deliver(&mut b, &ordinary.manifest, T0);
    let mut b = reopen(b, &d, "f0", T0);
    must_deliver(&mut b, &ordinary.pieces[0], T0);
    let mut b = reopen(b, &d, "f0", T0);
    let charged = b.store.charged_total();
    let mesh = count(&b, "outbox");
    let internet = count(&b, "outbox_internet");
    let out = must_deliver(&mut b, &flare.manifest, T0);
    assert!(out["data"]["attachment"].is_null());
    assert_eq!(count(&b, "outbox"), mesh);
    assert_eq!(count(&b, "outbox_internet"), internet + 1);
    assert_eq!(accepted(&b, &file), vec![(0, 0), (0, 0), (1, 1)]);
    assert!(record(&b, &from, &file).is_null());
    assert_eq!(count(&b, "flare_items"), 0);
    assert_eq!(b.store.charged_total(), charged);
    let mut b = reopen(b, &d, "f0", T0);
    for p in &ordinary.pieces[1..] {
        must_deliver(&mut b, p, T0);
    }
    assert!(fetched(&mut b, &file, T0));
    assert_eq!(b.store.charged_total(), charged);
    assert_eq!(files(&d, "f0").len(), 1);
}

#[test]
fn a_flare_that_came_first_wins_over_an_ordinary_manifest_with_its_id() {
    let (d, mut a, mut b) = duo("collide-before");
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let photo = Media::photo(7, 30_000);
    let flare = send_flare(&mut a, &b, &to, &photo, T0);
    let file = Media::file(7, 90_000);
    let ordinary = send_ordinary(&mut a, &b, &to, &file, T0);
    for p in flare.all() {
        must_deliver(&mut b, &p, T0);
    }
    let mut b = reopen(b, &d, "f0", T0);
    let messages = snapshot(&b)["messages"].as_array().unwrap().len();
    let before = record(&b, &from, &photo);
    let out = must_deliver(&mut b, &ordinary.manifest, T0);
    assert!(out["data"]["attachment"].is_null());
    assert_eq!(snapshot(&b)["messages"].as_array().unwrap().len(), messages);
    assert_eq!(record(&b, &from, &photo), before);
    for p in &ordinary.pieces {
        must_deliver(&mut b, p, T0);
    }
    assert!(served(&mut b, &photo, T0));
    assert_eq!(count(&b, "attachments"), 1);
    assert!(early(&b).is_empty());
}

/// Three phones with `a` as the receiver: X and Y are its friends.
fn receiver(name: &str) -> (World, String, String, String, String) {
    let mut w = world(name, 2);
    let x = contact(&mut w.a, "Friend 0");
    let y = contact(&mut w.a, "Friend 1");
    let to_a_from_x = contact(&mut w.friends[0], "Alice");
    let to_a_from_y = contact(&mut w.friends[1], "Alice");
    (w, x, y, to_a_from_x, to_a_from_y)
}

#[test]
fn another_friend_reusing_an_ordinary_id_is_refused_and_leaves_it_alone() {
    let (mut w, x, y, from_x, from_y) = receiver("collide-other");
    let file = Media::file(7, 200_000);
    let ordinary = send_ordinary(&mut w.friends[0], &w.a, &from_x, &file, T0);
    let flare = send_flare(
        &mut w.friends[1],
        &w.a,
        &from_y,
        &Media::photo(7, 90_000),
        T0,
    );
    must_deliver(&mut w.a, &ordinary.manifest, T0);
    must_deliver(&mut w.a, &ordinary.pieces[0], T0);
    let charged = w.a.store.charged_total();

    // A snapshot that fails changes nothing.
    fail_snapshot(&w.a, true);
    assert_eq!(deliver(&mut w.a, &flare.manifest, T0)["ok"], false);
    fail_snapshot(&w.a, false);
    assert_eq!(count(&w.a, "attachments"), 1);
    assert_eq!(w.a.store.charged_total(), charged);

    must_deliver(&mut w.a, &flare.manifest, T0);
    assert!(!w.a.hooks.seen.iter().any(|p| p == "intent"));
    assert_eq!(record(&w.a, &y, &file)["state"], "refused");
    assert!(record(&w.a, &x, &file).is_null());
    assert_eq!(count(&w.a, "flare_items"), 0);
    assert_eq!(w.a.store.charged_total(), charged);
    let mut a = reopen(w.a, &w.d, "a", T0);
    for p in &flare.pieces {
        must_deliver(&mut a, p, T0);
    }
    assert!(early(&a).is_empty(), "Y's pieces are dropped");
    for p in &ordinary.pieces[1..] {
        must_deliver(&mut a, p, T0);
    }
    assert!(fetched(&mut a, &file, T0));
    assert_eq!(a.store.charged_total(), charged);
}

/// The engine's index entry has expired but the attachment is still held: the vault's own lookup
/// decides.
#[test]
fn with_the_index_expired_the_vaults_lookup_still_finds_the_collision() {
    let (mut w, x, y, from_x, from_y) = receiver("collide-expired");
    let file = Media::file(7, 90_000);
    let ordinary = send_ordinary(&mut w.friends[0], &w.a, &from_x, &file, T0);
    must_deliver(&mut w.a, &ordinary.manifest, T0);
    must_deliver(&mut w.a, &ordinary.pieces[0], T0);
    let later = T0 + DAY + 3_600_000;
    let photo = Media::photo(7, 30_000);
    let from_same = send_flare(&mut w.friends[0], &w.a, &from_x, &photo, later);
    let from_other = send_flare(&mut w.friends[1], &w.a, &from_y, &photo, later);
    let charged = w.a.store.charged_total();

    let out = must_deliver(&mut w.a, &from_same.manifest, later);
    assert!(out["data"]["flare_new"].is_null());
    assert_eq!(w.a.hooks.flare_admissions, 1, "the vault was asked");
    assert!(record(&w.a, &x, &file).is_null());
    assert_eq!(
        snapshot(&w.a)["flares"]["index"][format!("{}:{x}", file.hex())][0],
        0
    );
    assert_eq!(accepted(&w.a, &file), vec![(1, 1)]);

    must_deliver(&mut w.a, &from_other.manifest, later);
    assert_eq!(record(&w.a, &y, &file)["state"], "refused");

    assert!(!w.a.hooks.seen.iter().any(|p| p == "intent"));
    assert_eq!(count(&w.a, "flare_items"), 0);
    assert_eq!(count(&w.a, "attachments"), 1);
    assert_eq!(w.a.store.charged_total(), charged);
}

/// A published ordinary attachment, and the same ID in a flare from its own sender.
#[test]
fn a_published_ordinary_attachment_survives_a_flare_with_its_id() {
    let (d, mut a, mut b) = duo("collide-published");
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    let file = Media::file(7, 90_000);
    let ordinary = send_ordinary(&mut a, &b, &to, &file, T0);
    let flare = send_flare(&mut a, &b, &to, &Media::photo(7, 30_000), T0);
    for p in ordinary.all() {
        must_deliver(&mut b, &p, T0);
    }
    // As if the index entry had expired.
    edit_snapshot(&mut b, |s| s["flares"]["index"] = json!({}));
    let held = files(&d, "f0");
    must_deliver(&mut b, &flare.manifest, T0);
    assert!(!b.hooks.seen.iter().any(|p| p == "intent"));
    assert!(record(&b, &from, &file).is_null());
    assert_eq!(files(&d, "f0"), held);
    assert!(fetched(&mut b, &file, T0));
}

// ------------------------------------------------------------------- the ninth from one friend

/// B holding eight flares from A (photos 11 to 18, oldest first) and A's ninth, not delivered.
struct Ninth {
    d: std::path::PathBuf,
    a: Vault,
    b: Vault,
    to: String,
    from: String,
    ninth: Media,
    sent: Sent,
}

/// The first `whole` of the eight are complete; of the rest only the manifest has arrived.
fn eight(name: &str, ninth: Media, whole: u8) -> Ninth {
    let (d, mut a, mut b) = duo(name);
    let to = contact(&mut a, "Friend 0");
    let from = contact(&mut b, "Alice");
    for n in 1..=8u8 {
        let now = T0 + u64::from(n) * 1_000;
        let sent = send_flare(&mut a, &b, &to, &Media::photo(10 + n, 500), now);
        if n <= whole {
            settle(&mut a, &mut b, now);
        } else {
            must_deliver(&mut b, &sent.manifest, now);
        }
    }
    let sent = send_flare(&mut a, &b, &to, &ninth, T0 + 9_000);
    Ninth {
        d,
        a,
        b,
        to,
        from,
        ninth,
        sent,
    }
}

const LATER: u64 = T0 + 10_000;

fn oldest() -> Media {
    Media::photo(11, 500)
}

fn states(v: &Vault, state: &str) -> usize {
    snapshot(v)["flares"]["records"]
        .as_object()
        .unwrap()
        .values()
        .filter(|r| r["state"] == state)
        .count()
}

/// What B holds of the eight: live records, live rows, store rows, files and the charge.
fn holding(e: &Ninth) -> (usize, i64, i64, usize, u64) {
    (
        states(&e.b, "live"),
        count(&e.b, "flare_items WHERE state = 1"),
        count(&e.b, "attachments"),
        files(&e.d, "f0").len(),
        e.b.store.charged_total(),
    )
}

fn oldest_is_held(e: &mut Ninth) {
    assert_eq!(record(&e.b, &e.from, &oldest())["state"], "live");
    assert_eq!(state_of(&e.b, &oldest().id), Some(ITEM_LIVE));
    assert!(served(&mut e.b, &oldest(), LATER));
}

fn oldest_is_gone(e: &mut Ninth) {
    assert_eq!(record(&e.b, &e.from, &oldest())["state"], "deleted");
    assert_eq!(state_of(&e.b, &oldest().id), None);
    assert!(e.b.attachment_owner(&oldest().id).unwrap().is_none());
    assert!(!served(&mut e.b, &oldest(), LATER));
}

/// The manifest is acknowledged and refused, and not one thing of the eight has changed.
fn refused_and_nothing_lost(e: &mut Ninth) {
    let before = holding(e);
    assert_eq!(before.0, 8);
    let out = must_deliver(&mut e.b, &e.sent.manifest, LATER);
    assert!(out["data"]["flare_gone"].is_null(), "{out}");
    assert!(out["data"]["flare_delete"].is_null(), "{out}");
    assert_eq!(record(&e.b, &e.from, &e.ninth)["state"], "refused");
    assert_eq!(holding(e), before);
    assert_eq!(states(&e.b, "deleted"), 0);
    oldest_is_held(e);
}

#[test]
fn an_admitted_ninth_takes_the_place_of_the_oldest() {
    let mut e = eight("ninth-admitted", Media::photo(30, 500), 8);
    let out = must_deliver(&mut e.b, &e.sent.manifest, LATER);
    assert_eq!(out["data"]["flare_gone"], json!([oldest().hex()]), "{out}");
    assert_eq!(states(&e.b, "live"), 8);
    assert_eq!(count(&e.b, "flare_items WHERE state = 1"), 8);
    assert_eq!(count(&e.b, "attachments"), 8);
    oldest_is_gone(&mut e);
}

#[test]
fn a_ninth_refused_for_the_byte_share_costs_nothing() {
    let mut e = eight("ninth-bytes", Media::photo(30, 500), 8);
    // A quarter of this is exactly what the eight take up.
    e.b.store.limit = e.b.store.charged_total() * 4;
    refused_and_nothing_lost(&mut e);
}

#[test]
fn a_ninth_refused_for_no_flare_slot_costs_nothing() {
    // Four of the eight are still receiving: all of this friend's share.
    let mut e = eight("ninth-slots", Media::photo(30, 500), 4);
    refused_and_nothing_lost(&mut e);
}

#[test]
fn a_ninth_the_store_refuses_costs_nothing() {
    let mut e = eight("ninth-store", Media::photo(30, 500), 8);
    // Eight unfinished ordinary files from the same friend: the store has no slot in this chat.
    for n in 0..8u8 {
        let file = Media::file(50 + n, 100);
        let sent = send_ordinary(&mut e.a, &e.b, &e.to, &file, T0 + 9_500);
        must_deliver(&mut e.b, &sent.manifest, T0 + 9_500);
    }
    refused_and_nothing_lost(&mut e);
}

#[test]
fn a_ninth_whose_early_piece_is_bad_costs_nothing() {
    let mut e = eight("ninth-bad", Media::photo(30, 500), 8);
    must_deliver(&mut e.b, &e.sent.pieces[0], LATER);
    let key = early(&e.b).remove(0);
    let mut row = e.b.meta_get(&key).unwrap();
    row[10] ^= 1;
    e.b.store
        .conn
        .execute(
            "UPDATE meta SET bval = ?2 WHERE key = ?1",
            params![key, row],
        )
        .unwrap();
    refused_and_nothing_lost(&mut e);
}

#[test]
fn a_ninth_that_cannot_be_committed_costs_nothing_and_a_resend_replaces_the_oldest() {
    let mut e = eight("ninth-snapshot", Media::photo(30, 500), 8);
    let before = holding(&e);
    fail_snapshot(&e.b, true);
    let out = deliver(&mut e.b, &e.sent.manifest, LATER);
    assert_eq!(out["ok"], false, "{out}");
    fail_snapshot(&e.b, false);
    assert_eq!(holding(&e), before);
    oldest_is_held(&mut e);
    let out = must_deliver(&mut e.b, &e.sent.manifest, LATER);
    assert_eq!(out["data"]["flare_gone"], json!([oldest().hex()]), "{out}");
    assert_eq!(states(&e.b, "live"), 8);
    oldest_is_gone(&mut e);
}

#[test]
fn a_crash_between_the_ninths_admission_and_the_eviction_never_leaves_nine_or_loses_one() {
    for (point, committed) in [
        ("intent", false),
        ("admit", false),
        ("range0", false),
        ("committed", true),
        ("cleanup_marked", true),
        ("cleanup_deleted", true),
    ] {
        let mut e = eight(&format!("ninth-crash-{point}"), Media::photo(30, 500), 8);
        if point == "range0" {
            must_deliver(&mut e.b, &e.sent.pieces[0], LATER);
        }
        e.b.hooks.crash = Some(point.into());
        let out = deliver(&mut e.b, &e.sent.manifest, LATER);
        assert_eq!(out["ok"], false, "{point}: {out}");
        assert!(e.b.hooks.crash.is_none(), "{point} was not reached");
        e.b = reopen(e.b, &e.d, "f0", LATER);
        assert_eq!(states(&e.b, "live"), 8, "{point}");
        assert_eq!(count(&e.b, "flare_items"), 8, "{point}");
        assert_eq!(count(&e.b, "attachments"), 8, "{point}");
        if committed {
            oldest_is_gone(&mut e);
            assert_eq!(record(&e.b, &e.from, &e.ninth)["state"], "live", "{point}");
            assert_eq!(state_of(&e.b, &e.ninth.id), Some(ITEM_LIVE), "{point}");
        } else {
            oldest_is_held(&mut e);
            assert!(record(&e.b, &e.from, &e.ninth).is_null(), "{point}");
            assert_eq!(state_of(&e.b, &e.ninth.id), None, "{point}");
            // Never acknowledged, so it comes again.
            must_deliver(&mut e.b, &e.sent.manifest, LATER);
            assert_eq!(states(&e.b, "live"), 8, "{point}");
            oldest_is_gone(&mut e);
        }
    }
}
