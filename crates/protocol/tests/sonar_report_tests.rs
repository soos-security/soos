//! SPI1: the sonar verdict report (GitHub #819 PR 3, `Docs/IPC_PROTOCOL.md` §16) — the tag
//! selects it, the fixed 8-byte body decodes strictly (length, header, codes, no cause on a
//! definite verdict), the frame is exactly 13 bytes, the client classifier refuses its tag (it is
//! never a `Request` or an `Event`), and the decoders never panic on arbitrary input.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests use assertions, unwrap and slicing"
)]

use proptest::prelude::*;
use soos_protocol::message::{decode_client_message, MessageError};
use soos_protocol::sonar::{
    decode_sonar_report, SonarReport, SonarReportError, SonarUnknownCause, SonarVerdict,
    MESSAGE_TAG_SONAR_REPORT, SONAR_REPORT_FRAME_LEN, SONAR_REPORT_LEN, SONAR_REPORT_MAGIC,
    SONAR_REPORT_VERSION,
};

fn all_verdicts() -> Vec<SonarVerdict> {
    let mut all = vec![
        SonarVerdict::Present,
        SonarVerdict::Absent,
        SonarVerdict::Approaching,
        SonarVerdict::Leaving,
    ];
    for cause in [
        SonarUnknownCause::Settling,
        SonarUnknownCause::WrongLength,
        SonarUnknownCause::NonFinite,
        SonarUnknownCause::Clipped,
        SonarUnknownCause::Silent,
        SonarUnknownCause::OutputChanged,
        SonarUnknownCause::RouteNotInternal,
        SonarUnknownCause::AudioUnavailable,
    ] {
        all.push(SonarVerdict::Unknown(cause));
    }
    all
}

/// The payload of a frame (without the 4-byte length prefix).
fn payload(frame: &[u8]) -> &[u8] {
    &frame[4..]
}

#[test]
fn test_spi1_constants_and_frame_layout() {
    assert_eq!(MESSAGE_TAG_SONAR_REPORT, 0xA4);
    assert_eq!(SONAR_REPORT_LEN, 8);
    assert_eq!(SONAR_REPORT_FRAME_LEN, 13);
    let report = SonarReport {
        seq: 0x0102_0304,
        verdict: SonarVerdict::Present,
    };
    let frame = report.encode_frame();
    assert_eq!(
        frame,
        [
            0,
            0,
            0,
            9,
            SONAR_REPORT_MAGIC,
            SONAR_REPORT_VERSION,
            1,
            0,
            4,
            3,
            2,
            1,
            0xA4
        ]
    );
}

#[test]
fn test_spi1_every_verdict_round_trips_through_the_classifier() {
    for (i, verdict) in all_verdicts().into_iter().enumerate() {
        let report = SonarReport {
            seq: u32::try_from(i).unwrap().wrapping_mul(0x9E37_79B9),
            verdict,
        };
        assert_eq!(SonarReport::decode_body(&report.encode_body()), Ok(report));
        let frame = report.encode_frame();
        assert_eq!(decode_sonar_report(payload(&frame)), Ok(report));
        assert!(!verdict.class().chars().any(|c| c.is_ascii_digit()));
    }
}

#[test]
fn test_spi1_strict_body_decoding() {
    let good = SonarReport {
        seq: 7,
        verdict: SonarVerdict::Absent,
    }
    .encode_body();
    assert_eq!(
        SonarReport::decode_body(&good[..7]),
        Err(SonarReportError::Length)
    );
    assert_eq!(
        SonarReport::decode_body(&[good.as_slice(), &[0]].concat()),
        Err(SonarReportError::Length)
    );
    assert_eq!(SonarReport::decode_body(&[]), Err(SonarReportError::Length));
    let mut bad = good;
    bad[0] = b'T';
    assert_eq!(
        SonarReport::decode_body(&bad),
        Err(SonarReportError::Header)
    );
    let mut bad = good;
    bad[1] = 2;
    assert_eq!(
        SonarReport::decode_body(&bad),
        Err(SonarReportError::Header)
    );
    // A cause on a definite verdict, an Unknown without a cause, unknown codes.
    for (verdict, cause) in [
        (1, 1),
        (2, 8),
        (4, 3),
        (5, 0),
        (5, 9),
        (0, 0),
        (6, 0),
        (255, 255),
    ] {
        let mut bad = good;
        bad[2] = verdict;
        bad[3] = cause;
        assert_eq!(
            SonarReport::decode_body(&bad),
            Err(SonarReportError::Verdict),
            "({verdict}, {cause})"
        );
    }
}

#[test]
fn test_spi1_malformed_tagged_frames_are_refused() {
    let report = SonarReport {
        seq: 1,
        verdict: SonarVerdict::Leaving,
    };
    let frame = report.encode_frame();
    let body = payload(&frame);
    // A short body, a long body, a doubled tag, a wrong header.
    let short = [&body[..7], &[MESSAGE_TAG_SONAR_REPORT]].concat();
    let long = [&body[..8], &[0, MESSAGE_TAG_SONAR_REPORT]].concat();
    let doubled = [body, &[MESSAGE_TAG_SONAR_REPORT]].concat();
    let mut header = body.to_vec();
    header[0] = 0;
    for bad in [short, long, doubled, header] {
        assert_eq!(decode_sonar_report(&bad), Err(MessageError::Malformed));
    }
    // Empty, the bare tag, an untagged body, and the body under another tag.
    assert_eq!(decode_sonar_report(&[]), Err(MessageError::Empty));
    assert_eq!(
        decode_sonar_report(&[MESSAGE_TAG_SONAR_REPORT]),
        Err(MessageError::Malformed)
    );
    assert_eq!(
        decode_sonar_report(&body[..8]),
        Err(MessageError::Malformed),
        "the last body byte is no tag"
    );
    let mut other = body.to_vec();
    *other.last_mut().unwrap() = 0xA5;
    assert_eq!(
        decode_sonar_report(&other),
        Err(MessageError::UnknownTag(0xA5))
    );
}

#[test]
fn test_spi1_report_is_never_a_request_or_an_event() {
    for verdict in all_verdicts() {
        for seq in [0, 1, 0x7f, 0x80, u32::MAX] {
            let frame = SonarReport { seq, verdict }.encode_frame();
            assert_eq!(
                decode_client_message(payload(&frame)),
                Err(MessageError::UnknownTag(MESSAGE_TAG_SONAR_REPORT)),
                "the client classifier never decodes a sonar report"
            );
        }
    }
}

proptest! {
    #[test]
    fn prop_spi1_decoders_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..32)) {
        let body = SonarReport::decode_body(&bytes);
        if let Ok(report) = body {
            prop_assert_eq!(report.encode_body().to_vec(), bytes.clone());
        }
        let _ = decode_sonar_report(&bytes);
        let mut tagged = bytes.clone();
        tagged.push(MESSAGE_TAG_SONAR_REPORT);
        match decode_sonar_report(&tagged) {
            Ok(report) => prop_assert_eq!(report.encode_body().to_vec(), bytes),
            Err(err) => prop_assert_eq!(err, MessageError::Malformed),
        }
        prop_assert_eq!(
            decode_client_message(&tagged),
            Err(MessageError::UnknownTag(MESSAGE_TAG_SONAR_REPORT))
        );
    }

    #[test]
    fn prop_spi1_seq_round_trips(seq in any::<u32>(), index in 0_usize..12) {
        let verdict = all_verdicts()[index];
        let report = SonarReport { seq, verdict };
        prop_assert_eq!(SonarReport::decode_body(&report.encode_body()), Ok(report));
    }
}
