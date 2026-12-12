//! Absence lock of the maximum security mode (GitHub #811; ADR 2026-12-12 "Presence Absence Lock
//! (Maximum Security Mode)"; matrix ABL8).
//!
//! - the watch (daemon step and pure core) names no unlock call and locks only through
//!   `PresenceLogind::request_lock`, which `ZbusLogind` implements with the existing
//!   `ZbusLogind::lock_session` (the single `"LockSession"` literal stays pinned by
//!   `presence_unlock_contract`);
//! - the off branch of the tick is the pre-#811 `NoLockedSession` skip;
//! - the watch logs the UID, the cause enum and counts only;
//! - the operator docs and the ADR cover the costs and the decisions.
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

const WATCH: &str = "crates/daemon/src/presence/worker/absence_lock.rs";
const CORE: &str = "crates/presence-core/src/absence_lock.rs";
const WORKER: &str = "crates/daemon/src/presence/worker.rs";
const LOGIND: &str = "crates/daemon/src/presence/logind.rs";
const ADR_TITLE: &str = "Presence Absence Lock (Maximum Security Mode)";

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

/// Source without `//` comment lines (doc comments included).
fn code(content: &str) -> String {
    content
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn test_abl8_watch_never_unlocks() {
    for rel in [WATCH, CORE] {
        let text = code(&read(rel));
        for forbidden in [
            "unlock_session",
            "UnlockSession",
            "\"Unlock\"",
            "request_unlock",
            "record_attempt",
            "record_veto",
            "begin_scan",
            "lock_state",
        ] {
            assert!(
                !text.contains(forbidden),
                "{rel}: the absence lock never unlocks or authenticates (`{forbidden}`)"
            );
        }
        assert!(
            !text.contains("\"LockSession\""),
            "{rel}: no logind literal"
        );
        assert!(!text.contains("unsafe"), "{rel}: no unsafe code");
    }
    let watch = code(&read(WATCH));
    assert_eq!(
        watch.matches(".request_lock(").count(),
        1,
        "one lock call site in the watch"
    );
    assert!(
        watch.contains("ABSENCE_LOCK_ACTION_TIMEOUT_MS"),
        "the lock action is bounded"
    );
    assert!(
        watch.contains("self.logind.session_state(id)"),
        "a fresh re-check precedes each lock"
    );
    // The production client locks through the dedicated, lock-only method.
    let logind = code(&read(LOGIND));
    let start = logind
        .find("async fn request_lock(&self, id: &SessionId)")
        .expect("ZbusLogind implements request_lock");
    let body = &logind[start..start + 200];
    assert!(body.contains("self.lock_session(id).await"), "{body}");
    // No other daemon-family source calls the lock path.
    for (rel, content) in crate::remote_companion_contract::daemon_family_rust_files() {
        if rel == WATCH || rel == LOGIND {
            continue;
        }
        assert!(
            !code(&content).contains("request_lock("),
            "{rel}: only the absence watch asks for request_lock"
        );
    }
}

#[test]
fn test_abl8_off_branch_is_the_previous_skip() {
    let worker = code(&read(WORKER));
    let empty = worker
        .find("if self.tracker.is_empty() {")
        .expect("the no-locked-session branch");
    let branch = &worker[empty..empty + 600];
    let watch = branch
        .find("if self.absence.is_some() {")
        .expect("the watch runs only with the mode on");
    let skip = branch
        .find("return self.skip(SkipReason::NoLockedSession);")
        .expect("off keeps the skip");
    assert!(watch < skip);
    assert!(worker.contains("self.absence = config.watch();"));
    // `main.rs` wires the configured mode.
    let main = code(&read("crates/daemon/src/main.rs"));
    assert!(main.contains(".with_absence_lock(config.presence_absence_lock)"));
}

#[test]
fn test_abl8_logs_carry_enums_only() {
    let watch = code(&read(WATCH));
    for line in watch.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("info!") || trimmed.starts_with("warn!") {
            continue;
        }
        assert!(
            !trimmed.starts_with("error!") && !trimmed.contains("tracing::error!"),
            "{WATCH}: no error-level line: {line}"
        );
    }
    for needle in ["cause = cause.as_str()", "sessions = asked"] {
        assert!(watch.contains(needle), "{WATCH} logs `{needle}`");
    }
    for forbidden in [
        "?sample",
        "?run",
        "%err",
        "?template",
        "user_name =",
        "?target",
    ] {
        assert!(
            !watch.contains(forbidden),
            "{WATCH} must not log `{forbidden}`"
        );
    }
}

/// `soos-admin` mirrors the delay bounds, the default and the key-typo rule (only soos-daemon may depend on
/// `soos-presence-core`, `crate_split_contract`).
#[test]
fn test_abl8_admin_mirror_matches_the_daemon_rules() {
    let core = code(&read(CORE));
    let admin = code(&read("crates/admin-cli/src/presence_mode.rs"));
    for (core_const, admin_const) in [
        ("MIN_ABSENCE_LOCK_DELAY_S", "ABSENCE_LOCK_MIN_DELAY_S"),
        ("MAX_ABSENCE_LOCK_DELAY_S", "ABSENCE_LOCK_MAX_DELAY_S"),
        (
            "DEFAULT_ABSENCE_LOCK_DELAY_S",
            "ABSENCE_LOCK_DEFAULT_DELAY_S",
        ),
    ] {
        let value = |text: &str, name: &str| -> String {
            let start = text
                .find(&format!("const {name}: u64 = "))
                .unwrap_or_else(|| panic!("`{name}` is defined"));
            let rest = &text[start..];
            let eq = rest.find("= ").unwrap() + 2;
            let end = rest.find(';').unwrap();
            rest[eq..end].trim().to_string()
        };
        assert_eq!(
            value(&core, core_const),
            value(&admin, admin_const),
            "{admin_const} mirrors {core_const}"
        );
    }
    let config = code(&read("crates/daemon/src/config.rs"));
    assert!(config.contains("const ABSENCE_LOCK_KEY_PREFIX: &str = \"abs\";"));
    assert!(config.contains("const ABSENCE_LOCK_KEY_STEM: &str = \"absen\";"));
    assert!(config.contains("to_ascii_lowercase()"));
    assert!(admin.contains("lower.starts_with(\"abs\") || lower.contains(\"absen\")"));
    assert!(admin.contains("to_ascii_lowercase()"));
}

#[test]
fn test_abl8_docs_and_adr() {
    let daemon = read("Docs/DAEMON.md");
    for needle in [
        "### 6.6 Absence Lock: the Maximum Security Mode (GitHub #811)",
        "`absence_lock`",
        "`absence_lock_delay_s`",
        "LED",
        "poor light",
        "battery",
        "presence.disable",
        "Absence Lock:",
        ADR_TITLE,
    ] {
        assert!(
            daemon.contains(needle),
            "Docs/DAEMON.md must cover `{needle}`"
        );
    }
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the absence lock ADR");
    for needle in [
        "#811",
        "byte-identical",
        "LockSession",
        "lid",
        "fail",
        "soos-admin status",
        "walk-away",
        "never retried",
    ] {
        assert!(adr.contains(needle), "the ADR must cover `{needle}`");
    }
}
