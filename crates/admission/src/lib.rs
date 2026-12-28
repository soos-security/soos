//! Tokio-free admission logic of the soos root daemon (GitHub #671, PR 5 of the split of the
//! daemon; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and 5; ADR 2026-12-10
//! "Split of `soos-daemon`: Admission Crate and Test-Binary Consolidation").
//!
//! Everything the daemon decides about a connecting peer before any camera or model work,
//! moved verbatim from `crates/daemon/src`:
//!
//! - [`session_policy`] and [`session`]: the local-session binding of facial `Auth` requests
//!   (logind state, `/proc/<pid>/cgroup` placement) and the session validator.
//! - [`peer_origin`]: the real UID behind a root peer (`/proc/<pid>/status`), for the
//!   per-invoker cap of setuid PAM hosts.
//! - [`subordinate_ids`]: the bounded `/etc/subuid` reader.
//! - [`limits`]: per-peer connection limits and their configuration.
//! - [`event_gate`]: the `PasswordFailed` event gate and its quotas.
//! - [`preview_peer`]: the cgroup classification of preview peers.
//! - [`log_throttle`]: the rejection log throttle.
//! - [`peercred`]: the [`PeerCredentials`] value type.
//! - [`unlock_grants`]: the last yes of soos for each account, in memory (GitHub #921).
//!
//! No Tokio, no camera, no model, no store and no D-Bus: the crate depends on `soos-policy`,
//! `soos-protocol`, `libc`, `tracing` and `thiserror` only. `soos-daemon` re-exports every
//! module at its former path (`soos_daemon::limits`, …), so the daemon and its tests compile
//! unchanged. Configuration errors are [`AdmissionConfigError`], which the daemon maps to
//! `DaemonError::Config` with the same message.

#![forbid(unsafe_code)]

pub mod event_gate;
pub mod limits;
pub mod log_throttle;
pub mod peer_origin;
pub mod peercred;
pub mod preview_peer;
pub mod session;
pub mod session_policy;
pub mod subordinate_ids;
pub mod unlock_grants;

pub use peercred::PeerCredentials;

/// An admission setting rejected at start-up (for example by
/// [`limits::PeerLimitsConfig::validate`]).
///
/// `Display` is the message alone; `soos-daemon` maps it to `DaemonError::Config` carrying the
/// same message, so the daemon's configuration errors are byte-identical to what they were
/// before the move (GitHub #671).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct AdmissionConfigError(pub String);
