//! GitHub #527 (ENRL-04): template metadata never reaches the root terminal raw.
//!
//! - `soos-enroll list` table rows replace control characters (ANSI/OSC escapes) of the
//!   username, model identifier and model version.
//! - `import` refuses a CBOR template whose `model_version` holds a control character or is
//!   longer than `MAX_MODEL_VERSION_LEN`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_enrollment_cli::service::{
    format_enrolled_table_row, validate_model_version, EnrolledUserSummary, MAX_MODEL_VERSION_LEN,
};

fn summary(model_version: &str) -> EnrolledUserSummary {
    EnrolledUserSummary {
        uid: 1000,
        username: "ali\u{1b}[2Jce".into(),
        model_id: "arc\u{9b}face".into(),
        model_version: model_version.into(),
        enrollment_timestamp: 1,
        embedding_dim: 512,
    }
}

#[test]
fn test_enrl04_table_row_strips_control_characters() {
    let row = format_enrolled_table_row(&summary("1\u{1b}]0;owned\u{7}"));
    assert!(
        !row.chars().any(char::is_control),
        "control char leaked: {row:?}"
    );
    assert!(row.contains("1000"));
    assert!(row.contains("owned"), "printable text is kept");
}

#[test]
fn test_enrl04_table_row_keeps_plain_metadata() {
    let row = format_enrolled_table_row(&EnrolledUserSummary {
        uid: 7,
        username: "bob".into(),
        model_id: "arcface".into(),
        model_version: "1.0".into(),
        enrollment_timestamp: 42,
        embedding_dim: 512,
    });
    for part in ["7", "bob", "arcface", "1.0", "42", "512"] {
        assert!(row.contains(part), "{part} missing from {row}");
    }
}

#[test]
fn test_enrl04_model_version_validation() {
    assert!(validate_model_version("1.0").is_ok());
    assert!(validate_model_version("2026.12-rc1").is_ok());
    assert!(validate_model_version("1\u{1b}[31m").is_err());
    assert!(validate_model_version("1\n2").is_err());
    assert!(validate_model_version(&"9".repeat(MAX_MODEL_VERSION_LEN)).is_ok());
    assert!(validate_model_version(&"9".repeat(MAX_MODEL_VERSION_LEN + 1)).is_err());
}

#[test]
fn test_enrl04_import_validates_model_version() {
    let src =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/service.rs")).unwrap();
    let start = src.find("if model_id != MODEL_ID_EMBEDDING {").unwrap();
    let tail = &src[start..];
    let end = tail
        .find("Ok((embedding, model_id, model_version))")
        .unwrap();
    assert!(
        tail[..end].contains("validate_model_version(&model_version)"),
        "import must validate the template model_version"
    );
}

#[test]
fn test_enrl04_main_prints_table_through_sanitizer() {
    let main =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/main.rs")).unwrap();
    assert!(main.contains("format_enrolled_table_row("));
    assert!(
        !main.contains("s.model_version,"),
        "raw model_version must not be printed"
    );
}
