//! Sending one flare to several real friends (6.3.7). The cases that need 64 friends are in the
//! engine's own tests (`src/engine/flare/limit_tests.rs`), on synthetic state.
use super::flare_support::*;
use super::*;

fn post(a: &mut Vault, id: u8, now: u64) -> Value {
    let data = bytes::encode(&Media::photo(id, 90_000).plain);
    run(
        a,
        "flare_post",
        json!({"kind":1,"mime":"image/webp","data":data}),
        now,
    )
}

fn posted(a: &mut Vault, id: u8, now: u64) -> String {
    let out = post(a, id, now);
    assert_eq!(out["ok"], true, "{out}");
    out["data"]["flare"].as_str().unwrap().to_owned()
}

fn job(a: &Vault, flare: &str) -> Value {
    snapshot(a)["flares"]["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["flare"] == flare)
        .cloned()
        .unwrap_or(Value::Null)
}

fn fans(a: &Vault, flare: &str) -> Vec<String> {
    job(a, flare)["friends"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["fan"].as_str().unwrap().to_owned())
        .collect()
}

fn contacts(a: &Vault, flare: &str) -> Vec<String> {
    job(a, flare)["friends"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["contact"].as_str().unwrap().to_owned())
        .collect()
}

/// The manifest and pieces of the poster's own copy, as `flare_pump` hands them to `flare_send`.
fn send_args(a: &Vault, flare: &str, to: &str) -> Value {
    let id = id_of(flare).unwrap();
    let manifest = a.store.manifest(&id).unwrap();
    let encrypted = a.store.read_published(&id).unwrap();
    let pieces: Vec<String> = encrypted
        .chunks(PIECE_MAX_BYTES)
        .enumerate()
        .map(|(n, chunk)| {
            bytes::encode(
                &Piece {
                    id,
                    offset: (n * PIECE_MAX_BYTES) as u32,
                    total: encrypted.len() as u32,
                    bytes: chunk.to_vec(),
                }
                .encode(),
            )
        })
        .collect();
    json!({"flare":flare,"contact":to,"manifest":bytes::encode(&manifest),"pieces":pieces})
}

/// (own flare rows live, store rows, files, bytes charged).
fn own_copy(w: &World) -> (i64, i64, usize, u64) {
    (
        count(&w.a, "flare_items WHERE own = 1 AND state = 1"),
        count(&w.a, "attachments"),
        files(&w.d, "a").len(),
        w.a.store.charged_total(),
    )
}

fn deliver_all(w: &mut World, now: u64) {
    for f in &mut w.friends {
        settle(&mut w.a, f, now);
    }
}

fn reopen_a(mut w: World, now: u64) -> World {
    w.a = reopen(w.a, &w.d, "a", now);
    w
}

#[test]
fn one_friend_failing_is_skipped_while_the_others_are_sent_from_the_same_file() {
    let mut w = world("one-fails", 3);
    let flare = posted(&mut w.a, 1, T0);
    let kept = own_copy(&w);
    let friends = contacts(&w.a, &flare);
    // Friend A succeeds.
    let args = send_args(&w.a, &flare, &friends[0]);
    assert_eq!(
        w.a.step("flare_send", &args, T0).unwrap().0["result"],
        "queued"
    );
    // Friend B's send fails for good: its pieces do not cover the file.
    let mut bad = send_args(&w.a, &flare, &friends[1]);
    bad["pieces"].as_array_mut().unwrap().pop();
    let rows = count(&w.a, "outbox_internet");
    let out = w.a.step("flare_send", &bad, T0).unwrap().0;
    assert_eq!(out["result"], "skipped", "{out}");
    assert_eq!(
        count(&w.a, "outbox_internet"),
        rows,
        "no row of B's is left"
    );
    assert_eq!(fans(&w.a, &flare), ["inflight", "skipped", "waiting"]);
    assert_eq!(own_copy(&w), kept);
    // Friend C is sent after a restart, from the same file.
    let mut w = reopen_a(w, T0);
    assert!(
        !w.a.hooks.seen.iter().any(|p| p.starts_with("cleanup")),
        "{:?}",
        w.a.hooks.seen
    );
    ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
    deliver_all(&mut w, T0);
    ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
    assert_eq!(fans(&w.a, &flare), ["done", "skipped", "done"]);
    assert_eq!(own_copy(&w), kept);
    let id = id_of(&flare).unwrap();
    let holding = w
        .friends
        .iter()
        .filter(|f| f.item_row(&id).unwrap().is_some())
        .count();
    assert_eq!(holding, 2);
    // The poster still sees the own copy, also after the switch goes off and on.
    ok(
        &mut w.a,
        "flare_policy",
        json!({"allowed":false,"hide_held":true}),
        T0,
    );
    ok(
        &mut w.a,
        "flare_policy",
        json!({"allowed":true,"show_again":true}),
        T0,
    );
    ok(&mut w.a, "flare_media", json!({"id":flare}), T0);
    assert!(!w.a.hooks.seen.iter().any(|p| p == "cleanup_marked"));
}

#[test]
fn a_friend_whose_read_of_the_file_fails_is_skipped_and_nothing_is_cleaned_up() {
    let mut w = world("read-fails", 2);
    let flare = posted(&mut w.a, 1, T0);
    let friends = contacts(&w.a, &flare);
    let kept = own_copy(&w);
    let args = json!({"flare":flare,"contact":friends[0],"fail":"the file has gone"});
    assert_eq!(
        w.a.step("flare_send", &args, T0).unwrap().0["result"],
        "skipped"
    );
    assert_eq!(fans(&w.a, &flare), ["skipped", "waiting"]);
    assert_eq!(own_copy(&w), kept);
    assert!(!w.a.hooks.seen.iter().any(|p| p == "cleanup_marked"));
}

/// Fills the engine's outbox with `n` ordinary data rows that have no row in the vault.
fn pad_outbox(a: &mut Vault, n: usize, kind: u8) {
    edit_snapshot(a, |s| {
        for i in 0..n {
            let mut key = [0u8; 48];
            key[..8].copy_from_slice(&(i as u64 + 1).to_be_bytes());
            key[8] = kind;
            s["outbox"][format!("pad-{kind}-{i}")] = json!({"contact":"pad",
                "key":bytes::encode(&key),"kind":kind,"expires":T0 + DAY,"created":T0,
                "last_sent":1,"attempts":1});
        }
    });
}

fn unpad(a: &mut Vault) {
    edit_snapshot(a, |s| {
        s["outbox"]
            .as_object_mut()
            .unwrap()
            .retain(|k, _| !k.starts_with("pad-"));
    });
}

#[test]
fn a_full_outbox_leaves_friends_waiting_until_rows_are_free() {
    // The 448 data rows, and the 512 rows in all.
    for (name, data, control) in [("data", 446, 0), ("outbox", 446, 64)] {
        let mut w = world(&format!("capacity-{name}"), 2);
        let flare = posted(&mut w.a, 1, T0);
        let kept = own_copy(&w);
        pad_outbox(&mut w.a, data, 1);
        pad_outbox(&mut w.a, control, 2);
        // Ordinary messages took the room between the turn and the send.
        let friends = contacts(&w.a, &flare);
        let args = send_args(&w.a, &flare, &friends[0]);
        let out = w.a.step("flare_send", &args, T0).unwrap().0;
        assert_eq!(out["result"], "capacity", "{name}");
        ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
        assert_eq!(fans(&w.a, &flare), ["waiting", "waiting"], "{name}");
        assert_eq!(count(&w.a, "outbox_internet"), 0, "staged rows went back");
        assert_eq!(own_copy(&w), kept);
        let mut w = reopen_a(w, T0);
        assert_eq!(fans(&w.a, &flare), ["waiting", "waiting"]);
        unpad(&mut w.a);
        ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
        assert_eq!(fans(&w.a, &flare), ["inflight", "inflight"]);
        deliver_all(&mut w, T0);
        ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
        assert_eq!(fans(&w.a, &flare), ["done", "done"]);
        assert!(!w.a.hooks.seen.iter().any(|p| p == "cleanup_marked"));
    }
}

/// Fills the history to 512 delivered messages.
fn fill_history(v: &mut Vault, to: &str) {
    ok(v, "send", json!({"contact":to,"text":"hello"}), T0);
    edit_snapshot(v, |s| {
        s["outbox"] = json!({});
        let mut one = s["messages"][0].clone();
        one["receipt_at"] = json!(T0);
        let list: Vec<Value> = (0..512)
            .map(|i| {
                let mut m = one.clone();
                m["id"] = json!(format!("{i:032x}"));
                m["ui_id"] = json!(i + 1);
                m
            })
            .collect();
        s["messages"] = json!(list);
        s["next_ui"] = json!(513);
    });
}

#[test]
fn a_full_history_neither_stops_nor_delays_a_flare() {
    let mut w = world("history", 2);
    let to = contact(&mut w.a, "Friend 0");
    fill_history(&mut w.a, &to);
    let back = contact(&mut w.friends[0], "Alice");
    fill_history(&mut w.friends[0], &back);
    let flare = posted(&mut w.a, 1, T0);
    ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
    deliver_all(&mut w, T0);
    ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
    assert_eq!(fans(&w.a, &flare), ["done", "done"]);
    assert_eq!(snapshot(&w.a)["messages"].as_array().unwrap().len(), 512);
    assert_eq!(
        snapshot(&w.friends[0])["messages"]
            .as_array()
            .unwrap()
            .len(),
        512
    );
    ok(&mut w.friends[0], "flare_media", json!({"id":flare}), T0);

    // An early piece and an ordinary attachment are still refused by the old check.
    let to = contact(&mut w.a, "Friend 0");
    let early_one = send_flare(&mut w.a, &w.friends[0], &to, &Media::photo(9, 500), T0);
    assert!(turned_away(&mut w.friends[0], &early_one.pieces[0], T0));
    let before = count(&w.friends[0], "attachments");
    let manifest = bytes::encode(&Media::file(8, 500).manifest);
    let piece = bytes::encode(&Media::file(8, 500).pieces()[0].encode());
    // A's own history is full, so it cannot send one; take the message out to make the packets.
    edit_snapshot(&mut w.a, |s| s["messages"] = json!([]));
    let old: Vec<String> = packets(&mut w.a, T0).into_iter().map(|p| p.key).collect();
    w.a.step(
        "send_attachment",
        &json!({"contact":to,"manifest":manifest,"pieces":[piece]}),
        T0,
    )
    .unwrap();
    let new: Vec<Packet> = packets(&mut w.a, T0)
        .into_iter()
        .filter(|p| !old.contains(&p.key))
        .collect();
    assert_eq!(new.len(), 2);
    for p in new {
        assert!(turned_away(&mut w.friends[0], &p, T0));
    }
    assert_eq!(count(&w.friends[0], "attachments"), before);
}

#[test]
fn every_envelope_expires_a_day_after_posting_even_for_a_friend_queued_late() {
    let mut w = world("expiry-late", 2);
    let flare = posted(&mut w.a, 1, T0 + 750);
    let friends = contacts(&w.a, &flare);
    let args = send_args(&w.a, &flare, &friends[0]);
    w.a.step("flare_send", &args, T0 + 750).unwrap();
    let args = send_args(&w.a, &flare, &friends[1]);
    let late = T0 + 7_000_000;
    w.a.step("flare_send", &args, late).unwrap();
    let all = packets(&mut w.a, late);
    assert_eq!(all.len(), 6);
    for p in all {
        let raw = bytes::decode(&p.bytes, 65_536).unwrap();
        let header = Envelope::decode(&raw).unwrap();
        // `posted` is kept to the whole second.
        assert_eq!(header.header().expires_ms, T0 + DAY);
    }
}

#[test]
fn a_friend_reached_at_the_expiry_is_skipped() {
    let mut w = world("expiry-skip", 2);
    let flare = posted(&mut w.a, 1, T0);
    let friends = contacts(&w.a, &flare);
    let args = send_args(&w.a, &flare, &friends[0]);
    // At the expiry the job itself has gone.
    assert!(w.a.step("flare_send", &args, T0 + DAY).is_err());
    let out = ok(&mut w.a, "flare_pump", json!({"internet":true}), T0 + DAY);
    assert_eq!(out["data"]["sent"], 0);
    assert_eq!(count(&w.a, "outbox_internet"), 0);
    assert_gone(&w.a, &w.d, "a");
}

#[test]
fn a_fifth_unfinished_job_is_refused() {
    let mut w = world("five", 1);
    let mut flares = Vec::new();
    for n in 0..4u8 {
        flares.push(posted(&mut w.a, n + 1, T0 + u64::from(n) * 60_000));
    }
    let now = T0 + 240_000;
    assert_eq!(post(&mut w.a, 5, now)["ok"], false);
    assert_eq!(count(&w.a, "attachments"), 4, "nothing was prepared");
    ok(&mut w.a, "flare_cancel", json!({"flare":flares[0]}), now);
    assert_eq!(post(&mut w.a, 5, now)["ok"], true);
}

#[test]
fn one_post_a_minute_is_exact() {
    let mut w = world("minute", 1);
    posted(&mut w.a, 1, T0);
    assert_eq!(post(&mut w.a, 2, T0 + 59_999)["ok"], false);
    posted(&mut w.a, 2, T0 + 60_000);
}

#[test]
fn cancelling_removes_only_the_rows_never_offered() {
    let mut w = world("cancel", 3);
    let flare = posted(&mut w.a, 1, T0);
    let friends = contacts(&w.a, &flare);
    let args = send_args(&w.a, &flare, &friends[0]);
    w.a.step("flare_send", &args, T0).unwrap();
    assert_eq!(packets(&mut w.a, T0).len(), 3);
    let args = send_args(&w.a, &flare, &friends[1]);
    w.a.step("flare_send", &args, T0).unwrap();
    assert_eq!(count(&w.a, "outbox_internet"), 6);
    ok(&mut w.a, "flare_cancel", json!({"flare":flare}), T0);
    assert_eq!(count(&w.a, "outbox_internet"), 3);
    assert_eq!(fans(&w.a, &flare), ["inflight", "skipped", "skipped"]);
    let out = ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
    assert_eq!(out["data"]["sent"], 0);
    // The own copy stays.
    ok(&mut w.a, "flare_media", json!({"id":flare}), T0);
}

#[test]
fn a_friend_is_given_up_after_ten_minutes_of_trying_and_not_before() {
    let mut w = world("ten", 1);
    let flare = posted(&mut w.a, 1, T0);
    ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
    packets(&mut w.a, T0);
    let mut now = T0;
    // Time with the internet setting off does not count.
    for _ in 0..30 {
        now += 30_000;
        ok(&mut w.a, "flare_pump", json!({"internet":false}), now);
    }
    for _ in 0..19 {
        now += 30_000;
        ok(&mut w.a, "flare_pump", json!({"internet":true}), now);
    }
    now += 29_999;
    ok(&mut w.a, "flare_pump", json!({"internet":true}), now);
    assert_eq!(fans(&w.a, &flare), ["inflight"]);
    ok(&mut w.a, "flare_pump", json!({"internet":true}), now + 1);
    assert_eq!(fans(&w.a, &flare), ["unconfirmed"]);
    assert_eq!(count(&w.a, "outbox_internet"), 0);
}

/// Removing a friend goes the same way as clearing history, for that friend only.
#[test]
fn removing_a_friend_drops_their_flares_and_their_place_in_every_job_only() {
    let mut w = world("retire", 3);
    let mine = posted(&mut w.a, 1, T0);
    // Friend 0 and Friend 1 by name, and where each comes in the job.
    let friends = [contact(&mut w.a, "Friend 0"), contact(&mut w.a, "Friend 1")];
    let at = contacts(&w.a, &mine)
        .iter()
        .position(|c| *c == friends[0])
        .unwrap();
    // Flares from the first two friends, both held by the poster.
    let theirs = [Media::photo(21, 500), Media::photo(22, 500)];
    for (i, m) in theirs.iter().enumerate() {
        let to = contact(&mut w.friends[i], "Alice");
        let sent = send_flare(&mut w.friends[i], &w.a, &to, m, T0);
        for p in sent.all() {
            must_deliver(&mut w.a, &p, T0);
        }
    }
    // The first friend's rows of the own post are queued and not yet confirmed.
    let args = send_args(&w.a, &mine, &friends[0]);
    assert_eq!(
        w.a.step("flare_send", &args, T0).unwrap().0["result"],
        "queued"
    );
    let kept = own_copy(&w);
    let out = ok(&mut w.a, "retire", json!({"contact":friends[0]}), T0);
    assert_eq!(out["data"]["flare_gone"], json!([theirs[0].hex()]), "{out}");
    assert!(!served(&mut w.a, &theirs[0], T0));
    assert!(served(&mut w.a, &theirs[1], T0));
    assert_eq!(record(&w.a, &friends[0], &theirs[0])["state"], "deleted");
    assert_eq!(record(&w.a, &friends[1], &theirs[1])["state"], "live");
    let mut expected = ["waiting"; 3];
    expected[at] = "skipped";
    assert_eq!(fans(&w.a, &mine), expected);
    assert!(
        snapshot(&w.a)["outbox"]
            .as_object()
            .unwrap()
            .values()
            .all(|r| r["contact"] != friends[0].as_str())
    );
    // The shared copy is untouched; one received flare's file and charge went.
    let after = own_copy(&w);
    assert_eq!(
        (after.0, after.1, after.2),
        (kept.0, kept.1 - 1, kept.2 - 1)
    );
    assert!(served_own(&mut w.a, &mine, T0));
    // And the job runs to its end for the others.
    ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
    for f in &mut w.friends[1..] {
        settle(&mut w.a, f, T0);
    }
    ok(&mut w.a, "flare_pump", json!({"internet":true}), T0);
    let mut expected = ["done"; 3];
    expected[at] = "skipped";
    assert_eq!(fans(&w.a, &mine), expected);
}

fn served_own(a: &mut Vault, flare: &str, now: u64) -> bool {
    run(a, "flare_media", json!({"id":flare}), now)["ok"] == true
}
