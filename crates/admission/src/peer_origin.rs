//! Real UID of a root PAM peer (security review 2026-11-10, finding `PAM-01`, GitHub #558).
//!
//! `SO_PEERCRED` reports the **effective** UID, so every setuid-root PAM host (`sudo`,
//! `su -`, `polkit-agent-helper-1`) is an euid-0 peer whatever account launched it. The
//! real UID of the connecting process distinguishes a genuine root host from a setuid one,
//! so [`crate::limits::PeerConnectionLimiter::try_acquire_root`] can bound how much of the
//! global capacity one unprivileged invoker takes through such hosts.
//!
//! Read-only, byte-bounded, and **fail open to [`RootPeerOrigin::Unknown`]**: a legitimate
//! root PAM host is never refused because its `/proc` entry could not be read
//! (`AI/architect_spec_pam_stack_and_peer_deadline.md` §4.5). No `unsafe`.

use std::fmt::Debug;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// Procfs mount point used to resolve a peer PID. Re-exported from
/// [`crate::session_policy::DEFAULT_PROC_ROOT`] so the value lives in exactly one place.
pub use crate::session_policy::DEFAULT_PROC_ROOT;

/// Prefix of `/proc/<pid>/status` examined for the `Uid:` line (the kernel writes it as the
/// ninth line, about 200 bytes in). Only complete lines inside the prefix are parsed, so a
/// long `Groups:` line later in the file is never read and the read stays bounded whatever
/// the process's supplementary groups.
pub const MAX_PROC_STATUS_BYTES: u64 = 4096;

/// Index of the real UID among the four values of the `Uid:` line (real, effective, saved
/// set, filesystem).
pub const STATUS_UID_REAL: usize = 0;
/// Index of the effective UID in the same line.
pub const STATUS_UID_EFFECTIVE: usize = 1;

/// Where a root peer's privileges come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootPeerOrigin {
    /// The peer process's real UID is 0: a genuine root PAM host (`gdm-session-worker`,
    /// `login`, `sshd`, a root shell's `sudo`). Bounded only by the global capacity, as
    /// before this change.
    Root,
    /// A setuid-root host whose real UID is the unprivileged `invoker` (never 0).
    Setuid(u32),
    /// The real UID could not be established. Admitted exactly like [`Self::Root`].
    Unknown,
}

impl RootPeerOrigin {
    /// The invoking account a root permit is counted against; `None` for [`Self::Root`] and
    /// [`Self::Unknown`].
    #[must_use]
    pub const fn invoker(self) -> Option<u32> {
        match self {
            Self::Setuid(uid) => Some(uid),
            Self::Root | Self::Unknown => None,
        }
    }
}

/// Why the real UID of a root peer could not be read. Every variant yields
/// [`RootPeerOrigin::Unknown`]; no variant ever refuses a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PeerOriginError {
    /// The kernel gave no usable peer PID (absent, or `<= 0`: a peer in a PID namespace the
    /// daemon cannot map).
    #[error("peer pid unavailable")]
    MissingPid,
    /// `/proc/<pid>/status` is absent (the host already exited), unreadable, or not
    /// reachable without following a symlink.
    #[error("peer status unreadable")]
    Unreadable,
    /// No complete `Uid:` line inside the bounded prefix, or it does not hold exactly four
    /// ASCII-decimal `u32` values.
    #[error("peer status malformed")]
    Malformed,
    /// The effective UID in `status` differs from the `SO_PEERCRED` UID: the PID was reused
    /// or the process changed credentials, so the file does not describe the connecting
    /// process.
    #[error("peer status effective uid does not match SO_PEERCRED")]
    Mismatch,
}

/// Injectable source of the four UIDs of a peer process (the test seam, as
/// [`crate::session_policy::LogindSource`] is for cgroups).
pub trait PeerUidSource: Debug + Send + Sync {
    /// The four UIDs (real, effective, saved set, filesystem) of `pid`.
    ///
    /// # Errors
    /// Returns [`PeerOriginError`] when they cannot be established.
    fn process_uids(&self, pid: i32) -> Result<[u32; 4], PeerOriginError>;
}

/// Production source: `<proc_root>/<pid>/status`, opened `O_NOFOLLOW | O_CLOEXEC`, at most
/// [`MAX_PROC_STATUS_BYTES`] bytes read, only complete lines parsed.
#[derive(Debug, Clone)]
pub struct ProcPeerUidSource {
    proc_root: PathBuf,
}

impl ProcPeerUidSource {
    /// Source over an explicit procfs root (tests pass a fixture directory).
    #[must_use]
    pub fn with_proc_root(proc_root: PathBuf) -> Self {
        Self { proc_root }
    }
}

impl Default for ProcPeerUidSource {
    /// [`DEFAULT_PROC_ROOT`].
    fn default() -> Self {
        Self::with_proc_root(PathBuf::from(DEFAULT_PROC_ROOT))
    }
}

impl PeerUidSource for ProcPeerUidSource {
    fn process_uids(&self, pid: i32) -> Result<[u32; 4], PeerOriginError> {
        let path = self.proc_root.join(pid.to_string()).join("status");
        let status = read_complete_lines(&path, MAX_PROC_STATUS_BYTES)
            .map_err(|_| PeerOriginError::Unreadable)?;
        parse_status_uids(&status)
    }
}

/// The four UIDs (real, effective, saved set, filesystem) of a single `Uid:` line.
///
/// `None` when `line` does not start with `Uid:`, or does not hold exactly four
/// ASCII-decimal `u32` tokens. Never panics: no indexing, `str::parse` rejects anything
/// that is not plain decimal digits (no sign, no `0x`, nothing above `u32::MAX`).
fn parse_uid_line(line: &[u8]) -> Option<[u32; 4]> {
    let text = std::str::from_utf8(line).ok()?;
    let rest = text.strip_prefix("Uid:")?;
    let mut values: Vec<u32> = Vec::with_capacity(4);
    for token in rest.split_whitespace() {
        if values.len() >= 4 {
            return None;
        }
        values.push(token.parse().ok()?);
    }
    if values.len() == 4 {
        <[u32; 4]>::try_from(values.as_slice()).ok()
    } else {
        None
    }
}

/// The four UIDs of the first complete `Uid:` line of a `/proc/<pid>/status` prefix.
///
/// Pure (no I/O), so the parser is tested without procfs. A value must be ASCII decimal
/// digits only, no sign, and fit `u32`; the line must hold exactly four values. Only
/// **complete** lines (terminated by `\n` inside `status`) are considered, so a line cut by
/// a byte cap upstream (no trailing newline) is never parsed as data.
///
/// # Errors
/// [`PeerOriginError::Malformed`] in every other case.
pub fn parse_status_uids(status: &[u8]) -> Result<[u32; 4], PeerOriginError> {
    let mut rest = status;
    while let Some(pos) = rest.iter().position(|&b| b == b'\n') {
        let (line, after_newline) = rest.split_at(pos);
        if let Some(values) = parse_uid_line(line) {
            return Ok(values);
        }
        rest = after_newline.get(1..).unwrap_or(&[]);
    }
    Err(PeerOriginError::Malformed)
}

/// At most `cap` bytes of `path` (`O_NOFOLLOW | O_CLOEXEC`). A file longer than `cap` is cut
/// to its first `cap` bytes, then after their last newline, so a line cut by the cap is
/// never parsed (no newline: nothing is kept). Mirrors
/// `crates/admin-cli/src/network_lock.rs:610-622`, already audited for this exact pattern.
fn read_complete_lines(path: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = read_at_most(path, cap.saturating_add(1))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > cap {
        let keep = usize::try_from(cap).unwrap_or(usize::MAX);
        bytes.truncate(keep);
        let complete = bytes
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |last| last.saturating_add(1));
        bytes.truncate(complete);
    }
    Ok(bytes)
}

/// The first `cap` bytes (at most) of `path` (`O_NOFOLLOW | O_CLOEXEC`).
fn read_at_most(path: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Classifies a root peer. `peer_uid` is the `SO_PEERCRED` (effective) UID and must be 0;
/// any other value returns [`RootPeerOrigin::Unknown`] (defensive; the caller gates on 0).
///
/// Never returns an error: every failure becomes [`RootPeerOrigin::Unknown`], which is
/// admitted exactly like [`RootPeerOrigin::Root`]. The reason is returned alongside so the
/// dispatcher can log it at `debug` and a test can assert the diagnosis directly.
///
/// Rules, in order (`AI/architect_spec_pam_stack_and_peer_deadline.md` §4.1):
/// 1. `peer_uid != 0` -> `(Unknown, None)` (defensive; never reached by the dispatcher).
/// 2. `peer_pid` absent, `0` or negative -> `(Unknown, Some(MissingPid))`.
/// 3. `source.process_uids(pid)` fails -> `(Unknown, Some(err))`.
/// 4. the `status` effective UID != `peer_uid` -> `(Unknown, Some(Mismatch))` (PID-reuse
///    guard).
/// 5. the `status` real UID is `0` -> `(Root, None)`.
/// 6. otherwise -> `(Setuid(real_uid), None)`.
#[must_use]
pub fn classify_root_peer_origin(
    peer_uid: u32,
    peer_pid: Option<i32>,
    source: &dyn PeerUidSource,
) -> (RootPeerOrigin, Option<PeerOriginError>) {
    if peer_uid != 0 {
        return (RootPeerOrigin::Unknown, None);
    }
    let Some(pid) = peer_pid.filter(|pid| *pid > 0) else {
        return (RootPeerOrigin::Unknown, Some(PeerOriginError::MissingPid));
    };
    let uids = match source.process_uids(pid) {
        Ok(uids) => uids,
        Err(err) => return (RootPeerOrigin::Unknown, Some(err)),
    };
    let [real, effective, _saved, _filesystem] = uids;
    if effective != peer_uid {
        return (RootPeerOrigin::Unknown, Some(PeerOriginError::Mismatch));
    }
    if real == 0 {
        return (RootPeerOrigin::Root, None);
    }
    (RootPeerOrigin::Setuid(real), None)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
    )]

    use super::*;
    use std::fs;
    use std::io::Write as _;
    use std::os::unix::fs::symlink;
    use tempfile::tempdir;

    /// A real kernel-shaped `/proc/<pid>/status` prefix (truncated like the real file: a
    /// `Uid:` line as the ninth line, a long `Groups:` line later).
    fn real_status_prefix(real: u32, effective: u32) -> Vec<u8> {
        let groups = "Groups: ".to_string() + &vec!["1000"; 200].join(" ") + "\n";
        format!(
            "Name:\tsudo\n\
             Umask:\t0022\n\
             State:\tR (running)\n\
             Tgid:\t4242\n\
             Ngid:\t0\n\
             Pid:\t4242\n\
             PPid:\t1\n\
             TracerPid:\t0\n\
             Uid:\t{real}\t{effective}\t{real}\t{real}\n\
             Gid:\t0\t0\t0\t0\n\
             {groups}"
        )
        .into_bytes()
    }

    // -----------------------------------------------------------------------
    // DAL17 — parse_status_uids (pure)
    // -----------------------------------------------------------------------

    #[test]
    fn test_dal17_parse_status_uids_round_trips_a_real_kernel_prefix() {
        let status = real_status_prefix(1000, 0);
        let uids = parse_status_uids(&status).expect("a real status prefix parses");
        assert_eq!(uids[STATUS_UID_REAL], 1000);
        assert_eq!(uids[STATUS_UID_EFFECTIVE], 0);
        assert_eq!(uids, [1000, 0, 1000, 1000]);
    }

    #[test]
    fn test_dal17_parse_status_uids_rejects_three_values() {
        let status = b"Name:\tx\nUid:\t1\t2\t3\n".to_vec();
        assert_eq!(parse_status_uids(&status), Err(PeerOriginError::Malformed));
    }

    #[test]
    fn test_dal17_parse_status_uids_rejects_five_values() {
        let status = b"Name:\tx\nUid:\t1\t2\t3\t4\t5\n".to_vec();
        assert_eq!(parse_status_uids(&status), Err(PeerOriginError::Malformed));
    }

    #[test]
    fn test_dal17_parse_status_uids_rejects_non_decimal() {
        let status = b"Name:\tx\nUid:\t1000\t0x0\t0\t0\n".to_vec();
        assert_eq!(parse_status_uids(&status), Err(PeerOriginError::Malformed));
    }

    #[test]
    fn test_dal17_parse_status_uids_rejects_above_u32_max() {
        let status = b"Name:\tx\nUid:\t4294967296\t0\t0\t0\n".to_vec();
        assert_eq!(parse_status_uids(&status), Err(PeerOriginError::Malformed));
    }

    #[test]
    fn test_dal17_parse_status_uids_rejects_a_uid_line_cut_by_the_cap() {
        // No trailing newline inside the prefix: the caller (ProcPeerUidSource /
        // read_complete_lines) would already have truncated this away, so the pure parser
        // sees an incomplete line and must reject it, never panic or guess a value.
        let status = b"Name:\tx\nUid:\t1000\t0\t1000\t10".to_vec();
        assert_eq!(parse_status_uids(&status), Err(PeerOriginError::Malformed));
    }

    #[test]
    fn test_dal17_parse_status_uids_rejects_a_prefix_with_no_uid_line() {
        let status = b"Name:\tx\nState:\tR (running)\nPid:\t1\n".to_vec();
        assert_eq!(parse_status_uids(&status), Err(PeerOriginError::Malformed));
    }

    #[test]
    fn test_dal17_parse_status_uids_never_panics_on_arbitrary_bytes() {
        let samples: &[&[u8]] = &[
            b"",
            b"\0\0\0\0",
            b"Uid:",
            b"Uid:\n",
            b"Uid:\t\t\t\t\n",
            b"Uid:\t-1\t0\t0\t0\n",
            b"Uid:\t 1000 \t0\t0\t0\n",
            &[0xFFu8; 64],
            b"Uid:\t18446744073709551616\t0\t0\t0\n",
            b"Uid:\t1000\t0\t1000\t1000\nUid:\t2\t2\t2\t2\n",
        ];
        for sample in samples {
            // Must return Ok or Malformed; must never panic.
            let _ = parse_status_uids(sample);
        }
        // A purely random byte soup must also never panic.
        for seed in 0_u32..64 {
            let bytes: Vec<u8> = (0_u32..256)
                .map(|i| (seed.wrapping_mul(2654435761).wrapping_add(i)) as u8)
                .collect();
            let _ = parse_status_uids(&bytes);
        }
    }

    // -----------------------------------------------------------------------
    // DAL17 — ProcPeerUidSource (bounded I/O against a tempfile fixture directory)
    // -----------------------------------------------------------------------

    fn write_status(proc_root: &std::path::Path, pid: i32, content: &[u8]) {
        let dir = proc_root.join(pid.to_string());
        fs::create_dir_all(&dir).expect("create pid dir");
        let mut f = fs::File::create(dir.join("status")).expect("create status");
        f.write_all(content).expect("write status");
    }

    #[test]
    fn test_dal17_proc_peer_uid_source_reads_the_injected_proc_root() {
        let root = tempdir().expect("tempdir");
        write_status(root.path(), 4242, &real_status_prefix(1000, 0));
        let source = ProcPeerUidSource::with_proc_root(root.path().to_path_buf());
        let uids = source.process_uids(4242).expect("a real fixture parses");
        assert_eq!(uids, [1000, 0, 1000, 1000]);
    }

    #[test]
    fn test_dal17_proc_peer_uid_source_respects_the_byte_cap() {
        let root = tempdir().expect("tempdir");
        // A Groups: line far beyond MAX_PROC_STATUS_BYTES must not prevent Uid: (inside the
        // cap) from being parsed.
        let mut content = real_status_prefix(1000, 0);
        content.extend(std::iter::repeat_n(b'x', 1024 * 1024));
        write_status(root.path(), 7, &content);
        let source = ProcPeerUidSource::with_proc_root(root.path().to_path_buf());
        let uids = source
            .process_uids(7)
            .expect("Uid: inside the cap still parses despite a huge trailing Groups: line");
        assert_eq!(uids, [1000, 0, 1000, 1000]);
    }

    #[test]
    fn test_dal17_proc_peer_uid_source_does_not_follow_a_symlink() {
        let root = tempdir().expect("tempdir");
        let real_dir = root.path().join("real-target");
        fs::create_dir_all(&real_dir).expect("create real target dir");
        fs::write(real_dir.join("status"), real_status_prefix(1000, 0)).expect("write status");
        let pid_dir = root.path().join("9");
        fs::create_dir_all(&pid_dir).expect("create pid dir");
        symlink(real_dir.join("status"), pid_dir.join("status")).expect("symlink status");
        let source = ProcPeerUidSource::with_proc_root(root.path().to_path_buf());
        assert_eq!(
            source.process_uids(9),
            Err(PeerOriginError::Unreadable),
            "a symlinked status file must be refused (O_NOFOLLOW), never followed"
        );
    }

    #[test]
    fn test_dal17_proc_peer_uid_source_missing_directory_is_unreadable() {
        let root = tempdir().expect("tempdir");
        let source = ProcPeerUidSource::with_proc_root(root.path().to_path_buf());
        assert_eq!(
            source.process_uids(123_456),
            Err(PeerOriginError::Unreadable)
        );
    }

    #[test]
    fn test_dal17_proc_peer_uid_source_default_uses_default_proc_root() {
        assert_eq!(DEFAULT_PROC_ROOT, "/proc");
        let _source = ProcPeerUidSource::default();
    }

    // -----------------------------------------------------------------------
    // DAL18 — classify_root_peer_origin (all 6 outcomes of spec §4.1)
    // -----------------------------------------------------------------------

    /// A canned [`PeerUidSource`] returning one fixed outcome for every pid, with no
    /// filesystem at all.
    #[derive(Debug)]
    struct FixedUidSource(Result<[u32; 4], PeerOriginError>);

    impl PeerUidSource for FixedUidSource {
        fn process_uids(&self, _pid: i32) -> Result<[u32; 4], PeerOriginError> {
            self.0
        }
    }

    #[test]
    fn test_dal18_classify_real_uid_0_is_root() {
        let source = FixedUidSource(Ok([0, 0, 0, 0]));
        assert_eq!(
            classify_root_peer_origin(0, Some(4242), &source),
            (RootPeerOrigin::Root, None)
        );
    }

    #[test]
    fn test_dal18_classify_real_uid_1000_effective_0_is_setuid() {
        let source = FixedUidSource(Ok([1000, 0, 1000, 1000]));
        assert_eq!(
            classify_root_peer_origin(0, Some(4242), &source),
            (RootPeerOrigin::Setuid(1000), None)
        );
    }

    #[test]
    fn test_dal18_classify_missing_pid_is_unknown() {
        let source = FixedUidSource(Ok([0, 0, 0, 0]));
        for missing in [None, Some(0), Some(-1)] {
            assert_eq!(
                classify_root_peer_origin(0, missing, &source),
                (RootPeerOrigin::Unknown, Some(PeerOriginError::MissingPid))
            );
        }
    }

    #[test]
    fn test_dal18_classify_unreadable_status_is_unknown() {
        let source = FixedUidSource(Err(PeerOriginError::Unreadable));
        assert_eq!(
            classify_root_peer_origin(0, Some(4242), &source),
            (RootPeerOrigin::Unknown, Some(PeerOriginError::Unreadable))
        );
    }

    #[test]
    fn test_dal18_classify_malformed_status_is_unknown() {
        let source = FixedUidSource(Err(PeerOriginError::Malformed));
        assert_eq!(
            classify_root_peer_origin(0, Some(4242), &source),
            (RootPeerOrigin::Unknown, Some(PeerOriginError::Malformed))
        );
    }

    #[test]
    fn test_dal18_classify_effective_uid_mismatch_pid_reuse_is_unknown() {
        // SO_PEERCRED says euid 0, but /proc/<pid>/status now describes a different
        // (reused) process whose effective uid is 1000: the file no longer describes the
        // connecting process.
        let source = FixedUidSource(Ok([1000, 1000, 1000, 1000]));
        assert_eq!(
            classify_root_peer_origin(0, Some(4242), &source),
            (RootPeerOrigin::Unknown, Some(PeerOriginError::Mismatch))
        );
    }

    #[test]
    fn test_dal18_root_peer_origin_invoker() {
        assert_eq!(RootPeerOrigin::Root.invoker(), None);
        assert_eq!(RootPeerOrigin::Unknown.invoker(), None);
        assert_eq!(RootPeerOrigin::Setuid(1000).invoker(), Some(1000));
    }
}
