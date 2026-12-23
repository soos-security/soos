//! The lost-mode sign of the lock screen (GitHub #908, owner decision 4 of 2026-12-23; ADR
//! 2026-12-23 "Lost Mode Survives a Reboot, Locks on Arming and Refuses the Remote Unlock",
//! amendment "Lock-screen sign").
//!
//! One bounded `RequestKind::LostModeSign` exchange: the daemon says whether the lock screen
//! shows the sign (lost mode armed **and** `[lost_mode] lock_screen_sign = true`) and the
//! optional owner-defined contact line. Discreet by default and fail-off: every error, refusal or
//! inconsistent answer shows nothing. The sign is a steady red frame and text; it never flashes
//! and never drives the lights or the ring (those stay the intruder alarm's).

use std::path::Path;
use std::time::Duration;

use soos_protocol::{decode, LostModeSignResponse, RequestKind, Response};

use crate::client::{exchange_bound, LockStatusError};

/// The fixed first line of the sign.
pub const LOST_MODE_SIGN_TEXT: &str = "Lost mode: password only";

/// Poll interval of the sign in the widget and the documented locker snippets.
pub const LOST_MODE_SIGN_POLL_MS: u64 = 2_000;

/// Colour of the steady frame (`0xRRGGBB`), the red of the alarm vignette.
pub const LOST_MODE_FRAME_RGB: u32 = 0x00E0_2424;

/// What the lock screen shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LostModeSignView {
    /// Show the sign.
    pub show: bool,
    /// The contact line (empty: none); always empty when `show` is false.
    pub contact: String,
}

/// One `LostModeSign` exchange for `uid` under `budget`.
///
/// # Errors
///
/// Every failure is a [`LockStatusError`]: no daemon, an older daemon (it closes the
/// connection), a refusal, an answer bound to another request, or an inconsistent answer.
pub fn query_lost_mode_sign(
    socket: &Path,
    uid: u32,
    budget: Duration,
) -> Result<LostModeSignView, LockStatusError> {
    let (full, request_id) = exchange_bound(socket, uid, budget, RequestKind::LostModeSign)?;
    if let Ok(answer) = decode::<LostModeSignResponse>(&full) {
        if !answer.is_current() || !answer.matches_request(&request_id) {
            return Err(LockStatusError::Decode);
        }
        return Ok(LostModeSignView {
            show: answer.show,
            contact: if answer.show {
                answer.contact
            } else {
                String::new()
            },
        });
    }
    match decode::<Response>(&full) {
        Ok(_) => Err(LockStatusError::Refused),
        Err(_) => Err(LockStatusError::Decode),
    }
}

/// [`query_lost_mode_sign`] mapped to a view: every error shows nothing.
#[must_use]
pub fn fetch_lost_mode_sign(socket: &Path, uid: u32, budget: Duration) -> LostModeSignView {
    query_lost_mode_sign(socket, uid, budget).unwrap_or_default()
}

/// The sign as text: empty when hidden, else [`LOST_MODE_SIGN_TEXT`] and, when present, the
/// contact line on a second line (no trailing newline).
#[must_use]
pub fn sign_text(view: &LostModeSignView) -> String {
    if !view.show {
        return String::new();
    }
    if view.contact.is_empty() {
        LOST_MODE_SIGN_TEXT.to_owned()
    } else {
        format!("{LOST_MODE_SIGN_TEXT}\n{}", view.contact)
    }
}
