//! Configuration structures for the soos daemon.

use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::error::DaemonError;
use crate::limits::PeerLimitsConfig;
use crate::presence::config::{
    parse_attention_mode, PresenceAttentionConfig, PresenceConfig, PresenceFaceDistanceConfig,
};
use crate::presence::PRESENCE_RESERVED_ATTEMPTS;
use crate::preview::PreviewConfig;

/// The only socket permission modes accepted from configuration (GitHub #199, DMN-08).
///
/// Neither grants any bit to "other", and neither carries setuid/setgid/sticky bits.
pub const ALLOWED_SOCKET_MODES: [u32; 2] = [0o660, 0o600];

/// Lower bound of `[dispatcher] connection_timeout_ms` (a zero or near-zero timeout makes
/// every request time out and leaves the camera wake budget at zero).
pub const MIN_CONNECTION_TIMEOUT_MS: u64 = 100;

/// Upper bound of `[dispatcher] connection_timeout_ms` (a connection permit must never be
/// held for an unbounded time).
pub const MAX_CONNECTION_TIMEOUT_MS: u64 = 10_000;

/// Default `[dispatcher] connection_timeout_ms` (user decision 2026-09-30).
///
/// The daemon's request budget is min(client deadline, request start + this timeout) minus
/// `RESPONSE_WRITE_MARGIN_MS`. 2500 ms matches the GDM line `timeout_ms=2500`, so the greeter
/// really gets that daemon time; console/sudo stacks stay capped by the 1000 ms PAM module
/// default (`crates/pam/src/config.rs` `DEFAULT_TIMEOUT_MS`) through their client deadline.
pub const DEFAULT_CONNECTION_TIMEOUT_MS: u64 = 2500;

/// Maximum length in bytes of the `log_level` filter directive.
pub const MAX_LOG_LEVEL_LEN: usize = 256;

/// Number of warm-up frames `soos-daemon` discards after a camera (re)start, whatever the
/// configuration source (GitHub #205, review finding DMN-16).
///
/// Applied by [`DaemonConfig::from_toml_str`] (with or without a `[pipeline]` table) and by
/// [`DaemonConfig::runtime_default`] (no `/etc/soos/daemon.toml`). `0` keeps the documented
/// instant-wake contract; operators opt into discarding frames with `[pipeline] warmup_frames`.
/// The camera crate default (`soos_camera_v4l::CameraConfig::default()`, 20) is a library
/// default and is not what the daemon runs with.
pub const DAEMON_DEFAULT_WARMUP_FRAMES: usize = 0;

/// System configuration file read by `soos-daemon` when `--config` is not given.
pub const DEFAULT_CONFIG_PATH: &str = "/etc/soos/daemon.toml";

/// Configuration for the Unix domain socket listener.
#[derive(Debug, Clone)]
pub struct SocketConfig {
    /// Full path to the Unix domain socket.
    pub socket_path: PathBuf,
    /// Parent runtime directory (e.g. `/run/soos`).
    pub socket_dir: PathBuf,
    /// File permission mode for the socket (typically `0660`).
    pub socket_mode: u32,
    /// Whether to enforce that the parent directory is owned by root (`uid == 0`).
    pub enforce_root_owner: bool,
    /// Target system group for socket ownership (defaults to `"soos"`).
    pub socket_group: Option<String>,
}

impl SocketConfig {
    /// Validates the socket settings fail-closed.
    ///
    /// # Errors
    ///
    /// Returns [`DaemonError::Config`] when `socket_mode` is not one of
    /// [`ALLOWED_SOCKET_MODES`], or when `socket_path` is not a file name directly inside
    /// `socket_dir` (GitHub #315).
    pub fn validate(&self) -> Result<(), DaemonError> {
        if !ALLOWED_SOCKET_MODES.contains(&self.socket_mode) {
            return Err(DaemonError::Config(format!(
                "[socket] socket_mode {:o} is not allowed (accepted: 660, 600; the socket must \
                 never be accessible to other users)",
                self.socket_mode
            )));
        }
        // GitHub #315: the stale-node checks and the bind resolve the node name relative to
        // the validated `socket_dir`, so the socket must be a direct child of that directory.
        let direct_child = matches!(
            self.socket_path.components().next_back(),
            Some(std::path::Component::Normal(_))
        ) && self.socket_path.parent() == Some(self.socket_dir.as_path());
        if !direct_child {
            return Err(DaemonError::Config(format!(
                "[socket] socket_path '{}' must be a file directly inside socket_dir '{}'",
                self.socket_path.display(),
                self.socket_dir.display()
            )));
        }
        Ok(())
    }
}

impl Default for SocketConfig {
    fn default() -> Self {
        Self {
            socket_path: PathBuf::from("/run/soos/daemon.sock"),
            socket_dir: PathBuf::from("/run/soos"),
            socket_mode: 0o660,
            enforce_root_owner: true,
            socket_group: Some("soos".to_string()),
        }
    }
}

/// Configuration for connection dispatching and bounded concurrency.
#[derive(Debug, Clone)]
pub struct DispatcherConfig {
    /// Maximum concurrent client connections accepted simultaneously.
    pub max_concurrent_connections: usize,
    /// Per-connection execution timeout deadline.
    pub connection_timeout: Duration,
    /// Whether to enforce that the target UID owns an active logind session.
    pub enforce_active_session: bool,
    /// Directory containing systemd logind runtime session state files.
    pub logind_sessions_dir: PathBuf,
}

impl DispatcherConfig {
    /// Validates the dispatcher settings fail-closed.
    ///
    /// # Errors
    ///
    /// Returns [`DaemonError::Config`] when `max_concurrent_connections` is zero or
    /// `connection_timeout` lies outside
    /// [`MIN_CONNECTION_TIMEOUT_MS`]..=[`MAX_CONNECTION_TIMEOUT_MS`].
    pub fn validate(&self) -> Result<(), DaemonError> {
        if self.max_concurrent_connections == 0 {
            return Err(DaemonError::Config(
                "[dispatcher] max_concurrent_connections must be at least 1".into(),
            ));
        }
        let timeout_ms = self.connection_timeout.as_millis();
        if timeout_ms < u128::from(MIN_CONNECTION_TIMEOUT_MS)
            || timeout_ms > u128::from(MAX_CONNECTION_TIMEOUT_MS)
        {
            return Err(DaemonError::Config(format!(
                "[dispatcher] connection_timeout_ms {timeout_ms} is outside \
                 {MIN_CONNECTION_TIMEOUT_MS}..={MAX_CONNECTION_TIMEOUT_MS}"
            )));
        }
        Ok(())
    }
}

impl Default for DispatcherConfig {
    fn default() -> Self {
        Self {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_millis(DEFAULT_CONNECTION_TIMEOUT_MS),
            enforce_active_session: true,
            logind_sessions_dir: PathBuf::from(crate::session::DEFAULT_LOGIND_SESSIONS_DIR),
        }
    }
}

/// Configuration for the full facial verification and storage pipeline.
#[derive(Debug, Clone)]
pub struct PipelineConfig {
    /// Camera configuration parameters.
    pub camera: soos_camera_v4l::CameraConfig,
    /// Vision pipeline parameters.
    pub vision: soos_vision::VisionPipelineConfig,
    /// Storage directory containing verified machine learning models and manifest.
    pub models_dir: PathBuf,
    /// Storage directory for biometric templates.
    pub biometrics_dir: PathBuf,
    /// Master encryption key path for biometric templates.
    pub master_key_path: PathBuf,
    /// Evidence capture and retention configuration.
    pub evidence: soos_evidence_store::EvidenceConfig,
    /// Global daily evidence snapshot cap across all UIDs
    /// (`[pipeline.evidence] daily_cap_total`, GitHub #276).
    pub evidence_daily_cap_total: u32,
    /// Threshold configuration for authorization decisions.
    pub thresholds: soos_policy::ThresholdConfig,
    /// Rate limit configuration per UID.
    pub rate_limit: soos_policy::RateLimitConfig,
    /// Whether to force mock camera simulation rather than hardware device.
    pub use_mock_camera: bool,
    /// ONNX Runtime intra-op threads per model session (`[pipeline] inference_intra_threads`,
    /// GitHub #252). Defaults to `min(4, available_parallelism)`; validated to
    /// `1..=soos_inference_ort::MAX_INTRA_THREADS` at load.
    pub inference_intra_threads: usize,
    /// `[camera.ir_emitter]` (GitHub #378, PR 1 of #353): validated fail-closed at load, `off`
    /// by default. Not driven by this version of `soos-daemon` (split item 4 of #353).
    pub ir_emitter: soos_camera_v4l::IrEmitterSettings,
    /// Escalating per-UID face back-off tuning (`[pipeline.face_backoff]`, GitHub #507).
    pub face_backoff: soos_policy::FaceBackoffConfig,
    /// Charged spoof vetoes after which face is refused until a password success
    /// (`[pipeline.face_backoff] password_required_vetoes`, GitHub #507, owner ruling of
    /// 2026-12-03). At least 1: `0` is refused at load, never a silent "off".
    pub face_backoff_password_required_vetoes: u32,
}

impl PipelineConfig {
    /// Validates the pipeline settings that can silently disable a security control or
    /// reject every request.
    ///
    /// # Errors
    ///
    /// Returns [`DaemonError::Config`] when the thresholds fail the policy security floor,
    /// the vision thresholds differ from the policy thresholds, a rate-limit bound is zero
    /// (window shorter than one second) or `retention_days` is zero.
    pub fn validate(&self) -> Result<(), DaemonError> {
        let match_thresh = self.thresholds.match_threshold();
        let pad_thresh = self.thresholds.pad_threshold();
        soos_policy::ThresholdConfig::builder()
            .match_threshold(match_thresh)
            .pad_threshold(pad_thresh)
            .build_with_security_floor()
            .map_err(|e| DaemonError::Config(format!("Invalid [pipeline.thresholds]: {e}")))?;
        // Bitwise comparison: NaN never equals itself, and the mirror must be an exact copy.
        if self.vision.match_threshold.to_bits() != match_thresh.to_bits() {
            return Err(DaemonError::Config(
                "[pipeline.thresholds] match_threshold differs between the policy and the \
                 vision pipeline"
                    .into(),
            ));
        }
        if self.vision.pad_threshold.to_bits() != pad_thresh.to_bits() {
            return Err(DaemonError::Config(
                "[pipeline.thresholds] pad_threshold differs between the policy and the \
                 vision pipeline"
                    .into(),
            ));
        }

        let rl = &self.rate_limit;
        if rl.max_attempts == 0 {
            return Err(DaemonError::Config(
                "[pipeline.rate_limit] max_attempts must be at least 1".into(),
            ));
        }
        if rl.window_duration_ns < 1_000_000_000 {
            return Err(DaemonError::Config(
                "[pipeline.rate_limit] window_duration_secs must be at least 1".into(),
            ));
        }
        if rl.max_tracked_uids == 0 {
            return Err(DaemonError::Config(
                "[pipeline.rate_limit] max_tracked_uids must be at least 1".into(),
            ));
        }

        if self.evidence.retention_days == 0 {
            return Err(DaemonError::Config(
                "[pipeline.evidence] retention_days must be at least 1".into(),
            ));
        }

        // [pipeline.face_backoff] (GitHub #507): a silently disabled security control is
        // the failure mode this validation exists for. The back-off can still be turned
        // off, but only by writing a value the operator can see (base_cooldown_secs = 0
        // is refused here, not silently accepted as "disabled").
        let fb = &self.face_backoff;
        if fb.base_cooldown_ns == 0 {
            return Err(DaemonError::Config(
                "[pipeline.face_backoff] base_cooldown_secs must be at least 1".into(),
            ));
        }
        if fb.decay_ns == 0 {
            return Err(DaemonError::Config(
                "[pipeline.face_backoff] decay_secs must be at least 1".into(),
            ));
        }
        if fb.max_tracked_uids == 0 {
            return Err(DaemonError::Config(
                "[pipeline.face_backoff] max_tracked_uids must be at least 1".into(),
            ));
        }
        if self.face_backoff_password_required_vetoes == 0 {
            return Err(DaemonError::Config(
                "[pipeline.face_backoff] password_required_vetoes must be at least 1".into(),
            ));
        }
        if fb.max_cooldown_ns < fb.base_cooldown_ns {
            return Err(DaemonError::Config(
                "[pipeline.face_backoff] max_cooldown_secs must be at least \
                 base_cooldown_secs"
                    .into(),
            ));
        }
        Ok(())
    }
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            camera: soos_camera_v4l::CameraConfig {
                warmup_frames: DAEMON_DEFAULT_WARMUP_FRAMES,
                ..soos_camera_v4l::CameraConfig::default()
            },
            vision: soos_vision::VisionPipelineConfig::default(),
            models_dir: PathBuf::from("/var/lib/soos/models"),
            biometrics_dir: PathBuf::from(soos_biometric_store::DEFAULT_BIOMETRICS_DIR),
            master_key_path: PathBuf::from("/var/lib/soos/master.key"),
            evidence: soos_evidence_store::EvidenceConfig::default(),
            evidence_daily_cap_total: soos_evidence_store::DEFAULT_DAILY_CAP_TOTAL,
            thresholds: soos_policy::ThresholdConfig::default(),
            rate_limit: soos_policy::RateLimitConfig::default(),
            use_mock_camera: false,
            inference_intra_threads: soos_inference_ort::default_intra_threads(),
            ir_emitter: soos_camera_v4l::IrEmitterSettings::default(),
            face_backoff: soos_policy::FaceBackoffConfig::default(),
            face_backoff_password_required_vetoes:
                soos_policy::FaceBackoffConfig::DEFAULT_PASSWORD_REQUIRED_VETOES,
        }
    }
}

/// `[auth]` face policy for privilege-granting PAM services (security review 2026-11-10,
/// DIPC-04 / GitHub #512).
///
/// **Privilege-granting services are opt-in** (owner ruling, ADR 2026-12-03 "Face Is Opt-In
/// For Privilege-Granting Services", GitHub #512): [`DEFAULT_ELEVATION_POLICY`] is `Deny`, so
/// only the known logins and lock screens accept a face verdict (allow list, GitHub #927);
/// `sudo`, `doas`, polkit and every unknown service do not until the owner writes
/// `[auth] elevation = "allow"` in `daemon.toml`. `sudo`
/// suppresses PAM module output, so an `Allow` default lets any process running as the user
/// obtain a silent root while the owner looks at the screen (attack chain CH-LOCAL-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ElevationPolicy {
    /// Face answers every PAM service, `sudo` and polkit included. Opt-in only.
    Allow,
    /// The daemon refuses every face `Auth` whose service is not accepted by
    /// [`AuthConfig::accepts_face`], before the rate-limit reservation and before any camera
    /// wake. This is the shipped default.
    #[default]
    Deny,
}

/// The shipped default of [`AuthConfig::elevation`]: `Deny` (owner ruling on DIPC-04 /
/// GitHub #512, see `AI/DECISIONS.md` ADR 2026-12-03). It must stay equal to
/// `ElevationPolicy::default()`; `auth_elevation_config_tests.rs` asserts it.
pub const DEFAULT_ELEVATION_POLICY: ElevationPolicy = ElevationPolicy::Deny;

/// `[auth]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthConfig {
    /// Face policy for privilege-granting PAM services.
    pub elevation: ElevationPolicy,
    /// Services added to `soos_protocol::service::FACE_SERVICES` under `Deny` (GitHub #927).
    pub extra_face_services: Vec<String>,
}

impl AuthConfig {
    /// Whether `service` may use the face under [`ElevationPolicy::Deny`]; an unknown name may
    /// not.
    #[must_use]
    pub fn accepts_face(&self, service: &str) -> bool {
        soos_protocol::service::is_face_service(service)
            || self.extra_face_services.iter().any(|s| s == service)
    }
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            elevation: DEFAULT_ELEVATION_POLICY,
            extra_face_services: Vec::new(),
        }
    }
}

/// `[lost_mode]` table (security review 2026-11-10, PPHY-02 / GitHub #570, batch 9 / #486;
/// ADR 2026-12-11 "Opt-In Dead-Man Rule Arms Lost Mode").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LostModeConfig {
    /// `auto_arm_after_hours` as a duration: the daemon arms the lost-mode latch by itself
    /// once this long has passed on the boot clock without a successful owner
    /// authentication. `None` (the default, or `0`) disables the rule.
    pub auto_arm_after: Option<Duration>,
    /// `lock_screen_sign` (GitHub #908, owner decision 4 of 2026-12-23): show the steady
    /// lost-mode sign on the lock screen while the latch is armed. `false` (the default):
    /// discreet, the lock screen learns nothing.
    pub lock_screen_sign: bool,
    /// `lock_screen_contact`: the optional contact line of the sign (empty: none), valid per
    /// `soos_protocol::types::lost_mode_contact_is_valid`.
    pub lock_screen_contact: String,
}

/// `[proximity]` table (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away Lock"): the
/// proximity gate and the walk-away lock, both off by default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProximitySettings {
    /// `gate`: which unlock paths need the paired phone near (`off` by default).
    pub gate: soos_proximity::GateMode,
    /// `walk_away_lock`: lock the seat sessions when the phone has been away for
    /// `walk_away_delay_s` (`false` by default).
    pub walk_away_lock: bool,
    /// `walk_away_delay_s`: `MIN_WALK_AWAY_DELAY_S..=MAX_WALK_AWAY_DELAY_S`, default
    /// `DEFAULT_WALK_AWAY_DELAY_S` (30 s).
    pub walk_away_delay_s: u64,
    /// `tap_unlock`: unlock the locked session with a tap on the paired phone, which signs a
    /// fresh challenge of this PC while it is `Near` (GitHub #684, ADR 2026-12-19 "Proximity Tap
    /// Unlock: Signed Challenge From the Paired Phone"). `false` by default: no challenge is
    /// written to the phone and no tap unlock code path runs.
    pub tap_unlock: bool,
    /// `tap_unlock_user`: the one account whose session a tap may unlock (GitHub #684, review
    /// MAJOR). `None` by default: with `tap_unlock` on and no owner, every tap is refused
    /// (`TapRefusal::OwnerUnset`).
    pub tap_unlock_user: Option<crate::presence::account::UserName>,
}

impl Default for ProximitySettings {
    fn default() -> Self {
        Self {
            gate: soos_proximity::GateMode::Off,
            walk_away_lock: false,
            walk_away_delay_s: soos_proximity::DEFAULT_WALK_AWAY_DELAY_S,
            tap_unlock: false,
            tap_unlock_user: None,
        }
    }
}

impl ProximitySettings {
    /// `true` when the gate, the walk-away lock or the tap unlock is enabled (the runner is
    /// needed).
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.gate != soos_proximity::GateMode::Off || self.walk_away_lock || self.tap_unlock
    }

    /// The walk-away timer when the lock is enabled (the delay is validated at load time).
    #[must_use]
    pub fn walk_away_timer(&self) -> Option<soos_proximity::WalkAwayTimer> {
        if self.walk_away_lock {
            soos_proximity::WalkAwayTimer::new(self.walk_away_delay_s)
        } else {
            None
        }
    }
}

/// `[hwkey]` table (GitHub #817, ADR 2026-12-12 "Physical Security Key Transport and
/// Enrolment", "Physical Security Key PIN Blind Relay and Unlock Modes" and ADR 2026-12-18
/// "Physical Security Key Plain-Stick I/O"): the unlock mode, the lock on removal of a verified
/// FIDO2 key and the plain stick with the face, all off by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HwkeySettings {
    /// `mode`: `off` (default), `key_only`, `key_and_face` or `fallback`.
    pub mode: soos_hwkey::KeyMode,
    /// `lock_on_removal`: once a plugged-in enrolled key is verified, unplugging it locks the
    /// seat sessions (`false` by default).
    pub lock_on_removal: bool,
    /// `plain_stick`: an enrolled plain USB stick may stand for the key in `key_and_face`, with
    /// the face only (`false` by default; any other mode with `true` is a startup error).
    pub plain_stick: bool,
}

/// Global daemon configuration.
#[derive(Debug, Clone)]
pub struct DaemonConfig {
    /// Socket listener configuration.
    pub socket: SocketConfig,
    /// Connection dispatcher configuration.
    pub dispatcher: DispatcherConfig,
    /// Pipeline configuration.
    pub pipeline: PipelineConfig,
    /// GUI preview stream authorization (`[preview]`, disabled by default).
    pub preview: PreviewConfig,
    /// Per-peer connection and event limits (`[peer_limits]`, GitHub #157 / #175).
    pub peer_limits: PeerLimitsConfig,
    /// Presence auto-unlock of locked local sessions (`[presence]`, GitHub #323).
    pub presence: PresenceConfig,
    /// Presence face distance gate (`[presence] min_face_ratio`, GitHub #685).
    pub presence_face_distance: PresenceFaceDistanceConfig,
    /// Presence attention gate (`[presence] attention*`, GitHub #686); off by default.
    pub presence_attention: PresenceAttentionConfig,
    /// Presence intent gesture (`[presence] presence_intent`, GitHub #680): `None` (the default,
    /// presence unchanged) or `DoubleBlink`. `LongClose` is never produced by the parser (owner
    /// decision of 2026-12-12: double blink only).
    pub presence_intent: soos_intent::PresenceIntent,
    /// Absence lock of the maximum security mode (`[presence] absence_lock*`, GitHub #811); off
    /// by default.
    pub presence_absence_lock: crate::presence::absence_lock::AbsenceLockConfig,
    /// Experimental ultrasonic sonar of the absence watch (`[presence] sonar_*`, GitHub #819
    /// PR 3); off by default.
    pub presence_sonar: soos_presence_core::sonar::SonarConfig,
    /// Face policy for privilege-granting PAM services (`[auth]`, GitHub #486/#512).
    pub auth: AuthConfig,
    /// Opt-in dead-man rule of lost mode (`[lost_mode]`, GitHub #570; off by default).
    pub lost_mode: LostModeConfig,
    /// Proximity gate and walk-away lock (`[proximity]`, GitHub #683; off by default).
    pub proximity: ProximitySettings,
    /// Physical security key lock on removal (`[hwkey]`, GitHub #817; off by default).
    pub hwkey: HwkeySettings,
    /// Logging filter directive (e.g. "info", "debug").
    pub log_level: String,
    /// Non-fatal problems found while loading the file (GitHub #315), for example an unknown
    /// `[pipeline] sensor_preference`. Logging is not initialized while the file is parsed,
    /// so `main.rs` logs each entry at `warn` level once the subscriber is installed. Each
    /// message names the key, never its value.
    pub warnings: Vec<String>,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            socket: SocketConfig::default(),
            dispatcher: DispatcherConfig::default(),
            pipeline: PipelineConfig::default(),
            preview: PreviewConfig::default(),
            peer_limits: PeerLimitsConfig::default(),
            presence: PresenceConfig::default(),
            presence_face_distance: PresenceFaceDistanceConfig::default(),
            presence_attention: PresenceAttentionConfig::default(),
            presence_intent: soos_intent::PresenceIntent::None,
            presence_absence_lock: crate::presence::absence_lock::AbsenceLockConfig::default(),
            presence_sonar: soos_presence_core::sonar::SonarConfig::default(),
            auth: AuthConfig::default(),
            lost_mode: LostModeConfig::default(),
            proximity: ProximitySettings::default(),
            hwkey: HwkeySettings::default(),
            log_level: "info".to_string(),
            warnings: Vec::new(),
        }
    }
}

/// Highest `[pipeline.rate_limit]` rate, in attempts per minute, accepted without a warning
/// (GitHub #523, DRUN-05): three times the default 40 per 60 s.
pub const MAX_RATE_LIMIT_ATTEMPTS_PER_MINUTE: u32 = 120;

/// Smallest `[pipeline.rate_limit] max_tracked_uids` accepted without a warning (GitHub #523):
/// below it, LRU eviction can reset the history of a UID under active attack.
pub const MIN_RATE_LIMIT_TRACKED_UIDS: usize = 64;

/// Keys every `daemon.toml` table accepts (GitHub #522, DRUN-04). Kept in step with the
/// `*ConfigFile` structs below (pinned by `soos-invariants::daemon_known_keys_contract`, GitHub
/// #913); `[camera]` is checked by its own parser. A key outside this
/// schema is reported as a warning naming the key path, never its value.
const KNOWN_DAEMON_KEYS: &[(&str, &[&str])] = &[
    (
        "",
        &[
            "socket",
            "dispatcher",
            "pipeline",
            "preview",
            "peer_limits",
            "presence",
            "auth",
            "lost_mode",
            "proximity",
            "hwkey",
            "camera",
            "log_level",
        ],
    ),
    ("hwkey", &["mode", "lock_on_removal", "plain_stick"]),
    ("auth", &["elevation", "extra_face_services"]),
    (
        "lost_mode",
        &[
            "auto_arm_after_hours",
            "lock_screen_sign",
            "lock_screen_contact",
        ],
    ),
    (
        "proximity",
        &[
            "gate",
            "walk_away_lock",
            "walk_away_delay_s",
            "tap_unlock",
            "tap_unlock_user",
        ],
    ),
    (
        "presence",
        &[
            "enabled",
            "scan_interval_ms",
            "lock_grace_ms",
            "min_face_ratio",
            "attention",
            "attention_dwell_ms",
            "attention_max_yaw_deg",
            "attention_min_pitch_deg",
            "attention_max_pitch_deg",
            "presence_intent",
            "absence_lock",
            "absence_lock_delay_s",
            "sonar_enabled",
            "sonar_max_unconfirmed_s",
        ],
    ),
    (
        "preview",
        &[
            "enabled",
            "allowed_uids",
            "max_requests_per_sec",
            "remote_view",
        ],
    ),
    (
        "peer_limits",
        &[
            "max_connections_per_uid",
            "reserved_root_connections",
            "max_requests_per_connection",
            "max_connection_lifetime_ms",
            "max_events_per_window",
            "event_window_ms",
        ],
    ),
    (
        "socket",
        &[
            "socket_path",
            "socket_dir",
            "socket_mode",
            "enforce_root_owner",
            "socket_group",
        ],
    ),
    (
        "dispatcher",
        &[
            "max_concurrent_connections",
            "connection_timeout_ms",
            "enforce_active_session",
            "logind_sessions_dir",
        ],
    ),
    (
        "pipeline",
        &[
            "camera_device",
            "sensor_preference",
            "allow_virtual_camera",
            "allow_infrared",
            "idle_timeout_secs",
            "warmup_frames",
            "use_mock_camera",
            "models_dir",
            "biometrics_dir",
            "master_key_path",
            "evidence",
            "thresholds",
            "rate_limit",
            "inference_intra_threads",
            "face_backoff",
        ],
    ),
    (
        "pipeline.evidence",
        &[
            "enabled",
            "base_dir",
            "key_path",
            "retention_days",
            "daily_cap_per_uid",
            "daily_cap_total",
        ],
    ),
    ("pipeline.thresholds", &["match_threshold", "pad_threshold"]),
    (
        "pipeline.rate_limit",
        &["max_attempts", "window_duration_secs", "max_tracked_uids"],
    ),
    (
        "pipeline.face_backoff",
        &[
            "free_vetoes",
            "base_cooldown_secs",
            "max_cooldown_secs",
            "decay_secs",
            "max_tracked_uids",
            "password_required_vetoes",
        ],
    ),
];

/// Warnings for keys outside [`KNOWN_DAEMON_KEYS`] (GitHub #522). Only key paths are named.
fn unknown_key_warnings(content: &str) -> Vec<String> {
    let Ok(root) = toml::from_str::<toml::Table>(content) else {
        return Vec::new();
    };
    let mut warnings = Vec::new();
    collect_unknown_keys("", &root, &mut warnings);
    warnings
}

fn collect_unknown_keys(prefix: &str, table: &toml::Table, warnings: &mut Vec<String>) {
    let Some((_, known)) = KNOWN_DAEMON_KEYS.iter().find(|(path, _)| *path == prefix) else {
        return;
    };
    for (key, value) in table {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        if !known.contains(&key.as_str()) {
            let shown = soos_camera_v4l::diagnostics::sanitize_display_text(&path);
            warnings.push(format!(
                "daemon.toml key '{shown}' is not recognized and is ignored (check its spelling)"
            ));
            continue;
        }
        if path == "camera" {
            continue;
        }
        if let toml::Value::Table(child) = value {
            collect_unknown_keys(&path, child, warnings);
        }
    }
}

#[derive(Debug, Deserialize)]
struct DaemonConfigFile {
    #[serde(default)]
    socket: Option<SocketConfigFile>,
    #[serde(default)]
    dispatcher: Option<DispatcherConfigFile>,
    #[serde(default)]
    pipeline: Option<PipelineConfigFile>,
    #[serde(default)]
    preview: Option<PreviewConfigFile>,
    #[serde(default)]
    peer_limits: Option<PeerLimitsConfigFile>,
    #[serde(default)]
    presence: Option<PresenceConfigFile>,
    #[serde(default)]
    auth: Option<AuthConfigFile>,
    #[serde(default)]
    lost_mode: Option<LostModeConfigFile>,
    #[serde(default)]
    proximity: Option<ProximityConfigFile>,
    #[serde(default)]
    hwkey: Option<HwkeyConfigFile>,
    /// `[camera]` (only `[camera.ir_emitter]` is read, other keys are ignored with a warning),
    /// parsed by
    /// `soos_camera_v4l::ir_emitter_config::parse_camera_table`.
    #[serde(default)]
    camera: Option<toml::Table>,
    #[serde(default)]
    log_level: Option<String>,
}

/// `[auth]` table (GitHub #486/#512): face policy for privilege-granting PAM services.
#[derive(Debug, Deserialize)]
struct AuthConfigFile {
    /// `"deny"` (default) or `"allow"` (opt-in), ASCII case-insensitive. Any other value is a hard
    /// config error at load time (never a silent default and never a silent fail-closed
    /// surprise), parsed by [`parse_elevation_policy`].
    elevation: Option<String>,
    /// Lock screens or logins to add to the built-in list; any invalid name is a hard error.
    extra_face_services: Option<Vec<String>>,
}

/// `[lost_mode]` table (GitHub #570): the opt-in dead-man rule.
#[derive(Debug, Deserialize)]
struct LostModeConfigFile {
    /// Hours, `0` (off) or `MIN_AUTO_ARM_AFTER_HOURS..=MAX_AUTO_ARM_AFTER_HOURS`; read as a
    /// raw TOML value so that every invalid shape is reported by [`parse_auto_arm_after`]
    /// with the key name.
    auto_arm_after_hours: Option<toml::Value>,
    /// `lock_screen_sign` (GitHub #908), read raw so that a wrong type names the key.
    lock_screen_sign: Option<toml::Value>,
    /// `lock_screen_contact` (GitHub #908), read raw so that a wrong type names the key.
    lock_screen_contact: Option<toml::Value>,
}

/// `[proximity]` table (GitHub #683). Unknown keys are a hard error here (a typo must never leave
/// the owner believing the gate is on).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProximityConfigFile {
    /// `"off"`, `"face_and_presence"` or `"presence_only"`.
    gate: Option<String>,
    /// `true` or `false`.
    walk_away_lock: Option<bool>,
    /// Seconds; read raw so every invalid shape is reported with the key name.
    walk_away_delay_s: Option<toml::Value>,
    /// `true` or `false` (GitHub #684).
    tap_unlock: Option<bool>,
    /// A login name (GitHub #684).
    tap_unlock_user: Option<String>,
}

/// `[hwkey]` table (GitHub #817). Unknown keys are a hard error (a typo must never leave the
/// owner believing the lock on removal is on).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HwkeyConfigFile {
    /// `off`, `key_only`, `key_and_face` or `fallback`; any other value is an error.
    mode: Option<String>,
    /// `true` or `false`.
    lock_on_removal: Option<bool>,
    /// `true` or `false`; `true` only with `mode = "key_and_face"`.
    plain_stick: Option<bool>,
}

/// Applies `[proximity]`; every invalid value is an error naming the key, never the value.
fn apply_proximity(
    file: ProximityConfigFile,
    settings: &mut ProximitySettings,
) -> Result<(), DaemonError> {
    use soos_proximity::{GateMode, MAX_WALK_AWAY_DELAY_S, MIN_WALK_AWAY_DELAY_S};

    if let Some(raw) = file.gate {
        settings.gate = GateMode::parse(&raw).ok_or_else(|| {
            DaemonError::Config(
                "[proximity] gate must be \"off\", \"face_and_presence\" or \"presence_only\""
                    .into(),
            )
        })?;
    }
    if let Some(on) = file.walk_away_lock {
        settings.walk_away_lock = on;
    }
    if let Some(on) = file.tap_unlock {
        settings.tap_unlock = on;
    }
    if let Some(raw) = file.tap_unlock_user {
        settings.tap_unlock_user = Some(
            crate::presence::account::UserName::parse(&raw).ok_or_else(|| {
                DaemonError::Config("[proximity] tap_unlock_user must be a valid login name".into())
            })?,
        );
    }
    if let Some(raw) = file.walk_away_delay_s {
        let invalid = || {
            DaemonError::Config(format!(
                "[proximity] walk_away_delay_s must be an integer from {MIN_WALK_AWAY_DELAY_S} \
                 to {MAX_WALK_AWAY_DELAY_S}"
            ))
        };
        let seconds = raw
            .as_integer()
            .and_then(|v| u64::try_from(v).ok())
            .filter(|v| (MIN_WALK_AWAY_DELAY_S..=MAX_WALK_AWAY_DELAY_S).contains(v))
            .ok_or_else(invalid)?;
        settings.walk_away_delay_s = seconds;
    }
    Ok(())
}

/// Parses `[lost_mode] auto_arm_after_hours`: `Ok(None)` for `0`, `Ok(Some(_))` for a value
/// in range, `Err` naming the key (never the value) for anything else.
fn parse_auto_arm_after(raw: &toml::Value) -> Result<Option<Duration>, DaemonError> {
    use crate::dead_man::{MAX_AUTO_ARM_AFTER_HOURS, MIN_AUTO_ARM_AFTER_HOURS};

    let invalid = || {
        DaemonError::Config(format!(
            "[lost_mode] auto_arm_after_hours must be 0 (off) or an integer from \
             {MIN_AUTO_ARM_AFTER_HOURS} to {MAX_AUTO_ARM_AFTER_HOURS}"
        ))
    };
    let hours = raw.as_integer().ok_or_else(invalid)?;
    if hours == 0 {
        return Ok(None);
    }
    let hours = u32::try_from(hours).map_err(|_| invalid())?;
    if !(MIN_AUTO_ARM_AFTER_HOURS..=MAX_AUTO_ARM_AFTER_HOURS).contains(&hours) {
        return Err(invalid());
    }
    Ok(Some(Duration::from_secs(
        u64::from(hours).saturating_mul(3600),
    )))
}

/// Parses `[auth] elevation`. `None` on an unrecognized value: the caller turns that into
/// [`DaemonError::Config`] naming the key, never the value.
fn parse_elevation_policy(raw: &str) -> Option<ElevationPolicy> {
    if raw.eq_ignore_ascii_case("allow") {
        Some(ElevationPolicy::Allow)
    } else if raw.eq_ignore_ascii_case("deny") {
        Some(ElevationPolicy::Deny)
    } else {
        None
    }
}

/// `[presence]` table (GitHub #323): presence auto-unlock of locked local sessions.
#[derive(Debug, Deserialize)]
struct PresenceConfigFile {
    enabled: Option<bool>,
    scan_interval_ms: Option<u64>,
    lock_grace_ms: Option<u64>,
    min_face_ratio: Option<f32>,
    /// `"off"` (default) or `"head"` (GitHub #686), parsed by [`parse_attention_mode`].
    attention: Option<String>,
    /// Signed so that a negative value is a range error naming the key.
    attention_dwell_ms: Option<i64>,
    attention_max_yaw_deg: Option<i64>,
    attention_min_pitch_deg: Option<i64>,
    attention_max_pitch_deg: Option<i64>,
    /// `"none"` (default) or `"double_blink"` (GitHub #680), parsed by
    /// [`presence_intent_from_file`].
    presence_intent: Option<String>,
    /// `"off"` (default) or `"on"` (GitHub #811); read raw so every invalid shape is reported
    /// with the key name, by [`presence_absence_lock_from_file`].
    absence_lock: Option<toml::Value>,
    /// Seconds, `3..=120` (default 8); read raw for the same reason.
    absence_lock_delay_s: Option<toml::Value>,
    /// `false` (default) or `true` (GitHub #819 PR 3); read raw so every invalid shape is
    /// reported with the key name, by [`presence_sonar_from_file`].
    sonar_enabled: Option<toml::Value>,
    /// Seconds, `10..=300` (default 60); read raw for the same reason.
    sonar_max_unconfirmed_s: Option<toml::Value>,
}

/// Stem of the `[presence]` keys of the experimental sonar (GitHub #819 PR 3), compared ASCII
/// case-insensitively: an unknown key containing it is a hard error, like a misspelt absence
/// lock key, so a typo never leaves the owner believing the sonar is on or bounded.
const SONAR_KEY_STEM: &str = "sonar";

/// Refuses, naming the key path (sanitized) and never its value, every key containing
/// [`SONAR_KEY_STEM`] except exactly `presence.sonar_enabled` and
/// `presence.sonar_max_unconfirmed_s`.
fn refuse_sonar_keys_in(prefix: &str, table: &toml::Table) -> Result<(), DaemonError> {
    for (key, value) in table {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        let allowed =
            path == "presence.sonar_enabled" || path == "presence.sonar_max_unconfirmed_s";
        if !allowed && key.to_ascii_lowercase().contains(SONAR_KEY_STEM) {
            let shown = soos_camera_v4l::diagnostics::sanitize_display_text(&path);
            return Err(DaemonError::Config(format!(
                "daemon.toml key '{shown}' is not a known key; the sonar keys are \
                 [presence] sonar_enabled and sonar_max_unconfirmed_s"
            )));
        }
        if let toml::Value::Table(child) = value {
            refuse_sonar_keys_in(&path, child)?;
        }
    }
    Ok(())
}

/// Builds the validated `[presence] sonar_*` configuration (GitHub #819 PR 3):
/// `sonar_enabled` is a boolean, `sonar_max_unconfirmed_s` an integer within `10..=300`. Every
/// error names the key, never the value.
fn presence_sonar_from_file(
    file: &PresenceConfigFile,
) -> Result<soos_presence_core::sonar::SonarConfig, DaemonError> {
    use soos_presence_core::sonar::{
        SonarConfig, MAX_SONAR_MAX_UNCONFIRMED_S, MIN_SONAR_MAX_UNCONFIRMED_S,
    };
    let mut config = SonarConfig::default();
    if let Some(raw) = &file.sonar_enabled {
        config.enabled = raw.as_bool().ok_or_else(|| {
            DaemonError::Config("[presence] sonar_enabled must be true or false".into())
        })?;
    }
    if let Some(raw) = &file.sonar_max_unconfirmed_s {
        config.max_unconfirmed_s = raw
            .as_integer()
            .and_then(|v| u64::try_from(v).ok())
            .filter(|v| (MIN_SONAR_MAX_UNCONFIRMED_S..=MAX_SONAR_MAX_UNCONFIRMED_S).contains(v))
            .ok_or_else(|| {
                DaemonError::Config(format!(
                    "[presence] sonar_max_unconfirmed_s must be an integer from \
                     {MIN_SONAR_MAX_UNCONFIRMED_S} to {MAX_SONAR_MAX_UNCONFIRMED_S}"
                ))
            })?;
    }
    Ok(config)
}

/// Prefix of the `[presence]` keys of the absence lock (GitHub #811), compared ASCII
/// case-insensitively, together with [`ABSENCE_LOCK_KEY_STEM`]. An unknown key that looks like
/// an absence lock key is a hard error, not the usual warning: a typo must never leave the owner
/// believing the maximum security mode is on.
const ABSENCE_LOCK_KEY_PREFIX: &str = "abs";
/// Stem of the absence lock keys (`absense_lock` misses it, `my_absence_lock` contains it).
const ABSENCE_LOCK_KEY_STEM: &str = "absen";

/// Whether `key` looks like an absence lock key (ASCII case-insensitive).
fn looks_like_absence_lock_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.starts_with(ABSENCE_LOCK_KEY_PREFIX) || lower.contains(ABSENCE_LOCK_KEY_STEM)
}

/// Refuses, naming the key path (sanitized) and never its value, every key that looks like an
/// absence lock key ([`looks_like_absence_lock_key`]) except exactly `presence.absence_lock` and
/// `presence.absence_lock_delay_s`: a misspelt key in `[presence]`, and the keys placed at the
/// root or in another table.
fn refuse_unknown_absence_lock_keys(content: &str) -> Result<(), DaemonError> {
    let Ok(root) = toml::from_str::<toml::Table>(content) else {
        return Ok(());
    };
    refuse_absence_lock_keys_in("", &root)?;
    // GitHub #819 PR 3: the same rule for the sonar keys.
    refuse_sonar_keys_in("", &root)
}

fn refuse_absence_lock_keys_in(prefix: &str, table: &toml::Table) -> Result<(), DaemonError> {
    for (key, value) in table {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        let allowed = path == "presence.absence_lock" || path == "presence.absence_lock_delay_s";
        if !allowed && looks_like_absence_lock_key(key) {
            let shown = soos_camera_v4l::diagnostics::sanitize_display_text(&path);
            return Err(DaemonError::Config(format!(
                "daemon.toml key '{shown}' is not a known key; the absence lock keys are \
                 [presence] absence_lock and absence_lock_delay_s"
            )));
        }
        if let toml::Value::Table(child) = value {
            refuse_absence_lock_keys_in(&path, child)?;
        }
    }
    Ok(())
}

/// Builds the validated `[presence] absence_lock*` configuration (GitHub #811): `absence_lock`
/// is exactly `"off"` or `"on"`, `absence_lock_delay_s` an integer within `3..=120`. Every
/// error names the key, never the value.
fn presence_absence_lock_from_file(
    file: &PresenceConfigFile,
) -> Result<crate::presence::absence_lock::AbsenceLockConfig, DaemonError> {
    use crate::presence::absence_lock::{
        AbsenceLockConfig, AbsenceLockMode, MAX_ABSENCE_LOCK_DELAY_S, MIN_ABSENCE_LOCK_DELAY_S,
    };
    let mut config = AbsenceLockConfig::default();
    if let Some(raw) = &file.absence_lock {
        config.mode = raw
            .as_str()
            .and_then(AbsenceLockMode::parse)
            .ok_or_else(|| {
                DaemonError::Config("[presence] absence_lock must be \"off\" or \"on\"".into())
            })?;
    }
    if let Some(raw) = &file.absence_lock_delay_s {
        config.delay_s = raw
            .as_integer()
            .and_then(|v| u64::try_from(v).ok())
            .filter(|v| (MIN_ABSENCE_LOCK_DELAY_S..=MAX_ABSENCE_LOCK_DELAY_S).contains(v))
            .ok_or_else(|| {
                DaemonError::Config(format!(
                    "[presence] absence_lock_delay_s must be an integer from \
                     {MIN_ABSENCE_LOCK_DELAY_S} to {MAX_ABSENCE_LOCK_DELAY_S}"
                ))
            })?;
    }
    Ok(config)
}

/// Parses `[presence] presence_intent` (GitHub #680): exactly `"none"` or `"double_blink"`.
/// `"long_close"` is refused (owner decision of 2026-12-12: the gesture is a double blink), and
/// so is any other value; the message names the key, never the value.
fn presence_intent_from_file(
    file: &PresenceConfigFile,
) -> Result<soos_intent::PresenceIntent, DaemonError> {
    use soos_intent::PresenceIntent;
    match file.presence_intent.as_deref().map(PresenceIntent::parse) {
        None => Ok(PresenceIntent::None),
        Some(Ok(intent @ (PresenceIntent::None | PresenceIntent::DoubleBlink))) => Ok(intent),
        Some(Ok(PresenceIntent::LongClose) | Err(_)) => Err(DaemonError::Config(
            "[presence] presence_intent must be \"none\" or \"double_blink\"".into(),
        )),
    }
}

/// Converts one `[presence] attention_*` integer, naming the key (never the value) when it
/// does not fit the setting's type.
fn attention_int<T: TryFrom<i64>>(
    key: &str,
    raw: Option<i64>,
    default: T,
) -> Result<T, DaemonError> {
    match raw {
        None => Ok(default),
        Some(value) => T::try_from(value)
            .map_err(|_| DaemonError::Config(format!("[presence] {key} is outside its range"))),
    }
}

/// Builds the validated `[presence] attention*` configuration (GitHub #686). The window and
/// dwell are validated whether or not the gate is on.
fn presence_attention_from_file(
    file: &PresenceConfigFile,
) -> Result<PresenceAttentionConfig, DaemonError> {
    let mode = match file.attention.as_deref() {
        None => crate::presence::config::AttentionMode::Off,
        Some(raw) => parse_attention_mode(raw).ok_or_else(|| {
            DaemonError::Config(
                "[presence] attention must be \"off\" or \"head\" (\"head_and_eyes\" is not \
                 supported yet)"
                    .into(),
            )
        })?,
    };
    let defaults = soos_policy::AttentionConfig::default();
    let dwell_ms = attention_int(
        "attention_dwell_ms",
        file.attention_dwell_ms,
        defaults.dwell_ms(),
    )?;
    let max_yaw = attention_int(
        "attention_max_yaw_deg",
        file.attention_max_yaw_deg,
        defaults.max_abs_yaw_deg(),
    )?;
    let min_pitch = attention_int(
        "attention_min_pitch_deg",
        file.attention_min_pitch_deg,
        defaults.min_pitch_deg(),
    )?;
    let max_pitch = attention_int(
        "attention_max_pitch_deg",
        file.attention_max_pitch_deg,
        defaults.max_pitch_deg(),
    )?;
    let window = soos_policy::AttentionConfig::new(dwell_ms, max_yaw, min_pitch, max_pitch)
        .map_err(|err| match err {
            soos_policy::PolicyError::InvalidAttention { name, reason } => {
                DaemonError::Config(format!("[presence] {name} {reason}"))
            }
            _ => DaemonError::Config("[presence] attention settings are invalid".into()),
        })?;
    Ok(PresenceAttentionConfig { mode, window })
}

#[derive(Debug, Deserialize)]
struct PreviewConfigFile {
    enabled: Option<bool>,
    allowed_uids: Option<Vec<u32>>,
    max_requests_per_sec: Option<u32>,
    remote_view: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct PeerLimitsConfigFile {
    max_connections_per_uid: Option<usize>,
    reserved_root_connections: Option<usize>,
    max_requests_per_connection: Option<usize>,
    max_connection_lifetime_ms: Option<u64>,
    max_events_per_window: Option<u32>,
    event_window_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct SocketConfigFile {
    socket_path: Option<PathBuf>,
    socket_dir: Option<PathBuf>,
    socket_mode: Option<u32>,
    enforce_root_owner: Option<bool>,
    socket_group: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DispatcherConfigFile {
    max_concurrent_connections: Option<usize>,
    connection_timeout_ms: Option<u64>,
    enforce_active_session: Option<bool>,
    logind_sessions_dir: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct PipelineConfigFile {
    camera_device: Option<PathBuf>,
    sensor_preference: Option<String>,
    allow_virtual_camera: Option<bool>,
    allow_infrared: Option<bool>,
    idle_timeout_secs: Option<u64>,
    warmup_frames: Option<usize>,
    use_mock_camera: Option<bool>,
    models_dir: Option<PathBuf>,
    biometrics_dir: Option<PathBuf>,
    master_key_path: Option<PathBuf>,
    #[serde(default)]
    evidence: Option<EvidenceConfigFile>,
    #[serde(default)]
    thresholds: Option<ThresholdConfigFile>,
    #[serde(default)]
    rate_limit: Option<RateLimitConfigFile>,
    inference_intra_threads: Option<usize>,
    #[serde(default)]
    face_backoff: Option<FaceBackoffConfigFile>,
}

#[derive(Debug, Deserialize)]
struct EvidenceConfigFile {
    enabled: Option<bool>,
    base_dir: Option<PathBuf>,
    key_path: Option<PathBuf>,
    retention_days: Option<u32>,
    daily_cap_per_uid: Option<u32>,
    daily_cap_total: Option<u32>,
}

/// `[pipeline.thresholds]`: the shared parser of `soos-policy`, also applied by `soos-enroll`
/// (GitHub #525), so the daemon and the CLI read the section the same way.
#[derive(Debug, Deserialize)]
#[serde(transparent)]
struct ThresholdConfigFile {
    keys: soos_policy::ThresholdConfigFile,
}

#[derive(Debug, Deserialize)]
struct RateLimitConfigFile {
    max_attempts: Option<u32>,
    window_duration_secs: Option<u64>,
    max_tracked_uids: Option<usize>,
}

/// `[pipeline.face_backoff]` (GitHub #507): escalating per-UID face back-off tuning.
#[derive(Debug, Deserialize)]
struct FaceBackoffConfigFile {
    free_vetoes: Option<u32>,
    base_cooldown_secs: Option<u64>,
    max_cooldown_secs: Option<u64>,
    decay_secs: Option<u64>,
    max_tracked_uids: Option<usize>,
    password_required_vetoes: Option<u32>,
}

/// Validates a `tracing` filter directive without installing it.
fn validate_log_level(level: &str) -> Result<(), DaemonError> {
    if level.len() > MAX_LOG_LEVEL_LEN {
        return Err(DaemonError::Config(format!(
            "log_level exceeds {MAX_LOG_LEVEL_LEN} bytes"
        )));
    }
    if level.trim().is_empty() {
        return Err(DaemonError::Config("log_level must not be empty".into()));
    }
    tracing_subscriber::EnvFilter::try_new(level)
        .map(drop)
        .map_err(|e| DaemonError::Config(format!("log_level is not a valid filter: {e}")))
}

/// Where a loaded configuration came from (GitHub #441).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigOrigin {
    /// Read from this file (`--config`, or the system path when it exists).
    File(PathBuf),
    /// No file at this system path: [`DaemonConfig::runtime_default`] applies.
    RuntimeDefault(PathBuf),
}

/// Why a configuration was refused, by class (GitHub #441).
///
/// The error inside is the very [`DaemonError`] the daemon start reports.
#[derive(Debug)]
pub enum ConfigLoadFailure {
    /// The file could not be opened or read: missing (a dangling symbolic link included), not a
    /// regular file, or unreadable.
    Unavailable(DaemonError),
    /// The file was read but refused: larger than the bound, not UTF-8, does not parse, or does
    /// not validate.
    Invalid(DaemonError),
}

impl ConfigLoadFailure {
    /// The startup error of this failure.
    #[must_use]
    pub const fn error(&self) -> &DaemonError {
        match self {
            Self::Unavailable(err) | Self::Invalid(err) => err,
        }
    }

    /// Converts the failure into the startup error.
    #[must_use]
    pub fn into_error(self) -> DaemonError {
        match self {
            Self::Unavailable(err) | Self::Invalid(err) => err,
        }
    }

    /// Classifies a bounded-reader failure of `path`.
    fn from_read_error(
        path: &Path,
        err: &soos_camera_v4l::daemon_config::DaemonConfigError,
    ) -> Self {
        use soos_camera_v4l::daemon_config::DaemonConfigError as ReadError;
        let error = config_read_error(path, err);
        match err {
            ReadError::NotFound | ReadError::NotARegularFile | ReadError::Unreadable(_) => {
                Self::Unavailable(error)
            }
            ReadError::TooLarge { .. } | ReadError::Malformed => Self::Invalid(error),
        }
    }
}

/// Maps a bounded-reader failure to the startup error naming the file (never its content).
fn config_read_error(
    path: &Path,
    err: &soos_camera_v4l::daemon_config::DaemonConfigError,
) -> DaemonError {
    DaemonError::Config(format!(
        "Failed to read configuration file at '{}': {err}",
        path.display()
    ))
}

impl DaemonConfig {
    /// Whether a key mode (`[hwkey] mode` other than `off`) runs with a
    /// `[dispatcher] connection_timeout_ms` below [`soos_hwkey::KEY_MODE_MIN_TIMEOUT_MS`]: the
    /// key search and the touch may not fit, so the key fails closed (review MINOR-5 of #817
    /// PR 3). The daemon logs a startup warning; it is not an error.
    #[must_use]
    pub fn key_mode_timeout_too_short(&self) -> bool {
        self.hwkey.mode != soos_hwkey::KeyMode::Off
            && self.dispatcher.connection_timeout
                < Duration::from_millis(soos_hwkey::KEY_MODE_MIN_TIMEOUT_MS)
    }

    /// Validates the complete configuration fail-closed (GitHub #199, DMN-08).
    ///
    /// Called by [`DaemonConfig::from_toml_str`] (hence by `load_from_path` and
    /// `load_or_default`), so the daemon refuses to start on any invalid value.
    ///
    /// # Errors
    ///
    /// Returns [`DaemonError::Config`] naming the first invalid setting.
    pub fn validate(&self) -> Result<(), DaemonError> {
        validate_log_level(&self.log_level)?;
        self.socket.validate()?;
        self.dispatcher.validate()?;
        // GitHub #315 (DMN-NEW-3, orchestrator decision): the local-session policy can only
        // be disabled together with the simulated camera, i.e. in a test harness.
        if !self.dispatcher.enforce_active_session && !self.pipeline.use_mock_camera {
            return Err(DaemonError::Config(
                "[dispatcher] enforce_active_session = false is only accepted with [pipeline] \
                 use_mock_camera = true (test harnesses); a production daemon always enforces \
                 the local-session policy"
                    .into(),
            ));
        }
        // GitHub #513: the socket directory owner is what keeps a non-root process from
        // impersonating the daemon; only a test harness may skip the check.
        if !self.socket.enforce_root_owner && !self.pipeline.use_mock_camera {
            return Err(DaemonError::Config(
                "[socket] enforce_root_owner = false is only accepted with [pipeline] \
                 use_mock_camera = true (test harnesses); a production daemon always requires \
                 a root-owned socket directory"
                    .into(),
            ));
        }
        self.pipeline.validate()?;
        self.preview.validate()?;
        self.peer_limits
            .validate(self.dispatcher.max_concurrent_connections)?;
        self.presence.validate()?;
        self.presence_face_distance.validate()?;
        self.presence_absence_lock.validate()?;
        // GitHub #811: the absence lock runs inside the presence worker; with presence off it
        // could never lock, and the owner must not believe it is on.
        if self.presence_absence_lock.mode == crate::presence::absence_lock::AbsenceLockMode::On
            && !self.presence.enabled
        {
            return Err(DaemonError::Config(
                "[presence] absence_lock = \"on\" needs [presence] enabled = true".into(),
            ));
        }
        // GitHub #819 PR 3: the sonar only acts inside the absence watch; on without it, it
        // could never do anything, and the owner must not believe it is on.
        self.presence_sonar.validate()?;
        if self.presence_sonar.enabled
            && self.presence_absence_lock.mode != crate::presence::absence_lock::AbsenceLockMode::On
        {
            return Err(DaemonError::Config(
                "[presence] sonar_enabled = true needs [presence] absence_lock = \"on\"".into(),
            ));
        }
        Ok(())
    }

    /// `[pipeline.rate_limit]` values that weaken the face brute-force limit (GitHub #523,
    /// DRUN-05). Non-fatal, like the PAD floors' sibling checks: the daemon still starts.
    fn rate_limit_ceiling_warnings(&self) -> Vec<String> {
        let rl = &self.pipeline.rate_limit;
        let mut warnings = Vec::new();
        // attempts / window > ceiling / 60 s, compared without division or overflow.
        let attempts_scaled = u128::from(rl.max_attempts).saturating_mul(60_000_000_000);
        let ceiling_scaled = u128::from(MAX_RATE_LIMIT_ATTEMPTS_PER_MINUTE)
            .saturating_mul(u128::from(rl.window_duration_ns));
        if attempts_scaled > ceiling_scaled {
            warnings.push(format!(
                "[pipeline.rate_limit] max_attempts allows more than \
                 {MAX_RATE_LIMIT_ATTEMPTS_PER_MINUTE} face attempts per minute; this weakens \
                 the brute-force limit (default 40 per 60 s)"
            ));
        }
        if rl.max_tracked_uids < MIN_RATE_LIMIT_TRACKED_UIDS {
            warnings.push(format!(
                "[pipeline.rate_limit] max_tracked_uids is below {MIN_RATE_LIMIT_TRACKED_UIDS}; \
                 evicting a tracked UID resets its attempt history"
            ));
        }
        warnings
    }

    /// Non-fatal interactions between `[presence]` and `[pipeline.rate_limit]` (GitHub #323).
    ///
    /// A host that pinned a low `max_attempts` still starts; the warnings say that presence
    /// can never scan, or that its scans will be throttled by the shared per-UID limit.
    fn presence_rate_limit_warnings(&self) -> Vec<String> {
        if !self.presence.enabled {
            return Vec::new();
        }
        let max_attempts = self.pipeline.rate_limit.max_attempts;
        if max_attempts <= PRESENCE_RESERVED_ATTEMPTS {
            return vec![format!(
                "presence auto-unlock can never scan: [pipeline.rate_limit] max_attempts must \
                 exceed {PRESENCE_RESERVED_ATTEMPTS} (the attempts reserved for PAM)"
            )];
        }
        let interval_ns = u64::try_from(self.presence.scan_interval.as_nanos())
            .unwrap_or(u64::MAX)
            .max(1);
        let window_ns = self.pipeline.rate_limit.window_duration_ns;
        let scans_per_window = window_ns.div_ceil(interval_ns);
        let budget = u64::from(max_attempts.saturating_sub(PRESENCE_RESERVED_ATTEMPTS));
        if scans_per_window > budget {
            return vec![
                "presence auto-unlock scans will be throttled by the rate limit: \
                 [pipeline.rate_limit] max_attempts leaves fewer attempts per window than \
                 [presence] scan_interval_ms schedules"
                    .to_string(),
            ];
        }
        Vec::new()
    }

    /// Configuration the running daemon uses when no key overrides a value.
    ///
    /// Identical to [`DaemonConfig::default`], which already applies the daemon-specific
    /// runtime defaults (currently [`DAEMON_DEFAULT_WARMUP_FRAMES`], GitHub #205). Every load path (`from_toml_str`, `load_from_path`,
    /// `load_or_default` without a file) starts from it, so the same binary behaves the same
    /// with or without `/etc/soos/daemon.toml`.
    #[must_use]
    pub fn runtime_default() -> Self {
        let mut config = Self::default();
        config.pipeline.camera.warmup_frames = DAEMON_DEFAULT_WARMUP_FRAMES;
        config
    }

    /// Parses a complete daemon configuration from a TOML string.
    pub fn from_toml_str(content: &str) -> Result<Self, DaemonError> {
        // Before the typed parse: a table that denies unknown fields would otherwise report a
        // misplaced absence lock key with its source line, value included.
        refuse_unknown_absence_lock_keys(content)?;
        let file: DaemonConfigFile = toml::from_str(content)
            .map_err(|e| DaemonError::Config(format!("Failed to parse TOML configuration: {e}")))?;

        let mut config = Self::runtime_default();

        if let Some(log_level) = file.log_level {
            config.log_level = log_level;
        }

        if let Some(socket) = file.socket {
            if let Some(path) = socket.socket_path {
                config.socket.socket_path = path;
            }
            if let Some(dir) = socket.socket_dir {
                config.socket.socket_dir = dir;
            }
            if let Some(mode) = socket.socket_mode {
                config.socket.socket_mode = mode;
            }
            if let Some(enforce_root) = socket.enforce_root_owner {
                config.socket.enforce_root_owner = enforce_root;
            }
            if let Some(grp) = socket.socket_group {
                config.socket.socket_group = Some(grp);
            }
        }

        if let Some(dispatcher) = file.dispatcher {
            if let Some(max_conn) = dispatcher.max_concurrent_connections {
                config.dispatcher.max_concurrent_connections = max_conn;
            }
            if let Some(timeout_ms) = dispatcher.connection_timeout_ms {
                config.dispatcher.connection_timeout = Duration::from_millis(timeout_ms);
            }
            if let Some(enforce_session) = dispatcher.enforce_active_session {
                config.dispatcher.enforce_active_session = enforce_session;
            }
            if let Some(sessions_dir) = dispatcher.logind_sessions_dir {
                config.dispatcher.logind_sessions_dir = sessions_dir;
            }
        }

        if let Some(pipe) = file.pipeline {
            if let Some(camera_device) = pipe.camera_device {
                // GitHub #318: no path can hold a NUL byte, and `v4l` would panic on one;
                // the key is refused at load time (the value is never echoed).
                if camera_device.as_os_str().as_bytes().contains(&0) {
                    return Err(DaemonError::Config(
                        "[pipeline] camera_device must not contain a NUL byte".into(),
                    ));
                }
                // Shared sentinel vocabulary with soos-enroll / soos-gui (GitHub #152):
                // "", "auto" and "default" keep the auto-detection sentinel.
                if !soos_camera_v4l::is_auto_camera_device(&camera_device) {
                    config.pipeline.camera.device_path = camera_device;
                }
            }
            if let Some(warmup_frames) = pipe.warmup_frames {
                config.pipeline.camera.warmup_frames = warmup_frames;
            }
            let configured = pipe
                .sensor_preference
                .as_deref()
                .and_then(soos_camera_v4l::parse_sensor_preference);
            if pipe.sensor_preference.is_some() && configured.is_none() {
                // Kept non-fatal (documented behaviour) but reported (GitHub #315): the
                // warning names the key, never the value.
                config.warnings.push(
                    "[pipeline] sensor_preference is not recognized and is ignored; its default \
                     (colour cameras only) applies"
                        .to_string(),
                );
            }
            // Colour cameras only (ADR 2026-12-26): infrared needs a developer build and the
            // opt-in; the camera choice and the picture check always change together.
            let allow_infrared = pipe.allow_infrared.unwrap_or(false);
            let preference = soos_camera_v4l::applied_sensor_preference(configured, allow_infrared);
            config.pipeline.camera.sensor_preference = preference;
            config.pipeline.vision.allow_monochrome = preference.allows_infrared();
            if preference.allows_infrared() {
                config.warnings.push(
                    "[pipeline] allow_infrared = true: soos-daemon may use an infrared camera, \
                     whose protection against photos is not proven; for development only"
                        .to_string(),
                );
            } else if let Some(ignored) =
                soos_camera_v4l::ignored_infrared_settings(configured, allow_infrared)
            {
                config.warnings.push(ignored.to_string());
            }
            if let Some(allow) = pipe.allow_virtual_camera {
                // GitHub #318: opt-in to open a virtual or output-capable V4L2 node
                // (ADR 2026-10-02 "Virtual V4L2 Nodes Are Never Biometric Cameras"). It
                // weakens the camera trust boundary, so the startup log says so.
                config.pipeline.camera.allow_virtual_device = allow;
                if allow {
                    config.warnings.push(
                        "[pipeline] allow_virtual_camera = true: soos-daemon may open a virtual \
                         or output-capable V4L2 node (v4l2loopback, vivid, ...) whose frames \
                         any local writer can inject; use it only for testing"
                            .to_string(),
                    );
                }
            }
            if let Some(idle_secs) = pipe.idle_timeout_secs {
                config.pipeline.camera.idle_timeout = Duration::from_secs(idle_secs);
            }
            if let Some(use_mock) = pipe.use_mock_camera {
                config.pipeline.use_mock_camera = use_mock;
            }
            if let Some(models_dir) = pipe.models_dir {
                config.pipeline.models_dir = models_dir;
            }
            if let Some(biometrics_dir) = pipe.biometrics_dir {
                config.pipeline.biometrics_dir = biometrics_dir;
            }
            if let Some(master_key_path) = pipe.master_key_path {
                config.pipeline.master_key_path = master_key_path;
            }
            if let Some(threads) = pipe.inference_intra_threads {
                let max = soos_inference_ort::MAX_INTRA_THREADS;
                if !(1..=max).contains(&threads) {
                    return Err(DaemonError::Config(format!(
                        "Invalid [pipeline] inference_intra_threads = {threads}: expected 1..={max}"
                    )));
                }
                config.pipeline.inference_intra_threads = threads;
            }

            if let Some(ev) = pipe.evidence {
                if let Some(enabled) = ev.enabled {
                    config.pipeline.evidence.enabled = enabled;
                }
                if let Some(base_dir) = ev.base_dir {
                    config.pipeline.evidence.base_dir = base_dir;
                }
                if let Some(key_path) = ev.key_path {
                    config.pipeline.evidence.key_path = key_path;
                }
                if let Some(retention_days) = ev.retention_days {
                    config.pipeline.evidence.retention_days = retention_days;
                }
                if let Some(daily_cap) = ev.daily_cap_per_uid {
                    config.pipeline.evidence.daily_cap_per_uid = daily_cap;
                }
                if let Some(daily_cap_total) = ev.daily_cap_total {
                    config.pipeline.evidence_daily_cap_total = daily_cap_total;
                }
            }

            if let Some(th) = pipe.thresholds {
                // Operator-editable thresholds are validated and floored (GitHub #170,
                // PAD-04): `pad_threshold = 0` would otherwise disable anti-spoofing silently.
                // The merge and the floor are those `soos-enroll` applies (GitHub #525).
                let validated = th
                    .keys
                    .apply_with_security_floor(config.pipeline.thresholds)
                    .map_err(|e| {
                        DaemonError::Config(format!("Invalid [pipeline.thresholds]: {e}"))
                    })?;
                config.pipeline.thresholds = validated;
                config.pipeline.vision.match_threshold = validated.match_threshold();
                config.pipeline.vision.pad_threshold = validated.pad_threshold();
            }

            if let Some(rl) = pipe.rate_limit {
                if let Some(max_att) = rl.max_attempts {
                    config.pipeline.rate_limit.max_attempts = max_att;
                }
                if let Some(secs) = rl.window_duration_secs {
                    config.pipeline.rate_limit.window_duration_ns =
                        secs.saturating_mul(1_000_000_000);
                }
                if let Some(max_uids) = rl.max_tracked_uids {
                    config.pipeline.rate_limit.max_tracked_uids = max_uids;
                }
            }

            if let Some(fb) = pipe.face_backoff {
                if let Some(free_vetoes) = fb.free_vetoes {
                    config.pipeline.face_backoff.free_vetoes = free_vetoes;
                }
                if let Some(secs) = fb.base_cooldown_secs {
                    config.pipeline.face_backoff.base_cooldown_ns =
                        secs.saturating_mul(1_000_000_000);
                }
                if let Some(secs) = fb.max_cooldown_secs {
                    config.pipeline.face_backoff.max_cooldown_ns =
                        secs.saturating_mul(1_000_000_000);
                }
                if let Some(secs) = fb.decay_secs {
                    config.pipeline.face_backoff.decay_ns = secs.saturating_mul(1_000_000_000);
                }
                if let Some(max_uids) = fb.max_tracked_uids {
                    config.pipeline.face_backoff.max_tracked_uids = max_uids;
                }
                if let Some(vetoes) = fb.password_required_vetoes {
                    config.pipeline.face_backoff_password_required_vetoes = vetoes;
                }
            }
        }

        if let Some(camera) = file.camera {
            for key in soos_camera_v4l::ir_emitter_config::ignored_camera_keys(&camera) {
                config.warnings.push(format!(
                    "[camera] {key} is not recognized and is ignored (only [camera.ir_emitter] \
                     is read from [camera])"
                ));
            }
            let settings = soos_camera_v4l::ir_emitter_config::parse_camera_table(&camera)
                .map_err(|e| DaemonError::Config(format!("Invalid [camera] section: {e}")))?;
            if settings.mode == soos_camera_v4l::IrEmitterMode::Auto {
                config.warnings.push(
                    "[camera.ir_emitter] mode = \"auto\" is validated but not acted upon: this \
                     soos-daemon version never drives the IR emitter"
                        .to_string(),
                );
            }
            config.pipeline.ir_emitter = settings;
        }

        if let Some(preview) = file.preview {
            if let Some(enabled) = preview.enabled {
                config.preview.enabled = enabled;
            }
            if let Some(uids) = preview.allowed_uids {
                config.preview.allowed_uids = uids;
            }
            if let Some(max_per_sec) = preview.max_requests_per_sec {
                config.preview.max_requests_per_sec = max_per_sec;
            }
            if let Some(remote_view) = preview.remote_view {
                config.preview.remote_view = remote_view;
            }
        }
        config.preview.validate()?;

        if let Some(limits) = file.peer_limits {
            let target = &mut config.peer_limits;
            if let Some(v) = limits.max_connections_per_uid {
                target.max_connections_per_uid = v;
            }
            if let Some(v) = limits.reserved_root_connections {
                target.reserved_root_connections = v;
            }
            if let Some(v) = limits.max_requests_per_connection {
                target.max_requests_per_connection = v;
            }
            if let Some(v) = limits.max_connection_lifetime_ms {
                target.max_connection_lifetime = Duration::from_millis(v);
            }
            if let Some(v) = limits.max_events_per_window {
                target.max_events_per_window = v;
            }
            if let Some(v) = limits.event_window_ms {
                target.event_window = Duration::from_millis(v);
            }
        }
        config
            .peer_limits
            .validate(config.dispatcher.max_concurrent_connections)?;

        if let Some(presence) = file.presence {
            config.presence_attention = presence_attention_from_file(&presence)?;
            config.presence_intent = presence_intent_from_file(&presence)?;
            config.presence_absence_lock = presence_absence_lock_from_file(&presence)?;
            config.presence_sonar = presence_sonar_from_file(&presence)?;
            if let Some(enabled) = presence.enabled {
                config.presence.enabled = enabled;
            }
            if let Some(ms) = presence.scan_interval_ms {
                config.presence.scan_interval = Duration::from_millis(ms);
            }
            if let Some(ms) = presence.lock_grace_ms {
                config.presence.lock_grace = Duration::from_millis(ms);
            }
            if let Some(ratio) = presence.min_face_ratio {
                config.presence_face_distance.min_face_ratio = ratio;
            }
        }

        if let Some(auth) = file.auth {
            if let Some(raw) = auth.elevation {
                match parse_elevation_policy(&raw) {
                    Some(policy) => config.auth.elevation = policy,
                    None => {
                        return Err(DaemonError::Config(
                            "[auth] elevation must be \"allow\" or \"deny\"".into(),
                        ))
                    }
                }
            }
            if let Some(extra) = auth.extra_face_services {
                use soos_protocol::service::{
                    is_valid_extra_face_service, MAX_EXTRA_FACE_SERVICES,
                };
                if extra.len() > MAX_EXTRA_FACE_SERVICES
                    || !extra.iter().all(|s| is_valid_extra_face_service(s))
                {
                    return Err(DaemonError::Config(format!(
                        "[auth] extra_face_services must hold at most {MAX_EXTRA_FACE_SERVICES} PAM \
                         service names (letters, digits, '.', '_', '-'), and never sudo, su, \
                         runuser, polkit-1, doas or please"
                    )));
                }
                config.auth.extra_face_services = extra;
            }
        }

        if let Some(lost_mode) = file.lost_mode {
            if let Some(raw) = lost_mode.auto_arm_after_hours {
                config.lost_mode.auto_arm_after = parse_auto_arm_after(&raw)?;
            }
            if let Some(raw) = lost_mode.lock_screen_sign {
                config.lost_mode.lock_screen_sign = raw.as_bool().ok_or_else(|| {
                    DaemonError::Config(
                        "[lost_mode] lock_screen_sign must be true or false".to_string(),
                    )
                })?;
            }
            if let Some(raw) = lost_mode.lock_screen_contact {
                config.lost_mode.lock_screen_contact = raw
                    .as_str()
                    .filter(|text| soos_protocol::types::lost_mode_contact_is_valid(text))
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        DaemonError::Config(
                            "[lost_mode] lock_screen_contact must be a string of at most 64 \
                             printable characters (letters, digits and common signs; no \
                             control, invisible, bidirectional or markup character such as < > &)"
                                .to_string(),
                        )
                    })?;
            }
        }

        if let Some(proximity) = file.proximity {
            apply_proximity(proximity, &mut config.proximity)?;
        }

        if let Some(hwkey) = file.hwkey {
            if let Some(mode) = hwkey.mode {
                config.hwkey.mode = soos_hwkey::KeyMode::parse(&mode).ok_or_else(|| {
                    DaemonError::Config(
                        "[hwkey] mode must be one of off, key_only, key_and_face, fallback"
                            .to_owned(),
                    )
                })?;
            }
            if let Some(on) = hwkey.lock_on_removal {
                config.hwkey.lock_on_removal = on;
            }
            if let Some(on) = hwkey.plain_stick {
                config.hwkey.plain_stick = on;
            }
            // A plain stick can be copied: it is accepted only together with the face, so any
            // other mode with it is refused at startup rather than silently changed.
            if config.hwkey.plain_stick && config.hwkey.mode != soos_hwkey::KeyMode::KeyAndFace {
                return Err(DaemonError::Config(
                    "[hwkey] plain_stick = true needs mode = \"key_and_face\" (a plain stick is \
                     accepted only together with the face)"
                        .to_owned(),
                ));
            }
        }

        config.validate()?;
        let presence_warnings = config.presence_rate_limit_warnings();
        config.warnings.extend(presence_warnings);
        let rate_limit_warnings = config.rate_limit_ceiling_warnings();
        config.warnings.extend(rate_limit_warnings);
        // GitHub #540: a disabled local-session policy is never silent. (The simulated camera
        // is reported by the pipeline at startup instead: `--check-config` keeps calling a
        // mock-camera file valid without warnings, contract DCC4.)
        if !config.dispatcher.enforce_active_session {
            config.warnings.push(
                "[dispatcher] enforce_active_session = false: the local-session policy is \
                 disabled, so remote and SSH peers reach the face path (test harnesses only)"
                    .to_string(),
            );
        }
        config.warnings.extend(unknown_key_warnings(content));

        Ok(config)
    }

    /// Loads and parses configuration from a specific file path.
    ///
    /// The file is read with the bounded regular-file reader shared with the daemon clients
    /// (`soos_camera_v4l::daemon_config::read_daemon_config_text`, GitHub #315): the path is
    /// pinned with `O_PATH`, a FIFO, a device node or any other non-regular file is refused
    /// without being opened for reading, and a file above
    /// [`soos_camera_v4l::daemon_config::MAX_DAEMON_CONFIG_BYTES`] (1 MiB) is refused before
    /// parsing.
    ///
    /// # Errors
    ///
    /// Returns [`DaemonError::Config`] when the file is missing, not a regular file,
    /// unreadable, too large, not UTF-8, or does not parse and validate.
    pub fn load_from_path<P: AsRef<Path>>(path: P) -> Result<Self, DaemonError> {
        let path = path.as_ref();
        let content = soos_camera_v4l::daemon_config::read_daemon_config_text(path)
            .map_err(|e| config_read_error(path, &e))?;
        Self::from_toml_str(&content)
    }

    /// Loads configuration from the specified optional path, falling back to
    /// [`DEFAULT_CONFIG_PATH`] if present on disk, or [`DaemonConfig::runtime_default`].
    pub fn load_or_default(path_opt: Option<&Path>) -> Result<Self, DaemonError> {
        Self::load_or_default_with_system_path(path_opt, Path::new(DEFAULT_CONFIG_PATH))
    }

    /// [`DaemonConfig::load_or_default`] with an injectable system configuration path.
    ///
    /// An explicit `path_opt` is always read (a missing file is an error). Otherwise
    /// `system_path` is read, and [`DaemonConfig::runtime_default`] is returned only when it
    /// does not exist. There is no check-then-open (GitHub #315): the single bounded open
    /// decides, so any other failure (a directory, a FIFO, a device node, an unreadable or
    /// oversized file) is a startup error instead of a silent fall back to the defaults.
    pub fn load_or_default_with_system_path(
        path_opt: Option<&Path>,
        system_path: &Path,
    ) -> Result<Self, DaemonError> {
        Self::load_classified(path_opt, system_path)
            .map(|(config, _origin)| config)
            .map_err(ConfigLoadFailure::into_error)
    }

    /// The loader of [`DaemonConfig::load_or_default_with_system_path`], reporting where the
    /// configuration came from and the class of a refusal (GitHub #441).
    ///
    /// The daemon start and `soos-daemon --check-config` both go through this function, so they
    /// accept and refuse exactly the same files with the same error text: an explicit
    /// `path_opt` is always read; otherwise `system_path` is read and only a missing file means
    /// [`DaemonConfig::runtime_default`].
    ///
    /// # Errors
    ///
    /// [`ConfigLoadFailure::Unavailable`] when the file is missing, not a regular file or
    /// unreadable; [`ConfigLoadFailure::Invalid`] when it is too large, not UTF-8, or does not
    /// parse and validate.
    pub fn load_classified(
        path_opt: Option<&Path>,
        system_path: &Path,
    ) -> Result<(Self, ConfigOrigin), ConfigLoadFailure> {
        let path = path_opt.unwrap_or(system_path);
        let content = match soos_camera_v4l::daemon_config::read_daemon_config_text(path) {
            Ok(content) => content,
            Err(soos_camera_v4l::daemon_config::DaemonConfigError::NotFound)
                if path_opt.is_none() =>
            {
                return Ok((
                    Self::runtime_default(),
                    ConfigOrigin::RuntimeDefault(system_path.to_path_buf()),
                ));
            }
            Err(err) => return Err(ConfigLoadFailure::from_read_error(path, &err)),
        };
        let config = Self::from_toml_str(&content).map_err(ConfigLoadFailure::Invalid)?;
        Ok((config, ConfigOrigin::File(path.to_path_buf())))
    }
}
