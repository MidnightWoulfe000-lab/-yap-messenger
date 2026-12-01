//! The pairing trace the host writes to its log: present for every pairing step, and never long
//! enough to hold a key, a full nonce or a name.
mod common;
use common::*;
use serde_json::{Value, json};

fn lines(v: &Value) -> Vec<String> {
    v["trace"]
        .as_array()
        .map(|a| a.iter().map(|x| x.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default()
}

fn assert_short(all: &[String]) {
    for l in all {
        let longest = l
            .split(|c: char| !c.is_ascii_hexdigit())
            .map(str::len)
            .max()
            .unwrap_or(0);
        assert!(longest <= 8, "a long hex run in the trace: {l}");
        assert!(
            !l.contains("Alice") && !l.contains("Bob"),
            "a name in the trace: {l}"
        );
    }
}

#[test]
fn a_pairing_leaves_a_short_hash_only_trace_at_every_step() {
    futures::executor::block_on(async {
        let mut a = Phone::new(now_ms()).await;
        let mut b = Phone::new(a.now).await;
        let mut all = Vec::new();
        let sa = scan(&mut a, &b, "Bob").await;
        let sb = scan(&mut b, &a, "Alice").await;
        all.extend(lines(&sa));
        all.extend(lines(&sb));
        assert!(
            all.iter().any(|l| l.starts_with("scan: attempt")),
            "{all:?}"
        );
        let offer = a.call("offer", json!({})).await.unwrap();
        all.extend(lines(&offer));
        // Walk a full pairing by hand to see the frame and link lines.
        a.now += 11_000;
        b.now += 11_000;
        let ta = a
            .call("pair_tick", json!({"links":[1],"my_name":"A"}))
            .await
            .unwrap();
        let tb = b
            .call("pair_tick", json!({"links":[1],"my_name":"B"}))
            .await
            .unwrap();
        all.extend(lines(&ta));
        all.extend(lines(&tb));
        let mut queue: Vec<(bool, Value)> = vec![];
        for f in ta["frames"].as_array().unwrap() {
            queue.push((true, f.clone()));
        }
        for f in tb["frames"].as_array().unwrap() {
            queue.push((false, f.clone()));
        }
        let mut guard = 0;
        while let Some((to_b, f)) = (!queue.is_empty()).then(|| queue.remove(0)) {
            guard += 1;
            assert!(guard < 100);
            let p = if to_b { &mut b } else { &mut a };
            let r = p
                .call(
                    "link_frame",
                    json!({"link":1,"kind":f["kind"],"bytes":f["bytes"],"my_name":"X"}),
                )
                .await
                .unwrap();
            all.extend(lines(&r));
            for g in r["frames"].as_array().unwrap() {
                queue.push((!to_b, g.clone()));
            }
        }
        for want in [
            "frame in:",
            "frame out:",
            "find:",
            "link up:",
            "handshake:",
            "stage",
        ] {
            assert!(
                all.iter().any(|l| l.contains(want)),
                "no trace line with {want:?}: {all:#?}"
            );
        }
        assert!(
            all.iter().any(|l| l.starts_with("offer: new code")),
            "{all:?}"
        );
        assert_short(&all);
    });
}

#[test]
fn a_refused_frame_says_why_in_the_trace() {
    futures::executor::block_on(async {
        let mut a = Phone::new(now_ms()).await;
        // A handshake-length frame on a link nothing has bound.
        let r = a
            .call(
                "link_frame",
                json!({"link":7,"kind":17,"bytes":yap_endpoint::bytes::encode(&[0u8; 48])}),
            )
            .await
            .unwrap();
        let all = lines(&r);
        assert!(
            all.iter()
                .any(|l| l.contains("no find has bound this link")),
            "{all:?}"
        );
    });
}
