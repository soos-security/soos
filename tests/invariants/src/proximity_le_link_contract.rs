//! LE-only proximity link through a BlueZ GATT profile (GitHub #917; ADR 2026-12-24 "LE-Only
//! Proximity Link Through a BlueZ GATT Profile"; spec `AI/architect_spec_proximity_le_only_link.md`;
//! matrix PLE4–PLE8 and PLE12–PLE14).
//!
//! BlueZ 5.86 `dev_connect()` (`src/device.c` lines 2816–2830) selects the BR/EDR bearer, and
//! connects every classic profile, when `Device1.Connect` is called while the LE link of a
//! dual-mode phone is up, and a cold call ties and picks BR/EDR too. The daemon therefore never
//! calls it: it registers one GATT profile application, BlueZ marks the bonded phone for kernel
//! auto-connect (LE only), and the tap path uses the link only when BlueZ reports it up.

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

const DAEMON_BLUEZ: &str = "crates/daemon/src/proximity/bluez.rs";
const DAEMON_LINK: &str = "crates/daemon/src/proximity/gatt_link.rs";
const DAEMON_MODULE: &str = "crates/daemon/src/proximity";
const DAEMON_MAIN: &str = "crates/daemon/src/main.rs";
const PAIRING_CLIENT: &str = "crates/bluez-pairing/src/zbus_client.rs";
const LINK: &str = "crates/proximity/src/link.rs";
const GATT_PROFILE: &str = "crates/proximity/src/gatt_profile.rs";
const ADR_TITLE: &str = "LE-Only Proximity Link Through a BlueZ GATT Profile";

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

/// The source without whole-line comments.
fn code(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The body of the first `fn <name>(` in `text`, up to the first `close`.
fn body<'a>(text: &'a str, signature: &str, close: &str) -> &'a str {
    text.split(signature)
        .nth(1)
        .and_then(|rest| rest.split(close).next())
        .unwrap_or_else(|| panic!("{signature} not found"))
}

fn pos(haystack: &str, needle: &str) -> usize {
    haystack
        .find(needle)
        .unwrap_or_else(|| panic!("`{needle}` not found"))
}

/// Every `.rs` file under `dir` (relative path, code without whole-line comments).
fn rust_files(dir: &str) -> Vec<(String, String)> {
    let root = workspace_root();
    let mut out = Vec::new();
    let mut stack = vec![root.join(dir)];
    while let Some(path) = stack.pop() {
        for entry in fs::read_dir(&path).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                let rel = p
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, code(&fs::read_to_string(&p).unwrap())));
            }
        }
    }
    out.sort();
    out
}

/// PLE4: no `Device1.Connect` anywhere in the daemon, and no `Disconnect` either.
#[test]
fn test_ple4_daemon_never_connects_the_phone() {
    for (rel, text) in crate::remote_companion_contract::daemon_family_rust_files() {
        for banned in [
            "\"Connect\"",
            "\"Disconnect\"",
            "\"ConnectProfile\"",
            "AlreadyConnected",
        ] {
            assert!(!text.contains(banned), "{rel} must not name {banned}");
        }
    }
}

/// PLE5: the tap path reads `Device1.Connected` with one bounded `Properties.Get` through the
/// call helper, asks `soos_proximity::link_step`, and fails closed on `Wait`; `ServicesResolved`
/// is not consulted (BlueZ resets it on any bearer drop).
#[test]
fn test_ple5_tap_path_uses_the_link_only_when_up() {
    let source = code(&read(DAEMON_BLUEZ));
    let tap = body(&source, "async fn tap_characteristic(", "\n    }\n");
    let get = pos(tap, "(DEVICE_IFACE, \"Connected\")");
    let decide = pos(tap, "link_step(");
    let resolve = pos(tap, "tap_paths.lock().await.get(");
    assert!(get < decide && decide < resolve);
    assert!(tap.contains("self.call(") && tap.contains("PROPERTIES_IFACE"));
    assert!(tap.contains("LinkStep::Wait"));
    assert!(tap[decide..resolve].contains("return Err(BluezError::Call)"));
    assert!(!tap.contains("\"ServicesResolved\""));
}

/// PLE6: the pairing client reads `Connected` before its one `Connect` and calls it only when
/// BlueZ reports the device not connected (`soos-bluez-pairing` may not depend on
/// `soos-proximity`, PXY14, so the rule is written inline).
#[test]
fn test_ple6_pairing_client_connects_only_when_disconnected() {
    let source = code(&read(PAIRING_CLIENT));
    let read_fn = body(&source, "async fn read_characteristic_async(", "\n}\n");
    let connected = pos(read_fn, "\"Connected\"");
    let guard = pos(read_fn, "== Some(false)");
    let connect = pos(read_fn, "\"Connect\"");
    assert!(connected < guard && guard < connect);
    assert_eq!(read_fn.matches("\"Connect\"").count(), 1);
    assert_eq!(source.matches("\"Connect\"").count(), 1, "one Connect site");
    assert!(pos(read_fn, "\"ServicesResolved\"") > connect);
}

/// PLE7: the pure decision lives in `soos-proximity` and has no connect outcome; no experimental
/// BlueZ API is named by the daemon or the pairing client.
#[test]
fn test_ple7_pure_decision_and_no_experimental_api() {
    let link = code(&read(LINK));
    assert!(link.contains("pub const fn link_step(connected: Option<bool>) -> LinkStep"));
    let variants = body(&link, "pub enum LinkStep {", "\n}\n");
    assert!(variants.contains("Use,") && variants.contains("Wait,"));
    assert!(!variants.contains("Connect"), "no connect outcome");
    let lib = read("crates/proximity/src/lib.rs");
    assert!(lib.lines().any(|l| l.trim() == "pub mod link;"));
    assert!(lib.contains("pub use link::{link_step, LinkStep};"));
    let mut files = rust_files(DAEMON_MODULE);
    files.push((PAIRING_CLIENT.to_string(), code(&read(PAIRING_CLIENT))));
    for (rel, text) in files {
        for banned in [
            "Bearer.LE1",
            "Bearer.BREDR1",
            "PreferredBearer",
            "\"Trusted\"",
        ] {
            assert!(!text.contains(banned), "{rel} must not use `{banned}`");
        }
    }
}

/// PLE8: the ADR (with the auditor's review), the docs (Android steps, why not `Trusted`, the
/// hardware status), the matrix and the walkthrough.
#[test]
fn test_ple8_docs_adr_matrix_walkthrough() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the ADR");
    for needle in [
        "#917",
        "dev_connect",
        "select_conn_bearer",
        "RegisterApplication",
        "GattProfile1",
        "AccessDenied",
        "bluetooth.conf",
        "Trusted",
        "5.86",
        "5.66",
    ] {
        assert!(adr.contains(needle), "ADR names `{needle}`");
    }
    for rel in ["Docs/PROXIMITY_TAP_UNLOCK.md", "Docs/PROXIMITY_PAIRING.md"] {
        let doc = read(rel);
        for needle in [
            "#917",
            "Phone calls",
            "Media audio",
            "Contact sharing",
            "Message access",
            "Trusted",
        ] {
            assert!(doc.contains(needle), "{rel} names `{needle}`");
        }
    }
    let tap = read("Docs/PROXIMITY_TAP_UNLOCK.md");
    assert!(tap.contains("RegisterApplication") && tap.contains("2026-12-24"));
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for id in 1..=15 {
        assert!(
            matrix.contains(&format!("| PLE{id} |")),
            "matrix row PLE{id}"
        );
    }
    assert!(workspace_root()
        .join("AI/walkthroughs/480_proximity_le_only_link.md")
        .is_file());
}

/// PLE12: the GATT link adapter uses the pinned bus with deadlines, answers through
/// `soos_proximity::gatt_profile::dispatch` only (never to a no-reply call), exports only its two paths, and is the only file of
/// the daemon that reads incoming method calls; no object server, well-known name or signal match
/// anywhere in the daemon proximity module.
#[test]
fn test_ple12_one_static_exported_application() {
    let link = code(&read(DAEMON_LINK));
    for needle in [
        "SYSTEM_BUS_ADDRESS",
        "method_timeout",
        "max_queued",
        "tokio::time::timeout",
        "\"GetNameOwner\"",
        "\"RegisterApplication\"",
        "\"UnregisterApplication\"",
        "ALREADY_EXISTS_ERROR",
        "dispatch(&call, is_bluez)",
        "MAX_CALL_BODY_LEN",
        "Type::MethodCall",
        "Flags::NO_REPLY_EXPECTED",
        "soos_proximity::gatt_profile::",
        "APP_ROOT_PATH",
        "PROFILE_PATH",
    ] {
        assert!(link.contains(needle), "gatt_link.rs must use `{needle}`");
    }
    assert!(
        !link.contains("\"/org/soos"),
        "the exported paths come from soos_proximity::gatt_profile only"
    );
    assert_eq!(link.matches("Message::method_return(").count(), 1);
    assert_eq!(
        link.matches("reply.build(").count(),
        4,
        "one return per static reply"
    );
    assert_eq!(link.matches("Message::error(").count(), 1);
    for (rel, text) in rust_files(DAEMON_MODULE) {
        for banned in [
            "serve_at",
            "ObjectServer",
            "object_server",
            "#[interface",
            "zbus::interface",
            "request_name",
            "add_match",
            "Connection::system",
            "DBUS_SYSTEM_BUS_ADDRESS",
        ] {
            assert!(!text.contains(banned), "{rel} must not use `{banned}`");
        }
        if rel != DAEMON_LINK {
            for banned in [
                "MessageStream",
                "method_return(",
                "Message::error(",
                "RegisterApplication",
            ] {
                assert!(
                    !text.contains(banned),
                    "{rel}: only gatt_link.rs serves ({banned})"
                );
            }
        }
    }
    for (rel, text) in crate::remote_companion_contract::daemon_family_rust_files() {
        if !rel.starts_with(DAEMON_MODULE) {
            assert!(
                !text.contains("MessageStream"),
                "{rel} reads no incoming calls"
            );
        }
    }
}

/// PLE13: the pure GATT profile application lives in `soos-proximity` (std only, PXY13): the
/// two fixed paths, the one exported interface, the `dispatch` table answered for BlueZ only and
/// the bounded `Registrar`; only the daemon uses it.
#[test]
fn test_ple13_pure_gatt_profile_module() {
    let module = code(&read(GATT_PROFILE));
    for needle in [
        "pub const APP_ROOT_PATH: &str = \"/org/soos/gatt\";",
        "pub const PROFILE_PATH: &str = \"/org/soos/gatt/profile0\";",
        "pub const PROFILE_INTERFACE: &str = \"org.bluez.GattProfile1\";",
        "pub fn dispatch(call: &Call<'_>, sender_is_bluez: bool) -> Reply",
        "return Reply::Error(CallError::AccessDenied);",
        "pub struct Registrar",
        "pub const VERIFY_INTERVAL_MS: u64 = 15_000;",
        "pub const MAX_BACKOFF_MS: u64 = 60_000;",
    ] {
        assert!(
            module.contains(needle),
            "gatt_profile.rs must hold `{needle}`"
        );
    }
    assert!(read("crates/proximity/src/lib.rs")
        .lines()
        .any(|l| l.trim() == "pub mod gatt_profile;"));
    for (rel, text) in rust_files("crates") {
        if rel.starts_with("crates/proximity/") || rel.starts_with("crates/daemon/") {
            continue;
        }
        assert!(
            !text.contains("gatt_profile::"),
            "{rel}: only the daemon uses it"
        );
    }
    let docs = read("Docs/PROXIMITY_CRATE.md");
    assert!(docs.contains("GATT profile application") && docs.contains("/org/soos/gatt/profile0"));
}

/// PLE14: the link is kept only while tap unlock runs: `keep_link` is spawned once, in the
/// branch that starts the tap driver, with the soos service UUID, and joined at shutdown.
#[test]
fn test_ple14_link_only_with_tap_unlock() {
    let main = code(&read(DAEMON_MAIN));
    assert_eq!(main.matches("keep_link(").count(), 1);
    let started = pos(&main, "\"Proximity tap unlock started\"");
    let link = pos(&main, "keep_link(PROXIMITY_SERVICE_UUID, stop_rx.clone())");
    let other = pos(&main, "None if proximity_settings.tap_unlock =>");
    assert!(started < link && link < other);
    assert!(main.contains("tokio::time::timeout(PROXIMITY_STOP_BUDGET, link)"));
}
