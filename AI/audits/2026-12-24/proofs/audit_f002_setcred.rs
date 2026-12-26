//! Audit 2026-12-24, findings F-002 and F-005, proof by verifier V-high-1-repro.
//!
//! F-002:
//! - `f002_libpam_runs_setcred_hooks_without_pam_authenticate`: the libpam of this host runs
//!   the `pam_sm_setcred` hook of an auth-stack module when the application calls
//!   `pam_setcred` on a handle on which `pam_authenticate` never ran (stock `pam_debug.so`, a
//!   private configuration directory given to `pam_start_confdir`; nothing of soos involved);
//! - `f002_setcred_alone_reports_a_password_success`: the soos setcred flow, on a real PAM
//!   handle on which nothing authenticated, sends `PasswordSucceeded` for `PAM_USER`;
//! - `f002_remote_client_handle_still_reports`: on a handle with a remote `PAM_RHOST` the
//!   authenticate flow stays silent, the setcred flow still reports.
//!
//! F-005:
//! - `f005_sudo_like_sequence`: authenticate without a soos grant, `PAM_USER` switched to the
//!   target user, `pam_setcred(PAM_REINITIALIZE_CRED)`: nothing is sent; with
//!   `PAM_ESTABLISH_CRED` at that point the report names the target user, not the user who
//!   authenticated.
//!
//! The mock daemon is a socket in a temporary directory; the PAM services are names without a
//! file under `/etc/pam.d`. Copy to
//! `crates/pam/tests/audit_f002_setcred.rs`.

#![allow(
    dead_code,
    unused_imports,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_wrap
)]

mod common;

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::thread;

use common::{assert_never_contacted, silent_listener, spawn_daemon, with_pam_handle_as};
use pam_soos::config::PamConfig;
use pam_soos::{PamFeedback, PamHandle, PamResultCode, SoosPam};
use soos_protocol::codec::decode;
use soos_protocol::types::{Event, EventKind, ReasonClass, Verdict};
use tempfile::tempdir;

const PAM_ESTABLISH_CRED: u32 = 0x0002;
const PAM_REINITIALIZE_CRED: u32 = 0x0008;
const PAM_SILENT: u32 = 0x8000;
/// Item types of `pam_set_item`.
const PAM_USER: c_int = 2;
const PAM_RHOST: c_int = 4;
/// Return codes.
const PAM_SUCCESS: c_int = 0;
const PAM_CRED_UNAVAIL: c_int = 15;
const PAM_CONV_ERR: c_int = 19;

#[repr(C)]
struct AuditConv {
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
    fn pam_set_item(pamh: *mut PamHandle, item_type: c_int, item: *const c_void) -> c_int;
    fn pam_start_confdir(
        service_name: *const c_char,
        user: *const c_char,
        pam_conversation: *const AuditConv,
        confdir: *const c_char,
        pamh: *mut *mut PamHandle,
    ) -> c_int;
    fn pam_setcred(pamh: *mut PamHandle, flags: c_int) -> c_int;
}

fn set_item(handle: &mut PamHandle, item: c_int, value: &CStr) {
    // SAFETY: a live handle from `pam_start`; libpam copies the NUL-terminated string.
    let rc = unsafe { pam_set_item(std::ptr::from_mut(handle), item, value.as_ptr().cast()) };
    assert_eq!(rc, 0, "pam_set_item({item})");
}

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

/// The production resolver (`default_uid_resolver`, private): `pam_get_user`, `getpwnam_r`.
fn pam_user_uid(feedback: &mut dyn PamFeedback) -> Option<u32> {
    let name = feedback.user()?;
    pam_soos::resolve_username_to_uid(&name)
}

/// The account running the test (never printed).
fn current_user() -> (CString, u32) {
    // SAFETY: `geteuid` never fails; `getpwuid` returns static storage or null.
    let uid = unsafe { libc::geteuid() };
    // SAFETY: as above; the entry is copied before any other passwd call.
    let entry = unsafe { libc::getpwuid(uid) };
    assert!(!entry.is_null(), "the test account has a passwd entry");
    // SAFETY: a non-null passwd entry has a NUL-terminated name.
    let name = unsafe { CStr::from_ptr((*entry).pw_name) }.to_owned();
    (name, uid)
}

// ---------------------------------------------------------------------------------------------
// F-002
// ---------------------------------------------------------------------------------------------

/// `pam_setcred` on a fresh handle of `service` in `confdir`, with no `pam_authenticate`.
fn setcred_without_authenticate(confdir: &Path, service: &str) -> c_int {
    let conv = AuditConv {
        conv: Some(refuse_conv),
        appdata_ptr: std::ptr::null_mut(),
    };
    let service_c = CString::new(service).unwrap();
    let confdir_c = CString::new(confdir.as_os_str().as_bytes()).unwrap();
    let mut pamh: *mut PamHandle = std::ptr::null_mut();
    // SAFETY: valid NUL-terminated strings, a conversation struct that outlives the handle and
    // an out-pointer to a local.
    let rc = unsafe {
        pam_start_confdir(
            service_c.as_ptr(),
            c"root".as_ptr(),
            &conv,
            confdir_c.as_ptr(),
            &mut pamh,
        )
    };
    assert_eq!(rc, 0, "pam_start_confdir({service})");
    assert!(!pamh.is_null());
    // SAFETY: a live handle; no `pam_authenticate` was called on it.
    let rc = unsafe { pam_setcred(pamh, PAM_ESTABLISH_CRED as c_int) };
    // SAFETY: the handle is ended exactly once.
    unsafe { common_pam_end(pamh, rc) };
    rc
}

#[link(name = "pam")]
extern "C" {
    #[link_name = "pam_end"]
    fn common_pam_end(pamh: *mut PamHandle, pam_status: c_int) -> c_int;
}

#[test]
fn f002_libpam_runs_setcred_hooks_without_pam_authenticate() {
    let tmp = tempdir().unwrap();
    let deny = "auth required pam_deny.so\naccount required pam_deny.so\n\
                password required pam_deny.so\nsession required pam_deny.so\n";
    std::fs::write(tmp.path().join("other"), deny).unwrap();
    // `pam_debug.so cred=<code>`: its `pam_sm_setcred` returns exactly that code.
    std::fs::write(
        tmp.path().join("audit-cred-ok"),
        "auth required pam_debug.so auth=success cred=success\n",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("audit-cred-unavail"),
        "auth required pam_debug.so auth=success cred=cred_unavail\n",
    )
    .unwrap();
    let ok = setcred_without_authenticate(tmp.path(), "audit-cred-ok");
    let unavail = setcred_without_authenticate(tmp.path(), "audit-cred-unavail");
    println!("pam_setcred without pam_authenticate: cred=success -> {ok}, cred=cred_unavail -> {unavail}");
    // The value can only come from the module's own `pam_sm_setcred`: the hook ran although
    // `pam_authenticate` never did.
    assert_eq!(ok, PAM_SUCCESS);
    assert_eq!(unavail, PAM_CRED_UNAVAIL);
}

#[test]
fn f002_setcred_alone_reports_a_password_success() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let cfg = config(&sock, tmp.path());
    // A cron-like host: PAM_USER is the job owner, nothing authenticates, then
    // `pam_setcred(PAM_ESTABLISH_CRED | PAM_SILENT)`.
    let (event, _messages) = with_pam_handle_as("audit-cron-like", c"root", |handle| {
        let sink = event_sink(UnixListener::bind(&sock).unwrap());
        let code = SoosPam::setcred_with_uid_resolver(
            Some(handle),
            &cfg,
            PAM_ESTABLISH_CRED | PAM_SILENT,
            pam_user_uid,
        );
        assert_eq!(code, PamResultCode::PAM_IGNORE);
        sink.join().unwrap()
    });
    let event = event.expect("an event reached the daemon although nothing authenticated");
    println!(
        "setcred alone: kind={:?} uid={:?} service={:?}",
        event.kind, event.uid, event.service
    );
    assert_eq!(event.kind, EventKind::PasswordSucceeded);
    assert_eq!(event.uid, Some(0));
}

#[test]
fn f002_remote_client_handle_still_reports() {
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let cfg = config(&sock, tmp.path());
    let (user, uid) = current_user();
    let (event, _messages) = with_pam_handle_as("audit-remote-login", &user, |handle| {
        // What an SSH daemon sets for a network login.
        set_item(handle, PAM_RHOST, c"203.0.113.7");
        // Had the host called `pam_authenticate`, the module would have stayed out (GitHub
        // #562): no daemon contact for a remote client.
        let listener = silent_listener(&sock);
        let code = SoosPam::authenticate_with_feedback(&mut *handle, &cfg, 0);
        assert_eq!(code, PamResultCode::PAM_IGNORE);
        assert_never_contacted(&listener, "authenticate for a remote client");
        drop(listener);
        std::fs::remove_file(&sock).unwrap();
        // `pam_setcred(PAM_ESTABLISH_CRED)`, as after a public-key login.
        let sink = event_sink(UnixListener::bind(&sock).unwrap());
        let code = SoosPam::setcred_with_uid_resolver(
            Some(&mut *handle),
            &cfg,
            PAM_ESTABLISH_CRED,
            pam_user_uid,
        );
        assert_eq!(code, PamResultCode::PAM_IGNORE);
        sink.join().unwrap()
    });
    let event = event.expect("an event reached the daemon for a remote client");
    println!(
        "remote client: kind={:?} uid_is_login_user={} service={:?}",
        event.kind,
        event.uid == Some(uid),
        event.service
    );
    assert_eq!(event.kind, EventKind::PasswordSucceeded);
    assert_eq!(event.uid, Some(uid));
}

// ---------------------------------------------------------------------------------------------
// F-005
// ---------------------------------------------------------------------------------------------

#[test]
fn f005_sudo_like_sequence() {
    let (user, uid) = current_user();
    if uid == 0 {
        println!("skipped: needs an unprivileged test account");
        return;
    }
    let tmp = tempdir().unwrap();
    let sock = tmp.path().join("daemon.sock");
    let cfg = config(&sock, tmp.path());
    let (event, _messages) = with_pam_handle_as("audit-elevate", &user, |handle| {
        // 1. pam_authenticate for the invoking user: the daemon refuses the face (what it
        //    answers for `sudo` under `elevation = "deny"`), so the stack goes on to the
        //    password, which is accepted by another module.
        let daemon = spawn_daemon(
            UnixListener::bind(&sock).unwrap(),
            Verdict::Unavailable,
            ReasonClass::PolicyRefused,
        );
        let code = SoosPam::authenticate_with_feedback(&mut *handle, &cfg, 0);
        let seen = daemon.join().unwrap().expect("the Auth request");
        assert_eq!(seen.uid_hint, uid);
        assert_eq!(code, PamResultCode::PAM_IGNORE);
        std::fs::remove_file(&sock).unwrap();

        // 2. What sudo does next: PAM_USER becomes the target user, then
        //    `pam_setcred(PAM_REINITIALIZE_CRED)`.
        set_item(handle, PAM_USER, c"root");
        let listener = silent_listener(&sock);
        let code = SoosPam::setcred_with_uid_resolver(
            Some(&mut *handle),
            &cfg,
            PAM_REINITIALIZE_CRED,
            pam_user_uid,
        );
        assert_eq!(code, PamResultCode::PAM_IGNORE);
        assert_never_contacted(&listener, "sudo-like setcred(REINITIALIZE_CRED)");
        drop(listener);
        std::fs::remove_file(&sock).unwrap();

        // 3. A host that passes PAM_ESTABLISH_CRED at that point: the report is built from
        //    PAM_USER as it is now.
        let sink = event_sink(UnixListener::bind(&sock).unwrap());
        let code = SoosPam::setcred_with_uid_resolver(
            Some(&mut *handle),
            &cfg,
            PAM_ESTABLISH_CRED,
            pam_user_uid,
        );
        assert_eq!(code, PamResultCode::PAM_IGNORE);
        sink.join().unwrap()
    });
    let event = event.expect("ESTABLISH_CRED reports");
    println!(
        "after the PAM_USER switch: kind={:?} uid={:?} names_the_user_who_authenticated={}",
        event.kind,
        event.uid,
        event.uid == Some(uid)
    );
    assert_eq!(event.kind, EventKind::PasswordSucceeded);
    assert_eq!(event.uid, Some(0), "the target user, not the user who typed the password");
}
