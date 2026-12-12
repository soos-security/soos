//! Listener-owner check (spec §3.3 "Server owner check", Revision 9): every LISTEN entry on
//! the port in `/proc/net/tcp` and `/proc/net/tcp6` must belong to the expected uid, and at
//! least one of them must be on an accepted local address (loopback or the wildcard, in the
//! forms the kernel prints).
//!
//! Phase 2 (TDD Red) skeleton.

/// Most lines read from one file.
pub const MAX_PROC_LINES: usize = 4096;
/// Longest accepted line.
pub const MAX_PROC_LINE_BYTES: usize = 512;
/// The default expected owner of the server (root).
pub const DEFAULT_SERVER_UID: u32 = 0;

/// A refusal of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OwnerError {
    /// A LISTEN entry on the port belongs to another uid.
    #[error("openrgb server not owned by the expected user")]
    NotOwned,
    /// No LISTEN entry on an accepted address.
    #[error("openrgb server not listening")]
    NoListener,
    /// A line that is not a socket entry.
    #[error("openrgb listener table malformed")]
    Malformed,
    /// Too many lines or a line too long.
    #[error("openrgb listener table too long")]
    TooLong,
    /// The table could not be read.
    #[error("openrgb listener table unreadable")]
    Io,
}

/// Pure check over the two table texts.
///
/// # Errors
/// Every [`OwnerError`] but `Io`.
pub fn check_listeners(
    _tcp: &str,
    _tcp6: &str,
    _port: u16,
    _expected_uid: u32,
) -> Result<(), OwnerError> {
    Err(OwnerError::Io)
}

/// Reads `/proc/net/tcp` and `/proc/net/tcp6` (bounded) and runs [`check_listeners`].
///
/// # Errors
/// Every [`OwnerError`].
pub fn check_server_owner(_port: u16, _expected_uid: u32) -> Result<(), OwnerError> {
    Err(OwnerError::Io)
}
