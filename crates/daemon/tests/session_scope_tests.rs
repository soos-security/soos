//! Contractual tests: another account's logind sessions never switch face off for the target
//! (security review 2026-11-10, XDOS-01, GitHub #640; matrix rows DAL13-DAL14).
//!
//! Contract:
//! - `SystemLogind::sessions_of_user(uid)` reads `<users_dir>/<uid>` (`SESSIONS=`) and only the
//!   records it lists; foreign sessions (count, `.ref` entries, oversized records) are never
//!   read. It falls back to the whole-directory scan only when the user record does not exist.
//! - The same-UID path (screen lockers) and the user-manager path (desktop terminals, preview
//!   placement) use it, so 1100 foreign sessions no longer yield `LogindUnavailable`.
//! - An oversized user record, or one listing more than `MAX_SCANNED_SESSIONS` IDs, fails
//!   closed; a listed record of another UID never grants anything.
//! - Presence selects seat sessions before applying `MAX_PRESENCE_SEAT_SESSIONS`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use soos_daemon::peercred::PeerCredentials;
use soos_daemon::presence::logind::{select_seat_sessions, PresenceLogindError};
use soos_daemon::presence::MAX_PRESENCE_SEAT_SESSIONS;
use soos_daemon::session_policy::{
    LocalSessionPolicy, LogindSource, PeerPlacement, SessionDenial, SystemLogind,
    MAX_SCANNED_SESSIONS, MAX_USER_RECORD_SIZE,
};
use tempfile::{tempdir, TempDir};

const OWNER: u32 = 1000;
const OTHER: u32 = 2000;
const OWNER_LOCAL: &str =
    "UID=1000\nUSER=alice\nACTIVE=1\nSTATE=active\nREMOTE=0\nTYPE=wayland\nCLASS=user\nSEAT=seat0\n";
const OTHER_REMOTE: &str =
    "UID=2000\nUSER=mallory\nACTIVE=1\nSTATE=active\nREMOTE=1\nTYPE=tty\nCLASS=user\n";
const GNOME_TERMINAL_CGROUP: &str =
    "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-terminal.scope\n";

struct Fixture {
    _dir: TempDir,
    run: PathBuf,
}

impl Fixture {
    fn sessions(&self) -> PathBuf {
        self.run.join("sessions")
    }
    fn users(&self) -> PathBuf {
        self.run.join("users")
    }
    fn proc_root(&self) -> PathBuf {
        self.run.join("proc")
    }
    fn source(&self) -> SystemLogind {
        SystemLogind::with_paths(self.sessions(), self.proc_root())
    }
}

/// 1100 remote sessions of another account (each with a `.ref` entry) and one local seat
/// session `c1` of the owner, listed in the owner's user record.
fn flooded() -> Fixture {
    let dir = tempdir().expect("tempdir");
    let run = dir.path().join("systemd");
    let sessions = run.join("sessions");
    fs::create_dir_all(&sessions).expect("sessions");
    fs::create_dir_all(run.join("users")).expect("users");
    for i in 0..1100u32 {
        fs::write(sessions.join(format!("{}", 5000 + i)), OTHER_REMOTE).expect("foreign");
        fs::write(sessions.join(format!("{}.ref", 5000 + i)), "").expect("ref");
    }
    fs::write(sessions.join("c1"), OWNER_LOCAL).expect("owner");
    fs::write(
        run.join("users").join(OWNER.to_string()),
        "NAME=alice\nSTATE=active\nSESSIONS=c1\nSEATS=seat0\nACTIVE_SESSIONS=c1\n",
    )
    .expect("user record");
    let pid_dir = run.join("proc").join("4242");
    fs::create_dir_all(&pid_dir).expect("pid");
    fs::write(pid_dir.join("cgroup"), GNOME_TERMINAL_CGROUP).expect("cgroup");
    Fixture { _dir: dir, run }
}

fn user_peer(uid: u32) -> PeerCredentials {
    PeerCredentials {
        uid,
        gid: uid,
        pid: Some(3000),
    }
}

fn root_peer(pid: i32) -> PeerCredentials {
    PeerCredentials {
        uid: 0,
        gid: 0,
        pid: Some(pid),
    }
}

fn write_user_record(dir: &Path, uid: u32, content: &str) {
    fs::write(dir.join(uid.to_string()), content).expect("user record");
}

#[test]
fn test_dal13_foreign_session_flood_does_not_deny_the_screen_locker() {
    let f = flooded();
    assert!(
        f.source().sessions().is_err(),
        "precondition: the whole-directory scan fails closed on the flood"
    );
    let records = f.source().sessions_of_user(OWNER).expect("scoped read");
    assert_eq!(records.len(), 1);
    let policy = LocalSessionPolicy::new(Arc::new(f.source()));
    assert_eq!(policy.authorize_auth(&user_peer(OWNER), OWNER), Ok(()));
}

#[test]
fn test_dal13_foreign_session_flood_does_not_deny_the_desktop_terminal() {
    let f = flooded();
    let policy = LocalSessionPolicy::new(Arc::new(f.source()));
    assert_eq!(policy.authorize_auth(&root_peer(4242), OWNER), Ok(()));
    assert_eq!(
        policy.authorize_preview_placement(OWNER, &PeerPlacement::UserManager(OWNER)),
        Ok(())
    );
}

#[test]
fn test_dal13_oversized_foreign_record_does_not_deny_the_target() {
    let f = flooded();
    let mut huge = String::from(OTHER_REMOTE);
    while huge.len() < 5000 {
        huge.push_str("X=padding\n");
    }
    fs::write(f.sessions().join("9999"), huge).expect("oversized foreign record");
    let policy = LocalSessionPolicy::new(Arc::new(f.source()));
    assert_eq!(policy.authorize_auth(&user_peer(OWNER), OWNER), Ok(()));
}

#[test]
fn test_dal13_target_remote_session_still_refuses_the_user_manager_path() {
    let f = flooded();
    fs::write(
        f.sessions().join("c7"),
        "UID=1000\nACTIVE=1\nSTATE=active\nREMOTE=1\nCLASS=user\n",
    )
    .expect("owner ssh");
    write_user_record(&f.users(), OWNER, "SESSIONS=c1 c7\n");
    let policy = LocalSessionPolicy::new(Arc::new(f.source()));
    assert_eq!(
        policy.authorize_auth(&root_peer(4242), OWNER),
        Err(SessionDenial::UserManagerCallerRemoteSessionActive)
    );
}

#[test]
fn test_dal13_listed_record_without_uid_counts_as_possibly_remote() {
    let f = flooded();
    fs::write(f.sessions().join("c9"), "ACTIVE=1\nREMOTE=0\nCLASS=user\n").expect("no uid");
    write_user_record(&f.users(), OWNER, "SESSIONS=c1 c9\n");
    let policy = LocalSessionPolicy::new(Arc::new(f.source()));
    assert_eq!(
        policy.authorize_auth(&root_peer(4242), OWNER),
        Err(SessionDenial::UserManagerCallerRemoteSessionActive)
    );
}

#[test]
fn test_dal13_listed_foreign_record_never_grants() {
    let f = flooded();
    write_user_record(&f.users(), OWNER, "SESSIONS=5000\n");
    let policy = LocalSessionPolicy::new(Arc::new(f.source()));
    assert_eq!(
        policy.authorize_auth(&user_peer(OWNER), OWNER),
        Err(SessionDenial::TargetNoLocalActiveSession)
    );
}

#[test]
fn test_dal13_vanished_listed_session_is_skipped() {
    let f = flooded();
    write_user_record(&f.users(), OWNER, "SESSIONS=gone c1\n");
    let records = f
        .source()
        .sessions_of_user(OWNER)
        .expect("vanished skipped");
    assert_eq!(records.len(), 1);
}

#[test]
fn test_dal13_bad_user_records_fail_closed() {
    let f = flooded();
    let mut oversized = String::from("SESSIONS=c1\n");
    while u64::try_from(oversized.len()).unwrap() < MAX_USER_RECORD_SIZE {
        oversized.push_str("X=padding\n");
    }
    write_user_record(&f.users(), OWNER, &oversized);
    assert!(f.source().sessions_of_user(OWNER).is_err());
    let policy = LocalSessionPolicy::new(Arc::new(f.source()));
    assert_eq!(
        policy.authorize_auth(&user_peer(OWNER), OWNER),
        Err(SessionDenial::LogindUnavailable)
    );

    let mut many = String::from("SESSIONS=");
    for i in 0..=MAX_SCANNED_SESSIONS {
        let _ = write!(many, "c{i} ");
    }
    many.push('\n');
    write_user_record(&f.users(), OWNER, &many);
    assert!(f.source().sessions_of_user(OWNER).is_err());
}

#[test]
fn test_dal13_missing_user_record_falls_back_to_the_full_scan() {
    let f = flooded();
    fs::remove_file(f.users().join(OWNER.to_string())).expect("remove");
    assert!(
        f.source().sessions_of_user(OWNER).is_err(),
        "without a user record the full scan (and its bound) applies"
    );
    let dir = tempdir().expect("tempdir");
    let sessions = dir.path().join("sessions");
    fs::create_dir_all(&sessions).expect("sessions");
    fs::write(sessions.join("2"), OWNER_LOCAL).expect("owner");
    let source = SystemLogind::with_paths(sessions, dir.path().join("proc"));
    assert_eq!(source.sessions_of_user(OWNER).expect("full scan").len(), 1);
    let _ = OTHER;
}

#[test]
fn test_dal13_explicit_users_dir_override() {
    let f = flooded();
    let alt = f.run.join("alt-users");
    fs::create_dir_all(&alt).expect("alt");
    write_user_record(&alt, OWNER, "SESSIONS=c1\n");
    fs::remove_file(f.users().join(OWNER.to_string())).expect("remove default");
    let source = f.source().with_users_dir(alt);
    assert_eq!(source.sessions_of_user(OWNER).expect("override").len(), 1);
}

#[test]
fn test_dal14_presence_selects_seat_sessions_before_its_bound() {
    let mut listing: Vec<(String, u32, String, String, u32)> = (0..1100u32)
        .map(|i| {
            (
                format!("{}", 5000 + i),
                OTHER,
                "mallory".to_string(),
                String::new(),
                i,
            )
        })
        .collect();
    listing.push(("c1".into(), OWNER, "alice".into(), "seat0".into(), 9999));
    let selected = select_seat_sessions(listing).expect("seatless sessions are ignored");
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].0.as_str(), "c1");
    assert_eq!(selected[0].1, 9999);
}

#[test]
fn test_dal14_presence_seat_bound_still_applies() {
    let listing: Vec<(String, u32, String, String, u32)> = (0..=MAX_PRESENCE_SEAT_SESSIONS)
        .map(|i| {
            (
                format!("c{i}"),
                OWNER,
                "alice".to_string(),
                "seat0".to_string(),
                u32::try_from(i).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        select_seat_sessions(listing).err(),
        Some(PresenceLogindError::TooManySessions)
    );
}
