//! Privileged background daemon for soos local facial biometric PAM verification.

// The root daemon library holds no `unsafe` code except the documented `mod mlock` below
// (GitHub #647, invariant `daemon_unsafe_contract`). `deny`, not `forbid`, so that one module
// can opt in; `main.rs` keeps `forbid(unsafe_code)`.
#![deny(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

pub mod account_binding;
pub mod backoff_store;
pub mod camera_trust;
pub mod check_config;
pub mod config;
pub mod consensus;
pub mod dead_man;
pub mod dispatcher;
pub mod error;
pub mod event_gate;
pub mod health;
pub mod inference;
pub mod limits;
pub mod lock_state;
pub mod log_throttle;
pub mod logging;
pub mod lost_mode;
#[allow(
    unsafe_code,
    reason = "mlock/munlock of a caller's slice take raw pointers in libc and nix alike (GitHub #647)"
)]
pub mod mlock;
pub mod peer_origin;
pub mod peercred;
pub mod pipeline;
pub mod presence;
pub mod preview;
pub mod preview_image;
pub mod preview_peer;
pub mod proximity;
pub mod sd_notify;
pub mod session;
pub mod session_policy;
pub mod shutdown;
pub mod socket;
pub mod subordinate_ids;

pub use config::{DaemonConfig, DispatcherConfig, PipelineConfig, SocketConfig};
pub use error::DaemonError;
pub use health::{HealthState, HealthStatus};
pub use limits::{ConnectionRejection, PeerConnectionLimiter, PeerLimitsConfig};
pub use pipeline::{initialize_pipeline, PipelineComponents};
pub use preview::{authorize_preview, PreviewConfig, PreviewDenied};
pub use session::SessionValidator;
pub use session_policy::{LocalSessionPolicy, LogindSource, SessionDenial};
pub use socket::{bind_socket, validate_directory, SocketGuard};
