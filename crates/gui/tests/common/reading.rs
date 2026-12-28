//! What the app reads about a PC where everything is installed (GitHub #920).

#![allow(
    dead_code,
    reason = "Shared test helper: each suite uses the parts it needs"
)]

use std::collections::BTreeMap;

use soos_gui::onboarding::{FeatureSnapshot, RemoteConfigState, RemoteKeys, UnitState};
use soos_gui::settings_state::Reading;
use soos_lock_eyes::{LockEyes, OffReason};
use soos_settings::{read_daemon, read_lights, read_remote, Account, Fact, Known, Value};

const ALICE: Account<'_> = Account {
    uid: 1000,
    name: "alice",
};

/// A PC where everything is installed, as its files say it.
pub fn reading(daemon: &str, remote: &str) -> Reading {
    let mut values = read_daemon(daemon, &ALICE);
    values.append(&mut read_remote(remote));
    values.append(&mut read_lights(""));
    for (name, on) in [
        ("flag.disabled", true),
        ("flag.presence.disable", true),
        ("flag.gdm.disable", true),
        ("flag.lockwidget.disable", true),
        ("rule.network-lock", false),
        ("unit.soos-remote", true),
        ("unit.soos-lights", false),
        ("alarm.armed", false),
        ("lock-eyes.enabled", false),
    ] {
        values.insert(name, Value::Switch(on));
    }
    values.insert("alarm.threshold", Value::Number(3));
    values.insert("lock-screen.design", Value::Word("banner"));
    let facts = BTreeMap::from([
        (Fact::ServiceRuns, true),
        (Fact::CompanionInstalled, true),
        (Fact::CompanionAllowed, true),
        (Fact::GdmUsed, true),
        (Fact::GdmCallsSoos, true),
        (Fact::Quickshell, false),
        (Fact::CardOnLockScreen, true),
    ]);
    let features = FeatureSnapshot {
        global_disabled: Some(false),
        presence_disabled: Some(false),
        network_lock_installed: Some(false),
        network_lock_rfkill_installed: Some(false),
        daemon_presence_enabled: Some(true),
        daemon_remote_view: Some(false),
        daemon_running: Some(true),
        remote_unit: UnitState::Active,
        remote_config: RemoteConfigState::Keys(RemoteKeys::default()),
        running_as_root: false,
    };
    Reading {
        features,
        known: Known { values, facts },
        alarm: None,
        threshold: None,
        eyes: LockEyes::Off(OffReason::NotConfigured),
        design_refused: false,
        phones: None,
        devices: None,
        protected: false,
        thresholds: None,
    }
}
