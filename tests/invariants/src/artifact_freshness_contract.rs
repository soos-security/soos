//! Build-artifact and review-artifact freshness (GitHub #244 / TCI-13, #267 / TCI-14,
//! rows QFX1–QFX7).
//!
//! - No Docker or distribution harness deploys or packages a release artifact only because it
//!   already exists in the bind-mounted `target/release/`: unless the caller explicitly passes
//!   `--skip-build`, the harness always runs `cargo build --locked --release --workspace`
//!   (a no-op when the artifacts are up to date).
//! - The orphan `AI/plan_evaluation_report.md` is gone and nothing points at it.
//! - The candid fingerprint (`scripts/candid_subagent.sh`) excludes both review-report
//!   singletons, `AI/candid_review_report.md` and `AI/plan_evaluator_report.md`, so rewriting
//!   either report never changes the reviewed diff.
//! - The candid fingerprint is portable for binary files: it does not depend on the zlib build
//!   or `core.compression` (a `git diff --binary` patch does), yet still changes with the
//!   binary content (GitHub #339, CI fingerprint mismatch on `apple-touch-icon.png`).
//! - A diff that touches a security-sensitive path needs a second approved review, bound to the
//!   same fingerprint.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

// ---------------------------------------------------------------------------
// QFX1 — harnesses never reuse an existing release artifact without rebuilding
// ---------------------------------------------------------------------------

/// Harnesses that package or install the release binaries from `target/release/`.
const RELEASE_HARNESSES: &[&str] = &[
    "tests/docker/test_packages.sh",
    "tests/distro/debian_ubuntu_test.sh",
    "tests/distro/fedora_rhel_test.sh",
    "tests/distro/arch_linux_test.sh",
];

const WORKSPACE_BUILD: &str = "cargo build --locked --release --workspace";

fn shell_scripts_under(rel_dir: &str) -> Vec<(String, String)> {
    let dir = workspace_root().join(rel_dir);
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("read_dir {rel_dir}: {e}")) {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) == Some("sh") {
            let rel = format!(
                "{rel_dir}/{}",
                path.file_name()
                    .and_then(|n| n.to_str())
                    .expect("utf-8 name")
            );
            out.push((rel.clone(), read(&rel)));
        }
    }
    out.sort();
    out
}

/// An `if` whose condition only asks whether a `target/.../release/` artifact is missing:
/// the build it guards is skipped whenever a (possibly stale) artifact exists.
fn is_existence_guard(line: &str) -> bool {
    let t = line.trim_start();
    !is_comment(t)
        && (t.starts_with("if ") || t.starts_with("elif "))
        && t.contains("! -f")
        && t.contains("release/")
}

#[test]
fn test_harnesses_never_skip_the_release_build_because_an_artifact_exists() {
    let mut offenders = Vec::new();
    for dir in ["tests/docker", "tests/distro"] {
        for (rel, text) in shell_scripts_under(dir) {
            let lines: Vec<&str> = text.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if !is_existence_guard(line) {
                    continue;
                }
                let guarded_build = lines
                    .iter()
                    .skip(i + 1)
                    .take_while(|l| l.trim() != "fi")
                    .any(|l| !is_comment(l) && l.contains("cargo build"));
                if guarded_build {
                    offenders.push(format!("{rel}:{}: {}", i + 1, line.trim()));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a harness skips `cargo build` when a release artifact already exists, so a stale \
         host-built binary from the bind mount would be packaged or deployed (GitHub #244):\n{}",
        offenders.join("\n")
    );
}

#[test]
fn test_release_harnesses_always_run_the_locked_workspace_build() {
    for rel in RELEASE_HARNESSES {
        let text = read(rel);
        let builds: Vec<&str> = text
            .lines()
            .filter(|l| !is_comment(l) && l.trim() == WORKSPACE_BUILD)
            .collect();
        assert!(
            !builds.is_empty(),
            "{rel} must run `{WORKSPACE_BUILD}` before it packages the release artifacts"
        );
    }
}

// ---------------------------------------------------------------------------
// QFX2 — orphan plan report removed
// ---------------------------------------------------------------------------

#[test]
fn test_orphan_plan_evaluation_report_is_removed() {
    assert!(
        !workspace_root()
            .join("AI")
            .join("plan_evaluation_report.md")
            .exists(),
        "AI/plan_evaluation_report.md is an orphan (the plan-evaluator skill writes \
         AI/plan_evaluator_report.md); delete it (GitHub #267)"
    );
    for rel in [
        ".agents/skills/plan-evaluator/SKILL.md",
        ".agents/skills/dev-workflow/SKILL.md",
        "Docs/CI_CD_AND_SECURITY.md",
        "Docs/DEVELOPMENT_WORKFLOW.md",
        "scripts/candid_subagent.sh",
    ] {
        assert!(
            !read(rel).contains("plan_evaluation_report.md"),
            "{rel} still names the removed AI/plan_evaluation_report.md"
        );
    }
}

// ---------------------------------------------------------------------------
// QFX3 / QFX4 — candid fingerprint excludes both report singletons
// ---------------------------------------------------------------------------

const CANDID_REPORT: &str = "AI/candid_review_report.md";
const PLAN_REPORT: &str = "AI/plan_evaluator_report.md";

/// A scratch git repository with the real `scripts/candid_subagent.sh`.
struct ScratchRepo {
    dir: PathBuf,
}

impl ScratchRepo {
    fn new(tag: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = workspace_root()
            .join("target")
            .join("artifact_freshness_contract")
            .join(format!(
                "{tag}_{}_{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("scripts")).expect("create scratch repo");
        fs::copy(
            workspace_root().join("scripts").join("candid_subagent.sh"),
            dir.join("scripts").join("candid_subagent.sh"),
        )
        .expect("copy candid_subagent.sh");
        let repo = Self { dir };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.write("src/lib.rs", "pub fn f() -> i32 {\n    0\n}\n");
        repo.write(CANDID_REPORT, "# Candid Review Report\n\nbase\n");
        repo.write(PLAN_REPORT, "# Plan Evaluation Report\n\nbase\n");
        repo.commit("chore: base");
        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        repo.git(&["switch", "-q", "-c", "topic"]);
        repo
    }

    /// A command isolated from the caller's repository and configuration (the test may run
    /// inside a git hook, where `GIT_DIR` and `GIT_INDEX_FILE` are set).
    fn command(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        cmd.current_dir(&self.dir);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") || key == "CANDID_BASE_REF" {
                cmd.env_remove(&key);
            }
        }
        cmd.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("HOME", &self.dir)
            .env("GIT_AUTHOR_NAME", "soos test")
            .env("GIT_AUTHOR_EMAIL", "test@invalid")
            .env("GIT_COMMITTER_NAME", "soos test")
            .env("GIT_COMMITTER_EMAIL", "test@invalid");
        cmd
    }

    fn git(&self, args: &[&str]) -> Output {
        let out = self.command("git").args(args).output().expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }

    fn write(&self, path: &str, content: &str) {
        let full = self.dir.join(path);
        fs::create_dir_all(full.parent().expect("parent")).expect("create parent");
        fs::write(full, content).expect("write file");
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&[
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--no-verify",
            "--allow-empty",
            "-m",
            message,
        ]);
    }

    fn candid(&self, args: &[&str]) -> (bool, String) {
        let out = self
            .command("bash")
            .arg("scripts/candid_subagent.sh")
            .args(args)
            .output()
            .expect("run candid_subagent.sh");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success(), text)
    }

    fn fingerprint(&self) -> String {
        self.fingerprint_with_compression(None)
    }

    /// The fingerprint with `core.compression` forced through `GIT_CONFIG_*` (a stand-in for
    /// a different zlib build: zlib-ng on Arch, zlib on the Ubuntu CI runners).
    fn fingerprint_with_compression(&self, level: Option<&str>) -> String {
        let mut cmd = self.command("bash");
        cmd.arg("scripts/candid_subagent.sh").arg("--fingerprint");
        if let Some(level) = level {
            cmd.env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", "core.compression")
                .env("GIT_CONFIG_VALUE_0", level);
        }
        let out = cmd.output().expect("run candid_subagent.sh");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let ok = out.status.success();
        assert!(ok, "--fingerprint failed:\n{text}");
        text.lines()
            .rev()
            .find(|l| l.len() == 64 && l.bytes().all(|b| b.is_ascii_hexdigit()))
            .unwrap_or_else(|| panic!("no fingerprint in output:\n{text}"))
            .to_string()
    }
}

impl Drop for ScratchRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn test_candid_fingerprint_ignores_both_review_report_singletons() {
    let repo = ScratchRepo::new("fingerprint");
    repo.write("src/lib.rs", "pub fn f() -> i32 {\n    1\n}\n");
    let code_only = repo.fingerprint();

    repo.write(
        PLAN_REPORT,
        "# Plan Evaluation Report\n\nrewritten for this issue\n",
    );
    assert_eq!(
        repo.fingerprint(),
        code_only,
        "rewriting {PLAN_REPORT} must not change the reviewed-diff fingerprint (GitHub #267)"
    );

    repo.write(CANDID_REPORT, "# Candid Review Report\n\nrewritten\n");
    assert_eq!(
        repo.fingerprint(),
        code_only,
        "rewriting {CANDID_REPORT} must not change the reviewed-diff fingerprint"
    );

    repo.write("src/lib.rs", "pub fn f() -> i32 {\n    2\n}\n");
    assert_ne!(
        repo.fingerprint(),
        code_only,
        "any code change must still change the fingerprint"
    );
}

#[test]
fn test_candid_prepare_lists_neither_review_report() {
    let repo = ScratchRepo::new("prepare");
    repo.write("src/lib.rs", "pub fn f() -> i32 {\n    1\n}\n");
    repo.write(PLAN_REPORT, "# Plan Evaluation Report\n\nrewritten\n");
    let (ok, text) = repo.candid(&["--prepare"]);
    assert!(ok, "--prepare failed:\n{text}");
    assert!(
        text.contains("src/lib.rs"),
        "--prepare must list the changed code:\n{text}"
    );
    assert!(
        !text.contains(PLAN_REPORT),
        "--prepare must not list {PLAN_REPORT} as reviewed code:\n{text}"
    );
    let patch = fs::read_to_string(repo.dir.join("target").join("candid_diff.patch"))
        .expect("read candid_diff.patch");
    assert!(
        !patch.contains(PLAN_REPORT),
        "the review patch must not contain {PLAN_REPORT}"
    );
}

#[test]
fn test_candid_gate_treats_a_report_only_change_as_zero_changes() {
    let repo = ScratchRepo::new("report_only");
    repo.write(PLAN_REPORT, "# Plan Evaluation Report\n\nrewritten\n");
    repo.commit("docs(ai): rewrite plan report");
    let (ok, text) = repo.candid(&["--rev", "HEAD", "--skip-layer1"]);
    assert!(
        ok && text.contains("Zero changes"),
        "a branch that only rewrites {PLAN_REPORT} has no reviewable code change:\n{text}"
    );
}

// ---------------------------------------------------------------------------
// QFX5 — documentation
// ---------------------------------------------------------------------------

#[test]
fn test_candid_report_exclusions_are_documented() {
    for rel in [
        "Docs/CI_CD_AND_SECURITY.md",
        ".agents/skills/candid-reviewer/SKILL.md",
        "scripts/candid_subagent.sh",
    ] {
        assert!(
            read(rel).contains(PLAN_REPORT),
            "{rel} must state that {PLAN_REPORT} is excluded from the fingerprint"
        );
    }
}

/// GitHub #339: a binary file in the diff must give the same fingerprint whatever the zlib
/// build or compression level (`git diff --binary` deflates the blob, so zlib-ng on the
/// owner's Arch host and zlib on the CI runner produced different fingerprints for the same
/// commit), and the fingerprint must still change when the binary content changes.
#[test]
fn test_candid_fingerprint_is_portable_for_binary_files() {
    let repo = ScratchRepo::new("binary");
    let icon = repo.dir.join("assets").join("icon.png");
    fs::create_dir_all(icon.parent().expect("parent")).expect("create assets");
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend((0u16..2048).map(|i| (i.wrapping_mul(31) % 251) as u8));
    fs::write(&icon, &bytes).expect("write binary");

    let default = repo.fingerprint();
    for level in ["0", "1", "9"] {
        assert_eq!(
            repo.fingerprint_with_compression(Some(level)),
            default,
            "core.compression={level} changed the fingerprint of a binary diff"
        );
    }

    bytes[100] ^= 0xff;
    fs::write(&icon, &bytes).expect("rewrite binary");
    assert_ne!(
        repo.fingerprint(),
        default,
        "changing the binary content must change the fingerprint"
    );
}

// ---------------------------------------------------------------------------
// QFX6 / QFX7 — second independent candid review of security-sensitive diffs
// ---------------------------------------------------------------------------

const SENSITIVE_FILE: &str = "crates/pam/src/lib.rs";

/// The two report lines of one reader, for the given labels.
fn review_entry(fingerprint_label: &str, verdict_label: &str, fp: &str, verdict: &str) -> String {
    format!("- **{fingerprint_label}**: `{fp}`\n\n**{verdict_label}: {verdict}**\n")
}

fn first_review(fp: &str) -> String {
    review_entry("Reviewed-Diff-Fingerprint", "VERDICT", fp, "APPROVED")
}

fn second_review(fp: &str, verdict: &str) -> String {
    review_entry("Second-Review-Fingerprint", "SECOND_VERDICT", fp, verdict)
}

/// Commits `report` and runs the gate the way the pre-push hook and CI do.
fn gate_with_report(repo: &ScratchRepo, report: &str) -> (bool, String) {
    repo.write(CANDID_REPORT, report);
    repo.commit("docs(ai): candid review report");
    repo.candid(&["--rev", "HEAD", "--skip-layer1"])
}

/// The entries of `SENSITIVE_PATHS` in the real script.
fn sensitive_paths() -> Vec<String> {
    let script = read("scripts/candid_subagent.sh");
    let list = script
        .split_once("readonly SENSITIVE_PATHS=(")
        .and_then(|(_, rest)| rest.split_once("\n)"))
        .expect("scripts/candid_subagent.sh declares SENSITIVE_PATHS")
        .0;
    list.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(str::split_whitespace)
        .map(str::to_string)
        .collect()
}

#[test]
fn test_sensitive_diff_needs_a_second_approved_review_of_the_same_diff() {
    let repo = ScratchRepo::new("second_review");
    repo.write(SENSITIVE_FILE, "pub fn f() -> i32 {\n    1\n}\n");
    let fp = repo.fingerprint();
    let first = first_review(&fp);
    let stale = "0".repeat(64);

    for (case, second) in [
        ("no second review", String::new()),
        (
            "a second review of another diff",
            second_review(&stale, "APPROVED"),
        ),
        (
            "a second review that requests changes",
            second_review(&fp, "CHANGES_REQUESTED"),
        ),
        (
            "a template verdict line left unedited",
            format!(
                "- **Second-Review-Fingerprint**: `{fp}`\n\n**SECOND_VERDICT: APPROVED**   \
                 (or **SECOND_VERDICT: CHANGES_REQUESTED**)\n"
            ),
        ),
        (
            "an approval with a condition",
            second_review(&fp, "APPROVED_AFTER_FIX"),
        ),
        (
            "a second verdict without a fingerprint",
            "**SECOND_VERDICT: APPROVED**\n".to_string(),
        ),
        (
            "a second section with two different fingerprints",
            format!(
                "- **Second-Review-Fingerprint**: `{fp}`\n{}",
                second_review(&stale, "APPROVED")
            ),
        ),
        (
            "a bulleted rejection next to an approval",
            format!(
                "* **SECOND_VERDICT: CHANGES_REQUESTED**\n{}",
                second_review(&fp, "APPROVED")
            ),
        ),
        (
            "prose that quotes the fingerprint above a stale second review",
            format!(
                "The Second-Review-Fingerprint: `{fp}` is current.\n{}",
                second_review(&stale, "APPROVED")
            ),
        ),
        (
            "a second fingerprint without a verdict",
            format!("- **Second-Review-Fingerprint**: `{fp}`\n"),
        ),
    ] {
        let (ok, text) = gate_with_report(&repo, &format!("{first}\n{second}"));
        assert!(!ok, "{case} must fail the gate:\n{text}");
        assert!(
            text.contains("second review"),
            "{case}: the failure must name the second review:\n{text}"
        );
    }

    // An approval has one form; a rejection counts in any form that starts a line.
    let approved = second_review(&fp, "APPROVED");
    for rejection in [
        "### SECOND_VERDICT: CHANGES_REQUESTED",
        "> **SECOND_VERDICT: CHANGES_REQUESTED**",
        "1. **SECOND_VERDICT**: `CHANGES_REQUESTED`",
        "**SECOND_VERDICT:CHANGES_REQUESTED**",
    ] {
        let report = format!("{first}\n{approved}\n{rejection}\n");
        let (ok, text) = gate_with_report(&repo, &report);
        assert!(!ok, "{rejection} next to an approval must fail:\n{text}");
    }

    let second = second_review(&fp, "APPROVED");
    let (ok, text) = gate_with_report(&repo, &second);
    assert!(!ok, "the second review never replaces the first:\n{text}");

    let (ok, text) = gate_with_report(&repo, &format!("{first}\n{second}"));
    assert!(ok, "two approved reviews of this diff must pass:\n{text}");
}

#[test]
fn test_ordinary_diff_needs_one_review_only() {
    let repo = ScratchRepo::new("one_review");
    repo.write("src/lib.rs", "pub fn f() -> i32 {\n    1\n}\n");
    let fp = repo.fingerprint();
    let (ok, text) = gate_with_report(&repo, &first_review(&fp));
    assert!(
        ok,
        "one approved review is enough outside the sensitive paths:\n{text}"
    );

    // The same reading rules hold for the first review.
    let other = "0".repeat(64);
    for broken in [
        first_review(&fp).replace(
            "APPROVED**",
            "APPROVED** (or **VERDICT: CHANGES_REQUESTED**)",
        ),
        format!("{}- **VERDICT: CHANGES_REQUESTED**\n", first_review(&fp)),
        format!(
            "- **Reviewed-Diff-Fingerprint**: `{other}`\n{}",
            first_review(&fp)
        ),
    ] {
        let (ok, text) = gate_with_report(&repo, &broken);
        assert!(
            !ok,
            "this first review must fail the gate:\n{broken}\n{text}"
        );
    }

    let rejected = format!(
        "{}\n{}",
        first_review(&fp),
        second_review(&fp, "CHANGES_REQUESTED")
    );
    let (ok, text) = gate_with_report(&repo, &rejected);
    assert!(
        !ok,
        "an optional second review that requests changes still blocks:\n{text}"
    );
}

#[test]
fn test_deleting_a_sensitive_file_needs_a_second_review() {
    let repo = ScratchRepo::new("second_review_delete");
    repo.git(&["switch", "-q", "main"]);
    repo.write(SENSITIVE_FILE, "pub fn f() -> i32 {\n    1\n}\n");
    repo.commit("feat: sensitive file");
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.git(&["switch", "-q", "-C", "topic"]);
    repo.git(&["mv", SENSITIVE_FILE, "src/moved.rs"]);
    let (ok, text) = repo.candid(&["--prepare"]);
    assert!(
        ok && text.contains(&format!("  • {SENSITIVE_FILE}\n")),
        "--prepare must list the path the file left:\n{text}"
    );
    let fp = repo.fingerprint();
    let (ok, text) = gate_with_report(&repo, &first_review(&fp));
    assert!(
        !ok && text.contains("second review"),
        "moving code out of a sensitive path is a sensitive diff:\n{text}"
    );
}

/// A git that fails while the paths are checked asks for more review, never for less.
#[test]
fn test_a_git_failure_counts_as_a_sensitive_diff() {
    use std::os::unix::fs::PermissionsExt;
    let repo = ScratchRepo::new("second_review_git_error");
    repo.write("src/lib.rs", "pub fn f() -> i32 {\n    1\n}\n");
    let git = repo.dir.join("target").join("bin").join("git");
    fs::create_dir_all(git.parent().expect("parent")).expect("create bin");
    let path = std::env::var("PATH").expect("PATH");
    let script = format!(
        "#!/usr/bin/env bash\n\
         case \" $* \" in *\" --quiet --no-ext-diff \"*) exit 128 ;; esac\n\
         PATH='{path}' exec git \"$@\"\n"
    );
    fs::write(&git, script).expect("write git stub");
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).expect("chmod git stub");
    let bin = git.parent().expect("parent").display();
    let out = repo
        .command("bash")
        .env("PATH", format!("{bin}:{path}"))
        .args(["scripts/candid_subagent.sh", "--prepare"])
        .output()
        .expect("run candid_subagent.sh");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && text.contains("Second review:   REQUIRED"),
        "{text}"
    );
}

#[test]
fn test_prepare_says_whether_a_second_review_is_required() {
    let repo = ScratchRepo::new("second_review_prepare");
    repo.write("src/lib.rs", "pub fn f() -> i32 {\n    1\n}\n");
    let (ok, text) = repo.candid(&["--prepare"]);
    assert!(
        ok && text.contains("Second review:   not required"),
        "{text}"
    );

    repo.write(SENSITIVE_FILE, "pub fn f() -> i32 {\n    1\n}\n");
    let (ok, text) = repo.candid(&["--prepare"]);
    assert!(ok && text.contains("Second review:   REQUIRED"), "{text}");
}

/// QFX7: a renamed or split path must not drop out of the rule silently.
#[test]
fn test_sensitive_paths_cover_the_security_surface_and_exist() {
    let paths = sensitive_paths();
    for required in [
        "crates/pam",
        "crates/protocol",
        "crates/policy",
        "crates/daemon/src",
        "crates/admission",
        "crates/presence-core",
        "crates/intent",
        "crates/vision",
        "crates/inference-ort",
        "models",
        "crates/hwkey",
        "crates/hwkey-adapter",
        "crates/ctap-pin",
        "crates/proximity",
        "crates/biometric-store",
        "crates/evidence-store",
        "crates/web-crypto",
        "crates/companion-credentials",
        "crates/companion-identity",
        "scripts/candid_review.sh",
        "scripts/candid_subagent.sh",
        ".githooks",
    ] {
        assert!(
            paths.iter().any(|p| p == required),
            "{required} left SENSITIVE_PATHS"
        );
    }
    // The root daemon and every crate extracted from it (GitHub #671).
    for dir in crate::remote_companion_contract::DAEMON_FAMILY_SRC_DIRS {
        assert!(
            paths.iter().any(|p| Path::new(dir).starts_with(p)),
            "{dir} is not covered by SENSITIVE_PATHS"
        );
    }
    for path in &paths {
        assert!(
            workspace_root().join(path).exists(),
            "SENSITIVE_PATHS names {path}, which does not exist: update the list"
        );
    }
}

/// Crates that need one review only. A new crate goes here or into `SENSITIVE_PATHS`.
const ORDINARY_CRATES: [&str; 35] = [
    "activity",
    "admin-cli",
    "bluez-pairing",
    "brand-reveal",
    "camera-v4l",
    "cli",
    "companion-audit",
    "companion-http",
    "companion-state",
    "enrollment-cli",
    "frame",
    "gui",
    "gui-onboarding",
    "intruder",
    "kbd-backlight",
    "lights",
    "locate",
    "locate-types",
    "lock-eyes",
    "lock-widget",
    "lockstatus",
    "password-alerts",
    "power-supply",
    "preview-jpeg",
    "push-core",
    "push-protocol",
    "push-sender",
    "remote",
    "ring",
    "scene",
    "settings",
    "setup-tui",
    "sonar",
    "sonar-helper",
    "tflite-onnx",
];

/// QFX7: no crate escapes the rule by being forgotten; its author has to choose.
#[test]
fn test_every_crate_is_classified_as_sensitive_or_ordinary() {
    let paths = sensitive_paths();
    for entry in fs::read_dir(workspace_root().join("crates")).expect("read crates/") {
        let entry = entry.expect("crate entry");
        if !entry.path().join("Cargo.toml").exists() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let sensitive = paths
            .iter()
            .any(|p| *p == format!("crates/{name}") || *p == format!("crates/{name}/src"));
        assert_ne!(
            sensitive,
            ORDINARY_CRATES.contains(&name.as_str()),
            "crates/{name}: list it in SENSITIVE_PATHS (scripts/candid_subagent.sh) or in \
             ORDINARY_CRATES, not both"
        );
    }
}

#[test]
fn test_second_review_is_documented() {
    for rel in [
        "Docs/CI_CD_AND_SECURITY.md",
        ".agents/skills/candid-reviewer/SKILL.md",
        "scripts/candid_subagent.sh",
    ] {
        let text = read(rel);
        for label in ["Second-Review-Fingerprint", "SECOND_VERDICT: APPROVED"] {
            assert!(
                text.contains(label),
                "{rel} must state the report line {label}"
            );
        }
    }
    assert!(
        read(".agents/skills/dev-workflow/SKILL.md").contains("second reader"),
        "the workflow must start the second reader"
    );
}
