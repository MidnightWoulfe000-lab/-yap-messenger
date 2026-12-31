//! The backup engine against real phones: export, restore into an empty store, the new phone
//! notice, the friend's side, the old phone's lock, counters and crash boundaries (spec sections
//! 7 to 9 and 11, and the tests of section 14 that stage 2 assigns).
//!
//! Where a test needs a message only the attacker or the friend could make (a notice for
//! another recipient, a forged signature, a kind 2 for another notice), it makes it from the pair
//! secret in the backup body, exactly as a hostile friend or old phone holding that secret could.
mod common;
use common::*;
use libsignal_protocol::IdentityKeyPair;
use rand::{TryRngCore, rngs::OsRng};
use serde_json::{Value, json};
use yap_core::{
    envelope::{Envelope, Header, MAX_LIFETIME_MS},
    outer,
};
use yap_endpoint::{
    backup::{
        body::Body,
        code::RecoveryCode,
        notice::{self, Notice, Reply},
    },
    bytes,
    engine::transact,
    labels,
};

const HOUR: u64 = 3_600_000;
const DAY: u64 = 86_400_000;
const WEEK: u64 = 604_800_000;

struct World {
    old: Phone,
    friend: Phone,
    backup: String,
    body: Body,
}

fn key33(pair: &IdentityKeyPair) -> [u8; 33] {
    pair.identity_key().serialize().as_ref().try_into().unwrap()
}

async fn world() -> World {
    let (old, friend) = paired().await;
    world_of(old, friend).await
}

async fn world_of(mut old: Phone, friend: Phone) -> World {
    let id = old.view()["contacts"][0]["id"].as_str().unwrap().to_owned();
    let out = old
        .call("backup_export", json!({"name":"Alice","verified":[id]}))
        .await
        .unwrap();
    let backup = out["body"].as_str().unwrap().to_owned();
    let body = Body::decode(&bytes::decode(&backup, 3_000_000).unwrap())
        .unwrap()
        .body;
    World {
        old,
        friend,
        backup,
        body,
    }
}

async fn restore_args(args: Value, now: u64) -> anyhow::Result<(Phone, Value)> {
    let (mut state, data) = transact(None, "backup_restore", &args, now).await?;
    let mut outbox = std::collections::HashMap::new();
    for n in state.take_new_outbox() {
        outbox.insert(n.key, n.bytes);
    }
    Ok((
        Phone {
            state,
            now,
            outbox,
            traces: vec![],
        },
        data,
    ))
}

async fn restore(backup: &str, now: u64) -> anyhow::Result<(Phone, Value)> {
    restore_args(json!({"body": backup}), now).await
}

/// Delivers everything `source` has to `destination`; each result is the answer or the refusal.
async fn deliver_all(source: &mut Phone, destination: &mut Phone) -> Vec<anyhow::Result<Value>> {
    let mut out = vec![];
    for packet in source.envelopes().await {
        let r = destination
            .call("receive", json!({"bytes":packet["bytes"]}))
            .await;
        if let Ok(v) = &r
            && let Some(c) = v.get("custody")
        {
            source.call("ack", json!({"key":c})).await.unwrap();
        }
        out.push(r);
    }
    out
}

fn phase_of(p: &Phone) -> String {
    p.view()["backup"]["restored"][0]["phase"]
        .as_str()
        .unwrap_or("none")
        .to_owned()
}

fn backup_of(p: &Phone) -> Value {
    p.view()["backup"].clone()
}

/// An envelope as the holder of the pair secret `secret` (of `week`) would make it.
fn craft(
    secret: [u8; 32],
    week: u64,
    sender: &[u8; 33],
    recipient: &[u8; 33],
    plain: &[u8],
    now: u64,
) -> Vec<u8> {
    let mut s = secret;
    for w in week + 1..=labels::week_of(now) {
        s = labels::step(&s, w);
    }
    let lk = labels::label_key(&s);
    let hour = outer::hour_of(now);
    let header = Header {
        class: 1,
        copies: 96,
        id: rand_16(),
        destination: labels::tag(&lk, labels::direction(sender, recipient), hour),
        sender_hint: rand_16(),
        created_ms: now,
        expires_ms: now + MAX_LIFETIME_MS,
        hops: 8,
    };
    let key = outer::derive_key(
        &lk,
        &outer::info(
            outer::KIND_CONTACT,
            &[0; 16],
            sender[1..].try_into().unwrap(),
            recipient[1..].try_into().unwrap(),
            hour,
        ),
    );
    let cipher = notice::seal_outer(&key, &header.binding(), plain);
    Envelope::new(header, cipher).unwrap().encode()
}

fn rand_16() -> [u8; 16] {
    let mut b = [0u8; 16];
    OsRng.try_fill_bytes(&mut b).unwrap();
    b
}

/// A notice for the friend of `w`, made by whoever holds the old identity (so a valid one), with
/// the given epoch and creation time.
fn notice_for(w: &World, epoch: u64, created: u64) -> Notice {
    let pair = w.old.state.crypto.identity.pair().unwrap();
    let (bundle, _, _) = notice::create_bundle(&pair, 77, 5, created).unwrap();
    Notice::sign(
        &pair,
        epoch,
        created,
        w.body.friends[0].identity,
        rand_16(),
        bundle.encode(),
        rand_16(),
    )
}

/// Re-signs `n` with the old identity so that only the field a test changed is wrong.
fn resigned(w: &World, n: Notice) -> Vec<u8> {
    let pair = w.old.state.crypto.identity.pair().unwrap();
    Notice::sign(
        &pair,
        n.epoch,
        n.created,
        n.recipient,
        n.hint,
        n.bundle,
        n.token,
    )
    .encode()
}

fn wrong_purpose(w: &World, purpose: u8, t: u64) -> Vec<u8> {
    let pair = w.old.state.crypto.identity.pair().unwrap();
    let (b, _, _) = yap_endpoint::ygk1::Ygk1::create(&pair, purpose, 5, 5, t).unwrap();
    let mut n = notice_for(w, t / 1000, t);
    n.bundle = b.encode();
    resigned(w, n)
}

/// The envelope carrying `plain` from the person (old or new phone) to the friend.
fn to_friend(w: &World, plain: &[u8], now: u64) -> Vec<u8> {
    let p = w.body.friends[0].pair.as_ref().unwrap();
    craft(
        p.secret,
        p.week,
        &w.body.identity_public,
        &w.body.friends[0].identity,
        plain,
        now,
    )
}

/// The envelope carrying `plain` from the friend to the person.
fn from_friend(w: &World, plain: &[u8], now: u64) -> Vec<u8> {
    let p = w.body.friends[0].pair.as_ref().unwrap();
    craft(
        p.secret,
        p.week,
        &w.body.friends[0].identity,
        &w.body.identity_public,
        plain,
        now,
    )
}

async fn receive_raw(p: &mut Phone, raw: &[u8]) -> anyhow::Result<Value> {
    p.call("receive", json!({"bytes": bytes::encode(raw)}))
        .await
}

fn friend_state(p: &Phone) -> (bool, u64, usize, String) {
    let v = p.view();
    (
        v["contacts"][0]["ready"].as_bool().unwrap(),
        v["queued"].as_u64().unwrap(),
        p.state.crypto.sessions.0.len(),
        v["backup"].to_string(),
    )
}

/// The notice a restored phone holds for its first friend, from the engine's stored bytes.
fn notice_of(r: &Phone) -> Notice {
    let v = serde_json::to_value(&r.state).unwrap();
    let raw = v["backup"]["notices"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap()["bytes"]
        .as_str()
        .unwrap()
        .to_owned();
    Notice::decode(&bytes::decode(&raw, 4096).unwrap()).unwrap()
}

async fn friend_gets(w: &mut World, plain: &[u8], now: u64) -> anyhow::Result<Value> {
    let raw = to_friend(w, plain, now);
    receive_raw(&mut w.friend, &raw).await
}

async fn person_gets(r: &mut Phone, w: &World, plain: &[u8]) -> anyhow::Result<Value> {
    let raw = from_friend(w, plain, r.now);
    receive_raw(r, &raw).await
}

mod group_export {
    use super::*;
    use yap_groups::{Body as GBody, Event, GroupId, Identity, JoinRequest, Origin, Settings};

    const G: GroupId = GroupId([4; 16]);

    fn who(p: &Phone) -> Identity {
        Identity::from_key_pair(p.state.crypto.identity.pair().unwrap())
    }

    async fn request_of(p: &mut Phone) -> JoinRequest {
        let out = p
            .call("group_join_request", json!({"group": bytes::encode(&G.0)}))
            .await
            .unwrap();
        JoinRequest::from_bytes(&bytes::decode(out["request"].as_str().unwrap(), 4096).unwrap())
            .unwrap()
    }

    #[test]
    fn a_group_is_written_as_a_rejoin_record_and_comes_back_as_returning() {
        futures::executor::block_on(async {
            let now = now_ms();
            let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
            let (ra, rb) = (request_of(&mut a).await, request_of(&mut b).await);
            let genesis = Event::create(
                &who(&a),
                G,
                vec![],
                GBody::Genesis {
                    settings: Settings::new(1, true, true, true, false).unwrap(),
                    second: rb,
                    author_bundle: ra.catch_up_bundle.clone(),
                    author_fallback: ra.fallback_inbox_key,
                    origin: Origin::Ordinary,
                },
            )
            .unwrap();
            for p in [&mut a, &mut b] {
                p.call(
                    "group_event",
                    json!({"event": bytes::encode(&genesis.encode())}),
                )
                .await
                .unwrap();
            }
            let gid = bytes::encode(&G.0);
            a.call(
                "group_info_set",
                json!({"group": gid, "name": "Climbers", "description": "line one\nline two"}),
            )
            .await
            .unwrap();
            a.call("group_names_mode", json!({"hide": true}))
                .await
                .unwrap();
            a.call("group_name_set", json!({"group": gid, "name": "Rav"}))
                .await
                .unwrap();
            let out = a
                .call(
                    "backup_export",
                    json!({"name": "A", "settings": {"pins": [{"kind":"group","id": gid}]}}),
                )
                .await
                .unwrap();
            assert_eq!(out["groups"], 1);
            let body =
                Body::decode(&bytes::decode(out["body"].as_str().unwrap(), 3_000_000).unwrap())
                    .unwrap()
                    .body;
            let g = &body.groups[0];
            assert_eq!(g.name, "Climbers");
            assert_eq!(g.description, "line one\nline two");
            assert_eq!(g.own_name, "Rav");
            assert!(!g.heads.is_empty() && g.heads.windows(2).all(|w| w[0] < w[1]));
            // The one other member is the rendezvous, with the catch-up bundle and inbox key they
            // signed into the log, and the restoring identity is not among them.
            assert_eq!(g.rendezvous.len(), 1);
            let b_key: [u8; 33] = b
                .state
                .crypto
                .identity
                .pair()
                .unwrap()
                .identity_key()
                .serialize()
                .as_ref()
                .try_into()
                .unwrap();
            assert_eq!(g.rendezvous[0].member, b_key);
            assert!(body.hide_names);
            assert_eq!(body.pins.len(), 1);
            // The restored phone has the group as `returning` and its governance log is not copied.
            let (r, data) = restore(out["body"].as_str().unwrap(), now + 1_000)
                .await
                .unwrap();
            assert_eq!(data["groups"][0]["name"], "Climbers");
            assert_eq!(data["groups"][0]["own_name"], "Rav");
            assert_eq!(data["settings"]["pins"][0]["kind"], "group");
            assert_eq!(backup_of(&r)["returning"][0]["phase"], "returning");
            assert!(r.view()["groups"]["list"].as_array().unwrap().is_empty());
            assert_eq!(r.view()["groups"]["hide_names"], true);
        });
    }
}

/// A time at the start of a second, so two restores a few milliseconds apart share an epoch.
fn aligned(now: u64) -> u64 {
    (now / 1000 + 2) * 1000 + 100
}

// ------------------------------------------------------------------------------------ export ---

#[test]
fn a_backup_holds_exactly_the_listed_fields_and_no_session_state() {
    futures::executor::block_on(async {
        let mut w = world().await;
        // Decoding is strict: nothing outside section 3 can be in a body that parses.
        assert_eq!(w.body.friends.len(), 1);
        assert_eq!(w.body.name, "Alice");
        assert_eq!(w.body.epoch, 0);
        assert!(w.body.friends[0].verified);
        assert_eq!(w.body.friends[0].name, "Bob");
        let pair = w.old.state.crypto.identity.pair().unwrap();
        assert_eq!(w.body.identity_public, key33(&pair));
        assert_eq!(
            &w.body.identity_private[..],
            &pair.private_key().serialize()[..]
        );
        // No session record is in the bytes: no 32-byte run of the old session appears in the body.
        let raw = bytes::decode(&w.backup, 3_000_000).unwrap();
        assert_eq!(raw.len() % 4096, 0);
        let session = w
            .old
            .state
            .crypto
            .sessions
            .0
            .values()
            .next()
            .unwrap()
            .0
            .clone();
        assert!(session.len() > 64);
        // The only 32-byte runs of the session that may appear are in the two public identity
        // keys, which the body holds on purpose.
        let public: Vec<u8> =
            [&w.body.identity_public[..], &w.body.friends[0].identity[..]].concat();
        for run in session.windows(32) {
            let shared = raw.windows(32).any(|win| win == run);
            let public_run = public.windows(32).any(|win| win == run);
            assert!(!shared || public_run, "session bytes found in the body");
        }
        // Without pair secrets the flag is 1 and records are shorter.
        let out = w
            .old
            .call("backup_export", json!({"name":"A","pair_secrets":false}))
            .await
            .unwrap();
        let b = Body::decode(&bytes::decode(out["body"].as_str().unwrap(), 3_000_000).unwrap())
            .unwrap()
            .body;
        assert!(!b.pair_secrets && b.friends[0].pair.is_none());
    });
}

#[test]
fn the_counter_rises_durably_and_a_refused_export_does_not_spend_it() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let second = w
            .old
            .call("backup_export", json!({"name":"A"}))
            .await
            .unwrap();
        assert_eq!(second["counter"], 2); // `world` made the first
        w.old.restart();
        let third = w
            .old
            .call("backup_export", json!({"name":"A"}))
            .await
            .unwrap();
        assert_eq!(third["counter"], 3);
        // A refusal (an unknown chat kind) changes nothing, the counter included.
        assert!(
            w.old
                .call(
                    "backup_export",
                    json!({"settings":{"pins":[{"kind":"nope","id":"x"}]}})
                )
                .await
                .is_err()
        );
        let fourth = w
            .old
            .call("backup_export", json!({"name":"A"}))
            .await
            .unwrap();
        assert_eq!(fourth["counter"], 4);
        // Each body has its own random backup ID.
        assert_ne!(second["backup_id"], third["backup_id"]);
    });
}

#[test]
fn a_restored_phones_next_backup_keeps_its_restored_friends() {
    futures::executor::block_on(async {
        let w = world().await;
        let (mut r, _) = restore(&w.backup, w.old.now + 1_000).await.unwrap();
        let out = r.call("backup_export", json!({})).await.unwrap();
        let b = Body::decode(&bytes::decode(out["body"].as_str().unwrap(), 3_000_000).unwrap())
            .unwrap()
            .body;
        assert_eq!(b.friends.len(), 1);
        assert_eq!(b.friends[0].identity, w.body.friends[0].identity);
        assert!(b.friends[0].verified);
        assert_eq!(b.epoch, r.state_epoch());
    });
}

trait EpochOf {
    fn state_epoch(&self) -> u64;
}
impl EpochOf for Phone {
    fn state_epoch(&self) -> u64 {
        self.view()["backup"]["epoch"].as_u64().unwrap()
    }
}

// ----------------------------------------------------------------------------------- restore ---

#[test]
fn a_restore_makes_a_new_phone_with_the_old_identity_and_nothing_else_carried() {
    futures::executor::block_on(async {
        let w = world().await;
        let now = w.old.now + 1_000;
        let (r, data) = restore(&w.backup, now).await.unwrap();
        // The identity moves; the friends come back as restored friends, not contacts.
        assert_eq!(r.view()["identity"], w.old.view()["identity"]);
        assert_eq!(data["epoch"], now / 1000);
        assert_eq!(data["name"], "Alice");
        assert_eq!(data["friends"][0]["name"], "Bob");
        assert_eq!(data["friends"][0]["verified"], true);
        assert!(r.view()["contacts"].as_array().unwrap().is_empty());
        // No session, no hint, no pre-key from the old phone; no invitation or findable address.
        assert!(r.state.crypto.sessions.0.is_empty());
        assert!(r.state.crypto.prekeys.0.is_empty());
        assert!(r.view()["offer"].is_null());
        // One notice bundle (a signed pre-key and a Kyber pre-key) for the one friend, and the
        // only thing in the outbox is the notice.
        assert_eq!(r.state.crypto.signed.0.len(), 1);
        assert_eq!(r.state.crypto.pq.0.len(), 1);
        assert_eq!(r.view()["queued"], 1);
        assert_eq!(phase_of(&r), "notice_sent");
        // The destination token is new.
        assert_ne!(r.view()["route"], w.old.view()["route"]);
    });
}

#[test]
fn restores_draw_fresh_keys_each_time_and_the_epoch_rises_with_time() {
    futures::executor::block_on(async {
        let w = world().await;
        let t = aligned(w.old.now);
        let (r1, d1) = restore(&w.backup, t).await.unwrap();
        let (r2, d2) = restore(&w.backup, t + 2_000).await.unwrap();
        // Different private key material and different notice bytes: two restores of one file never
        // share a stream (spec 9.5, B5).
        let s1 = r1.state.crypto.signed.0.values().next().unwrap().0.clone();
        let s2 = r2.state.crypto.signed.0.values().next().unwrap().0.clone();
        assert_ne!(s1, s2);
        let k1 = r1.state.crypto.pq.0.values().next().unwrap().0.clone();
        let k2 = r2.state.crypto.pq.0.values().next().unwrap().0.clone();
        assert_ne!(k1, k2);
        assert_ne!(r1.view()["route"], r2.view()["route"]);
        assert_ne!(notice_of(&r1).bundle, notice_of(&r2).bundle);
        assert_ne!(notice_of(&r1).hint, notice_of(&r2).hint);
        assert_eq!(
            d1["epoch"].as_u64().unwrap() + 2,
            d2["epoch"].as_u64().unwrap()
        );
        // Registration IDs come from a small domain (1 to 16,383): equality is possible and is not
        // key reuse (B5). Six restores are not all the same.
        let mut regs = vec![
            r1.state.crypto.identity.registration(),
            r2.state.crypto.identity.registration(),
        ];
        for i in 0..4 {
            let (r, _) = restore(&w.backup, t + 3_000 + i).await.unwrap();
            regs.push(r.state.crypto.identity.registration());
        }
        regs.sort();
        regs.dedup();
        assert!(regs.len() > 1, "{regs:?}");
        // A newer backup restored on a stalled clock still rises by one.
        let mut r1 = r1;
        let newer = r1.call("backup_export", json!({"name":"A"})).await.unwrap();
        let (_, d3) = restore(newer["body"].as_str().unwrap(), t).await.unwrap();
        assert_eq!(
            d3["epoch"].as_u64().unwrap(),
            d1["epoch"].as_u64().unwrap() + 1
        );
        // The older backup restored on the same stalled clock gets the clock's epoch again: no
        // global ordering is claimed (spec 8), which a friend then shows as a conflict.
        let (_, d4) = restore(&w.backup, t).await.unwrap();
        assert_eq!(d4["epoch"], d1["epoch"]);
    });
}

#[test]
fn restoring_into_a_store_that_has_an_identity_is_refused() {
    futures::executor::block_on(async {
        let w = world().await;
        let err = transact(
            Some(w.friend.state.clone()),
            "backup_restore",
            &json!({"body": w.backup}),
            w.friend.now,
        )
        .await
        .err()
        .unwrap();
        assert!(err.to_string().contains("already has"), "{err}");
        // The refusal changes nothing: the friend's state is the clone we passed.
        assert_eq!(w.friend.view()["contacts"][0]["ready"], true);
    });
}

#[test]
fn a_backup_made_more_than_two_days_ahead_is_refused_with_check_your_clock() {
    futures::executor::block_on(async {
        // The backup is made in the middle of a week. In a week's first two days, going back two days
        // lands in the week before, and the pair secret's own week rule refuses the restore.
        let (mut old, friend) = paired().await;
        old.now = (old.now / WEEK + 1) * WEEK + 3 * DAY;
        let w = world_of(old, friend).await;
        let created = w.body.created_ms;
        let err = restore(&w.backup, created - 2 * DAY - 1)
            .await
            .err()
            .unwrap();
        assert!(err.to_string().contains("Check your clock"), "{err}");
        assert!(restore(&w.backup, created - 2 * DAY).await.is_ok());
    });
}

#[test]
fn pair_secrets_step_forward_to_the_friends_value_and_520_weeks_is_the_limit() {
    futures::executor::block_on(async {
        let mut w = world().await;
        // Ten weeks later both phones are at week + 10; the restored phone's notice still reaches
        // the friend, which could only happen if both stepped to the same secret.
        let now = w.old.now + 10 * WEEK;
        let (mut r, _) = restore(&w.backup, now).await.unwrap();
        w.friend.now = now;
        let results = deliver_all(&mut r, &mut w.friend).await;
        assert_eq!(results[0].as_ref().unwrap()["backup"]["notice"], "accepted");
        // More than 520 weeks is a clock error.
        let err = restore(&w.backup, w.old.now + 521 * WEEK)
            .await
            .err()
            .unwrap();
        assert!(err.to_string().contains("Check your clock"), "{err}");
        assert!(restore(&w.backup, w.old.now + 519 * WEEK).await.is_ok());
    });
}

#[test]
fn without_pair_secrets_a_friend_comes_back_only_by_scanning() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let out = w
            .old
            .call("backup_export", json!({"pair_secrets":false}))
            .await
            .unwrap();
        let (r, data) = restore(out["body"].as_str().unwrap(), w.old.now + 1_000)
            .await
            .unwrap();
        assert_eq!(data["friends"][0]["needs_scan"], true);
        assert_eq!(phase_of(&r), "needs_scan");
        assert_eq!(r.view()["queued"], 0);
        assert!(r.state.crypto.signed.0.is_empty());
    });
}

// ----------------------------------------------------------------------- the recovery code ---

#[test]
fn the_sealed_container_restores_with_the_code_and_the_code_is_never_kept() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let code = RecoveryCode::generate();
        // No key: a sealed export is refused. A wrong-looking code is refused before any work.
        assert!(
            w.old
                .call("backup_export", json!({"sealed":true}))
                .await
                .is_err()
        );
        assert!(
            w.old
                .call("backup_key_set", json!({"code":"nope"}))
                .await
                .is_err()
        );
        w.old
            .call("backup_key_set", json!({"code": code.display()}))
            .await
            .unwrap();
        let out = w
            .old
            .call("backup_export", json!({"name":"Alice","sealed":true}))
            .await
            .unwrap();
        let container = out["container"].as_str().unwrap();
        // The state holds the root, never the code (nor its 60 symbols), in any form.
        let saved = serde_json::to_string(&w.old.state).unwrap();
        let shown = code.display();
        assert!(!saved.contains(&shown));
        assert!(!saved.contains(&shown.replace('-', "")[..60]));
        let now = w.old.now + 1_000;
        let (r, data) = restore_args(json!({"container": container, "code": shown}), now)
            .await
            .unwrap();
        assert_eq!(data["name"], "Alice");
        // A restored phone keeps no key: the backup setting is Off (spec 7.1, item 5).
        assert_eq!(backup_of(&r)["key_held"], false);
        // A wrong code and a damaged container give one answer.
        let other = RecoveryCode::generate().display();
        let e1 = restore_args(json!({"container": container, "code": other}), now)
            .await
            .err()
            .unwrap();
        let mut damaged = bytes::decode(container, 3_000_000).unwrap();
        damaged[100] ^= 1;
        let e2 = restore_args(
            json!({"container": bytes::encode(&damaged), "code": shown}),
            now,
        )
        .await
        .err()
        .unwrap();
        assert_eq!(e1.to_string(), "That code does not open this backup.");
        assert_eq!(e1.to_string(), e2.to_string());
        // Turning the mode off deletes the key.
        w.old.call("backup_key_clear", json!({})).await.unwrap();
        assert_eq!(backup_of(&w.old)["key_held"], false);
        assert!(
            w.old
                .call("backup_export", json!({"sealed":true}))
                .await
                .is_err()
        );
    });
}

// ------------------------------------------------------------------------ the notice, the friend ---

#[test]
fn a_genuine_notice_retires_the_old_session_and_the_friend_answers() {
    futures::executor::block_on(async {
        let mut w = world().await;
        // A message queued for the old phone before the notice.
        let fid = w.friend.view()["contacts"][0]["id"].clone();
        w.friend
            .call("send", json!({"contact": fid, "text": "hello old phone"}))
            .await
            .unwrap();
        assert!(!w.friend.state.crypto.sessions.0.is_empty());
        let now = w.old.now + 1_000;
        let (mut r, _) = restore(&w.backup, now).await.unwrap();
        w.friend.now = now;
        r.now = now;
        let results = deliver_all(&mut r, &mut w.friend).await;
        assert_eq!(results.len(), 1);
        let got = results[0].as_ref().unwrap();
        assert_eq!(got["backup"]["notice"], "accepted");
        // The old session is gone, the friend is kept, the queued message is cancelled and marked.
        assert!(w.friend.state.crypto.sessions.0.is_empty());
        let v = w.friend.view();
        assert_eq!(v["contacts"].as_array().unwrap().len(), 1);
        assert_eq!(v["contacts"][0]["reconnecting"], true);
        assert_eq!(v["messages"][0]["status"], "Session retired · unconfirmed");
        // Only the kind 2 reply is queued now (the retired message is cancelled).
        assert_eq!(v["queued"], 1);
        // The reply reaches the restored phone, which moves to awaiting_bootstrap.
        let back = deliver_all(&mut w.friend, &mut r).await;
        assert_eq!(back[0].as_ref().unwrap()["backup"]["reply"], "valid");
        assert_eq!(phase_of(&r), "awaiting_bootstrap");
        assert_eq!(backup_of(&r)["restored"][0]["hint_set"], true);
        // The friend has recorded what it must do next, and sends nothing more by itself.
        assert_eq!(
            backup_of(&w.friend)["sessions_pending"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    });
}

#[test]
fn a_crash_before_the_commit_leaves_the_state_as_it_was() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let now = w.old.now + 1_000;
        let (mut r, _) = restore(&w.backup, now).await.unwrap();
        w.friend.now = now;
        let packets = r.envelopes().await;
        let before = friend_state(&w.friend);
        // The host runs the operation but never commits it (a crash): the stored state is the old one.
        let _ = transact(
            Some(w.friend.state.clone()),
            "receive",
            &json!({"bytes": packets[0]["bytes"]}),
            now,
        )
        .await
        .unwrap();
        assert_eq!(friend_state(&w.friend), before);
        // A friend store rolled back to before the notice accepts the same notice a second time: it
        // draws fresh randomness (a different reply, a different hint) and makes no session, so no
        // message key can repeat from this step (spec 9.5, item 6; B5).
        let run_once = || async {
            let (mut s, data) = transact(
                Some(w.friend.state.clone()),
                "receive",
                &json!({"bytes": packets[0]["bytes"]}),
                now,
            )
            .await
            .unwrap();
            assert_eq!(data["backup"]["notice"], "accepted");
            assert!(s.crypto.sessions.0.is_empty());
            let sent = s.take_new_outbox();
            assert_eq!(sent.len(), 1);
            sent[0].bytes.clone()
        };
        let (first_reply, second_reply) = (run_once().await, run_once().await);
        assert_ne!(first_reply, second_reply);
        // Running it again from that stored state gives the same acceptance.
        let again = w
            .friend
            .call("receive", json!({"bytes": packets[0]["bytes"]}))
            .await
            .unwrap();
        assert_eq!(again["backup"]["notice"], "accepted");
        // A restart after the commit resumes in the stored state.
        w.friend.restart();
        assert_eq!(w.friend.view()["contacts"][0]["reconnecting"], true);
        assert_eq!(
            backup_of(&w.friend)["sessions_pending"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    });
}

#[test]
fn an_exact_repeat_answers_with_the_stored_reply_at_most_once_an_hour() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let now = w.old.now + 1_000;
        let (r, _) = restore(&w.backup, now).await.unwrap();
        w.friend.now = now;
        let notice = notice_of(&r);
        let first = friend_gets(&mut w, &notice.encode(), now).await.unwrap();
        assert_eq!(first["backup"]["notice"], "accepted");
        // Custody removes the reply; the same notice again (a retry) within the hour sends nothing.
        for p in w.friend.envelopes().await {
            w.friend
                .call("ack", json!({"key": p["key"]}))
                .await
                .unwrap();
        }
        assert_eq!(w.friend.envelopes().await.len(), 0);
        let again = friend_gets(&mut w, &notice.encode(), now + 5)
            .await
            .unwrap();
        assert_eq!(again["backup"]["notice"], "repeat");
        assert_eq!(w.friend.envelopes().await.len(), 0);
        // After an hour it is sent once more, and not twice.
        w.friend.now = now + HOUR + 10;
        friend_gets(&mut w, &notice.encode(), now + HOUR + 10)
            .await
            .unwrap();
        assert_eq!(w.friend.envelopes().await.len(), 1);
        friend_gets(&mut w, &notice.encode(), now + HOUR + 20)
            .await
            .unwrap();
        assert_eq!(w.friend.envelopes().await.len(), 1);
    });
}

#[test]
fn a_notice_made_in_week_w_is_accepted_in_week_w_plus_4_and_not_after_30_days() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let t0 = w.old.now + 1_000;
        let (mut r, _) = restore(&w.backup, t0).await.unwrap();
        // The first send is never received. 28 days later (week + 4) the tick sends it again under
        // the new week's label, and the friend, who deleted the old week's secret, accepts it.
        let later = t0 + 28 * DAY;
        r.now = later;
        w.friend.now = later;
        let t = r.call("backup_tick", json!({})).await.unwrap();
        assert_eq!(t["sent"], 1);
        let results = deliver_all(&mut r, &mut w.friend).await;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].as_ref().unwrap()["backup"]["notice"], "accepted");

        // A second world where nothing is heard until 31 days: nothing is sent, the deadline passes.
        let mut w2 = world().await;
        let t0 = w2.old.now + 1_000;
        let (mut r2, _) = restore(&w2.backup, t0).await.unwrap();
        r2.now = t0 + 31 * DAY;
        w2.friend.now = t0 + 31 * DAY;
        let t = r2.call("backup_tick", json!({})).await.unwrap();
        assert_eq!(t["sent"], 0);
        assert_eq!(phase_of(&r2), "needs_scan");
        assert_eq!(r2.view()["queued"], 0);
        assert!(r2.state.crypto.signed.0.is_empty() && r2.state.crypto.pq.0.is_empty());
        // And a notice created 31 days ago is out of date when it does arrive.
        let old = notice_for(&w2, 5, t0);
        let raw = to_friend(&w2, &old.encode(), t0 + 31 * DAY);
        let err = receive_raw(&mut w2.friend, &raw).await.err().unwrap();
        assert!(err.to_string().contains("out of date"), "{err}");
    });
}

#[test]
fn retries_go_hourly_then_daily_and_a_reply_stops_them() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let t0 = w.old.now + 1_000;
        let (mut r, _) = restore(&w.backup, t0).await.unwrap();
        r.now = t0 + HOUR - 1;
        assert_eq!(r.call("backup_tick", json!({})).await.unwrap()["sent"], 0);
        r.now = t0 + HOUR;
        assert_eq!(r.call("backup_tick", json!({})).await.unwrap()["sent"], 1);
        r.now = t0 + HOUR + DAY - 1;
        assert_eq!(r.call("backup_tick", json!({})).await.unwrap()["sent"], 0);
        r.now = t0 + HOUR + DAY;
        assert_eq!(r.call("backup_tick", json!({})).await.unwrap()["sent"], 1);
        // Only one notice envelope is ever queued for a friend (a resend replaces an unsent one).
        assert_eq!(r.view()["queued"], 1);
        // The friend answers; the answer stops the retries.
        w.friend.now = r.now;
        deliver_all(&mut r, &mut w.friend).await;
        deliver_all(&mut w.friend, &mut r).await;
        assert_eq!(r.view()["queued"], 0);
        r.now += 5 * DAY;
        assert_eq!(r.call("backup_tick", json!({})).await.unwrap()["sent"], 0);
    });
}

// ----------------------------------------------------------------------- late and crossed replies ---

#[test]
fn late_duplicate_crossed_and_after_scan_replies_never_move_a_state_backwards() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let t0 = w.old.now + 1_000;
        let (mut r, _) = restore(&w.backup, t0).await.unwrap();
        w.friend.now = t0;
        deliver_all(&mut r, &mut w.friend).await;
        let replies = w.friend.envelopes().await;
        let reply_raw = bytes::decode(replies[0]["bytes"].as_str().unwrap(), 70_000).unwrap();
        // Row 4: the first reply raises notice_sent to awaiting_bootstrap.
        receive_raw(&mut r, &reply_raw).await.unwrap();
        assert_eq!(phase_of(&r), "awaiting_bootstrap");
        let stable = backup_of(&r);
        // Row 4a: the same reply again changes nothing.
        receive_raw(&mut r, &reply_raw).await.unwrap();
        assert_eq!(backup_of(&r), stable);

        // Row 4c, crossed: a second restore's notice is the one the friend now answers. Whatever
        // the friend sends for it, when it reaches the first phone nothing moves.
        let (mut r2, _) = restore(&w.backup, t0 + 3_000).await.unwrap();
        w.friend.now = t0 + 3_000;
        r2.now = t0 + 3_000;
        deliver_all(&mut r2, &mut w.friend).await;
        r.now = t0 + 3_000;
        for p in w.friend.envelopes().await {
            let _ = r.call("receive", json!({"bytes": p["bytes"]})).await;
            assert_eq!(backup_of(&r)["restored"], stable["restored"]);
        }

        // After needs_scan, a fresh reply (made as the friend) is dropped and changes nothing.
        r.now = t0 + 31 * DAY;
        r.call("backup_tick", json!({})).await.unwrap();
        assert_eq!(phase_of(&r), "needs_scan");
        let n = notice_of(&r);
        let friend_pair = w.friend.state.crypto.identity.pair().unwrap();
        let reply = Reply::sign(&friend_pair, n.epoch, n.digest(), [4; 16], r.now);
        let raw = from_friend(&w, &reply.encode(), r.now);
        let _ = receive_raw(&mut r, &raw).await;
        assert_eq!(phase_of(&r), "needs_scan");
        // The hint set by the first reply is untouched, not replaced.
        assert_eq!(backup_of(&r)["restored"][0]["hint_set"], true);
    });
}

#[test]
fn replies_are_refused_for_other_epochs_digests_signers_and_windows() {
    futures::executor::block_on(async {
        let w = world().await;
        let t0 = w.old.now + 1_000;
        let (mut r, _) = restore(&w.backup, t0).await.unwrap();
        r.now = t0;
        let n = notice_of(&r);
        let fp = w.friend.state.crypto.identity.pair().unwrap();
        let hostile = IdentityKeyPair::generate(&mut OsRng.unwrap_err());
        // Four attempts a day are charged, so the first four are one day and the rest the next.
        let cases: Vec<(&str, Reply)> = vec![
            (
                "epoch",
                Reply::sign(&fp, n.epoch + 1, n.digest(), [4; 16], t0),
            ),
            ("digest", Reply::sign(&fp, n.epoch, [9; 32], [4; 16], t0)),
            (
                "signer",
                Reply::sign(&hostile, n.epoch, n.digest(), [4; 16], t0),
            ),
            (
                "early",
                Reply::sign(&fp, n.epoch, n.digest(), [4; 16], t0 - 1),
            ),
            (
                "late",
                Reply::sign(&fp, n.epoch, n.digest(), [4; 16], t0 + 31 * DAY),
            ),
        ];
        for (i, (why, reply)) in cases.into_iter().enumerate() {
            r.now = t0 + (i as u64) * (DAY + 10);
            let before = backup_of(&r);
            let raw = from_friend(&w, &reply.encode(), r.now);
            assert!(receive_raw(&mut r, &raw).await.is_err(), "{why}");
            assert_eq!(backup_of(&r), before, "{why}");
            assert_eq!(phase_of(&r), "notice_sent", "{why}");
        }
        // A reply of the wrong length is not a reply.
        r.now = t0 + 6 * DAY;
        let mut long = Reply::sign(&fp, n.epoch, n.digest(), [4; 16], t0 + 5).encode();
        long.push(0);
        assert!(person_gets(&mut r, &w, &long).await.is_err());
        // The right one works.
        r.now = t0 + 7 * DAY;
        let ok = Reply::sign(&fp, n.epoch, n.digest(), [4; 16], t0 + 5);
        person_gets(&mut r, &w, &ok.encode()).await.unwrap();
        assert_eq!(phase_of(&r), "awaiting_bootstrap");
    });
}

// ------------------------------------------------------------------------- refusals on the friend ---

#[test]
fn a_bad_notice_changes_nothing_on_the_friends_phone() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let base = w.old.now + 1_000;
        w.friend.now = base;
        let before = friend_state(&w.friend);
        let paired_at = w.body.friends[0].paired_at;

        // Each case is tried on a day of its own, so the four-a-day limit is not what refuses it.
        type Make = Box<dyn Fn(&World, u64) -> Vec<u8>>;
        let cases: Vec<(&str, Make)> = vec![
            (
                "recipient",
                Box::new(|w, t| {
                    let mut n = notice_for(w, t / 1000, t);
                    n.recipient = key33(&IdentityKeyPair::generate(&mut OsRng.unwrap_err()));
                    resigned(w, n)
                }),
            ),
            (
                "forged signature",
                Box::new(|w, t| {
                    let mut n = notice_for(w, t / 1000, t);
                    n.signature[0] ^= 1;
                    n.encode()
                }),
            ),
            (
                "wrong identity",
                Box::new(|w, t| {
                    let other = IdentityKeyPair::generate(&mut OsRng.unwrap_err());
                    let (b, _, _) = notice::create_bundle(&other, 3, 3, t).unwrap();
                    Notice::sign(
                        &other,
                        t / 1000,
                        t,
                        w.body.friends[0].identity,
                        rand_16(),
                        b.encode(),
                        rand_16(),
                    )
                    .encode()
                }),
            ),
            (
                "bundle signature",
                Box::new(|w, t| {
                    let mut n = notice_for(w, t / 1000, t);
                    let last = n.bundle.len() - 1;
                    n.bundle[last] ^= 1;
                    resigned(w, n)
                }),
            ),
            ("purpose 1", Box::new(|w, t| wrong_purpose(w, 1, t))),
            ("purpose 2", Box::new(|w, t| wrong_purpose(w, 2, t))),
            ("zero epoch", Box::new(|w, t| notice_for(w, 0, t).encode())),
            (
                "before the pairing",
                Box::new(move |w, t| {
                    notice_for(w, t / 1000, paired_at.saturating_sub(10)).encode()
                }),
            ),
            (
                "created ahead",
                Box::new(|w, t| notice_for(w, t / 1000, t + 2 * DAY + 10_000).encode()),
            ),
            (
                "length",
                Box::new(|w, t| {
                    let mut b = notice_for(w, t / 1000, t).encode();
                    b.push(0);
                    b
                }),
            ),
        ];
        for (day, (why, make)) in cases.iter().enumerate() {
            let t = base + day as u64 * (DAY + 10);
            w.friend.now = t;
            let raw = to_friend(&w, &make(&w, t), t);
            assert!(receive_raw(&mut w.friend, &raw).await.is_err(), "{why}");
            let mut after = friend_state(&w.friend);
            after.3 = before.3.clone();
            assert_eq!(after, before, "{why}");
        }

        // The limit counts attempts, not successes: four bad ones, then a good one is refused.
        let t = base + 20 * DAY;
        w.friend.now = t;
        for _ in 0..4 {
            let mut n = notice_for(&w, t / 1000, t);
            n.signature[1] ^= 1;
            let raw = to_friend(&w, &n.encode(), t);
            assert!(receive_raw(&mut w.friend, &raw).await.is_err());
        }
        let good = notice_for(&w, t / 1000, t);
        let raw = to_friend(&w, &good.encode(), t);
        let err = receive_raw(&mut w.friend, &raw).await.err().unwrap();
        assert!(err.to_string().contains("too many"), "{err}");
        // A restart keeps the charge (it is durable); a new day gives four more.
        w.friend.restart();
        let err = receive_raw(&mut w.friend, &raw).await.err().unwrap();
        assert!(err.to_string().contains("too many"), "{err}");
        w.friend.now = t + DAY + 10;
        let fresh = notice_for(&w, (t + DAY) / 1000, t + DAY + 10);
        let raw = to_friend(&w, &fresh.encode(), t + DAY + 10);
        let ok = receive_raw(&mut w.friend, &raw).await.unwrap();
        assert_eq!(ok["backup"]["notice"], "accepted");
    });
}

#[test]
fn epoch_ordering_lower_equal_future_and_replays() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let now = w.old.now + 1_000;
        w.friend.now = now;
        let e = now / 1000;
        // Accept epoch e.
        let first = notice_for(&w, e, now);
        let raw = to_friend(&w, &first.encode(), now);
        assert_eq!(
            receive_raw(&mut w.friend, &raw).await.unwrap()["backup"]["notice"],
            "accepted"
        );
        let settled = friend_state(&w.friend);
        // A lower epoch: refused without effect.
        let t = now + DAY;
        w.friend.now = t;
        let lower = notice_for(&w, e - 1, t);
        assert!(friend_gets(&mut w, &lower.encode(), t).await.is_err());
        // The same epoch with a different digest: shown as a conflict only after the signature
        // verified, and nothing is applied (the first is kept).
        let t = now + 2 * DAY;
        w.friend.now = t;
        let rival = notice_for(&w, e, t);
        let c = friend_gets(&mut w, &rival.encode(), t).await.unwrap();
        assert_eq!(c["backup"]["notice"], "conflict");
        assert_eq!(
            backup_of(&w.friend)["conflicts"].as_array().unwrap().len(),
            1
        );
        let after = friend_state(&w.friend);
        assert_eq!((after.0, after.2), (settled.0, settled.2));
        // A forged "conflict" (a bad signature at the same epoch) records nothing new.
        let t = now + 3 * DAY;
        w.friend.now = t;
        let mut forged = notice_for(&w, e, t);
        forged.signature[3] ^= 1;
        assert!(friend_gets(&mut w, &forged.encode(), t).await.is_err());
        assert_eq!(backup_of(&w.friend)["conflicts"][0]["at"], now + 2 * DAY);
        // An exact replay of the first: answered as a repeat, no second session request.
        let t = now + 4 * DAY;
        w.friend.now = t;
        let rep = friend_gets(&mut w, &first.encode(), t).await.unwrap();
        assert_eq!(rep["backup"]["notice"], "repeat");
        // A higher epoch is accepted (the person moved again) and clears the conflict.
        let t = now + 5 * DAY;
        w.friend.now = t;
        let higher = notice_for(&w, e + 10, t);
        assert_eq!(
            friend_gets(&mut w, &higher.encode(), t).await.unwrap()["backup"]["notice"],
            "accepted"
        );
        assert!(
            backup_of(&w.friend)["conflicts"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn a_future_epoch_is_held_then_applied_when_time_catches_up_and_dropped_after_30_days() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let now = w.old.now + 1_000;
        w.friend.now = now;
        let epoch = now / 1000 + 4 * 86_400;
        let n = notice_for(&w, epoch, now);
        let held = friend_gets(&mut w, &n.encode(), now).await.unwrap();
        assert_eq!(held["backup"]["notice"], "held");
        assert_eq!(w.friend.view()["contacts"][0]["ready"], true);
        // Not yet in range a day later (the bound is two days ahead of the clock).
        w.friend.now = now + DAY;
        let t = w.friend.call("backup_tick", json!({})).await.unwrap();
        assert_eq!(t["held_applied"], 0);
        assert_eq!(w.friend.view()["contacts"][0]["ready"], true);
        // Two days later the epoch is within two days of the clock; it is applied.
        w.friend.now = now + 2 * DAY;
        let t = w.friend.call("backup_tick", json!({})).await.unwrap();
        assert_eq!(t["held_applied"], 1);
        assert_eq!(w.friend.view()["contacts"][0]["reconnecting"], true);

        // At most two are held per contact, the highest kept.
        let mut w2 = world().await;
        let now = w2.old.now + 1_000;
        w2.friend.now = now;
        for k in 0..3 {
            let n = notice_for(&w2, now / 1000 + 10 * 86_400 + k, now);
            let raw = to_friend(&w2, &n.encode(), now);
            receive_raw(&mut w2.friend, &raw).await.unwrap();
        }
        let v = serde_json::to_value(&w2.friend.state).unwrap();
        let id = w2.friend.view()["contacts"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(v["backup"]["held"][&id].as_array().unwrap().len(), 2);
        // A held notice is dropped 30 days after it was received.
        w2.friend.now = now + 31 * DAY;
        w2.friend.call("backup_tick", json!({})).await.unwrap();
        let v = serde_json::to_value(&w2.friend.state).unwrap();
        assert!(v["backup"]["held"].as_object().unwrap().is_empty());
    });
}

#[test]
fn a_strangers_notice_and_a_copied_identity_create_no_contact() {
    futures::executor::block_on(async {
        let mut w = world().await;
        // A stranger restores a body that names the friend but holds a made-up pair secret.
        let mut fake = w.body.clone();
        fake.friends[0].pair.as_mut().unwrap().secret = [0x77; 32];
        let fake_b64 = bytes::encode(&fake.encode().unwrap());
        let now = w.old.now + 1_000;
        let (mut stranger, _) = restore(&fake_b64, now).await.unwrap();
        w.friend.now = now;
        let results = deliver_all(&mut stranger, &mut w.friend).await;
        assert!(results[0].is_err());
        assert_eq!(w.friend.view()["contacts"].as_array().unwrap().len(), 1);
        assert_eq!(w.friend.view()["contacts"][0]["ready"], true);
        // A restored phone has no contact and cannot make one: nothing it receives creates one,
        // it has no invitation, and sending to a restored friend is refused.
        let (mut r, data) = restore(&w.backup, now).await.unwrap();
        assert!(r.view()["contacts"].as_array().unwrap().is_empty());
        assert!(r.view()["offer"].is_null());
        let id = data["friends"][0]["id"].clone();
        assert!(
            r.call("send", json!({"contact": id, "text": "hi"}))
                .await
                .is_err()
        );
        // A notice from someone who is not among its restored friends is not read.
        let (mut other, _) = restore(&fake_b64, now).await.unwrap();
        let results = deliver_all(&mut other, &mut r).await;
        assert!(results[0].is_err());
        assert!(r.view()["contacts"].as_array().unwrap().is_empty());
    });
}

// --------------------------------------------------------------------------------- the old phone ---

#[test]
fn the_old_phone_locks_on_a_higher_epoch_and_stays_locked_after_a_restart() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let now = w.old.now + 1_000;
        let (mut r, _) = restore(&w.backup, now).await.unwrap();
        w.friend.now = now;
        w.old.now = now;
        deliver_all(&mut r, &mut w.friend).await;
        // The old phone, not knowing, sends to the friend, who has retired that session.
        let oid = w.old.view()["contacts"][0]["id"].clone();
        w.old
            .call("send", json!({"contact": oid, "text": "still me"}))
            .await
            .unwrap();
        let results = deliver_all(&mut w.old, &mut w.friend).await;
        // The failed inner decryption is obsolete traffic: dropped, no session made, and one kind 3.
        assert!(results[0].is_err());
        assert!(w.friend.state.crypto.sessions.0.is_empty());
        // The friend's kind 3 reaches the old phone, which locks.
        let results = deliver_all(&mut w.friend, &mut w.old).await;
        assert!(
            results
                .iter()
                .any(|r| r.as_ref().is_ok_and(|v| v["backup"]["moved"] == true))
        );
        assert_eq!(backup_of(&w.old)["moved"]["epoch"], now / 1000);
        assert!(
            w.old
                .call("send", json!({"contact": oid, "text": "again"}))
                .await
                .err()
                .unwrap()
                .to_string()
                .contains("moved")
        );
        assert!(w.old.call("offer", json!({})).await.is_err());
        // Views still work, and the lock survives a restart.
        w.old.restart();
        assert_eq!(backup_of(&w.old)["moved"]["epoch"], now / 1000);
        assert!(w.old.call("pending", json!({})).await.is_err());
        assert!(w.old.call("view", json!({})).await.is_ok());
    });
}

#[test]
fn obsolete_traffic_is_limited_and_a_kind_3_is_sent_at_most_once_a_day() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let now = w.old.now + 1_000;
        let (mut r, _) = restore(&w.backup, now).await.unwrap();
        w.friend.now = now;
        w.old.now = now;
        deliver_all(&mut r, &mut w.friend).await;
        let oid = w.old.view()["contacts"][0]["id"].clone();
        let mut refused = 0;
        for i in 0..10 {
            w.old
                .call("send", json!({"contact": oid, "text": format!("m{i}")}))
                .await
                .unwrap();
            for result in deliver_all(&mut w.old, &mut w.friend).await {
                assert!(result.is_err());
                refused += 1;
            }
        }
        assert!(refused >= 10);
        // Eight failed inner trials an hour at most; beyond that dropped without inner work.
        let v = serde_json::to_value(&w.friend.state).unwrap();
        let id = w.friend.view()["contacts"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let slot = &v["backup"]["budget"]["slots"][format!("{id}:trial:hour")];
        assert_eq!(slot[1], 8);
        // The friend's queue holds its reply and at most one kind 3 for the whole day.
        assert!(w.friend.envelopes().await.len() <= 2);
    });
}

#[test]
fn the_old_phone_does_not_lock_for_a_lower_or_equal_epoch_a_forgery_or_another_identity() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let now = w.old.now + 1_000;
        w.old.now = now;
        let friend_key = w.body.friends[0].identity;
        let pair = w.old.state.crypto.identity.pair().unwrap();
        let other = IdentityKeyPair::generate(&mut OsRng.unwrap_err());
        let mk =
            |epoch: u64, signer: &IdentityKeyPair, recipient: [u8; 33], tweak: bool, at: u64| {
                let (b, _, _) = notice::create_bundle(signer, 5, 5, at).unwrap();
                let mut n = Notice::sign(
                    signer,
                    epoch,
                    at,
                    recipient,
                    rand_16(),
                    b.encode(),
                    rand_16(),
                );
                if tweak {
                    n.signature[0] ^= 1;
                }
                notice::superseded(&n.encode()).unwrap()
            };
        // The old phone's own epoch is 0: an equal one is refused (a real restore never makes 0,
        // but the old phone must refuse anything not greater than its own).
        let cases = vec![
            ("equal", mk(0, &pair, friend_key, false, now)),
            ("forged", mk(5, &pair, friend_key, true, now)),
            ("other identity", mk(5, &other, friend_key, false, now)),
            ("another recipient", mk(5, &pair, key33(&other), false, now)),
        ];
        for (why, plain) in cases {
            // Wrapped by the friend (sender = friend, recipient = the person) under the pair secret.
            let raw = from_friend(&w, &plain, now);
            assert!(receive_raw(&mut w.old, &raw).await.is_err(), "{why}");
            assert_eq!(backup_of(&w.old)["moved"], Value::Null, "{why}");
        }
        // The control: a valid one with a greater epoch does lock it (a day later, the four
        // attempts a day being used up by the refusals above).
        let later = now + DAY + 10;
        w.old.now = later;
        let raw = from_friend(&w, &mk(5, &pair, friend_key, false, later), later);
        let ok = receive_raw(&mut w.old, &raw).await.unwrap();
        assert_eq!(ok["backup"]["moved"], true);
    });
}

// ------------------------------------------------------------------------------ conflicts, twice ---

#[test]
fn two_restores_of_one_backup_in_one_second_are_a_conflict_not_a_winner() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let now = aligned(w.old.now);
        w.friend.now = now;
        let (mut r1, _) = restore(&w.backup, now).await.unwrap();
        let (mut r2, _) = restore(&w.backup, now + 10).await.unwrap();
        let a = deliver_all(&mut r1, &mut w.friend).await;
        assert_eq!(a[0].as_ref().unwrap()["backup"]["notice"], "accepted");
        let b = deliver_all(&mut r2, &mut w.friend).await;
        assert_eq!(b[0].as_ref().unwrap()["backup"]["notice"], "conflict");
        assert_eq!(
            backup_of(&w.friend)["conflicts"].as_array().unwrap().len(),
            1
        );
        // The first is kept: the friend's pending session request is still for the first.
        assert_eq!(
            backup_of(&w.friend)["sessions_pending"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    });
}

#[test]
fn a_later_restore_replaces_an_unfinished_exchange_and_an_earlier_one_is_refused() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let now = aligned(w.old.now);
        w.friend.now = now + 5_000;
        let (mut r1, _) = restore(&w.backup, now).await.unwrap();
        let (mut r2, _) = restore(&w.backup, now + 3_000).await.unwrap();
        let a = deliver_all(&mut r1, &mut w.friend).await;
        assert_eq!(a[0].as_ref().unwrap()["backup"]["notice"], "accepted");
        let first_tag =
            serde_json::to_value(&w.friend.state).unwrap()["backup"]["sessions"].clone();
        let b = deliver_all(&mut r2, &mut w.friend).await;
        assert_eq!(b[0].as_ref().unwrap()["backup"]["notice"], "accepted");
        let second_tag =
            serde_json::to_value(&w.friend.state).unwrap()["backup"]["sessions"].clone();
        assert_ne!(first_tag, second_tag);
        // The first restore's notice sent again is now lower: refused.
        let n1 = notice_of(&r1);
        let raw = to_friend(&w, &n1.encode(), now + 5_000);
        assert!(receive_raw(&mut w.friend, &raw).await.is_err());
    });
}

// --------------------------------------------------------------------------------- both restored ---

#[test]
fn when_both_phones_restore_the_smaller_identity_opens_and_the_larger_waits_a_day() {
    futures::executor::block_on(async {
        let mut w = world().await;
        let out = w
            .friend
            .call("backup_export", json!({"name":"Bob"}))
            .await
            .unwrap();
        let friend_backup = out["body"].as_str().unwrap().to_owned();
        let now = w.old.now + 1_000;
        let (mut ra, _) = restore(&w.backup, now).await.unwrap();
        let (mut rb, _) = restore(&friend_backup, now).await.unwrap();
        // Each restored phone receives the other's notice.
        let a_to_b = deliver_all(&mut ra, &mut rb).await;
        let b_to_a = deliver_all(&mut rb, &mut ra).await;
        for results in [&a_to_b, &b_to_a] {
            assert!(results.iter().any(|r| {
                r.as_ref()
                    .is_ok_and(|v| v["backup"]["notice"] == "accepted")
            }));
        }
        let a_smaller = key33(&ra.state.crypto.identity.pair().unwrap())
            < key33(&rb.state.crypto.identity.pair().unwrap());
        let (opener, waiter) = if a_smaller {
            (phase_of(&ra), phase_of(&rb))
        } else {
            (phase_of(&rb), phase_of(&ra))
        };
        // The smaller opens at once; the larger waits for it and never opens first.
        assert_eq!(opener, "bootstrapping");
        assert_eq!(waiter, "awaiting_bootstrap");
        // The larger one, with no bootstrap after 24 hours, opens its own as a fallback.
        let waiting = if a_smaller { &mut rb } else { &mut ra };
        waiting.now = now + DAY - 1;
        waiting.call("backup_tick", json!({})).await.unwrap();
        assert_eq!(phase_of(waiting), "awaiting_bootstrap");
        waiting.now = now + DAY + 10;
        waiting.call("backup_tick", json!({})).await.unwrap();
        assert_eq!(phase_of(waiting), "bootstrapping");
    });
}
