//! A friend's find can arrive before we have scanned them, and they do not repeat it once they have
//! started their side. The link must still pair, whichever phone has the smaller identity.
mod common;
use common::*;
use serde_json::{Value, json};
use std::collections::VecDeque;

/// Delivers frames both ways until nothing is left, with no further ticks.
async fn deliver_all(
    a: &mut Phone,
    b: &mut Phone,
    mut to_a: VecDeque<Value>,
    mut to_b: VecDeque<Value>,
) {
    for _ in 0..60 {
        if to_a.is_empty() && to_b.is_empty() {
            return;
        }
        if let Some(f) = to_b.pop_front() {
            let r = b
                .call(
                    "link_frame",
                    json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"B"}),
                )
                .await
                .unwrap();
            println!(
                "B kind {} -> {} frames, notes {}",
                f["kind"],
                r["frames"].as_array().unwrap().len(),
                r["notes"]
            );
            to_a.extend(r["frames"].as_array().unwrap().iter().cloned());
        }
        if let Some(f) = to_a.pop_front() {
            let r = a
                .call(
                    "link_frame",
                    json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"A"}),
                )
                .await
                .unwrap();
            println!(
                "A kind {} -> {} frames, notes {}",
                f["kind"],
                r["frames"].as_array().unwrap().len(),
                r["notes"]
            );
            to_b.extend(r["frames"].as_array().unwrap().iter().cloned());
        }
    }
    panic!("frames did not settle");
}

fn frames(v: &Value) -> VecDeque<Value> {
    v["frames"].as_array().unwrap().iter().cloned().collect()
}

#[test]
fn a_find_before_our_scan_still_pairs_in_either_identity_order() {
    futures::executor::block_on(async {
        let mut roles = [0u32; 2];
        for round in 0..12 {
            let mut a = Phone::new(now_ms()).await;
            let mut b = Phone::new(a.now).await;
            // B scans A and sends its find; A has not scanned yet.
            scan(&mut b, &a, "Alice").await;
            let fb = b
                .call("pair_tick", json!({"links":[1],"my_name":"B"}))
                .await
                .unwrap();
            let mut to_b = VecDeque::new();
            let mut to_a = frames(&fb);
            deliver_all(&mut a, &mut b, std::mem::take(&mut to_a), VecDeque::new()).await;
            // A looks at the camera for a few seconds, scans B, and sends its own find. B does not repeat its find.
            a.now += 5_000;
            b.now += 5_000;
            let s = scan(&mut a, &b, "Bob").await;
            to_b.extend(frames(&s));
            let fa = a
                .call("pair_tick", json!({"links":[1],"my_name":"A"}))
                .await
                .unwrap();
            to_b.extend(frames(&fa));
            deliver_all(&mut a, &mut b, VecDeque::new(), to_b).await;
            let ready = |p: &Phone| p.view()["contacts"][0]["ready"] == true;
            assert!(ready(&a) && ready(&b), "round {round}: not paired");
            let initiator_is_a = {
                let (ia, ib) = (
                    a.view()["identity"].as_str().unwrap().to_owned(),
                    b.view()["identity"].as_str().unwrap().to_owned(),
                );
                ia < ib
            };
            roles[initiator_is_a as usize] += 1;
        }
        assert!(
            roles[0] > 0 && roles[1] > 0,
            "both identity orders were exercised: {roles:?}"
        );
    });
}

/// Both phones scan each other within two seconds and both finds cross on the link.
#[test]
fn a_crossed_mutual_scan_completes() {
    futures::executor::block_on(async {
        for round in 0..12 {
            let mut a = Phone::new(now_ms()).await;
            let mut b = Phone::new(a.now).await;
            let sa = scan(&mut a, &b, "Bob").await;
            let sb = scan(&mut b, &a, "Alice").await;
            let mut to_b = frames(&sa);
            let mut to_a = frames(&sb);
            to_b.extend(frames(
                &a.call("pair_tick", json!({"links":[1],"my_name":"A"}))
                    .await
                    .unwrap(),
            ));
            to_a.extend(frames(
                &b.call("pair_tick", json!({"links":[1],"my_name":"B"}))
                    .await
                    .unwrap(),
            ));
            deliver_all(&mut a, &mut b, to_a, to_b).await;
            assert!(
                a.view()["contacts"][0]["ready"] == true
                    && b.view()["contacts"][0]["ready"] == true,
                "round {round}"
            );
        }
    });
}

/// The initiator's first handshake is lost on the link. The responder keeps sending finds, and the
/// next one starts the handshake again within the deadline.
#[test]
fn a_lost_handshake_is_started_again_on_the_next_find() {
    futures::executor::block_on(async {
        for round in 0..6 {
            let mut a = Phone::new(now_ms()).await;
            let mut b = Phone::new(a.now).await;
            scan(&mut a, &b, "Bob").await;
            scan(&mut b, &a, "Alice").await;
            let mut lost = 0;
            pump_with(&mut a, &mut b, |_, _, f| {
                if f["kind"] == 17 && lost == 0 {
                    lost += 1;
                    true
                } else {
                    false
                }
            })
            .await;
            assert_eq!(
                lost, 1,
                "the first handshake frame was dropped (round {round})"
            );
            let ready = |p: &Phone| p.view()["contacts"][0]["ready"] == true;
            assert!(!ready(&a) && !ready(&b), "round {round}: not through yet");
            for _ in 0..3 {
                a.now += 11_000;
                b.now += 11_000;
                pump(&mut a, &mut b).await;
                if ready(&a) && ready(&b) {
                    break;
                }
            }
            assert!(ready(&a) && ready(&b), "round {round}: still not paired");
        }
    });
}

/// The code on screen is the code the endpoint holds, and it is the same after a restart.
#[test]
fn the_displayed_code_survives_a_restart_and_a_friend_can_scan_it() {
    futures::executor::block_on(async {
        let mut a = Phone::new(now_ms()).await;
        let mut b = Phone::new(a.now).await;
        let shown = a.view()["offer"]["qr"].as_str().unwrap().to_owned();
        a.restart();
        a.state.forget_live();
        assert_eq!(a.view()["offer"]["qr"].as_str().unwrap(), shown);
        scan(&mut b, &a, "Alice").await;
        a.restart();
        a.state.forget_live();
        assert_eq!(a.view()["offer"]["qr"].as_str().unwrap(), shown);
        scan(&mut a, &b, "Bob").await;
        a.now += 11_000;
        b.now += 11_000;
        pump(&mut a, &mut b).await;
        assert!(
            a.view()["contacts"][0]["ready"] == true && b.view()["contacts"][0]["ready"] == true
        );
    });
}
