//! PXY22: gate decisions for every mode, path, pairing, state and adapter condition (GitHub #683,
//! ADR 2026-12-12 "Proximity Gate and Walk-Away Lock").

use soos_proximity::{
    decide, AdapterHealth, GateDecision, GateInputs, GateMode, GatePath, IgnoreReason,
    PairingState, ProximityState, RefuseReason,
};

const MODES: [GateMode; 3] = [
    GateMode::Off,
    GateMode::FaceAndPresence,
    GateMode::PresenceOnly,
];
const PATHS: [GatePath; 2] = [GatePath::Face, GatePath::Presence];
const STATES: [ProximityState; 3] = [
    ProximityState::Near,
    ProximityState::Uncertain,
    ProximityState::Away,
];
const HEALTHS: [AdapterHealth; 5] = [
    AdapterHealth::Unknown,
    AdapterHealth::Working,
    AdapterHealth::Off,
    AdapterHealth::Missing,
    AdapterHealth::Broken,
];
const PAIRINGS: [PairingState; 3] = [
    PairingState::NotPaired,
    PairingState::Paired,
    PairingState::Invalid,
];

fn inputs(
    mode: GateMode,
    pairing: PairingState,
    state: ProximityState,
    health: AdapterHealth,
) -> GateInputs {
    GateInputs {
        mode,
        pairing,
        state,
        health,
    }
}

fn covers(mode: GateMode, path: GatePath) -> bool {
    matches!(
        (mode, path),
        (GateMode::FaceAndPresence, _) | (GateMode::PresenceOnly, GatePath::Presence)
    )
}

/// PXY22: the default mode is off and every input combination answers `NotGated` with it.
#[test]
fn test_pxy22_default_mode_is_off_and_never_gates() {
    assert_eq!(GateMode::default(), GateMode::Off);
    for path in PATHS {
        for pairing in PAIRINGS {
            for state in STATES {
                for health in HEALTHS {
                    let decision = decide(inputs(GateMode::Off, pairing, state, health), path);
                    assert_eq!(decision, GateDecision::NotGated);
                    assert!(decision.allows());
                }
            }
        }
    }
}

/// PXY22: `presence_only` never gates the face path; `face_and_presence` gates both.
#[test]
fn test_pxy22_mode_coverage() {
    let away = |mode, path| {
        decide(
            inputs(
                mode,
                PairingState::Paired,
                ProximityState::Away,
                AdapterHealth::Working,
            ),
            path,
        )
    };
    assert_eq!(
        away(GateMode::PresenceOnly, GatePath::Face),
        GateDecision::NotGated
    );
    assert_eq!(
        away(GateMode::PresenceOnly, GatePath::Presence),
        GateDecision::Refuse(RefuseReason::Away)
    );
    assert_eq!(
        away(GateMode::FaceAndPresence, GatePath::Face),
        GateDecision::Refuse(RefuseReason::Away)
    );
    assert_eq!(
        away(GateMode::FaceAndPresence, GatePath::Presence),
        GateDecision::Refuse(RefuseReason::Away)
    );
}

/// PXY22: with a working adapter (or before the first answer), only `Near` allows; `Away` and
/// `Uncertain` refuse.
#[test]
fn test_pxy22_working_adapter_only_near_allows() {
    for mode in [GateMode::FaceAndPresence, GateMode::PresenceOnly] {
        for path in PATHS.into_iter().filter(|p| covers(mode, *p)) {
            for health in [AdapterHealth::Working, AdapterHealth::Unknown] {
                let d = |state| decide(inputs(mode, PairingState::Paired, state, health), path);
                assert_eq!(d(ProximityState::Near), GateDecision::Allow);
                assert_eq!(
                    d(ProximityState::Uncertain),
                    GateDecision::Refuse(RefuseReason::Uncertain)
                );
                assert_eq!(
                    d(ProximityState::Away),
                    GateDecision::Refuse(RefuseReason::Away)
                );
                assert!(d(ProximityState::Near).allows());
                assert!(!d(ProximityState::Uncertain).allows());
                assert!(!d(ProximityState::Away).allows());
            }
        }
    }
}

/// PXY22: Bluetooth off, missing or broken ignores the gate whatever the state (owner decision
/// of 2026-12-12: not fail closed).
#[test]
fn test_pxy22_unavailable_adapter_ignores_the_gate() {
    let cases = [
        (AdapterHealth::Off, IgnoreReason::AdapterOff),
        (AdapterHealth::Missing, IgnoreReason::AdapterMissing),
        (AdapterHealth::Broken, IgnoreReason::AdapterBroken),
    ];
    for (health, reason) in cases {
        assert!(health.is_unavailable());
        for mode in [GateMode::FaceAndPresence, GateMode::PresenceOnly] {
            for path in PATHS.into_iter().filter(|p| covers(mode, *p)) {
                for state in STATES {
                    let decision = decide(inputs(mode, PairingState::Paired, state, health), path);
                    assert_eq!(decision, GateDecision::Ignored(reason));
                    assert!(decision.allows());
                }
            }
        }
    }
    assert!(!AdapterHealth::Working.is_unavailable());
    assert!(!AdapterHealth::Unknown.is_unavailable());
}

/// PXY22: no paired device ignores the gate; an invalid pairing store refuses (fail closed),
/// before the adapter condition is looked at.
#[test]
fn test_pxy22_pairing_conditions() {
    for path in PATHS {
        for state in STATES {
            for health in HEALTHS {
                assert_eq!(
                    decide(
                        inputs(
                            GateMode::FaceAndPresence,
                            PairingState::NotPaired,
                            state,
                            health
                        ),
                        path
                    ),
                    GateDecision::Ignored(IgnoreReason::NotPaired)
                );
                assert_eq!(
                    decide(
                        inputs(
                            GateMode::FaceAndPresence,
                            PairingState::Invalid,
                            state,
                            health
                        ),
                        path
                    ),
                    GateDecision::Refuse(RefuseReason::PairingInvalid)
                );
            }
        }
    }
}

/// PXY22: only `Refuse` blocks, exhaustively over every input.
#[test]
fn test_pxy22_only_refuse_blocks() {
    for mode in MODES {
        for path in PATHS {
            for pairing in PAIRINGS {
                for state in STATES {
                    for health in HEALTHS {
                        let decision = decide(inputs(mode, pairing, state, health), path);
                        let refused = matches!(decision, GateDecision::Refuse(_));
                        assert_eq!(decision.allows(), !refused, "{decision:?}");
                        // A refusal needs a covering mode and either an invalid pairing or a
                        // paired device that is not near with a usable adapter.
                        if refused {
                            assert!(covers(mode, path));
                            assert!(
                                pairing == PairingState::Invalid
                                    || (pairing == PairingState::Paired
                                        && !health.is_unavailable()
                                        && state != ProximityState::Near)
                            );
                        }
                    }
                }
            }
        }
    }
}

/// PXY22: the mode parser accepts exactly the three documented values (ASCII case-insensitive)
/// and refuses anything else; names round-trip.
#[test]
fn test_pxy22_mode_parse_and_names() {
    for mode in MODES {
        assert_eq!(GateMode::parse(mode.as_str()), Some(mode));
        assert_eq!(
            GateMode::parse(&mode.as_str().to_ascii_uppercase()),
            Some(mode)
        );
    }
    assert_eq!(GateMode::Off.as_str(), "off");
    assert_eq!(GateMode::FaceAndPresence.as_str(), "face_and_presence");
    assert_eq!(GateMode::PresenceOnly.as_str(), "presence_only");
    for bad in [
        "",
        "on",
        "true",
        "face",
        "face-and-presence",
        " off",
        "off ",
        "presence",
        "face_only",
    ] {
        assert_eq!(GateMode::parse(bad), None, "{bad:?}");
    }
}

/// PXY22: stable names of the adapter health, pairing and decision reasons (status file, logs).
#[test]
fn test_pxy22_stable_names() {
    let health: Vec<_> = HEALTHS.iter().map(|h| h.as_str()).collect();
    assert_eq!(health, ["unknown", "working", "off", "missing", "broken"]);
    let pairing: Vec<_> = PAIRINGS.iter().map(|p| p.as_str()).collect();
    assert_eq!(pairing, ["not_paired", "paired", "invalid"]);
    assert_eq!(IgnoreReason::AdapterOff.as_str(), "bluetooth_off");
    assert_eq!(IgnoreReason::AdapterMissing.as_str(), "bluetooth_missing");
    assert_eq!(IgnoreReason::AdapterBroken.as_str(), "bluetooth_broken");
    assert_eq!(IgnoreReason::NotPaired.as_str(), "not_paired");
    assert_eq!(RefuseReason::Away.as_str(), "away");
    assert_eq!(RefuseReason::Uncertain.as_str(), "uncertain");
    assert_eq!(RefuseReason::PairingInvalid.as_str(), "pairing_invalid");
}
