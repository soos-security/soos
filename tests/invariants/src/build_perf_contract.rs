//! Fast build and test loop, tooling part (GitHub #669; spec AI/architect_spec_build_perf.md;
//! rows BP1-BP9).
//!
//! The release profile builds with thin LTO and parallel codegen units while every flag that
//! carries a security property stays pinned (`panic = "unwind"`, `overflow-checks = true`,
//! `strip = "symbols"`). A `release-fast` profile exists for local optimized iteration only and
//! never reaches a packaging, install or CI build: BP8 refuses, in every build path, any
//! `--profile` or `--config profile.*` on a `cargo build` command (continued lines joined), any
//! `release-fast`, any `CARGO_PROFILE_RELEASE_*` override except exactly `DEBUG`, any `RUSTFLAGS`
//! that sets `panic`, `overflow-checks` or `debug-assertions`, and any Nix `buildType` other than
//! `release`. BP2 also refuses per-package overrides of the security flags in both release
//! profiles and any repository `.cargo/config*`. Debug information of dev and test builds is line
//! tables only. cargo-nextest runs every suite that CI runs single-threaded in a serial test
//! group, and the wall-clock denial-timing suite alone on the machine. The documents describe the
//! developer accelerators as shell environment variables, never as `~/.cargo/config.toml`.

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

/// The non-comment `key = value` lines of a TOML table body, comments stripped and a quoted key
/// (`"overflow-checks" = false`) unquoted, so a key compares the same however it is spelled.
fn settings(body: &str) -> Vec<String> {
    body.lines()
        .map(|l| normalize_setting(l.split('#').next().unwrap_or("")))
        .filter(|l| !l.is_empty())
        .collect()
}

/// One TOML `key = value` line with the quotes of its key removed and surrounding space trimmed.
fn normalize_setting(line: &str) -> String {
    let line = line.trim();
    match line.split_once('=') {
        Some((key, value)) => format!("{} = {}", key.trim().replace(['"', '\''], ""), value.trim()),
        None => line.to_string(),
    }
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
    // `debug` also covers `debug-assertions`; `strip` keeps the shipped flag of BP1 inherited;
    // `package` refuses dotted per-package keys such as `package."*".overflow-checks = false`.
    for forbidden in ["panic", "overflow-checks", "debug", "strip", "package"] {
        assert!(
            !fast.iter().any(|l| l.starts_with(forbidden)),
            "[profile.release-fast] must not override `{forbidden}` (it inherits the release \
             value); found {fast:?}"
        );
    }

    // Per-package and build-override sub-tables of both release profiles must not touch a
    // security flag either: Cargo accepts `overflow-checks`, `debug-assertions` and `strip` there.
    let mut header = String::new();
    for (n, raw) in cargo.lines().enumerate() {
        let line = normalize_setting(raw.split('#').next().unwrap_or(""));
        if line.starts_with('[') {
            header = line.replace(['"', '\'', ' '], "");
            continue;
        }
        let sub_table = ["[profile.release.", "[profile.release-fast."]
            .iter()
            .any(|p| header.starts_with(p));
        if sub_table {
            for forbidden in SECURITY_FLAGS {
                assert!(
                    !line.starts_with(forbidden),
                    "BP2: {header} overrides the security flag `{forbidden}` of the release \
                     profile (GitHub #669): Cargo.toml:{}: '{line}'",
                    n + 1
                );
            }
        }
    }

    // A repository `.cargo/config` would reach every build of the workspace, packaging included.
    for name in ["config", "config.toml"] {
        let path = workspace_root().join(".cargo").join(name);
        assert!(
            !path.exists(),
            "BP2: the repository must not carry {}: profiles and flags live in Cargo.toml only \
             (GitHub #669)",
            path.display()
        );
    }
}

/// The profile keys that carry a security property of the shipped artifacts.
const SECURITY_FLAGS: [&str; 4] = ["panic", "overflow-checks", "debug-assertions", "strip"];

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

/// The synthetic frames of the mock camera and the volatile wipe of every dropped `Frame` are
/// compiled into these two crates, so the `zeroize` override does not reach them. Unoptimized,
/// one `notify_activity` of the mock camera took 12 to 58 ms, which the VPAD-01 timing test
/// measured as a late denial.
#[test]
fn test_bp9_dev_profile_optimizes_the_crates_that_build_and_wipe_frames() {
    let cargo = read("Cargo.toml");
    let guidelines = read("Docs/SECURITY_AND_QUALITY_GUIDELINES.md");
    for krate in ["soos-frame", "soos-camera-v4l"] {
        let body = settings(table(&cargo, &format!("[profile.dev.package.{krate}]")));
        assert_eq!(
            body,
            ["opt-level = 3"],
            "[profile.dev.package.{krate}] must raise opt-level and nothing else"
        );
        let row = guidelines
            .lines()
            .find(|l| l.starts_with("| `[profile.dev.package.<crate>] opt-level`"))
            .expect("the guidelines document the per-crate dev overrides");
        assert!(
            row.contains(&format!("`{krate}`")),
            "the row must list {krate}"
        );
    }
}

/// The `[[profile.default.overrides]]` blocks of `.config/nextest.toml`, as their settings.
fn nextest_default_overrides(nextest: &str) -> Vec<Vec<String>> {
    let mut blocks = Vec::new();
    let mut current: Option<Vec<String>> = None;
    for raw in nextest.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            if let Some(block) = current.take() {
                blocks.push(block);
            }
            if line == "[[profile.default.overrides]]" {
                current = Some(Vec::new());
            }
        } else if !line.is_empty() {
            if let Some(block) = current.as_mut() {
                block.push(line.to_string());
            }
        }
    }
    blocks.extend(current);
    blocks
}

#[test]
fn test_bp4_nextest_runs_the_ci_single_threaded_suites_in_a_serial_group() {
    let nextest = read(".config/nextest.toml");
    let serial = settings(table(&nextest, "[test-groups.serial]"));
    assert_eq!(
        serial,
        ["max-threads = 1"],
        "[test-groups.serial] must run one test at a time"
    );
    let overrides = nextest_default_overrides(&nextest);

    // Every suite CI runs with `--test-threads=1`, read from ci.yml rather than listed here.
    let ci = read(".github/workflows/ci.yml");
    let suites: Vec<(String, String)> = ci
        .lines()
        .filter(|l| l.contains("cargo test") && l.contains("--test-threads=1"))
        .map(|l| {
            let words: Vec<&str> = l.split_whitespace().collect();
            let after = |flag: &str| {
                words
                    .iter()
                    .position(|w| *w == flag)
                    .and_then(|i| words.get(i + 1))
                    .map(|w| (*w).to_string())
                    .unwrap_or_else(|| panic!("ci.yml single-threaded line without {flag}: {l}"))
            };
            (after("-p"), after("--test"))
        })
        .collect();
    assert!(
        suites.len() >= 2,
        "ci.yml must still run the latency and shutdown suites single-threaded; found {suites:?}"
    );
    for (package, binary) in &suites {
        let selector = format!("package({package}) and binary({binary})");
        assert!(
            overrides.iter().any(|block| {
                block
                    .iter()
                    .any(|l| l.starts_with("filter =") && l.contains(&selector))
                    && block.iter().any(|l| l == "test-group = \"serial\"")
                    && block
                        .iter()
                        .any(|l| l == "threads-required = \"num-test-threads\"")
            }),
            "BP4: CI runs `-p {package} --test {binary}` single-threaded, so a \
             [[profile.default.overrides]] block of .config/nextest.toml must put `{selector}` \
             in test-group \"serial\" with threads-required = \"num-test-threads\" (one at \
             a time and nothing else beside it); found {overrides:?}"
        );
    }

    // The wall-clock denial-timing contract compares latencies within a tolerance: under the
    // parallel load of a full nextest run it must run alone on the machine.
    // Since GitHub #780 the suite is a module of the consolidated `tests/it` binary.
    let alone = "package(soos-daemon) and binary(it) and test(/^denial_timing_oracle_tests::/)";
    assert!(
        overrides.iter().any(|block| {
            block
                .iter()
                .any(|l| l.starts_with("filter =") && l.contains(alone))
                && block
                    .iter()
                    .any(|l| l == "threads-required = \"num-test-threads\"")
        }),
        "BP4: .config/nextest.toml must run `{alone}` with threads-required = \
         \"num-test-threads\"; found {overrides:?}"
    );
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
/// `tests/docker/*.sh`, `tests/docker/Dockerfile*`, `tests/distro/*.sh`, `nix/*.nix` and
/// `.github/workflows/*.yml` file is added by directory listing, so a new one is covered without
/// editing this list.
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
    // The Docker PAM matrix image built by run_tests.sh (T10 runs against its pam_soos.so).
    "Dockerfile",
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

/// The install paths outside the PAM-01 packaging list: each `cargo build` there builds release.
const INSTALL_PATHS: [&str; 3] = [
    "scripts/setup.sh",
    "scripts/install.sh",
    "scripts/install_remote.sh",
];

/// The command segments of a logical line (split on `&&`, `||`, `;` and `|`) that run
/// `cargo build`, or the whole line when it sets the Nix `cargoBuildFlags`. A `--profile` of
/// another command on the same line (`rustup toolchain install --profile minimal && cargo build`)
/// is therefore not mistaken for a build profile.
fn build_segments(line: &str) -> Vec<String> {
    if line.contains("cargoBuildFlags") {
        return vec![line.to_string()];
    }
    line.replace("&&", ";")
        .replace("||", ";")
        .replace('|', ";")
        .split(';')
        .filter(|segment| segment.contains("cargo build"))
        .map(str::to_string)
        .collect()
}

/// The lines of `text` with shell continuations (`\` at the end of a line) joined, each with
/// the 1-based number of its first physical line.
fn logical_lines(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut pending: Option<(usize, String)> = None;
    for (n, line) in text.lines().enumerate() {
        let (start, mut joined) = pending.take().unwrap_or((n + 1, String::new()));
        match line.trim_end().strip_suffix('\\') {
            Some(head) => {
                joined.push_str(head);
                joined.push(' ');
                pending = Some((start, joined));
            }
            None => {
                joined.push_str(line);
                out.push((start, joined));
            }
        }
    }
    out.extend(pending);
    out
}

#[test]
fn test_bp8_no_build_path_selects_another_profile_or_overrides_the_release_profile() {
    let mut paths: Vec<String> = NAMED_BUILD_PATHS.iter().map(|p| (*p).to_string()).collect();
    paths.extend(listed("tests/docker", |n| {
        n.ends_with(".sh") || n.starts_with("Dockerfile")
    }));
    paths.extend(listed("tests/distro", |n| n.ends_with(".sh")));
    paths.extend(listed("nix", |n| n.ends_with(".nix")));
    paths.extend(listed(".github/workflows", |n| {
        n.ends_with(".yml") || n.ends_with(".yaml")
    }));
    assert!(
        paths.iter().any(|p| p == "tests/docker/test_suite.sh")
            && paths
                .iter()
                .any(|p| p == "tests/distro/debian_ubuntu_test.sh")
            && paths.iter().any(|p| p == "nix/package.nix")
            && paths.iter().any(|p| p == ".github/workflows/ci.yml"),
        "BP8 must scan the Docker and distro scripts, the Nix package and the CI workflows; \
         found {paths:?}"
    );

    for rel in &paths {
        for (n, line) in logical_lines(&read(rel)) {
            let at = format!("{rel}:{n}: '{}'", line.trim());
            // Every command segment that runs `cargo build`, wherever it starts
            // (`bash -lc '...'`, `(cd ... && cargo build`, `BUILD_CMD=(cargo build`), comments and
            // messages included, and every Nix `cargoBuildFlags` list.
            for segment in build_segments(&line) {
                assert!(
                    !segment.contains("--profile"),
                    "BP8: a build path selects a custom profile; installed, packaged and CI \
                     artifacts come from [profile.release] only (GitHub #669): {at}"
                );
                let lower = segment.to_ascii_lowercase();
                assert!(
                    !(lower.contains("--config")
                        && (lower.contains("profile") || lower.contains("rustflags"))),
                    "BP8: a build path overrides a profile or the compiler flags through \
                     `--config`; installed, packaged and CI artifacts come from [profile.release] \
                     only (GitHub #669): {at}"
                );
                if INSTALL_PATHS.contains(&rel.as_str()) && segment.contains("cargo build") {
                    assert!(
                        segment.contains("--release"),
                        "BP8: every `cargo build` of {rel} must build `--release`: {at}"
                    );
                }
            }
            assert!(
                !line.contains("release-fast"),
                "BP8: `release-fast` is for local iteration only and must never appear in a \
                 build path (GitHub #669): {at}"
            );
            for (i, _) in line.match_indices("CARGO_PROFILE_RELEASE_") {
                // Exactly `DEBUG`: `CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS` is refused.
                let exact_debug = line[i..]
                    .strip_prefix("CARGO_PROFILE_RELEASE_DEBUG")
                    .is_some_and(|rest| {
                        !rest.starts_with(|c: char| c == '_' || c.is_ascii_alphanumeric())
                    });
                assert!(
                    exact_debug,
                    "BP8: a build path overrides [profile.release] through the environment; \
                     only CARGO_PROFILE_RELEASE_DEBUG is allowed (GitHub #669): {at}"
                );
            }
            if line.contains("RUSTFLAGS") {
                // rustc accepts `-C overflow_checks` as well as `-C overflow-checks`.
                let flags = line.replace('_', "-");
                for flag in ["panic=", "overflow-checks", "debug-assertions"] {
                    assert!(
                        !flags.contains(flag),
                        "BP8: a build path sets `{flag}` through RUSTFLAGS, which overrides \
                         [profile.release] (GitHub #669): {at}"
                    );
                }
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
    for rel in INSTALL_PATHS {
        assert!(
            read(rel)
                .lines()
                .any(|l| l.contains("cargo build") && l.contains("--release")),
            "BP8: {rel} must build with `cargo build --release`"
        );
    }
}
