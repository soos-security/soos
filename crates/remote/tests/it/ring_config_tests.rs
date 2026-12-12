//! Configuration of the find-my-PC ring (GitHub #678, spec `AI/architect_spec_remote_ring.md`
//! section 8.6, matrix RNG15). Pure parsing over text.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::Path;

use soos_remote::config::{parse_config, ConfigError, RemoteConfig};

const RUNTIME_DIR: &str = "/run/user/1000";
const LOGINS: &str = "allowed_logins = [\"owner@example.com\"]\n";
const RP: &str = "rp_id = \"pc.tail1234.ts.net\"\n";

fn parse(extra: &str) -> Result<RemoteConfig, ConfigError> {
    parse_config(&format!("{LOGINS}{extra}"), Some(Path::new(RUNTIME_DIR)))
}

#[test]
fn test_rng_ring_is_off_by_default() {
    assert!(!parse("").unwrap().ring.enabled);
    assert!(!parse(RP).unwrap().ring.enabled);
    assert!(!parse("ring = false\n").unwrap().ring.enabled);
    assert!(!parse(&format!("{RP}ring = false\n")).unwrap().ring.enabled);
}

#[test]
fn test_rng_ring_on_with_rp_id() {
    assert!(parse(&format!("{RP}ring = true\n")).unwrap().ring.enabled);
    // Funnel follows allow_funnel and nothing else: there is no ring_funnel key.
    assert!(
        parse(&format!("{RP}allow_funnel = true\nring = true\n"))
            .unwrap()
            .ring
            .enabled
    );
}

/// RNG15: a ring without passkeys is a configuration error (the process exits 78).
#[test]
fn test_rng_ring_requires_rp_id_exit_78() {
    assert_eq!(
        parse("ring = true\n").map(|c| c.ring.enabled),
        Err(ConfigError::RingRequiresRpId)
    );
    assert_eq!(
        ConfigError::RingRequiresRpId.to_string(),
        "ring requires rp_id"
    );
    // Off needs nothing.
    assert!(parse("ring = false\n").is_ok());
}

#[test]
fn test_rng_ring_has_no_volume_duration_or_funnel_keys() {
    for key in [
        "ring_funnel = true\n",
        "ring_volume = 50\n",
        "ring_duration = 30\n",
        "ring_volume_percent = 50\n",
        "ring_duration_s = 30\n",
    ] {
        assert!(
            parse(&format!("{RP}ring = true\n{key}")).is_err(),
            "{key} must be an unknown key"
        );
    }
}

#[test]
fn test_rng_ring_must_be_a_boolean() {
    for bad in ["ring = \"true\"\n", "ring = 1\n", "ring = []\n"] {
        assert!(parse(&format!("{RP}{bad}")).is_err(), "{bad}");
    }
}
