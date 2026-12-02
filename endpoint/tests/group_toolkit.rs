//! Group toolkit settings and admin controls (group mechanics 3): only the SuperAdmin changes
//! the toolkit settings, admins make admins, only the SuperAdmin removes one, a collective needs
//! at least two members and can vote to switch back, and a non-member is refused. Helpers are
//! copied from `group_member_names.rs`.
#![allow(dead_code)]
mod common;
use common::*;
use serde_json::{Value, json};
use yap_endpoint::bytes;
use yap_groups::{Body, Event};

fn run<F: std::future::Future>(f: F) -> F::Output {
    futures::executor::block_on(f)
}

fn member_hex(p: &Phone) -> String {
    let id = yap_groups::Identity::from_key_pair(p.state.crypto.identity.pair().unwrap());
    bytes::hex(&id.key().0)
}

/// `inviter` shows the group code, `joiner` scans it and asks to join; the sponsor's job runs.
async fn join(inviter: &mut Phone, joiner: &mut Phone, group: &str, link: u32) {
    inviter.call("offer", json!({})).await.unwrap();
    joiner.call("offer", json!({})).await.unwrap();
    inviter
        .call("group_invite", json!({"group": group}))
        .await
        .unwrap();
    let (qa, qb) = (
        inviter.view()["offer"]["qr"].clone(),
        joiner.view()["offer"]["qr"].clone(),
    );
    inviter
        .call("scan", json!({"qr": qb, "name": "Joiner"}))
        .await
        .unwrap();
    joiner
        .call(
            "scan",
            json!({"qr": qa, "name": "Inviter", "join_group": true}),
        )
        .await
        .unwrap();
    pump_link(inviter, joiner, link).await;
    let attempt = joiner.view()["groups"]["joins"][0]["attempt"].clone();
    let out = joiner
        .call("group_join_send", json!({"attempt": attempt}))
        .await
        .unwrap();
    for f in out["frames"].as_array().unwrap() {
        inviter
            .call(
                "link_frame",
                json!({"link":link,"kind":f["kind"],"bytes":f["bytes"]}),
            )
            .await
            .unwrap();
    }
    // The link is done: the host closes it on both phones.
    for p in [&mut *inviter, &mut *joiner] {
        p.call("link_lost", json!({"link": link})).await.unwrap();
    }
}

async fn carry(from: &mut Phone, to: &mut Phone) {
    for p in from.envelopes().await {
        let _ = to.call("receive", json!({"bytes": p["bytes"]})).await;
    }
}

/// Every phone does its housekeeping and every pair swaps what they have, a few times.
async fn settle(phones: &mut [&mut Phone]) {
    for _ in 0..5 {
        for p in phones.iter_mut() {
            p.call("group_tick", json!({})).await.unwrap();
        }
        let n = phones.len();
        for i in 0..n {
            for j in 0..n {
                if i != j {
                    let (a, b) = if i < j {
                        let (l, r) = phones.split_at_mut(j);
                        (&mut *l[i], &mut *r[0])
                    } else {
                        let (l, r) = phones.split_at_mut(i);
                        (&mut *r[0], &mut *l[j])
                    };
                    carry(a, b).await;
                }
            }
        }
    }
}

fn group_of(p: &Phone) -> Option<Value> {
    p.view()["groups"]["list"].as_array()?.first().cloned()
}

fn texts(p: &Phone, group: &str) -> Vec<String> {
    p.view()["groups"]["chats"][group]
        .as_array()
        .map(|c| {
            c.iter()
                .map(|m| m["text"].as_str().unwrap_or("").to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The hash of the newest `Propose` for `candidate` in this phone's log (the deepest one).
fn proposal_for(p: &Phone, candidate: &str) -> String {
    p.state
        .group_log_rows()
        .unwrap()
        .iter()
        .filter_map(|r| Some((r.depth, Event::decode(&r.event).ok()?)))
        .filter(|(_, e)| {
            matches!(&e.body, Body::Propose { request } if bytes::hex(&request.candidate.0) == candidate)
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, e)| bytes::hex(&e.hash()))
        .expect("a proposal for the candidate is in the log")
}

fn revocation_of(p: &Phone, target: &str) -> String {
    p.state
        .group_log_rows()
        .unwrap()
        .iter()
        .filter_map(|r| Event::decode(&r.event).ok())
        .filter_map(|e| match &e.body {
            Body::ProposeRevoke { target: t, .. } if bytes::hex(&t.0) == target => {
                Some(bytes::hex(&e.hash()))
            }
            _ => None,
        })
        .next_back()
        .expect("a removal proposal is in the log")
}

async fn admit(
    sponsor: &mut Phone,
    approver: &mut Phone,
    others: &mut [&mut Phone],
    candidate: &str,
    group: &str,
) {
    let mut all: Vec<&mut Phone> = vec![&mut *sponsor, &mut *approver];
    all.append(&mut others.iter_mut().map(|p| &mut **p).collect());
    settle(&mut all).await;
    let proposal = proposal_for(approver, candidate);
    let open = approver.view()["groups"]["list"][0]["requests"].clone();
    assert_eq!(
        open.as_array().unwrap().len(),
        1,
        "one open request: {open}"
    );
    assert_eq!(open[0]["candidate"], candidate);
    assert_eq!(open[0]["approved_by_me"], false);
    approver
        .call(
            "group_approve",
            json!({"group": group, "proposal": proposal, "age_ms": 1_000}),
        )
        .await
        .unwrap();
    let mut all: Vec<&mut Phone> = vec![&mut *sponsor, &mut *approver];
    all.append(&mut others.iter_mut().map(|p| &mut **p).collect());
    settle(&mut all).await;
    sponsor
        .call(
            "group_admit",
            json!({"group": group, "proposal": proposal, "age_ms": 60_000}),
        )
        .await
        .unwrap();
}

async fn made(a: &mut Phone, b: &mut Phone) -> String {
    let made = a
        .call("group_create", json!({"minutes": 1, "name": "Walkers"}))
        .await
        .unwrap();
    let group = made["group"].as_str().unwrap().to_owned();
    join(a, b, &group, 1).await;
    settle(&mut [&mut *a, &mut *b]).await;
    group
}

async fn call_name(p: &mut Phone, name: &str) {
    p.call("pair_tick", json!({"links": [], "my_name": name}))
        .await
        .unwrap();
}

fn people(p: &Phone) -> Vec<(String, String)> {
    p.view()["groups"]["list"][0]["people"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["name"].as_str().unwrap().to_owned(),
                m["role"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn looks_like_a_key(text: &str) -> bool {
    let run = text
        .split(|c: char| !c.is_ascii_hexdigit())
        .map(str::len)
        .max()
        .unwrap_or(0);
    run >= 8 && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// Whether an authored call went into the log. A refusal is either an error or `valid: false`.
async fn accepted(p: &mut Phone, op: &str, args: Value) -> bool {
    match p.call(op, args).await {
        Ok(out) => out["valid"] == true,
        Err(_) => false,
    }
}

fn group_view(p: &Phone) -> Value {
    group_of(p).expect("the phone has a group")
}

fn person<'a>(g: &'a Value, key: &str) -> &'a Value {
    g["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["key"] == key)
        .expect("that member is listed")
}

#[test]
fn the_view_says_who_may_change_what() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        let _ = made(&mut a, &mut b).await;
        let (ga, gb) = (group_view(&a), group_view(&b));
        assert_eq!(ga["my_role"], "superadmin");
        assert_eq!(ga["can_change_settings"], true);
        assert_eq!(ga["can_turn_on_collective"], true, "two members is enough");
        assert_eq!(ga["settings"]["rejection_review"], false);
        assert_eq!(ga["settings"]["minutes"], 1);
        assert_eq!(gb["my_role"], "member");
        assert_eq!(gb["can_change_settings"], false);
        assert_eq!(gb["can_turn_on_collective"], false);
        assert_eq!(gb["can_vote_settings"], false);
        // The SuperAdmin may make the other member an admin; nobody has a button for the SuperAdmin.
        let hb = member_hex(&b);
        assert_eq!(person(&ga, &hb)["can_make_admin"], true);
        assert_eq!(person(&ga, &hb)["can_remove_admin"], false);
        let ha = member_hex(&a);
        assert_eq!(person(&gb, &ha)["can_make_admin"], false);
        assert_eq!(person(&gb, &ha)["can_remove_admin"], false);
    });
}

#[test]
fn only_the_superadmin_changes_the_toolkit_settings() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        let group = made(&mut a, &mut b).await;
        assert!(
            !accepted(
                &mut b,
                "group_change_settings",
                json!({"group": group, "group_scramble": true})
            )
            .await,
            "an ordinary member is refused"
        );
        assert_eq!(group_view(&b)["settings"]["group_scramble"], false);
        // Even a made admin cannot: the toolkit is the SuperAdmin's alone.
        let hb = member_hex(&b);
        assert!(
            accepted(
                &mut a,
                "group_set_admin",
                json!({"group": group, "target": hb, "admin": true})
            )
            .await
        );
        settle(&mut [&mut a, &mut b]).await;
        assert_eq!(group_view(&b)["my_role"], "admin");
        assert_eq!(group_view(&b)["can_change_settings"], false);
        assert!(
            !accepted(
                &mut b,
                "group_change_settings",
                json!({"group": group, "group_revoking": false})
            )
            .await
        );
        // The SuperAdmin can, and what they leave out stays as it was.
        assert!(
            accepted(
                &mut a,
                "group_change_settings",
                json!({"group": group, "independent_approval": false, "minutes": 15})
            )
            .await
        );
        settle(&mut [&mut a, &mut b]).await;
        for p in [&a, &b] {
            let g = group_view(p);
            let s = &g["settings"];
            assert_eq!(s["independent_approval"], false);
            assert_eq!(s["minutes"], 15);
            assert_eq!(s["group_revoking"], true);
            assert_eq!(s["group_scramble"], false);
            assert_eq!(s["rejection_review"], false);
        }
        // A normal group has no group scramble, even for the SuperAdmin.
        assert!(
            !accepted(
                &mut a,
                "group_change_settings",
                json!({"group": group, "group_scramble": true})
            )
            .await
        );
        // An unchanged request is not a change.
        assert!(
            !accepted(&mut a, "group_change_settings", json!({"group": group})).await,
            "nothing to change"
        );
        // A window outside 1 to 60 minutes is refused.
        assert!(
            !accepted(
                &mut a,
                "group_change_settings",
                json!({"group": group, "minutes": 90})
            )
            .await
        );
    });
}

#[test]
fn admin_rules() {
    run(async {
        let now = now_ms();
        let (mut a, mut b, mut c) = (
            Phone::new(now).await,
            Phone::new(now).await,
            Phone::new(now).await,
        );
        let (ha, hb, hc) = (member_hex(&a), member_hex(&b), member_hex(&c));
        let group = made(&mut a, &mut b).await;
        join(&mut a, &mut c, &group, 2).await;
        admit(&mut a, &mut b, &mut [&mut c], &hc, &group).await;
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let set = |g: &str, t: &str, admin: bool| json!({"group": g, "target": t, "admin": admin});
        // A plain member cannot make anyone an admin.
        assert!(!accepted(&mut c, "group_set_admin", set(&group, &hb, true)).await);
        // The SuperAdmin makes b an admin; b then makes c one.
        assert!(accepted(&mut a, "group_set_admin", set(&group, &hb, true)).await);
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let gb = group_view(&b);
        assert_eq!(gb["my_role"], "admin");
        assert_eq!(person(&gb, &hc)["can_make_admin"], true);
        assert_eq!(person(&gb, &hc)["can_remove_admin"], false);
        assert!(accepted(&mut b, "group_set_admin", set(&group, &hc, true)).await);
        settle(&mut [&mut a, &mut b, &mut c]).await;
        let gb = group_view(&b);
        assert_eq!(person(&gb, &hc)["role"], "admin");
        // An ordinary admin cannot remove an admin, and nobody touches the SuperAdmin's role.
        assert_eq!(person(&gb, &hc)["can_remove_admin"], false);
        assert!(!accepted(&mut b, "group_set_admin", set(&group, &hc, false)).await);
        assert!(!accepted(&mut b, "group_set_admin", set(&group, &ha, false)).await);
        assert!(!accepted(&mut c, "group_set_admin", set(&group, &ha, false)).await);
        // The SuperAdmin removes an admin.
        let ga = group_view(&a);
        assert_eq!(person(&ga, &hc)["can_remove_admin"], true);
        assert!(accepted(&mut a, "group_set_admin", set(&group, &hc, false)).await);
        settle(&mut [&mut a, &mut b, &mut c]).await;
        for p in [&a, &b, &c] {
            let g = group_view(p);
            assert_eq!(person(&g, &hc)["role"], "member");
        }
        // Making someone who is already an admin is refused.
        assert!(!accepted(&mut a, "group_set_admin", set(&group, &hb, true)).await);
    });
}

#[test]
fn a_collective_needs_two_members_and_can_vote_back() {
    run(async {
        let now = now_ms();
        // One member left: the switch is not offered and the engine refuses it.
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        let group = made(&mut a, &mut b).await;
        assert!(accepted(&mut b, "group_leave", json!({"group": group})).await);
        settle(&mut [&mut a, &mut b]).await;
        let g = group_view(&a);
        assert_eq!(g["members"], 1);
        assert_eq!(g["can_turn_on_collective"], false);
        assert!(
            !accepted(
                &mut a,
                "group_change_settings",
                json!({"group": group, "rejection_review": true})
            )
            .await,
            "a collective needs at least 2 members"
        );
        assert_eq!(group_view(&a)["settings"]["rejection_review"], false);

        // With two members it works, every admin role ends and nobody holds the toolkit.
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        let group = made(&mut a, &mut b).await;
        assert!(
            accepted(
                &mut a,
                "group_change_settings",
                json!({"group": group, "rejection_review": true})
            )
            .await
        );
        settle(&mut [&mut a, &mut b]).await;
        // Group scramble is a collective's setting: the members vote it on, and later off.
        for on in [true, false] {
            assert!(
                accepted(
                    &mut a,
                    "group_propose_settings",
                    json!({"group": group, "group_scramble": on})
                )
                .await
            );
            settle(&mut [&mut a, &mut b]).await;
            let proposal = group_view(&b)["settings_votes"][0]["proposal"].clone();
            assert!(
                accepted(
                    &mut b,
                    "group_vote_settings",
                    json!({"group": group, "proposal": proposal})
                )
                .await
            );
            settle(&mut [&mut a, &mut b]).await;
            for p in [&a, &b] {
                assert_eq!(group_view(p)["settings"]["group_scramble"], on);
            }
        }
        for p in [&a, &b] {
            let g = group_view(p);
            assert_eq!(g["collective"], true);
            assert_eq!(g["settings"]["rejection_review"], true);
            assert_eq!(g["my_role"], "member");
            assert_eq!(g["can_change_settings"], false);
            assert_eq!(g["can_vote_settings"], true);
        }
        assert!(
            !accepted(
                &mut a,
                "group_change_settings",
                json!({"group": group, "group_scramble": true})
            )
            .await,
            "a collective has no SuperAdmin"
        );

        // The members vote to switch it back.
        assert!(
            accepted(
                &mut a,
                "group_propose_settings",
                json!({"group": group, "rejection_review": false})
            )
            .await
        );
        settle(&mut [&mut a, &mut b]).await;
        let votes = group_view(&b)["settings_votes"].clone();
        assert_eq!(votes.as_array().unwrap().len(), 1, "{votes}");
        assert_eq!(votes[0]["settings"]["rejection_review"], false);
        assert_eq!(votes[0]["voted"], false);
        assert_eq!(votes[0]["can_vote"], true);
        let proposal = votes[0]["proposal"].clone();
        assert!(
            accepted(
                &mut b,
                "group_vote_settings",
                json!({"group": group, "proposal": proposal})
            )
            .await
        );
        settle(&mut [&mut a, &mut b]).await;
        for p in [&a, &b] {
            let g = group_view(p);
            assert_eq!(g["settings"]["rejection_review"], false);
            assert_eq!(g["settings_votes"].as_array().unwrap().len(), 0);
        }
    });
}

#[test]
fn a_non_member_is_refused() {
    run(async {
        let now = now_ms();
        // A phone that was never in the group has no log for it.
        let (mut a, mut b, mut stranger) = (
            Phone::new(now).await,
            Phone::new(now).await,
            Phone::new(now).await,
        );
        let group = made(&mut a, &mut b).await;
        let ha = member_hex(&a);
        let hb = member_hex(&b);
        assert!(
            !accepted(
                &mut stranger,
                "group_change_settings",
                json!({"group": group, "group_scramble": true})
            )
            .await
        );
        assert!(
            !accepted(
                &mut stranger,
                "group_set_admin",
                json!({"group": group, "target": hb, "admin": true})
            )
            .await
        );
        // A member who has left is refused too.
        assert!(accepted(&mut b, "group_leave", json!({"group": group})).await);
        assert!(
            !accepted(
                &mut b,
                "group_set_admin",
                json!({"group": group, "target": ha, "admin": true})
            )
            .await
        );
        assert!(
            !accepted(
                &mut b,
                "group_change_settings",
                json!({"group": group, "group_scramble": true})
            )
            .await
        );
        settle(&mut [&mut a, &mut b]).await;
        assert_eq!(group_view(&a)["settings"]["group_scramble"], false);
    });
}

#[test]
fn a_new_group_never_has_group_scramble() {
    run(async {
        let now = now_ms();
        let (mut a, mut b) = (Phone::new(now).await, Phone::new(now).await);
        let made = a
            .call(
                "group_create",
                json!({"minutes": 1, "name": "Walkers", "group_scramble": true}),
            )
            .await
            .unwrap();
        let group = made["group"].as_str().unwrap().to_owned();
        join(&mut a, &mut b, &group, 1).await;
        settle(&mut [&mut a, &mut b]).await;
        assert_eq!(group_view(&a)["settings"]["group_scramble"], false);
    });
}
