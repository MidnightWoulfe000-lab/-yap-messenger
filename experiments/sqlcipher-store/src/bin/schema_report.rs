//! Gate 1 step 2 runner: creates the typed schema, measures encoded row maxima and the page and
//! peak-space cost of each table's operations and of the whole operations the proposals name,
//! and writes `schema-measurements.md`. Exits 1 on any failure (an operation over its section 5
//! estimate, a failed set-up check, a table count that is not 48 + 5).
//!
//! Usage: `schema_report [--out DIR] [--work DIR] [--quick]`

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use yap_sqlcipher_store::schema::*;
use yap_sqlcipher_store::{Config, open, settings_report};

const KEY: [u8; 32] = [0x42; 32];
const CFG_A: Config = Config {
    cache_spill: true,
    cache_size_pages: Some(-64),
};
const CFG_B: Config = Config {
    cache_spill: false,
    cache_size_pages: None,
};

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter()
        .position(|x| x == name)
        .and_then(|i| a.get(i + 1).cloned())
}

struct Compound {
    name: &'static str,
    db: Db,
    class: Class,
    rows: Vec<(&'static str, usize)>,
    commit: bool,
    run: Box<dyn Fn(&Ctx)>,
}

fn txn(f: impl Fn(&Ctx) + 'static, commit: bool) -> Box<dyn Fn(&Ctx)> {
    Box::new(move |c: &Ctx| {
        c.exec("BEGIN IMMEDIATE");
        f(c);
        c.exec(if commit { "COMMIT" } else { "ROLLBACK" });
    })
}

fn compounds() -> Vec<Compound> {
    use Class::{Cleanup, Essential, HandOver, Ordinary};
    let mut v: Vec<Compound> = Vec::new();
    let mut add = |name: &'static str,
                   db: Db,
                   class: Class,
                   rows: Vec<(&'static str, usize)>,
                   commit: bool,
                   f: Box<dyn Fn(&Ctx)>| {
        v.push(Compound {
            name,
            db,
            class,
            rows,
            commit,
            run: f,
        });
    };
    // --- one-to-one -----------------------------------------------------------------------
    let receive_rows = vec![
        ("sessions", 1),
        ("history", 1),
        ("received", 1),
        ("rate_counters", 1),
        ("meta", 2),
        ("epoch_shares", 1),
    ];
    let receive = |c: &Ctx| {
        c.upd("sessions", 0);
        c.ins("history", INS);
        c.ins("received", INS);
        c.upd("rate_counters", 0);
        c.upd("meta", 0);
        c.upd("meta", live(2));
        c.upd("epoch_shares", 0);
    };
    add(
        "receive one-to-one text (512 KB session, history row, 64 KiB receipt record)",
        Db::Endpoint,
        Ordinary,
        receive_rows.clone(),
        true,
        txn(receive, true),
    );
    add(
        "receive one-to-one text, ROLLED BACK",
        Db::Endpoint,
        Ordinary,
        receive_rows,
        false,
        txn(receive, false),
    );
    add(
        "send one-to-one text (session, history, 64 KiB outbox envelope)",
        Db::Endpoint,
        Ordinary,
        vec![
            ("sessions", 1),
            ("history", 1),
            ("outbox", 1),
            ("outbox_state", 1),
            ("meta", 2),
            ("rate_counters", 1),
        ],
        true,
        txn(
            |c| {
                c.upd("sessions", 0);
                c.ins("history", INS);
                c.ins("outbox", INS);
                c.ins("outbox_state", INS);
                c.upd("meta", 0);
                c.upd("meta", live(2));
                c.upd("rate_counters", 0);
            },
            true,
        ),
    );
    add(
        "receive receipt (session, history status, outbox row removed)",
        Db::Endpoint,
        Essential,
        vec![
            ("sessions", 1),
            ("history", 1),
            ("outbox", 1),
            ("outbox_state", 1),
            ("meta", 1),
        ],
        true,
        txn(
            |c| {
                c.upd("sessions", 0);
                c.upd("history", 0);
                c.del("outbox", 0);
                c.del("outbox_state", 0);
                c.upd("meta", 0);
            },
            true,
        ),
    );
    add(
        "complete contact pairing (new session, contact, delete attempt, 2 pre-keys, queue)",
        Db::Endpoint,
        Essential,
        vec![
            ("sessions", 1),
            ("contacts", 1),
            ("pairing", 1),
            ("prekeys", 2),
            ("identity", 1),
            ("pairing_queue", 2),
        ],
        true,
        txn(
            |c| {
                c.ins("sessions", INS);
                c.ins("contacts", INS);
                c.del("pairing", 0);
                c.del("prekeys", 0);
                c.del("prekeys", live(1));
                c.upd("identity", 0);
                c.del("pairing_queue", 0);
                c.del("pairing_queue", live(1));
            },
            true,
        ),
    );
    // --- groups ---------------------------------------------------------------------------
    let ho_rows = vec![
        ("group_sessions", 1),
        ("group_keys", 2),
        ("group_accepted", 1),
        ("group_accepted_highest", 1),
        ("group_pending_counts", 1),
        ("group_inboxes", 1),
        ("rate_counters", 1),
        ("meta", 1),
    ];
    let ho = |c: &Ctx| {
        c.upd("group_sessions", 0);
        c.ins("group_keys", INS);
        c.del("group_keys", 0);
        c.ins("group_accepted", INS);
        c.upd("group_accepted_highest", 0);
        c.upd("group_pending_counts", 0);
        c.ins("group_inboxes", INS);
        c.upd("rate_counters", 0);
        c.upd("meta", 0);
    };
    add(
        "accept a sender-key hand-over (group session, new key, erase old key, accepted record, inbox)",
        Db::Endpoint,
        HandOver,
        ho_rows.clone(),
        true,
        txn(ho, true),
    );
    add(
        "accept a sender-key hand-over with a TYPICAL sender-key state (600 bytes), 512 KB session",
        Db::Endpoint,
        Essential,
        vec![
            ("group_sessions", 1),
            ("group_keys", 2),
            ("group_accepted", 1),
            ("group_accepted_highest", 1),
            ("group_pending_counts", 1),
            ("group_inboxes", 1),
            ("rate_counters", 1),
            ("meta", 1),
        ],
        true,
        txn(
            |c| {
                c.upd("group_sessions", 0);
                let small = c.tab("group_keys").with_max("sender_key_state", 600);
                small.insert(c.conn, INS, 0);
                c.sample();
                c.del("group_keys", 0);
                c.ins("group_accepted", INS);
                c.upd("group_accepted_highest", 0);
                c.upd("group_pending_counts", 0);
                c.ins("group_inboxes", INS);
                c.upd("rate_counters", 0);
                c.upd("meta", 0);
            },
            true,
        ),
    );
    add(
        "accept a sender-key hand-over, ROLLED BACK",
        Db::Endpoint,
        HandOver,
        ho_rows,
        false,
        txn(ho, false),
    );
    add(
        "receive group message (sender-key state, history, received record)",
        Db::Endpoint,
        Ordinary,
        vec![
            ("group_keys", 1),
            ("history", 1),
            ("group_received", 1),
            ("meta", 2),
            ("rate_counters", 1),
        ],
        true,
        txn(
            |c| {
                c.upd("group_keys", 0);
                c.ins("history", INS);
                c.ins("group_received", INS);
                c.upd("meta", 0);
                c.upd("meta", live(2));
                c.upd("rate_counters", 0);
            },
            true,
        ),
    );
    add(
        "accept a catch-up set-up (session, replay record, 64 KiB saved reply, charges)",
        Db::Endpoint,
        Essential,
        vec![
            ("group_sessions", 1),
            ("group_used_base_keys", 1),
            ("catchup_served", 1),
            ("rate_counters", 2),
            ("group_pending", 1),
        ],
        true,
        txn(
            |c| {
                c.upd("group_sessions", 0);
                c.ins("group_used_base_keys", INS);
                c.ins("catchup_served", INS);
                c.upd("rate_counters", 0);
                c.upd("rate_counters", live(2));
                c.del("group_pending", 0);
            },
            true,
        ),
    );
    add(
        "friend bootstrap stage 1 (group session, accepted record, 64 KiB saved input)",
        Db::Endpoint,
        Essential,
        vec![
            ("group_sessions", 1),
            ("group_accepted", 1),
            ("pending_inputs", 1),
            ("meta", 1),
        ],
        true,
        txn(
            |c| {
                c.upd("group_sessions", 0);
                c.ins("group_accepted", INS);
                c.ins("pending_inputs", INS);
                c.upd("meta", 0);
            },
            true,
        ),
    );
    add(
        "friend bootstrap stage 2 (new contact session, request record, delete saved input)",
        Db::Endpoint,
        Essential,
        vec![
            ("sessions", 1),
            ("friend_requests", 1),
            ("pending_inputs", 1),
            ("contacts", 1),
        ],
        true,
        txn(
            |c| {
                c.ins("sessions", INS);
                c.upd("friend_requests", 0);
                c.del("pending_inputs", 0);
                c.upd("contacts", 0);
            },
            true,
        ),
    );
    add(
        "apply one group event on the shortcut path (log row, state rows, heads, member)",
        Db::Endpoint,
        Essential,
        vec![
            ("group_log", 1),
            ("group_state", 2),
            ("group_state_entries", 2),
            ("group_heads", 2),
            ("group_members", 1),
            ("meta", 1),
        ],
        true,
        txn(
            |c| {
                c.ins("group_log", INS);
                c.upd("group_state", 0);
                c.upd("group_state", live(2));
                c.ins("group_state_entries", INS);
                c.upd("group_state_entries", 0);
                c.del("group_heads", 0);
                c.ins("group_heads", INS);
                c.upd("group_members", 0);
                c.upd("meta", 0);
            },
            true,
        ),
    );
    add(
        "group event waiting for 16 parents (log row, 16 waiting-parent rows)",
        Db::Endpoint,
        Essential,
        vec![("group_log", 1), ("group_log_waiting_parents", 16)],
        true,
        txn(
            |c| {
                c.ins("group_log", INS);
                for k in 0..16 {
                    c.ins("group_log_waiting_parents", INS + k);
                }
            },
            true,
        ),
    );
    add(
        "erase a key generation and set the erasure marker",
        Db::Endpoint,
        Essential,
        vec![("group_keys", 1), ("meta", 1)],
        true,
        txn(
            |c| {
                c.del("group_keys", 0);
                c.upd("meta", 0);
            },
            true,
        ),
    );
    // --- admission and accounting -------------------------------------------------------------
    add(
        "admission charge (two rate counters, own small transaction)",
        Db::Endpoint,
        Essential,
        vec![("rate_counters", 2)],
        true,
        txn(
            |c| {
                c.upd("rate_counters", 0);
                c.ins("rate_counters", INS);
            },
            true,
        ),
    );
    add(
        "epoch rollover: ONE batch of 2,000 shares and the resume cursor (six batches for 12,000)",
        Db::Endpoint,
        Essential,
        vec![("epoch_shares", 2_000), ("epoch_state", 1)],
        true,
        txn(
            |c| {
                for k in 0..2_000 {
                    c.tab("epoch_shares").update(c.conn, live(k), 1);
                }
                c.upd("epoch_state", 0);
            },
            true,
        ),
    );
    add(
        "epoch rollover: ONE batch of 1,000 shares and the resume cursor (for comparison)",
        Db::Endpoint,
        Essential,
        vec![("epoch_shares", 1_000), ("epoch_state", 1)],
        true,
        txn(
            |c| {
                for k in 0..1_000 {
                    c.tab("epoch_shares").update(c.conn, live(k), 1);
                }
                c.upd("epoch_state", 0);
            },
            true,
        ),
    );
    add(
        "start-up batch: 128 work records",
        Db::Endpoint,
        Essential,
        vec![("work_records", 128)],
        true,
        txn(
            |c| {
                for k in 0..128 {
                    c.tab("work_records").insert(c.conn, INS + k, 0);
                }
            },
            true,
        ),
    );
    add(
        "work record done and deleted (one inner completion)",
        Db::Endpoint,
        Essential,
        vec![("work_records", 1)],
        true,
        txn(|c| c.del("work_records", 0), true),
    );
    add(
        "one seen-last-copy record",
        Db::Endpoint,
        Ordinary,
        vec![("seen_last_copies", 1)],
        true,
        txn(|c| c.ins("seen_last_copies", INS), true),
    );
    add(
        "expire 1,000 seen-last-copy records",
        Db::Endpoint,
        Cleanup,
        vec![("seen_last_copies", 1_000)],
        true,
        txn(
            |c| {
                for k in 0..1_000 {
                    c.tab("seen_last_copies").delete(c.conn, live(k));
                }
            },
            true,
        ),
    );
    add(
        "attachment range commit (ranges and charge)",
        Db::Endpoint,
        Ordinary,
        vec![("attachments", 1), ("meta", 1)],
        true,
        txn(
            |c| {
                c.upd("attachments", 0);
                c.upd("meta", 0);
            },
            true,
        ),
    );
    add(
        "reserve a 64-entry offer from the outbox (64 outbox rows, 64 reservations)",
        Db::Endpoint,
        Ordinary,
        vec![("outbox_state", 64), ("outbox_reservations", 64)],
        true,
        txn(
            |c| {
                for k in 0..64 {
                    c.tab("outbox_state").update(c.conn, live(k), 1);
                    c.tab("outbox_reservations")
                        .insert(c.conn, INS + k as u64, 0);
                }
            },
            true,
        ),
    );
    // --- retirement and cleanup ----------------------------------------------------------------------
    add(
        "retire a contact (mark, secrets, generation, erasure marker)",
        Db::Endpoint,
        Essential,
        vec![("contacts", 1), ("retirements", 1), ("meta", 2)],
        true,
        txn(
            |c| {
                c.upd("contacts", 0);
                c.ins("retirements", INS);
                c.upd("meta", 0);
                c.upd("meta", live(2));
            },
            true,
        ),
    );
    add(
        "leave a group: delete own inbox keys, raise generation, mark leaving",
        Db::Endpoint,
        Essential,
        vec![("group_inboxes", 3), ("meta", 2), ("retirements", 1)],
        true,
        txn(
            |c| {
                for k in 0..3 {
                    c.del("group_inboxes", live(k));
                }
                c.upd("meta", 0);
                c.upd("meta", live(2));
                c.ins("retirements", INS);
            },
            true,
        ),
    );
    add(
        "cleanup batch: delete one 512 KB session",
        Db::Endpoint,
        Cleanup,
        vec![("sessions", 1), ("retirements", 1)],
        true,
        txn(
            |c| {
                c.del("sessions", 0);
                c.upd("retirements", 0);
            },
            true,
        ),
    );
    for n in [10usize, 50, 100, 200] {
        let name: &'static str =
            Box::leak(format!("cleanup batch: delete {n} history rows").into_boxed_str());
        add(
            name,
            Db::Endpoint,
            Cleanup,
            vec![("history", n), ("retirements", 1)],
            true,
            txn(
                move |c| {
                    for k in 0..n {
                        c.tab("history").delete(c.conn, live(k));
                    }
                    c.upd("retirements", 0);
                },
                true,
            ),
        );
    }
    // --- carrier -----------------------------------------------------------------------------------------
    add(
        "carrier: accept one 64 KiB envelope and update the counters",
        Db::Carrier,
        Class::Carrier,
        vec![
            ("carrier_rows", 1),
            ("carrier_state", 1),
            ("carrier_counters", 1),
        ],
        true,
        txn(
            |c| {
                c.ins("carrier_rows", INS);
                c.ins("carrier_state", INS);
                c.upd("carrier_counters", 0);
            },
            true,
        ),
    );
    add(
        "carrier: evict one 64 KiB envelope and update the counters",
        Db::Carrier,
        Class::Carrier,
        vec![
            ("carrier_rows", 1),
            ("carrier_state", 1),
            ("carrier_counters", 1),
        ],
        true,
        txn(
            |c| {
                c.del("carrier_rows", 0);
                c.del("carrier_state", 0);
                c.upd("carrier_counters", 0);
            },
            true,
        ),
    );
    add(
        "carrier: reserve a 64-entry offer (64 state-row updates, 64 reservations)",
        Db::Carrier,
        Class::Carrier,
        vec![("carrier_state", 64), ("carrier_reservations", 64)],
        true,
        txn(
            |c| {
                for k in 0..64 {
                    c.tab("carrier_state").update(c.conn, live(k), 1);
                    c.tab("carrier_reservations")
                        .insert(c.conn, INS + k as u64, 0);
                }
            },
            true,
        ),
    );
    add(
        "carrier: promote an own-only row to the carrier quota",
        Db::Carrier,
        Class::Carrier,
        vec![("carrier_state", 1), ("carrier_counters", 1)],
        true,
        txn(
            |c| {
                c.upd("carrier_state", 0);
                c.upd("carrier_counters", 0);
            },
            true,
        ),
    );
    v
}

fn main() {
    let out = PathBuf::from(
        arg("--out").unwrap_or_else(|| format!("{}/results", env!("CARGO_MANIFEST_DIR"))),
    );
    let work = PathBuf::from(
        arg("--work")
            .unwrap_or_else(|| format!("{}/target/schema-work", env!("CARGO_MANIFEST_DIR"))),
    );
    let quick = std::env::args().any(|a| a == "--quick");
    fs::create_dir_all(&out).unwrap();
    fs::create_dir_all(&work).unwrap();
    let report_path = out.join("schema-measurements.md");
    fs::write(&report_path, "INCOMPLETE: run in progress\n").unwrap();
    let started = Instant::now();
    let mut md = String::new();
    let mut failures: Vec<String> = Vec::new();
    macro_rules! w { ($($t:tt)*) => {{ writeln!(md, $($t)*).unwrap(); }} }

    w!("# Gate 1 step 2: typed schema, encoded maxima and operation costs\n");
    w!(
        "Run by `schema_report` from `experiments/sqlcipher-store/`. Schema: `src/schema_endpoint.sql` and `src/schema_carrier.sql`, from `docs/proposals/storage-schema-v1.md`. **Test harness only, not an audit, not integrated.**\n"
    );

    // ---- settings and schema facts -------------------------------------------------------
    let probe = work.join("probe.db");
    let _ = fs::remove_file(&probe);
    let conn = open(&probe, &KEY).unwrap();
    conn.execute_batch(ENDPOINT_SQL)
        .expect("endpoint schema creates");
    let etabs = load_tables(&conn);
    let e_idx: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type='index' AND name NOT LIKE 'sqlite_autoindex%'", [], |r| r.get(0)).unwrap();
    let uv: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    w!("## Platform and settings\n");
    w!("| Setting | Value |\n| --- | --- |");
    w!(
        "| platform | `{}-{}` |",
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    for (k, v) in settings_report(&conn) {
        w!("| {k} | {v} |");
    }
    drop(conn);
    let cprobe = work.join("probe-carrier.db");
    let _ = fs::remove_file(&cprobe);
    let conn = open(&cprobe, &KEY).unwrap();
    conn.execute_batch(CARRIER_SQL)
        .expect("carrier schema creates");
    let ctabs = load_tables(&conn);
    let c_idx: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type='index' AND name NOT LIKE 'sqlite_autoindex%'", [], |r| r.get(0)).unwrap();
    drop(conn);
    w!("\n## Schema created\n");
    w!(
        "- endpoint database: **{} tables**, {} explicit indexes, `user_version` {}",
        etabs.len(),
        e_idx,
        uv
    );
    w!(
        "- carrier database: **{} tables**, {} explicit indexes",
        ctabs.len(),
        c_idx
    );
    if etabs.len() != 48 || ctabs.len() != 5 {
        failures.push(format!(
            "table counts are {} + {}, expected 48 + 5",
            etabs.len(),
            ctabs.len()
        ));
    }

    // ---- encoded maxima --------------------------------------------------------------------------
    w!("\n## Encoded maximum row, by table\n");
    w!(
        "Every column at its maximum (blobs and text at the figure in the schema document, integers as large timestamps). Bytes are the SQLite record (header and body). Pages use 4,016 usable bytes.\n"
    );
    w!(
        "| Table | Columns | Max row (bytes) | Pages per row | Rows preloaded (Used) |\n| --- | ---: | ---: | ---: | ---: |"
    );
    let mut all: Vec<(Db, Tab)> = etabs.iter().cloned().map(|t| (Db::Endpoint, t)).collect();
    all.extend(ctabs.iter().cloned().map(|t| (Db::Carrier, t)));
    for (_, t) in &all {
        w!(
            "| `{}` | {} | {} | {} | {} |",
            t.name,
            t.cols.len(),
            t.row_bytes(),
            pages_usable(t.row_bytes()),
            if t.singleton { 1 } else { preload(t) }
        );
    }

    // ---- single-table operations ---------------------------------------------------------------
    w!("\n## One row, one operation, per table\n");
    w!(
        "Each cell is the worst of four runs: Fresh and Used database, each with `cache_spill` on and a 64 KiB cache, and with it off and the default cache. Pages are WAL frames the hook reported, or the peak extra space if larger. Estimate is the section 5 rule with 4,016 usable bytes: `2 x ceil(row / 4,016) + 16`.\n"
    );
    w!(
        "| Table | Estimate | Insert | Update | Delete | Verdict |\n| --- | ---: | ---: | ---: | ---: | --- |"
    );
    let mut runs = 0usize;
    let mut single_fail = 0usize;
    let mut tpl_cache: Vec<(String, Db, Fill, PathBuf, Vec<Tab>)> = Vec::new();
    for (db, t) in &all {
        if quick
            && ![
                "sessions",
                "history",
                "outbox",
                "carrier_rows",
                "group_keys",
            ]
            .contains(&t.name.as_str())
        {
            continue;
        }
        let mut cells = [
            String::from("n/a"),
            String::from("n/a"),
            String::from("n/a"),
        ];
        let mut est = 0;
        let mut bad = Vec::new();
        for fill in [Fill::Fresh, Fill::Used] {
            let (path, tabs) = template(&work, &KEY, *db, fill, Some(&t.name));
            tpl_cache.push((t.name.clone(), *db, fill, path.clone(), tabs.clone()));
            for (opi, opname) in ["insert", "update", "delete"].iter().enumerate() {
                if t.singleton && opname != &"update" {
                    continue;
                }
                if *opname == "update" && !t.has_non_key() {
                    continue;
                }
                for cfg in [CFG_A, CFG_B] {
                    let spec = CaseSpec {
                        label: format!("{} {}", t.name, opname),
                        db: *db,
                        class: Class::Ordinary,
                        rows: vec![(Box::leak(t.name.clone().into_boxed_str()) as &str, 1)],
                        commit: true,
                    };
                    let name = t.name.clone();
                    let opn = *opname;
                    let r = run_case(
                        &work,
                        &KEY,
                        &path,
                        &tabs,
                        fill,
                        cfg,
                        &spec,
                        None,
                        &move |c: &Ctx| {
                            c.exec("BEGIN IMMEDIATE");
                            match opn {
                                "insert" => c.ins(&name, INS),
                                "update" => c.upd(&name, 0),
                                _ => c.del(&name, 0),
                            }
                            c.exec("COMMIT");
                        },
                    );
                    runs += 1;
                    est = r.est_rule;
                    let w_ = r.worst_pages();
                    let cur: i64 = cells[opi].parse().unwrap_or(-1);
                    if w_ > cur {
                        cells[opi] = w_.to_string();
                    }
                    if !r.pass() {
                        bad.push(format!(
                            "{} {} {:?} {}: frames {} peak {} estimate {}",
                            t.name,
                            opname,
                            fill,
                            cfg_name(&cfg),
                            r.frames,
                            r.peak_pages,
                            r.est_rule
                        ));
                    }
                }
            }
            let _ = fs::remove_dir_all(work.join(format!("tpl-{db:?}-{fill:?}-{}", t.name)));
        }
        single_fail += bad.len();
        let verdict = if bad.is_empty() {
            "within estimate".to_string()
        } else {
            format!("**OVER ESTIMATE** ({})", bad.len())
        };
        failures.extend(bad);
        w!(
            "| `{}` | {} | {} | {} | {} | {} |",
            t.name,
            est,
            cells[0],
            cells[1],
            cells[2],
            verdict
        );
    }
    w!("\n{runs} single-table runs, {single_fail} over their estimate.");
    tpl_cache.clear();

    // ---- compound operations ----------------------------------------------------------------------
    w!("\n## Whole operations\n");
    w!(
        "Run on the Used database (every table preloaded, then every third row deleted), once with `cache_spill` on and a 64 KiB cache and once with it off and the default cache. 'Pages' is the larger of WAL frames appended and peak extra space, worst of the two runs. 'Rule' is the section 5 estimate (each row rounded up to pages, doubled, plus 16); 'Tight' rounds the total bytes once. The class allowance is the table in section 5: ordinary and cleanup 1,024 pages, essential 320.\n"
    );
    w!(
        "| Operation | Class | Row bytes (max) | Pages | Rule | Tight | Within rule | Within class |\n| --- | --- | ---: | ---: | ---: | ---: | --- | --- |"
    );
    let (ep, etabs_full) = template(&work, &KEY, Db::Endpoint, Fill::Used, None);
    let (cp, ctabs_full) = template(&work, &KEY, Db::Carrier, Fill::Used, None);
    let mut over_class: Vec<String> = Vec::new();
    for c in compounds() {
        let (path, tabs) = if c.db == Db::Endpoint {
            (&ep, &etabs_full)
        } else {
            (&cp, &ctabs_full)
        };
        let mut worst: Option<Result1> = None;
        for cfg in [CFG_A, CFG_B] {
            let spec = CaseSpec {
                label: c.name.to_string(),
                db: c.db,
                class: c.class,
                rows: c.rows.clone(),
                commit: c.commit,
            };
            let r = run_case(
                &work,
                &KEY,
                path,
                tabs,
                Fill::Used,
                cfg,
                &spec,
                None,
                &*c.run,
            );
            if !r.pass() {
                failures.push(format!(
                    "{}: {} frames {} peak {} estimate {} ({})",
                    c.name,
                    cfg_name(&cfg),
                    r.frames,
                    r.peak_pages,
                    r.est_rule,
                    if r.setup_ok { "estimate" } else { "set-up" }
                ));
            }
            if worst
                .as_ref()
                .is_none_or(|w| r.worst_pages() > w.worst_pages())
            {
                worst = Some(r);
            }
        }
        let r = worst.unwrap();
        if r.over_class() {
            over_class.push(format!(
                "{} ({} pages, {})",
                c.name,
                r.worst_pages(),
                r.class.label()
            ));
        }
        w!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            c.name,
            r.class.label(),
            r.row_bytes,
            r.worst_pages(),
            r.est_rule,
            r.est_tight,
            if r.pass() { "yes" } else { "**NO**" },
            if r.over_class() { "**OVER**" } else { "yes" }
        );
    }
    if !over_class.is_empty() {
        w!(
            "\n**Operations over their class allowance** (a finding about the layout or the class, not a harness failure):\n"
        );
        for o in &over_class {
            w!("- {o}");
        }
    }

    // ---- a session at the largest size libsignal let us build -------------------------------------------
    w!("
## A session record at the largest size observed (not the stated 512 KB)
");
    w!("`experiments/libsignal-record-sizes` built a session of {} bytes by giving libsignal 43 set-ups, each followed by a gap of 2,000 skipped message keys (libsignal keeps 40 archived states). The stated limit is 524,288. The row below shows what writing that record costs in pages, with no estimate failure raised, because it is a finding about the limit, not a bug in the harness.
", rec::SESSION_OBSERVED_MAX);
    w!("| Operation | Pages (frames or peak) | Rule for 512 KB | Rule for this size | Essential class (320) | Ordinary class (1,024) |
| --- | ---: | ---: | ---: | --- | --- |");
    for (label, size) in [
        (
            "update the session row, 6,179,989 bytes (40 archived states, 1 gapped chain each)",
            rec::SESSION_OBSERVED_MAX,
        ),
        (
            "update the session row, 19,131,707 bytes (40 archived states, 5 gapped chains each)",
            19_131_707usize,
        ),
    ] {
        let cfgs = [CFG_A, CFG_B];
        let mut worst = 0i64;
        for cfg in cfgs {
            let spec = CaseSpec {
                label: label.to_string(),
                db: Db::Endpoint,
                class: Class::Essential,
                rows: vec![("sessions", 1)],
                commit: true,
            };
            let r = run_case(
                &work,
                &KEY,
                &ep,
                &etabs_full,
                Fill::Used,
                cfg,
                &spec,
                Some(estimate_rule(&[size])),
                &|c: &Ctx| {
                    c.exec("BEGIN IMMEDIATE");
                    c.conn
                        .execute(
                            "UPDATE sessions SET record = ?1 WHERE contact = ?2",
                            rusqlite::params![
                                yap_sqlcipher_store::blob(size, 77),
                                c.tab("sessions").row(0, 0)[0].clone()
                            ],
                        )
                        .unwrap();
                    c.sample();
                    c.exec("COMMIT");
                },
            );
            worst = worst.max(r.worst_pages());
        }
        w!(
            "| {label} | {worst} | {} | {} | {} | {} |",
            estimate_rule(&[rec::SESSION]),
            estimate_rule(&[size]),
            if worst as usize <= 320 {
                "fits"
            } else {
                "**does not fit**"
            },
            if worst as usize <= 1024 {
                "fits"
            } else {
                "**does not fit**"
            }
        );
    }

    // ---- WAL reuse, hook and automatic checkpoint --------------------------------------------------------
    w!("\n## Write-ahead log reuse across commits\n");
    {
        let dir = work.join("walreuse");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.db");
        fs::copy(&ep, &path).unwrap();
        let mut conn = yap_sqlcipher_store::reopen(&path, &KEY).unwrap();
        let auto_before: i64 = conn
            .query_row("PRAGMA wal_autocheckpoint", [], |r| r.get(0))
            .unwrap();
        let frames = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let f2 = frames.clone();
        conn.wal_hook(Some(
            move |_: &mut rusqlite::hooks::Wal, n: std::ffi::c_int| {
                f2.store(n as i64, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            },
        ))
        .unwrap();
        let auto: i64 = conn
            .query_row("PRAGMA wal_autocheckpoint", [], |r| r.get(0))
            .unwrap();
        let auto_threshold = if auto_before > 0 { auto_before } else { 1000 };
        let tabs = &etabs_full;
        let one = |n: u64| {
            conn.execute_batch("BEGIN IMMEDIATE").unwrap();
            tabs.iter()
                .find(|t| t.name == "sessions")
                .unwrap()
                .update(&conn, 0, 10 + n);
            tabs.iter()
                .find(|t| t.name == "history")
                .unwrap()
                .insert(&conn, INS + n, 0);
            conn.execute_batch("COMMIT").unwrap();
        };
        let wal = || yap_sqlcipher_store::sizes(&dir, &path).wal;
        let mut prev = frames.load(std::sync::atomic::Ordering::SeqCst);
        let mut per = Vec::new();
        for n in 0..20u64 {
            one(n);
            let now = frames.load(std::sync::atomic::Ordering::SeqCst);
            per.push(now - prev);
            prev = now;
        }
        let after20 = wal();
        let frames20 = frames.load(std::sync::atomic::Ordering::SeqCst);
        let cp: (i64, i64, i64) = conn
            .query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        for n in 20..25u64 {
            one(n);
        }
        let after_reuse = wal();
        let frames_after = frames.load(std::sync::atomic::Ordering::SeqCst);
        w!(
            "Receive-style commit (512 KB session update plus a history row), 20 times with the hook installed and no checkpoint:\n"
        );
        w!(
            "- `wal_autocheckpoint` read back before the hook was installed: {auto_before}; after: {auto}. Log length after 20 commits: {after20} bytes, {frames20} frames. Each commit appended {}-{} frames. No automatic checkpoint ran (installing the hook replaces it): {}.",
            per.iter().min().unwrap(),
            per.iter().max().unwrap(),
            if frames20 > auto_threshold {
                "the log grew past the automatic threshold with no checkpoint, so confirmed"
            } else {
                "not confirmed"
            }
        );
        w!(
            "- `PRAGMA wal_checkpoint(PASSIVE)` returned (busy {}, log frames {}, checkpointed {}). Five more commits afterwards: log length {after_reuse} bytes ({} the length before), hook frame count {frames_after}.",
            cp.0,
            cp.1,
            cp.2,
            if after_reuse <= after20 {
                "not longer than"
            } else {
                "LONGER than"
            }
        );
        if after_reuse > after20 {
            failures.push("log was not reused after a passive checkpoint".to_string());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- cipher_integrity_check on the filled schema ----------------------------------------------------------
    w!("\n## `PRAGMA cipher_integrity_check` and `integrity_check` on the filled databases\n");
    for (label, p) in [("endpoint, Used", &ep), ("carrier, Used", &cp)] {
        let conn = yap_sqlcipher_store::reopen(p, &KEY).unwrap();
        let ci: Vec<String> = conn
            .prepare("PRAGMA cipher_integrity_check")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let ic: String = conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        let len = fs::metadata(p).unwrap().len();
        w!(
            "- {label}: file {len} bytes ({} pages); `cipher_integrity_check` returned {} rows; `integrity_check`: {ic}.",
            len / 4096,
            ci.len()
        );
        if !ci.is_empty() || ic != "ok" {
            failures.push(format!("integrity check failed on {label}"));
        }
    }

    // ---- verdict ---------------------------------------------------------------------------------------------------------------
    w!("\n## Result\n");
    w!(
        "- elapsed {:.0} s{}",
        started.elapsed().as_secs_f64(),
        if quick {
            " (quick: five tables only)"
        } else {
            ""
        }
    );
    if failures.is_empty() {
        w!(
            "- **PASS**: every measured operation stayed within its section 5 estimate; set-up checks passed."
        );
    } else {
        w!("- **FAILED**: {} problems:", failures.len());
        for f in &failures {
            w!("  - {f}");
        }
    }
    fs::write(&report_path, &md).unwrap();
    print!("{md}");
    if !failures.is_empty() {
        eprintln!("FAILED: {} problems", failures.len());
        std::process::exit(1);
    }
}
