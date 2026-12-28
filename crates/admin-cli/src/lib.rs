//! `soos-admin-cli` — Non-biometric diagnostic and administrative CLI tool for Linux Biometric PAM.
//!
//! Provides administrative diagnostic commands:
//! - `status`: Query daemon readiness (socket, camera, models), PID, uptime, systemd unit status
//! - `test-pam`: Simulate PAM authentication cycle with latency breakdown and verdict reporting
//! - `logs`: Filtered view of daemon journal logs with automatic redaction of sensitive data
//! - `camera list|probe`: V4L2 node metadata, classification and the shared resolver's
//!   decision (metadata ioctls only, never frames); `camera list` resolves with the
//!   `camera_device` / `sensor_preference` of `/etc/soos/daemon.toml`
//! - `camera ir-emitter probe|configure`: read-only UVC extension-unit scan of an IR node, and
//!   the `[camera.ir_emitter]` writer (device written only with `--test-on-device`; GitHub #378)
//! - `network-lock status|install|uninstall`: opt-in polkit Wi-Fi lock (GitHub #365); the
//!   status is read-only and never prints a network name
//! - `pam check`: read-only report of the services whose soos rule ends the auth stack before
//!   an enforcing rule the password path still runs (GitHub #574)
//! - `lost-mode status|arm|clear`: the daemon's lost-mode latch (security review 2026-11-10,
//!   PPHY-02 / GitHub #570); `status` is read-only for any user in group `soos`, `arm` and
//!   `clear` need root
//! - `face|presence enable|disable`: the two kill-switch flags of `/etc/soos` (see
//!   [`feature_switch`]; GitHub #758); root only, run by `soos-gui` through `pkexec`
//!   under the dedicated `org.soos.admin` polkit action
//! - `proximity status`: read-only pairing report of the BLE proximity token (GitHub #682); never
//!   prints the Bluetooth address or the public key
//! - `proximity pair | unpair`: root-only pairing of the owner's phone through BlueZ (numeric
//!   comparison, soos GATT service check, calibration; nothing stored on failure; see
//!   [`proximity_pair`])
//! - `remote serve-check`: read-only check that the Tailscale node name serves only the remote
//!   companion (security review 2026-11-10, PWEB-01, GitHub #586; see [`serve_check`])

#![forbid(unsafe_code)]

pub mod absence_lock_config;
pub mod args;
pub mod camera;
mod config_write;
pub mod daemon_config;
pub mod error;
pub mod feature_switch;
pub mod gdm;
pub mod hwkey;
pub mod ir_emitter;
pub mod key_unlock_config;
pub mod logs;
pub mod lost_mode;
pub mod network_lock;
pub mod pam_check;
mod pam_stack;
pub mod presence_intent;
pub mod presence_mode;
pub mod programs;
pub mod proximity;
pub mod proximity_pair;
pub mod redact;
pub mod serve_check;
pub mod settings_apply;
pub mod settings_text;
pub mod sonar_config;
pub mod status;
pub mod test_pam;
pub mod user;

pub use args::{
    AddUserArgs, CameraAction, CameraArgs, CameraListArgs, CameraProbeArgs, Cli, Commands,
    FeatureSwitchArgs, GdmAction, GdmArgs, KeyAction, KeyArgs, LogsArgs, LostModeAction,
    LostModeArgs, NetworkLockAction, NetworkLockArgs, OutputFormat, PamAction, PamArgs,
    ProximityAction, ProximityArgs, StatusArgs, SwitchAction, TestPamArgs,
};
pub use camera::{CameraEnvironment, CameraListReport, CameraProbeReport};
pub use error::AdminCliError;
pub use gdm::{configure_gdm, get_gdm_status, GdmStatus};
pub use logs::fetch_and_filter_logs;
pub use lost_mode::{arm as arm_lost_mode, clear as clear_lost_mode, is_armed, LostModeReport};
pub use redact::{default_redact, RedactionFilter};
pub use status::{query_status, DaemonStatusReport};
pub use test_pam::{simulate_pam_auth, PamTestReport};
pub use user::{
    add_user_to_group, add_user_to_group_with_runner, add_user_to_soos_group, validate_username,
    DEFAULT_SOOS_GROUP,
};
