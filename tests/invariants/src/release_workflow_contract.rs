//! Release flow decisions (GitHub #716, slice 2 of #361, matrix RLW1).
//!
//! ADR 2026-12-09 "Release Versioning, Changelog, SSH Release Signing and a Draft-Only Tag
//! Workflow" and `Docs/RELEASING.md` section 2 fix how a release is versioned, described,
//! signed and published. PR 2 and PR 3 of #716 add the tests of the script and the workflow.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contract tests utilize direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const ADR_TITLE: &str =
    "Release Versioning, Changelog, SSH Release Signing and a Draft-Only Tag Workflow";

fn read(rel: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf();
    fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

#[test]
fn test_rlw1_adr_and_releasing_doc_record_the_release_flow() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE))
        .unwrap_or_else(|| panic!("ADR \"{ADR_TITLE}\""));
    for needle in [
        "#716",
        "#361",
        "Release Dry Run Publishes Nothing",
        "Semantic Versioning 2.0.0",
        "`0.1.0`",
        "#296",
        "CHANGELOG.md",
        "scripts/release_notes.sh",
        "chore(release): v<version>",
        "packaging/release_signers",
        "allowed_signers",
        "ssh-keygen -Y sign -n file",
        "git verify-tag",
        "never in the repository, CI secrets",
        ".github/workflows/release.yml",
        "--draft --verify-tag",
        "`contents: write`",
        "ancestor of `origin/main`",
        "OpenPGP",
        "Rejected",
    ] {
        assert!(adr.contains(needle), "the ADR must mention `{needle}`");
    }

    let doc = read("Docs/RELEASING.md");
    for needle in [
        "## 2. Release Flow",
        "### 2.1 Versioning",
        "### 2.2 Changelog",
        "### 2.3 Release pull request",
        "### 2.4 Release signing key",
        "### 2.5 Tag workflow",
        "### 2.6 Steps for one release",
        "## 3. Owner-only Checklist",
        "`0.1.0`",
        "chore/release-v<version>",
        "soos-release namespaces=\"git,file\"",
        "gpg.ssh.allowedSignersFile=packaging/release_signers",
        "ssh-keygen -Y verify",
        "**draft**",
        "a non-draft release created by CI",
    ] {
        assert!(
            doc.contains(needle),
            "Docs/RELEASING.md must contain `{needle}`"
        );
    }
}
