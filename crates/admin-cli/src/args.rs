//! Command-line argument structures for `soos-admin`.

use clap::parser::ValueSource;
use clap::{ArgMatches, Parser, Subcommand, ValueEnum};
use soos_camera_v4l::{parse_sensor_preference, SensorPreference};

use crate::daemon_config::DEFAULT_DAEMON_CONFIG_PATH;
use std::path::PathBuf;

pub const DEFAULT_SOCKET_PATH: &str = "/run/soos/daemon.sock";
pub const DEFAULT_SYSTEMD_UNIT: &str = "soos-daemon";
pub const DEFAULT_TIMEOUT_MS: u64 = 250;
/// Lower bound of `test-pam --timeout-ms`, equal to the PAM module `MIN_TIMEOUT_MS`
/// (`crates/pam/src/config.rs`), so the diagnostic applies the same clamp as `pam_soos.so`.
pub const MIN_TIMEOUT_MS: u64 = 10;
/// Upper bound of `test-pam --timeout-ms`, equal to the PAM module `MAX_TIMEOUT_MS`.
pub const MAX_TIMEOUT_MS: u64 = 5000;
pub const DEFAULT_SERVICE: &str = "soos-admin";

/// Output format for diagnostic summaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum OutputFormat {
    /// Human-readable aligned terminal table.
    #[default]
    Table,
    /// Machine-readable structured JSON.
    Json,
}

/// Top-level CLI configuration.
#[derive(Parser, Debug, Clone)]
#[command(
    name = "soos-admin",
    about = "Non-biometric diagnostic and administrative CLI for soos local biometric PAM",
    version
)]
pub struct Cli {
    /// Path to daemon Unix Domain Socket.
    #[arg(long, global = true)]
    pub socket_path: Option<PathBuf>,

    /// Output formatting mode.
    #[arg(long, global = true, value_enum, default_value_t = OutputFormat::Table)]
    pub format: OutputFormat,

    #[command(subcommand)]
    pub command: Commands,
}

/// Available administrative diagnostic subcommands.
#[derive(Subcommand, Debug, Clone)]
pub enum Commands {
    /// Query daemon health, process status, and systemd unit state.
    Status(StatusArgs),

    /// Run a real authentication attempt through the daemon and benchmark latency (it uses the
    /// camera and counts against the per-user rate limits; it is not a simulation).
    TestPam(TestPamArgs),

    /// Display and filter daemon journal logs with sensitive data redaction.
    Logs(LogsArgs),

    /// Add a user to the soos biometric authentication system group.
    AddUser(AddUserArgs),

    /// Manage GDM login PAM integration and disable flag.
    Gdm(GdmArgs),

    /// Inspect V4L2 camera nodes and the camera soos would select (metadata only, no frames).
    Camera(CameraArgs),

    /// Opt-in polkit Wi-Fi lock: status, install and uninstall (GitHub #365).
    NetworkLock(NetworkLockArgs),

    /// Read-only PAM stack checks (GitHub #574).
    Pam(PamArgs),

    /// Lost mode: stop face authentication and presence unlock until an administrator
    /// clears it (security review 2026-11-10, PPHY-02 / GitHub #570).
    LostMode(LostModeArgs),

    /// Turn face unlock (and presence, which needs it) on or off: removes or creates
    /// /etc/soos/disabled (root only; GitHub #758).
    Face(FeatureSwitchArgs),

    /// Turn presence auto-unlock on or off: removes or creates its flag in /etc/soos
    /// (root only; GitHub #758).
    Presence(FeatureSwitchArgs),

    /// BLE proximity token: pairing and gate status, pair and unpair the phone (GitHub #682,
    /// #683).
    Proximity(ProximityArgs),

    /// Remote companion checks (read-only; GitHub #586).
    Remote(RemoteArgs),

    /// Physical security keys: enrol, list, revoke and purge keys (root only; GitHub #817).
    Key(KeyArgs),

    /// Presence absence lock (maximum security mode): writes `[presence] absence_lock` in the
    /// managed block of daemon.toml; restart soos-daemon to apply (GitHub #811).
    AbsenceLock(AbsenceLockArgs),

    /// Experimental ultrasonic sonar of the absence lock: writes `[presence] sonar_enabled` in
    /// the managed block of daemon.toml (needs the absence lock on); restart soos-daemon to
    /// apply, then calibrate and start the user helper in the owner's session (GitHub #819).
    Sonar(SonarArgs),

    /// Physical security key unlock: writes `[hwkey] mode` and `plain_stick` in the managed
    /// block of daemon.toml; restart soos-daemon to apply (GitHub #817). Enrol the keys with
    /// `soos-admin key enroll` / `enroll-stick`.
    KeyUnlock(KeyUnlockArgs),

    /// The settings that the desktop app saves (GitHub #920.6).
    #[command(hide = true)]
    Settings(SettingsArgs),
}

/// Arguments of the `settings` command.
#[derive(Parser, Debug, Clone)]
pub struct SettingsArgs {
    /// Action to perform.
    #[command(subcommand)]
    pub action: SettingsAction,
}

/// `settings` actions.
#[derive(Subcommand, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    /// Applies the list of changes given on standard input, all of them or none, and restarts
    /// soos-daemon once. Used by the soos desktop app.
    Apply {
        /// The person knows that a change protects less. Without it such a list is refused.
        #[arg(long)]
        lower_protection: bool,
    },
}

/// Arguments for the `key-unlock` command (GitHub #817 PR 5).
#[derive(Parser, Debug, Clone)]
pub struct KeyUnlockArgs {
    /// `[hwkey] mode`: off, key_only, key_and_face or fallback (soos-daemon's own list).
    pub mode: String,

    /// `[hwkey] plain_stick`: a plain USB stick may stand for the key, together with the face
    /// only (`key_and_face`). A plain stick can be copied, and once plugged it needs no action,
    /// so against the owner's own processes it is no stronger than the face alone.
    /// Without it the current value is kept (and must suit the mode).
    #[arg(long = "plain-stick", value_enum)]
    pub plain_stick: Option<OnOff>,

    /// Daemon configuration file to edit.
    #[arg(long, default_value = crate::key_unlock_config::DEFAULT_DAEMON_CONFIG)]
    pub config: PathBuf,
}

/// `on` or `off`.
#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnOff {
    /// On.
    On,
    /// Off.
    Off,
}

/// Arguments for the `absence-lock` command (GitHub #811).
#[derive(Parser, Debug, Clone)]
pub struct AbsenceLockArgs {
    /// Mode to write.
    #[command(subcommand)]
    pub action: AbsenceLockAction,

    /// Daemon configuration file to edit.
    #[arg(long, global = true, default_value = crate::absence_lock_config::DEFAULT_DAEMON_CONFIG)]
    pub config: PathBuf,
}

/// `absence-lock` actions.
#[derive(Subcommand, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbsenceLockAction {
    /// Lock the session when the owner's face has been out of the camera frame for the delay
    /// (the camera and its LED stay on while the session is unlocked; false locks in poor light).
    On {
        /// Delay in seconds (soos-daemon's default when omitted; its range is checked).
        #[arg(long = "delay-s")]
        delay_s: Option<u64>,
    },
    /// Turn the mode off (removes the managed block).
    Off,
}

/// Arguments for the `sonar` command (GitHub #819 PR 4).
#[derive(Parser, Debug, Clone)]
pub struct SonarArgs {
    /// Mode to write.
    #[command(subcommand)]
    pub action: SonarAction,

    /// Daemon configuration file to edit.
    #[arg(long, global = true, default_value = crate::sonar_config::DEFAULT_DAEMON_CONFIG)]
    pub config: PathBuf,
}

/// `sonar` actions.
#[derive(Subcommand, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonarAction {
    /// Experimental: let the ultrasonic sonar of the soos-sonar-helper user unit keep the camera
    /// of the absence lock off while someone is sensed in front of the screen. It never
    /// unlocks or locks; the camera still confirms the owner at least every bound. Some young
    /// people and most pets can hear the 18-21 kHz tones.
    On {
        /// Longest time the camera may stay off, in seconds (soos-daemon's default when
        /// omitted; its range is checked).
        #[arg(long = "max-unconfirmed-s")]
        max_unconfirmed_s: Option<u64>,
    },
    /// Turn the sonar off (removes the managed block): the camera-only absence lock.
    Off,
}

/// Arguments for the `key` command (GitHub #817).
#[derive(Parser, Debug, Clone)]
pub struct KeyArgs {
    /// Action to perform.
    #[command(subcommand)]
    pub action: KeyAction,
}

/// `key` actions. Never prints a credential id, public key, PIN or signature.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    /// Enrol the plugged-in FIDO2 key for a user: asks for the key's PIN (no echo), then a
    /// touch. Needs a terminal; the key must have a PIN and support credProtect.
    Enroll {
        /// The account the key unlocks.
        #[arg(long)]
        user: String,
        /// A label for the key, unique per user (for example `yubikey` or `backup`).
        #[arg(long)]
        label: String,
        /// The key to use when several are plugged in (`hidrawN`).
        #[arg(long)]
        device: Option<String>,
        /// Key store directory (a tempdir in tests).
        #[arg(long, default_value = crate::hwkey::DEFAULT_HWKEY_DIR)]
        dir: PathBuf,
    },
    /// Enrol a plain USB stick for a user (convenience mode, GitHub #817 PR 4). A plain stick
    /// can always be copied (`dd`); a copy is detected only after the genuine stick was used
    /// again, so the stick is accepted only together with the face (`[hwkey] mode =
    /// "key_and_face"` and `plain_stick = true`), never alone. Needs the mounted stick and
    /// --accept-copy-risk.
    EnrollStick {
        /// The account the stick unlocks (with the face).
        #[arg(long)]
        user: String,
        /// A label for the stick, unique per user (for example `usb`).
        #[arg(long)]
        label: String,
        /// The filesystem UUID of the mounted stick (`lsblk -o NAME,UUID,MOUNTPOINT`).
        #[arg(long)]
        uuid: String,
        /// Acknowledge that a plain stick can be copied and only adds to the face.
        #[arg(long)]
        accept_copy_risk: bool,
        /// Key store directory (a tempdir in tests).
        #[arg(long, default_value = crate::hwkey::DEFAULT_HWKEY_DIR)]
        dir: PathBuf,
    },
    /// List the enrolled keys: key id, user, label, kind and status.
    List {
        /// Key store directory (a tempdir in tests).
        #[arg(long, default_value = crate::hwkey::DEFAULT_HWKEY_DIR)]
        dir: PathBuf,
    },
    /// Revoke a key for ever (a lost or stolen key); it stays listed as revoked.
    Revoke {
        /// The key id shown by `soos-admin key list`.
        key_id: String,
        /// Key store directory (a tempdir in tests).
        #[arg(long, default_value = crate::hwkey::DEFAULT_HWKEY_DIR)]
        dir: PathBuf,
    },
    /// Remove every revoked key from the store (they no longer count towards its limit).
    Purge {
        /// Key store directory (a tempdir in tests).
        #[arg(long, default_value = crate::hwkey::DEFAULT_HWKEY_DIR)]
        dir: PathBuf,
    },
}

/// Arguments for the `remote` command (GitHub #586).
#[derive(Parser, Debug, Clone)]
pub struct RemoteArgs {
    /// Check to run.
    #[command(subcommand)]
    pub action: RemoteAction,
}

/// `remote` checks.
#[derive(Subcommand, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteAction {
    /// Read `tailscale serve status --json` and warn when the node name serves anything besides
    /// the companion (another path of port 443 or another port); exit 0 dedicated or nothing
    /// published, 1 shared, 2 unknown. Never changes the Serve configuration.
    ServeCheck,
}

/// Arguments for the `face` and `presence` commands (GitHub #758). There is deliberately no
/// path option: the flags are the fixed files of `/etc/soos`.
#[derive(Parser, Debug, Clone)]
pub struct FeatureSwitchArgs {
    /// Action to perform.
    #[command(subcommand)]
    pub action: SwitchAction,
}

/// `face` / `presence` actions.
#[derive(Subcommand, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchAction {
    /// Turn the feature on (removes its flag file).
    Enable,
    /// Turn the feature off (creates its flag file).
    Disable,
}

/// Arguments for the `lost-mode` command (security review 2026-11-10, PPHY-02 / GitHub #570).
#[derive(Parser, Debug, Clone)]
pub struct LostModeArgs {
    /// Action to perform.
    #[command(subcommand)]
    pub action: LostModeAction,
}

/// `lost-mode` actions.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum LostModeAction {
    /// Report whether the latch is armed (read-only; any user in group `soos`).
    Status {
        /// Daemon runtime directory holding the latch (a tempdir in tests).
        #[arg(long, default_value = crate::lost_mode::DEFAULT_RUNTIME_FLAG_DIR)]
        runtime_dir: PathBuf,
        /// Persistent directory of the latch (GitHub #908; a tempdir in tests).
        #[arg(long, default_value = crate::lost_mode::DEFAULT_STATE_FLAG_DIR)]
        state_dir: PathBuf,
    },
    /// Arm the latch: stops face authentication, presence, tap, security key and remote
    /// unlock until root clears it, across reboots (needs root — the state directory is `0750
    /// root:soos`).
    Arm {
        /// Daemon runtime directory holding the latch (a tempdir in tests).
        #[arg(long, default_value = crate::lost_mode::DEFAULT_RUNTIME_FLAG_DIR)]
        runtime_dir: PathBuf,
        /// Persistent directory of the latch (GitHub #908; a tempdir in tests).
        #[arg(long, default_value = crate::lost_mode::DEFAULT_STATE_FLAG_DIR)]
        state_dir: PathBuf,
    },
    /// Clear the latch, restoring face authentication and presence unlock (needs root).
    Clear {
        /// Daemon runtime directory holding the latch (a tempdir in tests).
        #[arg(long, default_value = crate::lost_mode::DEFAULT_RUNTIME_FLAG_DIR)]
        runtime_dir: PathBuf,
        /// Persistent directory of the latch (GitHub #908; a tempdir in tests).
        #[arg(long, default_value = crate::lost_mode::DEFAULT_STATE_FLAG_DIR)]
        state_dir: PathBuf,
    },
}

/// Arguments for the `proximity` command (GitHub #682).
#[derive(Parser, Debug, Clone)]
pub struct ProximityArgs {
    /// Action to perform.
    #[command(subcommand)]
    pub action: ProximityAction,
}

/// `proximity` actions.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum ProximityAction {
    /// Report the pairing of the BLE proximity token (read-only; the root-owned store needs
    /// root to be read). Never prints the Bluetooth address or the public key.
    Status {
        /// Pairing store directory (a tempdir in tests).
        #[arg(long, default_value = crate::proximity::DEFAULT_PROXIMITY_DIR)]
        dir: PathBuf,
        /// Daemon runtime directory holding `proximity-status` (GitHub #683).
        #[arg(long, default_value = crate::proximity::DEFAULT_RUNTIME_DIR)]
        runtime_dir: PathBuf,
    },
    /// Pair the owner's phone (root only): BlueZ bond with a confirmation code shown on both
    /// screens, check of the soos proximity service, public-key read and threshold calibration
    /// at the desk. Stores nothing on any failure. Restart soos-daemon afterwards.
    Pair {
        /// Pairing store directory (a tempdir in tests).
        #[arg(long, default_value = crate::proximity::DEFAULT_PROXIMITY_DIR)]
        dir: PathBuf,
    },
    /// Remove the pairing and the phone's Bluetooth bond (root only; idempotent). Restart
    /// soos-daemon afterwards.
    Unpair {
        /// Pairing store directory (a tempdir in tests).
        #[arg(long, default_value = crate::proximity::DEFAULT_PROXIMITY_DIR)]
        dir: PathBuf,
    },
}

/// Arguments for the `pam` command (GitHub #574).
#[derive(Parser, Debug, Clone)]
pub struct PamArgs {
    /// Action to perform.
    #[command(subcommand)]
    pub action: PamAction,
}

/// `pam` actions.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum PamAction {
    /// Report every service whose `success=done` (or `sufficient`) soos rule ends the auth
    /// stack before an enforcing rule that the password path still runs (read-only).
    Check {
        /// PAM service directory to inspect.
        #[arg(long, default_value = "/etc/pam.d")]
        pam_dir: PathBuf,
        /// Service files to check (default: every service file of the directory).
        services: Vec<String>,
    },
}

/// Arguments for the `network-lock` command (GitHub #365).
#[derive(Parser, Debug, Clone)]
pub struct NetworkLockArgs {
    /// Action to perform.
    #[command(subcommand)]
    pub action: NetworkLockAction,
}

/// `network-lock` actions.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum NetworkLockAction {
    /// Read-only diagnostic: backend, rule files, rfkill access (never prints a network name).
    Status {
        /// Root directory to inspect (a staging copy in tests; default `/`).
        #[arg(long, default_value = "/")]
        root: PathBuf,
    },
    /// Write the polkit rule as root:root 0644; with `--rfkill` also the udev rule that
    /// removes seat-user access to /dev/rfkill (without it, an installed soos rfkill rule is
    /// removed). Requires root unless `--root` names a staging directory.
    Install {
        /// Also install the rfkill udev rule (off by default; disables the airplane-mode toggle).
        #[arg(long)]
        rfkill: bool,
        /// Root directory to write below (a staging directory in tests; default `/`).
        #[arg(long, default_value = "/")]
        root: PathBuf,
    },
    /// Remove the polkit rule and the rfkill udev rule.
    Uninstall {
        /// Root directory to remove from (a staging directory in tests; default `/`).
        #[arg(long, default_value = "/")]
        root: PathBuf,
    },
}

/// Arguments for the `camera` diagnostics command (GitHub #256).
#[derive(Parser, Debug, Clone)]
pub struct CameraArgs {
    /// Diagnostic to run.
    #[command(subcommand)]
    pub action: CameraAction,
}

/// `camera` diagnostics.
#[derive(Subcommand, Debug, Clone)]
pub enum CameraAction {
    /// List every V4L2 node with its capabilities, formats, frame sizes and classification,
    /// then the device the shared resolver selects and why.
    List(CameraListArgs),
    /// Show the capabilities, formats, frame sizes and classification of one device.
    Probe(CameraProbeArgs),
    /// UVC extension-unit IR emitter control: read-only probe, or write `[camera.ir_emitter]`
    /// (GitHub #378). Root only; touches Infrared uvcvideo nodes only.
    IrEmitter(IrEmitterArgs),
}

/// Arguments for `camera ir-emitter` (GitHub #378).
#[derive(Parser, Debug, Clone)]
pub struct IrEmitterArgs {
    /// Action to perform.
    #[command(subcommand)]
    pub action: IrEmitterAction,
}

/// `camera ir-emitter` actions.
#[derive(Subcommand, Debug, Clone)]
pub enum IrEmitterAction {
    /// Read-only scan of the extension-unit controls of an IR node (GET requests only).
    Probe(IrEmitterProbeArgs),
    /// Write `[camera.ir_emitter]` to the daemon configuration; the device is written only
    /// with `--test-on-device`.
    Configure(IrEmitterConfigureArgs),
}

/// `[camera.ir_emitter] mode` on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum IrEmitterModeArg {
    /// soos never touches the emitter (default).
    #[default]
    Off,
    /// soos may drive the emitter (requires a successful `--test-on-device`).
    Auto,
}

/// A control payload given as hexadecimal (`0x` prefix optional), 1 to 64 bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HexPayload(pub Vec<u8>);

/// Parses `--on` / `--off`.
fn parse_hex_payload(value: &str) -> Result<HexPayload, String> {
    let digits = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    let max_digits = soos_camera_v4l::uvc_xu::XU_MAX_PAYLOAD_BYTES.saturating_mul(2);
    if digits.is_empty()
        || !digits.len().is_multiple_of(2)
        || digits.len() > max_digits
        || !digits.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(format!(
            "expected an even number of hexadecimal digits (2 to {max_digits})"
        ));
    }
    digits
        .as_bytes()
        .chunks(2)
        .map(|pair| {
            std::str::from_utf8(pair)
                .ok()
                .and_then(|p| u8::from_str_radix(p, 16).ok())
                .ok_or_else(|| "invalid hexadecimal digit".to_string())
        })
        .collect::<Result<Vec<u8>, String>>()
        .map(HexPayload)
}

/// Arguments for `camera ir-emitter probe`.
#[derive(Parser, Debug, Clone)]
pub struct IrEmitterProbeArgs {
    /// IR device (`/dev/videoN` or a `/dev/v4l/by-id/` link).
    #[arg(value_name = "DEVICE")]
    pub device: PathBuf,

    /// Scan this extension unit only (default: units 1 to 32).
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=255))]
    pub unit: Option<u8>,

    /// Daemon configuration whose `[camera.ir_emitter]` is compared with this node.
    #[arg(long, value_name = "PATH", default_value = DEFAULT_DAEMON_CONFIG_PATH)]
    pub config: PathBuf,

    /// Print machine-readable JSON (same as the global `--format json`).
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `camera ir-emitter configure`.
#[derive(Parser, Debug, Clone)]
pub struct IrEmitterConfigureArgs {
    /// IR device (`/dev/videoN` or a `/dev/v4l/by-id/` link).
    #[arg(value_name = "DEVICE")]
    pub device: PathBuf,

    /// Extension unit id.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=255))]
    pub unit: u8,

    /// Control selector.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=255))]
    pub selector: u8,

    /// Payload that lights the emitter (hexadecimal, 1 to 64 bytes).
    #[arg(long, value_parser = parse_hex_payload)]
    pub on: HexPayload,

    /// Payload that switches the emitter off (hexadecimal, same length as `--on`).
    #[arg(long, value_parser = parse_hex_payload)]
    pub off: HexPayload,

    /// `mode` written to the section (`auto` requires `--test-on-device`).
    #[arg(long, value_enum, default_value_t = IrEmitterModeArg::Off)]
    pub mode: IrEmitterModeArg,

    /// Daemon configuration to update.
    #[arg(long, value_name = "PATH", default_value = DEFAULT_DAEMON_CONFIG_PATH)]
    pub config: PathBuf,

    /// Print the section without writing anything.
    #[arg(long)]
    pub dry_run: bool,

    /// Write the on and off payloads to the device, read them back and restore the original
    /// value (the only device write of this command).
    #[arg(long)]
    pub test_on_device: bool,
}

/// Parses the `daemon.toml` `sensor_preference` vocabulary for `--sensor-preference`.
fn parse_sensor_preference_arg(value: &str) -> Result<SensorPreference, String> {
    parse_sensor_preference(value)
        .ok_or_else(|| format!("'{value}' is not one of prefer_ir, ir, prefer_rgb, rgb, any"))
}

/// Arguments for `camera list`.
#[derive(Parser, Debug, Clone)]
pub struct CameraListArgs {
    /// Print machine-readable JSON (same as the global `--format json`).
    #[arg(long)]
    pub json: bool,

    /// Sensor preference (`sensor_preference` of `/etc/soos/daemon.toml`). soos uses colour
    /// cameras only: this is ignored unless a developer build allows infrared.
    #[arg(long, value_parser = parse_sensor_preference_arg, default_value = "prefer_ir",
          hide_default_value = true)]
    pub sensor_preference: SensorPreference,

    /// Explicit device (`camera_device` of `/etc/soos/daemon.toml`); overrides auto-detection.
    #[arg(long)]
    pub device: Option<PathBuf>,

    /// Daemon configuration whose `[pipeline] camera_device` and `sensor_preference` are used
    /// when `--device` / `--sensor-preference` are not given.
    #[arg(long, value_name = "PATH", default_value = DEFAULT_DAEMON_CONFIG_PATH)]
    pub config: PathBuf,
}

/// Whether `camera list --sensor-preference` was given on the command line (the clap default
/// `prefer_ir` must not override `sensor_preference` of the daemon configuration).
#[must_use]
pub fn camera_list_sensor_preference_given(matches: &ArgMatches) -> bool {
    matches
        .subcommand_matches("camera")
        .and_then(|camera| camera.subcommand_matches("list"))
        .and_then(|list| list.value_source("sensor_preference"))
        == Some(ValueSource::CommandLine)
}

/// Arguments for `camera probe`.
#[derive(Parser, Debug, Clone)]
pub struct CameraProbeArgs {
    /// Device to probe (`/dev/videoN` or a `/dev/v4l/by-id/` link).
    #[arg(value_name = "DEVICE")]
    pub device: PathBuf,

    /// Print machine-readable JSON (same as the global `--format json`).
    #[arg(long)]
    pub json: bool,
}

/// Action to perform for GDM integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GdmAction {
    /// Check current status of GDM integration and disable flag.
    Status,
    /// Enable GDM facial authentication.
    Enable,
    /// Disable facial authentication for the service of `--pam-file` (creates
    /// /etc/soos/gdm.disable for a gdm* service, /etc/soos/<service>.disable otherwise).
    Disable,
    /// Restore the pristine PAM file from its `.soos-backup` copy and remove the backup.
    Restore,
}

/// Arguments for `gdm` management command.
#[derive(Parser, Debug, Clone)]
pub struct GdmArgs {
    /// Action to perform.
    #[arg(value_enum)]
    pub action: GdmAction,

    /// Path to PAM service file (defaults to /etc/pam.d/gdm-password).
    #[arg(long, default_value = "/etc/pam.d/gdm-password")]
    pub pam_file: PathBuf,

    /// Disable flag file (default: the flag `pam_soos.so` reads for the service of
    /// `--pam-file`: /etc/soos/gdm.disable for a gdm* service, /etc/soos/<service>.disable
    /// otherwise). `disable` refuses any other file (GitHub #581).
    #[arg(long)]
    pub disable_file: Option<PathBuf>,

    /// PAM module directory that must contain `pam_soos.so` before `enable` edits the
    /// PAM file (defaults to probing the distribution security directories).
    #[arg(long)]
    pub pam_module_dir: Option<PathBuf>,

    /// `restore` only: restore the backup even when the PAM file was changed after
    /// `gdm enable` (the changes are lost). Without it a stale backup is refused.
    #[arg(long)]
    pub force: bool,
}

/// Arguments for `add-user` subcommand.
#[derive(Parser, Debug, Clone)]
pub struct AddUserArgs {
    /// Target username to add to the `soos` group.
    #[arg(value_name = "USERNAME")]
    pub username: String,
}

/// Arguments for `status` subcommand.
#[derive(Parser, Debug, Clone, Default)]
pub struct StatusArgs {
    /// Systemd unit name to query.
    #[arg(long, default_value = DEFAULT_SYSTEMD_UNIT)]
    pub unit: String,
}

/// Arguments for `test-pam` subcommand.
#[derive(Parser, Debug, Clone, Default)]
pub struct TestPamArgs {
    /// Target UID to simulate authentication for (defaults to current process UID).
    #[arg(long)]
    pub uid: Option<u32>,

    /// Declared PAM service name.
    #[arg(long, default_value = DEFAULT_SERVICE)]
    pub service: String,

    /// Maximum timeout in milliseconds before failing closed, clamped to the PAM module
    /// range (10 to 5000 ms) exactly like the `timeout_ms=` argument of `pam_soos.so`.
    #[arg(long, default_value_t = DEFAULT_TIMEOUT_MS)]
    pub timeout_ms: u64,
}

/// Arguments for `logs` subcommand.
#[derive(Parser, Debug, Clone, Default)]
pub struct LogsArgs {
    /// Number of journal lines to display.
    #[arg(short = 'n', long, default_value_t = 50)]
    pub lines: usize,

    /// Follow log output dynamically.
    #[arg(short = 'f', long)]
    pub follow: bool,

    /// Filter by minimum priority level (e.g. emerg, alert, crit, err, warning, notice, info, debug).
    #[arg(short = 'p', long)]
    pub priority: Option<String>,

    /// Show entries not older than the specified time (e.g. "1 hour ago", "today").
    #[arg(long)]
    pub since: Option<String>,

    /// Target systemd unit name.
    #[arg(short = 'u', long, default_value = DEFAULT_SYSTEMD_UNIT)]
    pub unit: String,

    /// Optional direct log file path (for testing or non-systemd journal environments).
    #[arg(long)]
    pub file: Option<PathBuf>,
}
