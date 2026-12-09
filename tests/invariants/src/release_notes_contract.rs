//! Release notes and changelog contract (GitHub #716 PR 2, matrix RLW2-RLW4).
//!
//! `scripts/release_notes.sh FROM-REF TO-REF` turns the Conventional Commit squash subjects of
//! `main` into a `CHANGELOG.md` section and suggests the next Semantic Versioning version
//! (ADR 2026-12-09 "Release Versioning, Changelog, SSH Release Signing and a Draft-Only Tag
//! Workflow" items (1) and (2)). The script is exercised on a scratch git repository built
//! under `target/`, never on the real history.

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

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .env("GIT_AUTHOR_DATE", "2026-12-01T10:00:00+00:00")
        .env("GIT_COMMITTER_DATE", "2026-12-01T10:00:00+00:00")
        .output()
        .expect("git must be available");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A scratch repository whose `[workspace.package] version` is `version`.
fn scratch_repo(tag: &str, version: &str) -> PathBuf {
    let dir = workspace_root()
        .join("target")
        .join("release_notes_contract")
        .join(format!("{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch repo");
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(
        dir.join("Cargo.toml"),
        format!("[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"{version}\"\nedition = \"2021\"\n"),
    )
    .unwrap();
    git(&dir, &["add", "Cargo.toml"]);
    git(&dir, &["commit", "-q", "-m", "Initial commit"]);
    dir
}

fn commit(repo: &Path, message: &str) {
    git(repo, &["commit", "-q", "--allow-empty", "-m", message]);
}

fn notes(repo: &Path, args: &[&str]) -> Output {
    Command::new("bash")
        .arg(workspace_root().join("scripts").join("release_notes.sh"))
        .args(args)
        .current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("bash must be available")
}

fn stdout_ok(repo: &Path, args: &[&str]) -> String {
    let out = notes(repo, args);
    assert_eq!(
        out.status.code(),
        Some(0),
        "release_notes.sh {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn suggest(repo: &Path, from: &str) -> String {
    stdout_ok(repo, &["--suggest", from, "main"])
        .trim()
        .to_string()
}

#[test]
fn test_rlw2_groups_links_and_is_byte_identical() {
    let repo = scratch_repo("groups", "0.1.0");
    commit(&repo, "fix(pam): keep the deadline (#10)");
    commit(&repo, "feat(remote): ring the PC (#11)");
    commit(&repo, "docs: explain the flow");
    commit(
        &repo,
        "ci(deps): bump the actions group with 2 updates (#12)",
    );
    commit(&repo, "feat(daemon)!: drop the old socket (#13)");
    commit(
        &repo,
        "refactor(store): new key layout\n\nBREAKING CHANGE: old stores must be migrated",
    );
    commit(&repo, "Revert \"feat(remote): ring the PC\" (#14)");
    commit(&repo, "random subject without a type");

    let first = stdout_ok(&repo, &["--date", "2026-12-09", "ROOT", "main"]);
    let second = stdout_ok(&repo, &["--date", "2026-12-09", "ROOT", "main"]);
    assert_eq!(first, second, "the same range must give the same bytes");

    let url = "https://github.com/soos-security/soos/pull";
    let expected = format!(
        "## [0.1.0] - 2026-12-09\n\
         \n### Breaking changes\n\n\
         - refactor(store): new key layout\n\
         - feat(daemon): drop the old socket ([#13]({url}/13))\n\
         \n### Features\n\n\
         - **remote**: ring the PC ([#11]({url}/11))\n\
         \n### Fixes\n\n\
         - **pam**: keep the deadline ([#10]({url}/10))\n\
         \n### Other changes\n\n\
         - random subject without a type\n\
         - Revert \"feat(remote): ring the PC\" ([#14]({url}/14))\n\
         - ci(deps): bump the actions group with 2 updates ([#12]({url}/12))\n\
         - docs: explain the flow\n\
         - Initial commit\n"
    );
    assert_eq!(first, expected);

    // The default date is the committer date of TO-REF (UTC), never the clock.
    let dated = stdout_ok(&repo, &["ROOT", "main"]);
    assert!(dated.starts_with("## [0.1.0] - 2026-12-01\n"), "{dated}");
    // `--date Unreleased` is the placeholder of an untagged section.
    let unreleased = stdout_ok(&repo, &["--date", "Unreleased", "ROOT", "main"]);
    assert!(
        unreleased.starts_with("## [0.1.0] - Unreleased\n"),
        "{unreleased}"
    );
    // An empty group is left out.
    let range = git(&repo, &["rev-parse", "main~1"]);
    let only_other = stdout_ok(&repo, &["--date", "2026-12-09", &range, "main"]);
    assert_eq!(
        only_other,
        "## [0.1.1] - 2026-12-09\n\n### Other changes\n\n- random subject without a type\n"
    );
}

#[test]
fn test_rlw2_suggests_the_next_semver_version() {
    // 0.x: a lone breaking change -> minor.
    let repo = scratch_repo("semver0bang", "0.4.2");
    git(&repo, &["tag", "v0.4.2"]);
    commit(&repo, "fix(pam)!: only breaking");
    assert_eq!(suggest(&repo, "v0.4.2"), "0.5.0");

    // 0.x: breaking or feat -> minor, anything else -> patch.
    let repo = scratch_repo("semver0", "0.4.2");
    git(&repo, &["tag", "v0.4.2"]);
    commit(&repo, "fix: one");
    assert_eq!(suggest(&repo, "v0.4.2"), "0.4.3");
    commit(&repo, "feat(gui): two");
    assert_eq!(suggest(&repo, "v0.4.2"), "0.5.0");
    commit(&repo, "fix(pam)!: three");
    assert_eq!(suggest(&repo, "v0.4.2"), "0.5.0");

    // From 1.0.0: breaking -> major, feat -> minor, anything else -> patch.
    let repo = scratch_repo("semver1", "1.2.3");
    git(&repo, &["tag", "v1.2.3"]);
    commit(&repo, "chore: one");
    assert_eq!(suggest(&repo, "v1.2.3"), "1.2.4");
    commit(&repo, "feat: two");
    assert_eq!(suggest(&repo, "v1.2.3"), "1.3.0");
    commit(
        &repo,
        "perf: three\n\nBREAKING-CHANGE: the cache format changed",
    );
    assert_eq!(suggest(&repo, "v1.2.3"), "2.0.0");

    // The first release suggests the [workspace.package] version of TO-REF.
    assert_eq!(suggest(&repo, "ROOT"), "1.2.3");
    // --version overrides the suggestion in the heading.
    let out = stdout_ok(
        &repo,
        &[
            "--version",
            "9.0.0",
            "--date",
            "2026-12-09",
            "v1.2.3",
            "main",
        ],
    );
    assert!(out.starts_with("## [9.0.0] - 2026-12-09\n"), "{out}");
}

#[test]
fn test_rlw2_refuses_bad_input() {
    let repo = scratch_repo("errors", "0.1.0");
    commit(&repo, "fix: one");
    git(&repo, &["tag", "v0.1.0"]);
    let code = |args: &[&str]| notes(&repo, args).status.code();
    assert_eq!(code(&["nope", "main"]), Some(1), "unknown FROM-REF");
    assert_eq!(code(&["ROOT", "nope"]), Some(1), "unknown TO-REF");
    assert_eq!(code(&["v0.1.0", "main"]), Some(1), "empty range");
    assert_eq!(
        code(&["main", "main~1"]),
        Some(1),
        "FROM-REF not an ancestor"
    );
    assert_eq!(code(&["--version", "1.0", "ROOT", "main"]), Some(1));
    assert_eq!(code(&["--version", "01.0.0", "ROOT", "main"]), Some(1));
    assert_eq!(code(&["--date", "09/12/2026", "ROOT", "main"]), Some(1));
    assert_eq!(code(&["ROOT"]), Some(2));
    assert_eq!(code(&["--bogus", "ROOT", "main"]), Some(2));
    assert_eq!(code(&["--help"]), Some(0));
}

#[test]
fn test_rlw2_reads_only_git_and_never_publishes() {
    let script = read("scripts/release_notes.sh");
    for forbidden in [
        "curl",
        "wget",
        "gh ",
        "git push",
        "git tag",
        "git fetch",
        "cargo",
    ] {
        assert!(
            !script
                .lines()
                .filter(|l| !l.trim_start().starts_with('#'))
                .any(|l| l.contains(forbidden)),
            "scripts/release_notes.sh must not run `{forbidden}`"
        );
    }
    assert!(script.contains("export LC_ALL=C"));
    assert!(script.contains("export TZ=UTC"));
    assert!(script.contains("--first-parent"));
}

/// `## [x.y.z] - YYYY-MM-DD` or `## [x.y.z] - Unreleased` headings of CHANGELOG.md, in order.
fn changelog_versions(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| l.strip_prefix("## ["))
        .map(|rest| {
            let (version, tail) = rest
                .split_once("] - ")
                .expect("`## [x.y.z] - DATE` heading");
            (version.to_string(), tail.to_string())
        })
        .collect()
}

fn workspace_version() -> String {
    let manifest = read("Cargo.toml");
    let section = manifest
        .split("[workspace.package]")
        .nth(1)
        .expect("[workspace.package]");
    let line = section
        .lines()
        .find(|l| l.trim_start().starts_with("version"))
        .expect("version line");
    line.split('"').nth(1).expect("quoted version").to_string()
}

#[test]
fn test_rlw3_changelog_newest_version_is_the_workspace_version() {
    let changelog = read("CHANGELOG.md");
    assert!(changelog.starts_with("# Changelog\n"));
    assert!(changelog.contains("scripts/release_notes.sh"));
    assert!(changelog.contains("Semantic Versioning"));
    let versions = changelog_versions(&changelog);
    assert!(
        !versions.is_empty(),
        "CHANGELOG.md needs at least one version section"
    );
    assert_eq!(
        versions[0].0,
        workspace_version(),
        "newest CHANGELOG.md section"
    );
    for (i, (version, date)) in versions.iter().enumerate() {
        let parts: Vec<&str> = version.split('.').collect();
        assert!(
            parts.len() == 3 && parts.iter().all(|p| p.parse::<u64>().is_ok()),
            "bad version {version}"
        );
        let is_date = date.len() == 10
            && date.chars().enumerate().all(|(j, c)| {
                if j == 4 || j == 7 {
                    c == '-'
                } else {
                    c.is_ascii_digit()
                }
            });
        assert!(
            is_date || (i == 0 && date == "Unreleased"),
            "section {version}: `{date}` (only the newest section may be Unreleased)"
        );
    }
}

#[test]
fn test_rlw4_release_versions_agree() {
    let version = workspace_version();
    let pkgbuild = read("packaging/arch/PKGBUILD");
    assert!(
        pkgbuild.lines().any(|l| l == format!("pkgver={version}")),
        "PKGBUILD pkgver must be {version}"
    );
    let spec = read("packaging/rpm/soos.spec");
    assert!(
        spec.lines().any(|l| l == format!("Version: {version}")),
        "soos.spec Version must be {version}"
    );
    let newest = changelog_versions(&read("CHANGELOG.md"));
    assert_eq!(newest[0].0, version);
    let releasing = read("Docs/RELEASING.md");
    assert!(releasing.contains("scripts/release_notes.sh --date"));
    assert!(
        !releasing.contains("(planned, PR 2)"),
        "section 2.2 is available now"
    );
}

#[test]
fn test_rlw2_hostile_subjects_stay_inert_and_footers_always_count() {
    let repo = scratch_repo("hostile", "1.0.0");
    git(&repo, &["tag", "v1.0.0"]);
    let hostile = "fix(x): `touch PWNED_A` $(touch PWNED_B) \"q\" 'q' \\ %s %H [l](u) (#7) (#8)";
    commit(&repo, hostile);
    let out = stdout_ok(&repo, &["--date", "2026-12-09", "v1.0.0", "main"]);
    let url = "https://github.com/soos-security/soos/pull";
    assert_eq!(
        out,
        format!(
            "## [1.0.1] - 2026-12-09\n\n### Fixes\n\n\
             - **x**: `touch PWNED_A` $(touch PWNED_B) \"q\" 'q' \\ %s %H [l](u) (#7) ([#8]({url}/8))\n"
        )
    );
    assert!(!repo.join("PWNED_A").exists() && !repo.join("PWNED_B").exists());

    // A breaking footer counts even when the subject is not a Conventional Commit, and an
    // indented or mid-line marker does not.
    commit(
        &repo,
        "Update everything\n\nBREAKING CHANGE: the config moved",
    );
    commit(
        &repo,
        "chore: note\n\n  BREAKING CHANGE: indented, not a footer",
    );
    let out = stdout_ok(&repo, &["--date", "2026-12-09", "v1.0.0", "main"]);
    assert!(
        out.contains("### Breaking changes\n\n- Update everything\n"),
        "{out}"
    );
    assert!(
        out.contains("### Other changes\n\n- chore: note\n"),
        "{out}"
    );
    assert_eq!(suggest(&repo, "v1.0.0"), "2.0.0");

    // A capitalised type is not a Conventional Commit type.
    let repo = scratch_repo("capital", "0.3.0");
    git(&repo, &["tag", "v0.3.0"]);
    commit(&repo, "Feat: capital type");
    assert_eq!(suggest(&repo, "v0.3.0"), "0.3.1");

    // FROM-REF given as a commit: its [workspace.package] version is the base.
    let base = git(&repo, &["rev-parse", "v0.3.0"]);
    assert_eq!(suggest(&repo, &base), "0.3.1");
}

#[test]
fn test_rlw2_missing_workspace_version_is_a_clean_failure() {
    let repo = scratch_repo("noversion", "0.1.0");
    git(&repo, &["rm", "-q", "Cargo.toml"]);
    commit(&repo, "chore: drop the manifest");
    let out = notes(&repo, &["ROOT", "main"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("[FAIL]") && !stderr.contains("fatal:"),
        "{stderr}"
    );
    // An explicit --version does not need the manifest.
    let out = stdout_ok(
        &repo,
        &["--version", "0.1.0", "--date", "2026-12-09", "ROOT", "main"],
    );
    assert!(out.starts_with("## [0.1.0] - 2026-12-09\n"), "{out}");
}

#[test]
fn test_rlw2_subject_replacements_keep_the_changelog_english() {
    let repo = scratch_repo("replace", "0.1.0");
    commit(&repo, "chore(ci): ajout du pipeline (#2)");
    commit(&repo, "fix: keep me");
    let sha = git(&repo, &["rev-parse", "main~1"]);
    let table = repo.join("subjects.tsv");
    fs::write(
        &table,
        format!("# comment\n\n{sha}\tchore(ci): add the pipeline (#2)\n"),
    )
    .unwrap();
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts").join("release_notes.sh"))
        .args(["--date", "2026-12-09", "ROOT", "main"])
        .current_dir(&repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("RELEASE_NOTES_SUBJECTS", &table)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains(
            "- chore(ci): add the pipeline ([#2](https://github.com/soos-security/soos/pull/2))\n"
        ),
        "{text}"
    );
    assert!(!text.contains("ajout"), "{text}");
    assert!(text.contains("- keep me"), "{text}");

    // A malformed table is refused rather than ignored.
    fs::write(&table, "not-a-sha\tsubject\n").unwrap();
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts").join("release_notes.sh"))
        .args(["ROOT", "main"])
        .current_dir(&repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("RELEASE_NOTES_SUBJECTS", &table)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));

    // The committed table covers the non-English subjects of the early history, and
    // CHANGELOG.md contains none of them.
    let committed = read("scripts/release_notes_subjects.tsv");
    for sha in [
        "bb1b79afa56f191c13e66e48b0676c6614311f8c",
        "45fb12c01671509dc67ec329affb837f555b379f",
        "6a191e9c12520e052aad279946ce62925670c383",
        "a5bad0227e0b2b6dcc01d2357efc289869bdfc58",
        "df38036986be51eb6d49093b336e0148d2308406",
        "83aaaa10b6c4ece4e5426186798bfae903868ac0",
    ] {
        assert!(
            committed.contains(&format!("{sha}\t")),
            "{sha} needs an English subject"
        );
    }
    let changelog = read("CHANGELOG.md");
    for french in [
        "ajout",
        "mise en place",
        "attente active",
        "declencheur",
        "harnais",
        "boucle",
        "revue",
    ] {
        assert!(
            !changelog.contains(french),
            "CHANGELOG.md must be English: `{french}`"
        );
    }
}
