//! GitHub #645 (XLOG-04): `Debug` of a preview frame never prints its pixel bytes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_protocol::types::PreviewResponse;

#[test]
fn test_xlog04_preview_response_debug_redacts_pixels() {
    let preview = PreviewResponse {
        version: 1,
        sequence: 9,
        width: 4,
        height: 4,
        format: 1,
        timestamp_monotonic_ns: 5,
        data: vec![0xCD; 16],
    };
    let text = format!("{preview:?}");
    assert!(!text.contains("205"), "pixel bytes leaked: {text}");
    assert!(text.contains("REDACTED"));
    assert!(text.contains("16 bytes"));
    assert!(text.contains("sequence: 9"));
    assert!(!format!("{preview:#?}").contains("205"));
}
