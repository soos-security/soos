//! Supply-chain and repository hygiene (security review 2026-11-10 batch 16, code part, GitHub
//! #493; spec AI/architect_spec_repo_hygiene.md; rows RH1, RH2, RH6, RH7, RH10): canonical
//! repository URLs, production registries pinned to the compiled model hashes, the secret scan
//! of the soos-remote state, and the ADR.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::remote_companion_contract::read;

const CANONICAL_OWNER: &str = "soos-security";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// Every `github.com/<owner>/soos…` reference of `text`, as `(owner, rest)`.
fn soos_repo_refs(text: &str) -> Vec<(String, String)> {
    let mut refs = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find("github.com/") {
        let after = &rest[pos + "github.com/".len()..];
        let owner: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let tail = &after[owner.len()..];
        if let Some(repo) = tail.strip_prefix('/') {
            let name: String = repo
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if name.eq_ignore_ascii_case("soos") {
                refs.push((owner.clone(), repo.chars().take(40).collect()));
            }
        }
        rest = after;
    }
    refs
}

/// RH1: no tracked file outside the historical `AI/` records (and `Cargo.lock`) points to a
/// `soos` repository of any owner other than the canonical organisation; the issue-sync script
/// targets the canonical repository (GitHub #617, SECR-01).
#[test]
fn test_rh1_no_stale_repository_namespace() {
    let root = repo_root();
    let out = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(&root)
        .output()
        .expect("git ls-files");
    assert!(out.status.success(), "git ls-files failed");
    let mut stale = Vec::new();
    let mut canonical = 0usize;
    for rel in out.stdout.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let rel = String::from_utf8_lossy(rel).to_string();
        if rel.starts_with("AI/") || rel == "Cargo.lock" {
            continue;
        }
        let Ok(bytes) = std::fs::read(root.join(&rel)) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        for (owner, tail) in soos_repo_refs(&text) {
            if owner == CANONICAL_OWNER {
                canonical += 1;
            } else {
                stale.push(format!("{rel}: github.com/{owner}/{tail}"));
            }
        }
    }
    assert!(stale.is_empty(), "stale repository namespace: {stale:#?}");
    assert!(
        canonical >= 19,
        "the 19 corrected locations must point to {CANONICAL_OWNER}/soos (found {canonical})"
    );
    let sync = read("scripts/sync_issue.py");
    assert!(
        sync.lines()
            .any(|l| l.trim() == format!("REPO = \"{CANONICAL_OWNER}/soos\"")),
        "scripts/sync_issue.py must target {CANONICAL_OWNER}/soos"
    );
    let cargo = read("Cargo.toml");
    assert!(cargo.contains(&format!(
        "repository = \"https://github.com/{CANONICAL_OWNER}/soos\""
    )));
}

/// RH2: the daemon, `soos-enroll` and `soos-gui` check their loaded manifest against the
/// compiled model hashes right after `ModelRegistry::new` and before any model read
/// (`verify_integrity`) (GitHub #555, INFR-03); the compiled list embeds the repository
/// manifest and pins the opt-in member without reading the opt-in file (PVA2).
#[test]
fn test_rh2_production_registries_use_the_compiled_model_hashes() {
    for rel in [
        "crates/daemon/src/pipeline.rs",
        "crates/enrollment-cli/src/service.rs",
        "crates/gui/src/main.rs",
    ] {
        let src = read(rel);
        let new = src
            .find("ModelRegistry::new(")
            .unwrap_or_else(|| panic!("{rel} builds a registry"));
        let pinned = src[new..]
            .find("registry.verify_pinned()?;")
            .map(|at| new + at)
            .unwrap_or_else(|| panic!("{rel} must call registry.verify_pinned()? after new"));
        let integrity = src[new..]
            .find("verify_integrity()")
            .map(|at| new + at)
            .unwrap_or_else(|| panic!("{rel} verifies the model bytes"));
        assert!(
            pinned < integrity,
            "{rel}: the pin check must run before any model read"
        );
        assert_eq!(
            src.matches("ModelRegistry::new(").count(),
            1,
            "{rel}: one production registry"
        );
    }
    let pinned = read("crates/inference-ort/src/pinned.rs");
    assert!(
        pinned.contains("include_str!(\"../../../models/manifest.toml\")"),
        "pinned.rs must embed models/manifest.toml"
    );
    assert!(
        pinned.contains("\"minifasnet_v1se_pad\""),
        "pinned.rs must pin the opt-in PAD member"
    );
}

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .expect("git");
    assert!(st.success(), "git {args:?}");
}

/// A fresh repository holding a copy of `scripts/secret_scan.sh`, one file `rel` with
/// `content` staged; returns the scan result.
fn scan_staged(tag: &str, rel: &str, content: &str) -> Output {
    let dir = std::env::temp_dir().join(format!("soos_rh_scan_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    git(&dir, &["init", "-q"]);
    let script = dir.join("secret_scan.sh");
    std::fs::copy(repo_root().join("scripts/secret_scan.sh"), &script).expect("copy scan");
    let file = dir.join(rel);
    std::fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
    std::fs::write(&file, content).expect("write");
    git(&dir, &["add", "--", rel]);
    let out = Command::new("bash")
        .arg(&script)
        .arg("--staged")
        .current_dir(&dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("run secret_scan.sh");
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// RH6: `secret_scan.sh --staged` blocks every soos-remote state file name, a VAPID private
/// key field and a Tailscale auth key, and still lets the tracked companion configuration
/// fixtures through (GitHub #506, CISC-03; fixture caveat of SECR-02). The secret-shaped
/// strings are assembled at run time so this file does not trip the scan.
#[test]
fn test_rh6_secret_scan_blocks_companion_secret_shapes() {
    for (index, name) in [
        "remote-push.json",
        "remote-passkeys.json",
        "remote-passkeys-seen.json",
        "remote-alerts.json",
        "remote-network.json",
        "enroll-code",
    ]
    .iter()
    .enumerate()
    {
        let out = scan_staged(
            &format!("name{index}"),
            &format!("tests/fixtures/{name}"),
            "{}\n",
        );
        assert_eq!(
            out.status.code(),
            Some(1),
            "{name} must be blocked: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    // A real-shaped value (43 base64url characters); a placeholder such as the one documented
    // in the web-push spec must not match (history scans stay green).
    let vapid = format!(
        "{{\"version\":1,\"{}_private_key\": \"{}\"}}\n",
        "vapid",
        "Ab9_-".repeat(8) + "xyz"
    );
    let placeholder = format!("{{\"{}_private_key\":\"<43 chars b64url>\"}}\n", "vapid");
    let out = scan_staged("placeholder", "Docs/notes.txt", &placeholder);
    assert_eq!(
        out.status.code(),
        Some(0),
        "a documented placeholder is not key material: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ts = format!("TS_AUTHKEY={}-auth-{}\n", "tskey", "kAbCdEf12345CNTRL");
    for (tag, content, label) in [
        ("vapid", vapid.as_str(), "VAPID private key"),
        ("tskey", ts.as_str(), "Tailscale auth key"),
    ] {
        let out = scan_staged(tag, "Docs/notes.txt", content);
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        assert_eq!(out.status.code(), Some(1), "{label} must be blocked: {err}");
        assert!(
            err.contains(label),
            "the finding must be named {label}: {err}"
        );
    }
    let fixture = read("tests/fixtures/setup/remote.toml");
    let out = scan_staged("fixture", "tests/fixtures/setup/remote.toml", &fixture);
    assert_eq!(
        out.status.code(),
        Some(0),
        "the tracked remote.toml fixture must pass: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// RH7: `.gitignore` keeps the soos-remote state files out of `git add` (save.sh stages new
/// files under the source trees).
#[test]
fn test_rh7_gitignore_covers_companion_state_files() {
    let ignore = read(".gitignore");
    for name in [
        "remote-push.json",
        "remote-passkeys.json",
        "remote-passkeys-seen.json",
        "remote-alerts.json",
        "remote-network.json",
        "enroll-code",
    ] {
        assert!(
            ignore.lines().any(|l| l.trim() == name),
            ".gitignore must cover {name}"
        );
    }
    assert!(
        !ignore.lines().any(|l| l.trim() == "remote.toml"),
        ".gitignore must not hide the tracked remote.toml fixtures"
    );
}

/// RH10: the ADR records the owner decision, the delivered items and the deferred ones.
#[test]
fn test_rh10_adr_records_scope_and_deferrals() {
    let adr = read("AI/DECISIONS.md");
    let entry = adr
        .lines()
        .find(|l| l.contains("Supply-Chain and Repository Hygiene"))
        .expect("ADR entry for batch 16");
    for needle in [
        "#493",
        "owner decision of 2026-12-02",
        "verify_pinned",
        "RUSTC_WRAPPER",
        "secret_scan.sh",
        "Deferred",
        "required checks",
        "signed tags",
    ] {
        assert!(entry.contains(needle), "the ADR must mention {needle}");
    }
}
