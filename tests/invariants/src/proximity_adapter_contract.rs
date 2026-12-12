//! Static rules of the BlueZ proximity adapter seam and the pairing store in `soos-daemon`
//! (GitHub #682 second slice; ADR 2026-12-12 "BLE Proximity Token Foundation" item (5), ADR
//! 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store"; matrix PXY21).
//!
//! - the module is not wired into the daemon: no other daemon source names it, so the gate
//!   stays off and nothing in the unlock decision reads the proximity state;
//! - the production backend uses the pinned system bus address, never the environment;
//! - every adapter call of the monitor runs under the deadline helper;
//! - no log call site of the module names an address, an RSSI value, a key or a nonce;
//! - the store opens with `O_NOFOLLOW` and writes `0600` records in a `0700` directory.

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

const MODULE_DIR: &str = "crates/daemon/src/proximity";
const ADR_TITLE: &str = "BLE Proximity Adapter Seam and Pairing Store";
const DOC: &str = "Docs/PROXIMITY_CRATE.md";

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

/// Code of a source file with `//` comment lines dropped.
fn code(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every `.rs` file under `dir`, recursively.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(rust_files(&path));
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    out
}

fn module_files() -> Vec<(String, String)> {
    let root = workspace_root();
    let files: Vec<_> = rust_files(&root.join(MODULE_DIR))
        .into_iter()
        .map(|p| {
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let text = fs::read_to_string(&p).unwrap();
            (rel, text)
        })
        .collect();
    for name in ["mod.rs", "adapter.rs", "monitor.rs", "bluez.rs", "store.rs"] {
        assert!(
            files.iter().any(|(rel, _)| rel.ends_with(name)),
            "{MODULE_DIR}/{name} exists"
        );
    }
    files
}

/// PXY21: the module is declared in `lib.rs` and named by no other daemon source (not wired
/// into `main.rs`, the dispatcher, the presence worker or any decision).
#[test]
fn test_pxy21_module_is_not_wired_into_the_daemon() {
    let root = workspace_root();
    let lib = read("crates/daemon/src/lib.rs");
    assert!(lib.lines().any(|l| l.trim() == "pub mod proximity;"));
    // The whole daemon family (the daemon and every crate extracted from it, SPL4).
    let family = crate::remote_companion_contract::DAEMON_FAMILY_SRC_DIRS;
    for path in family.iter().flat_map(|dir| rust_files(&root.join(dir))) {
        let rel = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        if rel.starts_with(MODULE_DIR) || rel == "crates/daemon/src/lib.rs" {
            continue;
        }
        let text = code(&fs::read_to_string(&path).unwrap());
        assert!(
            !text.contains("proximity"),
            "{rel} must not use the proximity module: the gate is off and not wired (PXY21)"
        );
    }
}

/// PXY21: the production backend talks to the pinned system bus only, and bounds its calls.
#[test]
fn test_pxy21_bluez_backend_uses_pinned_bus_and_deadlines() {
    let bluez = code(&read(&format!("{MODULE_DIR}/bluez.rs")));
    assert!(
        bluez.contains("SYSTEM_BUS_ADDRESS"),
        "pinned system bus address"
    );
    assert!(bluez.contains("tokio::time::timeout"), "per-call timeout");
    assert!(bluez.contains("method_timeout"), "zbus method timeout");
    for banned in [
        "Connection::system",
        "Connection::session",
        "DBUS_SYSTEM_BUS_ADDRESS",
        "std::env",
        "serve_at",
        "request_name",
    ] {
        assert!(!bluez.contains(banned), "bluez.rs must not use `{banned}`");
    }
}

/// PXY21: every adapter call of the monitor runs under the deadline helper.
#[test]
fn test_pxy21_every_monitor_call_is_bounded() {
    let monitor = code(&read(&format!("{MODULE_DIR}/monitor.rs")));
    assert!(monitor.contains("tokio::time::timeout"));
    let calls: Vec<&str> = monitor
        .lines()
        .filter(|l| l.contains("self.adapter."))
        .collect();
    assert!(
        calls.len() >= 3,
        "connect, start_discovery, device_rssi: {calls:?}"
    );
    for line in calls {
        assert!(
            line.contains("bounded("),
            "adapter call outside the deadline helper: {line}"
        );
    }
}

/// PXY21: no log call site of the module names an address, an RSSI value, a key or a nonce.
#[test]
fn test_pxy21_log_call_sites_carry_no_sensitive_value() {
    let mut sites = 0;
    for (rel, text) in module_files() {
        let text = code(&text);
        for macro_name in ["trace!(", "debug!(", "info!(", "warn!(", "error!("] {
            let mut rest = text.as_str();
            while let Some(pos) = rest.find(macro_name) {
                let call = &rest[pos..];
                let end = call.find(");").unwrap_or(call.len());
                let site = call[..end].to_lowercase();
                sites += 1;
                for banned in [
                    "address",
                    "rssi",
                    "public_key",
                    "key",
                    "nonce",
                    "signature",
                    "to_bluez_string",
                    "as_bytes",
                    "device",
                    "path",
                ] {
                    assert!(
                        !site.contains(banned),
                        "{rel}: log call site names `{banned}`: {site}"
                    );
                }
                rest = &call[macro_name.len()..];
            }
        }
        assert!(
            !text.contains("println!") && !text.contains("eprintln!"),
            "{rel}"
        );
    }
    assert!(sites >= 1, "the monitor logs its transitions");
}

/// PXY21: the store refuses symlinks and writes owner-only files.
#[test]
fn test_pxy21_store_refuses_symlinks_and_is_owner_only() {
    let store = code(&read(&format!("{MODULE_DIR}/store.rs")));
    for needle in [
        "O_NOFOLLOW",
        "symlink_metadata",
        "create_new",
        "sync_all",
        "rename",
        "0o600",
        "0o700",
        "/var/lib/soos/proximity",
    ] {
        assert!(store.contains(needle), "store.rs must use `{needle}`");
    }
}

/// PXY21: the ADR, the docs page, the mock strategy and the admin docs describe the slice.
#[test]
fn test_pxy21_docs_and_adr() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the adapter ADR");
    for needle in [
        "#682",
        "Uncertain",
        "deadline",
        "0600",
        "O_NOFOLLOW",
        "not wired",
        "soos-admin proximity status",
    ] {
        assert!(
            adr.contains(needle),
            "the adapter ADR must cover `{needle}`"
        );
    }
    let doc = read(DOC);
    for needle in [
        "BluezAdapter",
        "ProximityMonitor",
        "PairingStore",
        "soos-admin proximity status",
        ADR_TITLE,
    ] {
        assert!(doc.contains(needle), "{DOC} must describe `{needle}`");
    }
    let mock = read("AI/MOCK_STRATEGY.md");
    assert!(
        mock.contains("MockBluez"),
        "AI/MOCK_STRATEGY.md names the BlueZ double"
    );
}
