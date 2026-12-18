//! Static contracts of the opt-in device-bound credential policy of `soos-remote` (GitHub #354
//! Part 1, ADR 2026-12-18 "Device-Bound Phone Authentication for `soos-remote`"; matrix DBA-S1
//! to DBA-S3):
//!
//! - DBA-S1 nothing new is logged: the pure policy module never logs or prints, and every log
//!   line of the companion family that names the device-bound policy is a fixed message with no
//!   field and no inline capture (no credential id, key, challenge or signature);
//! - DBA-S2 the refusal is wired on the two sensitive routes only (`unlock_route` and
//!   `camera_start`), each answering `device_bound_required` once, after the assertion check;
//! - DBA-S3 documentation, ADR (owner decisions, rejected options, self-asserted BE, Part 2
//!   pending after the TWA shell), matrix rows and walkthrough 437.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{
    exists, field_keys, macro_invocations, production_part, read, remote_family_rust_files,
    strip_comments, TRACING_MACROS,
};

const ADR_TITLE: &str = "Device-Bound Phone Authentication for `soos-remote`";
const POLICY_MODULE: &str = "crates/companion-credentials/src/credentials/device_bound.rs";

/// The body of `fn name` in `code` (from its signature to the next top-level `fn`).
fn function_body<'a>(code: &'a str, signature: &str) -> &'a str {
    let start = code
        .find(signature)
        .unwrap_or_else(|| panic!("{signature} must exist"));
    let rest = &code[start + signature.len()..];
    let end = [
        "\nasync fn ",
        "\nfn ",
        "\npub fn ",
        "\npub async fn ",
        "\nimpl",
    ]
    .iter()
    .filter_map(|n| rest.find(n))
    .min()
    .unwrap_or(rest.len());
    &rest[..end]
}

/// DBA-S1: the policy module is pure (no log, no print, no I/O), and every tracing line of the
/// companion family that mentions the policy carries no field and no capture.
#[test]
fn test_dba_s1_device_bound_policy_logs_nothing_new() {
    let files = remote_family_rust_files();
    let (_, module) = files
        .iter()
        .find(|(rel, _)| rel == POLICY_MODULE)
        .unwrap_or_else(|| panic!("{POLICY_MODULE} must be in the companion family"));
    let code = strip_comments(production_part(module));
    for forbidden in [
        "tracing",
        "println!",
        "eprintln!",
        "print!",
        "std::fs",
        "std::io",
        "std::net",
        "std::process",
    ] {
        assert!(!code.contains(forbidden), "{POLICY_MODULE}: {forbidden}");
    }
    let mut mentions = 0usize;
    for (rel, content) in &files {
        let code = strip_comments(production_part(content));
        for args in macro_invocations(&code, &TRACING_MACROS) {
            if !args.contains("device-bound") && !args.contains("device_bound") {
                continue;
            }
            mentions += 1;
            assert!(
                field_keys(&args).is_empty(),
                "{rel}: a device-bound log line takes no field: {args}"
            );
            assert!(
                !args.contains('{'),
                "{rel}: a device-bound log line has no inline capture: {args}"
            );
        }
    }
    assert!(
        mentions >= 2,
        "the unlock and camera refusals are logged at debug level"
    );
}

/// DBA-S2: `device_bound_required` is answered by `unlock_route` and `camera_start` only, once
/// each, after `check_assertion` and before the unlock flow or the view reservation; the state
/// keeps the policy off unless the service applies it.
#[test]
fn test_dba_s2_refusal_wired_on_unlock_and_camera_only() {
    let server = strip_comments(production_part(&read("crates/remote/src/server.rs")));
    assert_eq!(
        server.matches("\"device_bound_required\"").count(),
        2,
        "two refusal sites"
    );
    let unlock = function_body(&server, "async fn unlock_route<");
    let check = unlock.find("check_assertion(").unwrap();
    let refusal = unlock.find("\"device_bound_required\"").unwrap();
    let flow = unlock.find("unlock_flow(").unwrap();
    assert!(check < refusal && refusal < flow, "unlock order");
    assert!(unlock.contains("DeviceBoundAction::Unlock"));
    let camera = function_body(&server, "async fn camera_start<");
    let check = camera.find("check_assertion(").unwrap();
    let refusal = camera.find("\"device_bound_required\"").unwrap();
    let reserve = camera.find(".reserve(").unwrap();
    assert!(check < refusal && refusal < reserve, "camera order");
    assert!(camera.contains("DeviceBoundAction::Camera"));
    assert!(
        server.contains("device_bound: DeviceBoundPolicy::default()"),
        "ServerState::new keeps the policy off"
    );
    let main = strip_comments(production_part(&read("crates/remote/src/main.rs")));
    assert!(
        main.contains(".with_device_bound("),
        "the service applies the policy"
    );
    let config = read("crates/remote/src/config.rs");
    assert!(config.contains("device_bound_actions: Option<Vec<String>>"));
}

/// DBA-S3: documentation, ADR, matrix rows and walkthrough 437.
#[test]
fn test_dba_s3_documentation() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.starts_with(&format!("* **[2026-12-18] {ADR_TITLE}")))
        .expect("ADR registered");
    for needle in [
        "opt-in",
        "device_bound_actions",
        "device_bound_required",
        "BE",
        "self-asserted",
        "Proton Pass",
        "OIDC",
        "mTLS",
        "Credential Manager",
        "#817",
        "Trusted Web Activity",
        "#735",
        "allow_funnel_unlock",
    ] {
        assert!(adr.contains(needle), "ADR names {needle}");
    }
    let doc = read("Docs/REMOTE_COMPANION.md");
    for needle in [
        "device_bound_actions",
        "device_bound_required",
        "Device-bound authentication",
        "Proton Pass",
        "passkey-device-bound",
        "self-asserted",
    ] {
        assert!(doc.contains(needle), "REMOTE_COMPANION.md: {needle}");
    }
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for id in [
        "DBA1", "DBA2", "DBA3", "DBA4", "DBA5", "DBA6", "DBA7", "DBA8", "DBA-S1", "DBA-S2",
        "DBA-S3", "DBA-H1",
    ] {
        assert!(matrix.contains(&format!("| {id} |")), "matrix row {id}");
    }
    assert!(exists("AI/walkthroughs/437_remote_device_bound_auth.md"));
    assert!(read("Docs/COMPANION_CREDENTIALS_CRATE.md").contains("device_bound"));
}
