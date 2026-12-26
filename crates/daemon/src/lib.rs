//! Privileged background daemon for soos local facial biometric PAM verification.

// The root daemon library holds no `unsafe` code except the documented `mod mlock` below
// (GitHub #647, invariant `daemon_unsafe_contract`). `deny`, not `forbid`, so that one module
// can opt in; `main.rs` keeps `forbid(unsafe_code)`.
#![deny(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

// The admission modules (`event_gate`, `limits`, `log_throttle`, `peer_origin`, `preview_peer`,
// `session`, `session_policy`, `subordinate_ids`) live in the Tokio-free crate `soos-admission`
// (GitHub #671, PR 5 of the split); they are re-exported below at their former paths. The pure
// presence state lives in the Tokio-free crate `soos-presence-core` (PR 10) and is re-exported
// by `presence` the same way.

pub mod account_binding;
pub mod backoff_store;
pub mod camera_trust;
pub mod check_config;
pub mod config;
pub mod consensus;
pub mod dead_man;
pub mod dispatcher;
pub mod error;
pub mod eye_state_backend;
pub use soos_admission::event_gate;
pub mod health;
pub mod inference;
pub mod intent_burst;
pub use soos_admission::limits;
pub mod lock_state;
pub use soos_admission::log_throttle;
pub mod logging;
pub use soos_presence_core::lost_mode;
pub mod lost_mode_guard;
#[allow(
    unsafe_code,
    reason = "mlock/munlock of a caller's slice take raw pointers in libc and nix alike (GitHub #647)"
)]
pub mod mlock;
pub use soos_admission::peer_origin;
pub mod hwkey;
pub mod hwkey_unlock;
pub mod peercred;
pub mod pipeline;
pub mod presence;
pub mod preview;
pub use soos_admission::preview_peer;
pub use soos_vision::preview_image;
pub mod proximity;
pub mod sd_notify;
pub use soos_admission::session;
pub use soos_admission::session_policy;
pub mod shutdown;
pub mod socket;
pub mod sonar_report;
pub use soos_admission::subordinate_ids;
pub use soos_admission::unlock_grants;

pub use config::{DaemonConfig, DispatcherConfig, PipelineConfig, SocketConfig};
pub use error::DaemonError;
pub use health::{HealthState, HealthStatus};
pub use limits::{ConnectionRejection, PeerConnectionLimiter, PeerLimitsConfig};
pub use pipeline::{initialize_pipeline, PipelineComponents};
pub use preview::{authorize_preview, PreviewConfig, PreviewDenied};
/// The dedicated lock action shared by the walk-away lock and the security key lock on removal
/// (GitHub #683, #817).
pub use proximity::{LockFailure, SessionLocker};
pub use session::SessionValidator;
pub use session_policy::{LocalSessionPolicy, LogindSource, SessionDenial};
pub use socket::{bind_socket, validate_directory, SocketGuard};
