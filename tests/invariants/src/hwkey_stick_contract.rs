//! Plain-stick I/O of the physical security key (GitHub #817 PR 4; ADR 2026-12-18 "Physical
//! Security Key Plain-Stick I/O"; matrix HWS10).
//!
//! A plain USB stick is a weak, copyable factor: it is accepted only with the face, only after a
//! rotation confirmed on the stick, and its pad file is read and written without following
//! links, on the enrolled filesystem only, without the daemon ever mounting anything.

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

const ADR_TITLE: &str = "Physical Security Key Plain-Stick I/O";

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

/// HWS10: the pure crate keeps its dependencies, wipes the pad and has no stick factor but the
/// committed one.
#[test]
fn test_hws10_pure_stick_factor_is_committed_only() {
    let pad = code("crates/hwkey/src/pad.rs");
    assert!(
        pad.contains("impl Drop for PadSecret"),
        "the pad is wiped on drop"
    );
    assert!(pad.contains("self.0.fill(0);"));
    let proof = pad
        .split("impl PadProof {")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("impl PadProof");
    assert!(!proof.contains("fn factor"), "a PadProof is never a factor");
    let committed = pad
        .split("impl CommittedStick {")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("impl CommittedStick");
    assert!(committed.contains("KeyFactor::plain_stick(&self.user)"));
    assert!(
        !pad.contains("#[derive(Debug, Clone, PartialEq, Eq)]\npub struct CommittedStick"),
        "a committed stick is not Clone"
    );
    let record = code("crates/hwkey/src/record.rs");
    assert_eq!(
        record.matches("pad::committed(").count(),
        1,
        "only commit_stick builds a committed stick"
    );
}

/// HWS10: the adapter's stick I/O never follows links, checks the device, bounds every read and
/// never mounts, logs or uses unsafe code.
#[test]
fn test_hws10_stick_io_is_bounded_and_never_mounts() {
    let stick = code("crates/hwkey-adapter/src/stick.rs");
    assert!(stick.matches("libc::O_NOFOLLOW").count() >= 3);
    assert!(stick.contains("StickIoError::WrongDevice"));
    // Review MINOR-1 of #817 PR 4: one pinned directory descriptor per operation, entry
    // operations relative to it, the pad checked with fstatat before it is opened.
    for call in [
        "struct PinnedDir",
        "fstatat(",
        "unlinkat(",
        "renameat(",
        "/proc/self/fd/",
    ] {
        assert!(stick.contains(call), "{call}");
    }
    assert!(!stick.contains("fs::remove_file(") && !stick.contains("fs::rename("));
    // Review MAJOR-1: the rotation lock is held across the three phases, and the commit
    // confirms only this attempt's rotation.
    let unlock = stick
        .split("pub fn unlock_with_stick<G>(")
        .nth(1)
        .expect("unlock_with_stick");
    let lock = unlock
        .find("store.stick_lock(&volume)")
        .expect("rotation lock");
    let read = unlock.find("mount.read_pad()").expect("pad read");
    assert!(lock < read, "locked before the pad is read");
    assert!(stick.contains("let _rotation = match store.stick_lock(request.volume) {"));
    for bound in [
        "MAX_MOUNTINFO_BYTES",
        "MAX_SYSFS_DEV_BYTES",
        "MAX_PAD_FILE_LEN",
    ] {
        assert!(stick.contains(bound), "{bound}");
    }
    assert!(stick.contains(".take("), "reads are bounded");
    assert!(stick.contains("Zeroizing"), "pad bytes are zeroized");
    for banned in [
        "libc::mount",
        "nix::mount",
        "\"mount\"",
        "Command::new",
        "unsafe ",
        "tracing",
        "println!",
        "eprintln!",
    ] {
        assert!(!stick.contains(banned), "`{banned}` in the stick module");
    }
    // The verification is persisted even when it refuses (a detected copy stays detected).
    assert!(stick.contains("store.update(|s| Ok(s.verify_stick(user, &presented, next)))"));
    let write = stick.find("mount.write_pad(&written)").expect("phase 2");
    let commit = stick
        .find("store.update(|s| Ok(s.commit_stick(&proof)))")
        .expect("phase 3");
    assert!(write < commit, "committed only after the write");
}

/// HWS10: the daemon takes the policy from `[hwkey] plain_stick`, refuses it outside
/// `key_and_face`, and runs the stick step only after a matched face.
#[test]
fn test_hws10_daemon_runs_the_stick_only_with_the_face() {
    let main = code("crates/daemon/src/main.rs");
    assert!(main.contains("config.hwkey.plain_stick,"));
    let config = code("crates/daemon/src/config.rs");
    assert!(config.contains(
        "if config.hwkey.plain_stick && config.hwkey.mode != soos_hwkey::KeyMode::KeyAndFace {"
    ));
    let unlock = code("crates/daemon/src/hwkey_unlock.rs");
    assert!(unlock.contains("if self.policy.plain_stick() && start.face == FaceOutcome::Matched {"));
    assert_eq!(unlock.matches("unlock_with_stick(").count(), 1);
}

/// HWS10: the docs, the ADR and the matrix record the plain stick and its warning.
#[test]
fn test_hws10_adr_docs_and_matrix() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE) && entry.starts_with("2026-12-18]"))
        .expect("AI/DECISIONS.md records the plain-stick ADR");
    for needle in [
        "#817",
        "O_NOFOLLOW",
        "st_dev",
        "never mounts anything",
        "with the face only",
        "CommittedStick",
        "plain_stick",
        "--accept-copy-risk",
        "compromised",
        "Test contract changes",
        "MAJOR-1",
        "no stronger than face only",
    ] {
        assert!(
            adr.contains(needle),
            "the plain-stick ADR must cover `{needle}`"
        );
    }
    let daemon = read("Docs/DAEMON.md");
    assert!(daemon.contains("| `plain_stick` | boolean | `false` |"));
    let adapter = read("Docs/HWKEY_ADAPTER_CRATE.md");
    for needle in [
        "enroll-stick",
        "--accept-copy-risk",
        ".soos-hwkey-pad",
        ADR_TITLE,
    ] {
        assert!(
            adapter.contains(needle),
            "Docs/HWKEY_ADAPTER_CRATE.md: `{needle}`"
        );
    }
    assert!(read("Docs/HWKEY_CRATE.md").contains("CommittedStick"));
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for id in 1..=10 {
        assert!(
            matrix.contains(&format!("| HWS{id} |")),
            "matrix row HWS{id}"
        );
    }
}
