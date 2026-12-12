//! The CSPRNG seam of the remote companion (ADR 2026-10-06 "Tailscale Funnel Access and
//! In-House Passkey Authentication for `soos-remote`", architect spec §5.2; moved from
//! `auth.rs` by GitHub #671).
//!
//! `getrandom::fill` is the only random source of the companion family; every consumer takes
//! a [`RandomSource`] so tests inject a failing or scripted source.

use std::sync::Arc;

/// CSPRNG seam. Production: `getrandom::fill`; tests inject a failing or scripted source.
pub type RandomSource = Arc<dyn Fn(&mut [u8]) -> Result<(), RandomError> + Send + Sync>;

/// The production CSPRNG: `getrandom::fill` (the only random source of the crate).
#[must_use]
pub fn system_random() -> RandomSource {
    Arc::new(|buf: &mut [u8]| getrandom::fill(buf).map_err(|_| RandomError::Failed))
}

/// RNG failure (`503 unavailable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RandomError {
    /// The random source failed.
    #[error("random source failed")]
    Failed,
}
