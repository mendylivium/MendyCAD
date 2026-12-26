//! The scripts that compare both kernels (`stress.py`, `compare.py`) must
//! not pass what is missing, crashed or broken: held against made-up
//! programs in `harness_test.py`. Needs `python3`.
use std::process::Command;

#[test]
fn scripts_pass_only_full_comparisons() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let out = Command::new("python3").arg(format!("{dir}/harness_test.py")).output().expect("python3 is needed for this test");
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{text}");
}
