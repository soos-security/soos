//! Contract tests of the opt-in device-bound credential policy of `soos-remote` (GitHub #354
//! Part 1, ADR 2026-12-18 "Device-Bound Phone Authentication for `soos-remote`", matrix
//! DBA1–DBA8).
//!
//! `device_bound_actions = ["unlock", "camera"]` in `remote.toml` makes `POST /api/unlock` and
//! `POST /api/camera/start` accept only an assertion from a credential that is not backup
//! eligible (`BE = 0`, a passkey that never leaves its device, a FIDO2 security key for
//! example). A synced passkey (`BE = 1`) is refused with `403 device_bound_required`, logind
//! and the camera are never reached, and the refusal is a counted failure. Sign-in, status and
//! lock keep accepting synced passkeys. Same deterministic harness as `auth_server_tests.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common::camera;
use crate::common::harness;
use crate::common::passkey;

use std::path::Path;

use camera::*;
use harness::*;
use passkey::*;
use soos_remote::config::{parse_config_with_android, ConfigError, LoadedConfig};
use soos_remote::credentials::device_bound::{
    is_device_bound, CredentialKind, DeviceBoundAction, DeviceBoundPolicy,
};
use soos_remote::{MAX_AUTH_FAILURES, MIN_UNLOCK_INTERVAL_MS};

const IP_A: &str = "203.0.113.10";

fn assert_result(r: &HttpResponse, status: u16, result: &str) {
    assert_eq!(
        (r.status, r.result_or_body()),
        (status, result.to_string()),
        "expected {status} {result}"
    );
    r.assert_mandatory_headers();
}

/// A device-bound passkey (a FIDO2 security key: `BE = 0`, `BS = 0`).
fn security_key() -> Authenticator {
    Authenticator::device(0x23, b"security-key-credential-id-00001")
}

/// The owner's synced passkey and a device-bound security key, both under the owner handle.
fn both_stored(owner: &Authenticator) -> StoreSetup {
    StoreSetup::Passkeys(vec![
        StoredPasskey::of(owner),
        StoredPasskey::of(&security_key()),
    ])
}

fn policy(unlock: bool, camera: bool) -> DeviceBoundPolicy {
    DeviceBoundPolicy { unlock, camera }
}

fn parse(extra: &str) -> Result<LoadedConfig, ConfigError> {
    parse_config_with_android(
        &format!("allowed_logins = [\"owner@example.com\"]\n{extra}"),
        Some(Path::new("/run/user/1000")),
    )
}

// ---------------------------------------------------------------------------------------
// DBA2 — configuration
// ---------------------------------------------------------------------------------------

/// DBA2: `device_bound_actions` is absent by default (policy off, the behaviour before the
/// key existed); each known action turns its own gate on; an unknown or repeated name, a
/// wrong case, a non-array or a non-string entry is a configuration error (`EXIT_CONFIG`).
#[test]
fn test_dba2_device_bound_actions_config_key() {
    assert_eq!(
        parse("").unwrap().device_bound,
        DeviceBoundPolicy::default()
    );
    assert_eq!(DeviceBoundPolicy::default(), policy(false, false));
    assert!(!DeviceBoundPolicy::default().is_enabled());
    assert_eq!(
        parse("device_bound_actions = []\n").unwrap().device_bound,
        policy(false, false)
    );
    assert_eq!(
        parse("device_bound_actions = [\"unlock\"]\n")
            .unwrap()
            .device_bound,
        policy(true, false)
    );
    assert_eq!(
        parse("device_bound_actions = [\"camera\"]\n")
            .unwrap()
            .device_bound,
        policy(false, true)
    );
    let both = parse("device_bound_actions = [\"camera\", \"unlock\"]\n")
        .unwrap()
        .device_bound;
    assert_eq!(both, policy(true, true));
    assert!(both.is_enabled());
    assert!(both.requires(DeviceBoundAction::Unlock));
    assert!(both.requires(DeviceBoundAction::Camera));
    assert!(!policy(false, true).requires(DeviceBoundAction::Unlock));
    assert!(!policy(true, false).requires(DeviceBoundAction::Camera));
    // The policy never changes the other settings.
    assert_eq!(
        parse("device_bound_actions = [\"unlock\", \"camera\"]\n")
            .unwrap()
            .remote,
        parse("").unwrap().remote
    );

    for (text, index) in [
        ("device_bound_actions = [\"login\"]\n", 0),
        ("device_bound_actions = [\"unlock\", \"lock\"]\n", 1),
        ("device_bound_actions = [\"Unlock\"]\n", 0),
        ("device_bound_actions = [\"\"]\n", 0),
        ("device_bound_actions = [\" unlock\"]\n", 0),
        ("device_bound_actions = [\"unlock\", \"unlock\"]\n", 1),
        (
            "device_bound_actions = [\"camera\", \"unlock\", \"camera\"]\n",
            2,
        ),
        ("device_bound_actions = [\"all\"]\n", 0),
    ] {
        assert_eq!(
            parse(text).unwrap_err(),
            ConfigError::InvalidDeviceBoundAction { index },
            "{text}"
        );
    }
    assert_eq!(
        ConfigError::InvalidDeviceBoundAction { index: 3 }.to_string(),
        "invalid device_bound_actions entry at index 3 (expected \"unlock\" or \"camera\", once each)"
    );
    for typed in [
        "device_bound_actions = \"unlock\"\n",
        "device_bound_actions = true\n",
        "device_bound_actions = [1]\n",
        "device_bound_actions = [[\"unlock\"]]\n",
    ] {
        assert_eq!(parse(typed).unwrap_err(), ConfigError::Syntax, "{typed}");
    }
}

/// DBA2: the pure policy parser (`soos-companion-credentials`) refuses at the first bad
/// entry and names its index only, never its text.
#[test]
fn test_dba2_policy_parser_is_strict() {
    let list = |items: &[&str]| -> Vec<String> { items.iter().map(|s| (*s).to_string()).collect() };
    assert_eq!(DeviceBoundPolicy::parse(&[]), Ok(policy(false, false)));
    assert_eq!(
        DeviceBoundPolicy::parse(&list(&["unlock", "camera"])),
        Ok(policy(true, true))
    );
    assert_eq!(DeviceBoundPolicy::parse(&list(&["nope", "unlock"])), Err(0));
    assert_eq!(
        DeviceBoundPolicy::parse(&list(&["camera", "camera"])),
        Err(1)
    );
    assert_eq!(
        DeviceBoundAction::parse("unlock"),
        Some(DeviceBoundAction::Unlock)
    );
    assert_eq!(
        DeviceBoundAction::parse("camera"),
        Some(DeviceBoundAction::Camera)
    );
    assert_eq!(DeviceBoundAction::parse("UNLOCK"), None);
    assert_eq!(DeviceBoundAction::Unlock.as_str(), "unlock");
    assert_eq!(DeviceBoundAction::Camera.as_str(), "camera");
}

/// DBA1: a credential is device-bound only when the stored record and the assertion both say
/// `BE = 0`; an unreadable assertion flag is never device-bound (fail closed). The kind label
/// of `soos-remote passkeys list` follows the stored BE flag.
#[test]
fn test_dba1_device_bound_decision_and_kind() {
    assert!(is_device_bound(false, Some(false)));
    assert!(!is_device_bound(false, Some(true)));
    assert!(!is_device_bound(true, Some(false)));
    assert!(!is_device_bound(true, Some(true)));
    assert!(!is_device_bound(false, None));
    assert!(!is_device_bound(true, None));
    assert_eq!(CredentialKind::of(true), CredentialKind::SyncedPasskey);
    assert_eq!(
        CredentialKind::of(false),
        CredentialKind::DeviceBoundPasskey
    );
    assert_eq!(CredentialKind::SyncedPasskey.as_str(), "passkey-synced");
    assert_eq!(
        CredentialKind::DeviceBoundPasskey.as_str(),
        "passkey-device-bound"
    );
}

// ---------------------------------------------------------------------------------------
// DBA3–DBA5 — unlock
// ---------------------------------------------------------------------------------------

/// DBA3: with `unlock` in the policy, a valid UV assertion of a synced passkey answers `403
/// device_bound_required` on the tailnet and on the Funnel, logind `Unlock` is never called;
/// the same ceremony with the device-bound security key unlocks on both paths.
#[tokio::test(start_paused = true)]
async fn test_dba3_unlock_requires_a_device_bound_credential_on_both_paths() {
    let owner = Authenticator::owner();
    let key = security_key();
    let h = Harness::start_with(Options {
        store: both_stored(&owner),
        device_bound: Some(policy(true, false)),
        ..Options::funnel()
    })
    .await;
    h.source.set_locked();

    // Tailnet.
    assert_result(
        &h.unlock_with(&Via::Tailnet, &owner).await,
        403,
        "device_bound_required",
    );
    assert!(h.source.unlock_ids().is_empty(), "logind is never called");
    assert_result(
        &h.unlock_with(&Via::Tailnet, &key).await,
        202,
        "unlock_requested",
    );
    assert_eq!(h.source.unlock_ids().len(), 1);
    h.advance_ms(MIN_UNLOCK_INTERVAL_MS + 1).await;

    // Funnel: the synced passkey still signs in (the session), but cannot unlock.
    let session = h.session(IP_A).await;
    assert_result(
        &h.unlock_with(&session, &owner).await,
        403,
        "device_bound_required",
    );
    assert_eq!(h.source.unlock_ids().len(), 1, "logind is never called");
    assert_result(
        &h.unlock_with(&session, &key).await,
        202,
        "unlock_requested",
    );
    assert_eq!(h.source.unlock_ids().len(), 2);
}

/// DBA4: every device-bound refusal is a counted failure of the unlock limiter key: after
/// `MAX_AUTH_FAILURES` refusals the key is locked out (`429 rate_limited`), even for the
/// security key, and logind is never called.
#[tokio::test(start_paused = true)]
async fn test_dba4_device_bound_refusals_are_counted_failures() {
    let owner = Authenticator::owner();
    let h = Harness::start_with(Options {
        store: both_stored(&owner),
        device_bound: Some(policy(true, true)),
        ..Options::funnel()
    })
    .await;
    h.source.set_locked();
    for _ in 0..MAX_AUTH_FAILURES {
        assert_result(
            &h.unlock_with(&Via::Tailnet, &owner).await,
            403,
            "device_bound_required",
        );
    }
    assert_result(&h.unlock_options(&Via::Tailnet).await, 429, "rate_limited");
    assert_result(
        &h.unlock_with(&Via::Tailnet, &security_key()).await,
        429,
        "rate_limited",
    );
    assert!(h.source.unlock_ids().is_empty());
}

/// DBA5: the policy on with no device-bound credential registered keeps unlock refused, never
/// open; with the policy off (absent or camera only) the synced passkey unlocks exactly as
/// before.
#[tokio::test(start_paused = true)]
async fn test_dba5_policy_without_device_bound_credential_fails_closed() {
    let h = Harness::start_with(Options {
        device_bound: Some(policy(true, false)),
        ..Options::funnel()
    })
    .await;
    h.source.set_locked();
    let owner = h.owner.clone();
    assert_result(
        &h.unlock_with(&Via::Tailnet, &owner).await,
        403,
        "device_bound_required",
    );
    let session = h.session(IP_A).await;
    assert_result(
        &h.unlock_with(&session, &owner).await,
        403,
        "device_bound_required",
    );
    assert!(h.source.unlock_ids().is_empty());

    for device_bound in [None, Some(policy(false, false)), Some(policy(false, true))] {
        let h = Harness::start_with(Options {
            device_bound,
            ..Options::funnel()
        })
        .await;
        h.source.set_locked();
        let owner = h.owner.clone();
        assert_result(
            &h.unlock_with(&Via::Tailnet, &owner).await,
            202,
            "unlock_requested",
        );
        assert_eq!(h.source.unlock_ids().len(), 1);
    }
}

/// DBA6: with the whole policy on, a synced passkey still signs in on the Funnel, reads the
/// status and the passkey list, and locks the PC.
#[tokio::test(start_paused = true)]
async fn test_dba6_synced_passkey_still_signs_in_reads_and_locks() {
    let owner = Authenticator::owner();
    let h = Harness::start_with(Options {
        store: both_stored(&owner),
        device_bound: Some(policy(true, true)),
        ..Options::funnel()
    })
    .await;
    let session = h.session(IP_A).await;
    assert_eq!(h.get_via(&session, "/api/status").await.status, 200);
    let tailnet = h.tailnet_session().await;
    assert_eq!(h.get_via(&tailnet, "/api/status").await.status, 200);
    let passkeys = h.get_via(&tailnet, "/api/passkeys").await;
    assert_eq!(passkeys.status, 200);
    let list = passkeys.json()["passkeys"].as_array().unwrap().clone();
    assert_eq!(list[0]["backup"], "synced");
    assert_eq!(list[1]["backup"], "device_bound");
    let lock = h
        .send(
            &session,
            "POST",
            "/api/lock",
            &[("X-Soos-Action", "lock")],
            None,
        )
        .await;
    assert_result(&lock, 202, "lock_requested");
    assert_eq!(h.source.lock_ids().len(), 1);
}

// ---------------------------------------------------------------------------------------
// DBA7 — live camera view
// ---------------------------------------------------------------------------------------

/// DBA7: with `camera` in the policy, starting the live camera view with a synced passkey
/// answers `403 device_bound_required` on the tailnet and on the Funnel and never builds a
/// preview source; the security key starts the view. With `unlock` only, the synced passkey
/// still starts the view.
#[tokio::test(start_paused = true)]
async fn test_dba7_camera_start_requires_a_device_bound_credential() {
    let owner = Authenticator::owner();
    let key = security_key();
    let spy = SourceSpy::increasing();
    let h = start_camera(
        Options {
            store: both_stored(&owner),
            device_bound: Some(policy(false, true)),
            ..Options::funnel()
        },
        camera_on_funnel(),
        &spy,
        None,
    )
    .await;
    assert_result(
        &camera_start_with(&h, &Via::Tailnet, &owner).await,
        403,
        "device_bound_required",
    );
    let session = h.session(IP_A).await;
    assert_result(
        &camera_start_with(&h, &session, &owner).await,
        403,
        "device_bound_required",
    );
    assert_eq!(spy.built(), 0, "the camera is never reached");
    let started = camera_start_with(&h, &session, &key).await;
    assert_eq!(started.status, 200, "{}", started.result_or_body());
    assert_eq!(started.result(), "view_ready");

    let spy = SourceSpy::increasing();
    let h = start_camera(
        Options {
            store: both_stored(&owner),
            device_bound: Some(policy(true, false)),
            ..Options::funnel()
        },
        camera_on(),
        &spy,
        None,
    )
    .await;
    let started = camera_start_with(&h, &Via::Tailnet, &owner).await;
    assert_eq!(started.status, 200, "{}", started.result_or_body());
    assert_eq!(started.result(), "view_ready");
}

/// DBA7: camera device-bound refusals count against the same limiter key as unlock.
#[tokio::test(start_paused = true)]
async fn test_dba7_camera_refusals_are_counted_failures() {
    let owner = Authenticator::owner();
    let spy = SourceSpy::increasing();
    let h = start_camera(
        Options {
            store: both_stored(&owner),
            device_bound: Some(policy(true, true)),
            ..Options::funnel()
        },
        camera_on(),
        &spy,
        None,
    )
    .await;
    for _ in 0..MAX_AUTH_FAILURES {
        assert_result(
            &camera_start_with(&h, &Via::Tailnet, &owner).await,
            403,
            "device_bound_required",
        );
    }
    assert_result(&h.unlock_options(&Via::Tailnet).await, 429, "rate_limited");
    assert_eq!(spy.built(), 0);
}

/// DBA9 (candid review): a device-bound refusal still stores the valid assertion's sign
/// counter, on unlock and on camera start, so a later assertion with a lower counter (a
/// cloned authenticator) is refused as before.
#[tokio::test(start_paused = true)]
async fn test_dba9_refusal_still_stores_the_sign_counter() {
    let owner = Authenticator::owner();
    let spy = SourceSpy::increasing();
    let h = start_camera(
        Options {
            store: both_stored(&owner),
            device_bound: Some(policy(true, true)),
            ..Options::funnel()
        },
        camera_on(),
        &spy,
        None,
    )
    .await;
    h.source.set_locked();
    let stored_count = |h: &Harness| h.store_json_value()["passkeys"][0]["sign_count"].clone();
    assert_eq!(stored_count(&h), 0);

    let c = h.challenge_of(&h.unlock_options(&Via::Tailnet).await);
    let body = h.assertion(&owner, &c, owner.flags(), 5, Some(&OWNER_HANDLE));
    assert_result(
        &h.post_unlock(&Via::Tailnet, Some(&body)).await,
        403,
        "device_bound_required",
    );
    assert_eq!(stored_count(&h), 5, "the unlock refusal stores the counter");

    let c = h.challenge_of(&camera_options(&h, &Via::Tailnet).await);
    let body = h.assertion(&owner, &c, owner.flags(), 9, Some(&OWNER_HANDLE));
    assert_result(
        &camera_start(&h, &Via::Tailnet, Some(&body)).await,
        403,
        "device_bound_required",
    );
    assert_eq!(stored_count(&h), 9, "the camera refusal stores the counter");

    // A lower counter is now a regression: rejected, not device_bound_required.
    let c = h.challenge_of(&h.unlock_options(&Via::Tailnet).await);
    let body = h.assertion(&owner, &c, owner.flags(), 7, Some(&OWNER_HANDLE));
    assert_result(
        &h.post_unlock(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert!(h.source.unlock_ids().is_empty());
    assert_eq!(spy.built(), 0);
}
