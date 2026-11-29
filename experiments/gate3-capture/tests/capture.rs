//! One test per capture point. Each asserts the exact route letters (H, K, S, G: see
//! `attack.rs`) for every recorded message; a message not listed is unreadable by every route.
//! Host only. No emulator, phone, audit or independent-review claim.

use std::collections::BTreeMap;
use std::fmt::Write;

use yap_gate3_capture::*;

fn check(snap: &str, expected: &[(&'static str, &str)]) {
    let w = world();
    let got = attack(w, w.snap(snap), "");
    let want: BTreeMap<&str, &str> = expected.iter().copied().collect();
    let mut bad = String::new();
    for r in &w.recs {
        let (g, e) = (got[r.id].as_str(), want.get(r.id).copied().unwrap_or(""));
        if g != e {
            let _ = writeln!(bad, "{snap} {}: got '{g}', expected '{e}'", r.id);
        }
    }
    assert!(bad.is_empty(), "\n{bad}");
}

#[test]
fn p1_catch_up_key_held_messages_in_flight() {
    check_later(
        "P1",
        &[
            ("PK1", "HK"),
            ("a1", "K"),
            ("b1", "H"),
            ("a2", "H"),
            ("b2", "H"),
            ("a4", "S"),
            ("g1", "GH"),
            ("g2", "GH"),
            ("g3", "GS"),
            ("h1", "H"),
            ("h2", "S"),
        ],
    );
}

#[test]
fn p1b_all_delivered_catch_up_key_one_ms_before_deletion() {
    check_later(
        "P1b",
        &[
            ("PK1", "HK"),
            ("a1", "K"),
            ("b1", "H"),
            ("a2", "H"),
            ("b2", "H"),
            ("a4", "H"),
            ("g1", "GH"),
            ("g2", "GH"),
            ("g3", "GH"),
            ("h1", "H"),
            ("h2", "H"),
        ],
    );
}

#[test]
fn p2_catch_up_key_deleted_at_24_hours() {
    check_later(
        "P2",
        &[
            ("PK1", "H"),
            ("b1", "H"),
            ("a2", "H"),
            ("b2", "H"),
            ("a4", "H"),
            ("g1", "H"),
            ("g2", "H"),
            ("g3", "H"),
            ("h1", "H"),
            ("h2", "H"),
        ],
    );
}

#[test]
fn p3_alice_deleted() {
    check_later("P3", &[]);
}

#[test]
fn p5_monthly_key_current() {
    check(
        "P5",
        &[
            ("PKd", "K"),
            ("m1", "GH"),
            ("m2", "GS"),
            ("f1", "H"),
            ("e1", "H"),
        ],
    );
}

#[test]
fn p6_old_monthly_key_deleted_new_one_current() {
    check(
        "P6",
        &[
            ("PKc", "K"),
            ("n1", "GH"),
            ("n2", "GS"),
            ("r1", "H"),
            ("c1", "H"),
            ("f1", "H"),
            ("e1", "H"),
            ("m1", "H"),
            ("m2", "H"),
        ],
    );
}

#[test]
fn p7_pinned_monthly_key_one_ms_before_pin_ends() {
    check(
        "P7",
        &[
            ("PKc", "K"),
            ("n1", "GH"),
            ("n2", "GH"),
            ("r1", "H"),
            ("c1", "H"),
            ("f1", "H"),
            ("e1", "H"),
            ("m1", "H"),
            ("m2", "H"),
        ],
    );
}

#[test]
fn p8_pin_ended() {
    check(
        "P8",
        &[
            ("n1", "H"),
            ("n2", "H"),
            ("r1", "H"),
            ("c1", "H"),
            ("f1", "H"),
            ("e1", "H"),
            ("m1", "H"),
            ("m2", "H"),
        ],
    );
}

#[test]
fn p9_everything_deleted() {
    check("P9", &[]);
}

/// Partial deletion: the set-up replay needs both secret halves of a bundle. Removing either the
/// Kyber record or the signed pre-key record from the attacker's copy of P1b ends replay.
#[test]
fn replay_needs_both_the_kyber_key_and_the_signed_pre_key() {
    let w = world();
    let s = w.snap("P1b");
    let none = attack(w, s, "UPDATE group_prekeys SET kyber_record = x'00';");
    let gone: Vec<_> = none.iter().filter(|(_, v)| v.contains('K')).collect();
    assert!(
        gone.is_empty(),
        "replay worked without the Kyber record: {gone:?}"
    );
    let none = attack(w, s, "UPDATE group_prekeys SET signed_record = x'00';");
    let gone: Vec<_> = none.iter().filter(|(_, v)| v.contains('K')).collect();
    assert!(
        gone.is_empty(),
        "replay worked without the signed pre-key: {gone:?}"
    );
}

/// Writes the whole table to `results/table.md` and prints it (run with `--nocapture`).
#[test]
fn write_the_table() {
    let w = world();
    let mut out = String::from(
        "| Capture | When | Readable (letters: H history, K retained pre-key replay, S live state, G hand-over replay) | Not readable |\n| --- | --- | --- | --- |\n",
    );
    for s in &w.snaps {
        let got = attack(w, s, "");
        let (mut yes, mut no) = (vec![], vec![]);
        for r in &w.recs {
            if got[r.id].is_empty() {
                no.push(r.id.to_owned())
            } else {
                yes.push(format!("{} ({})", r.id, got[r.id]))
            }
        }
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            s.name,
            s.when,
            if yes.is_empty() {
                "nothing".into()
            } else {
                yes.join(", ")
            },
            if no.is_empty() {
                "nothing".into()
            } else {
                no.join(", ")
            }
        );
    }
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("results");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("table.md"), &out).unwrap();
    println!("{out}");
}

/// Dave's set-up arrives on day 7, after captures P1 to P3, but M0 was published on day 0 and is
/// still in the store at those captures, so the recorded set-up and the sender key it carries open.
fn check_later(snap: &str, expected: &[(&'static str, &str)]) {
    let mut all = expected.to_vec();
    all.extend([("PKd", "K"), ("m1", "G"), ("m2", "G")]);
    check(snap, &all);
}
