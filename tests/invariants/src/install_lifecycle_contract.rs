//! Uninstall, purge and update lifecycle (security review 2026-11-10 batch 7, GitHub #484;
//! findings #534 `G205-01`, #535 `G205-02`, #536 `G205-03`, #556 `INST-01`, #557 `INST-02`,
//! #576 `PSTK-03`, #599 `RCFG-04`, #606 `RPSHC-01`, #643 `XFSR-02`; spec
//! `AI/architect_spec_install_lifecycle.md`; rows ILC1-ILC12):
//!
//! - `scripts/uninstall.sh` never publishes a PAM file it could not write durably, never edits a
//!   jump-free file that a jumping parent includes, never restores a stale `*.soos-backup`,
//!   never falls back to a feature-less authselect profile, and reports a remaining remote
//!   companion instead of "cleanly uninstalled";
//! - the RPM scriptlets record the authselect selection durably and never drop its features
//!   silently;
//! - a Debian purge destroys the keys, the templates and the evidence;
//! - every update path restarts running push sender instances, and `install_remote.sh`
//!   restarts the running user units.
//!
//! The behavioural cases run the real scripts in a staging tree (`--destdir`) or run extracted
//! scriptlet fragments against stub commands; nothing touches the host's `/etc`, `/var` or
//! `/run`.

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

const UNINSTALL: &str = "scripts/uninstall.sh";
const INSTALL: &str = "scripts/install.sh";
const INSTALL_REMOTE: &str = "scripts/install_remote.sh";
const RPM_SPEC: &str = "packaging/rpm/soos.spec";
const DEB_POSTRM: &str = "packaging/debian/postrm";
const DEB_POSTINST: &str = "packaging/debian/postinst";
const ARCH_INSTALL: &str = "packaging/arch/soos.install";
const GDM_RS: &str = "crates/admin-cli/src/gdm.rs";
const ADR_TITLE: &str = "[2026-11-20] Uninstall, Purge and Update Lifecycle";
const WALKTHROUGH: &str = "AI/walkthroughs/263_install_lifecycle.md";

/// Exit status of `uninstall.sh` when everything of the system install is gone but a per-user
/// remote companion is still installed (spec §2.7).
const EXIT_COMPANION_REMAINS: i32 = 2;

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soos_ilc_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn write_exec(path: &Path, body: &str) {
    write(path, body);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Absolute path of a tool on the test's `PATH`.
fn tool(name: &str) -> PathBuf {
    let path_var = std::env::var_os("PATH").expect("PATH");
    std::env::split_paths(&path_var)
        .map(|d| d.join(name))
        .find(|p| is_executable(p))
        .unwrap_or_else(|| panic!("{name} on PATH"))
}

fn path_with(stubs: &Path) -> String {
    format!(
        "{}:{}",
        stubs.display(),
        std::env::var("PATH").expect("PATH")
    )
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

/// Runs `scripts/uninstall.sh --destdir <stage> --skip-systemd <extra>`, with `stubs` (when
/// given) in front of `PATH`, and without `SUDO_USER` (deterministic companion scan).
fn run_uninstall(stage: &Path, extra: &[&str], stubs: Option<&Path>) -> Output {
    let mut cmd = Command::new("bash");
    cmd.arg(workspace_root().join(UNINSTALL))
        .arg("--destdir")
        .arg(stage)
        .arg("--skip-systemd")
        .args(extra)
        .env_remove("SUDO_USER")
        .stdin(Stdio::null());
    if let Some(stubs) = stubs {
        cmd.env("PATH", path_with(stubs));
    }
    cmd.output().expect("run uninstall.sh")
}

/// Every entry of `<stage>/etc/pam.d` whose name starts with `.soos-` (temporary files).
fn leftovers(stage: &Path) -> Vec<String> {
    fs::read_dir(stage.join("etc/pam.d"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with(".soos-"))
                .collect()
        })
        .unwrap_or_default()
}

/// A shell script without its comment lines.
fn shell_code(src: &str) -> String {
    src.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text between the first line starting with `start` and the next line starting with
/// `end` (exclusive), panicking when an anchor is missing.
fn between<'a>(src: &'a str, start: &str, end: &str, what: &str) -> &'a str {
    let from = src
        .find(&format!("\n{start}"))
        .map(|i| i + 1)
        .unwrap_or_else(|| panic!("{what}: anchor `{start}` missing"));
    let to = src[from..]
        .find(&format!("\n{end}"))
        .map(|i| from + i + 1)
        .unwrap_or_else(|| panic!("{what}: anchor `{end}` missing after `{start}`"));
    &src[from..to]
}

/// The value of `pub const <name>: &str = "...";` in a Rust source.
fn rust_str_const(src: &str, name: &str) -> String {
    let needle = format!("pub const {name}: &str = \"");
    let start = src
        .find(&needle)
        .unwrap_or_else(|| panic!("{name} defined"))
        + needle.len();
    let end = src[start..].find("\";").expect("const end") + start;
    src[start..end].to_string()
}

/// A jump-free PAM service holding one residual `pam_soos.so` line.
const RESIDUAL_SUDO: &str = "#%PAM-1.0\nauth  sufficient  pam_soos.so timeout_ms=1000\nauth  required  pam_unix.so\naccount  required  pam_unix.so\n";
const RESIDUAL_SUDO_STRIPPED: &str =
    "#%PAM-1.0\nauth  required  pam_unix.so\naccount  required  pam_unix.so\n";

/// A staging tree with `etc/pam.d/<name>` = `content` and the installed module.
fn stage_with(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let stage = scratch(tag);
    for (rel, content) in files {
        write(&stage.join(rel), content);
    }
    write(&stage.join("usr/lib/security/pam_soos.so"), "module");
    stage
}

// ---------------------------------------------------------------------------------------
// ILC1 — #643: a grep error never publishes an empty or truncated PAM file
// ---------------------------------------------------------------------------------------

/// ILC1: with a `grep` that fails (status 2, no output) when it strips the `pam_soos.so`
/// lines, the jump-free file stays byte-identical, no temporary file is left, the module is
/// kept and the uninstaller exits 1; with the real `grep` the same file is stripped.
#[test]
fn test_ilc1_grep_write_error_never_publishes_an_empty_pam_file() {
    let stage = stage_with("ilc1", &[("etc/pam.d/sudo", RESIDUAL_SUDO)]);
    let stubs = stage.join("stubs");
    write_exec(
        &stubs.join("grep"),
        &format!(
            "#!{}\nif [[ \"${{1:-}}\" == \"-Ev\" ]]; then exit 2; fi\nexec {} \"$@\"\n",
            tool("bash").display(),
            tool("grep").display()
        ),
    );
    let out = run_uninstall(&stage, &["--keep-data"], Some(&stubs));
    assert_eq!(code(&out), 1, "incomplete rollback: {}", text(&out));
    assert_eq!(
        fs::read_to_string(stage.join("etc/pam.d/sudo")).unwrap(),
        RESIDUAL_SUDO,
        "the PAM file is untouched: {}",
        text(&out)
    );
    assert!(leftovers(&stage).is_empty(), "{:?}", leftovers(&stage));
    assert!(
        stage.join("usr/lib/security/pam_soos.so").exists(),
        "the module is kept while a file still loads it"
    );

    let control = stage_with("ilc1_ok", &[("etc/pam.d/sudo", RESIDUAL_SUDO)]);
    let out = run_uninstall(&control, &["--keep-data"], None);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(control.join("etc/pam.d/sudo")).unwrap(),
        RESIDUAL_SUDO_STRIPPED
    );
    assert!(leftovers(&control).is_empty());
    let _ = fs::remove_dir_all(&stage);
    let _ = fs::remove_dir_all(&control);
}

/// ILC1 (static half): the strip copy lives in the PAM directory and the grep status is
/// captured, never discarded with `|| true`.
#[test]
fn test_ilc1_strip_copy_status_is_checked_statically() {
    let code = shell_code(&read(UNINSTALL));
    assert!(
        !code.contains("> \"${stripped}\" || true"),
        "the strip status is never discarded"
    );
    assert!(
        !code.contains("stripped=\"$(mktemp)\""),
        "the strip copy is not created in the default temporary directory"
    );
    assert!(
        code.contains("mktemp \"${TARGET_PAM_D}/.soos-strip.XXXXXX\""),
        "the strip copy is created in the PAM directory"
    );
}

// ---------------------------------------------------------------------------------------
// ILC2 — #536: a failed fsync never publishes the file
// ---------------------------------------------------------------------------------------

/// ILC2: with a `sync` that always fails, the file is not replaced, no `.soos-rollback.*`
/// temporary file remains, the module is kept and the uninstaller exits 1.
#[test]
fn test_ilc2_failed_fsync_leaves_the_pam_file_untouched() {
    let stage = stage_with("ilc2", &[("etc/pam.d/sudo", RESIDUAL_SUDO)]);
    let stubs = stage.join("stubs");
    write_exec(
        &stubs.join("sync"),
        &format!("#!{}\nexit 1\n", tool("bash").display()),
    );
    let out = run_uninstall(&stage, &["--keep-data"], Some(&stubs));
    assert_eq!(code(&out), 1, "incomplete rollback: {}", text(&out));
    assert_eq!(
        fs::read_to_string(stage.join("etc/pam.d/sudo")).unwrap(),
        RESIDUAL_SUDO
    );
    assert!(leftovers(&stage).is_empty(), "{:?}", leftovers(&stage));
    assert!(stage.join("usr/lib/security/pam_soos.so").exists());
    let _ = fs::remove_dir_all(&stage);
}

/// ILC2 (static half): `atomic_replace` checks the fsync of the file and of its directory.
#[test]
fn test_ilc2_atomic_replace_checks_both_fsyncs_statically() {
    let code = shell_code(&read(UNINSTALL));
    assert!(
        !code.contains("sync \"${tmp}\" 2>/dev/null || true"),
        "the fsync status is never discarded"
    );
    let body = between(&code, "atomic_replace() {", "}", "atomic_replace");
    assert!(body.contains("sync \"${tmp}\""), "{body}");
    assert!(body.contains("sync \"$(dirname \"${target}\")\""), "{body}");
    assert!(
        !code.contains("\n        atomic_replace \"${orig}\" \"${backup}\" \"${backup}\"\n"),
        "no caller relies on set -e for a failed atomic_replace"
    );
}

// ---------------------------------------------------------------------------------------
// ILC3 — #535: a parent jump over an include blocks the jump-free edit
// ---------------------------------------------------------------------------------------

const LEAF: &str = "#%PAM-1.0\nauth  sufficient  pam_soos.so\nauth  sufficient  pam_unix.so\nauth  requisite  pam_deny.so\n";
const LEAF_STRIPPED: &str =
    "#%PAM-1.0\nauth  sufficient  pam_unix.so\nauth  requisite  pam_deny.so\n";

/// ILC3: a jump-free file that a parent with a numeric jump includes, directly
/// (`auth include`) or transitively (`@include` of a jump-free `include`r, also from
/// `/usr/lib/pam.d`), is not edited: the module is kept and the uninstaller exits 1.
#[test]
fn test_ilc3_jumping_include_parent_blocks_the_edit() {
    let direct = stage_with(
        "ilc3_direct",
        &[
            ("etc/pam.d/local-auth", LEAF),
            (
                "etc/pam.d/kiosk",
                "#%PAM-1.0\nauth  [success=3 default=ignore]  pam_succeed_if.so user ingroup kiosk\nauth  include  local-auth\nauth  required  pam_permit.so\n",
            ),
        ],
    );
    let out = run_uninstall(&direct, &["--keep-data"], None);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(direct.join("etc/pam.d/local-auth")).unwrap(),
        LEAF,
        "the included file is untouched: {}",
        text(&out)
    );
    assert!(direct.join("usr/lib/security/pam_soos.so").exists());
    assert!(text(&out).contains("local-auth"), "{}", text(&out));

    let transitive = stage_with(
        "ilc3_transitive",
        &[
            ("etc/pam.d/leaf", LEAF),
            ("etc/pam.d/middle", "#%PAM-1.0\nauth  include  leaf\n"),
            (
                "usr/lib/pam.d/outer",
                "#%PAM-1.0\nauth  [success=2 default=ignore]  pam_succeed_if.so user ingroup kiosk\n@include middle\nauth  required  pam_permit.so\n",
            ),
        ],
    );
    let out = run_uninstall(&transitive, &["--keep-data"], None);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(transitive.join("etc/pam.d/leaf")).unwrap(),
        LEAF
    );
    assert!(transitive.join("usr/lib/security/pam_soos.so").exists());
    let _ = fs::remove_dir_all(&direct);
    let _ = fs::remove_dir_all(&transitive);
}

/// ILC3 (controls): a `substack` parent with a jump, and an `include` parent without a jump,
/// do not block the edit: the file is stripped and the uninstaller exits 0.
#[test]
fn test_ilc3_substack_and_jump_free_parents_do_not_block() {
    let stage = stage_with(
        "ilc3_controls",
        &[
            ("etc/pam.d/leaf", LEAF),
            (
                "etc/pam.d/sub",
                "#%PAM-1.0\nauth  [success=1 default=ignore]  pam_succeed_if.so user ingroup kiosk\nauth  substack  leaf\nauth  required  pam_permit.so\n",
            ),
            (
                "etc/pam.d/plain",
                "#%PAM-1.0\nauth  include  leaf\naccount  required  pam_unix.so\n",
            ),
        ],
    );
    let out = run_uninstall(&stage, &["--keep-data"], None);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(stage.join("etc/pam.d/leaf")).unwrap(),
        LEAF_STRIPPED
    );
    assert!(!stage.join("usr/lib/security/pam_soos.so").exists());
    let _ = fs::remove_dir_all(&stage);
}

/// ILC3 (docs and comment): the "provably safe" claim is gone from the script and both
/// documents.
#[test]
fn test_ilc3_provably_safe_wording_is_corrected() {
    for rel in [
        UNINSTALL,
        "Docs/PACKAGING_AND_PROVISIONING.md",
        "Docs/DISTRIBUTION_DEPLOYMENT.md",
    ] {
        assert!(
            !read(rel).contains("provably safe"),
            "{rel} must not claim the residual edit is provably safe"
        );
    }
}

// ---------------------------------------------------------------------------------------
// ILC4 — #576: a stale backup is never restored
// ---------------------------------------------------------------------------------------

fn gdm_files() -> (String, String) {
    let gdm = read(GDM_RS);
    let begin = rust_str_const(&gdm, "GDM_BLOCK_BEGIN");
    let end = rust_str_const(&gdm, "GDM_BLOCK_END");
    let pristine =
        "#%PAM-1.0\nauth  requisite  pam_nologin.so\nauth  include  password-auth\n".to_string();
    let enabled = format!(
        "#%PAM-1.0\nauth  requisite  pam_nologin.so\n{begin}\nauth  requisite  pam_nologin.so\nauth  [success=done default=ignore]  pam_soos.so timeout_ms=2500\n{end}\nauth  include  password-auth\n"
    );
    (pristine, enabled)
}

/// ILC4: a backup equal to the current file without its soos rules is restored and removed;
/// a stale one (an administrator line added after `gdm enable`) keeps both files and exits 1;
/// a backup whose original is gone is not resurrected.
#[test]
fn test_ilc4_stale_backup_is_refused_and_matching_backup_restored() {
    let (pristine, enabled) = gdm_files();

    let ok = stage_with(
        "ilc4_ok",
        &[
            ("etc/pam.d/gdm-password", &enabled),
            ("etc/pam.d/gdm-password.soos-backup", &pristine),
        ],
    );
    let out = run_uninstall(&ok, &["--keep-data"], None);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(ok.join("etc/pam.d/gdm-password")).unwrap(),
        pristine
    );
    assert!(!ok.join("etc/pam.d/gdm-password.soos-backup").exists());

    let edited = format!("{enabled}auth  required  pam_access.so\n");
    let stale = stage_with(
        "ilc4_stale",
        &[
            ("etc/pam.d/gdm-password", &edited),
            ("etc/pam.d/gdm-password.soos-backup", &pristine),
        ],
    );
    let out = run_uninstall(&stale, &["--keep-data"], None);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(stale.join("etc/pam.d/gdm-password")).unwrap(),
        edited,
        "the administrator's later line is kept: {}",
        text(&out)
    );
    assert_eq!(
        fs::read_to_string(stale.join("etc/pam.d/gdm-password.soos-backup")).unwrap(),
        pristine,
        "the stale backup is kept for the operator"
    );
    assert!(stale.join("usr/lib/security/pam_soos.so").exists());
    assert!(leftovers(&stale).is_empty(), "{:?}", leftovers(&stale));

    let orphan = stage_with("ilc4_orphan", &[("etc/pam.d/gone.soos-backup", &pristine)]);
    let out = run_uninstall(&orphan, &["--keep-data"], None);
    assert!(
        !orphan.join("etc/pam.d/gone").exists(),
        "a backup without its original is not resurrected: {}",
        text(&out)
    );
    assert!(orphan.join("etc/pam.d/gone.soos-backup").exists());
    for dir in [ok, stale, orphan] {
        let _ = fs::remove_dir_all(&dir);
    }
}

/// ILC4 (rule order): a backup is restored when the current file without its soos rules only
/// lacks rules or comments of the backup (a changed comment, a rule the backup adds back);
/// a reordered rule or a changed argument makes it stale.
#[test]
fn test_ilc4_backup_rule_subsequence() {
    let backup = "#%PAM-1.0\n# original comment\nauth  requisite  pam_nologin.so\nauth  required  pam_faillock.so preauth\nauth  include  password-auth\n";
    let soos = "auth  sufficient  pam_soos.so timeout_ms=2500\n";
    for (tag, current, restored) in [
        (
            "ilc4_comment",
            format!("#%PAM-1.0\n# edited comment\nauth requisite pam_nologin.so\n{soos}auth  required  pam_faillock.so preauth\nauth  include  password-auth\n"),
            true,
        ),
        (
            "ilc4_order",
            format!("#%PAM-1.0\nauth  required  pam_faillock.so preauth\nauth  requisite  pam_nologin.so\n{soos}auth  include  password-auth\n"),
            false,
        ),
        (
            "ilc4_args",
            format!("#%PAM-1.0\nauth  requisite  pam_nologin.so\nauth  required  pam_faillock.so preauth deny=3\n{soos}auth  include  password-auth\n"),
            false,
        ),
    ] {
        let stage = stage_with(
            tag,
            &[
                ("etc/pam.d/login", &current),
                ("etc/pam.d/login.soos-backup", backup),
            ],
        );
        let out = run_uninstall(&stage, &["--keep-data"], None);
        let now = fs::read_to_string(stage.join("etc/pam.d/login")).unwrap();
        if restored {
            assert_eq!(code(&out), 0, "{tag}: {}", text(&out));
            assert_eq!(now, backup, "{tag}");
        } else {
            assert_eq!(code(&out), 1, "{tag}: {}", text(&out));
            assert_eq!(now, current, "{tag}: the newer rules are kept");
            assert!(stage.join("etc/pam.d/login.soos-backup").exists(), "{tag}");
        }
        let _ = fs::remove_dir_all(&stage);
    }
}

/// ILC4 (single source): the managed block markers in `uninstall.sh` are the exact
/// `GDM_BLOCK_BEGIN` / `GDM_BLOCK_END` constants of `soos-admin`.
#[test]
fn test_ilc4_managed_block_markers_match_soos_admin() {
    let gdm = read(GDM_RS);
    let script = read(UNINSTALL);
    for name in ["GDM_BLOCK_BEGIN", "GDM_BLOCK_END"] {
        let value = rust_str_const(&gdm, name);
        assert!(
            script.contains(&format!("readonly {name}='{value}'")),
            "uninstall.sh must define {name}='{value}'"
        );
    }
}

/// The stock pambase `auth` stack, derived from the shipped soos result
/// `packaging/pam/arch/system-auth` by undoing the four documented edits of
/// `Docs/DISTRIBUTION_DEPLOYMENT.md` section 5.2 (both `pam_soos.so` lines out, the
/// `pam_systemd_home.so` jump back to `success=2`, the `pam_unix.so` jump back to `success=1`).
fn arch_stock_and_soos() -> (String, String) {
    let soos = read("packaging/pam/arch/system-auth");
    let mut stock = String::new();
    let (mut home, mut unix) = (0, 0);
    for line in soos.lines() {
        if line.contains("pam_soos.so") {
            continue;
        }
        let mut line = line.to_string();
        if line.starts_with("-auth") && line.contains("pam_systemd_home.so") {
            line = line.replace("success=3", "success=2");
            home += 1;
        } else if line.starts_with("auth") && line.contains("pam_unix.so") {
            line = line.replace("success=2", "success=1");
            unix += 1;
        }
        stock.push_str(&line);
        stock.push('\n');
    }
    assert_eq!((home, unix), (1, 1), "the documented jump lines exist");
    assert!(stock.contains("[success=2 default=ignore]  pam_systemd_home.so"));
    assert!(stock.contains("[success=1 default=bad]     pam_unix.so"));
    (stock, soos)
}

/// ILC4 (review round 1, documented Arch edit): the hand-made backup that
/// `Docs/DISTRIBUTION_DEPLOYMENT.md` section 5.2 asks for (the stock pambase stack) is restored
/// over `packaging/pam/arch/system-auth`, whose only other change is the two widened jumps:
/// exit 0, the stock bytes back, the backup and the module removed, no temporary file left.
#[test]
fn test_ilc4_documented_arch_edit_backup_is_restored() {
    let (stock, soos) = arch_stock_and_soos();
    let stage = stage_with(
        "ilc4_arch",
        &[
            ("etc/pam.d/system-auth", &soos),
            ("etc/pam.d/system-auth.soos-backup", &stock),
        ],
    );
    let out = run_uninstall(&stage, &["--keep-data"], None);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert_eq!(
        fs::read_to_string(stage.join("etc/pam.d/system-auth")).unwrap(),
        stock,
        "{}",
        text(&out)
    );
    assert!(!stage.join("etc/pam.d/system-auth.soos-backup").exists());
    assert!(!stage.join("usr/lib/security/pam_soos.so").exists());
    assert!(leftovers(&stage).is_empty(), "{:?}", leftovers(&stage));
    let _ = fs::remove_dir_all(&stage);
}

/// ILC4 (review round 1, #576 kept): a jump changed to reach another rule, a rule added next
/// to the documented edit, or an included stack still make the backup stale: exit 1, both
/// files kept, the module kept, and the recovery hint names the jump values to restore.
#[test]
fn test_ilc4_jump_tolerance_never_discards_a_later_change() {
    let (stock, soos) = arch_stock_and_soos();
    let retargeted = soos.replace(
        "[success=2 default=bad]     pam_unix.so",
        "[success=3 default=bad]     pam_unix.so",
    );
    assert_ne!(retargeted, soos);
    let added = soos.replace(
        "auth       required                    pam_env.so\n",
        "auth       required                    pam_env.so\nauth       required                    pam_access.so\n",
    );
    assert_ne!(added, soos);
    let stock_include = format!("{stock}auth       include                     common-extra\n");
    let soos_include = format!("{soos}auth       include                     common-extra\n");
    for (tag, current, backup) in [
        ("ilc4_retarget", retargeted.as_str(), stock.as_str()),
        ("ilc4_added", added.as_str(), stock.as_str()),
        (
            "ilc4_include",
            soos_include.as_str(),
            stock_include.as_str(),
        ),
    ] {
        let stage = stage_with(
            tag,
            &[
                ("etc/pam.d/system-auth", current),
                ("etc/pam.d/system-auth.soos-backup", backup),
            ],
        );
        let out = run_uninstall(&stage, &["--keep-data"], None);
        assert_eq!(code(&out), 1, "{tag}: {}", text(&out));
        assert_eq!(
            fs::read_to_string(stage.join("etc/pam.d/system-auth")).unwrap(),
            current,
            "{tag}: the later change is kept"
        );
        assert_eq!(
            fs::read_to_string(stage.join("etc/pam.d/system-auth.soos-backup")).unwrap(),
            backup,
            "{tag}"
        );
        assert!(stage.join("usr/lib/security/pam_soos.so").exists(), "{tag}");
        assert!(
            text(&out).contains("restore the original jump values"),
            "{tag}: the recovery hint names the jumps: {}",
            text(&out)
        );
        assert!(
            leftovers(&stage).is_empty(),
            "{tag}: {:?}",
            leftovers(&stage)
        );
        let _ = fs::remove_dir_all(&stage);
    }
}

// ---------------------------------------------------------------------------------------
// ILC5 — #557: a remaining companion is reported
// ---------------------------------------------------------------------------------------

const PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\nalice:x:1000:1000:Alice:/home/alice:/bin/bash\nnobody:x:65534:65534:nobody:/:/usr/sbin/nologin\n";

/// ILC5: a user with the companion unit (or only its binary, even as a dangling link) makes
/// the uninstaller print the removal commands and exit 2 without "cleanly uninstalled"; the
/// user's files are never touched. Without a companion the clean banner and exit 0 stay.
#[test]
fn test_ilc5_remaining_companion_is_reported_not_cleanly_uninstalled() {
    let unit = scratch("ilc5_unit");
    write(&unit.join("etc/passwd"), PASSWD);
    let marker = unit.join("home/alice/.config/systemd/user/soos-remote.service");
    write(&marker, "[Unit]\n");
    let out = run_uninstall(&unit, &["--purge-data"], None);
    let t = text(&out);
    assert_eq!(code(&out), EXIT_COMPANION_REMAINS, "{t}");
    for needle in [
        "alice",
        "install_remote.sh --uninstall",
        "tailscale serve reset",
        "tailscale funnel --https=443 off",
        "remote-passkeys.json",
    ] {
        assert!(t.contains(needle), "missing `{needle}`: {t}");
    }
    assert!(!t.contains("cleanly uninstalled"), "{t}");
    assert!(marker.exists(), "the uninstaller never removes user files");

    let link = scratch("ilc5_link");
    write(&link.join("etc/passwd"), PASSWD);
    fs::create_dir_all(link.join("home/alice/.local/bin")).unwrap();
    std::os::unix::fs::symlink(
        "/nonexistent/soos-remote",
        link.join("home/alice/.local/bin/soos-remote"),
    )
    .unwrap();
    let out = run_uninstall(&link, &["--keep-data"], None);
    assert_eq!(code(&out), EXIT_COMPANION_REMAINS, "{}", text(&out));
    assert!(!text(&out).contains("cleanly uninstalled"));

    let none = scratch("ilc5_none");
    write(&none.join("etc/passwd"), PASSWD);
    fs::create_dir_all(none.join("home/alice/.config")).unwrap();
    let out = run_uninstall(&none, &["--keep-data"], None);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("cleanly uninstalled"));
    for dir in [unit, link, none] {
        let _ = fs::remove_dir_all(&dir);
    }
}

/// ILC5 (static half): the uninstaller never runs a user manager or Tailscale. Its only
/// `runuser` call is the owner-requested `--remove-companion` path of #557 (owner decision
/// 2026-12-10, Q1 b / Q2 a, contract UCR3): `scripts/install_remote.sh --uninstall` run as
/// the user, never `systemctl --user` as root.
#[test]
fn test_ilc5_uninstaller_never_drives_the_user_manager() {
    let code = shell_code(&read(UNINSTALL));
    for line in code.lines().map(str::trim) {
        if line.contains("runuser")
            && (line.starts_with("if ! command -v runuser ")
                || (line.contains("runuser -u \"${user}\" -- env -i ")
                    && line.contains("\"${COMPANION_UNINSTALLER}\" --uninstall")))
        {
            continue;
        }
        if line.contains("systemctl --user")
            || line.contains("runuser")
            || line.contains("tailscale ")
            || line.contains("machinectl")
        {
            assert!(
                line.starts_with("warn ")
                    || line.starts_with("info ")
                    || line.starts_with("error ")
                    || line.starts_with("echo ")
                    || line.starts_with('"'),
                "only printed, never run: {line}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// ILC6 — #534: uninstall.sh never falls back to a feature-less profile
// ---------------------------------------------------------------------------------------

/// Runs the authselect block of `uninstall.sh` (live branch, `DESTDIR` empty) against a stub
/// `authselect` whose current selection is `custom/soos with-faillock`, with `record` as the
/// recorded line (`None`: no record). Returns (`AUTHSELECT_RESTORED`, stub log, output).
fn run_uninstall_authselect(tag: &str, record: Option<&str>) -> (String, String, String) {
    let dir = scratch(tag);
    let etc = dir.join("etc");
    fs::create_dir_all(etc.join("soos")).unwrap();
    if let Some(line) = record {
        write(&etc.join("soos/authselect.previous"), &format!("{line}\n"));
    }
    let log = dir.join("log");
    write(&log, "");
    let stubs = dir.join("stubs");
    write_exec(
        &stubs.join("authselect"),
        &format!(
            "#!{}\ncase \"$1\" in\n  current) echo 'custom/soos with-faillock' ;;\n  list) printf -- '- local  Local users only\\n- minimal  Minimal\\n- sssd  SSSD\\n' ;;\n  select) printf '%s\\n' \"$*\" >> {} ;;\nesac\nexit 0\n",
            tool("bash").display(),
            log.display()
        ),
    );
    let script = read(UNINSTALL);
    let block = between(
        &script,
        "FEDORA_AUTH_DIR=",
        "if [[ \"${AUTHSELECT_RESTORED}\" = true ]]; then",
        "uninstall.sh authselect block",
    );
    let harness = format!(
        "set -euo pipefail\ninfo() {{ echo \"INFO $*\"; }}\nsuccess() {{ echo \"OK $*\"; }}\nwarn() {{ echo \"WARN $*\"; }}\nerror() {{ echo \"ERROR $*\" >&2; }}\nDESTDIR=''\nSYSCONFDIR='{}'\n{block}\necho \"RESTORED=${{AUTHSELECT_RESTORED}}\"\n",
        etc.display()
    );
    let out = Command::new(tool("bash"))
        .arg("-c")
        .arg(&harness)
        .env("PATH", path_with(&stubs))
        .stdin(Stdio::null())
        .output()
        .expect("run the authselect block");
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    let restored = t
        .lines()
        .find_map(|l| l.strip_prefix("RESTORED="))
        .expect("RESTORED line")
        .to_string();
    let logged = fs::read_to_string(&log).unwrap();
    let _ = fs::remove_dir_all(&dir);
    (restored, logged, t)
}

/// ILC6: without a usable record, `custom/soos` is kept (no `authselect select`, restored
/// false, the manual command printed); with a record, exactly the recorded line is selected.
#[test]
fn test_ilc6_missing_record_keeps_custom_soos() {
    for (tag, record) in [
        ("ilc6_none", None),
        ("ilc6_empty", Some("")),
        ("ilc6_self", Some("custom/soos with-faillock")),
    ] {
        let (restored, logged, t) = run_uninstall_authselect(tag, record);
        assert_eq!(restored, "false", "{tag}: {t}");
        assert!(logged.is_empty(), "{tag}: nothing is selected: {logged}");
        assert!(
            t.contains("authselect select"),
            "{tag}: manual command: {t}"
        );
    }
    let (restored, logged, t) =
        run_uninstall_authselect("ilc6_record", Some("local with-faillock with-pamaccess"));
    assert_eq!(restored, "true", "{t}");
    assert_eq!(
        logged,
        "select local with-faillock with-pamaccess --force\n"
    );
}

// ---------------------------------------------------------------------------------------
// ILC7 — #534: RPM record and restore
// ---------------------------------------------------------------------------------------

fn rpm_fragment(start: &str, end: &str, etc: &Path) -> String {
    let spec = read(RPM_SPEC);
    between(&spec, start, end, "soos.spec").replace("%{_sysconfdir}", &etc.display().to_string())
}

/// Stub `authselect`: `current` prints `$CURRENT` (fails when empty); `select` logs its
/// arguments and fails (with a message on stderr) when they name `with-pamaccess`.
fn authselect_stub(stubs: &Path, log: &Path) {
    write_exec(
        &stubs.join("authselect"),
        &format!(
            "#!{}\ncase \"$1\" in\n  current) [ -n \"${{CURRENT:-}}\" ] || exit 2; echo \"$CURRENT\" ;;\n  select) printf '%s\\n' \"$*\" >> {log}\n    case \"$*\" in *with-pamaccess*) echo 'stub: unknown feature with-pamaccess' >&2; exit 1 ;; esac ;;\nesac\nexit 0\n",
            tool("bash").display(),
            log = log.display()
        ),
    );
}

/// ILC7 (`%post`): the record is written through a temporary file and rename (nothing
/// left over); an unwritable record prints a warning with the manual re-select command.
#[test]
fn test_ilc7_rpm_post_records_durably_and_warns() {
    let dir = scratch("ilc7_post");
    let etc = dir.join("etc");
    fs::create_dir_all(&etc).unwrap();
    let stubs = dir.join("stubs");
    let log = dir.join("log");
    authselect_stub(&stubs, &log);
    let frag = rpm_fragment("# Record the selected authselect profile", "%preun", &etc);
    let run = |current: &str| {
        Command::new("sh")
            .arg("-c")
            .arg(&frag)
            .env("PATH", path_with(&stubs))
            .env("CURRENT", current)
            .stdin(Stdio::null())
            .output()
            .expect("run %post fragment")
    };
    let out = run("local with-faillock with-pamaccess");
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        fs::read_to_string(etc.join("soos/authselect.previous")).unwrap(),
        "local with-faillock with-pamaccess\n"
    );
    let names: Vec<String> = fs::read_dir(etc.join("soos"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["authselect.previous"], "no temporary file left");

    // /etc/soos is a regular file: the record cannot be written.
    fs::remove_dir_all(etc.join("soos")).unwrap();
    write(&etc.join("soos"), "not a directory");
    let out = run("sssd with-smartcard-required");
    let t = text(&out);
    assert!(
        t.contains("WARNING") && t.contains("authselect select sssd with-smartcard-required"),
        "the failed record is reported with the manual command: {t}"
    );

    // `authselect current` fails: nothing recorded, said so.
    fs::remove_file(etc.join("soos")).unwrap();
    let out = run("");
    assert!(text(&out).contains("WARNING"), "{}", text(&out));
    assert!(!etc.join("soos/authselect.previous").exists());
    let _ = fs::remove_dir_all(&dir);
}

/// ILC7 (`%preun`): the recorded selection is tried first with its error visible; when it
/// fails or is missing, a warning names it and says the fallback has no features before a
/// stock profile is selected.
#[test]
fn test_ilc7_rpm_preun_never_drops_features_silently() {
    for (tag, record, expect_first) in [
        (
            "ilc7_fail",
            Some("local with-faillock with-pamaccess"),
            "select local with-faillock with-pamaccess --force",
        ),
        ("ilc7_missing", None, "select local --force"),
    ] {
        let dir = scratch(tag);
        let etc = dir.join("etc");
        fs::create_dir_all(etc.join("soos")).unwrap();
        if let Some(line) = record {
            write(&etc.join("soos/authselect.previous"), &format!("{line}\n"));
        }
        let stubs = dir.join("stubs");
        let log = dir.join("log");
        write(&log, "");
        authselect_stub(&stubs, &log);
        let frag = rpm_fragment("# On package removal, leave authselect", "%postun", &etc);
        let out = Command::new("sh")
            .arg("-c")
            .arg(&frag)
            .arg("sh")
            .arg("0")
            .env("PATH", path_with(&stubs))
            .env("CURRENT", "custom/soos with-faillock")
            .stdin(Stdio::null())
            .output()
            .expect("run %preun fragment");
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        let logged = fs::read_to_string(&log).unwrap();
        assert_eq!(logged.lines().next(), Some(expect_first), "{tag}: {logged}");
        assert!(
            logged.lines().any(|l| l == "select local --force"),
            "{tag}: a stock profile is still selected (GitHub #145): {logged}"
        );
        assert!(err.contains("WARNING"), "{tag}: {err}");
        assert!(err.contains("without its features"), "{tag}: {err}");
        match record {
            Some(line) => {
                assert!(err.contains(line), "{tag}: names the record: {err}");
                assert!(
                    err.contains("stub: unknown feature with-pamaccess"),
                    "{tag}: the recorded select's error is visible: {err}"
                );
            }
            None => assert!(err.contains("none recorded"), "{tag}: {err}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

/// ILC7 (static half): no masked record write remains in the spec.
#[test]
fn test_ilc7_rpm_spec_has_no_masked_record_write() {
    let spec = read(RPM_SPEC);
    assert!(
        !spec.contains("authselect.previous || :"),
        "the record write is never masked"
    );
}

// ---------------------------------------------------------------------------------------
// ILC8 / ILC9 — #556: purge destroys keys, templates and evidence
// ---------------------------------------------------------------------------------------

/// Runs `packaging/debian/postrm <action>` with its three system paths redirected into `dir`.
fn run_postrm(dir: &Path, action: &str) -> Output {
    let src = read(DEB_POSTRM);
    for literal in ["/var/lib/soos", "/run/soos", "/etc/soos"] {
        assert!(src.contains(literal), "postrm names {literal}");
    }
    // `/run/systemd/system` is redirected too: the test never reaches the host's systemd
    // (a real `systemctl daemon-reload` asks polkit for the user's password).
    assert!(
        src.contains("/run/systemd/system"),
        "postrm guards systemctl with /run/systemd/system"
    );
    let script = src
        .replace("/var/lib/soos", &dir.join("state").display().to_string())
        .replace("/run/soos", &dir.join("run").display().to_string())
        .replace("/etc/soos", &dir.join("etc").display().to_string())
        .replace(
            "/run/systemd/system",
            &dir.join("no-systemd").display().to_string(),
        );
    let path = dir.join("postrm");
    write_exec(&path, &script);
    Command::new("sh")
        .arg(&path)
        .arg(action)
        .stdin(Stdio::null())
        .output()
        .expect("run postrm")
}

fn populate_state(state: &Path) {
    for rel in [
        "master.key",
        "evidence.key",
        "biometrics/1000.cbor.enc",
        "evidence/1000/0001.enc",
        "models/manifest.toml",
        "state/other",
    ] {
        write(&state.join(rel), "x");
    }
}

/// ILC8: `postrm purge` removes both keys, the templates, the evidence, the models and the
/// state, keeps `state/pam-backup` when present (with a notice), removes an empty `/etc/soos`;
/// `postrm remove` keeps everything.
#[test]
fn test_ilc8_debian_purge_destroys_keys_and_biometric_data() {
    let dir = scratch("ilc8");
    let state = dir.join("state");
    populate_state(&state);
    write(
        &state.join("state/pam-backup/pam.d/common-auth"),
        "pristine",
    );
    fs::create_dir_all(dir.join("etc")).unwrap();

    let out = run_postrm(&dir, "remove");
    assert!(out.status.success(), "{}", text(&out));
    assert!(state.join("master.key").exists(), "remove keeps the key");

    let out = run_postrm(&dir, "purge");
    assert!(out.status.success(), "{}", text(&out));
    for gone in [
        "master.key",
        "evidence.key",
        "biometrics",
        "evidence",
        "models",
        "state/other",
    ] {
        assert!(!state.join(gone).exists(), "purge removes {gone}");
    }
    assert_eq!(
        fs::read_to_string(state.join("state/pam-backup/pam.d/common-auth")).unwrap(),
        "pristine",
        "the PAM snapshot is kept"
    );
    assert!(text(&out).contains("pam-backup"), "{}", text(&out));
    assert!(!dir.join("etc").exists(), "an empty /etc/soos is removed");

    let dir2 = scratch("ilc8_full");
    populate_state(&dir2.join("state"));
    write(&dir2.join("etc/daemon.toml"), "kept");
    let out = run_postrm(&dir2, "purge");
    assert!(out.status.success(), "{}", text(&out));
    assert!(!dir2.join("state").exists(), "the whole state is removed");
    assert!(
        dir2.join("etc/daemon.toml").exists(),
        "a non-empty /etc/soos stays"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&dir2);
}

/// ILC8 (keys first, other packages): the purge branch destroys the keys before the
/// templates; Arch `post_remove` and the RPM erase path name the kept data and the wipe.
#[test]
fn test_ilc8_keys_first_and_removal_notes() {
    let postrm = read(DEB_POSTRM);
    let purge = between(&postrm, "    purge)", "    remove)", "postrm purge");
    let key = purge.find("master.key").expect("purge names master.key");
    let bio = purge.find("biometrics").unwrap_or(usize::MAX);
    let rm_state = purge.find("rm -rf").expect("purge removes the state");
    assert!(key < rm_state && key < bio, "keys are destroyed first");
    assert!(purge.contains("evidence.key") && purge.contains("shred"));

    let arch = read(ARCH_INSTALL);
    let post_remove = between(&arch, "post_remove() {", "}", "post_remove");
    let spec = read(RPM_SPEC);
    let postun = between(&spec, "%postun", "%posttrans", "%postun");
    for (what, body) in [("arch post_remove", post_remove), ("rpm %postun", postun)] {
        for needle in ["/var/lib/soos", "master.key", "rm -rf /var/lib/soos"] {
            assert!(
                body.contains(needle),
                "{what} must mention `{needle}`: {body}"
            );
        }
    }
    assert!(
        postun.contains("\"$1\" -eq 0"),
        "the RPM note runs on erase only"
    );
}

/// ILC9: `uninstall.sh --purge-data` destroys the keys (`shred -u`) before it removes the
/// state.
#[test]
fn test_ilc9_purge_data_destroys_keys_first() {
    let code = shell_code(&read(UNINSTALL));
    let shred = code.find("shred -u").expect("uninstall.sh shreds the keys");
    let purge = code
        .find("if [[ \"${PURGE_DATA}\" = true ]]; then")
        .expect("purge branch");
    let rm = code[purge..]
        .find("rm -rf \"${TARGET_STATE_DIR}\"")
        .map(|i| i + purge)
        .expect("purge removes the state");
    let find_rm = code[purge..]
        .find("find \"${TARGET_STATE_DIR}\" -mindepth 1")
        .map(|i| i + purge)
        .expect("snapshot-keeping purge");
    let destroy_call = code[purge..]
        .find("destroy_keys")
        .map(|i| i + purge)
        .expect("the purge branch destroys the keys");
    assert!(shred < purge, "the helper is defined before the purge");
    assert!(destroy_call < rm && destroy_call < find_rm, "keys first");
}

// ---------------------------------------------------------------------------------------
// ILC10 — #606: updates restart running sender instances
// ---------------------------------------------------------------------------------------

const SENDER_RESTART: &str = "try-restart \"soos-push-sender@${instance}.service\"";

/// ILC10: the Debian `configure` upgrade, the RPM `%postun` upgrade, Arch `post_upgrade` and
/// `scripts/install.sh` (live install, owner decision of 2026-12-10 on #606 Q1, which amends
/// PSS11) try-restart every enabled `soos-push-sender@<digits>` instance.
#[test]
fn test_ilc10_update_paths_restart_running_sender_instances() {
    let install = shell_code(&read(INSTALL));
    assert!(
        install.contains(SENDER_RESTART),
        "install.sh try-restarts the running sender instances on a live install (#606)"
    );

    let postinst = read(DEB_POSTINST);
    let configure = between(
        &postinst,
        "    configure)",
        "    abort-upgrade",
        "configure",
    );
    assert!(configure.contains(SENDER_RESTART), "{configure}");
    assert!(configure.contains("[ -n \"$2\" ]"), "on upgrade only");

    let spec = read(RPM_SPEC);
    let postun = between(&spec, "%postun", "%posttrans", "%postun");
    assert!(postun.contains(SENDER_RESTART), "{postun}");
    assert!(postun.contains("\"$1\" -ge 1"), "on upgrade only");

    let arch = read(ARCH_INSTALL);
    let upgrade = between(&arch, "post_upgrade() {", "}", "post_upgrade");
    assert!(upgrade.contains(SENDER_RESTART), "{upgrade}");

    for (what, body) in [
        ("postinst", configure),
        ("%postun", postun),
        ("post_upgrade", upgrade),
    ] {
        assert!(
            body.contains("*[!0-9]*) continue"),
            "{what}: the digit-only instance filter is applied"
        );
    }
}

/// ILC10 (install half of #606, owner decision of 2026-12-10 Q1/Q2): a live `scripts/install.sh`
/// run (empty `DESTDIR`, no `--skip-systemd`, systemd running) try-restarts every enabled
/// `soos-push-sender@<digits>` instance on every run, like soos-daemon, once the install is
/// committed (after the sender files and the daemon-reload of step 8, before the daemon
/// readiness wait that may exit 70; `UNIT_ENABLED` proves that daemon-reload ran, so the new
/// unit sandbox applies). Each call is bounded by `timeout`; a failure is reported
/// with the manual command and is not fatal; a name that is not all digits never reaches
/// `systemctl`.
#[test]
fn test_ilc10_install_restarts_running_sender_instances_on_live_install() {
    let install = read(INSTALL);
    let code = shell_code(&install);
    let helper = between(
        &install,
        "restart_running_senders() {",
        "}",
        "install.sh restart_running_senders",
    );
    assert!(
        helper.contains("timeout ") && helper.contains(SENDER_RESTART),
        "bounded try-restart: {helper}"
    );
    assert!(
        helper.contains("[[ \"${instance}\" =~ ^[0-9]+$ ]] || continue"),
        "digit-only instance filter: {helper}"
    );

    let sender_install = code
        .find("tracked_install 0755 \"${ARTIFACT_PATHS[${PUSH_SENDER_ARTIFACT}]}\"")
        .expect("sender binary install");
    let reload = code
        .find("\n    systemctl daemon-reload\n    UNIT_ENABLED=true")
        .expect("step 8 daemon-reload");
    let committed = code.find("\nCOMMITTED=true").expect("COMMITTED=true");
    let call = code
        .find("\n    restart_running_senders")
        .expect("install.sh calls restart_running_senders");
    let step9 = code
        .find("scripts/wait_daemon_ready.sh")
        .expect("step 9 readiness wait");
    assert!(
        sender_install < reload && reload < committed && committed < call && call < step9,
        "after the committed install, before the readiness wait"
    );
    let guard_start = code[..call].rfind("\nif ").expect("guard of the call");
    let guard = &code[guard_start..call];
    for needle in [
        "${ARTIFACT_PATHS[${PUSH_SENDER_ARTIFACT}]:-}",
        "\"${LIVE_INSTALL}\" = true",
        "\"${SKIP_SYSTEMD}\" = false",
        "-d \"/run/systemd/system\"",
        "command -v systemctl",
        "\"${UNIT_ENABLED}\" = true",
    ] {
        assert!(guard.contains(needle), "guard needs `{needle}`: {guard}");
    }

    let dir = scratch("ilc10_install");
    let etc = dir.join("etc");
    let wants = etc.join("systemd/system/sockets.target.wants");
    fs::create_dir_all(&wants).unwrap();
    std::os::unix::fs::symlink(
        "/nonexistent/soos-push-sender@.socket",
        wants.join("soos-push-sender@1000.socket"),
    )
    .unwrap();
    for name in [
        "soos-push-sender@1001.socket",
        "soos-push-sender@abc.socket",
        "soos-push-sender@1;x.socket",
        "soos-push-sender@.socket",
        "other@1002.socket",
    ] {
        write(&wants.join(name), "");
    }
    let stubs = dir.join("stubs");
    let log = dir.join("log");
    write(&log, "");
    write_exec(
        &stubs.join("systemctl"),
        &format!(
            "#!{}\nprintf '%s\\n' \"$*\" >> {}\ncase \"$*\" in *@1000.service*) exit 5 ;; esac\nexit 0\n",
            tool("bash").display(),
            log.display()
        ),
    );
    let script = format!(
        "set -euo pipefail\nSYSCONFDIR={etc}\nSENDER_RESTART_TIMEOUT_S=30\ninfo() {{ printf '[INFO] %s\\n' \"$*\"; }}\nwarn() {{ printf '[WARN] %s\\n' \"$*\"; }}\n{helper}}}\nrestart_running_senders\necho done\n",
        etc = etc.display()
    );
    let out = Command::new(tool("bash"))
        .arg("-c")
        .arg(&script)
        .env("PATH", path_with(&stubs))
        .stdin(Stdio::null())
        .output()
        .expect("run install.sh restart_running_senders");
    let t = text(&out);
    assert!(out.status.success() && t.contains("done"), "{t}");
    let logged = fs::read_to_string(&log).unwrap();
    assert_eq!(
        logged.lines().collect::<Vec<_>>(),
        [
            "try-restart soos-push-sender@1000.service",
            "try-restart soos-push-sender@1001.service",
        ],
        "{t}"
    );
    assert!(
        t.contains("[WARN]") && t.contains("systemctl restart soos-push-sender@1000.service"),
        "the failed restart is reported with the manual command: {t}"
    );
    let _ = fs::remove_dir_all(&dir);
}

const SETUP: &str = "scripts/setup.sh";

/// ILC10 (review round 1, setup half of #606): `scripts/setup.sh` try-restarts every enabled
/// `soos-push-sender@<digits>` instance right after `install.sh` replaced the binary (also
/// when the daemon is not ready, exit 70), never on a skipped system phase; a name that is not
/// all digits never reaches `systemctl`; a failed restart is reported and the loop goes on.
#[test]
fn test_ilc10_setup_restarts_running_sender_instances_after_install() {
    let setup = read(SETUP);
    let phase = between(&setup, "phase_system() {", "}", "phase_system");
    let skipped = phase.find("SYSTEM_SKIPPED=true").expect("skip branch");
    let install = phase
        .find("bash \"${SCRIPT_DIR}/install.sh\"")
        .expect("install.sh call");
    let restart = phase
        .find("restart_running_senders")
        .expect("phase_system restarts the senders");
    assert!(skipped < install && install < restart, "{phase}");
    assert!(
        phase.contains("\"${rc}\" -eq 0 || \"${rc}\" -eq \"${EXIT_NOT_READY}\""),
        "only once install.sh installed the files: {phase}"
    );

    let helper = between(
        &setup,
        "restart_running_senders() {",
        "}",
        "restart_running_senders",
    );
    let dir = scratch("ilc10_setup");
    let etc = dir.join("etc");
    let wants = etc.join("systemd/system/sockets.target.wants");
    fs::create_dir_all(&wants).unwrap();
    std::os::unix::fs::symlink(
        "/nonexistent/soos-push-sender@.socket",
        wants.join("soos-push-sender@1000.socket"),
    )
    .unwrap();
    for name in [
        "soos-push-sender@1001.socket",
        "soos-push-sender@abc.socket",
        "soos-push-sender@1;x.socket",
        "soos-push-sender@.socket",
        "other@1002.socket",
    ] {
        write(&wants.join(name), "");
    }
    let stubs = dir.join("stubs");
    let log = dir.join("log");
    write(&log, "");
    write_exec(
        &stubs.join("systemctl"),
        &format!(
            "#!{}\nprintf '%s\\n' \"$*\" >> {}\ncase \"$*\" in *@1000.service*) exit 5 ;; esac\nexit 0\n",
            tool("bash").display(),
            log.display()
        ),
    );
    let script = format!(
        "set -euo pipefail\nSYSCONFDIR={etc}\nSENDER_UNIT_TIMEOUT_S=30\nrun_bounded() {{ shift; \"$@\"; }}\ninfo() {{ printf '[INFO] %s\\n' \"$*\"; }}\nwarn() {{ printf '[WARN] %s\\n' \"$*\"; }}\n{helper}}}\nrestart_running_senders\necho done\n",
        etc = etc.display()
    );
    let out = Command::new(tool("bash"))
        .arg("-c")
        .arg(&script)
        .env("PATH", path_with(&stubs))
        .stdin(Stdio::null())
        .output()
        .expect("run restart_running_senders");
    let t = text(&out);
    assert!(out.status.success() && t.contains("done"), "{t}");
    let logged = fs::read_to_string(&log).unwrap();
    assert_eq!(
        logged.lines().collect::<Vec<_>>(),
        [
            "try-restart soos-push-sender@1000.service",
            "try-restart soos-push-sender@1001.service",
        ],
        "{t}"
    );
    assert!(
        t.contains("[WARN]") && t.contains("soos-push-sender@1000.service"),
        "the failed restart is reported: {t}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------
// ILC11 — #599: install_remote.sh restarts and documents the Funnel teardown
// ---------------------------------------------------------------------------------------

/// Runs the real `install_remote.sh` (copied into a fake checkout) with stub `cargo` and
/// `systemctl`. Returns (output, systemctl log).
fn run_install_remote(tag: &str, args: &[&str]) -> (Output, String) {
    let dir = scratch(tag);
    let repo = dir.join("repo");
    let home = dir.join("home");
    let stubs = dir.join("stubs");
    let log = dir.join("log");
    for d in [&repo, &home, &stubs] {
        fs::create_dir_all(d).unwrap();
    }
    write(&log, "");
    for rel in [
        INSTALL_REMOTE,
        "packaging/soos-remote.service",
        "packaging/soos-push-sender.service",
    ] {
        let dst = repo.join(rel);
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::copy(workspace_root().join(rel), &dst).unwrap();
    }
    let shebang = format!("#!{}\n", tool("bash").display());
    write_exec(
        &stubs.join("cargo"),
        &format!(
            "{shebang}out=\"${{CARGO_TARGET_DIR:-$PWD/target}}\"\nmkdir -p \"$out/release\"\nprintf 'remote\\n' > \"$out/release/soos-remote\"\nprintf 'sender\\n' > \"$out/release/soos-push-sender\"\n"
        ),
    );
    write_exec(
        &stubs.join("systemctl"),
        &format!("{shebang}printf '%s\\n' \"$*\" >> {}\n", log.display()),
    );
    let out = Command::new(tool("bash"))
        .arg(repo.join(INSTALL_REMOTE))
        .args(args)
        .current_dir(&dir)
        .env_clear()
        .env("PATH", path_with(&stubs))
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", dir.join("run"))
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .stdin(Stdio::null())
        .output()
        .expect("run install_remote.sh");
    let logged = fs::read_to_string(&log).unwrap();
    let _ = fs::remove_dir_all(&dir);
    (out, logged)
}

/// ILC11: an install or update try-restarts both user units after the reload (never enables
/// them); `--uninstall` prints the Serve/Funnel off commands and the kept stores.
#[test]
fn test_ilc11_install_remote_restarts_and_prints_the_funnel_teardown() {
    let (out, logged) = run_install_remote("ilc11_install", &[]);
    assert!(out.status.success(), "{}", text(&out));
    let lines: Vec<&str> = logged.lines().collect();
    let reload = lines
        .iter()
        .position(|l| *l == "--user daemon-reload")
        .expect("daemon-reload");
    let restart = lines
        .iter()
        .position(|l| *l == "--user try-restart soos-remote.service soos-push-sender.service")
        .unwrap_or_else(|| panic!("try-restart of both user units: {lines:?}"));
    assert!(reload < restart, "{lines:?}");
    assert!(
        !lines.iter().any(|l| l.contains("enable")),
        "never enables a unit: {lines:?}"
    );

    let (out, _) = run_install_remote("ilc11_uninstall", &["--uninstall"]);
    assert!(out.status.success(), "{}", text(&out));
    let t = text(&out);
    for needle in [
        "tailscale serve reset",
        "tailscale funnel --https=443 off",
        "remote-passkeys.json",
        "remote-push.json",
    ] {
        assert!(t.contains(needle), "--uninstall must print `{needle}`: {t}");
    }
}

// ---------------------------------------------------------------------------------------
// ILC12 — documentation, ADR and walkthrough
// ---------------------------------------------------------------------------------------

/// ILC12: the docs describe the new behaviour (companion report and exit 2, stale-backup
/// refusal, purge, sender restart), the ADR and walkthrough 263 exist.
#[test]
fn test_ilc12_docs_adr_and_walkthrough() {
    let pkg = read("Docs/PACKAGING_AND_PROVISIONING.md");
    for needle in [
        "install_remote.sh --uninstall",
        "exit status `2`",
        "dpkg --purge",
        "try-restart",
        "full-disk encryption",
    ] {
        assert!(
            pkg.contains(needle),
            "Docs/PACKAGING_AND_PROVISIONING.md must mention `{needle}`"
        );
    }
    let deploy = read("Docs/DISTRIBUTION_DEPLOYMENT.md");
    for needle in [
        "install_remote.sh --uninstall",
        "stale",
        "without its features",
    ] {
        assert!(
            deploy.contains(needle),
            "Docs/DISTRIBUTION_DEPLOYMENT.md must mention `{needle}`"
        );
    }
    let remote = read("Docs/REMOTE_COMPANION.md");
    assert!(remote.contains("tailscale funnel --https=443 off"));
    assert!(remote.contains("try-restart"));
    let readme = read("README.md");
    assert!(readme.contains("install_remote.sh --uninstall"));
    assert!(read("AI/DECISIONS.md").contains(ADR_TITLE), "ADR present");
    assert!(
        workspace_root().join(WALKTHROUGH).is_file(),
        "{WALKTHROUGH} present"
    );
}
