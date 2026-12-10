//! Fast build and test loop, tooling part (GitHub #669; spec AI/architect_spec_build_perf.md;
//! rows BP1-BP8).
//!
//! The release profile builds with thin LTO and parallel codegen units while every flag that
//! carries a security property stays pinned (`panic = "unwind"`, `overflow-checks = true`,
//! `strip = "symbols"`). A `release-fast` profile exists for local optimized iteration only and
//! never reaches a packaging, install or CI build: BP8 refuses any `--profile`, any `release-fast`
//! and any `CARGO_PROFILE_RELEASE_*` override except `DEBUG` in every build path, and any Nix
//! `buildType` other than `release`. Debug information of dev and test builds is line tables only. cargo-nextest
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

use crate::remote_companion_contract::{read, workspace_root};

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
    // `debug` also covers `debug-assertions`; `strip` keeps the shipped flag of BP1 inherited.
    for forbidden in ["panic", "overflow-checks", "debug", "strip"] {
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
            "BP8",
            "`strip`",
        ],
        "the ADR entry",
    );
}

/// Build paths named one by one: install, packaging and release scripts and manifests. Every
/// `tests/docker/*.sh`, `tests/docker/Dockerfile*`, `nix/*.nix` and `.github/workflows/*.yml`
/// file is added by directory listing, so a new one is covered without editing this list.
const NAMED_BUILD_PATHS: &[&str] = &[
    "scripts/setup.sh",
    "scripts/install.sh",
    "scripts/install_remote.sh",
    "scripts/build_deb.sh",
    "scripts/build_rpm.sh",
    "scripts/build_arch.sh",
    "scripts/build_packages.sh",
    "scripts/release_dry_run.sh",
    "packaging/debian/rules",
    "packaging/rpm/soos.spec",
    "packaging/arch/PKGBUILD",
    "flake.nix",
    "save.sh",
    "run_tests.sh",
];

/// Files of `dir` (relative to the workspace root) accepted by `keep`, sorted.
fn listed(dir: &str, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(workspace_root().join(dir))
        .unwrap_or_else(|e| panic!("Cannot list {dir}: {e}"))
        .map(|entry| {
            entry
                .expect("directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| keep(name))
        .map(|name| format!("{dir}/{name}"))
        .collect();
    files.sort();
    files
}

#[test]
fn test_bp8_no_build_path_selects_another_profile_or_overrides_the_release_profile() {
    let mut paths: Vec<String> = NAMED_BUILD_PATHS.iter().map(|p| (*p).to_string()).collect();
    paths.extend(listed("tests/docker", |n| {
        n.ends_with(".sh") || n.starts_with("Dockerfile")
    }));
    paths.extend(listed("nix", |n| n.ends_with(".nix")));
    paths.extend(listed(".github/workflows", |n| {
        n.ends_with(".yml") || n.ends_with(".yaml")
    }));
    assert!(
        paths.iter().any(|p| p == "tests/docker/test_suite.sh")
            && paths.iter().any(|p| p == "nix/package.nix")
            && paths.iter().any(|p| p == ".github/workflows/ci.yml"),
        "BP8 must scan the Docker scripts, the Nix package and the CI workflows; found {paths:?}"
    );

    for rel in &paths {
        let text = read(rel);
        for (n, line) in text.lines().enumerate() {
            let at = format!("{rel}:{}: '{}'", n + 1, line.trim());
            // Any line that mentions `cargo build`, wherever it starts (`bash -lc '...'`,
            // `(cd ... && cargo build`, `BUILD_CMD=(cargo build`), comments and messages included.
            if line.contains("cargo build") {
                assert!(
                    !line.contains("--profile"),
                    "BP8: a build path selects a custom profile; installed, packaged and CI \
                     artifacts come from [profile.release] only (GitHub #669): {at}"
                );
            }
            assert!(
                !line.contains("release-fast"),
                "BP8: `release-fast` is for local iteration only and must never appear in a \
                 build path (GitHub #669): {at}"
            );
            for (i, _) in line.match_indices("CARGO_PROFILE_RELEASE_") {
                assert!(
                    line[i..].starts_with("CARGO_PROFILE_RELEASE_DEBUG"),
                    "BP8: a build path overrides [profile.release] through the environment; \
                     only CARGO_PROFILE_RELEASE_DEBUG is allowed (GitHub #669): {at}"
                );
            }
            if line.contains("buildType") {
                assert_eq!(
                    line.split('#').next().unwrap_or("").trim(),
                    "buildType = \"release\";",
                    "BP8: the Nix package must build with the release profile: {at}"
                );
            }
        }
    }

    // The three install paths outside the PAM-01 packaging list must keep building release, so
    // the scan above cannot pass vacuously.
    for rel in [
        "scripts/setup.sh",
        "scripts/install.sh",
        "scripts/install_remote.sh",
    ] {
        assert!(
            read(rel)
                .lines()
                .any(|l| l.contains("cargo build") && l.contains("--release")),
            "BP8: {rel} must build with `cargo build --release`"
        );
    }
}
