//! Fast build and test loop, tooling part (GitHub #669; spec AI/architect_spec_build_perf.md;
//! rows BP1-BP7).
//!
//! The release profile builds with thin LTO and parallel codegen units while every flag that
//! carries a security property stays pinned (`panic = "unwind"`, `overflow-checks = true`,
//! `strip = "symbols"`). A `release-fast` profile exists for local optimized iteration only and
//! never reaches a packaging, install or CI build (the packaging contract already refuses any
//! `--profile` there). Debug information of dev and test builds is line tables only. cargo-nextest
//! runs the suites that CI runs single-threaded in a serial test group. The documents describe
//! the developer accelerators as shell environment variables, never as `~/.cargo/config.toml`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use crate::remote_companion_contract::read;

/// The body of the TOML table `header` (up to the next table header).
fn table<'a>(content: &'a str, header: &str) -> &'a str {
    let start = content
        .lines()
        .scan(0usize, |offset, line| {
            let at = *offset;
            *offset += line.len() + 1;
            Some((at, line))
        })
        .find(|(_, line)| line.trim() == header)
        .map(|(at, _)| at)
        .unwrap_or_else(|| panic!("TOML table '{header}' not found"));
    let body = &content[start + header.len()..];
    let end = body.find("\n[").unwrap_or(body.len());
    &body[..end]
}

/// The non-comment `key = value` lines of a TOML table body, comments stripped.
fn settings(body: &str) -> Vec<String> {
    body.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn assert_mentions(text: &str, needles: &[&str], what: &str) {
    let text = squash(text);
    for needle in needles {
        assert!(
            text.contains(&squash(needle)),
            "{what} must mention `{needle}`"
        );
    }
}

#[test]
fn test_bp1_release_profile_is_thin_lto_parallel_codegen_with_security_flags_pinned() {
    let cargo = read("Cargo.toml");
    let release = settings(table(&cargo, "[profile.release]"));
    for expected in [
        "opt-level = 3",
        "lto = \"thin\"",
        "codegen-units = 16",
        "panic = \"unwind\"",
        "overflow-checks = true",
        "strip = \"symbols\"",
    ] {
        assert_eq!(
            release.iter().filter(|l| l.as_str() == expected).count(),
            1,
            "[profile.release] must set `{expected}` exactly once (GitHub #669, ADR 2026-12-02 \
             \"Release Profile: Thin LTO and Parallel Codegen\"); found {release:?}"
        );
    }
    assert_eq!(
        release.len(),
        6,
        "[profile.release] must hold exactly the six reviewed settings; found {release:?}"
    );
}

#[test]
fn test_bp2_release_fast_profile_inherits_release_and_overrides_no_security_flag() {
    let cargo = read("Cargo.toml");
    let fast = settings(table(&cargo, "[profile.release-fast]"));
    assert!(
        fast.iter().any(|l| l == "inherits = \"release\""),
        "[profile.release-fast] must inherit [profile.release]; found {fast:?}"
    );
    for forbidden in ["panic", "overflow-checks", "debug-assertions"] {
        assert!(
            !fast.iter().any(|l| l.starts_with(forbidden)),
            "[profile.release-fast] must not override `{forbidden}` (it inherits the release \
             value); found {fast:?}"
        );
    }
}

#[test]
fn test_bp3_dev_and_test_profiles_use_line_tables_only() {
    let cargo = read("Cargo.toml");
    for header in ["[profile.dev]", "[profile.test]"] {
        let body = settings(table(&cargo, header));
        assert!(
            body.iter().any(|l| l == "debug = \"line-tables-only\""),
            "{header} must set debug = \"line-tables-only\"; found {body:?}"
        );
        assert!(
            body.iter().any(|l| l == "overflow-checks = true"),
            "{header} must keep overflow-checks = true; found {body:?}"
        );
    }
}

#[test]
fn test_bp4_nextest_runs_the_ci_single_threaded_suites_in_a_serial_group() {
    let nextest = read(".config/nextest.toml");
    assert_mentions(
        &nextest,
        &[
            "[test-groups.serial]",
            "max-threads = 1",
            "package(soos-vision) and binary(bench_tests)",
            "package(soos-camera-v4l) and binary(shutdown_tests)",
            "test-group = \"serial\"",
        ],
        ".config/nextest.toml",
    );
    let ci = read(".github/workflows/ci.yml");
    for suite in [
        "-p soos-vision --test bench_tests -- --test-threads=1",
        "-p soos-camera-v4l --test shutdown_tests -- --test-threads=1",
    ] {
        assert!(
            ci.contains(suite),
            "the serial group must mirror the single-threaded CI suites; CI no longer runs `{suite}`: update .config/nextest.toml"
        );
    }
}

#[test]
fn test_bp5_guidelines_document_the_release_profile_rationale() {
    let guide = read("Docs/SECURITY_AND_QUALITY_GUIDELINES.md");
    assert_mentions(
        &guide,
        &[
            "lto = \"thin\"",
            "codegen-units = 16",
            "Release Profile: Thin LTO and Parallel Codegen",
            "release-fast",
        ],
        "Docs/SECURITY_AND_QUALITY_GUIDELINES.md",
    );
    assert!(
        !guide.contains("| `codegen-units` | `1` |"),
        "the guidelines table must no longer pin codegen-units = 1"
    );
}

#[test]
fn test_bp6_loop_documents_nextest_release_fast_and_env_only_accelerators() {
    let agents = read("AGENTS.md");
    let start = agents
        .find("## Fast Build and Test Loop (MANDATORY)")
        .expect("AGENTS.md loop section");
    let body = &agents[start..];
    let body = &body[..body[3..].find("\n## ").map_or(body.len(), |i| i + 3)];
    assert_mentions(
        body,
        &[
            "cargo nextest run --locked -p",
            "--profile release-fast",
            "RUSTC_WRAPPER=sccache",
            "-C link-arg=-fuse-ld=mold",
            "never in `~/.cargo/config.toml`",
            "remove them from your login profile",
        ],
        "AGENTS.md Fast Build and Test Loop",
    );
    let guide = read("Docs/DEVELOPMENT_WORKFLOW.md");
    assert_mentions(
        &guide,
        &[
            "cargo nextest run",
            "--profile release-fast",
            "sccache",
            "mold",
        ],
        "Docs/DEVELOPMENT_WORKFLOW.md",
    );
    assert!(
        !squash(body).contains("`install.sh --build` runs a login shell,"),
        "the loop must not claim install.sh --build always runs a login shell"
    );
}

#[test]
fn test_bp7_adr_records_the_release_profile_decision() {
    let decisions = read("AI/DECISIONS.md");
    let entry = decisions
        .lines()
        .find(|l| l.contains("Release Profile: Thin LTO and Parallel Codegen"))
        .expect("AI/DECISIONS.md must record the ADR (GitHub #669)");
    assert_mentions(
        entry,
        &[
            "GitHub #669",
            "`panic = \"unwind\"`",
            "`overflow-checks = true`",
            "T10",
            "release-fast",
        ],
        "the ADR entry",
    );
}
