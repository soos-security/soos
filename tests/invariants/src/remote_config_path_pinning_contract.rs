//! The configuration path of the remote companion is pinned in its user unit (GitHub #533,
//! review finding G204-01; owner decision of 2026-12-10, #533 Q1 a, Q2 a, Q3 a, Q4 a, Q5 a; ADR
//! "[2026-12-11] Remote Companion Configuration Path Pinned in the User Unit"; matrix
//! CPP1-CPP8):
//!
//! - CPP1 `install_remote.sh` installs the drop-in
//!   `soos-remote.service.d/soos-config-path.conf` next to the unit: it resets `ExecStart` and
//!   starts the installed binary with the absolute `--config` it resolved; the packaged unit
//!   stays intact;
//! - CPP2 a configuration or binary path the drop-in cannot carry verbatim is refused before
//!   anything is built or installed;
//! - CPP3 `--uninstall` removes the drop-in with the unit;
//! - CPP4-CPP5 (in `setup_user_phase_contract.rs`) setup skips the companion when the user
//!   manager resolves another configuration directory, and refuses to start a unit whose
//!   drop-in does not pin the file it validated;
//! - CPP6-CPP7 (in `crates/remote/tests/phone_command_tests.rs`) `passkeys list` names the
//!   paths it read and the service logs them at start-up;
//! - CPP8 documentation, ADR and walkthrough.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::remote_companion_contract::{read, workspace_root};

const INSTALL_REMOTE: &str = "scripts/install_remote.sh";
const SETUP: &str = "scripts/setup.sh";
const UNIT: &str = "packaging/soos-remote.service";
const DROPIN_REL: &str = "systemd/user/soos-remote.service.d/soos-config-path.conf";
const ADR_TITLE: &str = "[2026-12-11] Remote Companion Configuration Path Pinned in the User Unit";
const WALKTHROUGH: &str = "AI/walkthroughs/332_remote_config_path_pinning.md";

/// The drop-in both installers write for `bin` and `config` (byte for byte).
pub(crate) fn expected_dropin(bin: &str, config: &str) -> String {
    format!(
        "# Managed by scripts/install_remote.sh and scripts/setup.sh (GitHub #533): pins the binary and\n\
         # the configuration this unit runs to the paths the installer resolved and setup validated.\n\
         [Service]\n\
         ExecStart=\n\
         ExecStart={bin} --config {config}\n"
    )
}

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn write_exec(path: &Path, body: &str) {
    write(path, body);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn tool(name: &str) -> PathBuf {
    let path_var = std::env::var_os("PATH").expect("PATH");
    std::env::split_paths(&path_var)
        .map(|d| d.join(name))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
        .unwrap_or_else(|| panic!("{name} on PATH"))
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// A fake checkout with the real `install_remote.sh`, a stub `cargo` (writes the release
/// binary) and a stub `systemctl` (logs only, never reaches a real manager); `home` is the
/// fake HOME.
struct Run {
    dir: PathBuf,
    home: PathBuf,
}

impl Run {
    fn new(tag: &str, home_name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("soos_cpp_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join(home_name);
        fs::create_dir_all(&home).unwrap();
        let repo = dir.join("repo");
        for rel in [INSTALL_REMOTE, UNIT] {
            let dst = repo.join(rel);
            fs::create_dir_all(dst.parent().unwrap()).unwrap();
            fs::copy(workspace_root().join(rel), &dst).unwrap();
        }
        let shebang = format!("#!{}\n", tool("bash").display());
        let log = dir.join("log");
        write(&log, "");
        write_exec(
            &dir.join("stubs/cargo"),
            &format!(
                "{shebang}printf 'cargo %s\\n' \"$*\" >> '{log}'\nout=\"${{CARGO_TARGET_DIR:-$PWD/target}}\"\nmkdir -p \"$out/release\"\nprintf 'remote\\n' > \"$out/release/soos-remote\"\n",
                log = log.display()
            ),
        );
        write_exec(
            &dir.join("stubs/systemctl"),
            &format!("{shebang}printf '%s\\n' \"$*\" >> '{}'\n", log.display()),
        );
        Self { dir, home }
    }

    fn run(&self, args: &[&str], xdg_config_home: Option<&Path>) -> (Output, String) {
        let path = format!(
            "{}:{}",
            self.dir.join("stubs").display(),
            std::env::var("PATH").expect("PATH")
        );
        let mut cmd = Command::new(tool("bash"));
        cmd.arg(self.dir.join("repo").join(INSTALL_REMOTE))
            .args(args)
            .current_dir(&self.dir)
            .env_clear()
            .env("PATH", path)
            .env("HOME", &self.home)
            .env("XDG_RUNTIME_DIR", self.dir.join("run"))
            .env("CARGO_TARGET_DIR", self.dir.join("target"))
            .stdin(Stdio::null());
        if let Some(xdg) = xdg_config_home {
            cmd.env("XDG_CONFIG_HOME", xdg);
        }
        let out = cmd.output().expect("run install_remote.sh");
        let log = fs::read_to_string(self.dir.join("log")).unwrap();
        (out, log)
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

// ---------------------------------------------------------------------------------------
// CPP1 — the drop-in pins the binary and the configuration
// ---------------------------------------------------------------------------------------

/// CPP1: an install writes the drop-in (mode 0644) that resets `ExecStart` and runs the
/// installed binary with the absolute configuration path it resolved, under `~/.config` by
/// default and under `XDG_CONFIG_HOME` when set; the drop-in is in place before the reload.
#[test]
fn test_cpp1_install_writes_the_pinning_dropin() {
    let run = Run::new("default", "home");
    let (out, log) = run.run(&[], None);
    assert!(out.status.success(), "{}", text(&out));
    let config_home = run.home.join(".config");
    let dropin = config_home.join(DROPIN_REL);
    let bin = run.home.join(".local/bin/soos-remote");
    let config = config_home.join("soos/remote.toml");
    assert_eq!(
        fs::read_to_string(&dropin).unwrap(),
        expected_dropin(&bin.display().to_string(), &config.display().to_string())
    );
    assert_eq!(
        fs::metadata(&dropin).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert!(log.contains("--user daemon-reload"), "{log}");

    let run = Run::new("xdg", "home");
    let xdg = run.dir.join("cfg");
    let (out, _) = run.run(&[], Some(&xdg));
    assert!(out.status.success(), "{}", text(&out));
    let dropin = xdg.join(DROPIN_REL);
    assert_eq!(
        fs::read_to_string(&dropin).unwrap(),
        expected_dropin(
            &run.home
                .join(".local/bin/soos-remote")
                .display()
                .to_string(),
            &xdg.join("soos/remote.toml").display().to_string()
        )
    );
    assert!(xdg.join("systemd/user/soos-remote.service").is_file());
}

/// CPP1: a second install rewrites a stale drop-in (an earlier path) with the current one.
#[test]
fn test_cpp1_install_replaces_a_stale_dropin() {
    let run = Run::new("stale", "home");
    let dropin = run.home.join(".config").join(DROPIN_REL);
    write(
        &dropin,
        "[Service]\nExecStart=\nExecStart=/old/soos-remote --config /old/remote.toml\n",
    );
    let (out, _) = run.run(&[], None);
    assert!(out.status.success(), "{}", text(&out));
    let body = fs::read_to_string(&dropin).unwrap();
    assert!(!body.contains("/old/"), "{body}");
    assert!(body.contains("--config "), "{body}");
}

/// CPP1: the packaged unit itself stays intact (no `--config`, no `Environment=`): the pin
/// lives only in the drop-in.
#[test]
fn test_cpp1_packaged_unit_stays_intact() {
    let unit = read(UNIT);
    assert!(
        unit.lines()
            .any(|l| l == "ExecStart=%h/.local/bin/soos-remote"),
        "{unit}"
    );
    assert!(!unit.contains("--config"), "{unit}");
    assert!(!unit.contains("Environment=XDG_CONFIG_HOME"), "{unit}");
}

// ---------------------------------------------------------------------------------------
// CPP2 — paths the drop-in cannot carry are refused
// ---------------------------------------------------------------------------------------

/// CPP2: a HOME or XDG_CONFIG_HOME with a character systemd would interpret in `ExecStart=`
/// (space, `%`, `$`, quote, backslash) is refused with exit 1 before the build: no binary, no
/// unit, no drop-in and no configuration are written.
#[test]
fn test_cpp2_unsafe_paths_are_refused_before_anything_is_installed() {
    for (tag, home_name, xdg) in [
        ("space", "my home", None),
        ("percent", "home", Some("cfg%h")),
        ("dollar", "home", Some("cfg$HOME")),
    ] {
        let run = Run::new(tag, home_name);
        let xdg_path = xdg.map(|x| run.dir.join(x));
        let (out, log) = run.run(&[], xdg_path.as_deref());
        assert_eq!(out.status.code(), Some(1), "{tag}: {}", text(&out));
        assert!(
            text(&out).contains("cannot be pinned"),
            "{tag}: {}",
            text(&out)
        );
        assert!(!log.contains("cargo"), "{tag}: no build: {log}");
        assert!(!run.home.join(".local").exists(), "{tag}");
        assert!(!run.home.join(".config").exists(), "{tag}");
        if let Some(x) = &xdg_path {
            assert!(!x.exists(), "{tag}");
        }
    }
}

// ---------------------------------------------------------------------------------------
// CPP3 — uninstall
// ---------------------------------------------------------------------------------------

/// CPP3: `--uninstall` removes the drop-in and its directory with the unit and the binary.
#[test]
fn test_cpp3_uninstall_removes_the_dropin() {
    let run = Run::new("uninstall", "home");
    let (out, _) = run.run(&[], None);
    assert!(out.status.success(), "{}", text(&out));
    let dropin = run.home.join(".config").join(DROPIN_REL);
    assert!(dropin.is_file());
    let (out, _) = run.run(&["--uninstall"], None);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!dropin.exists());
    assert!(!dropin.parent().unwrap().exists());
    assert!(!run
        .home
        .join(".config/systemd/user/soos-remote.service")
        .exists());
}

// ---------------------------------------------------------------------------------------
// CPP8 — documentation
// ---------------------------------------------------------------------------------------

/// CPP8: setup renders the same drop-in (its comment header and `ExecStart=` reset), the
/// companion guide documents the pin and `passkeys list`, and the ADR and walkthrough exist.
#[test]
fn test_cpp8_docs_adr_and_walkthrough() {
    let setup = read(SETUP);
    let installer = read(INSTALL_REMOTE);
    for script in [&setup, &installer] {
        assert!(
            script.contains("soos-remote.service.d") && script.contains("soos-config-path.conf"),
            "both scripts name the drop-in"
        );
        assert!(
            script.contains("pins the binary and"),
            "both scripts render the same header"
        );
    }
    assert!(
        setup.contains("show-environment"),
        "setup asks the user manager for its environment"
    );
    let guide = read("Docs/REMOTE_COMPANION.md");
    assert!(guide.contains("soos-config-path.conf"), "guide: drop-in");
    assert!(guide.contains("Passkey store not found at"), "guide: CLI");
    let decisions = read("AI/DECISIONS.md");
    assert!(decisions.contains(ADR_TITLE), "ADR {ADR_TITLE}");
    assert!(
        workspace_root().join(WALKTHROUGH).is_file(),
        "{WALKTHROUGH}"
    );
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for id in [
        "CPP1", "CPP2", "CPP3", "CPP4", "CPP5", "CPP6", "CPP7", "CPP8",
    ] {
        assert!(matrix.contains(&format!("| {id} |")), "matrix row {id}");
    }
}
