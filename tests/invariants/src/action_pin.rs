//! Shared rule for the SHA pin of a GitHub Action (ADR 2026-12-12 "CI Wall Time", amendment
//! "Dependabot-Safe Action Pins", GitHub #843).
//!
//! The CI contracts used to hard-code one commit SHA per action, so every correct Dependabot bump
//! of an action failed the invariant suite. They now ask this module for the pin: every
//! non-comment `uses: <action>@...` line of every workflow in `.github/workflows/` must be
//! exactly `uses: <action>@<40 lowercase hex> # vX.Y.Z` (full commit SHA, exact three-part version
//! comment, nothing else on the line) and all of them must be the same line, so one action has
//! one pin across the repository. A tag or branch reference, a short SHA, a missing or inexact
//! version comment, or two different pins of one action all fail.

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

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

/// `vX.Y.Z` with three non-empty numeric parts.
fn is_exact_version_comment(text: &str) -> bool {
    let Some(version) = text.strip_prefix('v') else {
        return false;
    };
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// Whether `line` (trimmed, optional leading `- `) is exactly
/// `uses: <action>@<40 lowercase hex> # vX.Y.Z`.
pub(crate) fn is_pinned_uses_line(line: &str, action: &str) -> bool {
    let line = line.trim();
    let line = line.strip_prefix("- ").unwrap_or(line);
    let Some(rest) = line.strip_prefix(&format!("uses: {action}@")) else {
        return false;
    };
    let Some((sha, version)) = rest.split_once(" # ") else {
        return false;
    };
    sha.len() == 40
        && sha
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        && is_exact_version_comment(version)
}

/// The single pin line `uses: <action>@<sha> # vX.Y.Z` of `action` across every workflow, or a
/// panic naming the offending line. At least one use must exist.
pub(crate) fn action_pin(action: &str) -> String {
    let dir = workspace_root().join(".github/workflows");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|e| e.expect("workflow entry").path())
        .filter(|p| {
            p.extension()
                .is_some_and(|ext| ext == "yml" || ext == "yaml")
        })
        .collect();
    files.sort();
    let needle = format!("{action}@");
    let mut pin: Option<String> = None;
    for file in &files {
        let text =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for line in text.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') || !trimmed.contains("uses:") || !line.contains(&needle) {
                continue;
            }
            assert!(
                is_pinned_uses_line(line, action),
                "{}: `{action}` must be pinned as `uses: {action}@<40-hex SHA> # vX.Y.Z`: {line}",
                file.display()
            );
            let trimmed = trimmed.strip_prefix("- ").unwrap_or(trimmed).to_string();
            match &pin {
                None => pin = Some(trimmed),
                Some(first) => assert_eq!(
                    first,
                    &trimmed,
                    "{}: one pin per action across every workflow",
                    file.display()
                ),
            }
        }
    }
    pin.unwrap_or_else(|| panic!("no workflow uses `{action}`"))
}

#[test]
fn test_action_pin_rule_accepts_a_full_sha_pin_and_refuses_the_rest() {
    let sha = "43dc658ea8a4fa76c68a84c0acd17c34169b6e2a";
    let action = "taiki-e/install-action";
    assert!(is_pinned_uses_line(
        &format!("        uses: {action}@{sha} # v2.90.12"),
        action
    ));
    assert!(is_pinned_uses_line(
        &format!("      - uses: {action}@{sha} # v2.90.16"),
        action
    ));
    for bad in [
        format!("uses: {action}@v2"),
        format!("uses: {action}@v2.90.12"),
        format!("uses: {action}@{sha}"),
        format!("uses: {action}@{sha} # v2"),
        format!("uses: {action}@{sha} # v2.90"),
        format!("uses: {action}@{sha} # 2.90.12"),
        format!("uses: {action}@{sha} # v2.90.12-rc1"),
        format!("uses: {action}@{} # v2.90.12", &sha[..39]),
        format!("uses: {action}@{}0 # v2.90.12", sha),
        format!("uses: {action}@{} # v2.90.12", sha.to_uppercase()),
        format!("uses: {action}@{sha} # v2.90.12 trailing"),
        format!("uses: other/{action}@{sha} # v2.90.12"),
    ] {
        assert!(!is_pinned_uses_line(&bad, action), "must refuse: {bad}");
    }
}

#[test]
fn test_every_hard_pinned_ci_action_has_one_full_sha_pin() {
    for action in [
        "actions/checkout",
        "actions/cache/restore",
        "actions/cache/save",
        "docker/setup-buildx-action",
        "docker/build-push-action",
        "taiki-e/install-action",
    ] {
        let pin = action_pin(action);
        assert!(is_pinned_uses_line(&pin, action), "{pin}");
    }
}

/// Dependabot titles stay within the 72-character PR title limit: no group (a group with one
/// update is titled `bump <dep> from X to Y in the <group> group`, 82 characters for #843) and no
/// `(deps)` scope; each ecosystem keeps its Conventional prefix and its 7-day cooldown. The
/// longest title an ungrouped bump can get today fits in 72 characters: any workflow action with
/// versions as wide as `999.999.999`, and `@playwright/test` with `1.999.99` versions.
#[test]
fn test_dependabot_titles_fit_the_pr_title_limit() {
    let config = fs::read_to_string(workspace_root().join(".github/dependabot.yml"))
        .expect("read .github/dependabot.yml");
    let code: Vec<&str> = config
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect();
    for forbidden in ["groups:", "include: scope", "include: \"scope\""] {
        assert!(
            !code.iter().any(|l| l.contains(forbidden)),
            "dependabot.yml must not set `{forbidden}` (title length)"
        );
    }
    let ecosystems: Vec<usize> = code
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_start().starts_with("- package-ecosystem:"))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(ecosystems.len(), 2, "github-actions and npm only");
    for (n, &start) in ecosystems.iter().enumerate() {
        let end = ecosystems.get(n + 1).copied().unwrap_or(code.len());
        let block = code[start..end].join("\n");
        let prefix = if block.contains("package-ecosystem: github-actions") {
            "prefix: \"ci\""
        } else {
            assert!(block.contains("package-ecosystem: npm"), "{block}");
            "prefix: \"test\""
        };
        assert!(block.contains(prefix), "{prefix}:\n{block}");
        assert!(block.contains("default-days: 7"), "cooldown:\n{block}");
    }

    let dir = workspace_root().join(".github/workflows");
    let mut actions: Vec<String> = Vec::new();
    for entry in fs::read_dir(&dir).expect("workflows") {
        let text = fs::read_to_string(entry.expect("entry").path()).expect("workflow");
        for line in text.lines() {
            let line = line.trim();
            let line = line.strip_prefix("- ").unwrap_or(line);
            if let Some((name, _)) = line.strip_prefix("uses: ").and_then(|r| r.split_once('@')) {
                // Dependabot names an action by its repository (`actions/cache`, not
                // `actions/cache/restore`).
                let repo: Vec<&str> = name.split('/').take(2).collect();
                actions.push(repo.join("/"));
            }
        }
    }
    assert!(actions.len() >= 9, "workflow actions found: {actions:?}");
    for action in &actions {
        let title = format!("ci: bump {action} from 999.999.999 to 999.999.999");
        assert!(
            title.len() <= 72,
            "worst-case Dependabot title over 72 characters: {title}"
        );
    }
    let npm = "test: bump @playwright/test from 1.999.99 to 1.999.99 in /tests/browser";
    assert!(npm.len() <= 72, "a 1.x Playwright bump fits: {npm}");
}
