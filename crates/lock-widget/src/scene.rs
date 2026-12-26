//! Pure animation state of the widget (no clock read, no I/O).
//!
//! The designs are those of the GNOME extension (GitHub #1008, spec
//! `AI/architect_spec_lock_designs_everywhere.md` section 4; motion tokens of
//! `Docs/UI_MOTION.md`):
//!
//! - the words of a new state are in the first frame after [`Scene::update`] (the banner draws them
//!   once the words it shows have left, `T_SHORT_MS` later);
//! - a scan has four beats of `T_PENDING_MS`: the light of the curtain rises in a wave from the
//!   centre one beat out of two, or goes down twice for the double-blink prompt; the line of the
//!   banner travels or closes twice. Nothing moves later than `PENDING_LOOP_MAX_MS` after the scan
//!   started, also when the same scan is seen again after a transient error;
//! - a new state settles over `T_MEDIUM_MS` from what is on the screen, so the light and the red never jump;
//! - reduced motion: the still picture of the state, at once;
//! - the remote camera view line (GitHub #763) follows the polled flag in the first frame after
//!   [`Scene::update`], without any motion, whatever the scan state.

use std::f32::consts::PI;

use soos_lock_eyes::design::Design;
use soos_lockstatus::format::{text, REMOTE_VIEW_TEXT};
use soos_lockstatus::motion::{
    MotionPrefs, PENDING_LOOP_MAX_MS, T_MEDIUM_MS, T_PENDING_MS, T_SHORT_MS,
};
use soos_lockstatus::view::{LockView, Presented};

/// Places of a band of the curtain, from the outside (0) to the centre (5): the two halves of the
/// screen mirror each other.
pub const PLACES: usize = 6;
/// Levels of the light at rest, one per place: 0 dark, 1 lit from top to bottom.
pub const LIGHT_REST: [f32; PLACES] = [0.34, 0.2, 0.27, 0.13, 0.22, 0.1];
/// How far the light rises during a scan.
pub const LIGHT_RISE: f32 = 0.4;
/// Level of the light during the double-blink prompt.
pub const LIGHT_BLINK: f32 = 0.5;
/// Level of the light when it is shut.
pub const LIGHT_SHUT: f32 = 0.05;
/// Delay of the wave from one place to the next one outwards.
const WAVE_STEP_MS: u64 = 110;
/// The light rises, then falls, for this long each.
const WAVE_HALF_MS: u64 = 480;
/// One half of a blink: closing or opening.
const BLINK_HALF_MS: u64 = 200;

/// The line under the words of the banner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Line {
    /// Only the track.
    Rest,
    /// A segment on its way from one end (0) to the other (1).
    Travel(f32),
    /// Two segments, open (1) to closed (0).
    Blink(f32),
    /// The whole line in the warning colour.
    Warn,
}

/// What one frame draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameSpec {
    /// Level of the light of the curtain, one per place.
    pub levels: [f32; PLACES],
    /// How far the red of a refusal has risen, in `[0, 1]`.
    pub refusal: f32,
    /// The line of the banner.
    pub line: Line,
    /// Words of the state (empty while idle: the banner shows the logo).
    pub label: &'static str,
    /// Words the banner is leaving (empty: the logo).
    pub from_label: &'static str,
    /// Progress from `from_label` (leaves during `T_SHORT_MS`) to `label` (then comes), in `[0, 1]`.
    pub fade: f32,
    /// Words of the remote camera view line (empty when no remote view is served).
    pub remote_label: &'static str,
    /// Whether another frame is needed.
    pub animating: bool,
}

/// The design the widget draws for a setting: the eyes are a JavaScript core, the banner takes
/// their place here.
#[must_use]
pub fn drawn(design: Design) -> Design {
    match design {
        Design::Eyes => Design::Banner,
        other => other,
    }
}

/// Animation state machine fed with polled views and explicit monotonic milliseconds.
#[derive(Debug, Clone)]
pub struct Scene {
    prefs: MotionPrefs,
    presented: Presented,
    sequence: u64,
    entered_ms: u64,
    from_levels: [f32; PLACES],
    from_refusal: f32,
    from_label: &'static str,
    /// Whether the words change without a movement (the notice inside the banner comes or goes).
    still: bool,
    /// Last sequence the daemon answered (a lower one starts a new epoch: daemon restart).
    epoch_sequence: u64,
    /// Sequence and first-seen instant of the last scan: a scan seen again after a transient
    /// error keeps its original start for the loop limit.
    scan_start: Option<(u64, u64)>,
    /// Whether the last view carried the remote view flag (GitHub #763).
    remote_view: bool,
}

/// Elapsed milliseconds as a fraction of `span` (saturating; out-of-order clocks read 0).
#[allow(
    clippy::cast_precision_loss,
    reason = "both operands are clamped below `span`, a few thousand milliseconds"
)]
fn fraction(elapsed: u64, span: u64) -> f32 {
    if span == 0 {
        return 1.0;
    }
    (elapsed.min(span) as f32) / (span as f32)
}

fn ease_out_quad(t: f32) -> f32 {
    1.0 - (1.0 - t) * (1.0 - t)
}

fn ease_in_out_sine(t: f32) -> f32 {
    (1.0 - (PI * t).cos()) / 2.0
}

/// From `from` to `to`, exactly `to` at the end.
fn toward(from: f32, to: f32, t: f32) -> f32 {
    if t >= 1.0 {
        return to;
    }
    from + (to - from) * t
}

/// 0 up to 1 and back to 0, `half` milliseconds each way.
fn there_and_back(elapsed: u64, half: u64) -> f32 {
    let t = if elapsed < half {
        fraction(elapsed, half)
    } else {
        1.0 - fraction(elapsed.saturating_sub(half), half)
    };
    ease_in_out_sine(t)
}

/// How closed two blinks in a row are, `elapsed` after the first one starts.
fn two_blinks(elapsed: u64) -> f32 {
    let blink = 2 * BLINK_HALF_MS;
    if elapsed >= 2 * blink {
        return 0.0;
    }
    there_and_back(elapsed % blink, BLINK_HALF_MS)
}

fn pending(presented: Presented) -> bool {
    matches!(presented, Presented::Scanning | Presented::AwaitingIntent)
}

/// The still picture of a state.
fn rest_level(presented: Presented, place: usize) -> f32 {
    match presented {
        Presented::Idle | Presented::Scanning => LIGHT_REST.get(place).copied().unwrap_or(0.0),
        Presented::AwaitingIntent => LIGHT_BLINK,
        Presented::NotRecognized => LIGHT_SHUT,
    }
}

impl Scene {
    /// An idle, settled scene.
    #[must_use]
    pub fn new(prefs: MotionPrefs, now_ms: u64) -> Self {
        Self {
            prefs,
            presented: Presented::Idle,
            sequence: 0,
            entered_ms: now_ms,
            from_levels: LIGHT_REST,
            from_refusal: 0.0,
            from_label: "",
            // Settled: nothing to fade from.
            still: true,
            epoch_sequence: 0,
            scan_start: None,
            remote_view: false,
        }
    }

    /// Applies a polled view. Every idle view (unavailable included) is the same scene state, so
    /// a transport error never draws differently from Idle; an unchanged view is a no-op.
    pub fn update(&mut self, view: LockView, now_ms: u64) {
        let notice_inside = self.remote_view && self.presented == Presented::Idle;
        // The remote view line has no motion: it follows every view, unchanged scan state
        // included (an unavailable view carries no flag).
        self.remote_view = view.remote_view;
        if view.available() && view.sequence != 0 {
            // The daemon restarts its per-UID counter when it restarts: a scan numbered like the
            // last one of the old epoch is a new scan. Sequence 0 is also the daemon's neutral
            // answer (clock error, no local seat session, session check timeout), so it never
            // starts an epoch; the restarted daemon's first scan (1) does.
            if view.sequence < self.epoch_sequence {
                self.scan_start = None;
            }
            self.epoch_sequence = view.sequence;
        }
        let presented = view.presented();
        let sequence = if presented == Presented::Idle {
            0
        } else {
            view.sequence
        };
        if presented == self.presented && sequence == self.sequence {
            return;
        }
        let shown = self.frame(now_ms);
        let same_picture = presented == self.presented;
        self.sequence = sequence;
        if !same_picture {
            self.from_levels = shown.levels;
            self.from_refusal = shown.refusal;
            self.from_label = shown.label;
            self.still = notice_inside || (self.remote_view && presented == Presented::Idle);
            self.presented = presented;
            self.entered_ms = now_ms;
        }
        if pending(presented) {
            match self.scan_start {
                Some((scan, _)) if scan == sequence => {}
                _ => {
                    self.scan_start = Some((sequence, now_ms));
                    if same_picture {
                        // Another scan of the same kind: its beats start from what is shown.
                        self.from_levels = shown.levels;
                        self.from_refusal = shown.refusal;
                        self.still = true;
                        self.entered_ms = now_ms;
                    }
                }
            }
        }
    }

    /// Milliseconds into the beats of the running scan, while they last.
    fn beats(&self, now_ms: u64) -> Option<u64> {
        if self.prefs.reduced || !pending(self.presented) {
            return None;
        }
        let (_, start) = self.scan_start?;
        let elapsed = now_ms.saturating_sub(start);
        (elapsed < PENDING_LOOP_MAX_MS).then_some(elapsed)
    }

    fn level(&self, place: usize, beats: Option<u64>) -> f32 {
        let rest = rest_level(self.presented, place);
        let Some(elapsed) = beats else {
            return rest;
        };
        let odd = !(elapsed / T_PENDING_MS).is_multiple_of(2);
        if self.presented == Presented::Scanning {
            // One wave per two beats, from the centre outwards.
            let steps = u64::try_from(PLACES.saturating_sub(1).saturating_sub(place)).unwrap_or(0);
            let within = elapsed % (2 * T_PENDING_MS);
            return match within.checked_sub(steps.saturating_mul(WAVE_STEP_MS)) {
                Some(t) if t < 2 * WAVE_HALF_MS => {
                    rest + LIGHT_RISE * there_and_back(t, WAVE_HALF_MS)
                }
                _ => rest,
            };
        }
        if odd {
            rest + (LIGHT_SHUT - rest) * two_blinks(elapsed % T_PENDING_MS)
        } else {
            rest
        }
    }

    fn line(&self, beats: Option<u64>) -> Line {
        match self.presented {
            Presented::Idle => Line::Rest,
            Presented::NotRecognized => Line::Warn,
            Presented::Scanning => Line::Travel(beats.map_or(0.0, |elapsed| {
                let t = ease_in_out_sine(fraction(elapsed % T_PENDING_MS, T_PENDING_MS));
                if (elapsed / T_PENDING_MS).is_multiple_of(2) {
                    t
                } else {
                    1.0 - t
                }
            })),
            Presented::AwaitingIntent => {
                Line::Blink(beats.map_or(1.0, |elapsed| 1.0 - two_blinks(elapsed % T_PENDING_MS)))
            }
        }
    }

    /// The frame at `now_ms`.
    #[must_use]
    pub fn frame(&self, now_ms: u64) -> FrameSpec {
        let beats = self.beats(now_ms);
        let since = now_ms.saturating_sub(self.entered_ms);
        let settled = if self.prefs.reduced {
            1.0
        } else {
            ease_out_quad(fraction(since, T_MEDIUM_MS))
        };
        let mut levels = self.from_levels;
        for (place, level) in levels.iter_mut().enumerate() {
            *level = toward(*level, self.level(place, beats), settled);
        }
        let refused = if self.presented == Presented::NotRecognized {
            1.0
        } else {
            0.0
        };
        let fade = if self.prefs.reduced || self.still {
            1.0
        } else {
            fraction(since, 2 * T_SHORT_MS)
        };
        FrameSpec {
            levels,
            refusal: toward(self.from_refusal, refused, settled),
            line: self.line(beats),
            label: text(self.presented),
            from_label: self.from_label,
            fade,
            remote_label: if self.remote_view {
                REMOTE_VIEW_TEXT
            } else {
                ""
            },
            animating: settled < 1.0 && self.unsettled() || fade < 1.0 || beats.is_some(),
        }
    }

    /// Whether the last change left something to settle (a new scene has nothing).
    fn unsettled(&self) -> bool {
        self.from_refusal > 0.0
            || self.presented != Presented::Idle
            || self.from_levels != LIGHT_REST
    }
}
