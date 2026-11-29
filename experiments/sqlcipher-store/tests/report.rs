//! Regression tests for finding 4 of the tenth review: an incomplete run must never leave an
//! older passing report in place, and an empty or malformed matrix must not count as a pass.

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};

use yap_sqlcipher_store::report::*;
use yap_sqlcipher_store::*;

const KEY: [u8; 32] = [0x42; 32];

/// One real, passing outcome, cloned into every expected tuple so these tests need not run the
/// real 56-run matrix again (that is `full_matrix_passes`).
fn synthetic_matrix() -> Vec<Outcome> {
    let work = scratch("synthetic");
    let template = run_case(
        &work,
        &KEY,
        Op::UpdateSession,
        Variant::Fresh,
        Config {
            cache_spill: true,
            cache_size_pages: None,
        },
    );
    assert!(template.pass());
    expected_tuples()
        .into_iter()
        .map(|(op, variant, spill, cache)| Outcome {
            op,
            variant,
            config: Config {
                cache_spill: spill,
                cache_size_pages: cache,
            },
            ..template.clone()
        })
        .collect()
}

fn results_dir(name: &str) -> std::path::PathBuf {
    scratch(name).join("results")
}

fn read(dir: &std::path::Path) -> String {
    fs::read_to_string(dir.join(MEASUREMENTS_FILE)).unwrap()
}

/// Control: a full, exact, passing matrix writes a passing report and replaces the marker.
#[test]
fn exact_matrix_writes_a_passing_report() {
    let dir = results_dir("rep-ok");
    let m = synthetic_matrix();
    assert_eq!(m.len(), 56);
    check_exact_matrix(&m).unwrap();
    let md = produce_report(&dir, || Ok((m, (1, 2, 3)))).expect("passing run");
    assert!(
        md.contains("every case within its estimate") && md.contains("56 of 56 outcomes passed")
    );
    assert_eq!(read(&dir), md);
    assert!(!read(&dir).contains("INCOMPLETE"));
}

/// An earlier passing report exists; the next run is missing one row. The old report must be gone
/// and the file must say FAILED, not pass.
#[test]
fn missing_row_after_an_earlier_successful_run_leaves_no_passing_report() {
    let dir = results_dir("rep-missing");
    let full = synthetic_matrix();
    produce_report(&dir, || Ok((full.clone(), (0, 0, 0)))).unwrap();
    assert!(
        read(&dir).contains("every case within its estimate"),
        "set-up: an earlier pass is on disk"
    );

    let mut short = full.clone();
    short.remove(17);
    let err = produce_report(&dir, || Ok((short, (0, 0, 0)))).unwrap_err();
    assert!(err.contains("missing"), "{err}");
    let now = read(&dir);
    assert!(now.contains("FAILED"), "{now}");
    assert!(
        !now.contains("every case within its estimate"),
        "an old passing summary survived"
    );
}

/// An early error or panic inside the run leaves the marker (panic) or a FAILED report (error),
/// never the earlier pass.
#[test]
fn early_operation_error_or_panic_leaves_no_passing_report() {
    let dir = results_dir("rep-early");
    let full = synthetic_matrix();
    produce_report(&dir, || Ok((full, (0, 0, 0)))).unwrap();
    assert!(read(&dir).contains("every case within its estimate"));

    // An operation error returned by the run.
    let err =
        produce_report(&dir, || Err("insert 512 KB: disk I/O error".to_string())).unwrap_err();
    assert!(err.contains("disk I/O"));
    assert!(
        read(&dir).contains("FAILED") && !read(&dir).contains("every case within its estimate")
    );

    // A panic in the middle of the run (what an unwrap on a failed operation does, exit code 101).
    produce_report(&dir, || Ok((synthetic_matrix(), (0, 0, 0)))).unwrap();
    assert!(read(&dir).contains("every case within its estimate"));
    let r = catch_unwind(AssertUnwindSafe(|| {
        let _ = produce_report(&dir, || -> Result<_, String> {
            panic!("operation failed half-way")
        });
    }));
    assert!(r.is_err(), "the panic must propagate");
    let now = read(&dir);
    assert!(now.contains("INCOMPLETE: run in progress"), "{now}");
    assert!(!now.contains("every case within its estimate"));
}

/// A duplicated tuple with the total still 56 (one tuple missing, one doubled) is refused.
#[test]
fn duplicate_tuple_with_unchanged_count_is_refused() {
    let dir = results_dir("rep-dup");
    let mut m = synthetic_matrix();
    m[5] = m[4].clone(); // replaces one tuple by a copy of its neighbour
    assert_eq!(m.len(), 56, "the count is unchanged");
    let e = check_exact_matrix(&m).unwrap_err();
    assert!(e.contains("duplicate") && e.contains("missing"), "{e}");
    let err = produce_report(&dir, || Ok((m, (0, 0, 0)))).unwrap_err();
    assert!(err.contains("duplicate"));
    assert!(read(&dir).contains("FAILED"));
    assert!(!read(&dir).contains("every case within its estimate"));
}

/// Extras (57 outcomes) and a wrong tuple at the right count are refused too.
#[test]
fn extra_outcome_is_refused() {
    let mut m = synthetic_matrix();
    m.push(m[0].clone());
    let e = check_exact_matrix(&m).unwrap_err();
    assert!(e.contains("57") && e.contains("duplicate"), "{e}");
}

#[test]
fn empty_slice_is_refused() {
    let r = catch_unwind(|| assert_all_pass(&[]));
    assert!(r.is_err(), "assert_all_pass must refuse an empty slice");
    assert!(check_exact_matrix(&[]).is_err());
    let dir = results_dir("rep-empty");
    assert!(produce_report(&dir, || Ok((vec![], (0, 0, 0)))).is_err());
    assert!(!read(&dir).contains("every case within its estimate"));
}

/// The marker goes down before anything else: a run that dies immediately leaves it.
#[test]
fn marker_is_written_before_the_run_starts() {
    let dir = results_dir("rep-marker");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(MEASUREMENTS_FILE),
        "OLD PASSING REPORT every case within its estimate",
    )
    .unwrap();
    let seen = std::cell::RefCell::new(String::new());
    let _ = produce_report(&dir, || {
        *seen.borrow_mut() = fs::read_to_string(dir.join(MEASUREMENTS_FILE)).unwrap();
        Err("stop".to_string())
    });
    assert!(
        seen.borrow().contains("INCOMPLETE: run in progress"),
        "marker was not in place when the run began"
    );
}
