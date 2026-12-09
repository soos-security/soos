//! Branch-prefix policy contract (GitHub #715, matrix BRN1-BRN5).
//!
//! `AGENTS.md` allows only `feat/`, `fix/`, `test/` and `chore/` topic branches. Before #715
//! nothing in CI checked the head branch of a pull request, so `ci/actions-bump` (#673) and a
//! fork's `main` (#687) were merged. `scripts/check_branch_name.sh` now holds the rule; the
//! `PR Title (Conventional Commits)` job, `save.sh` and `scripts/pr_loop.sh` all call it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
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

fn run(args: &[&str]) -> Output {
    Command::new("bash")
        .arg(
            workspace_root()
                .join("scripts")
                .join("check_branch_name.sh"),
        )
        .args(args)
        .current_dir(workspace_root())
        .output()
        .expect("bash must be available to run scripts/check_branch_name.sh")
}

fn code(args: &[&str]) -> i32 {
    run(args).status.code().expect("exit code")
}

fn check(branch: &str) -> i32 {
    code(&["--", branch])
}

#[test]
fn test_brn1_allowed_prefixes_with_kebab_names_pass() {
    for branch in [
        "feat/remote-ring",
        "fix/serde-yanked-1-0-229",
        "test/fuzz-codec",
        "chore/ci-branch-name-check",
        "fix/a.b_c",
        "feat/0day",
    ] {
        assert_eq!(check(branch), 0, "{branch} must be accepted");
    }
}

#[test]
fn test_brn2_other_names_are_rejected_with_an_explanation() {
    let long = format!("feat/{}", "a".repeat(96));
    for branch in [
        "ci/actions-bump",
        "docs/nextgen-model-documentation",
        "refactor/model-ids-nextgen",
        "main",
        "master",
        "HEAD",
        "",
        "feat/",
        "Feat/x",
        "feat/X",
        "feat/-x",
        "feat/a/b",
        "feat/a b",
        "fix/$(id)",
        "fix/x\nfeat/y",
        "featx",
        long.as_str(),
    ] {
        let out = run(&["--", branch]);
        assert_eq!(out.status.code(), Some(1), "{branch:?} must be rejected");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("feat/, fix/, test/, chore/"),
            "{branch:?}: the error must list the allowed prefixes, got {stderr}"
        );
        assert!(
            !stderr.contains("$(id)") && !stderr.contains("x\nfeat/y"),
            "{branch:?}: the name must be printed escaped, got {stderr}"
        );
    }
    // A boundary: exactly 100 characters still passes.
    assert_eq!(check(&format!("feat/{}", "a".repeat(95))), 0);
}

#[test]
fn test_brn3_dependabot_exemption_needs_the_bot_author_and_same_repository() {
    let bot = "dependabot[bot]";
    let b = "dependabot/github_actions/actions-4430c5f07e";
    assert_eq!(
        code(&["--author", bot, "--cross-repo", "false", "--", b]),
        0
    );
    assert_eq!(
        code(&["--author", bot, "--", b]),
        0,
        "same repository is the default"
    );
    assert_eq!(
        code(&["--author", bot, "--cross-repo", "true", "--", b]),
        1,
        "fork"
    );
    assert_eq!(code(&["--author", "someone", "--", b]), 1, "human author");
    assert_eq!(code(&["--", b]), 1, "no author (local use)");
    // The bot gets no other exemption.
    assert_eq!(code(&["--author", bot, "--", "ci/x"]), 1);
    // Usage errors.
    assert_eq!(code(&[]), 2);
    assert_eq!(code(&["--cross-repo", "maybe", "--", "feat/x"]), 2);
    assert_eq!(code(&["--bogus", "feat/x"]), 2);
    assert_eq!(code(&["feat/x", "fix/y"]), 2);
}

/// Parses `ALLOWED_PREFIXES=("a/" "b/")` and `ALLOWED_BRANCH_PREFIXES = ("a/", "b/")`.
fn quoted_items(text: &str, marker: &str) -> Vec<String> {
    let start = text
        .find(marker)
        .unwrap_or_else(|| panic!("missing {marker}"))
        + marker.len();
    let rest = &text[start..];
    let end = rest.find(')').expect("closing parenthesis");
    rest[..end]
        .split('"')
        .enumerate()
        .filter(|(i, _)| i % 2 == 1)
        .map(|(_, s)| s.to_string())
        .collect()
}

#[test]
fn test_brn4_script_and_sync_issue_list_the_same_prefixes() {
    let script = quoted_items(&read("scripts/check_branch_name.sh"), "ALLOWED_PREFIXES=(");
    let python = quoted_items(
        &read("scripts/sync_issue.py"),
        "ALLOWED_BRANCH_PREFIXES = (",
    );
    assert_eq!(script, ["feat/", "fix/", "test/", "chore/"]);
    assert_eq!(
        script, python,
        "scripts/check_branch_name.sh and sync_issue.py drifted"
    );
}

#[test]
fn test_brn5_ci_and_local_tools_call_the_check() {
    let wf = read(".github/workflows/pr-title.yml");
    assert!(
        wf.contains("name: \"PR Title (Conventional Commits)\""),
        "the job keeps the name of the existing required check"
    );
    assert!(
        wf.contains("/scripts/check_branch_name.sh"),
        "sparse checkout must include the script"
    );
    assert!(
        wf.contains("HEAD_REF: ${{ github.event.pull_request.head.ref }}"),
        "head.ref reaches the shell only through env:"
    );
    assert!(wf.contains("PR_AUTHOR: ${{ github.event.pull_request.user.login }}"));
    assert!(wf.contains("scripts/check_branch_name.sh --author \"$PR_AUTHOR\""));
    // No expression is expanded inside a run: block (script injection).
    let mut in_run = false;
    for line in wf.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("run: |") {
            in_run = true;
            continue;
        }
        if in_run && (trimmed.starts_with("- ") || trimmed.starts_with("env:")) {
            in_run = false;
        }
        assert!(
            !(in_run || trimmed.starts_with("run: ")) || !line.contains("${{"),
            "expression inside a run step: {line}"
        );
    }
    for rel in ["save.sh", "scripts/pr_loop.sh"] {
        assert!(
            read(rel).contains("./scripts/check_branch_name.sh -- \"$CURRENT_BRANCH\""),
            "{rel} must run the branch check"
        );
    }
    for rel in ["AGENTS.md", "CONTRIBUTING.md", "Docs/CI_CD_AND_SECURITY.md"] {
        let text = read(rel);
        assert!(
            text.contains("scripts/check_branch_name.sh"),
            "{rel} must name the check"
        );
        assert!(
            text.contains("dependabot/"),
            "{rel} must state the Dependabot exemption"
        );
    }
}
