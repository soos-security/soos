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
