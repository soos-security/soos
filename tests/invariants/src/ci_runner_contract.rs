//! CI runner pinning (GitHub #725, matrix CIR1).
//!
//! The Clippy job's 32-bit type check (GitHub #291) installs `gcc-multilib`, which the
//! Ubuntu 26.04 image behind `ubuntu-latest` no longer provides; every pull request then
//! failed at random depending on the image it received. The job is pinned to
//! `ubuntu-24.04`, like `android.yml` and `browser.yml`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contract tests utilize direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

fn read(rel: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf();
    fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

#[test]
fn test_cir1_multilib_job_is_pinned_to_an_image_that_ships_it() {
    let ci = read(".github/workflows/ci.yml");
    let start = ci.find("\n  clippy:\n").expect("clippy job");
    let rest = &ci[start + 1..];
    let end = rest[3..]
        .find("\n  ")
        .map(|_| {
            rest.match_indices("\n  ")
                .map(|(i, _)| i)
                .find(|&i| {
                    i > 0
                        && rest[i + 3..]
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_lowercase())
                        && rest[i + 3..]
                            .split('\n')
                            .next()
                            .is_some_and(|l| l.ends_with(':'))
                })
                .unwrap_or(rest.len())
        })
        .unwrap_or(rest.len());
    let job = &rest[..end];
    assert!(
        job.contains("gcc-multilib"),
        "the 32-bit check lives in this job"
    );
    assert!(job.contains("runs-on: ubuntu-24.04"), "pinned runner image");
    assert!(!job.contains("runs-on: ubuntu-latest"));
}
