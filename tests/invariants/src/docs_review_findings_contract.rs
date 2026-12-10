//! Documentation corrections of the 2026-11-10 security review (GitHub #495, #497, #546, #552,
//! #586, #604; matrix DRF1-DRF6). Each test pins the corrected wording so it cannot regress.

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

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// DRF1 (#495): the network lock gaps name the user-unit stop, the passwordless power-off and the
/// pkla rule that sorts before the soos rule (the packaged rule file really is `49-soos-...`).
#[test]
fn test_drf1_network_lock_lists_the_cheaper_offline_paths() {
    let doc = read("Docs/NETWORK_LOCK.md");
    for needle in [
        "systemctl --user stop soos-remote",
        "allow_active=yes",
        "49-polkit-pkla-compat.rules",
    ] {
        assert!(
            doc.contains(needle),
            "NETWORK_LOCK.md must mention {needle}"
        );
    }
    assert!(!doc.contains("powering the PC off are physical"));
    assert!(workspace_root()
        .join("packaging/polkit/49-soos-network-lock.rules")
        .is_file());
}

/// DRF2 (#497): `test-pam` is documented as a real authentication attempt, not a simulation.
#[test]
fn test_drf2_test_pam_is_described_as_a_real_attempt() {
    let readme = read("README.md");
    let line = readme
        .lines()
        .find(|l| l.contains("soos-admin test-pam"))
        .expect("README test-pam line");
    assert!(!line.to_lowercase().contains("simulat"), "{line}");
    assert!(line.contains("REAL"), "{line}");
    let args = read("crates/admin-cli/src/args.rs");
    assert!(!args.contains("Simulate a PAM authentication cycle"));
    assert!(args.contains("real authentication attempt"));
}

/// DRF3 (#546): the face path hands no secret to homed, ecryptfs or gnome-keyring.
#[test]
fn test_drf3_face_login_caveat_is_documented() {
    for rel in [
        "Docs/DISTRIBUTION_DEPLOYMENT.md",
        "packaging/pam/fedora/soos/README",
    ] {
        let t = read(rel);
        for needle in ["systemd-homed", "ecryptfs", "keyring"] {
            assert!(t.contains(needle), "{rel} must mention {needle}");
        }
        assert!(t.contains("#546"), "{rel} must cite #546");
    }
}

/// DRF4 (#552): the GUI doc admits that egui and GPU copies of face frames cannot be wiped.
#[test]
fn test_drf4_gui_doc_states_the_unwiped_texture_residual() {
    let doc = read("Docs/GUI_APPLICATION.md");
    assert!(doc.contains(
        "`ColorImage` buffers and the GPU textures holding face frames cannot be zeroized"
    ));
}

/// DRF5 (#586): the node name must be dedicated to the companion, in the doc and in setup.sh.
#[test]
fn test_drf5_node_name_must_be_dedicated() {
    let doc = read("Docs/REMOTE_COMPANION.md");
    assert!(doc.contains("Dedicate the Tailscale node name to the companion"));
    let setup = read("scripts/setup.sh");
    assert!(setup.contains("Dedicate this Tailscale node name to the companion"));
}

/// DRF6 (#604): section 2d states the offline-phone residual instead of promising summed counts.
#[test]
fn test_drf6_push_summary_residual_is_accepted_and_stated() {
    let doc = read("Docs/REMOTE_COMPANION.md");
    assert!(!doc.contains("so the counts you receive add up even when no new attempt follows"));
    assert!(doc.contains("an offline phone receives only the newest summary"));
    assert!(doc.contains("Accepted residual (GitHub #604"));
}
