//! `soos-remote sessions revoke-all` (GitHub #749, follow-up of #614, review finding RWAN-01;
//! ADR 2026-12-12 "Local Revocation of Every `soos-remote` Web Session").
//!
//! The command writes a request file, `<socket dir>/SESSIONS_REVOKE_FILE_NAME`, in the `0700`
//! socket directory (the home of the enrollment code file), atomically and with mode `0600`.
//! The running service removes that entry before every Funnel session validation and every
//! keep-alive re-validation, and at start; when the removal succeeds it ends every web session
//! without touching the registered passkeys. The request carries nothing: its content is never
//! read, only the owner's uid can create an entry in the directory, and the only effect is to
//! end sessions, so an entry that cannot be removed (a directory, an I/O error) fails closed.
//! There is no HTTP route; nothing here logs.

use std::io::ErrorKind;
use std::path::Path;

use crate::auth::RandomSource;
use crate::SESSIONS_REVOKE_FILE_NAME;
use soos_companion_state::write_atomic;

/// The only line of a request file.
const REQUEST_LINE: &str = "soos-remote-sessions-revoke-v1\n";

/// Outcome of [`take_revoke_request`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevokeRequest {
    /// No request.
    None,
    /// A request was found and removed: end every session once.
    Taken,
    /// An entry exists at the request name but cannot be removed: end every session (fail
    /// closed) until the owner removes it.
    Stuck,
}

/// Writes the request file (temp file + rename, `0600`, `O_NOFOLLOW`), replacing a previous
/// request or a symbolic link without following it. `socket_dir` must already be the prepared
/// `0700` socket directory.
///
/// # Errors
///
/// [`RevokeRequestError::Write`].
pub fn request_revoke_all(
    socket_dir: &Path,
    random: &RandomSource,
) -> Result<(), RevokeRequestError> {
    write_atomic(
        &socket_dir.join(SESSIONS_REVOKE_FILE_NAME),
        socket_dir,
        REQUEST_LINE.as_bytes(),
        random,
    )
    .map_err(|_| RevokeRequestError::Write)
}

/// One `unlink` of the request path (a symbolic link is removed itself, never followed):
/// removed → [`RevokeRequest::Taken`]; missing → [`RevokeRequest::None`]; any other failure →
/// [`RevokeRequest::Stuck`].
#[must_use]
pub fn take_revoke_request(socket_dir: &Path) -> RevokeRequest {
    match std::fs::remove_file(socket_dir.join(SESSIONS_REVOKE_FILE_NAME)) {
        Ok(()) => RevokeRequest::Taken,
        Err(err) if err.kind() == ErrorKind::NotFound => RevokeRequest::None,
        Err(_) => RevokeRequest::Stuck,
    }
}

/// [`request_revoke_all`] failure; value-free text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RevokeRequestError {
    /// The request file could not be written.
    #[error("session revocation request not written")]
    Write,
}
