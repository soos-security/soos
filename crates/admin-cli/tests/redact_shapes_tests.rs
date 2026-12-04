//! GitHub #496 (ADMN-02): `soos-admin logs` redaction covers the common secret shapes and
//! never passes terminal control characters through.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_admin_cli::redact::{default_redact, sanitize_log_line};

fn leaks(line: &str, secret: &str) {
    let out = default_redact(line);
    assert!(!out.contains(secret), "secret leaked: {out}");
}

#[test]
fn test_admn02_compound_keys_are_redacted() {
    leaks("refresh access_token=AAA111bbb", "AAA111bbb");
    leaks("refresh_token: RRR222", "RRR222");
    leaks("auth_token=ttt333", "ttt333");
    leaks("client_secret='ccc444'", "ccc444");
    leaks("api_token=aaa555", "aaa555");
    leaks("api_key=kkk666", "kkk666");
    leaks("apikey: kkk777", "kkk777");
    leaks("private_key=ppp888", "ppp888");
    leaks("credential=crd999", "crd999");
    leaks("cookie: sid=abcd1234", "abcd1234");
}

#[test]
fn test_admn02_json_quoted_keys_are_redacted() {
    leaks(r#"{"password":"hunter2x"}"#, "hunter2x");
    leaks(r#"{"token": "tok-abc-1"}"#, "tok-abc-1");
    leaks("{'secret': 'sss-2'}", "sss-2");
}

#[test]
fn test_admn02_every_bearer_token_is_redacted() {
    let out = default_redact("a Bearer first111 b bearer second222 c");
    assert!(
        !out.contains("first111") && !out.contains("second222"),
        "{out}"
    );
}

#[test]
fn test_admn02_basic_authorization_is_redacted() {
    leaks(
        "Authorization: Basic dXNlcjpwYXNzd29yZA==",
        "dXNlcjpwYXNzd29yZA",
    );
}

#[test]
fn test_admn02_long_base64_runs_are_redacted() {
    // 43-char base64url (32-byte key) and a standard base64 VAPID-like key.
    leaks(
        "p256dh BNcRdreALRFXTkOOUHK1EtK2wtaz5Ry4YfYCA_0QTpQ end",
        "BNcRdreALRFXTkOOUHK1EtK2wtaz5Ry4YfYCA_0QTpQ",
    );
    leaks(
        "k=Zm9vYmFyYmF6cXV4Zm9vYmFyYmF6cXV4Zm9vYmFyYmF6cXV4+AB=",
        "Zm9vYmFyYmF6cXV4Zm9vYmFyYmF6cXV4",
    );
}

#[test]
fn test_admn02_paths_and_uuids_are_kept() {
    for line in [
        "stored /var/lib/soos/evidence/2026-12-03/0f8c2a4e-1b3d-4c5e-8f60-718293a4b5c6.frame.enc",
        "Rendered authentication response peer_uid=1000 verdict=Allow reason=FaceMatch",
        "presence scan_interval_ms=1500 lock_grace_ms=3000",
    ] {
        assert_eq!(default_redact(line), line);
    }
}

#[test]
fn test_admn02_control_characters_are_neutralized() {
    let out = sanitize_log_line("ok \u{1b}]0;owned\u{7} \u{9b}31m \u{202e}x");
    assert!(!out.chars().any(char::is_control), "{out:?}");
    assert!(!out.contains('\u{202e}'));
    assert!(out.contains("owned"));
}

#[test]
fn test_admn02_logs_output_goes_through_sanitizer() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/logs.rs")).unwrap();
    assert_eq!(
        src.matches("writeln!(out, \"{redacted}\")").count(),
        0,
        "every log line must be sanitized before it is written"
    );
    assert!(src.matches("sanitize_log_line(").count() >= 2);
}

#[test]
fn test_admn02_review_followups() {
    // Every cookie of a Cookie header, a Bearer token after several spaces, and tabs kept.
    let out = default_redact("Cookie: a=one111; b=two222");
    assert!(!out.contains("one111") && !out.contains("two222"), "{out}");
    leaks("Bearer   spaced333", "spaced333");
    assert_eq!(sanitize_log_line("a\tb"), "a\tb");
}
