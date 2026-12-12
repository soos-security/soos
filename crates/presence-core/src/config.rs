//! `[presence]` configuration (GitHub #323).

use std::time::Duration;

use crate::PresenceError;

/// Presence auto-unlock is enabled by default (owner decision 2026-10-02).
pub const DEFAULT_PRESENCE_ENABLED: bool = true;
/// Default minimum time between the starts of two scans of one session.
pub const DEFAULT_SCAN_INTERVAL_MS: u64 = 2000;
/// Lower bound of `[presence] scan_interval_ms`.
pub const MIN_SCAN_INTERVAL_MS: u64 = 1000;
/// Upper bound of `[presence] scan_interval_ms`.
pub const MAX_SCAN_INTERVAL_MS: u64 = 60_000;
/// Default time a session must have been observed locked before any scan.
pub const DEFAULT_LOCK_GRACE_MS: u64 = 3000;
/// Lower bound of `[presence] lock_grace_ms`.
pub const MIN_LOCK_GRACE_MS: u64 = 1000;
/// Upper bound of `[presence] lock_grace_ms`.
pub const MAX_LOCK_GRACE_MS: u64 = 60_000;

/// Validated `[presence]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceConfig {
    /// Whether the presence worker runs.
    pub enabled: bool,
    /// Minimum time between the starts of two scans of the same session.
    pub scan_interval: Duration,
    /// Time a session must have been observed locked before any scan or unlock.
    pub lock_grace: Duration,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_PRESENCE_ENABLED,
            scan_interval: Duration::from_millis(DEFAULT_SCAN_INTERVAL_MS),
            lock_grace: Duration::from_millis(DEFAULT_LOCK_GRACE_MS),
        }
    }
}

/// Checks that `value` lies within `[min_ms, max_ms]`.
fn check_range(key: &str, value: Duration, min_ms: u64, max_ms: u64) -> Result<(), PresenceError> {
    let min = Duration::from_millis(min_ms);
    let max = Duration::from_millis(max_ms);
    if value < min || value > max {
        return Err(PresenceError::Config(format!(
            "[presence] {key} must be within {min_ms}..={max_ms} ms (0 is never a sentinel; \
             disable presence with enabled = false)"
        )));
    }
    Ok(())
}

impl PresenceConfig {
    /// Validates both intervals, whether or not the feature is enabled.
    ///
    /// # Errors
    ///
    /// Returns [`PresenceError::Config`] naming `[presence] scan_interval_ms` or
    /// `lock_grace_ms` when it is outside its range (`0` included).
    pub fn validate(&self) -> Result<(), PresenceError> {
        check_range(
            "scan_interval_ms",
            self.scan_interval,
            MIN_SCAN_INTERVAL_MS,
            MAX_SCAN_INTERVAL_MS,
        )?;
        check_range(
            "lock_grace_ms",
            self.lock_grace,
            MIN_LOCK_GRACE_MS,
            MAX_LOCK_GRACE_MS,
        )
    }
}

/// Default `[presence] min_face_ratio` (GitHub #685, ADR 2026-12-12 "Presence Face Distance
/// Gate"): on by default. `0.10` is a 64 px face box on a 640 px wide capture, about 1.2 m
/// from a common 60-degree laptop webcam: an owner seated at the screen, even leaning back,
/// passes; an owner walking behind the desk or across the room does not.
pub const DEFAULT_PRESENCE_MIN_FACE_RATIO: f32 = 0.10;
/// `[presence] min_face_ratio` value that disables the gate (presence unchanged).
///
/// Equal to `soos_vision::MIN_FACE_RATIO_OFF`: this crate does not depend on `soos-vision`
/// (no ONNX Runtime in the presence core, GitHub #671), so `soos-daemon` pins the two values
/// equal with a compile-time assertion in `crates/daemon/src/presence/mod.rs`.
pub const PRESENCE_MIN_FACE_RATIO_OFF: f32 = 0.0;
/// Lower bound of an enabled `[presence] min_face_ratio`.
pub const MIN_PRESENCE_MIN_FACE_RATIO: f32 = 0.05;
/// Upper bound of `[presence] min_face_ratio`.
pub const MAX_PRESENCE_MIN_FACE_RATIO: f32 = 0.6;

/// Validated `[presence] min_face_ratio` (GitHub #685): the smallest face accepted by a
/// presence scan, as the smaller face-box side divided by the frame width.
///
/// Kept apart from [`PresenceConfig`] so that type stays `Eq`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresenceFaceDistanceConfig {
    /// Minimum face ratio; [`PRESENCE_MIN_FACE_RATIO_OFF`] disables the gate.
    pub min_face_ratio: f32,
}

impl Default for PresenceFaceDistanceConfig {
    fn default() -> Self {
        Self {
            min_face_ratio: DEFAULT_PRESENCE_MIN_FACE_RATIO,
        }
    }
}

/// `[presence] attention` (GitHub #686): whether presence auto-unlock requires the owner to
/// face the screen. `head_and_eyes` (eye gaze, needs a landmark model) is not delivered yet
/// and is refused at load time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AttentionMode {
    /// No attention gate: presence behaves as before GitHub #686 (default).
    #[default]
    Off,
    /// The head must face the screen (yaw and pitch window) for the dwell time.
    Head,
}

/// Validated `[presence] attention*` keys (GitHub #686). The window and dwell are validated
/// whether or not the gate is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PresenceAttentionConfig {
    /// Gate mode.
    pub mode: AttentionMode,
    /// Window and dwell used when `mode` is not `Off`.
    pub window: soos_policy::AttentionConfig,
}

impl PresenceAttentionConfig {
    /// The gate the presence worker applies: `None` when `mode` is `Off`.
    #[must_use]
    pub const fn gate(&self) -> Option<soos_policy::AttentionConfig> {
        match self.mode {
            AttentionMode::Off => None,
            AttentionMode::Head => Some(self.window),
        }
    }
}

impl PresenceFaceDistanceConfig {
    /// Accepts the off value or a finite value within
    /// `MIN_PRESENCE_MIN_FACE_RATIO..=MAX_PRESENCE_MIN_FACE_RATIO`, whether or not presence
    /// is enabled.
    ///
    /// # Errors
    ///
    /// Returns [`PresenceError::Config`] naming `[presence] min_face_ratio` otherwise (the
    /// value itself is never echoed).
    pub fn validate(&self) -> Result<(), PresenceError> {
        let ratio = self.min_face_ratio;
        if ratio == PRESENCE_MIN_FACE_RATIO_OFF
            || (MIN_PRESENCE_MIN_FACE_RATIO..=MAX_PRESENCE_MIN_FACE_RATIO).contains(&ratio)
        {
            return Ok(());
        }
        Err(PresenceError::Config(format!(
            "[presence] min_face_ratio must be {PRESENCE_MIN_FACE_RATIO_OFF} (off) or within \
             {MIN_PRESENCE_MIN_FACE_RATIO}..={MAX_PRESENCE_MIN_FACE_RATIO}"
        )))
    }
}

/// Parses `[presence] attention` (ASCII case-insensitive). `None` for an unknown value and for
/// the not yet delivered `head_and_eyes`: the caller reports the key, never the value.
#[must_use]
pub fn parse_attention_mode(raw: &str) -> Option<AttentionMode> {
    if raw.eq_ignore_ascii_case("off") {
        Some(AttentionMode::Off)
    } else if raw.eq_ignore_ascii_case("head") {
        Some(AttentionMode::Head)
    } else {
        None
    }
}
