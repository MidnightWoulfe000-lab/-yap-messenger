//! Runs the section 5 measurement matrix and writes `results/measurements.md` and
//! `results/settings.txt`. Exits non-zero on any failure or incomplete run; the report file is
//! replaced by an INCOMPLETE marker before anything else happens (see `report.rs`).

use std::fmt::Write as _;
use std::fs;

use yap_sqlcipher_store::report::produce_report;
use yap_sqlcipher_store::*;

const KEY: [u8; 32] = [0x42; 32];

fn main() {
    let results = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("results");
    let outcome = produce_report(&results, || {
        let work = scratch("report");
        // Settings, read back from a live connection.
        let conn = open(&work.join("settings.db"), &KEY).map_err(|e| e.to_string())?;
        conn.execute_batch("CREATE TABLE t(x)")
            .map_err(|e| e.to_string())?;
        let mut settings = String::new();
        for (k, v) in settings_report(&conn) {
            writeln!(settings, "{k} = {v}").unwrap();
        }
        drop(conn);
        fs::write(results.join("settings.txt"), &settings).map_err(|e| e.to_string())?;
        print!("{settings}");

        let mut outcomes = run_matrix(&work, &KEY);
        // Self-test of the exit code: with YAP_GATE1_FORCE_FAIL=1 one extra outcome with an estimate
        // forced far too small is added, so the run must fail and exit non-zero.
        if std::env::var_os("YAP_GATE1_FORCE_FAIL").is_some() {
            outcomes.push(run_case_with(
                &work,
                &KEY,
                Op::InsertSession,
                Variant::Fresh,
                configs()[0].1,
                Some(10),
            ));
        }
        Ok((outcomes, incremental_vacuum_run(&work, &KEY)))
    });
    match outcome {
        Ok(md) => {
            print!("{md}");
            println!("\n56 of 56 outcomes passed");
        }
        Err(e) => {
            if let Ok(md) = fs::read_to_string(results.join(report::MEASUREMENTS_FILE)) {
                print!("{md}");
            }
            eprintln!("FAILED: {e}");
            std::process::exit(1);
        }
    }
}
