//! GitHub #913 finding 4 (matrix THF2): the daemon applied `[proximity] tap_unlock` and
//! `tap_unlock_user` but warned at start that both keys were "not recognized and ignored"; the
//! same false warning hit `[pipeline.face_backoff] password_required_vetoes`. A key the daemon
//! reads must never be reported as unknown. The static side (every field of every
//! `*ConfigFile` struct is in the known-key table) is
//! `soos-invariants::daemon_known_keys_contract`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_daemon::config::DaemonConfig;

use crate::common::user;

fn unknown_key_warnings(config: &DaemonConfig) -> Vec<&String> {
    config
        .warnings
        .iter()
        .filter(|w| w.contains("not recognized"))
        .collect()
}

#[test]
fn test_thf2_every_proximity_key_is_known_and_applied() {
    let config = DaemonConfig::from_toml_str(
        "[proximity]\n\
         gate = \"off\"\n\
         walk_away_lock = false\n\
         walk_away_delay_s = 30\n\
         tap_unlock = true\n\
         tap_unlock_user = \"owner\"\n",
    )
    .unwrap();
    assert!(
        unknown_key_warnings(&config).is_empty(),
        "{:?}",
        config.warnings
    );
    assert!(config.proximity.tap_unlock);
    assert_eq!(config.proximity.tap_unlock_user, Some(user("owner")));
}

#[test]
fn test_thf2_tap_unlock_keys_alone_raise_no_warning() {
    for toml in [
        "[proximity]\ntap_unlock = true\n",
        "[proximity]\ntap_unlock = false\n",
        "[proximity]\ntap_unlock_user = \"owner\"\n",
    ] {
        let config = DaemonConfig::from_toml_str(toml).unwrap();
        assert!(
            unknown_key_warnings(&config).is_empty(),
            "{toml:?}: {:?}",
            config.warnings
        );
    }
}

#[test]
fn test_thf2_face_backoff_password_vetoes_is_known_and_applied() {
    let config =
        DaemonConfig::from_toml_str("[pipeline.face_backoff]\npassword_required_vetoes = 7\n")
            .unwrap();
    assert!(
        unknown_key_warnings(&config).is_empty(),
        "{:?}",
        config.warnings
    );
    assert_eq!(config.pipeline.face_backoff_password_required_vetoes, 7);
}

#[test]
fn test_thf2_a_misspelt_proximity_key_is_still_refused() {
    // `[proximity]` stays strict (`deny_unknown_fields`): a typo is an error, never a silent
    // default, whatever the warning table says.
    assert!(DaemonConfig::from_toml_str("[proximity]\ntap_unlok = true\n").is_err());
    assert!(DaemonConfig::from_toml_str("[proximity]\ntap_unlock_usr = \"owner\"\n").is_err());
}
