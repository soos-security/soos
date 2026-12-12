//! Retirement of the legacy push sender user unit `soos-push-sender.service` (GitHub #752,
//! follow-up of #605 review finding RPSHB-01; owner decision of 2026-12-10, #605 Q4 a; ADR
//! "[2026-12-11] Retirement of the Legacy Push Sender User Unit"; matrix LPR1-LPR6):
//!
//! - LPR1 the user unit is gone from `packaging/` and `install_remote.sh` neither builds nor
//!   installs the sender (binary or unit);
//! - LPR2 an install on a clean home installs `soos-remote` only, try-restarts
//!   `soos-remote.service` only and never enables a unit;
//! - LPR3 an install over a legacy install disables and stops the user unit, then removes the
//!   unit, its enablement link and the binary under `~/.local/bin`;
//! - LPR4 `--uninstall` still removes the legacy leftovers;
//! - LPR5 `soos-remote` has no runtime-socket fallback (system socket or explicit
//!   `push_socket_path` only);
//! - LPR6 documentation, ADR and walkthrough.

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

use crate::remote_companion_contract::{
    exists, production_part, read, strip_comments, workspace_root,
};

const INSTALL_REMOTE: &str = "scripts/install_remote.sh";
const LEGACY_UNIT: &str = "packaging/soos-push-sender.service";
// `push_socket_candidates` moved to `soos-push-core` (GitHub #671; path migration only).
const PUSH_RS: &str = "crates/push-core/src/push.rs";
const ADR_TITLE: &str = "[2026-12-11] Retirement of the Legacy Push Sender User Unit";
const WALKTHROUGH: &str = "AI/walkthroughs/339_retire_legacy_push_sender_unit.md";
const LEGACY_UNIT_REL: &str = ".config/systemd/user/soos-push-sender.service";
const LEGACY_LINK_REL: &str = ".config/systemd/user/default.target.wants/soos-push-sender.service";
const LEGACY_BIN_REL: &str = ".local/bin/soos-push-sender";

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn write_exec(path: &Path, body: &str) {
    write(path, body);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Absolute path of a tool on the test's `PATH`.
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

/// A fake checkout with the real `install_remote.sh`, stub `cargo` (logs its arguments, writes
/// both release binaries) and stub `systemctl` (logs its arguments, never touches a real
/// manager), and an empty home.
struct Run {
    dir: PathBuf,
    home: PathBuf,
}

impl Run {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("soos_lpr_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let repo = dir.join("repo");
        for rel in [INSTALL_REMOTE, "packaging/soos-remote.service"] {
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
                "{shebang}printf 'cargo %s\\n' \"$*\" >> {log}\nout=\"${{CARGO_TARGET_DIR:-$PWD/target}}\"\nmkdir -p \"$out/release\"\nprintf 'remote\\n' > \"$out/release/soos-remote\"\nprintf 'sender\\n' > \"$out/release/soos-push-sender\"\n",
                log = log.display()
            ),
        );
        write_exec(
            &dir.join("stubs/systemctl"),
            &format!("{shebang}printf '%s\\n' \"$*\" >> {}\n", log.display()),
        );
        Self { dir, home }
    }

    /// Plants a legacy install: the user unit, its enablement link and the binary.
    fn plant_legacy(&self) {
        write(&self.home.join(LEGACY_UNIT_REL), "[Service]\n");
        write(&self.home.join(LEGACY_LINK_REL), "[Service]\n");
        write_exec(&self.home.join(LEGACY_BIN_REL), "old sender\n");
    }

    fn run(&self, args: &[&str]) -> (Output, Vec<String>) {
        let path = format!(
            "{}:{}",
            self.dir.join("stubs").display(),
            std::env::var("PATH").expect("PATH")
        );
        let out = Command::new(tool("bash"))
            .arg(self.dir.join("repo").join(INSTALL_REMOTE))
            .args(args)
            .current_dir(&self.dir)
            .env_clear()
            .env("PATH", path)
            .env("HOME", &self.home)
            .env("XDG_RUNTIME_DIR", self.dir.join("run"))
            .env("CARGO_TARGET_DIR", self.dir.join("target"))
            .stdin(Stdio::null())
            .output()
            .expect("run install_remote.sh");
        let log = fs::read_to_string(self.dir.join("log")).unwrap();
        (out, log.lines().map(str::to_string).collect())
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn position(lines: &[String], line: &str) -> usize {
    lines
        .iter()
        .position(|l| l == line)
        .unwrap_or_else(|| panic!("`{line}` expected in {lines:?}"))
}

// ---------------------------------------------------------------------------------------
// LPR1 — the unit and its installation are gone
// ---------------------------------------------------------------------------------------

/// LPR1: `packaging/soos-push-sender.service` no longer exists, and `install_remote.sh`
/// neither builds the sender nor installs its binary or unit (comments ignored).
#[test]
fn test_lpr1_legacy_unit_and_its_installation_are_removed() {
    assert!(
        !exists(LEGACY_UNIT),
        "{LEGACY_UNIT} is retired (GitHub #752)"
    );
    let script = read(INSTALL_REMOTE);
    let code: Vec<&str> = script
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect();
    for line in &code {
        assert!(
            !line.contains("-p soos-push-sender"),
            "install_remote.sh no longer builds the sender: {line}"
        );
        assert!(
            !line.contains("packaging/soos-push-sender.service"),
            "install_remote.sh no longer installs the user unit: {line}"
        );
        let trimmed = line.trim_start();
        assert!(
            !(trimmed.starts_with("install ") && trimmed.contains("soos-push-sender")),
            "install_remote.sh no longer installs anything of the sender: {line}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// LPR2 — clean install
// ---------------------------------------------------------------------------------------

/// LPR2: on a clean home the installer builds `soos-remote` only, installs its binary and
/// unit, no sender file, try-restarts `soos-remote.service` only and never enables a unit
/// (no legacy clean-up runs when nothing of it is installed).
#[test]
fn test_lpr2_clean_install_installs_the_companion_only() {
    let run = Run::new("clean");
    let (out, lines) = run.run(&[]);
    assert!(out.status.success(), "{}", text(&out));
    let builds: Vec<&String> = lines.iter().filter(|l| l.starts_with("cargo ")).collect();
    assert_eq!(builds.len(), 1, "{lines:?}");
    assert!(builds[0].contains("-p soos-remote"), "{lines:?}");
    assert!(!builds[0].contains("soos-push-sender"), "{lines:?}");
    assert!(run.home.join(".local/bin/soos-remote").is_file());
    assert!(run
        .home
        .join(".config/systemd/user/soos-remote.service")
        .is_file());
    for rel in [LEGACY_UNIT_REL, LEGACY_BIN_REL] {
        assert!(!run.home.join(rel).exists(), "{rel} must not be installed");
    }
    let reload = position(&lines, "--user daemon-reload");
    let restart = position(&lines, "--user try-restart soos-remote.service");
    assert!(reload < restart, "{lines:?}");
    assert!(
        !lines.iter().any(|l| l.contains("soos-push-sender")),
        "no sender unit is touched on a clean home: {lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.contains("enable")),
        "never enables a unit: {lines:?}"
    );
    let t = text(&out);
    assert!(
        !t.contains("systemctl --user enable --now soos-push-sender"),
        "the user unit is no longer offered: {t}"
    );
    assert!(
        t.contains("soos-push-sender@"),
        "the next steps name the system service: {t}"
    );
}

// ---------------------------------------------------------------------------------------
// LPR3 — install over a legacy install
// ---------------------------------------------------------------------------------------

/// LPR3: over a legacy install the installer disables and stops the user unit before the
/// reload, removes the unit, its enablement link and the binary, and says so.
#[test]
fn test_lpr3_install_retires_an_existing_legacy_install() {
    let run = Run::new("legacy");
    run.plant_legacy();
    let (out, lines) = run.run(&[]);
    assert!(out.status.success(), "{}", text(&out));
    let disable = position(&lines, "--user disable --now soos-push-sender.service");
    let reload = position(&lines, "--user daemon-reload");
    assert!(disable < reload, "{lines:?}");
    for rel in [LEGACY_UNIT_REL, LEGACY_LINK_REL, LEGACY_BIN_REL] {
        assert!(!run.home.join(rel).exists(), "{rel} must be removed");
    }
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("try-restart") && l.contains("soos-push-sender")),
        "{lines:?}"
    );
    assert!(
        text(&out).contains("Retired the legacy push sender user unit"),
        "{}",
        text(&out)
    );
}

/// LPR3: a legacy binary left alone (no unit) is removed as well, and a failing `systemctl`
/// does not fail the install.
#[test]
fn test_lpr3_binary_only_leftover_is_removed() {
    let run = Run::new("binonly");
    write_exec(&run.home.join(LEGACY_BIN_REL), "old sender\n");
    let (out, lines) = run.run(&[]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!run.home.join(LEGACY_BIN_REL).exists());
    position(&lines, "--user disable --now soos-push-sender.service");
}

// ---------------------------------------------------------------------------------------
// LPR4 — uninstall
// ---------------------------------------------------------------------------------------

/// LPR4: `--uninstall` still stops and removes the legacy leftovers with the companion.
#[test]
fn test_lpr4_uninstall_removes_the_legacy_leftovers() {
    let run = Run::new("uninstall");
    run.plant_legacy();
    let (out, lines) = run.run(&["--uninstall"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        lines.iter().any(|l| l.contains("soos-push-sender.service")),
        "{lines:?}"
    );
    for rel in [LEGACY_UNIT_REL, LEGACY_LINK_REL, LEGACY_BIN_REL] {
        assert!(!run.home.join(rel).exists(), "{rel} must be removed");
    }
}

// ---------------------------------------------------------------------------------------
// LPR5 — no runtime-socket fallback in soos-remote
// ---------------------------------------------------------------------------------------

/// LPR5: `push_socket_candidates` returns one candidate in every branch (the system socket
/// for the derived default, the explicit path otherwise): no `vec!` of two candidates and no
/// `legacy` candidate remain in its body.
#[test]
fn test_lpr5_remote_has_no_runtime_socket_fallback() {
    let code = strip_comments(production_part(&read(PUSH_RS)));
    let start = code
        .find("pub fn push_socket_candidates(")
        .expect("push_socket_candidates exists");
    let body_start = start + code[start..].find('{').expect("body");
    let mut depth = 0usize;
    let mut end = body_start;
    for (i, c) in code[body_start..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = body_start + i;
                    break;
                }
            }
            _ => {}
        }
    }
    let body = &code[body_start..=end];
    assert!(
        !body.contains("legacy"),
        "no legacy candidate remains: {body}"
    );
    assert_eq!(
        body.matches("PushSocketCandidate {").count(),
        2,
        "one candidate per branch (system socket, explicit path): {body}"
    );
    assert!(
        body.contains("system_push_socket_path(owner_uid)"),
        "{body}"
    );
}

// ---------------------------------------------------------------------------------------
// LPR6 — documentation, ADR, walkthrough
// ---------------------------------------------------------------------------------------

/// LPR6: §2d of the companion guide no longer offers the user unit and records its
/// retirement; the ADR and the walkthrough exist.
#[test]
fn test_lpr6_docs_adr_and_walkthrough() {
    let doc = read("Docs/REMOTE_COMPANION.md");
    assert!(
        !doc.contains("systemctl --user enable --now soos-push-sender"),
        "the guide no longer offers the user unit"
    );
    assert!(
        !doc.contains("root-free alternative"),
        "the user unit is no longer an alternative"
    );
    assert!(
        doc.contains("GitHub #752"),
        "the guide records the retirement"
    );
    let decisions = read("AI/DECISIONS.md");
    assert!(decisions.contains(ADR_TITLE), "the ADR exists");
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH} exists");
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for id in ["LPR1", "LPR2", "LPR3", "LPR4", "LPR5", "LPR6"] {
        assert!(
            matrix.contains(&format!("| {id} |")),
            "matrix row {id} exists"
        );
    }
}
