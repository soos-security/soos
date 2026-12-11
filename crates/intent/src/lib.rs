//! Deliberate-gesture intent signal of soos presence unlock (GitHub #680, ADR 2026-12-12
//! "Deliberate Eye Gesture as the Presence Intent Signal: Pure State Machine First").
//!
//! Presence unlock opens the session as soon as the camera sees the owner (#516 `[DPRS-02]`).
//! The intent signal adds a deliberate eye gesture, made in front of the camera during a bounded
//! burst of frames, that people do not make by accident: a **double blink** (two closures whose
//! onsets are less than [`DOUBLE_BLINK_MAX_GAP_MS`] apart) or a **long closure** (both eyes closed
//! for at least [`LONG_CLOSE_MIN_MS`], then open again). One natural blink never confirms.
//!
//! This crate holds only the pure state machine ([`IntentMachine`]) and the parser of the
//! `presence_intent` configuration value ([`PresenceIntent`]). It has no dependency, no I/O, no
//! clock (the caller passes monotonic milliseconds) and no model: the eye-openness scores come
//! from a later eye-state backend. It is **not** an anti-spoofing measure: presentation attack
//! detection stays mandatory on every frame, and a video replay of the owner blinking defeats the
//! gesture.
//!
//! Fail closed: a frame that is not matched, a different subject, a PAD failure, an invalid eye
//! score, a timestamp that does not increase or a gap longer than [`MAX_FRAME_GAP_MS`] ends the
//! burst with [`IntentOutcome::Rejected`]; a burst that ends without the gesture is
//! [`IntentOutcome::Expired`]. Only [`IntentOutcome::Confirmed`] may let the caller unlock.

#![forbid(unsafe_code)]

mod machine;
mod mode;

pub use machine::{evaluate, IntentMachine};
pub use mode::{PresenceIntent, UnknownPresenceIntent};

/// Length of the gesture window, from the first frame of the burst (monotonic milliseconds).
pub const INTENT_WINDOW_MS: u64 = 3_000;
/// Most frames one burst may hold (3 s at 60 frames per second, rounded up); frame
/// `MAX_BURST_FRAMES + 1` expires the burst.
pub const MAX_BURST_FRAMES: usize = 192;
/// Longest accepted gap between two consecutive frames; a longer gap could hide a reopening
/// between two natural blinks, so it rejects the burst.
pub const MAX_FRAME_GAP_MS: u64 = 100;
/// Both eyes below this openness score are closed.
pub const EYE_CLOSED_BELOW: f32 = 0.3;
/// Both eyes above this openness score are open; scores between the two thresholds keep the
/// previous state (hysteresis against model jitter).
pub const EYE_OPEN_ABOVE: f32 = 0.6;
/// A second closure onset less than this after the first is jitter of the same blink.
pub const DOUBLE_BLINK_MIN_GAP_MS: u64 = 150;
/// Two closure onsets less than this apart form a double blink (strict bound: onsets exactly
/// 600 ms apart are two separate blinks).
pub const DOUBLE_BLINK_MAX_GAP_MS: u64 = 600;
/// Shortest long closure, measured from the first to the last closed frame.
pub const LONG_CLOSE_MIN_MS: u64 = 800;
/// Longest long closure; a longer one (asleep, looking away with eyes shut) never confirms.
pub const LONG_CLOSE_MAX_MS: u64 = 2_000;

/// The deliberate gesture the machine waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentGesture {
    /// Two closures of both eyes whose onsets are 150 ms to less than 600 ms apart, then open.
    DoubleBlink,
    /// Both eyes closed for 800 ms to 2 s, then open.
    LongClose,
}

/// Opaque tag of the enrolled identity a frame matched (the caller maps its own identity to it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubjectTag(pub u64);

/// Face verdict of one frame of the burst, decided by the caller before the eye state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceCheck {
    /// The face matched this enrolled subject and passed presentation attack detection.
    Matched(SubjectTag),
    /// No enrolled face matched (or no face was found).
    NotMatched,
    /// Presentation attack detection refused the frame.
    PadFailed,
}

/// One time-stamped frame of the burst.
///
/// `Debug` never prints the eye scores (no eye-state score may reach a log, GitHub #680).
#[derive(Clone, Copy, PartialEq)]
pub struct IntentFrame {
    /// Monotonic capture time in milliseconds; strictly increasing within a burst.
    pub t_ms: u64,
    /// The face verdict of this frame.
    pub face: FaceCheck,
    /// Openness of the left eye, `0.0` (closed) to `1.0` (open).
    pub left_eye_open: f32,
    /// Openness of the right eye, `0.0` (closed) to `1.0` (open).
    pub right_eye_open: f32,
}

impl std::fmt::Debug for IntentFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IntentFrame")
            .field("t_ms", &self.t_ms)
            .field("face", &self.face)
            .field("eyes", &"<redacted>")
            .finish()
    }
}

/// Why a burst was rejected; every reason is terminal and never unlocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    /// A frame had no matched face.
    FaceNotMatched,
    /// A frame matched another subject than the first frame (face swap mid-gesture).
    SubjectChanged,
    /// A frame failed presentation attack detection.
    PadFailed,
    /// An eye score was not finite or outside `0.0..=1.0` (model error).
    InvalidEyeScore,
    /// A timestamp did not increase.
    NonMonotonicTime,
    /// Two consecutive frames were more than [`MAX_FRAME_GAP_MS`] apart.
    FrameGap,
}

/// Result of the machine after a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentOutcome {
    /// No gesture yet; keep feeding frames.
    Pending,
    /// The gesture was made by the same matched subject on every frame: the caller may unlock.
    Confirmed,
    /// The window or the frame budget ran out (or the burst ended) without the gesture.
    Expired,
    /// The burst broke a rule; never unlock.
    Rejected(RejectReason),
}

impl IntentOutcome {
    /// `true` only for [`IntentOutcome::Pending`].
    #[must_use]
    pub fn is_pending(self) -> bool {
        matches!(self, Self::Pending)
    }
}
