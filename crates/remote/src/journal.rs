//! System-journal reading of the failed-password alerts (ADR 2026-10-06 "Failed-Password
//! Alerts in `soos-remote` From the System Journal", architect spec
//! `AI/architect_spec_remote_auth_alerts.md` §2).
//!
//! The parser, the classifier, the follower seam and the bounded line reader live in
//! `soos-password-alerts` (GitHub #671 PR 9, ADR 2026-12-12 "Extraction of
//! `soos-password-alerts` From `soos-remote`") and are re-exported here at their former paths.
//! This module keeps the production source:
//!
//! - [`JOURNALCTL_CANDIDATES`] / [`resolve_journalctl`]: the fixed, root-owned `journalctl`
//!   locations (never `PATH`).
//! - [`JournalctlSource`]: a `journalctl` child process, environment cleared, no shell, killed
//!   when its lines are dropped (the only process spawned by the companion, RMC-S24, and the
//!   only use of tokio's `process` feature, RMC-S27).
//!
//! Every journal field is untrusted input. Nothing here logs.

use std::process::Stdio;
use std::time::Duration;

use tokio::process::{Child, ChildStdout, Command};

use soos_password_alerts::journal::probe_line_is_root;
pub use soos_password_alerts::journal::{
    classify_entry, exe_for_comparison, follow_args, parse_entry, probe_args, scoped_follow_args,
    AccountClass, BoundedLineReader, EntryError, FollowStart, HelperSide, JournalCursor,
    JournalEntry, JournalError, JournalLines, JournalSource, LineRead, OwnerLogin, Signal,
    SourceClass, TrustContext, EXE_DELETED_SUFFIX, FOREIGN_UID_AUTH_PROGRAMS, LOCK_SCREEN_SERVICES,
    LOGIN_SERVICES, SETUID_AUTH_PROGRAMS, SUDO_SERVICES, UNIX_CHKPWD_PATHS,
};

use crate::JOURNAL_PROBE_TIMEOUT_MS;

/// Absolute path; never resolved through `PATH` (the environment is cleared).
pub const JOURNALCTL_PATH: &str = "/usr/bin/journalctl";

/// Fixed, ordered `journalctl` candidates. No PATH lookup, never a user-supplied path
/// (GitHub #743, spec `AI/architect_spec_intruder_alarm.md` §1a.2).
pub const JOURNALCTL_CANDIDATES: [&str; 2] =
    [JOURNALCTL_PATH, "/run/current-system/sw/bin/journalctl"];

/// The first candidate that is a regular file (symlinks followed) owned by `required_uid`,
/// without group or other write bits, with an execute bit (GitHub #743, spec
/// `AI/architect_spec_intruder_alarm.md` §1a.2; the rule of `soos_ring::tools::accept_candidate`).
///
/// The candidates are compile-time constants under root-only directories, so the check of the
/// final file is the trust rule: only root can re-point any symlink hop on the way. No
/// per-component ownership walk is made (`/nix/store` is `root:nixbld 1775`). Any `metadata`
/// error (missing, dangling, permission, loop) refuses that candidate. The accepted candidate is
/// returned as given; the caller spawns it at once.
#[must_use]
pub fn resolve_journalctl(candidates: &[&str], required_uid: u32) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::MetadataExt as _;
    candidates
        .iter()
        .find(|candidate| {
            std::path::Path::new(candidate).is_absolute()
                && std::fs::metadata(candidate).is_ok_and(|meta| {
                    meta.is_file()
                        && meta.uid() == required_uid
                        && meta.mode() & 0o022 == 0
                        && meta.mode() & 0o111 != 0
                })
        })
        .map(std::path::PathBuf::from)
}

/// A boxed, sendable future (object-safe source seam). Defined in `soos-companion-state`
/// (GitHub #671 PR 8) and re-exported at its former path.
pub use soos_companion_state::BoxFuture;

/// Production source: `journalctl` resolved from [`JOURNALCTL_CANDIDATES`] at every spawn,
/// environment cleared, working directory `/`, stdin and stderr closed, stdout piped, killed when its lines are dropped.
#[derive(Debug, Default)]
pub struct JournalctlSource;

/// The single spawn helper of the crate.
fn spawn_journalctl(args: Vec<String>) -> Result<(Child, ChildStdout), JournalError> {
    // Fixed root-owned candidates only (GitHub #743): never `PATH`, never a configured path.
    let program = resolve_journalctl(&JOURNALCTL_CANDIDATES, 0).ok_or(JournalError::NotFound)?;
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                JournalError::NotFound
            } else {
                JournalError::Spawn
            }
        })?;
    let stdout = child.stdout.take().ok_or(JournalError::Spawn)?;
    Ok((child, stdout))
}

/// The lines of a `journalctl` child; dropping it kills the child (tokio reaps it).
struct ChildLines {
    child: Child,
    reader: BoundedLineReader<ChildStdout>,
}

impl JournalLines for ChildLines {
    fn next_line(&mut self) -> BoxFuture<'_, LineRead> {
        Box::pin(self.reader.next_line())
    }

    fn child_pid(&self) -> Option<u32> {
        self.child.id()
    }
}

impl JournalSource for JournalctlSource {
    fn probe(&self) -> BoxFuture<'_, Result<(), JournalError>> {
        Box::pin(async {
            let (child, stdout) = spawn_journalctl(probe_args())?;
            let mut reader = BoundedLineReader::new(stdout);
            let outcome = tokio::time::timeout(
                Duration::from_millis(JOURNAL_PROBE_TIMEOUT_MS),
                reader.next_line(),
            )
            .await;
            drop(reader);
            drop(child);
            match outcome {
                Err(_) => Err(JournalError::ProbeTimeout),
                Ok(LineRead::Line(line)) if probe_line_is_root(&line) => Ok(()),
                Ok(_) => Err(JournalError::NoAccess),
            }
        })
    }

    fn follow(
        &self,
        start: FollowStart,
    ) -> BoxFuture<'_, Result<Box<dyn JournalLines>, JournalError>> {
        Box::pin(async move {
            // The follower runs inside the owner's service (which refuses uid 0), so the
            // process uid is the `TrustContext::owner_uid` that `server.rs` passes (`main.rs`
            // takes both from the same `getuid`): the match and the client gate agree by
            // construction (GitHub #588).
            let owner_uid = nix::unistd::getuid().as_raw();
            let (child, stdout) = spawn_journalctl(scoped_follow_args(&start, owner_uid))?;
            Ok(Box::new(ChildLines {
                child,
                reader: BoundedLineReader::new(stdout),
            }) as Box<dyn JournalLines>)
        })
    }
}
