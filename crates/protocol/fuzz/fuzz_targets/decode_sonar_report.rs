#![no_main]

use libfuzzer_sys::fuzz_target;
use soos_protocol::message::{decode_client_message, MessageError};
use soos_protocol::sonar::{decode_sonar_report, SonarReport, MESSAGE_TAG_SONAR_REPORT};

// GitHub #819 PR 3: the sonar report decoders must never panic; a decoded body round-trips
// byte for byte; the same bytes under the sonar tag decode as that report or are refused, and
// the client classifier never decodes a sonar-tagged payload.
fuzz_target!(|data: &[u8]| {
    let body = SonarReport::decode_body(data);
    if let Ok(report) = body {
        assert_eq!(report.encode_body().as_slice(), data);
    }
    let _ = decode_sonar_report(data);
    let mut tagged = data.to_vec();
    tagged.push(MESSAGE_TAG_SONAR_REPORT);
    assert_eq!(decode_sonar_report(&tagged).ok(), body.ok());
    assert_eq!(
        decode_client_message(&tagged),
        Err(MessageError::UnknownTag(MESSAGE_TAG_SONAR_REPORT))
    );
});
