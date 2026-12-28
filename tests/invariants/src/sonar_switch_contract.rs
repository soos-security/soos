//! The experimental sonar switch (GitHub #819 PR 4, ADR 2026-12-19 "Experimental Ultrasonic
//! Sonar Presence Sensing", amendment "PR 4", matrix SSW10–SSW14).
//!
//! - the helper writes one file, the baseline (echo magnitudes, never audio), from `store.rs`
//!   only: owner-only, 0600, a `create_new` temp renamed over it, bounded;
//! - `soos-admin sonar` mirrors the daemon's bounds and key rule;
//! - off by default everywhere, Advanced mode only, the consent text present;
//! - setup never runs the helper or its user unit and never writes the keys itself;
//! - docs, ADR amendment, matrix and walkthrough 452.
//!
//! std only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

const ADR_TITLE: &str = "Experimental Ultrasonic Sonar Presence Sensing";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    let path = workspace_root().join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("Cannot read {}: {e}", path.display()))
}

/// Source without `//` comment lines (doc comments included).
fn code(content: &str) -> String {
    content
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Shell source without comment lines.
fn shell_code(content: &str) -> Vec<&str> {
    content
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect()
}

/// The value of `const <name>: <ty> = <value>;` in `text`.
fn const_value(text: &str, name: &str) -> String {
    let start = text
        .find(&format!("const {name}: "))
        .unwrap_or_else(|| panic!("`{name}` is defined"));
    let rest = &text[start..];
    let eq = rest.find("= ").unwrap() + 2;
    let end = rest.find(';').unwrap();
    rest[eq..end].trim().to_string()
}

/// SSW10: the helper's only file write is the baseline of `store.rs`: one fixed name in the
/// owner's `soos` state directory, a `create_new` 0600 temp renamed over it, directories created
/// 0700 one component at a time, reads refusing links, other owners and group or other bits, a
/// size bound; no logging or printing there either; the record codec stores magnitudes only.
#[test]
fn test_ssw10_helper_writes_only_the_baseline_file() {
    let dir = workspace_root().join("crates/sonar-helper/src");
    let store = code(&read("crates/sonar-helper/src/store.rs"));
    for needle in [
        "pub const BASELINE_FILE_NAME: &str = \"sonar-baseline\";",
        ".create_new(true)",
        ".mode(0o600)",
        "DirBuilder::new().mode(0o700)",
        "fs::rename(&tmp, dir.join(BASELINE_FILE_NAME))",
        "meta.mode() & 0o077 != 0",
        "meta.uid() != self.uid",
        "opened.ino() != meta.ino()",
        "MAX_BASELINE_BYTES",
        "fs::symlink_metadata(",
    ] {
        assert!(store.contains(needle), "store.rs must contain `{needle}`");
    }
    for banned in [
        "File::create",
        "fs::write",
        "fs::copy",
        "set_permissions",
        "create_dir_all",
        "append(true)",
        "tracing",
        "log::",
        "println!",
        "eprintln!",
        "writeln!",
        "dbg!",
        "unsafe ",
        // Review of PR 4 (additive): no other print or foreign code, no temp-file crate.
        "print!(",
        "eprint!(",
        "extern ",
        "tempfile",
        "SampleBuf",
        "f32]",
    ] {
        assert!(
            !store.contains(banned),
            "store.rs: `{banned}` is not allowed"
        );
    }
    // Every path the store builds is the baseline file, its temp or the directory itself.
    for (at, _) in store.match_indices("dir.join(") {
        let rest = &store[at + "dir.join(".len()..];
        assert!(
            rest.starts_with("BASELINE_FILE_NAME)") || rest.starts_with("format!("),
            "store.rs joins only the baseline name or its temp: {}",
            &rest[..rest.len().min(60)]
        );
    }
    assert!(store.contains("\".{BASELINE_FILE_NAME}.{}.{n}.tmp\""));
    // No other production file writes.
    for entry in fs::read_dir(&dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "store.rs" || name == "mock.rs" || !name.ends_with(".rs") {
            continue;
        }
        let text = code(&fs::read_to_string(entry.path()).unwrap());
        for banned in [
            "OpenOptions",
            "File::create",
            "fs::rename",
            "fs::write",
            "DirBuilder",
        ] {
            assert!(
                !text.contains(banned),
                "{name}: `{banned}` outside store.rs"
            );
        }
    }
    let codec = code(&read("crates/sonar-helper/src/baseline.rs"));
    for banned in ["SampleBuf", "Capture", "std::fs", "std::io", "OpenOptions"] {
        assert!(
            !codec.contains(banned),
            "baseline.rs: `{banned}` (pure codec)"
        );
    }
    assert!(codec.contains("baseline.magnitudes()"));
    assert!(codec.contains(
        "pub const MAX_BASELINE_BYTES: usize = BASELINE_HEADER_LEN + MAX_ECHO_LAGS * 4;"
    ));
    assert!(codec.contains("Baseline::restore("));
    // The monitor loads the baseline and never calibrates.
    let cli = code(&read("crates/sonar-helper/src/cli.rs"));
    let monitor = cli
        .split("Mode::Monitor(seconds) =>")
        .nth(1)
        .expect("monitor arm");
    assert!(monitor.contains("load_baseline(store)"));
    assert!(!monitor.contains("calibrate"));
}

/// SSW11: `soos-admin sonar` mirrors the bounds and default of soos-daemon and its key rule (only
/// soos-daemon depends on `soos-presence-core`), and setup writes the keys only through it.
#[test]
fn test_ssw11_admin_mirror_and_single_writer() {
    let core = code(&read("crates/presence-core/src/sonar.rs"));
    let admin = code(&read("crates/admin-cli/src/sonar_config.rs"));
    for (core_const, admin_const) in [
        ("MIN_SONAR_MAX_UNCONFIRMED_S", "SONAR_MIN_MAX_UNCONFIRMED_S"),
        ("MAX_SONAR_MAX_UNCONFIRMED_S", "SONAR_MAX_MAX_UNCONFIRMED_S"),
        (
            "DEFAULT_SONAR_MAX_UNCONFIRMED_S",
            "SONAR_DEFAULT_MAX_UNCONFIRMED_S",
        ),
    ] {
        assert_eq!(
            const_value(&core, core_const),
            const_value(&admin, admin_const),
            "{admin_const} mirrors {core_const}"
        );
    }
    let daemon = code(&read("crates/daemon/src/config.rs"));
    assert!(daemon.contains("const SONAR_KEY_STEM: &str = \"sonar\";"));
    assert!(admin.contains("key.to_ascii_lowercase().contains(\"sonar\")"));
    assert!(admin.contains("path == \"presence.sonar_enabled\""));
    assert!(admin.contains("parse_absence_lock(&stripped).is_some_and(|a| a.on)"));
    let absence = code(&read("crates/admin-cli/src/absence_lock_config.rs"));
    assert!(absence.contains("crate::sonar_config::sonar_is_on(original)"));

    let setup = read("scripts/setup.sh");
    for line in shell_code(&setup) {
        assert!(
            !line.contains("sonar_enabled =") && !line.contains("sonar_max_unconfirmed_s ="),
            "setup.sh never writes the keys itself: {line}"
        );
    }
    assert!(setup.contains("\"${ADMIN_BIN}\" sonar \"${want}\""));
}

/// SSW12: off by default everywhere: the daemon, the admin reader, the wizard (Advanced only,
/// recommended off, asked only with the absence lock on), setup (not given, nothing changed), the
/// GUI (hidden while off) and the NixOS option.
#[test]
fn test_ssw12_off_by_default_and_advanced_only() {
    let core = code(&read("crates/presence-core/src/sonar.rs"));
    assert!(core.contains("pub const DEFAULT_SONAR_ENABLED: bool = false;"));
    let admin = code(&read("crates/admin-cli/src/sonar_config.rs"));
    assert!(admin
        .contains("enabled: false,\n        max_unconfirmed_s: SONAR_DEFAULT_MAX_UNCONFIRMED_S,"));
    let decisions = code(&read("crates/setup-tui/src/decisions.rs"));
    let recommended = decisions
        .split("pub fn recommended(self)")
        .nth(1)
        .and_then(|s| s.split("Recommended::Off").next())
        .unwrap();
    assert!(recommended.contains("Decision::Sonar"), "recommended off");
    let normal = decisions
        .split("pub fn advanced_only(self)")
        .nth(1)
        .and_then(|s| s.split("\n    }\n").next())
        .unwrap();
    assert!(!normal.contains("Sonar"), "not in the Normal question set");
    let wizard = code(&read("crates/setup-tui/src/wizard.rs"));
    assert!(wizard.contains(
        "Decision::Sonar => applies(Decision::AbsenceLock, a) && a.absence_lock == Some(true),"
    ));
    let setup = read("scripts/setup.sh");
    assert!(setup.contains("\nSONAR=\"\"\n"));
    assert!(setup.contains("[[ -n \"${want}\" && \"${want}\" == \"$1\" ]] || return 0"));
    let gui = code(&read("crates/gui-onboarding/src/sonar_status.rs"));
    assert!(gui.contains("(view != SonarView::Off).then(|| sonar_row(view))"));
    let module = read("nix/module.nix");
    let sonar = module.split("    sonar = {").nth(1).unwrap();
    assert!(sonar
        .split("};")
        .next()
        .unwrap()
        .contains("default = false;"));
}

/// SSW13: the consent text (some young people and most pets hear the tones) is in every place
/// that turns the sonar on: the wizard question, the setup help and notes, the soos-admin steps
/// and the helper usage.
#[test]
fn test_ssw13_consent_text_present() {
    let decisions = read("crates/setup-tui/src/decisions.rs");
    let question = decisions
        .split("Decision::Sonar => {")
        .nth(1)
        .and_then(|s| s.split('}').next())
        .unwrap();
    for needle in ["young people", "pets", "Experimental", "never unlocks"] {
        assert!(question.contains(needle), "wizard text: {needle}");
    }
    let setup = read("scripts/setup.sh");
    let help = setup
        .split("  --sonar <on|off>")
        .nth(1)
        .and_then(|s| s.split("  --key-unlock").next())
        .unwrap();
    for needle in ["young", "pets", "off", "never", "unlocks"] {
        assert!(help.contains(needle), "setup help: {needle}");
    }
    let notes = setup
        .split("sonar_notes() {")
        .nth(1)
        .and_then(|s| s.split("\n}\n").next())
        .unwrap();
    assert!(notes.contains("young people") && notes.contains("pets"));
    let admin = read("crates/admin-cli/src/sonar_config.rs");
    let steps = admin
        .split("pub const SONAR_USER_STEPS")
        .nth(1)
        .and_then(|s| s.split("\";").next())
        .unwrap();
    assert!(steps.contains("young people") && steps.contains("pets"));
    assert!(read("crates/sonar-helper/src/cli.rs").contains("most pets hear it"));
}

/// SSW14: setup never runs the helper or its user unit (it prints the owner's steps), and runs
/// the sonar step around the absence lock step: off before, on after.
#[test]
fn test_ssw14_setup_never_runs_the_user_helper() {
    let setup = read("scripts/setup.sh");
    for line in shell_code(&setup) {
        let trimmed = line.trim_start();
        if line.contains("SONAR_USER_UNIT") || line.contains("soos-sonar-helper") {
            assert!(
                !trimmed.contains("run_bounded"),
                "setup only prints: {line}"
            );
            assert!(
                !trimmed.starts_with("systemctl"),
                "setup only prints: {line}"
            );
            assert!(
                !trimmed.starts_with("soos-sonar-helper") && !trimmed.contains("\"${SONAR"),
                "setup never runs the helper: {line}"
            );
        }
    }
    for block in [
        "            phase_sonar off || fail_and_rollback \"sonar\"\n            phase_absence_lock || fail_and_rollback \"absence lock\"\n            phase_sonar on || fail_and_rollback \"sonar\"",
        "    phase_sonar off || fail_and_rollback \"sonar\"\n    phase_absence_lock || fail_and_rollback \"absence lock\"\n    phase_sonar on || fail_and_rollback \"sonar\"",
    ] {
        assert!(setup.contains(block), "sonar step order: {block}");
    }
    assert!(setup.contains("            sonar_written)\n                sonar_restore"));
}

/// SSW15: the docs, the ADR amendment, the matrix and walkthrough 452 record PR 4.
#[test]
fn test_ssw15_docs_adr_matrix_and_walkthrough() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE) && l.contains("[2026-12-19]"))
        .expect("ADR 2026-12-19 on the ultrasonic sonar");
    let amendment = adr.split("*PR 4 amendment").nth(1).expect("PR 4 amendment");
    for needle in [
        "sonar-baseline",
        "0600",
        "echo magnitudes",
        "never audio",
        "SAH16",
        "soos-admin sonar",
        "--sonar",
        "Advanced",
        "pets",
        "route",
        "--calibrate",
        "PR 5",
    ] {
        assert!(
            amendment.contains(needle),
            "the PR 4 amendment records `{needle}`"
        );
    }
    let helper_doc = read("Docs/SONAR_HELPER_CRATE.md");
    for needle in [
        "sonar-baseline",
        "--calibrate",
        "0600",
        "route-not-calibrated",
    ] {
        assert!(
            helper_doc.contains(needle),
            "SONAR_HELPER_CRATE.md: {needle}"
        );
    }
    let daemon = read("Docs/DAEMON.md");
    for needle in ["soos-admin sonar on", "Sonar:", "--sonar"] {
        assert!(daemon.contains(needle), "DAEMON.md: {needle}");
    }
    assert!(read("Docs/SETUP_TUI_CRATE.md").contains("`sonar`"));
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=15 {
        assert!(
            matrix.contains(&format!("| SSW{row} |")),
            "matrix row SSW{row}"
        );
    }
    let found = fs::read_dir(workspace_root().join("AI/walkthroughs"))
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("452_"));
    assert!(found, "walkthrough 452 exists");
}
