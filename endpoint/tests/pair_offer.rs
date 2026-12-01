//! The pairing code on screen must survive what real phones do: a second scan of the same friend,
//! a link that drops, a code that has expired. A scan never fails with "create a fresh code first".
mod common;
use common::*;
use serde_json::json;

fn qr_of(p: &Phone) -> String {
    p.view()["offer"]["qr"].as_str().unwrap().to_owned()
}

/// The friend scans our code, a link drops, and then both phones scan each other again.
#[test]
fn a_second_scan_of_the_same_friend_keeps_our_code_and_pairing_completes() {
    futures::executor::block_on(async {
        let mut a = Phone::new(now_ms()).await;
        let mut b = Phone::new(a.now).await;
        scan_and_send(&mut b, &mut a, "Alice").await;
        let fb = b
            .call("pair_tick", json!({"links":[1],"my_name":"B"}))
            .await
            .unwrap();
        for f in fb["frames"].as_array().unwrap() {
            a.call(
                "link_frame",
                json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"A"}),
            )
            .await
            .unwrap();
        }
        a.call("link_lost", json!({"link":1})).await.unwrap();
        b.call("link_lost", json!({"link":1})).await.unwrap();
        let (qa, qb) = (qr_of(&a), qr_of(&b));
        // B scans A again: this replaces B's earlier attempt and must not retire B's own code.
        scan_and_send(&mut b, &mut a, "Alice").await;
        assert_eq!(qr_of(&b), qb, "our code stays while an attempt is replaced");
        scan_and_send(&mut a, &mut b, "Bob").await;
        assert_eq!(qr_of(&a), qa);
        pump(&mut a, &mut b).await;
        assert_eq!(a.view()["contacts"][0]["ready"], true);
        assert_eq!(b.view()["contacts"][0]["ready"], true);
    });
}

/// A scan with no code of our own (it expired or went with a cancelled attempt) makes a fresh one.
#[test]
fn a_scan_with_no_code_of_our_own_makes_one_instead_of_refusing() {
    futures::executor::block_on(async {
        let mut a = Phone::new(now_ms()).await;
        let mut b = Phone::new(a.now).await;
        let old = qr_of(&b);
        // Ten minutes and a bit later B's code has expired and was pruned.
        b.now += 11 * 60_000;
        a.now = b.now;
        let mut a2 = Phone::new(a.now).await;
        let r = b
            .call("scan", json!({"qr": qr_of(&a2), "name":"Alice"}))
            .await;
        assert!(r.is_ok(), "{r:?}");
        assert_ne!(qr_of(&b), old, "a fresh code replaced the expired one");
        let _ = &mut a;
        a2.now = b.now;
    });
}

/// A code a friend has already found is not swapped for a fresh one (a stale screen, a resume or the
/// timer asking for a new code must not pull it away from under their scan).
#[test]
fn a_code_the_friend_has_found_is_not_replaced() {
    futures::executor::block_on(async {
        let mut a = Phone::new(now_ms()).await;
        let mut b = Phone::new(a.now).await;
        scan_and_send(&mut b, &mut a, "Alice").await;
        let fb = b
            .call("pair_tick", json!({"links":[1],"my_name":"B"}))
            .await
            .unwrap();
        for f in fb["frames"].as_array().unwrap() {
            a.call(
                "link_frame",
                json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"A"}),
            )
            .await
            .unwrap();
        }
        let before = qr_of(&a);
        assert_eq!(a.view()["offer"]["reserved"], true);
        a.call("offer", json!({})).await.unwrap(); // the timer or a resume asks for a new code
        assert_eq!(qr_of(&a), before);
        scan_and_send(&mut a, &mut b, "Bob").await;
        a.now += 11_000;
        b.now += 11_000;
        pump(&mut a, &mut b).await;
        assert_eq!(a.view()["contacts"][0]["ready"], true);
        assert_eq!(b.view()["contacts"][0]["ready"], true);
    });
}
