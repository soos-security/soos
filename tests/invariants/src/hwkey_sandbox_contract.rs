//! Sandbox drop-ins and review follow-ups of the physical security key (GitHub #817 PR 5; ADR
//! 2026-12-18 "Physical Security Key Sandbox Drop-ins and Review Follow-ups"; matrix HWP7).
//!
//! The daemon unit keeps `DevicePolicy=closed` and `ProtectSystem=strict`; the key needs two
//! narrow drop-ins that setup installs only with the matching option. One hung plain stick holds
//! back only itself, the production locator checks the mount root, the PIN retries are read
//! again right before the PIN reaches the key, and a rotation is confirmed without its proof
//! only in tests.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const ADR_TITLE: &str = "Physical Security Key Sandbox Drop-ins and Review Follow-ups";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Code lines only (comment lines dropped).
fn code(rel: &str) -> String {
    read(rel)
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The directive lines of a unit file (comments and blank lines dropped).
fn directives(rel: &str) -> Vec<String> {
    read(rel)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// HWP7: each drop-in adds exactly one narrow directive and relaxes nothing else; the base
/// unit keeps `DevicePolicy=closed` and `ProtectSystem=strict` without any hidraw access.
#[test]
fn test_hwp7_drop_ins_are_narrow_and_the_unit_is_unchanged() {
    assert_eq!(
        directives("packaging/hwkey/hwkey-fido2.conf"),
        ["[Service]", "DeviceAllow=char-hidraw rw"]
    );
    assert_eq!(
        directives("packaging/hwkey/hwkey-stick.conf"),
        ["[Service]", "ReadWritePaths=-/run/media -/media"]
    );
    let unit = directives("packaging/soos-daemon.service");
    for kept in [
        "DevicePolicy=closed",
        "ProtectSystem=strict",
        "ProtectHome=yes",
    ] {
        assert!(unit.iter().any(|l| l == kept), "the unit keeps {kept}");
    }
    assert!(
        !unit
            .iter()
            .any(|l| l.contains("hidraw") || l.contains("/media")),
        "the base unit grants no key access"
    );
    for drop_in in ["hwkey-fido2.conf", "hwkey-stick.conf"] {
        let text = read(&format!("packaging/hwkey/{drop_in}"));
        assert!(text.contains("/etc/systemd/system/soos-daemon.service.d/50-soos-hwkey-"));
        assert!(text.contains(ADR_TITLE), "{drop_in} names its ADR");
    }
}

/// HWP7: one claim and one rotation lock per stick, located before it is claimed; no global
/// stick mutex is left in the daemon.
#[test]
fn test_hwp7_one_claim_per_stick() {
    let unlock = code("crates/daemon/src/hwkey_unlock.rs");
    assert!(!unlock.contains("try_lock_owned"), "no global stick mutex");
    assert!(unlock.contains("stick_busy: Arc<Mutex<HashSet<KeyId>>>,"));
    assert!(unlock.contains("StickClaim::take(&busy, key)"));
    assert!(unlock.contains("StickOutcome::Refused(StickRefusal::Busy) => {"));
    let stick = code("crates/hwkey-adapter/src/stick.rs");
    let body = stick
        .split("pub fn unlock_with_stick<G>(")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("unlock_with_stick");
    let locate = body.find("locator.locate(&volume)").expect("locate");
    let claim = body.find("claim(&key_id)").expect("claim");
    let lock = body.find("store.stick_lock(&volume)").expect("lock");
    let read = body.find("mount.read_pad()").expect("read");
    assert!(locate < claim && claim < lock && lock < read);
    let store = code("crates/hwkey-adapter/src/store_file.rs");
    assert!(store.contains("pub fn stick_lock(&self, volume: &VolumeId)"));
    assert!(store.contains("let name = stick_lock_name(volume);"));
    assert!(store.contains("format!(\"{STICK_LOCK_PREFIX}{}\", stick_lock_tag(volume))"));
}

/// HWP7: the production locator checks the mount root; the PIN retries are read twice; the
/// proof-less confirmation is compiled for tests only.
#[test]
fn test_hwp7_root_check_retries_and_test_support() {
    let stick = code("crates/hwkey-adapter/src/stick.rs");
    assert!(stick.contains(
        "Self::new(SYSTEM_BY_UUID, SYSTEM_SYS_BLOCK, SYSTEM_MOUNTINFO).with_mount_root_check()"
    ));
    assert!(stick.contains("pinned.check_mount_root(&metadata, mount.mount_id)?;"));
    assert!(stick.contains("MAX_FDINFO_BYTES"));
    let unlock = code("crates/daemon/src/hwkey_unlock.rs");
    assert_eq!(
        unlock
            .matches("read_pin_retries(deadline)? < KEY_MIN_PIN_RETRIES")
            .count(),
        2,
        "read at open and again right before the PIN reaches the key"
    );
    let token = unlock.find("key.relay_pin_token(").expect("token");
    let second = unlock
        .rfind("read_pin_retries(deadline)? < KEY_MIN_PIN_RETRIES")
        .expect("second read");
    assert!(second < token);
    let record = read("crates/hwkey/src/record.rs");
    assert!(record.contains(
        "#[cfg(any(test, feature = \"test-support\"))]\n    pub fn confirm_stick_written("
    ));
    let pad = read("crates/hwkey/src/pad.rs");
    assert!(
        pad.contains("#[cfg(any(test, feature = \"test-support\"))]\n    pub(crate) fn confirm(")
    );
}

/// HWP7: the ADR, the docs and the matrix record the follow-ups.
#[test]
fn test_hwp7_adr_docs_and_matrix() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE) && entry.starts_with("2026-12-18]"))
        .expect("AI/DECISIONS.md records the PR 5 ADR");
    for needle in [
        "#817 PR 5",
        "DevicePolicy=closed",
        "char-hidraw",
        "ReadWritePaths=-/run/media -/media",
        "NotMountRoot",
        "StickClaim",
        "test-support",
        "MINOR-1 of PR 3",
        "MINOR-2 of PR 3",
        "Test contract changes",
        "already fixed in PR 3",
    ] {
        assert!(adr.contains(needle), "the PR 5 ADR must cover `{needle}`");
    }
    let daemon = read("Docs/DAEMON.md");
    assert!(daemon.contains("review MINOR-2 of #817 PR 3"));
    assert!(daemon.contains("packaging/hwkey/hwkey-stick.conf"));
    let adapter = read("Docs/HWKEY_ADAPTER_CRATE.md");
    for needle in [
        "prune_stick_locks",
        "NotMountRoot",
        "Key Removal Lock:",
        "hwkey-fido2.conf",
    ] {
        assert!(
            adapter.contains(needle),
            "Docs/HWKEY_ADAPTER_CRATE.md: `{needle}`"
        );
    }
    assert!(read("Docs/HWKEY_CRATE.md").contains("test-support"));
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for id in 1..=8 {
        assert!(
            matrix.contains(&format!("| HWP{id} |")),
            "matrix row HWP{id}"
        );
    }
}
