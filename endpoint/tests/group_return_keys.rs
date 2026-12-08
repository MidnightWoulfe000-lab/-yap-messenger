//! How long a returned phone keeps listening on its old fallback inbox, and who counts
//! (profile backup specification 10.3.4, version 1.6), through real engines. The old keys are not
//! stored: they are worked out from the signed log and the showings, so the tests below that need a
//! log discovery (a concurrent admission, a leave) hand the **log** events to the returned phone
//! directly, which is what a later resynchronisation would do. Everything about the return itself,
//! the answers, the pieces and the hand-overs, passes only as emitted envelopes.
mod common;
use common::flow::*;
use common::groups_kit::*;
use common::*;
use serde_json::json;
use yap_endpoint::backup::body::Body as Ybk;
use yap_endpoint::engine::Handover;
use yap_endpoint::{bytes, pieces::piece_label};
use yap_groups::{Body, Event, GroupId, JoinRequest};

fn label_of(key: &[u8; 32], sender: &[u8; 32], now: u64) -> [u8; 16] {
    piece_label(key, sender, yap_core::outer::hour_of(now))
}

fn key_of(p: &Phone) -> [u8; 32] {
    identity_of(p).key().0
}

fn decoded(body: &str) -> Ybk {
    Ybk::decode(&bytes::decode(body, 4_000_000).unwrap())
        .unwrap()
        .body
}

fn saved_key(body: &str) -> [u8; 32] {
    decoded(body).groups[0].own_fallback
}

fn gid_of(group: &str) -> GroupId {
    GroupId(bytes::decode(group, 16).unwrap().try_into().unwrap())
}

/// The old keys C2 holds and who is outstanding for each, as (key, sorted member hex).
fn old_keys(p: &Phone, group: &str) -> Vec<([u8; 32], Vec<String>)> {
    let mut v = p.state.group_old_keys(group);
    for (_, who) in v.iter_mut() {
        who.sort();
    }
    v.sort();
    v
}

struct World {
    a: Phone,
    b: Phone,
    c2: Phone,
    group: String,
    /// The fallback key the old phone's backup carried.
    k0: [u8; 32],
    body: String,
}

/// C returns on a new phone through A **only**. B stays out of reach (the "offline member" D of
/// the specification's trace), so B is outstanding for the old key.
async fn partitioned() -> World {
    let (mut a, mut b, mut c, group) = trio().await;
    let (mut c2, body) = restore_c(&mut c).await;
    let (hb,) = (member_hex_of(&b),);
    a.now = c2.now;
    b.now = c2.now;
    let k0 = saved_key(&body);
    rejoin_by_envelopes(&mut c2, &mut [&mut a], &group).await;
    for _ in 0..8 {
        if old_keys(&c2, &group) == vec![(k0, vec![hb.clone()])] {
            break;
        }
        round(&mut [&mut c2, &mut a]).await;
    }
    assert_eq!(
        old_keys(&c2, &group),
        vec![(k0, vec![hb])],
        "A has shown the return; B is outstanding for the old key"
    );
    World {
        a,
        b,
        c2,
        group,
        k0,
        body,
    }
}

/// Everyone has shown the return: no old key is held.
async fn settled() -> World {
    let (mut a, mut b, mut c, group) = trio().await;
    let (mut c2, body) = restore_c(&mut c).await;
    a.now = c2.now;
    b.now = c2.now;
    let k0 = saved_key(&body);
    rejoin_by_envelopes(&mut c2, &mut [&mut a, &mut b], &group).await;
    for _ in 0..8 {
        if old_keys(&c2, &group).is_empty() {
            break;
        }
        round(&mut [&mut c2, &mut a, &mut b]).await;
    }
    assert!(old_keys(&c2, &group).is_empty(), "everyone has shown");
    World {
        a,
        b,
        c2,
        group,
        k0,
        body,
    }
}

#[test]
fn the_old_key_is_kept_with_no_time_limit_and_the_day_eight_trace_works() {
    run(async {
        let mut w = partitioned().await;
        let (ha, hb, hc) = (
            member_hex_of(&w.a),
            member_hex_of(&w.b),
            member_hex_of(&w.c2),
        );
        let (kb, kc) = (key_of(&w.b), key_of(&w.c2));
        let _ = ha;
        // (a) Retention with no time limit: 8 days, 30 days and a year, with a restart at each.
        for secs in [8u64, 22, 335] {
            w.c2.now += secs * 86_400_000;
            w.c2.restart();
            w.c2.call("group_tick", json!({})).await.unwrap();
            assert_eq!(
                old_keys(&w.c2, &w.group),
                vec![(w.k0, vec![hb.clone()])],
                "still held after {secs} more days"
            );
        }
        w.b.now = w.c2.now;
        w.a.now = w.c2.now;
        let now = w.c2.now;
        // (c) Control: the fixed seven-day deletion makes the label unknown, so B's piece could
        // not be found, which is the stall of v1.4.
        let label = label_of(&w.k0, &kb, now);
        assert_eq!(
            w.c2.state.group_piece_label_owners(&label, now),
            vec![(w.group.clone(), hb.clone())],
            "B's piece under the old key is found by its label"
        );
        w.c2.state.debug_seven_day_deletion(true);
        assert!(w.c2.state.group_piece_label_owners(&label, now).is_empty());
        w.c2.state.debug_seven_day_deletion(false);
        // (b) The day-8 trace: B and C2 meet alone. B's set-up goes to C's old bundle at C's old
        // fallback key; its own earlier request has run out (so the chosen-session comparison has
        // nothing to compare).
        w.b.call(
            "group_catchup_open",
            json!({"group": w.group, "member": hc}),
        )
        .await
        .unwrap();
        w.b.state.debug_drop_catchup_request(&w.group, &hc);
        let before = w.c2.traces.len();
        carry(&mut w.b, &mut w.c2).await;
        assert!(
            w.c2.traces[before..]
                .iter()
                .any(|t| t.contains("could not be read: treated as a hint")),
            "the unreadable set-up is only a hint: {:?}",
            &w.c2.traces[before..]
        );
        // From here only emitted envelopes pass; a restart of either phone between each pair of
        // steps, and the crash switch on C2 for the last one.
        let mut guarded = false;
        for step in 0..12 {
            round(&mut [&mut w.c2, &mut w.b]).await;
            w.b.restart();
            w.c2.restart();
            if step == 2 {
                guarded = true;
            }
            if guarded && !old_keys(&w.c2, &w.group).is_empty() {
                // A failure right after a showing is recorded takes the whole step back.
                w.c2.state.debug_crash_after_showing(true);
                let b_pieces = w.b.envelopes().await;
                let mut refused = 0;
                for p in &b_pieces {
                    if w.c2
                        .call("receive", json!({"bytes": p["bytes"]}))
                        .await
                        .is_err()
                    {
                        refused += 1;
                    }
                }
                let _ = refused;
                w.c2.state.debug_crash_after_showing(false);
            }
            if old_keys(&w.c2, &w.group).is_empty() {
                break;
            }
        }
        assert!(
            old_keys(&w.c2, &w.group).is_empty(),
            "B showed the return and the old key went with it"
        );
        assert!(w.c2.state.group_outstanding(&w.group).is_empty());
        // (f) Nothing is recognised under the old key any more.
        let label = label_of(&w.k0, &kb, w.c2.now);
        assert!(
            w.c2.state
                .group_piece_label_owners(&label, w.c2.now)
                .is_empty()
        );
        let _ = kc;
        // B learned the return (effective at B) and the two exchange messages again.
        assert_eq!(effective_returns(&w.b).len(), 1);
    })
}

#[test]
fn a_crash_after_a_showing_is_recorded_takes_the_whole_step_back() {
    run(async {
        let mut w = partitioned().await;
        let (hb, hc) = (member_hex_of(&w.b), member_hex_of(&w.c2));
        w.b.now = w.c2.now;
        w.b.call(
            "group_catchup_open",
            json!({"group": w.group, "member": hc}),
        )
        .await
        .unwrap();
        w.b.state.debug_drop_catchup_request(&w.group, &hc);
        carry(&mut w.b, &mut w.c2).await;
        w.c2.state.debug_crash_after_showing(true);
        for _ in 0..8 {
            round(&mut [&mut w.c2, &mut w.b]).await;
        }
        assert_eq!(
            old_keys(&w.c2, &w.group),
            vec![(w.k0, vec![hb.clone()])],
            "the showing and the deletion were taken back together: the key is not lost"
        );
        w.c2.state.debug_crash_after_showing(false);
        for _ in 0..4 {
            round(&mut [&mut w.c2, &mut w.b]).await;
        }
        assert!(
            old_keys(&w.c2, &w.group).is_empty(),
            "repeating the step ends in the same state as if nothing had failed"
        );
        let _ = hb;
    })
}

/// A new admission by A (the SuperAdmin of the group), with the given parents, for `request`.
fn admission(
    admin: &yap_groups::Identity,
    group: &str,
    parents: Vec<[u8; 32]>,
    request: JoinRequest,
) -> Event {
    Event::create(admin, gid_of(group), parents, Body::AdminAdd { request }).unwrap()
}

#[test]
fn retirement_is_recomputed_from_the_log_and_keys_come_back_when_a_discovery_needs_them() {
    run(async {
        let mut w = settled().await;
        let now = w.c2.now;
        let ret = own_return_of(&w.c2, &w.group);
        let gid = gid_of(&w.group);
        // An admission causally after the return is not counted: the sponsor's log gave the
        // newcomer the return's keys.
        let after = Fake::new(60);
        let adm_after = admission(
            &identity_of(&w.a),
            &w.group,
            vec![ret.hash()],
            after.request(gid, 61, now),
        );
        feed(&mut w.c2, &adm_after).await.unwrap();
        assert!(old_keys(&w.c2, &w.group).is_empty(), "not counted");
        // A previously unseen admission concurrent with the return (it cites the heads the return
        // cited): counted, so the old key and that member's labels are reinstated from the log.
        let late = Fake::new(61);
        let adm = admission(
            &identity_of(&w.a),
            &w.group,
            ret.parents.clone(),
            late.request(gid, 62, now),
        );
        feed(&mut w.c2, &adm).await.unwrap();
        let late_hex = bytes::hex(&late.id.key().0);
        let want = vec![(w.k0, vec![late_hex.clone()])];
        assert_eq!(old_keys(&w.c2, &w.group), want, "the key is reinstated");
        assert_eq!(
            w.c2.state
                .group_piece_label_owners(&label_of(&w.k0, &late.id.key().0, now), now),
            vec![(w.group.clone(), late_hex.clone())],
            "and so are that member's labels"
        );
        // The same after a restart: nothing about it was stored apart from the log.
        w.c2.restart();
        assert_eq!(old_keys(&w.c2, &w.group), want);
        // A member who leaves is settled at once.
        let leave = Event::create(&late.id, gid, vec![adm.hash()], Body::Leave).unwrap();
        feed(&mut w.c2, &leave).await.unwrap();
        assert!(old_keys(&w.c2, &w.group).is_empty(), "left: settled");
        // A re-admission is judged by the new admission and the current term: B showed the return
        // in its earlier stay; it leaves and is admitted again concurrently with the return, and
        // is counted and outstanding. The showing of the earlier stay is not carried.
        let leave_b =
            Event::create(&identity_of(&w.b), gid, ret.parents.clone(), Body::Leave).unwrap();
        feed(&mut w.c2, &leave_b).await.unwrap();
        assert!(old_keys(&w.c2, &w.group).is_empty());
        let (bundle, _, _) = yap_endpoint::ygk1::Ygk1::create(
            &w.b.state.crypto.identity.pair().unwrap(),
            1,
            70,
            5,
            now,
        )
        .unwrap();
        let request =
            JoinRequest::sign(&identity_of(&w.b), gid, bundle.encode(), [0x33; 32]).unwrap();
        let again = admission(&identity_of(&w.a), &w.group, vec![leave_b.hash()], request);
        feed(&mut w.c2, &again).await.unwrap();
        assert_eq!(
            old_keys(&w.c2, &w.group),
            vec![(w.k0, vec![member_hex_of(&w.b)])],
            "judged by the new admission; the earlier stay's showing is not carried"
        );
    })
}

#[test]
fn each_key_has_its_own_test_and_a_restore_drops_the_showings_it_could_not_keep() {
    run(async {
        // R1: everyone shows it. B's hand-over naming R1 is read back from B (its stored list).
        let mut w = settled().await;
        let (ha, hb, hc) = (
            member_hex_of(&w.a),
            member_hex_of(&w.b),
            member_hex_of(&w.c2),
        );
        let r1 = own_return_of(&w.c2, &w.group);
        let made =
            w.b.call(
                "group_key_new",
                json!({"group": w.group, "recipient": hc, "rotate": false}),
            )
            .await
            .unwrap();
        let raw = bytes::decode(made["handover"].as_str().unwrap(), 4096).unwrap();
        let b_names_r1 = Handover::decode(&raw).unwrap();
        assert_eq!(b_names_r1.answered, vec![r1.hash()], "B's list is stored");
        // It is the same after B restarts: the list is stored with the generation.
        w.b.restart();
        let again =
            w.b.call(
                "group_key_new",
                json!({"group": w.group, "recipient": hc, "rotate": false}),
            )
            .await
            .unwrap();
        assert_eq!(
            Handover::decode(&bytes::decode(again["handover"].as_str().unwrap(), 4096).unwrap())
                .unwrap()
                .answered,
            vec![r1.hash()],
            "a send after a restart resends the saved list"
        );
        // A backup's saved heads must be events the other members hold, or the restored phone's log
        // cannot be bound to them. The returned phone has authored one more event than its return
        // (it is announced as a group message); give the group time to carry it first.
        for _ in 0..6 {
            round(&mut [&mut w.c2, &mut w.a, &mut w.b]).await;
        }
        for e in log_events(&w.c2, &w.group) {
            for p in [&mut w.a, &mut w.b] {
                if !log_events(p, &w.group).iter().any(|x| x.hash() == e.hash()) {
                    // A resynchronisation would bring it; here the log event is simply given.
                    feed(p, &e).await.unwrap();
                }
            }
        }
        // The backup a phone with a previous return writes carries that return's key, and only it.
        let exported =
            w.c2.call("backup_export", json!({"name": "C"}))
                .await
                .unwrap();
        assert_eq!(exported["groups"], 1);
        let body2 = exported["body"].as_str().unwrap().to_owned();
        let k1 = saved_key(&body2);
        for h in decoded(&body2).groups[0].heads.iter() {
            let known = |p: &Phone| log_events(p, &w.group).iter().any(|e| e.hash() == *h);
            assert!(
                known(&w.a) && known(&w.b) && known(&w.c2),
                "the saved head {} ({}) is in every log: a {} b {} c2 {} (r1 is {})",
                bytes::hex(h),
                log_events(&w.c2, &w.group)
                    .iter()
                    .find(|e| e.hash() == *h)
                    .map(|e| format!(
                        "author c2 {}, a return {}, parents {}",
                        bytes::hex(&e.author.0) == hc,
                        matches!(e.body, Body::MemberReturn { .. }),
                        e.parents.len()
                    ))
                    .unwrap_or_default(),
                known(&w.a),
                known(&w.b),
                known(&w.c2),
                bytes::hex(&r1.hash())
            );
        }
        let Body::MemberReturn {
            fallback_inbox_key, ..
        } = &r1.body
        else {
            panic!("a return")
        };
        assert_eq!(k1, *fallback_inbox_key, "the previous return's key");
        assert_ne!(k1, w.k0);
        // R2: a restore from that backup, again through A only.
        let (mut c3, _) = restored_from(&body2, w.c2.now + 2 * 3_600_000).await;
        c3.now = w.c2.now + 2 * 3_600_000;
        w.a.now = c3.now;
        w.b.now = c3.now;
        // Before the full log arrives only the saved key is known: K0 is not installed yet.
        c3.call("group_tick", json!({})).await.unwrap();
        let hb_bytes = key_of(&w.b);
        assert_eq!(
            c3.state
                .group_piece_label_owners(&label_of(&k1, &hb_bytes, c3.now), c3.now),
            vec![(w.group.clone(), hb.clone())]
        );
        assert!(
            c3.state
                .group_piece_label_owners(&label_of(&w.k0, &hb_bytes, c3.now), c3.now)
                .is_empty(),
            "older keys come from the full log, not before"
        );
        rejoin_by_envelopes(&mut c3, &mut [&mut w.a], &w.group).await;
        for _ in 0..8 {
            if !old_keys(&c3, &w.group)
                .iter()
                .any(|(_, who)| who.contains(&ha))
            {
                break;
            }
            round(&mut [&mut c3, &mut w.a]).await;
        }
        // A showed R2, which settles A for both keys. B has shown nothing to this phone: the
        // previous phone's showings are not carried over, so B is outstanding for both.
        let mut want = vec![(w.k0, vec![hb.clone()]), (k1, vec![hb.clone()])];
        want.sort();
        assert_eq!(old_keys(&c3, &w.group), want);
        assert!(
            c3.state
                .group_piece_label_owners(&label_of(&w.k0, &hb_bytes, c3.now), c3.now)
                .len()
                == 1,
            "and the older key is installed once the full log has arrived"
        );
        // B's earlier hand-over, which names R1 only, is a valid new showing here: it settles B
        // for K0 (R1 is later than the admission) and not for K1 (R1 is not later than R1).
        let out = c3
            .call(
                "group_key_install",
                json!({"sender": hb, "handover": bytes::encode(&raw)}),
            )
            .await
            .unwrap();
        assert_eq!(out["installed"], true, "{out}");
        assert_eq!(
            old_keys(&c3, &w.group),
            vec![(k1, vec![hb.clone()])],
            "a showing of R1 settles K0 and not K1"
        );
        assert!(
            !c3.traces.iter().any(|t| t.contains("does not match")),
            "(b) a backup made after R1, then R2: the saved key equals the log at the saved heads"
        );
        assert_eq!(leaks(&c3, &[w.k0, k1]), Vec::<String>::new());
        // (c) A stale backup: made before R1 (it holds K0), restored after R1 and R2, then a
        // third return R3. R1's key K1 and R2's key K2 are newer than the saved key and older
        // than the new effective return: both are installed from the authenticated log, and an
        // answer addressed to either is recognised.
        let k2 = {
            let Body::MemberReturn {
                fallback_inbox_key, ..
            } = own_return_of(&c3, &w.group).body
            else {
                panic!("a return")
            };
            fallback_inbox_key
        };
        for e in log_events(&c3, &w.group) {
            for p in [&mut w.a, &mut w.b] {
                if !log_events(p, &w.group).iter().any(|x| x.hash() == e.hash()) {
                    feed(p, &e).await.unwrap();
                }
            }
        }
        // A catch-up A may still have waiting toward C's earlier phone would be compared with the
        // new set-up by identity order (group encryption 3.11, "both opened at once"), which is
        // not what this case is about: let it run out first.
        for p in [&mut w.a, &mut w.b] {
            p.state.debug_drop_catchup_request(&w.group, &hc);
        }
        let later = c3.now + 2 * 3_600_000;
        let (mut c4, _) = restored_from(&w.body, later).await;
        c4.now = later;
        w.a.now = later;
        w.b.now = later;
        // The stated limit: A already uses R2's key K2, which the stale backup does not hold, so
        // A's answer cannot be read and the automatic return does not start. In-person recovery
        // (the log arriving some other way) is what remains.
        for _ in 0..4 {
            round(&mut [&mut c4, &mut w.a]).await;
        }
        assert_eq!(
            c4.view()["backup"]["returning"][0]["answered"],
            0,
            "the answer to a key the backup lacks is not read"
        );
        // The full log then arrives by another route; the group is promoted, and K1 and K2, newer
        // than the saved key and older than the new return, are installed from it.
        for e in log_events(&w.a, &w.group) {
            feed(&mut c4, &e).await.unwrap();
        }
        c4.call("group_tick", json!({})).await.unwrap();
        assert!(
            c4.view()["backup"]["returning"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let mut both = vec![ha.clone(), hb.clone()];
        both.sort();
        let mut want = vec![(w.k0, both.clone()), (k1, both.clone()), (k2, both.clone())];
        want.sort();
        assert_eq!(
            old_keys(&c4, &w.group),
            want,
            "(c) K1 and K2 come from the log"
        );
        for k in [k1, k2] {
            assert_eq!(
                c4.state
                    .group_piece_label_owners(&label_of(&k, &key_of(&w.a), c4.now), c4.now),
                vec![(w.group.clone(), ha.clone())],
                "an answer to a key newer than the backup is now recognised"
            );
        }
        assert!(
            !c4.traces.iter().any(|t| t.contains("does not match")),
            "the saved key equals the log at the saved heads"
        );
        assert_eq!(leaks(&c4, &[w.k0, k1, k2]), Vec::<String>::new());
    })
}

/// Where a key's bytes (raw, hex, base64) or a hash of them appear in a phone's debug output or
/// its view.
fn leaks(p: &Phone, keys: &[[u8; 32]]) -> Vec<String> {
    use sha2::{Digest, Sha256};
    let mut hay: Vec<String> = p.traces.clone();
    hay.push(p.view().to_string());
    let mut forms: Vec<(String, Vec<u8>)> = Vec::new();
    for k in keys {
        let digest: [u8; 32] = Sha256::digest(k).into();
        for (what, raw) in [("key", k.as_slice()), ("hash", digest.as_slice())] {
            forms.push((format!("{what} hex"), bytes::hex(raw).into_bytes()));
            forms.push((
                format!("{what} HEX"),
                bytes::hex(raw).to_uppercase().into_bytes(),
            ));
            forms.push((format!("{what} base64"), bytes::encode(raw).into_bytes()));
            forms.push((format!("{what} raw"), raw.to_vec()));
        }
    }
    let mut found = Vec::new();
    for text in &hay {
        for (what, form) in &forms {
            if text.as_bytes().windows(form.len()).any(|w| w == form) {
                found.push(format!("{what} in: {text}"));
            }
        }
    }
    found
}

#[test]
fn a_wrong_saved_key_is_recorded_without_any_key_bytes() {
    run(async {
        let (mut a, _b, mut c, group) = trio().await;
        let (c2, body) = restore_c(&mut c).await;
        let real = saved_key(&body);
        let mut changed = decoded(&body);
        changed.groups[0].own_fallback = [0x42; 32];
        let (mut c2, _) = restored_from(&bytes::encode(&changed.encode().unwrap()), c2.now).await;
        // A wrong key cannot bootstrap by itself (the answer goes to the key the log gives), so
        // the log is given to the phone, which is all this comparison needs.
        c2.call("group_tick", json!({})).await.unwrap();
        for e in log_events(&a, &group) {
            feed(&mut c2, &e).await.unwrap();
        }
        c2.call("group_tick", json!({})).await.unwrap();
        assert!(
            c2.view()["backup"]["returning"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(
            c2.traces
                .iter()
                .any(|t| t.contains("saved key does not match the log at the saved heads")),
            "{:?}",
            c2.traces
        );
        assert_eq!(leaks(&c2, &[[0x42; 32], real]), Vec::<String>::new());
        // The person is shown nothing as an error: the group is simply an ordinary group again.
        assert_eq!(c2.view()["groups"]["list"].as_array().unwrap().len(), 1);
        let _ = &mut a;
    })
}

#[test]
fn the_writer_saves_the_key_the_log_gives_and_leaves_out_a_group_that_differs() {
    run(async {
        let (mut a, mut b, mut c, group) = trio().await;
        let events = log_events(&a, &group);
        let (second, author) = events
            .iter()
            .find_map(|e| match &e.body {
                Body::Genesis {
                    second,
                    author_fallback,
                    ..
                } => Some((second.fallback_inbox_key, *author_fallback)),
                _ => None,
            })
            .unwrap();
        let admitted = events
            .iter()
            .find_map(|e| match &e.body {
                Body::Propose { request } if request.candidate == identity_of(&c).key() => {
                    Some(request.fallback_inbox_key)
                }
                _ => None,
            })
            .unwrap();
        // The genesis author, the second founder and a member admitted by `Admit`: each record
        // carries the key the log gives for that member.
        for (p, want, who) in [
            (&mut a, author, "genesis author"),
            (&mut b, second, "second founder"),
            (&mut c, admitted, "admitted"),
        ] {
            let out = p.call("backup_export", json!({"name": who})).await.unwrap();
            assert_eq!(out["groups"], 1, "{who}: {out}");
            assert_eq!(saved_key(out["body"].as_str().unwrap()), want, "{who}");
            assert_ne!(want, [0u8; 32]);
        }
        // A phone whose own record of the key is not the one the log gives writes no record for
        // the group and says so, rather than save a key members do not use.
        c.state.debug_set_held_fallback(&group, [9; 32]);
        let out = c.call("backup_export", json!({"name": "C"})).await.unwrap();
        assert_eq!(out["groups"], 0, "{out}");
        assert_eq!(out["skipped_groups"], json!(["Walkers"]));
        // A member with a previous effective return is covered in
        // `each_key_has_its_own_test...`: the record carries the return's key.
    })
}

#[test]
fn the_rendezvous_choice_prefers_members_that_showed_the_latest_return() {
    run(async {
        let mut w = partitioned().await;
        let (ha, hb) = (member_hex_of(&w.a), member_hex_of(&w.b));
        // A showed the latest return, B did not. Whatever the key order of the two, A is first.
        w.a.now = w.c2.now;
        let out =
            w.c2.call("backup_export", json!({"name": "C"}))
                .await
                .unwrap();
        let rendezvous = decoded(out["body"].as_str().unwrap()).groups[0]
            .rendezvous
            .clone();
        assert_eq!(
            rendezvous.len(),
            2,
            "B is still chosen: a preference, not an exclusion"
        );
        assert_eq!(bytes::hex(&rendezvous[0].member[1..]), ha);
        assert_eq!(bytes::hex(&rendezvous[1].member[1..]), hb);
    })
}

/// `n` members admitted to `p`'s log by A, each with a return of epoch 5, given to `p` directly
/// (a log discovery). Returns the hashes of the returns.
async fn returns_of_many(
    admin: &yap_groups::Identity,
    p: &mut Phone,
    group: &str,
    n: u8,
) -> Vec<[u8; 32]> {
    let gid = gid_of(group);
    let now = p.now;
    let mut prev = log_events(p, group).last().unwrap().hash();
    let mut hashes = Vec::new();
    for i in 0..n {
        let f = Fake::new(120 + i);
        let adm = admission(
            admin,
            group,
            vec![prev],
            f.request(gid, 100 + u32::from(i), now),
        );
        let ret = Event::create(
            &f.id,
            gid,
            vec![adm.hash()],
            Body::MemberReturn {
                epoch: 5,
                catch_up_bundle: f.bundle(200 + u32::from(i), now),
                fallback_inbox_key: [i + 1; 32],
            },
        )
        .unwrap();
        prev = ret.hash();
        hashes.push(ret.hash());
        feed(p, &adm).await.unwrap();
        feed(p, &ret).await.unwrap();
    }
    hashes
}

#[test]
fn the_hand_over_made_because_of_returns_names_them_up_to_sixteen() {
    run(async {
        let (mut a, mut b, c, group) = trio().await;
        let _ = c;
        let (ha, hb) = (member_hex_of(&a), member_hex_of(&b));
        let admin = identity_of(&a);
        // The control: the phone's key change names nothing (stage 3's `&[]`).
        a.state.debug_rotation_names_nothing(true);
        let hashes = returns_of_many(&admin, &mut b, &group, 17).await;
        let _ = returns_of_many(&admin, &mut a, &group, 17).await;
        for p in [&mut a, &mut b] {
            p.call("group_tick", json!({})).await.unwrap();
        }
        let list = |made: serde_json::Value| {
            Handover::decode(&bytes::decode(made["handover"].as_str().unwrap(), 4096).unwrap())
                .unwrap()
                .answered
        };
        let named = list(
            b.call(
                "group_key_new",
                json!({"group": group, "recipient": ha, "rotate": false}),
            )
            .await
            .unwrap(),
        );
        assert_eq!(named.len(), 16, "the wire cap is not enlarged");
        assert!(named.iter().all(|h| hashes.contains(h)));
        assert_eq!(
            hashes.iter().filter(|h| !named.contains(h)).count(),
            1,
            "the member whose return is not named is simply not shown by this hand-over"
        );
        // A later send of the same generation resends the saved list, after a restart too.
        b.restart();
        let again = list(
            b.call(
                "group_key_new",
                json!({"group": group, "recipient": ha, "rotate": false}),
            )
            .await
            .unwrap(),
        );
        assert_eq!(again, named);
        // The control names nothing, which is the shortcut the check B3 test fails on.
        let none = list(
            a.call(
                "group_key_new",
                json!({"group": group, "recipient": hb, "rotate": false}),
            )
            .await
            .unwrap(),
        );
        assert!(none.is_empty());
    })
}

#[test]
fn the_return_reaches_a_member_that_is_not_a_rendezvous_member_and_the_table_grows() {
    run(async {
        let (mut a, mut b, mut c, group) = trio().await;
        let (hb, hc) = (member_hex_of(&b), member_hex_of(&c));
        let (c2, body) = restore_c(&mut c).await;
        let k0 = saved_key(&body);
        // A record with only A as a rendezvous member.
        let mut changed = decoded(&body);
        let ka = key_of(&a);
        changed.groups[0].rendezvous.retain(|m| m.member[1..] == ka);
        assert_eq!(changed.groups[0].rendezvous.len(), 1);
        let (mut c2, _) = restored_from(&bytes::encode(&changed.encode().unwrap()), c2.now).await;
        c2.now += 0;
        let now = c2.now;
        a.now = now;
        b.now = now;
        let kb = key_of(&b);
        let epoch = c2.view()["backup"]["epoch"].as_u64().unwrap();
        c2.call("group_tick", json!({})).await.unwrap();
        assert!(
            c2.state
                .group_piece_label_owners(&label_of(&k0, &kb, now), now)
                .is_empty(),
            "while returning only the rendezvous member is expected"
        );
        rejoin_by_envelopes(&mut c2, &mut [&mut a], &group).await;
        assert_eq!(
            c2.state
                .group_piece_label_owners(&label_of(&k0, &kb, now), now),
            vec![(group.clone(), hb.clone())],
            "the table has grown to the authenticated member list (B is outstanding)"
        );
        // B has not heard. It learns by the catch-up of 10.3.3 when it and C2 meet, through
        // envelopes only, and then shows the return.
        assert!(effective_returns(&b).is_empty());
        for _ in 0..12 {
            round(&mut [&mut c2, &mut a, &mut b]).await;
            if effective_returns(&b) == vec![(hc.clone(), epoch)]
                && old_keys(&c2, &group).is_empty()
            {
                break;
            }
        }
        assert_eq!(effective_returns(&b), vec![(hc.clone(), epoch)]);
        assert!(old_keys(&c2, &group).is_empty(), "B showed it too");
    })
}
