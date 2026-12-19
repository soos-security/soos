//! EYM1: stored-ZIP member lookup of the `.task` bundle.

use soos_tflite_onnx::{bundle_member, ConvertError, MAX_BUNDLE_BYTES};

use crate::tflite_builder::{stored_zip, stored_zip_with_method};

#[test]
fn test_eym1_returns_the_exact_bytes_of_a_stored_member() {
    let zip = stored_zip(&[("a.tflite", b"first"), ("b.tflite", b"second member")]);
    assert_eq!(bundle_member(&zip, "a.tflite").unwrap(), b"first");
    assert_eq!(bundle_member(&zip, "b.tflite").unwrap(), b"second member");
}

#[test]
fn test_eym1_missing_duplicate_and_compressed_members_are_refused() {
    let zip = stored_zip(&[("a.tflite", b"x")]);
    assert!(matches!(
        bundle_member(&zip, "b.tflite"),
        Err(ConvertError::Bundle(_))
    ));
    let twice = stored_zip(&[("a.tflite", b"x"), ("a.tflite", b"y")]);
    assert!(matches!(
        bundle_member(&twice, "a.tflite"),
        Err(ConvertError::Bundle(_))
    ));
    let deflated = stored_zip_with_method(&[("a.tflite", b"x")], 8);
    assert!(matches!(
        bundle_member(&deflated, "a.tflite"),
        Err(ConvertError::Bundle(_))
    ));
}

#[test]
fn test_eym1_truncated_garbage_and_oversized_bundles_are_refused() {
    let zip = stored_zip(&[("a.tflite", b"payload")]);
    for cut in 0..zip.len() {
        assert!(
            bundle_member(&zip[..cut], "a.tflite").is_err(),
            "cut at {cut}"
        );
    }
    assert!(bundle_member(b"not a zip archive at all, just text", "a").is_err());
    let huge = vec![0u8; MAX_BUNDLE_BYTES + 1];
    assert!(matches!(
        bundle_member(&huge, "a"),
        Err(ConvertError::Bounds(_))
    ));
}

#[test]
fn test_eym1_member_offsets_outside_the_archive_are_refused() {
    let mut zip = stored_zip(&[("a.tflite", b"payload")]);
    // Point the central directory's local-header offset past the end.
    let central = zip.len() - 22 - (46 + "a.tflite".len());
    zip[central + 42..central + 46].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
    assert!(bundle_member(&zip, "a.tflite").is_err());
}
