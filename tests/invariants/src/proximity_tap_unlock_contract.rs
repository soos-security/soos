//! Tap to unlock with the paired phone (GitHub #684, epic #681; ADR 2026-12-19 "Proximity Tap
//! Unlock: Signed Challenge From the Paired Phone"; matrix PTU21–PTU23).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const ADR_TITLE: &str = "Proximity Tap Unlock: Signed Challenge From the Paired Phone";
const DOC: &str = "Docs/PROXIMITY_TAP_UNLOCK.md";
const DRIVER: &str = "crates/daemon/src/proximity/tap_unlock.rs";
const PURE: &str = "crates/proximity/src/tap.rs";

fn workspace_root() -> PathBuf {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set");
    Path::new(&manifest_dir)
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Source without `//` comment lines.
fn code(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The integer value of `pub const NAME: u64 = <value>;` in `text`.
fn const_u64(text: &str, name: &str) -> u64 {
    let start = text
        .find(&format!("pub const {name}: u64 = "))
        .unwrap_or_else(|| panic!("{name} is declared"));
    let rest = &text[start..];
    let value = rest
        .split('=')
        .nth(1)
        .and_then(|v| v.split(';').next())
        .expect("a value");
    value.trim().replace('_', "").parse().expect("an integer")
}

/// PTU21: the tap path's attempt interval equals the remote unlock interval of `soos-remote`
/// (one unlock budget per 2 s on either path).
#[test]
fn test_ptu21_rate_limit_matches_remote_unlock() {
    let pure = read(PURE);
    let remote = read("crates/remote/src/lib.rs");
    assert_eq!(
        const_u64(&pure, "MIN_TAP_ATTEMPT_INTERVAL_MS"),
        const_u64(&remote, "MIN_UNLOCK_INTERVAL_MS"),
        "the tap attempt interval follows the remote unlock interval"
    );
    assert!(const_u64(&pure, "TAP_LOCKOUT_MS") >= 60_000);
}

/// PTU22: the daemon driver only ever unlocks through the bounded `TapSessions::unlock` (logind
/// `UnlockSession`, never `SetLockedHint`, never a lock call), every BlueZ and logind call is
/// bounded, the nonce comes from `getrandom`, the driver is built only through `from_settings`
/// (off by default), and no PAM crate links any of it.
#[test]
fn test_ptu22_driver_shape() {
    let driver = code(&read(DRIVER));
    for forbidden in [
        "SetLockedHint",
        ".lock_session(",
        "request_lock(",
        "lock_seat_sessions(",
        "\"LockSession\"",
        "unwrap()",
        "expect(",
    ] {
        assert!(!driver.contains(forbidden), "{DRIVER}: `{forbidden}`");
    }
    let unlocks: Vec<_> = driver.match_indices("self.sessions.unlock(").collect();
    assert_eq!(unlocks.len(), 1, "one unlock call site");
    for call in [
        "self.sessions.seat_lock()",
        "self.sessions.unlock(",
        "self.transport.read_answer(",
        "self.transport.write_challenge(",
    ] {
        let at = driver.find(call).unwrap_or_else(|| panic!("{call}"));
        let before = &driver[at.saturating_sub(120)..at];
        assert!(before.contains("bounded("), "{call} is bounded");
    }
    assert!(driver.contains("getrandom::fill"));
    assert!(driver.contains("if !settings.tap_unlock {\n            return None;"));

    let main = code(&read("crates/daemon/src/main.rs"));
    assert!(main.contains("TapUnlockDriver::from_settings("));
    assert!(!main.contains("TapUnlockDriver::new("));
    let config = read("crates/daemon/src/config.rs");
    assert!(config.contains("tap_unlock: false,"), "off by default");

    let pam = read("crates/pam/Cargo.toml");
    assert!(!pam.contains("soos-proximity") && !pam.contains("p256"));
}

/// PTU23: the phone contract, the relay residual and the open owner questions are documented;
/// ADR, docs index, matrix rows and walkthrough exist.
#[test]
fn test_ptu23_docs_adr_matrix_walkthrough() {
    let doc = read(DOC);
    for needle in [
        "tap_unlock",
        "tap_unlock_user",
        "Which session is unlocked",
        "account guard",
        "off by default",
        "relay",
        "56db3068-b0d3-4b45-96b9-1d28c70d815e",
        "abb16876-2c5a-4de4-a08e-e292901e3b3e",
        "SOOSPR",
        "207",
        "UnlockSession",
        "lost mode",
        "key_only",
        "#735",
        ADR_TITLE,
    ] {
        assert!(doc.contains(needle), "{DOC} must cover `{needle}`");
    }
    assert!(read("Docs/README.md").contains("PROXIMITY_TAP_UNLOCK.md"));
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the tap unlock ADR");
    for needle in [
        "#684",
        "relay",
        "off by default",
        "questions 2 and 3",
        "#735",
        "#876",
        "activity notice",
        "UnlockSession",
        "tap_unlock_user",
        "AccountGuard",
        "withdrawn",
    ] {
        assert!(
            adr.contains(needle),
            "the tap unlock ADR must cover `{needle}`"
        );
    }
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=28 {
        assert!(
            matrix.contains(&format!("| PTU{row} |")),
            "AI/VERIFICATION_MATRIX.md has row PTU{row}"
        );
    }
    assert!(workspace_root()
        .join("AI/walkthroughs/459_proximity_tap_unlock.md")
        .is_file());
}
