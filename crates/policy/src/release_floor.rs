//! Constant-time denial policy (security review 2026-11-10, GitHub #631 / VPAD-01).
//!
//! `verdict_release_ns` is the single function deciding when a rendered [`Verdict`] may be
//! written to the PAM client. `Allow` is released as soon as it is decided: a success has no
//! reason to wait. **Every** other verdict is released at `floor_ns`, whatever the instant it
//! was decided at and whatever its reason, so a presentation-attack veto (which ends the
//! consensus loop at the first spoof-classified capture), a non-match, a no-face run, a stale
//! capture, an unavailable camera and an internal abort are indistinguishable by response
//! latency.
//!
//! A verdict decided at or after `floor_ns` is released at once, so the floor never extends a
//! request past its own deadline.

use soos_protocol::Verdict;

/// Whether this verdict must be held until the floor (`true` for every non-`Allow` verdict).
#[must_use]
pub const fn verdict_waits_for_floor(verdict: Verdict) -> bool {
    !matches!(verdict, Verdict::Allow)
}

/// Monotonic instant at which a rendered `Auth` verdict may be written to the client.
///
/// Semantics, exhaustively:
///
/// | `verdict` | `decided_at_ns` vs `floor_ns` | result |
/// |---|---|---|
/// | `Allow` | any | `decided_at_ns` |
/// | any other | `decided_at_ns < floor_ns` | `floor_ns` |
/// | any other | `decided_at_ns >= floor_ns` | `decided_at_ns` |
///
/// No arithmetic: the function only selects between its two inputs, so it cannot overflow and
/// `u64::MAX` is a legal `floor_ns`.
#[must_use]
pub const fn verdict_release_ns(verdict: Verdict, decided_at_ns: u64, floor_ns: u64) -> u64 {
    if verdict_waits_for_floor(verdict) && decided_at_ns < floor_ns {
        floor_ns
    } else {
        decided_at_ns
    }
}
