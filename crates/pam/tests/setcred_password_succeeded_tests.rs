//! Contractual tests for the `PasswordSucceeded` event sent from `pam_sm_setcred` (GitHub #507
//! / DDEC-01, owner ruling of 2026-12-03).
//!
//! The terminal "password required" state of the face back-off ends on a real password success
//! reported by a root peer. The module reports it from `pam_sm_setcred(PAM_ESTABLISH_CRED)`, which
//! libpam runs only after the stack authenticated the user: when soos itself did **not** grant
//! that transaction, another credential did. Every path is best-effort, bounded by the 20 ms event
//! budget, and returns `PAM_IGNORE` (never `PAM_SUCCESS`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]

mod common;

use std::io::Read;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::thread;

use common::{assert_never_contacted, silent_listener, spawn_daemon};
use pam_soos::config::{PamConfig, PamEvent};
use pam_soos::{pam_sm_setcred, PamResultCode, SoosPam, PAM_IGNORE};
use soos_protocol::codec::decode;
use soos_protocol::types::{Event, EventKind, ReasonClass, Verdict};
use tempfile::tempdir;

/// `PAM_ESTABLISH_CRED`, `PAM_DELETE_CRED`, `PAM_REINITIALIZE_CRED`, `PAM_REFRESH_CRED`.
const ESTABLISH: u32 = 0x0002;
const DELETE: u32 = 0x0004;
const REINITIALIZE: u32 = 0x0008;
const REFRESH: u32 = 0x0010;

fn config(sock: &Path, flag_dir: &Path) -> PamConfig {
    PamConfig {
        timeout_ms: 1000,
        socket_path: sock.to_path_buf(),
        flag_dir: flag_dir.to_path_buf(),
        daemon_uid: common::fixture_daemon_uid(),
        ..Default::default()
    }
}

/// One-shot sink that decodes the event it receives.
fn event_sink(listener: UnixListener) -> thread::JoinHandle<Option<Event>> {
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().ok()?;
        let mut len_buf = [0u8; 4];
        stream.read_exact(&mut len_buf).ok()?;
        let size = u32::from_be_bytes(len_buf) as usize;
        let mut full = len_buf.to_vec();
        let mut body = vec![0u8; size];
        stream.read_exact(&mut body).ok()?;
        full.extend_from_slice(&body);
        decode::<Event>(&full).ok()
    })
}

#[test]
fn test_password_success_sends_one_password_succeeded_event_for_the_pam_user() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let sink = event_sink(UnixListener::bind(&sock).unwrap());
    let code =
        SoosPam::setcred_with_uid_resolver(None, &config(&sock, tmp.path()), ESTABLISH, |_| {
            Some(41_001)
        });
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    let event = sink.join().unwrap().expect("an event reached the daemon");
    assert_eq!(event.kind, EventKind::PasswordSucceeded);
    assert_eq!(event.uid, Some(41_001));
    assert!(event.request_id.is_none());
}

#[test]
fn test_only_establish_cred_reports() {
    for (name, flags) in [
        ("delete", DELETE),
        ("reinitialize", REINITIALIZE),
        ("refresh", REFRESH),
        ("none", 0),
    ] {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("daemon.sock");
        let listener = silent_listener(&sock);
        let code =
            SoosPam::setcred_with_uid_resolver(None, &config(&sock, tmp.path()), flags, |_| {
                Some(41_002)
            });
        assert_eq!(code, PamResultCode::PAM_IGNORE, "{name}");
        assert_never_contacted(&listener, name);
    }
}

#[test]
fn test_a_transaction_soos_granted_by_face_is_not_a_password_success() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let uid = 41_003;
    // Face grant first (the authenticate half of the same transaction).
    let daemon = spawn_daemon(
        UnixListener::bind(&sock).unwrap(),
        Verdict::Allow,
        ReasonClass::FaceMatch,
    );
    let granted =
        SoosPam::authenticate_with_uid_resolver(None, &config(&sock, tmp.path()), |_| Some(uid));
    assert_eq!(granted, PamResultCode::PAM_SUCCESS);
    daemon.join().unwrap();

    std::fs::remove_file(&sock).unwrap();
    let listener = silent_listener(&sock);
    let code =
        SoosPam::setcred_with_uid_resolver(None, &config(&sock, tmp.path()), ESTABLISH, |_| {
            Some(uid)
        });
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert_never_contacted(&listener, "face-granted transaction");
}

#[test]
fn test_a_face_grant_is_consumed_by_one_setcred() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let uid = 41_004;
    let daemon = spawn_daemon(
        UnixListener::bind(&sock).unwrap(),
        Verdict::Allow,
        ReasonClass::FaceMatch,
    );
    let _ =
        SoosPam::authenticate_with_uid_resolver(None, &config(&sock, tmp.path()), |_| Some(uid));
    daemon.join().unwrap();
    std::fs::remove_file(&sock).unwrap();

    // First setcred: the face transaction (silent). Second: a later password transaction.
    let _ = SoosPam::setcred_with_uid_resolver(None, &config(&sock, tmp.path()), ESTABLISH, |_| {
        Some(uid)
    });
    let sink = event_sink(UnixListener::bind(&sock).unwrap());
    let _ = SoosPam::setcred_with_uid_resolver(None, &config(&sock, tmp.path()), ESTABLISH, |_| {
        Some(uid)
    });
    let event = sink
        .join()
        .unwrap()
        .expect("the second transaction reports");
    assert_eq!(event.kind, EventKind::PasswordSucceeded);
}

#[test]
fn test_an_event_line_never_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let listener = silent_listener(&sock);
    let mut cfg = config(&sock, tmp.path());
    cfg.event = Some(PamEvent::PasswordFailed);
    let code = SoosPam::setcred_with_uid_resolver(None, &cfg, ESTABLISH, |_| Some(41_005));
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert_never_contacted(&listener, "event=password-failed line");
}

#[test]
fn test_unresolvable_user_never_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let listener = silent_listener(&sock);
    let code =
        SoosPam::setcred_with_uid_resolver(None, &config(&sock, tmp.path()), ESTABLISH, |_| None);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert_never_contacted(&listener, "unresolvable user");
}

#[test]
fn test_disabled_module_never_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let listener = silent_listener(&sock);
    let mut cfg = config(&sock, tmp.path());
    cfg.disabled = true;
    let code = SoosPam::setcred_with_uid_resolver(None, &cfg, ESTABLISH, |_| Some(41_006));
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert_never_contacted(&listener, "disabled");
}

#[test]
fn test_absent_daemon_is_ignored_quietly() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("missing.sock");
    let code =
        SoosPam::setcred_with_uid_resolver(None, &config(&sock, tmp.path()), ESTABLISH, |_| {
            Some(41_007)
        });
    assert_eq!(code, PamResultCode::PAM_IGNORE);
}

#[test]
fn test_exported_setcred_with_a_null_handle_still_ignores() {
    assert_eq!(
        pam_sm_setcred(std::ptr::null_mut(), 0, 0, std::ptr::null()),
        PAM_IGNORE
    );
}
