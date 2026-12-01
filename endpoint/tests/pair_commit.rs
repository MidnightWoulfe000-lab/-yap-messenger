mod common;
use common::*;
use serde_json::json;

/// B scans A's code; A has not scanned B's yet. No frame may make an operation fail on either phone.
#[test]
fn one_sided_scan_never_fails_an_operation() {
    futures::executor::block_on(async {
        let now = now_ms();
        let mut a = Phone::new(now).await;
        let mut b = Phone::new(now).await;
        scan(&mut b, &a, "Alice").await;
        let mut to_a = Vec::new();
        for round in 0..4 {
            let fb = b
                .call("pair_tick", json!({"links":[1],"my_name":"B"}))
                .await
                .unwrap();
            to_a.extend(fb["frames"].as_array().unwrap().iter().cloned());
            let fa = a
                .call("pair_tick", json!({"links":[1],"my_name":"A"}))
                .await
                .unwrap();
            let mut to_b: Vec<_> = fa["frames"].as_array().unwrap().to_vec();
            for _ in 0..6 {
                for f in std::mem::take(&mut to_a) {
                    let r = a
                        .call(
                            "link_frame",
                            json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"A"}),
                        )
                        .await;
                    let r = r.unwrap_or_else(|e| panic!("A refused a frame in round {round}: {e}"));
                    to_b.extend(r["frames"].as_array().unwrap().iter().cloned());
                }
                for f in std::mem::take(&mut to_b) {
                    let r = b
                        .call(
                            "link_frame",
                            json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"B"}),
                        )
                        .await;
                    let r = r.unwrap_or_else(|e| panic!("B refused a frame in round {round}: {e}"));
                    to_a.extend(r["frames"].as_array().unwrap().iter().cloned());
                }
            }
            a.now += 11_000;
            b.now += 11_000;
        }
    });
}

mod through_the_vault {
    use serde_json::{Value, json};
    use yap_endpoint::vault::Vault;

    fn run(v: &mut Vault, op: &str, args: Value, now: u64) -> Value {
        serde_json::from_str(&v.execute(&json!({"op": op, "args": args}).to_string(), now)).unwrap()
    }
    fn open(name: &str) -> Vault {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("vault-work")
            .join(name);
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Vault::open(&p.join("endpoint.db"), &[7u8; 32]).unwrap()
    }
    fn frames(v: &Value) -> Vec<Value> {
        v["data"]["frames"].as_array().cloned().unwrap_or_default()
    }

    /// The host's own sequence on real stores: B scans A's code, A never scans back, both tick and pass frames.
    #[test]
    fn a_one_sided_scan_through_real_stores_never_fails() {
        let mut now = 1_800_000_000_000u64;
        let (mut a, mut b) = (open("pc-a"), open("pc-b"));
        for v in [&mut a, &mut b] {
            let r = run(v, "init", json!({}), now);
            assert_eq!(r["ok"], true, "{r}");
        }
        let qr = run(&mut a, "view", json!({}), now)["view"]["offer"]["qr"].clone();
        let r = run(&mut b, "scan", json!({"qr": qr, "name": "Alice"}), now);
        assert_eq!(r["ok"], true, "scan: {r}");
        let mut to_a: Vec<Value> = vec![];
        let mut to_b: Vec<Value> = vec![];
        for round in 0..4 {
            for (v, name, out) in [(&mut a, "A", &mut to_b), (&mut b, "B", &mut to_a)] {
                let r = run(v, "pair_tick", json!({"links":[1],"my_name":name}), now);
                assert_eq!(r["ok"], true, "{name} pair_tick round {round}: {r}");
                out.extend(frames(&r));
            }
            for _ in 0..6 {
                for f in std::mem::take(&mut to_a) {
                    let r = run(
                        &mut a,
                        "link_frame",
                        json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"A"}),
                        now,
                    );
                    assert_eq!(r["ok"], true, "A link_frame round {round}: {r}");
                    to_b.extend(frames(&r));
                }
                for f in std::mem::take(&mut to_b) {
                    let r = run(
                        &mut b,
                        "link_frame",
                        json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"B"}),
                        now,
                    );
                    assert_eq!(r["ok"], true, "B link_frame round {round}: {r}");
                    to_a.extend(frames(&r));
                }
            }
            now += 11_000;
        }
    }
}

mod churn {
    use super::*;
    use std::collections::VecDeque;

    /// Links come and go, frames are lost and repeated, one phone restarts: no operation may fail.
    #[test]
    fn link_churn_never_makes_an_operation_fail() {
        futures::executor::block_on(async {
            let mut seed = 0x9e3779b97f4a7c15u64;
            let mut rnd = move |n: u64| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed % n
            };
            let mut errors: Vec<String> = Vec::new();
            for case in 0..60 {
                let now = now_ms();
                let mut a = Phone::new(now).await;
                let mut b = Phone::new(now).await;
                let a_scans = rnd(3) != 0;
                scan(&mut b, &a, "Alice").await;
                if a_scans {
                    scan(&mut a, &b, "Bob").await;
                }
                let mut to_a: VecDeque<(u32, serde_json::Value)> = VecDeque::new();
                let mut to_b: VecDeque<(u32, serde_json::Value)> = VecDeque::new();
                for step in 0..80 {
                    let link = 1 + rnd(3) as u32;
                    match rnd(8) {
                        0 => {
                            let who = rnd(2);
                            let p = if who == 0 { &mut a } else { &mut b };
                            if let Err(e) = p.call("link_lost", json!({"link":link})).await {
                                errors.push(format!("case {case} step {step} link_lost: {e}"));
                            }
                        }
                        1 => {
                            let p = if rnd(2) == 0 { &mut a } else { &mut b };
                            p.restart();
                            p.state.forget_live();
                        }
                        2 | 3 => {
                            for (p, name, out) in
                                [(&mut a, "A", &mut to_b), (&mut b, "B", &mut to_a)]
                            {
                                p.now += 11_000;
                                match p
                                    .call("pair_tick", json!({"links":[1,2,3],"my_name":name}))
                                    .await
                                {
                                    Ok(r) => {
                                        for f in r["frames"].as_array().unwrap() {
                                            out.push_back((
                                                f["link"].as_u64().unwrap() as u32,
                                                f.clone(),
                                            ));
                                        }
                                    }
                                    Err(e) => errors.push(format!(
                                        "case {case} step {step} {name} pair_tick: {e}"
                                    )),
                                }
                            }
                        }
                        _ => {
                            let (queue, p, name, other) = if rnd(2) == 0 {
                                (&mut to_a, &mut a, "A", 0)
                            } else {
                                (&mut to_b, &mut b, "B", 1)
                            };
                            let _ = other;
                            if let Some((l, f)) = queue.pop_front() {
                                if rnd(6) == 0 {
                                    continue;
                                }
                                if rnd(8) == 0 {
                                    queue.push_back((l, f.clone()));
                                }
                                match p.call("link_frame", json!({"link":l,"kind":f["kind"],"bytes":f["bytes"],"my_name":name})).await {
                                    Ok(r) => {
                                        let dest = if name == "A" { &mut to_b } else { &mut to_a };
                                        for g in r["frames"].as_array().unwrap() { dest.push_back((g["link"].as_u64().unwrap() as u32, g.clone())); }
                                    }
                                    Err(e) => errors.push(format!("case {case} step {step} {name} link_frame kind {}: {e}", f["kind"])),
                                }
                            }
                        }
                    }
                }
            }
            errors.sort();
            errors.dedup();
            assert!(
                errors.is_empty(),
                "{} distinct failures:\n{}",
                errors.len(),
                errors
                    .iter()
                    .take(15)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        });
    }
}

mod refusals_are_not_storage_failures {
    use serde_json::{Value, json};
    use yap_endpoint::vault::Vault;

    fn run(v: &mut Vault, op: &str, args: Value) -> Value {
        serde_json::from_str(&v.execute(
            &json!({"op": op, "args": args}).to_string(),
            1_800_000_000_000,
        ))
        .unwrap()
    }

    /// The host locks the identity only for a storage failure. A refusal says so, leaves the
    /// stored state as it was and the next operation works.
    #[test]
    fn a_refused_operation_is_marked_as_a_refusal_and_the_vault_stays_usable() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("vault-work")
            .join("pc-refusal");
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        let mut v = Vault::open(&p.join("endpoint.db"), &[7u8; 32]).unwrap();
        let first = run(&mut v, "init", json!({}));
        assert_eq!(first["ok"], true);
        let refused = run(&mut v, "scan", json!({"qr":"yap:v2:not-a-code","name":"x"}));
        assert_eq!(refused["ok"], false, "{refused}");
        assert_eq!(
            refused["storage"], false,
            "a bad code is a refusal, not a storage failure: {refused}"
        );
        let after = run(&mut v, "view", json!({}));
        assert_eq!(after["ok"], true, "{after}");
        assert_eq!(after["view"]["identity"], first["view"]["identity"]);
    }
}

mod full_pairing_through_the_vault {
    use serde_json::{Value, json};
    use std::collections::VecDeque;
    use yap_endpoint::vault::Vault;

    fn run(v: &mut Vault, op: &str, args: Value, now: u64) -> Value {
        serde_json::from_str(&v.execute(&json!({"op": op, "args": args}).to_string(), now)).unwrap()
    }
    fn open(name: &str) -> Vault {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("vault-work")
            .join(name);
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Vault::open(&p.join("endpoint.db"), &[7u8; 32]).unwrap()
    }

    /// Both phones scan, in either order, on real stores: every operation answers ok and both end Ready.
    fn pair(a_first: bool) {
        let mut now = 1_800_000_000_000u64;
        let (mut a, mut b) = (
            open(&format!("pf-a-{a_first}")),
            open(&format!("pf-b-{a_first}")),
        );
        run(&mut a, "init", json!({}), now);
        run(&mut b, "init", json!({}), now);
        let qa = run(&mut a, "view", json!({}), now)["view"]["offer"]["qr"].clone();
        let qb = run(&mut b, "view", json!({}), now)["view"]["offer"]["qr"].clone();
        let order: [(bool, &Value); 2] = if a_first {
            [(true, &qb), (false, &qa)]
        } else {
            [(false, &qa), (true, &qb)]
        };
        for (is_a, qr) in order {
            let v = if is_a { &mut a } else { &mut b };
            let r = run(v, "scan", json!({"qr": qr, "name": "Friend"}), now);
            assert_eq!(r["ok"], true, "scan: {r}");
        }
        let mut to_a: VecDeque<Value> = VecDeque::new();
        let mut to_b: VecDeque<Value> = VecDeque::new();
        for round in 0..6 {
            for (v, name, out) in [(&mut a, "A", &mut to_b), (&mut b, "B", &mut to_a)] {
                let r = run(v, "pair_tick", json!({"links":[1],"my_name":name}), now);
                assert_eq!(r["ok"], true, "{name} pair_tick: {r}");
                out.extend(r["data"]["frames"].as_array().cloned().unwrap_or_default());
            }
            for _ in 0..30 {
                if to_a.is_empty() && to_b.is_empty() {
                    break;
                }
                if let Some(f) = to_a.pop_front() {
                    let r = run(
                        &mut a,
                        "link_frame",
                        json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"A"}),
                        now,
                    );
                    assert_eq!(
                        r["ok"], true,
                        "A link_frame (kind {}) round {round}: {r}",
                        f["kind"]
                    );
                    to_b.extend(r["data"]["frames"].as_array().cloned().unwrap_or_default());
                }
                if let Some(f) = to_b.pop_front() {
                    let r = run(
                        &mut b,
                        "link_frame",
                        json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"B"}),
                        now,
                    );
                    assert_eq!(
                        r["ok"], true,
                        "B link_frame (kind {}) round {round}: {r}",
                        f["kind"]
                    );
                    to_a.extend(r["data"]["frames"].as_array().cloned().unwrap_or_default());
                }
            }
            now += 11_000;
        }
        for (v, name) in [(&mut a, "A"), (&mut b, "B")] {
            let r = run(v, "view", json!({}), now);
            assert_eq!(r["ok"], true, "{r}");
            assert_eq!(
                r["view"]["contacts"][0]["ready"], true,
                "{name} not ready: {}",
                r["view"]
            );
            let p = run(v, "pending", json!({"force":true}), now);
            assert_eq!(p["ok"], true, "{name} pending: {p}");
        }
    }
    #[test]
    fn a_scans_first() {
        pair(true)
    }
    #[test]
    fn b_scans_first() {
        pair(false)
    }
}
