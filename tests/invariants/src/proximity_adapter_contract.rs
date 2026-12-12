//! Static rules of the BlueZ proximity adapter seam and the pairing store in `soos-daemon`
//! (GitHub #682 second slice; ADR 2026-12-12 "BLE Proximity Token Foundation" item (5), ADR
//! 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store"; matrix PXY21).
//!
//! - the module is wired only through the gate handle (GitHub #683): the dispatcher and the
//!   presence worker ask `ProximityGate`, `main.rs` starts the runner, nothing else names it;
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
    for name in [
        "mod.rs",
        "adapter.rs",
        "monitor.rs",
        "bluez.rs",
        "store.rs",
        "gate.rs",
        "locker.rs",
        "runner.rs",
        "status_file.rs",
    ] {
        assert!(
            files.iter().any(|(rel, _)| rel.ends_with(name)),
            "{MODULE_DIR}/{name} exists"
        );
    }
    files
}

/// Daemon-family sources outside the module allowed to name it (GitHub #683, ADR 2026-12-12
/// "Proximity Gate and Walk-Away Lock"): the declaration, the start-up wiring, the `[proximity]`
/// table, the two decision points and the presence skip reason.
const WIRING_FILES: [&str; 6] = [
    "crates/daemon/src/lib.rs",
    "crates/daemon/src/main.rs",
    "crates/daemon/src/config.rs",
    "crates/daemon/src/dispatcher.rs",
    "crates/daemon/src/presence/worker.rs",
    "crates/presence-core/src/skip_reason.rs",
];

/// PXY21 (widened by #683, matrix PXY31): the module is declared in `lib.rs` and named only by
/// the wiring files; the two decision points (dispatcher, presence worker) use only the gate
/// handle and the pure decision types, never the adapter, the monitor, the store or the runner.
#[test]
fn test_pxy21_module_is_wired_only_through_the_gate() {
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
        if rel.starts_with(MODULE_DIR) || WIRING_FILES.contains(&rel.as_str()) {
            continue;
        }
        let text = code(&fs::read_to_string(&path).unwrap()).to_lowercase();
        assert!(
            !text.contains("proximity"),
            "{rel} must not use the proximity module: only the wiring files may (PXY21)"
        );
    }
    for rel in [
        "crates/daemon/src/dispatcher.rs",
        "crates/daemon/src/presence/worker.rs",
    ] {
        let text = code(&read(rel));
        assert!(text.contains("ProximityGate"), "{rel} asks the gate");
        assert!(text.contains("GatePath::"), "{rel} names its path");
        for banned in [
            "ProximityMonitor",
            "ProximityRunner",
            "ZbusBluez",
            "BluezAdapter",
            "PairingStore",
            "SessionLocker",
            "write_status",
        ] {
            assert!(
                !text.contains(banned),
                "{rel}: a decision point uses only the gate handle, not `{banned}`"
            );
        }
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

/// ADR of the gate and walk-away lock slice (GitHub #683).
const GATE_ADR_TITLE: &str = "Proximity Gate and Walk-Away Lock";

/// PXY31: the face gate step of the dispatcher sits after the lost-mode latch and before the
/// elevation policy, the deadline check and the pipeline (no attempt, no camera wake); its
/// refusal is the generic policy refusal.
#[test]
fn test_pxy31_dispatcher_gate_precedes_the_pipeline() {
    let text = code(&read("crates/daemon/src/dispatcher.rs"));
    let gate = text
        .find("gate.check(GatePath::Face)")
        .expect("the dispatcher asks the gate for the face path");
    let lost = text.find("LostMode::is_engaged").expect("lost-mode step");
    let elevation = text.find("ElevationPolicy::Deny").expect("elevation step");
    let deadline = text
        .find("Step 7: Monotonic deadline")
        .or_else(|| text.find("req.deadline_monotonic_ns > 0"))
        .expect("deadline step");
    let pipeline = text.find("register_interactive()").expect("pipeline step");
    assert!(lost < gate && gate < elevation && gate < deadline && gate < pipeline);
    let step = &text[gate..elevation];
    assert!(step.contains("Verdict::Unavailable") && step.contains("ReasonClass::PolicyRefused"));
}

/// PXY31: the presence gate is checked before the lid check and the attempt, and again right
/// before `UnlockSession`.
#[test]
fn test_pxy31_presence_gate_precedes_the_camera_and_the_unlock() {
    let text = code(&read("crates/daemon/src/presence/worker.rs"));
    let skip = text
        .find("SkipReason::ProximityGate")
        .expect("presence skips on a refusing gate");
    let lid = text.find("self.logind.lid_closed()").expect("lid check");
    let attempt = text
        .find("record_attempt_with_reserve")
        .expect("attempt reservation");
    assert!(skip < lid && skip < attempt);
    let recheck = text
        .find("ScanOutcome::ProximityRefused;")
        .expect("re-check before the unlock");
    let unlock = text
        .find("self.logind.unlock_session(")
        .expect("unlock call");
    assert!(recheck < unlock);
    assert!(text.contains("GatePath::Presence"));
}

/// PXY31: the status file is written atomically, owner-only for writing, never through a
/// symlink; the lock action is bounded; the runner logs adapter changes, not every poll.
#[test]
fn test_pxy31_status_file_locker_and_runner() {
    let status = code(&read(&format!("{MODULE_DIR}/status_file.rs")));
    for needle in [
        "O_NOFOLLOW",
        "create_new",
        "rename",
        "sync_all",
        "0o640",
        "proximity-status",
    ] {
        assert!(
            status.contains(needle),
            "status_file.rs must use `{needle}`"
        );
    }
    let runner = code(&read(&format!("{MODULE_DIR}/runner.rs")));
    assert!(runner.contains("tokio::time::timeout"));
    assert!(runner.contains("WALK_AWAY_LOCK_TIMEOUT_MS"));
    assert!(runner.contains("fn note_health"));
    let locker = code(&read(&format!("{MODULE_DIR}/locker.rs")));
    // Candid review of #683, suggestion 3: the lock goes through the dedicated
    // `ZbusLogind::lock_session`, so "never unlocks" holds by construction.
    assert!(locker.contains(".lock_session("));
    assert!(!locker.contains("\"LockSession\""));
    let logind = code(&read("crates/daemon/src/presence/logind.rs"));
    assert!(logind.contains("pub async fn lock_session(&self, id: &SessionId)"));
    assert!(
        !logind.contains("manager_session_call"),
        "no generic logind manager call"
    );
    assert!(
        !locker.to_lowercase().contains("unlock"),
        "the walk-away lock never unlocks"
    );
    assert!(locker.contains("DBUS_CONNECT_TIMEOUT_MS"));
}

/// PXY31: the ADR records the owner decisions and the residual risk; the docs describe the
/// configuration, the status and the threat coverage.
#[test]
fn test_pxy31_gate_docs_and_adr() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(GATE_ADR_TITLE))
        .expect("AI/DECISIONS.md records the gate ADR");
    for needle in [
        "#683",
        "ignored",
        "residual risk",
        "sudo",
        "polkit",
        "walk_away_delay_s",
        "LockSession",
        "PAM_IGNORE",
        "soos-admin status",
    ] {
        assert!(adr.contains(needle), "the gate ADR must cover `{needle}`");
    }
    let doc = read(DOC);
    for needle in [
        GATE_ADR_TITLE,
        "[proximity]",
        "face_and_presence",
        "walk_away_lock",
        "proximity-status",
        "IGNORED",
        "relay",
    ] {
        assert!(doc.contains(needle), "{DOC} must describe `{needle}`");
    }
}
