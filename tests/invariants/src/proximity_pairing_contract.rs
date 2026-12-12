//! Static rules of the proximity pairing (GitHub #682, ADR 2026-12-12 "Proximity Pairing,
//! Calibration and the Phone Contract"; matrix PXY39 and PXY40):
//!
//! - PXY39 `soos-bluez-pairing` is a small leaf crate used only by `soos-admin-cli`; it talks to
//!   the pinned system bus only, bounds its calls, registers no object server or name, checks
//!   the sender of every agent call, never logs, prints or touches a file; the admin writer
//!   mirrors the daemon store; `pair` and `unpair` need root and never log;
//! - PXY40 documentation, ADR, matrix rows, phone contract and walkthrough 409.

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

const CRATE_DIR: &str = "crates/bluez-pairing";
const PACKAGE: &str = "soos-bluez-pairing";
const CLIENT_RS: &str = "crates/bluez-pairing/src/zbus_client.rs";
const ADMIN_STORE_RS: &str = "crates/admin-cli/src/proximity.rs";
const ADMIN_PAIR_RS: &str = "crates/admin-cli/src/proximity_pair.rs";
const ADMIN_MAIN_RS: &str = "crates/admin-cli/src/main.rs";
const ADR_TITLE: &str = "Proximity Pairing, Calibration and the Phone Contract";
const SERVICE_UUID: &str = "d9c06436-ec18-47d9-af3f-f640b35b969d";
const KEY_UUID: &str = "7f194246-4ca5-4327-88c6-81a2ed39e496";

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

fn crate_sources() -> Vec<(String, String)> {
    let dir = workspace_root().join(CRATE_DIR).join("src");
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push((
                path.display().to_string(),
                fs::read_to_string(&path).unwrap(),
            ));
        }
    }
    assert!(out.len() >= 2, "lib.rs and zbus_client.rs");
    out
}

/// PXY39: the crate is a registered business crate with a fixed dependency set, and only
/// `soos-admin-cli` depends on it.
#[test]
fn test_pxy39_crate_registered_with_a_fixed_dependency_set() {
    let root_manifest = read("Cargo.toml");
    assert!(root_manifest.contains("\"crates/bluez-pairing\","));
    let lib = read(&format!("{CRATE_DIR}/src/lib.rs"));
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    let deps: Vec<&str> = manifest
        .split("[dependencies]")
        .nth(1)
        .unwrap()
        .split("\n[")
        .next()
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split([' ', '=']).next().unwrap())
        .collect();
    assert_eq!(
        deps,
        ["thiserror", "serde", "tokio", "zbus", "futures-core"],
        "{PACKAGE} dependency set"
    );
    assert!(!manifest.contains("[features]"), "no feature toggles");
    let root = workspace_root();
    for parent in ["crates", "tests"] {
        for entry in fs::read_dir(root.join(parent)).unwrap().flatten() {
            let path = entry.path().join("Cargo.toml");
            if !path.is_file() {
                continue;
            }
            let rel = path.strip_prefix(&root).unwrap().display().to_string();
            if rel == format!("{CRATE_DIR}/Cargo.toml") || rel == "crates/admin-cli/Cargo.toml" {
                continue;
            }
            assert!(
                !fs::read_to_string(&path).unwrap().contains(PACKAGE),
                "{rel}: only soos-admin-cli may depend on {PACKAGE}"
            );
        }
    }
    assert!(
        read("crates/admin-cli/Cargo.toml").contains("soos-bluez-pairing = { workspace = true }")
    );
}

/// PXY39: the client uses the pinned system bus, bounds its calls, registers nothing on the bus,
/// checks the agent caller and rejects every non-comparison pairing method; the crate never
/// logs, prints or touches a file.
#[test]
fn test_pxy39_client_is_pinned_bounded_and_registers_nothing() {
    let client = code(&read(CLIENT_RS));
    for needle in [
        "SYSTEM_BUS_ADDRESS",
        "method_timeout",
        "tokio::time::timeout",
        "CancelPairing",
        "\"DisplayYesNo\"",
        "GetNameOwner",
        "from_bluez",
        "REJECTED",
        "\"RequestConfirmation\"",
        "UnregisterAgent",
    ] {
        assert!(client.contains(needle), "{CLIENT_RS} must use `{needle}`");
    }
    for banned in [
        "Connection::system",
        "Connection::session",
        "DBUS_SYSTEM_BUS_ADDRESS",
        "std::env",
        "serve_at",
        "object_server",
        "request_name",
        "#[zbus::interface",
        "add_match",
        "\"RequestAuthorization\" =>",
        "\"RequestPasskey\" =>",
        "\"RequestPinCode\" =>",
    ] {
        assert!(
            !client.contains(banned),
            "{CLIENT_RS} must not use `{banned}`"
        );
    }
    let lib = code(&read(&format!("{CRATE_DIR}/src/lib.rs")));
    assert!(lib.contains(
        "pub const SYSTEM_BUS_ADDRESS: &str = \"unix:path=/run/dbus/system_bus_socket\";"
    ));
    for (rel, text) in crate_sources() {
        let text = code(&text);
        for banned in [
            "println!",
            "eprintln!",
            "print!(",
            "eprint!(",
            "dbg!(",
            "tracing",
            "log::",
            "std::fs",
            "File::",
        ] {
            assert!(!text.contains(banned), "{rel} must not use `{banned}`");
        }
    }
}

/// PXY39: the admin writer mirrors the daemon store's rules; `pair` and `unpair` check root in
/// the CLI; the pairing module never logs or prints and shows the code only through the UI.
#[test]
fn test_pxy39_admin_writer_root_check_and_no_logging() {
    let store = code(&read(ADMIN_STORE_RS));
    for needle in [
        "O_NOFOLLOW",
        "symlink_metadata",
        "create_new",
        "sync_all",
        "rename",
        "0o600",
        "0o700",
        "\".device.tmp\"",
        "/var/lib/soos/proximity",
    ] {
        assert!(
            store.contains(needle),
            "{ADMIN_STORE_RS} must use `{needle}`"
        );
    }
    let pair = code(&read(ADMIN_PAIR_RS));
    for banned in [
        "println!",
        "eprintln!",
        "print!(",
        "eprint!(",
        "dbg!(",
        "tracing",
        "log::",
        "kill(",
        "SIGHUP",
    ] {
        assert!(
            !pair.contains(banned),
            "{ADMIN_PAIR_RS} must not use `{banned}`"
        );
    }
    assert!(
        pair.contains("let _ = bluez.remove_bond(&device);"),
        "failure removes the bond"
    );
    assert!(pair.contains("restart soos-daemon"));
    let main = code(&read(ADMIN_MAIN_RS));
    let pair_fn = main
        .split("fn run_proximity_pair(")
        .nth(1)
        .expect("run_proximity_pair");
    let root = pair_fn
        .find("require_root_for_proximity(\"pair\")")
        .unwrap();
    let client = pair_fn.find("proximity_bluez()").unwrap();
    assert!(
        root < client,
        "root is checked before any BlueZ client exists"
    );
    let unpair_fn = main
        .split("fn run_proximity_unpair(")
        .nth(1)
        .expect("run_proximity_unpair");
    assert!(
        unpair_fn
            .find("require_root_for_proximity(\"unpair\")")
            .unwrap()
            < unpair_fn.find("proximity_bluez()").unwrap()
    );
    assert!(main.contains("geteuid().is_root()"));
    // Candid review of #682: the bond is found through BlueZ by address, never by a path built
    // from the identity address; the key is checked on the curve; the code answer is bounded.
    assert!(pair.contains("device_for_address(") && pair.contains("DeviceNotFound"));
    assert!(pair.contains("p256::PublicKey::from_sec1_bytes"));
    assert!(!read(&format!("{CRATE_DIR}/src/lib.rs")).contains("fn from_address"));
    let daemon_bluez = code(&read("crates/daemon/src/proximity/bluez.rs"));
    assert!(daemon_bluez.contains("\"GetManagedObjects\""));
    assert!(
        !daemon_bluez.contains("/dev_{"),
        "no device path built from an address"
    );
    let answer = main
        .split("fn read_answer_within(")
        .nth(1)
        .and_then(|rest| rest.split("\nfn ").next())
        .expect("read_answer_within");
    assert!(answer.contains("isatty") && answer.contains("poll("));
    assert!(
        !answer.contains("read_line"),
        "no blocking line read after poll"
    );
}

/// PXY40: the ADR, the docs, the matrix, the phone contract and the walkthrough.
#[test]
fn test_pxy40_docs_adr_phone_contract_and_walkthrough() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the pairing ADR");
    for needle in [
        "#682",
        "numeric comparison",
        "Nothing is stored on any failure",
        "restart soos-daemon",
        "never signal the daemon",
        "soos-proximity-pairing v2",
        "−82 dBm",
        "BLUETOOTH_ADVERTISE",
        SERVICE_UUID,
        KEY_UUID,
    ] {
        assert!(
            adr.contains(needle),
            "the pairing ADR must cover `{needle}`"
        );
    }
    let gatt = read("crates/proximity/src/gatt.rs");
    for uuid in [SERVICE_UUID, KEY_UUID] {
        assert!(gatt.contains(uuid), "gatt.rs holds {uuid}");
        assert!(read("Docs/PROXIMITY_PAIRING.md").contains(uuid));
    }
    let pairing_doc = read("Docs/PROXIMITY_PAIRING.md");
    for needle in [
        "sudo soos-admin proximity pair",
        "sudo soos-admin proximity unpair",
        "Nothing is stored on any failure",
        "PERMISSION_READ_ENCRYPTED_MITM",
        "FOREGROUND_SERVICE_CONNECTED_DEVICE",
        "restart",
    ] {
        assert!(
            pairing_doc.contains(needle),
            "Docs/PROXIMITY_PAIRING.md: `{needle}`"
        );
    }
    let crate_doc = read("Docs/BLUEZ_PAIRING_CRATE.md");
    for needle in [
        "PairingBluez",
        "ZbusPairingBluez",
        "DisplayYesNo",
        "CALL_TIMEOUT_MS",
    ] {
        assert!(
            crate_doc.contains(needle),
            "Docs/BLUEZ_PAIRING_CRATE.md: `{needle}`"
        );
    }
    let index = read("Docs/README.md");
    assert!(index.contains("(PROXIMITY_PAIRING.md)") && index.contains("(BLUEZ_PAIRING_CRATE.md)"));
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        assert!(
            read(tree)
                .lines()
                .any(|l| l.contains("bluez-pairing/") && l.contains(PACKAGE)),
            "{tree} lists crates/bluez-pairing"
        );
    }
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in [
        "PXY32", "PXY33", "PXY34", "PXY35", "PXY36", "PXY37", "PXY38", "PXY39", "PXY40",
    ] {
        assert!(
            matrix.contains(&format!("| {row} |")),
            "AI/VERIFICATION_MATRIX.md has row {row}"
        );
    }
    assert!(read("AI/MOCK_STRATEGY.md").contains("ScriptedUi"));
    assert!(workspace_root()
        .join("AI/walkthroughs/409_proximity_pairing_and_calibration.md")
        .is_file());
}

/// PXY46 (GitHub #682 last code slice): the ADR amendments, the passive-scanner note, the status
/// docs, the matrix rows, the spec and walkthrough 413; the "still open" note says only hardware
/// validation remains.
#[test]
fn test_pxy46_status_slice_docs() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.starts_with(&format!("2026-12-12] {ADR_TITLE} (")))
        .expect("the pairing ADR");
    for needle in [
        "Amendment 2026-12-12: status and review follow-ups",
        "root:soos 0640",
        "DEVICE_LOOKUP_RETRY_MS",
        "ambiguous",
        "passive",
        "hardware validation only",
        "walkthrough 413",
    ] {
        assert!(
            adr.contains(needle),
            "the pairing ADR must cover `{needle}`"
        );
    }
    let android = decisions
        .split("\n* **[")
        .find(|entry| entry.starts_with("2026-12-12] Android Proximity Token Service ("))
        .expect("the Android ADR");
    for needle in ["review of #824", "Android 14", "executor"] {
        assert!(
            android.contains(needle),
            "the Android ADR must cover `{needle}`"
        );
    }
    let pairing = read("Docs/PROXIMITY_PAIRING.md");
    for needle in [
        "What a passive scanner learns",
        "#684",
        "below Android 14",
        "background thread",
    ] {
        assert!(
            pairing.contains(needle),
            "Docs/PROXIMITY_PAIRING.md: `{needle}`"
        );
    }
    let crate_doc = read("Docs/PROXIMITY_CRATE.md");
    for needle in [
        "root:soos",
        "Proximity Phone:",
        "Thresholds:",
        "DEVICE_LOOKUP_RETRY_MS",
    ] {
        assert!(
            crate_doc.contains(needle),
            "Docs/PROXIMITY_CRATE.md: `{needle}`"
        );
    }
    let gui = read("Docs/GUI_APPLICATION.md");
    assert!(gui.contains("## 1g. Proximity State Rows (GitHub #682)"));
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in ["PXY41", "PXY42", "PXY43", "PXY44", "PXY45", "PXY46", "PXA7"] {
        assert_eq!(
            matrix.matches(&format!("| {row} |")).count(),
            1,
            "AI/VERIFICATION_MATRIX.md has row {row} once"
        );
    }
    assert!(matrix.contains("**Still open on #682: hardware validation only.**"));
    assert!(!matrix.contains("**Still open on #682:** the proximity state in the GUI"));
    for path in [
        "AI/walkthroughs/413_proximity_status_and_review_follow_ups.md",
        "AI/architect_spec_proximity_gui_status.md",
    ] {
        assert!(workspace_root().join(path).is_file(), "{path}");
    }
}
