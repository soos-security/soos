//! Configuration of `soos-remote` (architect spec §2.3).
//!
//! The file is small TOML (`deny_unknown_fields`), read through a bounded, non-blocking
//! descriptor and validated fail-closed: an empty allowlist, an out-of-range polling
//! interval or an unusable socket path refuses to start (same rule as the daemon's
//! fail-closed `daemon.toml` validation), never a clamped or defaulted value.

use std::ffi::OsStr;
use std::fmt;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use nix::errno::Errno;
use nix::fcntl::OFlag;
use serde::Deserialize;

use crate::credentials::device_bound::DeviceBoundPolicy;
use crate::identity::is_valid_host_name;
use crate::{
    ALERTS_ACK_FILE_NAME, CREDENTIALS_FILE_NAME, MAX_ALLOWED_HOSTS, MAX_ALLOWED_LOGINS,
    MAX_CONFIG_BYTES, MAX_CREDENTIALS_PATH_LEN, MAX_LOCK_SCREEN_PROGRAMS, MAX_LOGIN_LEN,
    MAX_POLL_INTERVAL_MS, MAX_SOCKET_PATH_LEN, MAX_VAPID_SUBJECT_LEN, MIN_POLL_INTERVAL_MS,
    NETWORK_STORE_FILE_NAME, PASSKEY_BASELINE_FILE_NAME, PUSH_STORE_FILE_NAME, SOCKET_DIR_NAME,
    SOCKET_FILE_NAME, TS_NET_SUFFIX,
};
use crate::{
    ANDROID_CERT_FINGERPRINT_LEN, ASSET_LINKS_RELATION, MAX_ANDROID_CERT_FINGERPRINTS,
    MAX_ANDROID_PACKAGE_LEN,
};
use crate::{
    CAMERA_FULL_WIDTH, CAMERA_HALF_WIDTH, DEFAULT_CAMERA_FPS, DEFAULT_CAMERA_MAX_VIEW_S,
    DEFAULT_CAMERA_QUALITY, MAX_CAMERA_FPS, MAX_CAMERA_MAX_VIEW_S, MAX_CAMERA_QUALITY,
    MIN_CAMERA_FPS, MIN_CAMERA_MAX_VIEW_S, MIN_CAMERA_QUALITY,
};
use soos_push_protocol::{PUSH_SOCKET_DIR_NAME, PUSH_SOCKET_FILE_NAME};

/// Validated Tailscale login (`Tailscale-User-Login` value), stored ASCII-lowercased.
#[derive(Clone, PartialEq, Eq)]
pub struct TailscaleLogin(String);

impl TailscaleLogin {
    /// `None` unless 1..=`MAX_LOGIN_LEN` bytes, printable ASCII (0x21..=0x7E), no `,` `;` `"`.
    /// Idempotent on its own output.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.is_empty() || raw.len() > MAX_LOGIN_LEN {
            return None;
        }
        let printable = raw
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b',' && b != b';' && b != b'"');
        printable.then(|| Self(raw.to_ascii_lowercase()))
    }

    /// The lowercased login.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The login is an identity: it never reaches a log, an error context or a test
/// diagnostic through `Debug` (RC-5).
impl fmt::Debug for TailscaleLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TailscaleLogin(<redacted>)")
    }
}

/// Validated service configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteConfig {
    /// 1..=`MAX_ALLOWED_LOGINS` entries, duplicates removed (after lowercasing), order kept.
    pub allowed_logins: Vec<TailscaleLogin>,
    /// Absolute path, at most `MAX_SOCKET_PATH_LEN` bytes, parent directory named by it.
    pub socket_path: PathBuf,
    /// `MIN_POLL_INTERVAL_MS..=MAX_POLL_INTERVAL_MS`.
    pub poll_interval_ms: u64,
    /// 0..=`MAX_ALLOWED_HOSTS` lowercased DNS names; empty = any `*.ts.net` name. An absent
    /// key defaults to `[rp_id]` when `rp_id` is set (GitHub #597 RCFG-02); an explicit list,
    /// empty included, is kept as written.
    pub allowed_hosts: Vec<String>,
    /// `POST /api/unlock` enabled (ADR 2026-10-06); `false` unless the file says `true`.
    pub allow_unlock: bool,
    /// Passkey and Funnel settings (ADR 2026-10-06 "Tailscale Funnel Access and In-House
    /// Passkey Authentication for `soos-remote`").
    pub auth: AuthConfig,
    /// Failed-password alert settings (ADR 2026-10-06 "Failed-Password Alerts in
    /// `soos-remote` From the System Journal").
    pub alerts: AlertsConfig,
    /// Web Push settings (ADR 2026-10-06 "Web Push Notifications for Failed-Password Alerts
    /// Through a Separate Sender Unit").
    pub push: PushConfig,
    /// Live camera view settings (ADR 2026-10-07 "Live Camera View in `soos-remote` Through
    /// the Daemon Preview Channel").
    pub camera: CameraConfig,
    /// Battery level settings (ADR 2026-10-07 "Live Battery Level in `soos-remote`").
    pub battery: BatteryConfig,
    /// Offline history and back-online push settings (ADR 2026-10-13 "Offline History and
    /// Back-Online Push Notifications in `soos-remote`").
    pub offline: OfflineConfig,
    /// Find-my-PC ring settings (GitHub #678); `Default` = off.
    pub ring: RingConfig,
    /// Intruder alarm settings (GitHub #743); `Default` = off, threshold 3.
    pub intruder: IntruderConfig,
}

/// Intruder alarm settings (GitHub #743, spec §1b.3); `Default` = off, threshold 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IntruderConfig {
    /// `intruder_alarm`; default `false`; requires `password_alerts` and `ring`.
    pub enabled: bool,
    /// `intruder_alarm_threshold` in `1..=10`; default 3.
    pub threshold: soos_intruder::Threshold,
}

/// Offline history and back-online push settings; `Default` = off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OfflineConfig {
    /// `offline_alerts`; default `false`; requires `push_notifications = true`.
    pub enabled: bool,
}

/// Output width of the live view (defined in `soos-preview-jpeg`, GitHub #671 PR 2).
pub use soos_preview_jpeg::CameraWidth;

/// Find-my-PC ring settings; `Default` = off (GitHub #678).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RingConfig {
    /// `ring`; default `false`; requires `rp_id`.
    pub enabled: bool,
}

/// Live camera view settings; `Default` = off with the default bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraConfig {
    /// `camera_view`; default `false`.
    pub enabled: bool,
    /// `camera_view_funnel`; default `false` (tailnet only).
    pub funnel: bool,
    /// `camera_max_view_s` in `MIN_CAMERA_MAX_VIEW_S..=MAX_CAMERA_MAX_VIEW_S`, default 120.
    pub max_view_s: u32,
    /// `camera_fps` in `MIN_CAMERA_FPS..=MAX_CAMERA_FPS`, default 5.
    pub fps: u32,
    /// `camera_width` in {320, 640}, default 640.
    pub width: CameraWidth,
    /// `camera_quality` in `MIN_CAMERA_QUALITY..=MAX_CAMERA_QUALITY`, default 70.
    pub quality: u8,
}

impl Default for CameraConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            funnel: false,
            max_view_s: DEFAULT_CAMERA_MAX_VIEW_S,
            fps: DEFAULT_CAMERA_FPS,
            width: CameraWidth::Full,
            quality: DEFAULT_CAMERA_QUALITY,
        }
    }
}

/// Battery level settings; `Default` = on (ADR 2026-10-07 item (4)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryConfig {
    /// `battery_status`; default `true`.
    pub enabled: bool,
}

impl Default for BatteryConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

// What a push notification shows on the phone's lock screen: defined once in
// `soos-push-core` (GitHub #671), re-exported at its former path.
pub use soos_push_core::push::PushPreviews;

/// Web Push settings; `Default` = off.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PushConfig {
    /// `push_notifications`; default `false`.
    pub enabled: bool,
    /// `vapid_subject`; `None` → `https://<rp_id>` at resolution time.
    pub vapid_subject: Option<String>,
    /// `push_socket_path`; resolved to `$XDG_RUNTIME_DIR/soos-push/push.sock` when push is
    /// enabled and the key is absent. That derived value only marks "no explicit path": the
    /// transport then uses the system socket alone (`push::push_socket_candidates`, GitHub
    /// #752).
    pub socket_path: Option<PathBuf>,
    /// `push_previews`: `detailed` (default) or `generic`.
    pub previews: PushPreviews,
}

/// Built-in lock-screen programs when `lock_screen_programs` is absent.
pub const DEFAULT_LOCK_SCREEN_PROGRAMS: [&str; 4] = [
    "/usr/bin/swaylock",
    "/usr/bin/hyprlock",
    "/usr/bin/gtklock",
    "/usr/bin/waylock",
];

/// Longest `lock_screen_programs` entry (bytes).
const MAX_LOCK_SCREEN_PROGRAM_LEN: usize = 4096;

/// Password-alert settings; `Default` = off, built-in lock-screen programs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertsConfig {
    /// `password_alerts`; default `false`.
    pub enabled: bool,
    /// `lock_screen_programs`: 0..=`MAX_LOCK_SCREEN_PROGRAMS` absolute paths, duplicates
    /// removed, order kept.
    pub lock_screen_programs: Vec<String>,
}

impl Default for AlertsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            lock_screen_programs: DEFAULT_LOCK_SCREEN_PROGRAMS
                .iter()
                .map(|path| (*path).to_string())
                .collect(),
        }
    }
}

/// Passkey and Funnel settings; `Default` = everything off.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuthConfig {
    /// WebAuthn RP ID = the full node host; `None` disables passkeys.
    pub rp_id: Option<String>,
    /// Accept `Tailscale-Funnel-Request: ?1` requests; requires `rp_id`.
    pub allow_funnel: bool,
    /// Explicit credential store path.
    pub credentials_path: Option<PathBuf>,
}

/// Configuration failure; every variant exits with `EXIT_CONFIG`.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    /// The configuration file does not exist.
    #[error("configuration file not found")]
    NotFound,
    /// The configuration file exists but cannot be read.
    #[error("configuration file unreadable")]
    Unreadable,
    /// The configuration file is a symbolic link, is not owned by the service uid or is
    /// group/world-writable, or its directory is not owned by that uid or is
    /// group/world-writable (GitHub #598, review finding RCFG-03).
    #[error(
        "configuration file is a symbolic link, or it or its directory is not owned by the \
         service user or is group/world-writable"
    )]
    Insecure,
    /// The configuration file exceeds `MAX_CONFIG_BYTES`.
    #[error("configuration file larger than {max} bytes")]
    TooLarge {
        /// `MAX_CONFIG_BYTES`.
        max: usize,
    },
    /// Not valid TOML for this crate (unknown fields included).
    #[error("configuration is not valid TOML for soos-remote")]
    Syntax,
    /// `allowed_logins` missing or empty.
    #[error("allowed_logins is empty")]
    NoAllowedLogins,
    /// More than `MAX_ALLOWED_LOGINS` logins.
    #[error("too many allowed_logins (max {max})")]
    TooManyLogins {
        /// `MAX_ALLOWED_LOGINS`.
        max: usize,
    },
    /// A login failed `TailscaleLogin::parse`.
    #[error("invalid login at index {index}")]
    InvalidLogin {
        /// Index in the file order.
        index: usize,
    },
    /// `poll_interval_ms` outside the accepted range.
    #[error("poll_interval_ms out of range")]
    PollIntervalOutOfRange,
    /// Relative, trailing-slash, parentless or oversize socket path.
    #[error("socket_path must be absolute and at most {max} bytes")]
    InvalidSocketPath {
        /// `MAX_SOCKET_PATH_LEN`.
        max: usize,
    },
    /// `XDG_RUNTIME_DIR` unset, empty or relative while `socket_path` is absent.
    #[error("XDG_RUNTIME_DIR is not set or not absolute")]
    NoRuntimeDir,
    /// No usable default configuration path.
    #[error("no configuration path: neither --config, XDG_CONFIG_HOME nor HOME is usable")]
    NoConfigPath,
    /// More than `MAX_ALLOWED_HOSTS` hosts.
    #[error("too many allowed_hosts (max {max})")]
    TooManyHosts {
        /// `MAX_ALLOWED_HOSTS`.
        max: usize,
    },
    /// A host is not a valid DNS name.
    #[error("invalid host at index {index}")]
    InvalidHost {
        /// Index in the file order.
        index: usize,
    },
    /// The real or effective uid is 0.
    #[error("soos-remote must not run as root")]
    RunningAsRoot,
    /// `rp_id` is not the full node host name.
    #[error("rp_id must be the full node host name")]
    InvalidRpId,
    /// `allow_funnel = true` without `rp_id`.
    #[error("allow_funnel requires rp_id")]
    FunnelNeedsRpId,
    /// More than `MAX_LOCK_SCREEN_PROGRAMS` lock-screen programs.
    #[error("too many lock_screen_programs (max {max})")]
    TooManyLockScreenPrograms {
        /// `MAX_LOCK_SCREEN_PROGRAMS`.
        max: usize,
    },
    /// A lock-screen program path is not acceptable (the path is never echoed).
    #[error("invalid lock_screen_programs entry at index {index}")]
    InvalidLockScreenProgram {
        /// Index in the file order.
        index: usize,
    },
    /// Relative, trailing-slash, parentless or oversize `credentials_path`.
    #[error("credentials_path must be absolute and at most {max} bytes")]
    InvalidCredentialsPath {
        /// `MAX_CREDENTIALS_PATH_LEN`.
        max: usize,
    },
    /// `push_notifications = true` without `password_alerts = true`.
    #[error("push_notifications requires password_alerts")]
    PushRequiresAlerts,
    /// `push_notifications = true` without `rp_id`.
    #[error("push_notifications requires rp_id")]
    PushRequiresRpId,
    /// `vapid_subject` is not an acceptable subject (the value is never echoed).
    #[error("vapid_subject must be a deliverable contact address or site")]
    InvalidVapidSubject,
    /// Relative, trailing-slash, parentless or oversize `push_socket_path`.
    #[error("push_socket_path must be absolute and at most {max} bytes")]
    InvalidPushSocketPath {
        /// `MAX_SOCKET_PATH_LEN`.
        max: usize,
    },
    /// `push_previews` is neither `detailed` nor `generic`.
    #[error("push_previews must be detailed or generic")]
    InvalidPushPreviews,
    /// `ring = true` without `rp_id` (GitHub #678).
    #[error("ring requires rp_id")]
    RingRequiresRpId,
    /// `locate` is neither `off` nor `on_request` (GitHub #679; the value is never echoed).
    #[error("locate must be off or on_request")]
    InvalidLocate,
    /// `locate = "on_request"` without `rp_id` (GitHub #679).
    #[error("locate requires rp_id")]
    LocateRequiresRpId,
    /// A `device_bound_actions` entry that is unknown or repeated (GitHub #354; never echoed).
    #[error(
        "invalid device_bound_actions entry at index {index} (expected \"unlock\" or \"camera\", once each)"
    )]
    InvalidDeviceBoundAction {
        /// Index in the file order.
        index: usize,
    },
    /// `locate_funnel = true` while `locate` is not `on_request` (GitHub #679).
    #[error("locate_funnel requires locate = on_request")]
    LocateFunnelRequiresLocate,
    /// `locate_funnel = true` without `allow_funnel = true` (GitHub #679).
    #[error("locate_funnel requires allow_funnel")]
    LocateFunnelRequiresAllowFunnel,
    /// `intruder_alarm = true` while `password_alerts` is not `true` (GitHub #743).
    #[error("intruder_alarm requires password_alerts")]
    IntruderAlarmRequiresPasswordAlerts,
    /// `intruder_alarm = true` while `ring` is not `true` (GitHub #743).
    #[error("intruder_alarm requires ring")]
    IntruderAlarmRequiresRing,
    /// `intruder_alarm_threshold` outside `1..=10` (GitHub #743).
    #[error("intruder_alarm_threshold out of range (1..=10)")]
    IntruderThreshold,
    /// `camera_view = true` without `rp_id`.
    #[error("camera_view requires rp_id")]
    CameraRequiresRpId,
    /// `camera_view_funnel = true` while `camera_view` is not `true`.
    #[error("camera_view_funnel requires camera_view")]
    CameraFunnelRequiresCameraView,
    /// `camera_view_funnel = true` without `allow_funnel = true`.
    #[error("camera_view_funnel requires allow_funnel")]
    CameraFunnelRequiresFunnel,
    /// `camera_max_view_s` outside the accepted range (the value is never echoed).
    #[error("camera_max_view_s out of range")]
    CameraMaxViewOutOfRange,
    /// `camera_fps` outside the accepted range (the value is never echoed).
    #[error("camera_fps out of range")]
    CameraFpsOutOfRange,
    /// `camera_width` is neither 320 nor 640 (the value is never echoed).
    #[error("camera_width must be 320 or 640")]
    InvalidCameraWidth,
    /// `camera_quality` outside the accepted range (the value is never echoed).
    #[error("camera_quality out of range")]
    CameraQualityOutOfRange,
    /// `offline_alerts = true` without `push_notifications = true`.
    #[error("offline_alerts requires push_notifications")]
    OfflineRequiresPush,
    /// `[android] package` absent or not a valid application id (never echoed).
    #[error("[android] package is not a valid application id")]
    InvalidAndroidPackage,
    /// `[android] sha256_cert_fingerprints` absent, empty or too long.
    #[error("[android] sha256_cert_fingerprints needs 1 to {max} entries")]
    AndroidFingerprintCount {
        /// `MAX_ANDROID_CERT_FINGERPRINTS`.
        max: usize,
    },
    /// A certificate digest is not `AA:BB:..` upper-case hex, or repeats an earlier one
    /// (never echoed).
    #[error("[android] invalid sha256_cert_fingerprints entry at index {index}")]
    InvalidAndroidFingerprint {
        /// Index in the file order.
        index: usize,
    },
}

/// The Android app named by the Digital Asset Links statement: the built-in app
/// ([`AndroidAppConfig::built_in`]) or the optional `[android]` override for a self-built APK
/// (ADR 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install"). Public
/// data, but nothing of it is ever logged: `Debug` is redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct AndroidAppConfig {
    package: String,
    cert_fingerprints: Vec<[u8; 32]>,
}

impl fmt::Debug for AndroidAppConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AndroidAppConfig(<redacted>)")
    }
}

impl AndroidAppConfig {
    /// The built-in app: [`ANDROID_APP_PACKAGE`] signed with
    /// [`BUILT_IN_ANDROID_CERT_FINGERPRINT`] (ADR 2026-12-11), used when `remote.toml` has no
    /// `[android]` override.
    #[must_use]
    pub fn built_in() -> Self {
        Self {
            package: crate::ANDROID_APP_PACKAGE.to_string(),
            cert_fingerprints: vec![crate::BUILT_IN_ANDROID_CERT_FINGERPRINT],
        }
    }

    /// The application id, verbatim.
    #[must_use]
    pub fn package(&self) -> &str {
        &self.package
    }

    /// 1..=`MAX_ANDROID_CERT_FINGERPRINTS` distinct SHA-256 signing-certificate digests,
    /// file order.
    #[must_use]
    pub fn cert_fingerprints(&self) -> &[[u8; 32]] {
        &self.cert_fingerprints
    }

    /// The Digital Asset Links body: one `ASSET_LINKS_RELATION` statement, at most
    /// `MAX_ASSET_LINKS_BYTES`, never empty. Built by formatting, not serialization: the package
    /// is a validated application id (`[A-Za-z0-9_.]`) and the digests are hex, so nothing
    /// needs escaping and there is no failure path.
    #[must_use]
    pub fn asset_links_json(&self) -> Vec<u8> {
        let fingerprints: Vec<String> = self
            .cert_fingerprints
            .iter()
            .map(|digest| {
                let hex: Vec<String> = digest.iter().map(|byte| format!("{byte:02X}")).collect();
                format!("\"{}\"", hex.join(":"))
            })
            .collect();
        format!(
            "[{{\"relation\":[\"{ASSET_LINKS_RELATION}\"],\"target\":{{\"namespace\":\"android_app\",\
             \"package_name\":\"{}\",\"sha256_cert_fingerprints\":[{}]}}}}]",
            self.package,
            fingerprints.join(",")
        )
        .into_bytes()
    }
}

/// What a remote caller may reach besides unlock (security review 2026-11-10, batch 4,
/// GitHub #607 and #595). Read from `remote.toml` by [`parse_config_with_android`] and applied
/// by the service with `ServerState::with_gates`.
///
/// `Default` is the configuration default: lock on both paths, camera view only while the
/// owner's session is locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteGates {
    /// `allow_lock`; default `true`. `false`: `POST /api/lock` answers `403 lock_disabled`.
    pub allow_lock: bool,
    /// `allow_lock_funnel`; default `true`. `false`: `POST /api/lock` over Funnel answers
    /// `403 lock_tailnet_only`.
    pub allow_lock_funnel: bool,
    /// `camera_view_unlocked`; default `false`: a camera view needs the owner's selected
    /// session to be locked (`409 session_unlocked`), and a running view ends when it unlocks.
    pub camera_view_unlocked: bool,
}

impl Default for RemoteGates {
    fn default() -> Self {
        Self {
            allow_lock: true,
            allow_lock_funnel: true,
            camera_view_unlocked: false,
        }
    }
}

impl RemoteGates {
    /// The gates of an embedder that did not apply a configuration (`ServerState::new`):
    /// the behaviour before these keys existed (lock everywhere, camera view at any lock
    /// state). The service binary always replaces them with the configured gates.
    #[must_use]
    pub const fn permissive() -> Self {
        Self {
            allow_lock: true,
            allow_lock_funnel: true,
            camera_view_unlocked: true,
        }
    }
}

/// A validated configuration, its optional `[android]` binding and its remote gates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedConfig {
    /// Every other setting.
    pub remote: RemoteConfig,
    /// `[android]`, when present.
    pub android: Option<AndroidAppConfig>,
    /// `allow_lock`, `allow_lock_funnel` and `camera_view_unlocked`.
    pub gates: RemoteGates,
    /// `locate` (GitHub #679): `off` (default) or `on_request`; needs `rp_id`.
    pub locate: soos_locate::LocateMode,
    /// `locate_funnel` (GitHub #679): default `false`, the locate routes answer Funnel callers
    /// `403 locate_tailnet_only`.
    pub locate_funnel: bool,
    /// `device_bound_actions` (GitHub #354): absent = policy off.
    pub device_bound: DeviceBoundPolicy,
}

/// An Android application id: 1..=`MAX_ANDROID_PACKAGE_LEN` bytes, at least two `.`-separated
/// segments, each starting with an ASCII letter followed by ASCII letters, digits or `_`.
fn valid_android_package(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > MAX_ANDROID_PACKAGE_LEN {
        return false;
    }
    let mut segments = 0usize;
    for segment in raw.split('.') {
        let mut bytes = segment.bytes();
        match bytes.next() {
            Some(first) if first.is_ascii_alphabetic() => {}
            _ => return false,
        }
        if !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return false;
        }
        segments = segments.saturating_add(1);
    }
    segments >= 2
}

/// One `AA:BB:..` digest (exactly `ANDROID_CERT_FINGERPRINT_LEN` bytes, upper-case hex).
fn parse_android_fingerprint(raw: &str) -> Option<[u8; 32]> {
    if raw.len() != ANDROID_CERT_FINGERPRINT_LEN {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, pair) in raw.split(':').enumerate() {
        let slot = out.get_mut(index)?;
        let bytes = pair.as_bytes();
        let [high, low] = bytes else {
            return None;
        };
        *slot = upper_hex(*high)?
            .checked_mul(16)?
            .checked_add(upper_hex(*low)?)?;
    }
    Some(out)
}

/// The value of one upper-case hex digit.
fn upper_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => byte.checked_sub(b'0'),
        b'A'..=b'F' => byte.checked_sub(b'A')?.checked_add(10),
        _ => None,
    }
}

/// The optional `[android]` override of the built-in app (ADR 2026-12-11); check order:
/// package, digest count, each digest (format, then duplicate).
fn android_config(table: FileAndroid) -> Result<AndroidAppConfig, ConfigError> {
    let package = table
        .package
        .filter(|raw| valid_android_package(raw))
        .ok_or(ConfigError::InvalidAndroidPackage)?;
    let raw = table.sha256_cert_fingerprints.unwrap_or_default();
    if raw.is_empty() || raw.len() > MAX_ANDROID_CERT_FINGERPRINTS {
        return Err(ConfigError::AndroidFingerprintCount {
            max: MAX_ANDROID_CERT_FINGERPRINTS,
        });
    }
    let mut cert_fingerprints: Vec<[u8; 32]> = Vec::with_capacity(raw.len());
    for (index, entry) in raw.iter().enumerate() {
        let digest = parse_android_fingerprint(entry)
            .filter(|digest| !cert_fingerprints.contains(digest))
            .ok_or(ConfigError::InvalidAndroidFingerprint { index })?;
        cert_fingerprints.push(digest);
    }
    Ok(AndroidAppConfig {
        package,
        cert_fingerprints,
    })
}

/// Pure. `Err(RunningAsRoot)` when `uid == 0 || euid == 0`.
///
/// # Errors
///
/// [`ConfigError::RunningAsRoot`].
pub fn check_not_root(uid: u32, euid: u32) -> Result<(), ConfigError> {
    if uid == 0 || euid == 0 {
        return Err(ConfigError::RunningAsRoot);
    }
    Ok(())
}

/// On-disk shape of `remote.toml` (every key optional, unknown keys refused).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    allowed_logins: Option<Vec<String>>,
    socket_path: Option<String>,
    poll_interval_ms: Option<u64>,
    allowed_hosts: Option<Vec<String>>,
    allow_unlock: Option<bool>,
    allow_lock: Option<bool>,
    allow_lock_funnel: Option<bool>,
    camera_view_unlocked: Option<bool>,
    rp_id: Option<String>,
    allow_funnel: Option<bool>,
    credentials_path: Option<String>,
    password_alerts: Option<bool>,
    lock_screen_programs: Option<Vec<String>>,
    push_notifications: Option<bool>,
    vapid_subject: Option<String>,
    push_socket_path: Option<String>,
    push_previews: Option<String>,
    camera_view: Option<bool>,
    camera_view_funnel: Option<bool>,
    camera_max_view_s: Option<u32>,
    camera_fps: Option<u32>,
    camera_width: Option<u32>,
    camera_quality: Option<u8>,
    battery_status: Option<bool>,
    offline_alerts: Option<bool>,
    /// Find-my-PC ring (GitHub #678); default `false`, needs `rp_id`.
    ring: Option<bool>,
    /// Intruder alarm (GitHub #743); default `false`, needs `password_alerts` and `ring`.
    intruder_alarm: Option<bool>,
    /// Intruder alarm threshold (GitHub #743); `1..=10`, default 3; a type error is `Syntax`.
    intruder_alarm_threshold: Option<i64>,
    /// Locate the PC on request (GitHub #679); `off` (default) or `on_request`, needs `rp_id`.
    locate: Option<String>,
    /// Locate over Funnel too (GitHub #679); default `false` (tailnet only), needs `locate =
    /// "on_request"` and `allow_funnel = true`, like `camera_view_funnel`.
    locate_funnel: Option<bool>,
    /// Actions that accept only a device-bound credential (GitHub #354): `unlock`, `camera`.
    device_bound_actions: Option<Vec<String>>,
    android: Option<FileAndroid>,
}

/// On-disk shape of the `[android]` table (unknown keys refused).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileAndroid {
    package: Option<String>,
    sha256_cert_fingerprints: Option<Vec<String>>,
}

/// The intruder alarm keys (GitHub #743, spec §1b.3): the threshold range is checked even
/// with the feature off; then `password_alerts`, then `ring`.
fn intruder_config(
    intruder_alarm: Option<bool>,
    threshold: Option<i64>,
    alerts_enabled: bool,
    ring_enabled: bool,
) -> Result<IntruderConfig, ConfigError> {
    let threshold = match threshold {
        None => soos_intruder::Threshold::default_threshold(),
        Some(raw) => u64::try_from(raw)
            .ok()
            .and_then(|value| soos_intruder::Threshold::new(value).ok())
            .ok_or(ConfigError::IntruderThreshold)?,
    };
    let enabled = intruder_alarm.unwrap_or(false);
    if enabled && !alerts_enabled {
        return Err(ConfigError::IntruderAlarmRequiresPasswordAlerts);
    }
    if enabled && !ring_enabled {
        return Err(ConfigError::IntruderAlarmRequiresRing);
    }
    Ok(IntruderConfig { enabled, threshold })
}

/// The six camera keys of the file.
struct CameraKeys {
    camera_view: Option<bool>,
    camera_view_funnel: Option<bool>,
    camera_max_view_s: Option<u32>,
    camera_fps: Option<u32>,
    camera_width: Option<u32>,
    camera_quality: Option<u8>,
}

/// The camera settings of the file (spec §4.1). Absent keys take their default; `0` is out
/// of range (never "unlimited"); range keys are validated even when `camera_view = false`.
/// Check order: rp_id, funnel needs view, funnel needs `allow_funnel`, max view, fps, width,
/// quality.
fn camera_config(
    keys: &CameraKeys,
    rp_id: Option<&str>,
    allow_funnel: bool,
) -> Result<CameraConfig, ConfigError> {
    let enabled = keys.camera_view.unwrap_or(false);
    let funnel = keys.camera_view_funnel.unwrap_or(false);
    if enabled && rp_id.is_none() {
        return Err(ConfigError::CameraRequiresRpId);
    }
    if funnel && !enabled {
        return Err(ConfigError::CameraFunnelRequiresCameraView);
    }
    if funnel && !allow_funnel {
        return Err(ConfigError::CameraFunnelRequiresFunnel);
    }
    let max_view_s = keys.camera_max_view_s.unwrap_or(DEFAULT_CAMERA_MAX_VIEW_S);
    if !(MIN_CAMERA_MAX_VIEW_S..=MAX_CAMERA_MAX_VIEW_S).contains(&max_view_s) {
        return Err(ConfigError::CameraMaxViewOutOfRange);
    }
    let fps = keys.camera_fps.unwrap_or(DEFAULT_CAMERA_FPS);
    if !(MIN_CAMERA_FPS..=MAX_CAMERA_FPS).contains(&fps) {
        return Err(ConfigError::CameraFpsOutOfRange);
    }
    let width = match keys.camera_width {
        None => CameraWidth::Full,
        Some(w) if w == CAMERA_FULL_WIDTH => CameraWidth::Full,
        Some(w) if w == CAMERA_HALF_WIDTH => CameraWidth::Half,
        Some(_) => return Err(ConfigError::InvalidCameraWidth),
    };
    let quality = keys.camera_quality.unwrap_or(DEFAULT_CAMERA_QUALITY);
    if !(MIN_CAMERA_QUALITY..=MAX_CAMERA_QUALITY).contains(&quality) {
        return Err(ConfigError::CameraQualityOutOfRange);
    }
    Ok(CameraConfig {
        enabled,
        funnel,
        max_view_s,
        fps,
        width,
        quality,
    })
}

/// One `lock_screen_programs` entry: absolute, 1..=4096 bytes, no trailing `/`, no `..`
/// component, no control byte, not ending in the kernel's ` (deleted)` suffix.
fn valid_lock_screen_program(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= MAX_LOCK_SCREEN_PROGRAM_LEN
        && raw.starts_with('/')
        && !raw.ends_with('/')
        && !raw.ends_with(crate::journal::EXE_DELETED_SUFFIX)
        && !raw.split('/').any(|component| component == "..")
        && !raw.bytes().any(|b| b < 0x20 || b == 0x7f)
}

/// The alert settings of the file (absent keys: off, built-in lock-screen programs).
fn alerts_config(
    password_alerts: Option<bool>,
    lock_screen_programs: Option<Vec<String>>,
) -> Result<AlertsConfig, ConfigError> {
    let mut alerts = AlertsConfig {
        enabled: password_alerts.unwrap_or(false),
        ..AlertsConfig::default()
    };
    if let Some(list) = lock_screen_programs {
        if list.len() > MAX_LOCK_SCREEN_PROGRAMS {
            return Err(ConfigError::TooManyLockScreenPrograms {
                max: MAX_LOCK_SCREEN_PROGRAMS,
            });
        }
        let mut programs: Vec<String> = Vec::with_capacity(list.len());
        for (index, path) in list.into_iter().enumerate() {
            if !valid_lock_screen_program(&path) {
                return Err(ConfigError::InvalidLockScreenProgram { index });
            }
            if !programs.contains(&path) {
                programs.push(path);
            }
        }
        alerts.lock_screen_programs = programs;
    }
    Ok(alerts)
}

/// Host names a push service refuses as a VAPID subject (research §3.2: Apple answers
/// `403 BadJwtToken`).
const RESERVED_SUBJECT_SUFFIXES: [&str; 7] = [
    ".localhost",
    ".local",
    ".invalid",
    ".test",
    ".example",
    ".internal",
    ".home.arpa",
];

/// A subject host: a valid DNS name with at least one dot, not a reserved name.
fn valid_subject_host(host: &str) -> bool {
    is_valid_host_name(host)
        && host.contains('.')
        && host != "localhost"
        && !RESERVED_SUBJECT_SUFFIXES
            .iter()
            .any(|suffix| host.ends_with(suffix))
}

/// `vapid_subject` (spec §3.2): `mailto:<local>@<domain>` or `https://<host>[/<path>]`,
/// 1..=`MAX_VAPID_SUBJECT_LEN` printable ASCII bytes without space.
fn validate_vapid_subject(raw: &str) -> Result<String, ConfigError> {
    let invalid = ConfigError::InvalidVapidSubject;
    if raw.is_empty()
        || raw.len() > MAX_VAPID_SUBJECT_LEN
        || !raw.bytes().all(|b| (0x21..=0x7e).contains(&b))
    {
        return Err(invalid);
    }
    if let Some(address) = raw.strip_prefix("mailto:") {
        let mut parts = address.split('@');
        let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(invalid);
        };
        let local_ok = !local.is_empty()
            && local.len() <= 64
            && !local.bytes().any(|b| b"<>()[],;:\\\"".contains(&b));
        if local_ok && valid_subject_host(domain) {
            return Ok(raw.to_owned());
        }
        return Err(invalid);
    }
    if let Some(rest) = raw.strip_prefix("https://") {
        let (host, path) = match rest.find('/') {
            Some(slash) => rest.split_at(slash),
            None => (rest, ""),
        };
        if valid_subject_host(host) && !path.contains('?') && !path.contains('#') {
            return Ok(raw.to_owned());
        }
        return Err(invalid);
    }
    Err(invalid)
}

/// `push_previews`: exactly `detailed` or `generic`.
fn parse_push_previews(raw: Option<&str>) -> Result<PushPreviews, ConfigError> {
    match raw {
        None | Some("detailed") => Ok(PushPreviews::Detailed),
        Some("generic") => Ok(PushPreviews::Generic),
        Some(_) => Err(ConfigError::InvalidPushPreviews),
    }
}

/// The four push keys of the file.
struct PushKeys {
    push_notifications: Option<bool>,
    vapid_subject: Option<String>,
    push_socket_path: Option<String>,
    push_previews: Option<String>,
}

/// The push settings of the file; the default sender socket is resolved only when push is
/// enabled.
fn push_config(
    file: &PushKeys,
    alerts: &AlertsConfig,
    rp_id: Option<&str>,
    runtime_dir: Option<&Path>,
) -> Result<PushConfig, ConfigError> {
    let enabled = file.push_notifications.unwrap_or(false);
    if enabled && !alerts.enabled {
        return Err(ConfigError::PushRequiresAlerts);
    }
    if enabled && rp_id.is_none() {
        return Err(ConfigError::PushRequiresRpId);
    }
    let vapid_subject = match &file.vapid_subject {
        Some(raw) => Some(validate_vapid_subject(raw)?),
        None => None,
    };
    let invalid_socket = ConfigError::InvalidPushSocketPath {
        max: MAX_SOCKET_PATH_LEN,
    };
    let socket_path = match &file.push_socket_path {
        Some(raw) => Some(validate_socket_path(raw).map_err(|_| invalid_socket)?),
        None if enabled => {
            let dir = runtime_dir
                .filter(|dir| !dir.as_os_str().is_empty() && dir.is_absolute())
                .ok_or(ConfigError::NoRuntimeDir)?;
            let path = dir.join(PUSH_SOCKET_DIR_NAME).join(PUSH_SOCKET_FILE_NAME);
            if path.as_os_str().len() > MAX_SOCKET_PATH_LEN {
                return Err(invalid_socket);
            }
            Some(path)
        }
        None => None,
    };
    Ok(PushConfig {
        enabled,
        vapid_subject,
        socket_path,
        previews: parse_push_previews(file.push_previews.as_deref())?,
    })
}

/// An explicit `socket_path`: absolute, with a parent and a file name, no trailing `/`,
/// at most `MAX_SOCKET_PATH_LEN` bytes.
fn validate_socket_path(raw: &str) -> Result<PathBuf, ConfigError> {
    let invalid = ConfigError::InvalidSocketPath {
        max: MAX_SOCKET_PATH_LEN,
    };
    if raw.is_empty() || raw.len() > MAX_SOCKET_PATH_LEN || raw.ends_with('/') {
        return Err(invalid);
    }
    let path = PathBuf::from(raw);
    if !path.is_absolute() || path.parent().is_none() || path.file_name().is_none() {
        return Err(invalid);
    }
    Ok(path)
}

/// `rp_id`: lowercased, a valid DNS name ending with `.ts.net` with at least two labels
/// before the suffix (`<node>.<tailnet>.ts.net`), and a member of `allowed_hosts` when that
/// list is non-empty. Never echoed in the error.
fn validate_rp_id(raw: &str, allowed_hosts: &[String]) -> Result<String, ConfigError> {
    let lowered = raw.to_ascii_lowercase();
    if !is_valid_host_name(&lowered) {
        return Err(ConfigError::InvalidRpId);
    }
    let prefix = lowered
        .strip_suffix(TS_NET_SUFFIX)
        .ok_or(ConfigError::InvalidRpId)?;
    let labels = prefix.split('.').filter(|label| !label.is_empty()).count();
    if prefix.is_empty() || labels < 2 {
        return Err(ConfigError::InvalidRpId);
    }
    if !allowed_hosts.is_empty() && !allowed_hosts.contains(&lowered) {
        return Err(ConfigError::InvalidRpId);
    }
    Ok(lowered)
}

/// An explicit `credentials_path`: absolute, with a parent and a file name, no trailing `/`,
/// at most `MAX_CREDENTIALS_PATH_LEN` bytes.
fn validate_credentials_path(raw: &str) -> Result<PathBuf, ConfigError> {
    let invalid = ConfigError::InvalidCredentialsPath {
        max: MAX_CREDENTIALS_PATH_LEN,
    };
    if raw.is_empty() || raw.len() > MAX_CREDENTIALS_PATH_LEN || raw.ends_with('/') {
        return Err(invalid);
    }
    let path = PathBuf::from(raw);
    if !path.is_absolute() || path.parent().is_none() || path.file_name().is_none() {
        return Err(invalid);
    }
    Ok(path)
}

/// Default socket path `<XDG_RUNTIME_DIR>/soos-remote/remote.sock`; the runtime dir must be
/// set and absolute (never a `/tmp` fallback).
fn default_socket_path(runtime_dir: Option<&Path>) -> Result<PathBuf, ConfigError> {
    let dir = runtime_dir
        .filter(|dir| !dir.as_os_str().is_empty() && dir.is_absolute())
        .ok_or(ConfigError::NoRuntimeDir)?;
    let path = dir.join(SOCKET_DIR_NAME).join(SOCKET_FILE_NAME);
    if path.as_os_str().len() > MAX_SOCKET_PATH_LEN {
        return Err(ConfigError::InvalidSocketPath {
            max: MAX_SOCKET_PATH_LEN,
        });
    }
    Ok(path)
}

/// Pure: parses and validates TOML text. `runtime_dir` is the value of `XDG_RUNTIME_DIR`.
///
/// # Errors
///
/// Every [`ConfigError`] variant except the file-level ones.
pub fn parse_config(text: &str, runtime_dir: Option<&Path>) -> Result<RemoteConfig, ConfigError> {
    parse_config_with_android(text, runtime_dir).map(|loaded| loaded.remote)
}

/// Pure: [`parse_config`] plus the optional `[android]` override, validated after every other
/// key (ADR 2026-12-11): a valid application id, 1..=`MAX_ANDROID_CERT_FINGERPRINTS` distinct
/// `AA:BB:..` digests; no `rp_id` or Funnel requirement. Never echoes a value.
///
/// # Errors
///
/// Every [`parse_config`] error and the three `[android]` variants of [`ConfigError`].
pub fn parse_config_with_android(
    text: &str,
    runtime_dir: Option<&Path>,
) -> Result<LoadedConfig, ConfigError> {
    let file: FileConfig = toml::from_str(text).map_err(|_| ConfigError::Syntax)?;

    let raw_logins = file.allowed_logins.unwrap_or_default();
    if raw_logins.is_empty() {
        return Err(ConfigError::NoAllowedLogins);
    }
    if raw_logins.len() > MAX_ALLOWED_LOGINS {
        return Err(ConfigError::TooManyLogins {
            max: MAX_ALLOWED_LOGINS,
        });
    }
    let mut allowed_logins: Vec<TailscaleLogin> = Vec::with_capacity(raw_logins.len());
    for (index, raw) in raw_logins.iter().enumerate() {
        let login = TailscaleLogin::parse(raw).ok_or(ConfigError::InvalidLogin { index })?;
        if !allowed_logins.contains(&login) {
            allowed_logins.push(login);
        }
    }

    let poll_interval_ms = file
        .poll_interval_ms
        .unwrap_or(crate::DEFAULT_POLL_INTERVAL_MS);
    if !(MIN_POLL_INTERVAL_MS..=MAX_POLL_INTERVAL_MS).contains(&poll_interval_ms) {
        return Err(ConfigError::PollIntervalOutOfRange);
    }

    // An absent key defaults to `[rp_id]` once `rp_id` is known (below); an explicit list,
    // empty included, is the owner's choice (GitHub #597 RCFG-02).
    let hosts_absent = file.allowed_hosts.is_none();
    let raw_hosts = file.allowed_hosts.unwrap_or_default();
    if raw_hosts.len() > MAX_ALLOWED_HOSTS {
        return Err(ConfigError::TooManyHosts {
            max: MAX_ALLOWED_HOSTS,
        });
    }
    let mut allowed_hosts = Vec::with_capacity(raw_hosts.len());
    for (index, raw) in raw_hosts.iter().enumerate() {
        let lowered = raw.to_ascii_lowercase();
        if !is_valid_host_name(&lowered) {
            return Err(ConfigError::InvalidHost { index });
        }
        allowed_hosts.push(lowered);
    }

    let socket_path = match file.socket_path {
        Some(raw) => validate_socket_path(&raw)?,
        None => default_socket_path(runtime_dir)?,
    };

    let rp_id = match file.rp_id {
        Some(raw) => Some(validate_rp_id(&raw, &allowed_hosts)?),
        None => None,
    };
    if hosts_absent {
        if let Some(rp) = &rp_id {
            allowed_hosts.push(rp.clone());
        }
    }
    let allow_funnel = file.allow_funnel.unwrap_or(false);
    if allow_funnel && rp_id.is_none() {
        return Err(ConfigError::FunnelNeedsRpId);
    }
    let credentials_path = match file.credentials_path {
        Some(raw) => Some(validate_credentials_path(&raw)?),
        None => None,
    };
    let alerts = alerts_config(file.password_alerts, file.lock_screen_programs)?;
    let push_keys = PushKeys {
        push_notifications: file.push_notifications,
        vapid_subject: file.vapid_subject,
        push_socket_path: file.push_socket_path,
        push_previews: file.push_previews,
    };
    let push = push_config(&push_keys, &alerts, rp_id.as_deref(), runtime_dir)?;
    let camera_keys = CameraKeys {
        camera_view: file.camera_view,
        camera_view_funnel: file.camera_view_funnel,
        camera_max_view_s: file.camera_max_view_s,
        camera_fps: file.camera_fps,
        camera_width: file.camera_width,
        camera_quality: file.camera_quality,
    };
    let camera = camera_config(&camera_keys, rp_id.as_deref(), allow_funnel)?;
    let offline = OfflineConfig {
        enabled: file.offline_alerts.unwrap_or(false),
    };
    if offline.enabled && !push.enabled {
        return Err(ConfigError::OfflineRequiresPush);
    }
    let ring = RingConfig {
        enabled: file.ring.unwrap_or(false),
    };
    if ring.enabled && rp_id.is_none() {
        return Err(ConfigError::RingRequiresRpId);
    }
    let intruder = intruder_config(
        file.intruder_alarm,
        file.intruder_alarm_threshold,
        alerts.enabled,
        ring.enabled,
    )?;
    let locate = match file.locate.as_deref() {
        None => soos_locate::LocateMode::Off,
        Some(raw) => soos_locate::LocateMode::parse(raw).ok_or(ConfigError::InvalidLocate)?,
    };
    if locate.enabled() && rp_id.is_none() {
        return Err(ConfigError::LocateRequiresRpId);
    }
    let locate_funnel = file.locate_funnel.unwrap_or(false);
    if locate_funnel && !locate.enabled() {
        return Err(ConfigError::LocateFunnelRequiresLocate);
    }
    if locate_funnel && !allow_funnel {
        return Err(ConfigError::LocateFunnelRequiresAllowFunnel);
    }
    let device_bound =
        DeviceBoundPolicy::parse(file.device_bound_actions.as_deref().unwrap_or(&[]))
            .map_err(|index| ConfigError::InvalidDeviceBoundAction { index })?;
    let android = match file.android {
        Some(table) => Some(android_config(table)?),
        None => None,
    };
    let defaults = RemoteGates::default();
    let gates = RemoteGates {
        allow_lock: file.allow_lock.unwrap_or(defaults.allow_lock),
        allow_lock_funnel: file.allow_lock_funnel.unwrap_or(defaults.allow_lock_funnel),
        camera_view_unlocked: file
            .camera_view_unlocked
            .unwrap_or(defaults.camera_view_unlocked),
    };
    let remote = RemoteConfig {
        allowed_logins,
        socket_path,
        poll_interval_ms,
        allowed_hosts,
        allow_unlock: file.allow_unlock.unwrap_or(false),
        auth: AuthConfig {
            rp_id,
            allow_funnel,
            credentials_path,
        },
        alerts,
        push,
        camera,
        battery: BatteryConfig {
            enabled: file.battery_status.unwrap_or(true),
        },
        offline,
        ring,
        intruder,
    };
    Ok(LoadedConfig {
        remote,
        android,
        gates,
        locate,
        locate_funnel,
        device_bound,
    })
}

/// Bounded read (≤ `MAX_CONFIG_BYTES`) then [`parse_config`].
///
/// The file is opened non-blocking (a FIFO never stalls the start) and without following a
/// symbolic link, must be a regular file owned by the process uid without group/other write
/// bits, in a directory owned by that uid that is not group/world-writable (GitHub #598); it
/// is read through `take(MAX_CONFIG_BYTES + 1)`, so an oversize file is refused
/// without being read in full.
///
/// # Errors
///
/// [`ConfigError::NotFound`], [`ConfigError::Unreadable`], [`ConfigError::Insecure`],
/// [`ConfigError::TooLarge`] and every [`parse_config`] error.
pub fn load_config(path: &Path, runtime_dir: Option<&Path>) -> Result<RemoteConfig, ConfigError> {
    load_config_with_android(path, runtime_dir).map(|loaded| loaded.remote)
}

/// Bounded read (as [`load_config`]) then [`parse_config_with_android`], for the process uid
/// (`getuid`, the uid the stores check).
///
/// # Errors
///
/// Every [`load_config`] error and the `[android]` variants of [`ConfigError`].
pub fn load_config_with_android(
    path: &Path,
    runtime_dir: Option<&Path>,
) -> Result<LoadedConfig, ConfigError> {
    load_config_with_android_for_uid(path, runtime_dir, nix::unistd::getuid().as_raw())
}

/// [`load_config_with_android`] for an explicit service `uid` (GitHub #598).
///
/// The file decides who is authorized and what is exposed, so it is held to the rule of the
/// stores next to it: opened with `O_NOFOLLOW` (a symbolic link is refused), then, on the open
/// descriptor, a regular file owned by `uid` without group/other write bits; its directory
/// must be owned by `uid` and not group/world-writable. Read bits stay allowed.
///
/// # Errors
///
/// [`ConfigError::Insecure`] for a refused link, owner or mode, then every [`load_config`]
/// error and the `[android]` variants of [`ConfigError`].
pub fn load_config_with_android_for_uid(
    path: &Path,
    runtime_dir: Option<&Path>,
    uid: u32,
) -> Result<LoadedConfig, ConfigError> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC).bits())
        .open(path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ConfigError::NotFound
            } else if e.raw_os_error().map(Errno::from_raw) == Some(Errno::ELOOP) {
                ConfigError::Insecure
            } else {
                ConfigError::Unreadable
            }
        })?;
    let metadata = file.metadata().map_err(|_| ConfigError::Unreadable)?;
    if !metadata.is_file() {
        return Err(ConfigError::Unreadable);
    }
    if metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
        return Err(ConfigError::Insecure);
    }
    check_config_dir(path, uid)?;
    let limit = u64::try_from(MAX_CONFIG_BYTES.saturating_add(1)).unwrap_or(u64::MAX);
    let mut buf = Vec::with_capacity(MAX_CONFIG_BYTES.saturating_add(1).min(4096));
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|_| ConfigError::Unreadable)?;
    if buf.len() > MAX_CONFIG_BYTES {
        return Err(ConfigError::TooLarge {
            max: MAX_CONFIG_BYTES,
        });
    }
    let text = String::from_utf8(buf).map_err(|_| ConfigError::Syntax)?;
    parse_config_with_android(&text, runtime_dir)
}

/// The directory of the configuration file (`.` for a bare file name) must be a directory
/// owned by `uid` and not group/world-writable, as the stores require of theirs.
fn check_config_dir(path: &Path, uid: u32) -> Result<(), ConfigError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let metadata = std::fs::metadata(parent).map_err(|_| ConfigError::Unreadable)?;
    if !metadata.is_dir() {
        return Err(ConfigError::Unreadable);
    }
    if metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
        return Err(ConfigError::Insecure);
    }
    Ok(())
}

/// An environment value usable as a base directory: non-empty and absolute.
fn absolute_dir(value: Option<&OsStr>) -> Option<&Path> {
    value
        .map(Path::new)
        .filter(|path| !path.as_os_str().is_empty() && path.is_absolute())
}

/// Default config path: `$XDG_CONFIG_HOME/soos/remote.toml`, else
/// `$HOME/.config/soos/remote.toml` (each must be absolute); pure over the two values. An
/// empty or relative `XDG_CONFIG_HOME` counts as unset (XDG rule).
///
/// # Errors
///
/// [`ConfigError::NoConfigPath`].
pub fn default_config_path(
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Result<PathBuf, ConfigError> {
    if let Some(xdg) = absolute_dir(xdg_config_home) {
        return Ok(xdg.join("soos").join("remote.toml"));
    }
    if let Some(home) = absolute_dir(home) {
        return Ok(home.join(".config").join("soos").join("remote.toml"));
    }
    Err(ConfigError::NoConfigPath)
}

/// Pure. `explicit` wins; otherwise `<config_path parent>/CREDENTIALS_FILE_NAME` (spec S-5).
///
/// # Errors
///
/// [`ConfigError::InvalidCredentialsPath`] when `config_path` has no parent or the result
/// exceeds `MAX_CREDENTIALS_PATH_LEN`.
pub fn resolve_credentials_path(
    auth: &AuthConfig,
    config_path: &Path,
) -> Result<PathBuf, ConfigError> {
    let invalid = || ConfigError::InvalidCredentialsPath {
        max: MAX_CREDENTIALS_PATH_LEN,
    };
    if let Some(explicit) = &auth.credentials_path {
        return Ok(explicit.clone());
    }
    let parent = config_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(invalid)?;
    let path = parent.join(CREDENTIALS_FILE_NAME);
    if path.as_os_str().len() > MAX_CREDENTIALS_PATH_LEN {
        return Err(invalid());
    }
    Ok(path)
}

/// Pure. `<parent of credentials_path>/ALERTS_ACK_FILE_NAME` (the acknowledgement file of
/// the failed-password alerts).
///
/// # Errors
///
/// [`ConfigError::InvalidCredentialsPath`] when `credentials_path` has no parent or the
/// result exceeds `MAX_CREDENTIALS_PATH_LEN`.
pub fn resolve_alerts_ack_path(credentials_path: &Path) -> Result<PathBuf, ConfigError> {
    let invalid = || ConfigError::InvalidCredentialsPath {
        max: MAX_CREDENTIALS_PATH_LEN,
    };
    let parent = credentials_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(invalid)?;
    let path = parent.join(ALERTS_ACK_FILE_NAME);
    if path.as_os_str().len() > MAX_CREDENTIALS_PATH_LEN {
        return Err(invalid());
    }
    Ok(path)
}

/// Pure. `<parent of credentials_path>/PUSH_STORE_FILE_NAME` (the Web Push store).
///
/// # Errors
///
/// [`ConfigError::InvalidCredentialsPath`] when `credentials_path` has no parent or the
/// result exceeds `MAX_CREDENTIALS_PATH_LEN`.
pub fn resolve_push_store_path(credentials_path: &Path) -> Result<PathBuf, ConfigError> {
    let invalid = || ConfigError::InvalidCredentialsPath {
        max: MAX_CREDENTIALS_PATH_LEN,
    };
    let parent = credentials_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(invalid)?;
    let path = parent.join(PUSH_STORE_FILE_NAME);
    if path.as_os_str().len() > MAX_CREDENTIALS_PATH_LEN {
        return Err(invalid());
    }
    Ok(path)
}

/// Pure. `<parent of credentials_path>/NETWORK_STORE_FILE_NAME` (the offline history).
///
/// # Errors
///
/// [`ConfigError::InvalidCredentialsPath`] when `credentials_path` has no parent or the
/// result exceeds `MAX_CREDENTIALS_PATH_LEN`.
pub fn resolve_network_store_path(credentials_path: &Path) -> Result<PathBuf, ConfigError> {
    let invalid = || ConfigError::InvalidCredentialsPath {
        max: MAX_CREDENTIALS_PATH_LEN,
    };
    let parent = credentials_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(invalid)?;
    let path = parent.join(NETWORK_STORE_FILE_NAME);
    if path.as_os_str().len() > MAX_CREDENTIALS_PATH_LEN {
        return Err(invalid());
    }
    Ok(path)
}

/// Pure. `<parent of credentials_path>/PASSKEY_BASELINE_FILE_NAME` (the last passkey set seen
/// by the service, GitHub #478).
///
/// # Errors
///
/// [`ConfigError::InvalidCredentialsPath`] when `credentials_path` has no parent or the
/// result exceeds `MAX_CREDENTIALS_PATH_LEN`.
pub fn resolve_passkey_baseline_path(credentials_path: &Path) -> Result<PathBuf, ConfigError> {
    let invalid = || ConfigError::InvalidCredentialsPath {
        max: MAX_CREDENTIALS_PATH_LEN,
    };
    let parent = credentials_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(invalid)?;
    let path = parent.join(PASSKEY_BASELINE_FILE_NAME);
    if path.as_os_str().len() > MAX_CREDENTIALS_PATH_LEN {
        return Err(invalid());
    }
    Ok(path)
}
