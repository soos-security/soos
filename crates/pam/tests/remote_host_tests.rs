//! GitHub #562 (review finding PAM-05): a PAM host serving a remote client (`PAM_RHOST` set
//! to a non-local value, e.g. sshd) gets `PAM_IGNORE` silently, before any daemon contact,
//! so an unauthenticated remote client learns nothing about soos.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]

mod common;

use std::os::unix::net::UnixListener;

use common::{assert_never_contacted, silent_listener, spawn_daemon};
use pam_soos::config::PamConfig;
use pam_soos::{is_remote_host, PamFeedback, PamResultCode, SoosPam};
use soos_protocol::types::{ReasonClass, Verdict};
use tempfile::tempdir;

#[derive(Default)]
struct Remote {
    infos: Vec<String>,
    rhost: Option<Vec<u8>>,
}

impl PamFeedback for Remote {
    fn info(&mut self, msg: &str) {
        self.infos.push(msg.to_owned());
    }
    fn user(&mut self) -> Option<String> {
        Some("root".to_owned())
    }
    fn service(&mut self) -> Option<Vec<u8>> {
        None
    }
    fn remote_host(&mut self) -> Option<Vec<u8>> {
        self.rhost.clone()
    }
}

fn config(socket: &std::path::Path, flag_dir: &std::path::Path) -> PamConfig {
    PamConfig {
        timeout_ms: 1000,
        socket_path: socket.to_path_buf(),
        uid: Some(0),
        flag_dir: flag_dir.to_path_buf(),
        daemon_uid: common::fixture_daemon_uid(),
        ..Default::default()
    }
}

#[test]
fn test_562_remote_host_is_ignored_silently_without_contacting_the_daemon() {
    for rhost in ["203.0.113.5", "2001:db8::1", "attacker.example", "10.0.0.2"] {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("daemon.sock");
        let listener = silent_listener(&sock);
        let mut pam = Remote {
            rhost: Some(rhost.as_bytes().to_vec()),
            ..Default::default()
        };
        let code = SoosPam::authenticate_with_feedback(&mut pam, &config(&sock, tmp.path()), 0);
        assert_eq!(code, PamResultCode::PAM_IGNORE, "{rhost}");
        assert!(
            pam.infos.is_empty(),
            "{rhost}: no message to a remote client"
        );
        assert_never_contacted(&listener, rhost);
    }
}

#[test]
fn test_562_local_or_absent_rhost_still_reaches_the_daemon() {
    for rhost in [
        None,
        Some(""),
        Some("localhost"),
        Some("127.0.0.1"),
        Some("::1"),
    ] {
        let tmp = tempdir().unwrap();
        let sock = tmp.path().join("daemon.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let daemon = spawn_daemon(listener, Verdict::Allow, ReasonClass::FaceMatch);
        let mut pam = Remote {
            rhost: rhost.map(|r| r.as_bytes().to_vec()),
            ..Default::default()
        };
        let code = SoosPam::authenticate_with_feedback(&mut pam, &config(&sock, tmp.path()), 0);
        assert!(
            daemon.join().unwrap().is_some(),
            "{rhost:?}: the daemon is asked"
        );
        assert_eq!(code, PamResultCode::PAM_SUCCESS, "{rhost:?}");
    }
}

#[test]
fn test_562_remote_host_classification() {
    for remote in [
        "203.0.113.5",
        "host.example",
        "::ffff:198.51.100.1",
        " 1.2.3.4",
    ] {
        assert!(is_remote_host(Some(remote.as_bytes())), "{remote}");
    }
    assert!(
        is_remote_host(Some(&[0xff, 0xfe][..])),
        "non-UTF-8 is remote"
    );
    for local in ["", "localhost", "127.0.0.1", "::1"] {
        assert!(!is_remote_host(Some(local.as_bytes())), "{local}");
    }
    assert!(!is_remote_host(None));
}
