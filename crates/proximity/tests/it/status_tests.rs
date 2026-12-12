//! PXY24: the runtime status record the daemon writes and `soos-admin` reads (GitHub #683, ADR
//! 2026-12-12 "Proximity Gate and Walk-Away Lock").

use soos_proximity::{
    decode_status, encode_status, AdapterHealth, GateMode, PairingState, ProximityState,
    RuntimeStatus, StatusError, MAX_STATUS_LEN, STATUS_HEADER,
};

fn sample() -> RuntimeStatus {
    RuntimeStatus {
        gate: GateMode::FaceAndPresence,
        walk_away: true,
        pairing: PairingState::Paired,
        state: ProximityState::Near,
        adapter: AdapterHealth::Working,
    }
}

/// PXY24: the canonical form, and a round trip of every value.
#[test]
fn test_pxy24_canonical_form_and_round_trip() {
    assert_eq!(STATUS_HEADER, "soos-proximity-status v1");
    assert_eq!(
        encode_status(&sample()),
        "soos-proximity-status v1\ngate=face_and_presence\nwalk_away=on\npairing=paired\n\
         state=near\nadapter=working\n"
    );
    for gate in [
        GateMode::Off,
        GateMode::FaceAndPresence,
        GateMode::PresenceOnly,
    ] {
        for walk_away in [false, true] {
            for pairing in [
                PairingState::NotPaired,
                PairingState::Paired,
                PairingState::Invalid,
            ] {
                for state in [
                    ProximityState::Near,
                    ProximityState::Uncertain,
                    ProximityState::Away,
                ] {
                    for adapter in [
                        AdapterHealth::Unknown,
                        AdapterHealth::Working,
                        AdapterHealth::Off,
                        AdapterHealth::Missing,
                        AdapterHealth::Broken,
                    ] {
                        let status = RuntimeStatus {
                            gate,
                            walk_away,
                            pairing,
                            state,
                            adapter,
                        };
                        let text = encode_status(&status);
                        assert!(text.len() <= MAX_STATUS_LEN);
                        assert_eq!(decode_status(text.as_bytes()), Ok(status));
                    }
                }
            }
        }
    }
}

/// PXY24: anything but the canonical form is refused.
#[test]
fn test_pxy24_non_canonical_is_refused() {
    let good = encode_status(&sample());
    let cases: Vec<String> = vec![
        String::new(),
        good.replace("v1", "v2"),
        good.replace("gate=face_and_presence", "gate=on"),
        good.replace("gate=", "Gate="),
        good.replace("walk_away=on", "walk_away=true"),
        good.replace("pairing=paired", "pairing=yes"),
        good.replace("state=near", "state=NEAR"),
        good.replace("adapter=working", "adapter=fine"),
        good.replace('\n', "\r\n"),
        good.trim_end().to_string(),
        format!("{good}extra=1\n"),
        good.replacen("walk_away=on\n", "", 1),
        good.replace(
            "gate=face_and_presence\nwalk_away=on",
            "walk_away=on\ngate=face_and_presence",
        ),
    ];
    for case in cases {
        assert!(decode_status(case.as_bytes()).is_err(), "{case:?}");
    }
    assert_eq!(
        decode_status(&vec![b'a'; MAX_STATUS_LEN + 1]),
        Err(StatusError::TooLong)
    );
    assert!(decode_status(&[0xff, 0xfe]).is_err());
}

// ---------------------------------------------------------------------------------------------
// PXY41: the display vocabulary of the runtime status shared by `soos-admin` and `soos-gui`
// (GitHub #682 last code slice, spec `AI/architect_spec_proximity_gui_status.md`).
// ---------------------------------------------------------------------------------------------

use soos_proximity::{
    bluetooth_label, gate_effect, gate_view, pairing_label, phone_label, GateView, IgnoreReason,
    RefuseReason,
};

fn with(gate: GateMode, state: ProximityState, adapter: AdapterHealth) -> RuntimeStatus {
    RuntimeStatus {
        gate,
        walk_away: false,
        pairing: PairingState::Paired,
        state,
        adapter,
    }
}

const ALL_STATES: [ProximityState; 3] = [
    ProximityState::Near,
    ProximityState::Uncertain,
    ProximityState::Away,
];
const ALL_HEALTHS: [AdapterHealth; 5] = [
    AdapterHealth::Unknown,
    AdapterHealth::Working,
    AdapterHealth::Off,
    AdapterHealth::Missing,
    AdapterHealth::Broken,
];

/// PXY41: the gate view of every mode, state and adapter condition.
#[test]
fn test_pxy41_gate_view_covers_every_state() {
    let face = GateMode::FaceAndPresence;
    for state in ALL_STATES {
        for adapter in ALL_HEALTHS {
            assert_eq!(
                gate_view(&with(GateMode::Off, state, adapter)),
                GateView::Off,
                "gate off is off whatever the phone"
            );
        }
    }
    assert_eq!(
        gate_view(&with(face, ProximityState::Near, AdapterHealth::Working)),
        GateView::Open
    );
    assert_eq!(
        gate_view(&with(face, ProximityState::Away, AdapterHealth::Working)),
        GateView::Closed(RefuseReason::Away)
    );
    assert_eq!(
        gate_view(&with(
            face,
            ProximityState::Uncertain,
            AdapterHealth::Unknown
        )),
        GateView::Closed(RefuseReason::Uncertain)
    );
    for (adapter, reason) in [
        (AdapterHealth::Off, IgnoreReason::AdapterOff),
        (AdapterHealth::Missing, IgnoreReason::AdapterMissing),
        (AdapterHealth::Broken, IgnoreReason::AdapterBroken),
    ] {
        for state in ALL_STATES {
            for gate in [GateMode::FaceAndPresence, GateMode::PresenceOnly] {
                assert_eq!(
                    gate_view(&with(gate, state, adapter)),
                    GateView::Ignored(reason)
                );
            }
        }
    }
    // presence_only is shown through the presence path it gates.
    assert_eq!(
        gate_view(&with(
            GateMode::PresenceOnly,
            ProximityState::Away,
            AdapterHealth::Working
        )),
        GateView::Closed(RefuseReason::Away)
    );
    let mut unpaired = with(face, ProximityState::Uncertain, AdapterHealth::Unknown);
    unpaired.pairing = PairingState::NotPaired;
    assert_eq!(
        gate_view(&unpaired),
        GateView::Ignored(IgnoreReason::NotPaired)
    );
    let mut invalid = with(face, ProximityState::Near, AdapterHealth::Working);
    invalid.pairing = PairingState::Invalid;
    assert_eq!(
        gate_view(&invalid),
        GateView::Closed(RefuseReason::PairingInvalid)
    );
}

/// PXY41: the long labels (`soos-admin`) and the short labels (GUI row): an ignored gate is upper
/// case in both, and every label is a fixed text without a number.
#[test]
fn test_pxy41_gate_labels() {
    let face = GateMode::FaceAndPresence;
    assert_eq!(
        gate_effect(&with(face, ProximityState::Near, AdapterHealth::Working)),
        "open (phone near)"
    );
    assert_eq!(
        gate_effect(&with(face, ProximityState::Away, AdapterHealth::Working)),
        "closed (phone away)"
    );
    assert_eq!(
        gate_effect(&with(
            GateMode::Off,
            ProximityState::Away,
            AdapterHealth::Working
        )),
        "off"
    );
    assert!(
        gate_effect(&with(face, ProximityState::Away, AdapterHealth::Off))
            .starts_with("IGNORED (Bluetooth off")
    );
    assert_eq!(GateView::Off.short_label(), "off");
    assert_eq!(GateView::Open.short_label(), "open");
    assert_eq!(
        GateView::Ignored(IgnoreReason::AdapterOff).short_label(),
        "IGNORED: Bluetooth off"
    );
    assert_eq!(
        GateView::Ignored(IgnoreReason::AdapterMissing).short_label(),
        "IGNORED: no Bluetooth adapter"
    );
    assert_eq!(
        GateView::Ignored(IgnoreReason::AdapterBroken).short_label(),
        "IGNORED: Bluetooth errors"
    );
    assert_eq!(
        GateView::Ignored(IgnoreReason::NotPaired).short_label(),
        "IGNORED: no phone paired"
    );
    assert_eq!(
        GateView::Closed(RefuseReason::Away).short_label(),
        "closed: phone away"
    );
    assert_eq!(
        GateView::Closed(RefuseReason::Uncertain).short_label(),
        "closed: phone not detected"
    );
    assert_eq!(
        GateView::Closed(RefuseReason::PairingInvalid).short_label(),
        "closed: pairing invalid"
    );
    for state in ALL_STATES {
        for adapter in ALL_HEALTHS {
            for gate in [
                GateMode::Off,
                GateMode::FaceAndPresence,
                GateMode::PresenceOnly,
            ] {
                let status = with(gate, state, adapter);
                for label in [gate_effect(&status), gate_view(&status).short_label()] {
                    assert!(!label.chars().any(|c| c.is_ascii_digit()), "{label}");
                }
            }
        }
    }
}

/// PXY41: the pairing, phone and Bluetooth labels.
#[test]
fn test_pxy41_pairing_phone_and_bluetooth_labels() {
    assert_eq!(pairing_label(PairingState::NotPaired), "not paired");
    assert_eq!(pairing_label(PairingState::Paired), "paired");
    assert_eq!(pairing_label(PairingState::Invalid), "INVALID pairing");
    assert_eq!(phone_label(ProximityState::Near), "near");
    assert_eq!(phone_label(ProximityState::Uncertain), "not detected");
    assert_eq!(phone_label(ProximityState::Away), "away");
    assert_eq!(bluetooth_label(AdapterHealth::Unknown), "starting");
    assert_eq!(bluetooth_label(AdapterHealth::Working), "working");
    assert_eq!(bluetooth_label(AdapterHealth::Off), "off");
    assert_eq!(bluetooth_label(AdapterHealth::Missing), "no adapter");
    assert_eq!(bluetooth_label(AdapterHealth::Broken), "errors");
}
