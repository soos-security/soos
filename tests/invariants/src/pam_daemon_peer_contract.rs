//! The PAM client authenticates the daemon end of the socket with `SO_PEERCRED` before it
//! sends anything or trusts a verdict (GitHub #731, follow-up of #513 / review finding
//! DIPCB-01; ADR 2026-12-11 "PAM Client Authenticates the Daemon End With `SO_PEERCRED`";
//! matrix DPK8-DPK11).
//!
//! The behaviour is tested in `crates/pam/tests/daemon_peer_cred_tests.rs` (DPK1-DPK7).
//! This contract guards what those tests cannot see:
//!
//! - DPK8: the check runs in both client exchanges, before the first write, and before the
//!   request nonce is drawn;
//! - DPK9: the test-only `test-daemon-uid` feature (PAM argument `daemon_uid=`) is opt-in,
//!   pulls nothing, is parsed only under `#[cfg(feature = "test-daemon-uid")]`, and no
//!   packaging, install, Docker, distribution or CI build file names it;
//! - DPK10: the expected UID defaults to root;
//! - DPK11: the documents and the ADR record the rule.
//!
//! std only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

const IPC: &str = "crates/pam/src/ipc.rs";
const CONFIG: &str = "crates/pam/src/config.rs";
const PAM_MANIFEST: &str = "crates/pam/Cargo.toml";
const FEATURE: &str = "test-daemon-uid";
const CHECK_CALL: &str = "verify_daemon_peer(&stream, config.daemon_uid)?;";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    let path = workspace_root().join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("Cannot read {}: {e}", path.display()))
}

/// Body of `fn <name>` in `text`, up to the next top-level `\n}\n`.
fn fn_body<'a>(text: &'a str, signature: &str) -> &'a str {
    let start = text
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` must exist"));
    let rest = &text[start..];
    let end = rest.find("\n}\n").expect("function end");
    &rest[..end]
}

/// Every regular file under `dir`, recursively (missing directories yield nothing).
fn all_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            all_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

/// DPK8: both client exchanges check the daemon end right after connecting, before any
/// write (and, for `Auth`, before the nonce is drawn).
#[test]
fn test_dpk8_both_exchanges_check_the_daemon_end_before_writing() {
    let ipc = read(IPC);
    for signature in [
        // GitHub #817 PR 3: the body of the `Auth` exchange moved from
        // `authenticate_before_with_progress` (now a wrapper) to
        // `authenticate_before_with_conversation`, which also runs the security key relay.
        "pub fn authenticate_before_with_conversation",
        "pub fn notify_event",
    ] {
        let body = fn_body(&ipc, signature);
        let connect = body
            .find("connect_with_timeout(")
            .unwrap_or_else(|| panic!("{signature} must connect"));
        let check = body
            .find(CHECK_CALL)
            .unwrap_or_else(|| panic!("{signature} must call `{CHECK_CALL}`"));
        let write = body
            .find("write_all_before_deadline(")
            .unwrap_or_else(|| panic!("{signature} must write"));
        assert!(
            connect < check && check < write,
            "{signature}: the SO_PEERCRED check must run after connect and before any write"
        );
        assert_eq!(
            body.matches(CHECK_CALL).count(),
            1,
            "{signature}: exactly one daemon-end check"
        );
        if let Some(nonce) = body.find("fill_random_nonblocking(") {
            assert!(
                check < nonce,
                "{signature}: check before the nonce is drawn"
            );
        }
    }
    let verify = fn_body(&ipc, "pub fn verify_daemon_peer");
    assert!(
        verify.contains("Ok(uid) if uid == expected_uid => Ok(())"),
        "only the expected UID is accepted"
    );
    let peer = fn_body(&ipc, "pub fn daemon_peer_uid");
    assert!(
        peer.contains("libc::SO_PEERCRED"),
        "the UID comes from SO_PEERCRED"
    );
}

/// DPK9: the test-only feature is opt-in, parsed only under its `cfg`, and never named by
/// a build, packaging, install, Docker, distribution or CI file.
#[test]
fn test_dpk9_test_daemon_uid_feature_is_opt_in_and_never_packaged() {
    let manifest = read(PAM_MANIFEST);
    let declared: Vec<&str> = manifest
        .lines()
        .filter(|l| !l.trim_start().starts_with('#') && l.contains(FEATURE))
        .collect();
    assert_eq!(
        declared,
        vec!["test-daemon-uid = []"],
        "the feature must be declared once and pull nothing"
    );
    let defaults: Vec<&str> = manifest
        .lines()
        .filter(|l| l.trim_start().starts_with("default"))
        .collect();
    assert!(
        defaults.iter().all(|l| !l.contains(FEATURE)),
        "SECURITY VIOLATION: {FEATURE} must never be a default feature: {defaults:?}"
    );

    let config = read(CONFIG);
    assert_eq!(
        config.matches("\"daemon_uid=\"").count(),
        1,
        "`daemon_uid=` must be parsed in exactly one place"
    );
    let parser = fn_body(&config, "fn apply_test_daemon_uid_arg");
    assert!(
        parser.contains("\"daemon_uid=\""),
        "the first `apply_test_daemon_uid_arg` must be the parser"
    );
    let before = &config[..config.find("fn apply_test_daemon_uid_arg").expect("parser")];
    assert!(
        before
            .trim_end()
            .rsplit('\n')
            .take(4)
            .any(|l| l.trim() == "#[cfg(feature = \"test-daemon-uid\")]"),
        "the `daemon_uid=` parser must be compiled only with the {FEATURE} feature"
    );
    let production = fn_body(
        &config[config
            .find("#[cfg(not(feature = \"test-daemon-uid\"))]")
            .expect("stub")..],
        "fn apply_test_daemon_uid_arg",
    );
    assert!(
        production.trim_end().ends_with("false"),
        "production builds must not consume `daemon_uid=`"
    );

    let root = workspace_root();
    let mut files = Vec::new();
    for dir in [
        "scripts",
        "packaging",
        "tests/docker",
        "tests/distro",
        ".github",
    ] {
        all_files(&root.join(dir), &mut files);
    }
    for top in [
        "Dockerfile",
        "save.sh",
        "run_tests.sh",
        "deny.toml",
        "Cargo.toml",
    ] {
        let path = root.join(top);
        if path.is_file() {
            files.push(path);
        }
    }
    assert!(files.len() > 20, "the scan must see the build files");
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        assert!(
            !text.contains(FEATURE) && !text.contains("daemon_uid="),
            "SECURITY VIOLATION: {} must never enable the {FEATURE} feature",
            path.display()
        );
    }
}

/// DPK10: the daemon is expected to run as root unless code says otherwise.
#[test]
fn test_dpk10_expected_daemon_uid_defaults_to_root() {
    let config = read(CONFIG);
    assert!(config.contains("pub const DAEMON_UID: u32 = 0;"));
    let default = fn_body(&config, "impl Default for PamConfig");
    assert!(default.contains("daemon_uid: DAEMON_UID,"));
}

/// DPK11: the PAM and IPC documents and the ADR record the rule.
#[test]
fn test_dpk11_docs_and_adr_record_the_daemon_end_check() {
    for doc in ["Docs/PAM_MODULE.md", "Docs/IPC_PROTOCOL.md"] {
        let text = read(doc);
        assert!(
            text.contains("SO_PEERCRED") && text.contains("#731"),
            "{doc} must document the daemon-end SO_PEERCRED check (GitHub #731)"
        );
        assert!(
            text.contains(FEATURE),
            "{doc} must name the test-only feature"
        );
    }
    let decisions = read("AI/DECISIONS.md");
    assert!(
        decisions.contains("PAM Client Authenticates the Daemon End With `SO_PEERCRED`"),
        "the ADR must exist"
    );
}
