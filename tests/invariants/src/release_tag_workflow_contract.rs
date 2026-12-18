//! Tag-triggered release workflow contract (GitHub #716 PR 3, matrix RLW5-RLW7).
//!
//! ADR 2026-12-09 "Release Versioning, Changelog, SSH Release Signing and a Draft-Only Tag
//! Workflow" item (5): `.github/workflows/release.yml` runs only on a pushed `v*` tag,
//! verifies it with `scripts/release_verify_tag.sh` (annotated, SSH-signed by a key of
//! `packaging/release_signers`, on `main`, version and changelog agree), builds the dry-run
//! tarballs twice and creates a draft GitHub Release only. The verify script is exercised on
//! scratch repositories under `target/` with a throwaway SSH key.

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

fn git_cmd(repo: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid");
    cmd
}

fn git(repo: &Path, args: &[&str]) -> String {
    let out = git_cmd(repo)
        .args(args)
        .output()
        .expect("git must be available");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn keygen(dir: &Path, name: &str) -> PathBuf {
    let key = dir.join(name);
    let out = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "soos-release", "-f"])
        .arg(&key)
        .output()
        .expect("ssh-keygen must be available");
    assert!(out.status.success());
    key
}

struct Fixture {
    repo: PathBuf,
    key: PathBuf,
    other_key: PathBuf,
}

/// A repository with `main`, a registered signer, version `version` and a dated changelog.
fn fixture(tag: &str, version: &str, changelog_date: &str, register_signer: bool) -> Fixture {
    let base = workspace_root()
        .join("target")
        .join("release_tag_workflow_contract")
        .join(format!("{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let repo = base.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let key = keygen(&base, "release_key");
    let other_key = keygen(&base, "other_key");
    git(&repo, &["init", "-q", "-b", "main"]);
    fs::write(
        repo.join("Cargo.toml"),
        format!("[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"{version}\"\n"),
    )
    .unwrap();
    fs::write(
        repo.join("CHANGELOG.md"),
        format!("# Changelog\n\n## [{version}] - {changelog_date}\n\n### Fixes\n\n- one\n"),
    )
    .unwrap();
    fs::create_dir_all(repo.join("packaging")).unwrap();
    if register_signer {
        let public = fs::read_to_string(key.with_extension("pub")).unwrap();
        let mut fields = public.split_whitespace();
        let (kind, blob) = (fields.next().unwrap(), fields.next().unwrap());
        fs::write(
            repo.join("packaging/release_signers"),
            format!("# soos release signers\nsoos-release namespaces=\"git,file\" {kind} {blob}\n"),
        )
        .unwrap();
    }
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "chore(release): v0.1.0"]);
    Fixture {
        repo,
        key,
        other_key,
    }
}

fn signed_tag(f: &Fixture, key: &Path, name: &str, target: &str) {
    let signing = format!("user.signingkey={}", key.with_extension("pub").display());
    git(
        &f.repo,
        &[
            "-c",
            "gpg.format=ssh",
            "-c",
            &signing,
            "tag",
            "-s",
            name,
            "-m",
            "soos release",
            target,
        ],
    );
}

fn verify(f: &Fixture, tag: &str) -> Output {
    Command::new("bash")
        .arg(
            workspace_root()
                .join("scripts")
                .join("release_verify_tag.sh"),
        )
        .args(["--main-ref", "main", tag])
        .current_dir(&f.repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("bash available")
}

fn assert_refused(out: &Output, needle: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(1),
        "must be refused ({needle}): {stderr}"
    );
    assert!(stderr.contains(needle), "expected `{needle}` in: {stderr}");
    assert!(out.stdout.is_empty(), "no version printed on refusal");
}

#[test]
fn test_rlw6_a_correct_signed_tag_passes_and_prints_the_version() {
    let f = fixture("good", "0.1.0", "2026-12-20", true);
    signed_tag(&f, &f.key, "v0.1.0", "main");
    let out = verify(&f, "v0.1.0");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "0.1.0\n");
}

#[test]
fn test_rlw6_refuses_unsigned_lightweight_foreign_and_unregistered_tags() {
    let f = fixture("refusals", "0.1.0", "2026-12-20", true);
    git(&f.repo, &["tag", "v0.1.0", "main"]);
    assert_refused(&verify(&f, "v0.1.0"), "not an annotated tag");
    git(&f.repo, &["tag", "-d", "v0.1.0"]);

    git(&f.repo, &["tag", "-a", "v0.1.0", "-m", "unsigned", "main"]);
    assert_refused(&verify(&f, "v0.1.0"), "signature");
    git(&f.repo, &["tag", "-d", "v0.1.0"]);

    signed_tag(&f, &f.other_key, "v0.1.0", "main");
    assert_refused(&verify(&f, "v0.1.0"), "signature");

    let f = fixture("nosigner", "0.1.0", "2026-12-20", false);
    signed_tag(&f, &f.key, "v0.1.0", "main");
    assert_refused(&verify(&f, "v0.1.0"), "packaging/release_signers");
}

#[test]
fn test_rlw6_refuses_off_main_mismatched_and_undated_releases() {
    // A tagged commit that is not on main.
    let f = fixture("offmain", "0.1.0", "2026-12-20", true);
    git(&f.repo, &["switch", "-q", "-c", "side"]);
    git(
        &f.repo,
        &["commit", "-q", "--allow-empty", "-m", "fix: side work"],
    );
    signed_tag(&f, &f.key, "v0.1.0", "side");
    assert_refused(&verify(&f, "v0.1.0"), "not on");

    // Tag name and workspace version differ.
    let f = fixture("mismatch", "0.1.0", "2026-12-20", true);
    signed_tag(&f, &f.key, "v0.2.0", "main");
    assert_refused(&verify(&f, "v0.2.0"), "[workspace.package] version");

    // The newest changelog section is still Unreleased.
    let f = fixture("undated", "0.1.0", "Unreleased", true);
    signed_tag(&f, &f.key, "v0.1.0", "main");
    assert_refused(&verify(&f, "v0.1.0"), "CHANGELOG.md");

    // Malformed tag names and usage.
    let f = fixture("names", "0.1.0", "2026-12-20", true);
    for bad in ["0.1.0", "v0.1", "v01.0.0", "v0.1.0-rc1", "v0.1.0;id"] {
        assert_refused(&verify(&f, bad), "v<MAJOR.MINOR.PATCH>");
    }
    let out = Command::new("bash")
        .arg(
            workspace_root()
                .join("scripts")
                .join("release_verify_tag.sh"),
        )
        .current_dir(&f.repo)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

fn workflow() -> String {
    read(".github/workflows/release.yml")
}

/// The text of one job: from its `  <id>:` line under `jobs:` to the next job key.
fn job(text: &str, id: &str) -> String {
    let jobs = text.split("\njobs:\n").nth(1).expect("jobs:");
    let is_key = |l: &str| {
        l.len() > 3
            && l.starts_with("  ")
            && !l.starts_with("   ")
            && l.ends_with(':')
            && !l.trim_start().starts_with('#')
    };
    let mut out = Vec::new();
    let mut inside = false;
    for line in jobs.lines() {
        if is_key(line) {
            inside = line == format!("  {id}:");
        }
        if inside {
            out.push(line);
        }
    }
    assert!(!out.is_empty(), "job {id}");
    out.join("\n")
}

#[test]
fn test_rlw5_triggers_only_on_version_tags_with_least_privilege() {
    let wf = workflow();
    assert!(
        wf.contains("on:\n  push:\n    tags:\n      - \"v*\"\n"),
        "v* tags only"
    );
    for forbidden in [
        "pull_request",
        "workflow_dispatch",
        "branches:",
        "schedule:",
    ] {
        assert!(
            !wf.contains(forbidden),
            "release.yml must not trigger on `{forbidden}`"
        );
    }
    assert!(
        wf.contains("\npermissions:\n  contents: read\n"),
        "read-only by default"
    );
    // Amended by the owner decision of 2026-12-13 on GitHub #735 (CI signs the release APK):
    // the draft job and the android-apk job, which attaches the APK to the draft, may write.
    assert_eq!(
        wf.matches("contents: write").count(),
        2,
        "exactly two jobs may write"
    );
    for id in ["draft", "android-apk"] {
        assert!(
            job(&wf, id).contains("contents: write"),
            "the write permission belongs to the {id} job"
        );
    }
    for id in ["verify", "build"] {
        assert!(
            !job(&wf, id).contains("contents: write"),
            "{id} stays read-only"
        );
    }
    // Every action is pinned by a full commit SHA.
    for line in wf
        .lines()
        .filter(|l| l.trim_start().starts_with("- uses:") || l.trim_start().starts_with("uses:"))
    {
        let spec = line.split("uses:").nth(1).unwrap().trim();
        let sha = spec
            .split('@')
            .nth(1)
            .unwrap_or("")
            .split_whitespace()
            .next()
            .unwrap_or("");
        assert!(
            sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit()),
            "unpinned action: {line}"
        );
    }
    // Checkouts never keep the token.
    assert_eq!(
        wf.matches("uses: actions/checkout@").count(),
        wf.matches("persist-credentials: false").count()
    );
}

#[test]
fn test_rlw7_creates_only_a_draft_and_never_signs_or_uploads_artifacts() {
    let wf = workflow();
    // The android-apk job (owner decision of 2026-12-13 on GitHub #735) is the only place for
    // the Android signing secrets and the APK upload; android_release_signing_contract pins it.
    let apk_job = job(&wf, "android-apk");
    let code: String = wf
        .replace(&apk_job, "")
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(code.contains("gh release create"));
    assert!(code.contains("--draft --verify-tag"));
    for forbidden in [
        "upload-artifact",
        "--draft=false",
        "gh release edit",
        "gh release upload",
        "git push",
        "ssh-keygen -Y sign",
        "secrets.",
        "softprops/",
        "cosign",
    ] {
        assert!(
            !code.contains(forbidden),
            "release.yml must not contain `{forbidden}`"
        );
    }
    // The tag is verified before anything is built, and the draft job rebuilds and compares.
    assert!(code.contains("scripts/release_verify_tag.sh"));
    assert!(job(&wf, "build").contains("needs: verify"));
    let draft = job(&wf, "draft");
    assert!(draft.contains("needs: [verify, build]"));
    assert!(draft.contains("scripts/release_dry_run.sh"));
    assert!(
        draft.contains("BUILD_SUMS"),
        "the draft job compares with the build job sums"
    );
    // Untrusted values reach the shell only through env:. A `run: |` block ends at the first
    // non-blank line indented no deeper than its `run:` key.
    let mut run_indent: Option<usize> = None;
    for line in wf.lines() {
        let indent = line.len() - line.trim_start().len();
        let t = line.trim_start();
        if let Some(base) = run_indent {
            if !t.is_empty() && indent <= base {
                run_indent = None;
            }
        }
        let in_block = run_indent.is_some();
        assert!(
            !((in_block || t.starts_with("run: ") || t.starts_with("- run: "))
                && line.contains("${{")),
            "expression inside a run step: {line}"
        );
        if t.starts_with("run: |") || t.starts_with("- run: |") {
            run_indent = Some(indent);
        }
    }
    // The GitHub token is handed only to the step that creates the draft and to the step that
    // attaches the signed APK.
    assert_eq!(code.matches("GH_TOKEN:").count(), 1);
    assert_eq!(wf.matches("GH_TOKEN:").count(), 2);
    // Job names are unique across workflows.
    for name in [
        "Release: verify the signed tag",
        "Release: reproducible tarballs",
        "Release: draft GitHub Release",
        "Release: signed Android APK",
    ] {
        assert!(wf.contains(&format!("name: \"{name}\"")), "{name}");
    }
}

#[test]
fn test_rlw7_docs_describe_the_workflow() {
    let doc = read("Docs/RELEASING.md");
    assert!(
        !doc.contains("(planned, PR 3)"),
        "section 2.5 is available now"
    );
    assert!(doc.contains("scripts/release_verify_tag.sh"));
    let ci = read("Docs/CI_CD_AND_SECURITY.md");
    assert!(ci.contains(".github/workflows/release.yml"));
}

#[test]
fn test_rlw6_signers_are_read_from_the_main_tip_so_a_revocation_applies() {
    let f = fixture("revoked", "0.1.0", "2026-12-20", true);
    let tagged = git(&f.repo, &["rev-parse", "main"]);
    // The signer is removed on main after the release commit.
    fs::write(
        f.repo.join("packaging/release_signers"),
        "# soos release signers\n# (revoked)\n",
    )
    .unwrap();
    git(
        &f.repo,
        &["commit", "-q", "-am", "chore(release): revoke the signer"],
    );
    signed_tag(&f, &f.key, "v0.1.0", &tagged);
    assert_refused(&verify(&f, "v0.1.0"), "lists no signer");
}

#[test]
fn test_rlw7_every_job_works_on_the_verified_commit_with_the_gate_from_main() {
    let wf = workflow();
    let verify_job = job(&wf, "verify");
    // The gate comes from main, not from the unverified tagged commit.
    assert!(verify_job.contains("ref: main"), "verify checks out main");
    assert!(verify_job.contains("scripts/release_verify_tag.sh"));
    // The tag must still point at the commit that triggered the run.
    assert!(verify_job.contains("TRIGGER_SHA: ${{ github.sha }}"));
    assert!(verify_job.contains("\"$commit\" != \"$TRIGGER_SHA\""));
    assert!(verify_job.contains("commit: ${{ steps.verify.outputs.commit }}"));
    for id in ["build", "draft", "android-apk"] {
        let j = job(&wf, id);
        assert!(
            j.contains("ref: ${{ github.sha }}") && !j.contains("ref: ${{ github.ref }}"),
            "{id} checks out the triggering commit, never the tag name again"
        );
        assert!(
            j.contains("VERIFIED_COMMIT: ${{ needs.verify.outputs.commit }}")
                && j.contains("\"$(git rev-parse HEAD)\" != \"$VERIFIED_COMMIT\""),
            "{id} refuses to run on another commit than the verified one"
        );
    }
    // The draft job runs in a protected environment the owner configures.
    assert!(job(&wf, "draft").contains("environment: release"));
    let doc = read("Docs/RELEASING.md");
    for needle in [
        "environment `release`",
        "ruleset",
        "the workflow file of the tagged commit",
        "public repository",
    ] {
        assert!(
            doc.contains(needle),
            "Docs/RELEASING.md must mention `{needle}`"
        );
    }
}

#[test]
fn test_rlw7_release_notes_are_the_newest_changelog_section() {
    let wf = workflow();
    let line = wf
        .lines()
        .find(|l| l.trim_start().starts_with("awk '"))
        .expect("the draft job extracts the notes with awk");
    let program = line
        .trim_start()
        .strip_prefix("awk '")
        .and_then(|rest| rest.split('\'').next())
        .expect("awk program in single quotes");
    let sample = "# Changelog\n\nIntro.\n\n## [0.2.0] - 2026-12-20\n\n### Fixes\n\n- new\n\n## [0.1.0] - 2026-12-01\n\n- old\n";
    let dir = workspace_root()
        .join("target")
        .join("release_tag_workflow_contract")
        .join(format!("notes_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("CHANGELOG.md");
    fs::write(&file, sample).unwrap();
    let out = Command::new("awk")
        .arg(program)
        .arg(&file)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "\n### Fixes\n\n- new\n\n"
    );
}

#[test]
fn test_rlw6_a_signed_tag_object_cannot_be_reused_under_another_name() {
    let f = fixture("renamed", "0.2.0", "2026-12-20", true);
    signed_tag(&f, &f.key, "v0.1.0", "main");
    let object = git(&f.repo, &["rev-parse", "refs/tags/v0.1.0"]);
    git(&f.repo, &["update-ref", "refs/tags/v0.2.0", &object]);
    assert_refused(&verify(&f, "v0.2.0"), "the signed tag object is named");
}

#[test]
fn test_rlw7_the_draft_job_rechecks_the_tag_object_and_docs_state_the_real_control() {
    let wf = workflow();
    assert!(job(&wf, "verify").contains("tag_object: ${{ steps.verify.outputs.tag_object }}"));
    let draft = job(&wf, "draft");
    assert!(draft.contains("VERIFIED_TAG_OBJECT: ${{ needs.verify.outputs.tag_object }}"));
    assert!(draft.contains("\"$VERIFIED_TAG_OBJECT\""));
    let doc = read("Docs/RELEASING.md");
    assert!(
        doc.contains("the tag ruleset is the control that matters"),
        "Docs/RELEASING.md must not overstate the environment"
    );
    assert!(doc.contains("Create the environment `release` before the first tag"));
    assert!(!doc.contains("so no draft is created without the owner's approval of that run"));
}
