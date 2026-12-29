//! The password-success report through the real libpam and the real `pam_soos.so` of this build
//! (GitHub #925, #926; spec `AI/architect_spec_password_success_report.md`).
//!
//! libpam refuses `pam_set_data` outside a module call, so only a stack run by libpam proves that
//! the pending report lives in the PAM handle. Each test starts a private service directory with
//! `pam_start_confdir`: the face line, then `pam_permit.so` in the place of a password module that
//! accepts. Nothing under `/etc/pam.d` is read or changed.
//!
//! The mock daemon runs as the test user, hence the test-only `daemon_uid=` argument.
#![cfg(feature = "test-daemon-uid")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]

mod common;

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;

use common::{events_received, silent_listener, spawn_daemon};
use pam_soos::{resolve_username_to_uid, PamHandle};
use soos_protocol::types::{EventKind, ReasonClass, Verdict};
use tempfile::{tempdir, TempDir};

const PAM_SUCCESS: c_int = 0;
const PAM_CONV_ERR: c_int = 19;
const PAM_USER: c_int = 2;
const PAM_RHOST: c_int = 4;
const PAM_ESTABLISH_CRED: c_int = 0x0002;
const PAM_DELETE_CRED: c_int = 0x0004;
const PAM_REINITIALIZE_CRED: c_int = 0x0008;
const PAM_REFRESH_CRED: c_int = 0x0010;
const PAM_SILENT: c_int = 0x8000;

/// The account that authenticates; the target account of the elevation is `root`.
const INVOKER: &CStr = c"nobody";

#[repr(C)]
struct Conv {
    conv: Option<extern "C" fn(c_int, *mut *const c_void, *mut *mut c_void, *mut c_void) -> c_int>,
    appdata_ptr: *mut c_void,
}

extern "C" fn refuse_conv(
    _num_msg: c_int,
    _msg: *mut *const c_void,
    _resp: *mut *mut c_void,
    _appdata_ptr: *mut c_void,
) -> c_int {
    PAM_CONV_ERR
}

#[link(name = "pam")]
extern "C" {
    fn pam_start_confdir(
        service_name: *const c_char,
        user: *const c_char,
        pam_conversation: *const Conv,
        confdir: *const c_char,
        pamh: *mut *mut PamHandle,
    ) -> c_int;
    fn pam_authenticate(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_setcred(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_set_item(pamh: *mut PamHandle, item_type: c_int, item: *const c_void) -> c_int;
    fn pam_end(pamh: *mut PamHandle, status: c_int) -> c_int;
}

/// One PAM transaction of an application, with its own service directory and daemon socket.
struct Transaction {
    pamh: *mut PamHandle,
    dir: TempDir,
    // libpam keeps a copy of the structure, not of what it points to.
    _conv: Box<Conv>,
}

impl Transaction {
    fn start() -> Self {
        Self::start_with_event_line(false)
    }

    /// `event_line` puts `event=password-failed` between the face line and the accepting module,
    /// as NixOS does with a network account.
    fn start_with_event_line(event_line: bool) -> Self {
        let dir = tempdir().unwrap();
        let module = built_module();
        let line = format!(
            "{} socket={} daemon_uid={}",
            module.display(),
            dir.path().join("daemon.sock").display(),
            common::fixture_daemon_uid(),
        );
        let event = if event_line {
            format!("auth optional {line} event=password-failed timeout_ms=20\n")
        } else {
            String::new()
        };
        std::fs::write(
            dir.path().join("soos-contract"),
            format!(
                "auth [success=done default=ignore] {line} timeout_ms=1000\n\
                 {event}auth required pam_permit.so\n"
            ),
        )
        .unwrap();
        let conv = Box::new(Conv {
            conv: Some(refuse_conv),
            appdata_ptr: std::ptr::null_mut(),
        });
        let confdir = CString::new(dir.path().as_os_str().as_bytes()).unwrap();
        let mut pamh: *mut PamHandle = std::ptr::null_mut();
        // SAFETY: NUL-terminated strings, a conversation that outlives the handle (owned by the
        // returned value) and an out-pointer to a local.
        let rc = unsafe {
            pam_start_confdir(
                c"soos-contract".as_ptr(),
                INVOKER.as_ptr(),
                &*conv,
                confdir.as_ptr(),
                &mut pamh,
            )
        };
        assert_eq!(rc, PAM_SUCCESS, "pam_start_confdir");
        assert!(!pamh.is_null());
        Self {
            pamh,
            dir,
            _conv: conv,
        }
    }

    fn socket(&self) -> PathBuf {
        self.dir.path().join("daemon.sock")
    }

    fn set_item(&mut self, item: c_int, value: &CStr) {
        // SAFETY: a live handle; libpam copies the NUL-terminated string.
        let rc = unsafe { pam_set_item(self.pamh, item, value.as_ptr().cast()) };
        assert_eq!(rc, PAM_SUCCESS, "pam_set_item({item})");
    }

    /// `pam_authenticate` with a daemon that answers `verdict`; the stack always succeeds.
    fn authenticate(&mut self, verdict: Verdict, reason: ReasonClass) {
        let daemon = spawn_daemon(UnixListener::bind(self.socket()).unwrap(), verdict, reason);
        // SAFETY: a live handle.
        let rc = unsafe { pam_authenticate(self.pamh, PAM_SILENT) };
        assert_eq!(rc, PAM_SUCCESS, "the stack authenticates the user");
        let seen = daemon
            .join()
            .unwrap()
            .expect("the face line asked the daemon");
        assert_eq!(Some(seen.uid_hint), invoker_uid());
        std::fs::remove_file(self.socket()).unwrap();
    }

    /// `pam_setcred(flags)`; returns the kind and the UID of every event the daemon received.
    fn setcred(&mut self, flags: c_int) -> Vec<(EventKind, Option<u32>)> {
        let listener = silent_listener(&self.socket());
        // SAFETY: a live handle.
        let _ = unsafe { pam_setcred(self.pamh, flags) };
        let events = events_received(&listener);
        std::fs::remove_file(self.socket()).unwrap();
        events.into_iter().map(|e| (e.kind, e.uid)).collect()
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        // SAFETY: the handle came from `pam_start_confdir` and is ended exactly once.
        unsafe { pam_end(self.pamh, PAM_SUCCESS) };
    }
}

/// The `pam_soos.so` cargo built for this test binary (`target/<profile>/deps`).
fn built_module() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let module = exe.with_file_name("libpam_soos.so");
    assert!(module.is_file(), "{} is not built", module.display());
    module
}

fn invoker_uid() -> Option<u32> {
    let uid = resolve_username_to_uid(INVOKER.to_str().unwrap());
    assert!(uid.is_some_and(|uid| uid != 0), "the invoker is not root");
    uid
}

fn password_success() -> Vec<(EventKind, Option<u32>)> {
    vec![(EventKind::PasswordSucceeded, invoker_uid())]
}

/// GitHub #925: `sshd` after a public key, `cron`: no `pam_authenticate` on the handle.
#[test]
fn test_setcred_without_authenticate_reports_nothing() {
    let mut host = Transaction::start();
    assert_eq!(host.setcred(PAM_ESTABLISH_CRED | PAM_SILENT), vec![]);
    assert_eq!(host.setcred(PAM_REINITIALIZE_CRED | PAM_SILENT), vec![]);
}

/// GitHub #926: `sudo` sets `PAM_USER` to the target user, then passes `PAM_REINITIALIZE_CRED`.
#[test]
fn test_sudo_sequence_reports_the_invoking_user_once() {
    let mut sudo = Transaction::start();
    sudo.authenticate(Verdict::Unavailable, ReasonClass::PolicyRefused);
    sudo.set_item(PAM_USER, c"root");
    assert_eq!(sudo.setcred(PAM_REINITIALIZE_CRED), password_success());
    assert_eq!(sudo.setcred(PAM_REINITIALIZE_CRED), vec![], "only once");
    assert_eq!(sudo.setcred(PAM_DELETE_CRED | PAM_SILENT), vec![]);
}

#[test]
fn test_login_sequence_reports_the_user_once() {
    let mut login = Transaction::start();
    login.authenticate(Verdict::Deny, ReasonClass::ScoreBelowThreshold);
    assert_eq!(login.setcred(PAM_ESTABLISH_CRED), password_success());
    assert_eq!(login.setcred(PAM_REINITIALIZE_CRED), vec![], "only once");
}

#[test]
fn test_a_face_grant_reports_nothing_with_either_flag() {
    for flags in [PAM_ESTABLISH_CRED, PAM_REINITIALIZE_CRED] {
        let mut host = Transaction::start();
        host.authenticate(Verdict::Allow, ReasonClass::FaceMatch);
        assert_eq!(host.setcred(flags), vec![], "flags {flags:#x}");
    }
}

/// A refused face, then a face grant on the same handle: the last answer counts.
#[test]
fn test_a_face_grant_forgets_an_earlier_refusal() {
    let mut host = Transaction::start();
    host.authenticate(Verdict::Deny, ReasonClass::ScoreBelowThreshold);
    host.authenticate(Verdict::Allow, ReasonClass::FaceMatch);
    assert_eq!(host.setcred(PAM_ESTABLISH_CRED), vec![]);
}

#[test]
fn test_delete_and_refresh_report_nothing() {
    let mut host = Transaction::start();
    host.authenticate(Verdict::Deny, ReasonClass::ScoreBelowThreshold);
    assert_eq!(host.setcred(PAM_DELETE_CRED), vec![]);
    assert_eq!(host.setcred(PAM_REFRESH_CRED), vec![]);
}

/// GitHub #925: a remote `PAM_RHOST` reports nothing, also when it is set after the authenticate.
#[test]
fn test_a_remote_client_reports_nothing() {
    let mut ssh = Transaction::start();
    ssh.set_item(PAM_RHOST, c"203.0.113.7");
    // SAFETY: a live handle.
    let rc = unsafe { pam_authenticate(ssh.pamh, PAM_SILENT) };
    assert_eq!(rc, PAM_SUCCESS);
    assert_eq!(ssh.setcred(PAM_ESTABLISH_CRED), vec![]);

    let mut late = Transaction::start();
    late.authenticate(Verdict::Deny, ReasonClass::ScoreBelowThreshold);
    late.set_item(PAM_RHOST, c"203.0.113.7");
    assert_eq!(late.setcred(PAM_ESTABLISH_CRED), vec![]);
}

/// NixOS: `pam_unix` refuses a network account, the event line runs, then `pam_sss` accepts.
#[test]
fn test_a_credential_accepted_after_the_event_line_reports() {
    let mut login = Transaction::start_with_event_line(true);
    login.authenticate(Verdict::Deny, ReasonClass::ScoreBelowThreshold);
    assert_eq!(login.setcred(PAM_ESTABLISH_CRED), password_success());
}

/// The report belongs to one handle: another transaction of the same process sends nothing.
#[test]
fn test_another_transaction_of_the_process_reports_nothing() {
    let mut first = Transaction::start();
    first.authenticate(Verdict::Deny, ReasonClass::ScoreBelowThreshold);
    let mut second = Transaction::start();
    assert_eq!(second.setcred(PAM_ESTABLISH_CRED), vec![]);
    assert_eq!(first.setcred(PAM_ESTABLISH_CRED), password_success());
}
