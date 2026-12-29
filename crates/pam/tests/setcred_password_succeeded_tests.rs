//! Contractual tests for the `PasswordSucceeded` event sent from `pam_sm_setcred` (GitHub #507
//! / DDEC-01, owner ruling of 2026-12-03; GitHub #925 and #926, owner decisions of 2026-12-28).
//!
//! The terminal "password required" state of the face back-off ends on a real password success
//! reported by a root peer. The module reports it from `pam_sm_setcred(PAM_ESTABLISH_CRED)` or
//! `pam_sm_setcred(PAM_REINITIALIZE_CRED)`, and only when the face line of the **same
//! transaction** was asked and did not grant: another credential then did. A `setcred` alone
//! proves nothing, libpam runs it for hosts that never authenticated. Every path is best-effort,
//! bounded by the 20 ms event budget, and returns `PAM_IGNORE` (never `PAM_SUCCESS`).
//!
//! `pending_report_libpam_tests.rs` runs the same rules through the real libpam.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]

mod common;

use std::os::unix::net::UnixListener;
use std::path::Path;
use std::time::Duration;

use common::{assert_never_contacted, events_received, silent_listener, spawn_daemon};
use pam_soos::config::{PamConfig, PamEvent};
use pam_soos::{pam_sm_setcred, PamFeedback, PamResultCode, SoosPam, PAM_IGNORE};
use soos_protocol::types::{EventKind, ReasonClass, Verdict};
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

/// A PAM transaction for `user`, with the pending report the module leaves in the handle.
struct Transaction {
    user: &'static str,
    rhost: Option<Vec<u8>>,
    lookup: Duration,
    pending: Option<u32>,
}

impl Transaction {
    fn of(user: &'static str) -> Self {
        Self {
            user,
            rhost: None,
            lookup: Duration::ZERO,
            pending: None,
        }
    }

    /// `pam_sm_authenticate` with a daemon that answers `verdict`.
    fn authenticate(&mut self, config: &PamConfig, verdict: Verdict) -> PamResultCode {
        let daemon = spawn_daemon(
            UnixListener::bind(&config.socket_path).unwrap(),
            verdict,
            ReasonClass::ScoreBelowThreshold,
        );
        let code = SoosPam::authenticate_with_feedback(self, config, 0);
        daemon.join().unwrap().expect("the daemon is asked");
        std::fs::remove_file(&config.socket_path).unwrap();
        code
    }
}

impl PamFeedback for Transaction {
    fn info(&mut self, _msg: &str) {}
    fn user(&mut self) -> Option<String> {
        std::thread::sleep(self.lookup);
        Some(self.user.to_owned())
    }
    fn service(&mut self) -> Option<Vec<u8>> {
        None
    }
    fn remote_host(&mut self) -> Option<Vec<u8>> {
        self.rhost.clone()
    }
    fn set_pending_report(&mut self, uid: u32) {
        self.pending = Some(uid);
    }
    fn take_pending_report(&mut self) -> Option<u32> {
        self.pending.take()
    }
}

/// An unprivileged account of every distribution, and its UID.
const INVOKER: &str = "nobody";

fn invoker_uid() -> u32 {
    let uid = pam_soos::resolve_username_to_uid(INVOKER).expect("the account exists");
    assert_ne!(uid, 0);
    uid
}

#[test]
fn test_password_success_sends_one_password_succeeded_event_for_the_pam_user() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let config = config(&sock, tmp.path());
    let mut pam = Transaction::of(INVOKER);
    assert_eq!(
        pam.authenticate(&config, Verdict::Deny),
        PamResultCode::PAM_IGNORE
    );
    let listener = silent_listener(&sock);
    let code = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    let events = events_received(&listener);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, EventKind::PasswordSucceeded);
    assert_eq!(events[0].uid, Some(invoker_uid()));
    assert!(events[0].request_id.is_none());
}

/// GitHub #925: a key-based SSH login or a cron job calls `pam_setcred` alone.
#[test]
fn test_setcred_without_an_authenticate_never_reports() {
    for flags in [ESTABLISH, REINITIALIZE] {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("daemon.sock");
        let listener = silent_listener(&sock);
        let mut pam = Transaction::of(INVOKER);
        let code = SoosPam::setcred_with_feedback(&mut pam, &config(&sock, tmp.path()), flags);
        assert_eq!(code, PamResultCode::PAM_IGNORE, "{flags:#x}");
        assert_never_contacted(&listener, "setcred alone");
    }
}

/// Changed with the owner's agreement of 2026-12-28 (GitHub #926): `sudo` passes
/// `PAM_REINITIALIZE_CRED`. Formerly `test_only_establish_cred_reports`.
#[test]
fn test_only_establish_or_reinitialize_cred_reports() {
    for (name, flags, reports) in [
        ("establish", ESTABLISH, true),
        ("reinitialize", REINITIALIZE, true),
        ("delete", DELETE, false),
        ("refresh", REFRESH, false),
        ("none", 0, false),
    ] {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("daemon.sock");
        let config = config(&sock, tmp.path());
        let mut pam = Transaction::of(INVOKER);
        pam.authenticate(&config, Verdict::Deny);
        let listener = silent_listener(&sock);
        let code = SoosPam::setcred_with_feedback(&mut pam, &config, flags);
        assert_eq!(code, PamResultCode::PAM_IGNORE, "{name}");
        assert_eq!(
            events_received(&listener).len(),
            usize::from(reports),
            "{name}"
        );
    }
}

/// GitHub #926: `sudo` changes `PAM_USER` to the target user before its `pam_setcred`.
#[test]
fn test_the_report_names_the_user_who_was_asked_not_the_current_pam_user() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let config = config(&sock, tmp.path());
    let mut pam = Transaction::of(INVOKER);
    pam.authenticate(&config, Verdict::Unavailable);
    pam.user = "root";
    let listener = silent_listener(&sock);
    let _ = SoosPam::setcred_with_feedback(&mut pam, &config, REINITIALIZE);
    let events = events_received(&listener);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].uid, Some(invoker_uid()));
}

#[test]
fn test_a_transaction_soos_granted_by_face_is_not_a_password_success() {
    for flags in [ESTABLISH, REINITIALIZE] {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("daemon.sock");
        let config = config(&sock, tmp.path());
        let mut pam = Transaction::of(INVOKER);
        // An earlier refusal on the same handle must not survive the grant.
        pam.authenticate(&config, Verdict::Deny);
        assert_eq!(
            pam.authenticate(&config, Verdict::Allow),
            PamResultCode::PAM_SUCCESS
        );
        let listener = silent_listener(&sock);
        let code = SoosPam::setcred_with_feedback(&mut pam, &config, flags);
        assert_eq!(code, PamResultCode::PAM_IGNORE);
        assert_never_contacted(&listener, "face-granted transaction");
    }
}

/// Changed with the owner's agreement of 2026-12-28 (GitHub #925): after a face grant, a second
/// `setcred` reports only once a new authenticate ran, never by itself.
#[test]
fn test_a_face_grant_is_consumed_by_one_setcred() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let config = config(&sock, tmp.path());
    let mut pam = Transaction::of(INVOKER);
    pam.authenticate(&config, Verdict::Allow);
    let listener = silent_listener(&sock);
    let _ = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    let _ = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_never_contacted(&listener, "no authenticate since the face grant");
    drop(listener);
    std::fs::remove_file(&sock).unwrap();

    pam.authenticate(&config, Verdict::Deny);
    let listener = silent_listener(&sock);
    let _ = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    let _ = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    let events = events_received(&listener);
    assert_eq!(events.len(), 1, "a password transaction reports once");
    assert_eq!(events[0].kind, EventKind::PasswordSucceeded);
}

#[test]
fn test_an_event_line_never_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let mut config = config(&sock, tmp.path());
    let mut pam = Transaction::of(INVOKER);
    pam.authenticate(&config, Verdict::Deny);
    let listener = silent_listener(&sock);
    config.event = Some(PamEvent::PasswordFailed);
    let code = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert_never_contacted(&listener, "event=password-failed line");
}

/// The `event=password-failed` line runs before other credentials on some stacks (NixOS puts it
/// between `pam_unix` and `pam_sss`): it must not lose the report of the one that succeeds.
#[test]
fn test_the_event_line_keeps_the_pending_report() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let config = config(&sock, tmp.path());
    let mut pam = Transaction::of(INVOKER);
    pam.authenticate(&config, Verdict::Deny);
    let event_line = PamConfig {
        event: Some(PamEvent::PasswordFailed),
        ..config.clone()
    };
    let _ = SoosPam::authenticate_with_feedback(&mut pam, &event_line, 0);
    let listener = silent_listener(&sock);
    let _ = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_eq!(events_received(&listener).len(), 1);
}

#[test]
fn test_unresolvable_user_never_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let config = config(&sock, tmp.path());
    let mut pam = Transaction::of("soos-no-such-account");
    let listener = silent_listener(&sock);
    let _ = SoosPam::authenticate_with_feedback(&mut pam, &config, 0);
    let code = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert_never_contacted(&listener, "unresolvable user");
}

#[test]
fn test_disabled_module_never_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let mut config = config(&sock, tmp.path());
    let mut pam = Transaction::of(INVOKER);
    pam.authenticate(&config, Verdict::Deny);
    let listener = silent_listener(&sock);
    config.disabled = true;
    let code = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert_never_contacted(&listener, "disabled");
}

/// GitHub #925: a remote client reports nothing, whenever the host sets `PAM_RHOST`.
#[test]
fn test_a_remote_client_never_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let config = config(&sock, tmp.path());
    let mut pam = Transaction::of(INVOKER);
    pam.authenticate(&config, Verdict::Deny);
    pam.rhost = Some(b"203.0.113.7".to_vec());
    let listener = silent_listener(&sock);
    let code = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert_never_contacted(&listener, "PAM_RHOST set after the authenticate");

    let _ = SoosPam::authenticate_with_feedback(&mut pam, &config, 0);
    pam.rhost = None;
    let _ = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_never_contacted(&listener, "remote client at authenticate time");
}

/// The daemon was stopped for the authenticate and is back for the `setcred`: the password was
/// still typed.
#[test]
fn test_an_absent_daemon_at_authenticate_still_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let config = config(&sock, tmp.path());
    let mut pam = Transaction::of(INVOKER);
    let code = SoosPam::authenticate_with_feedback(&mut pam, &config, 0);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    let listener = silent_listener(&sock);
    let _ = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_eq!(events_received(&listener).len(), 1);
}

/// A user lookup that spends the whole budget: the daemon is not asked, the password still counts.
#[test]
fn test_a_lookup_that_spends_the_budget_still_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let listener = silent_listener(&sock);
    let mut config = config(&sock, tmp.path());
    config.timeout_ms = 10;
    let mut pam = Transaction::of(INVOKER);
    pam.lookup = Duration::from_millis(30);
    let _ = SoosPam::authenticate_with_feedback(&mut pam, &config, 0);
    assert_never_contacted(&listener, "no budget left for the face");
    let _ = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_eq!(events_received(&listener).len(), 1);
}

#[test]
fn test_absent_daemon_is_ignored_quietly() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("missing.sock");
    let config = config(&sock, tmp.path());
    let mut pam = Transaction::of(INVOKER);
    let _ = SoosPam::authenticate_with_feedback(&mut pam, &config, 0);
    let code = SoosPam::setcred_with_feedback(&mut pam, &config, ESTABLISH);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
}

#[test]
fn test_exported_setcred_with_a_null_handle_still_ignores() {
    assert_eq!(
        pam_sm_setcred(std::ptr::null_mut(), 0, 0, std::ptr::null()),
        PAM_IGNORE
    );
}
