//! GitHub #645 (XLOG-04): `Debug` of a camera frame never prints its pixel bytes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_frame::{Frame, PixelFormat};

#[test]
fn test_xlog04_frame_debug_redacts_pixels() {
    let frame = Frame::new(vec![0xAB; 64], 8, 8, 42, PixelFormat::Grey, 7);
    let text = format!("{frame:?}");
    assert!(!text.contains("171"), "pixel bytes leaked: {text}");
    assert!(!text.contains("0xab") && !text.contains("0xAB"));
    assert!(text.contains("REDACTED"));
    assert!(text.contains("64 bytes"));
    assert!(text.contains("width: 8") && text.contains("sequence: 7"));
    let pretty = format!("{frame:#?}");
    assert!(!pretty.contains("171"));
}
