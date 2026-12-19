//! SAH12: the verdict message: strict fixed encoding, verdict mapping and the restrict-only hints.

use proptest::prelude::*;
use soos_sonar::{SonarHint, UnknownCause, Verdict};
use soos_sonar_helper::message::{
    ReportDecodeError, ReportUnknown, ReportVerdict, SonarReport, REPORT_LEN, REPORT_MAGIC,
    REPORT_VERSION,
};

fn all_verdicts() -> Vec<ReportVerdict> {
    let mut all = vec![
        ReportVerdict::Present,
        ReportVerdict::Absent,
        ReportVerdict::Approaching,
        ReportVerdict::Leaving,
    ];
    for cause in [
        ReportUnknown::Settling,
        ReportUnknown::WrongLength,
        ReportUnknown::NonFinite,
        ReportUnknown::Clipped,
        ReportUnknown::Silent,
        ReportUnknown::OutputChanged,
        ReportUnknown::RouteNotInternal,
        ReportUnknown::AudioUnavailable,
    ] {
        all.push(ReportVerdict::Unknown(cause));
    }
    all
}

/// SAH12: every verdict round-trips through the 8-byte encoding.
#[test]
fn test_sah12_reports_round_trip() {
    for (i, verdict) in all_verdicts().into_iter().enumerate() {
        let report = SonarReport {
            seq: u32::MAX - i as u32,
            verdict,
        };
        let bytes = report.encode();
        assert_eq!(bytes.len(), REPORT_LEN);
        assert_eq!(bytes[0], REPORT_MAGIC);
        assert_eq!(bytes[1], REPORT_VERSION);
        assert_eq!(SonarReport::decode(&bytes), Ok(report));
        assert!(report.line().starts_with("verdict "));
        assert!(!report.line().chars().any(|c| c.is_ascii_digit()));
    }
}

/// SAH12: decoding is strict.
#[test]
fn test_sah12_decoding_is_strict() {
    let good = SonarReport {
        seq: 7,
        verdict: ReportVerdict::Present,
    }
    .encode();
    assert_eq!(
        SonarReport::decode(&good[..7]),
        Err(ReportDecodeError::Length)
    );
    assert_eq!(
        SonarReport::decode(&[good.as_slice(), &[0]].concat()),
        Err(ReportDecodeError::Length)
    );
    let mut bad = good;
    bad[0] = 0;
    assert_eq!(SonarReport::decode(&bad), Err(ReportDecodeError::Header));
    let mut bad = good;
    bad[1] = 2;
    assert_eq!(SonarReport::decode(&bad), Err(ReportDecodeError::Header));
    for (verdict, cause) in [(0, 0), (1, 1), (5, 0), (5, 9), (6, 0)] {
        let mut bad = good;
        bad[2] = verdict;
        bad[3] = cause;
        assert_eq!(SonarReport::decode(&bad), Err(ReportDecodeError::Verdict));
    }
}

/// SAH12: the hints are those of `soos_sonar::hint_for`; every helper `Unknown` is camera-only,
/// so no report can grant anything.
#[test]
fn test_sah12_hints_are_restrict_only() {
    assert_eq!(
        ReportVerdict::from(Verdict::Present).hint(),
        SonarHint::CameraMayStayOff
    );
    assert_eq!(
        ReportVerdict::from(Verdict::Absent).hint(),
        SonarHint::ConfirmAbsenceWithCamera
    );
    assert_eq!(
        ReportVerdict::from(Verdict::Leaving).hint(),
        SonarHint::ConfirmAbsenceWithCamera
    );
    assert_eq!(
        ReportVerdict::from(Verdict::Approaching).hint(),
        SonarHint::WakeCameraForArrival
    );
    assert_eq!(
        ReportVerdict::from(Verdict::Unknown(UnknownCause::OutputChanged)),
        ReportVerdict::Unknown(ReportUnknown::OutputChanged)
    );
    for verdict in all_verdicts() {
        if let ReportVerdict::Unknown(_) = verdict {
            assert_eq!(verdict.hint(), SonarHint::CameraOnly);
        }
    }
}

proptest! {
    /// SAH12: arbitrary bytes never panic the decoder, and whatever decodes re-encodes to the
    /// same bytes.
    #[test]
    fn test_sah12_decode_arbitrary_bytes(bytes in proptest::collection::vec(any::<u8>(), 0..16)) {
        if let Ok(report) = SonarReport::decode(&bytes) {
            let encoded = report.encode();
            prop_assert_eq!(encoded.as_slice(), bytes.as_slice());
        }
    }
}
