//! Presence faillock guard and the daemon unit's private mounts (GitHub #642, matrix PTV3).
//!
//! `SystemAccountGuard` refuses a faillock tally directory under a path the daemon unit
//! privatises, because the daemon would read an empty private copy. The prefix list in
//! `crates/daemon/src/presence/account.rs` must cover every path `PrivateTmp=yes` and
//! `ProtectHome=yes` hide in `packaging/soos-daemon.service`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contract tests utilize direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

fn read(rel: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf();
    fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

#[test]
fn test_ptv3_private_mount_prefixes_match_the_unit() {
    let unit = read("packaging/soos-daemon.service");
    let source = read("crates/daemon/src/presence/account.rs");
    let start = source
        .find("pub const PRIVATE_MOUNT_PREFIXES")
        .expect("PRIVATE_MOUNT_PREFIXES");
    // The type `[&str; N]` holds a `;`: the declaration ends at `];`.
    let decl = &source[start..start + source[start..].find("];").expect("end of const")];
    let mut required: Vec<&str> = Vec::new();
    if unit.lines().any(|l| l.trim() == "PrivateTmp=yes") {
        required.extend(["\"/tmp\"", "\"/var/tmp\""]);
    }
    if unit.lines().any(|l| l.trim() == "ProtectHome=yes") {
        required.extend(["\"/home\"", "\"/root\"", "\"/run/user\""]);
    }
    assert!(
        !required.is_empty(),
        "the unit privatises /tmp and /home today"
    );
    for prefix in required {
        assert!(
            decl.contains(prefix),
            "PRIVATE_MOUNT_PREFIXES must list {prefix}"
        );
    }
    // The daemon binary never relaxes the list (the hook is for test fixtures only).
    let main = read("crates/daemon/src/main.rs");
    assert!(!main.contains("with_private_mount_prefixes"));
}
