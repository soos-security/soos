//! Kernel peer credentials of a connecting Unix socket peer (`SO_PEERCRED`).
//!
//! Only the value type lives here (GitHub #671, PR 5 of the split of the daemon): the
//! `getsockopt(SO_PEERCRED)` query on a Tokio `UnixStream` (`get_peer_credentials`) and
//! `verify_peer_credentials` stay in `soos-daemon`, which re-exports this type at
//! `soos_daemon::peercred::PeerCredentials`.

/// Extracted kernel credentials for a connecting Unix socket peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerCredentials {
    /// Effective user ID of the connecting process.
    pub uid: u32,
    /// Effective group ID of the connecting process.
    pub gid: u32,
    /// Process ID of the connecting process (if available from kernel).
    pub pid: Option<i32>,
}
