//! The gesture state machine (GitHub #680).
//!
//! Each frame is judged in a fixed order: frame budget, time (strictly increasing, gap at most
//! [`MAX_FRAME_GAP_MS`]), window, face (matched, same subject, PAD passed), eye scores (finite,
//! `0.0..=1.0`), then the eye state. The first failed rule ends the burst; a terminal outcome
//! never changes again.
//!
//! Eye state: both eyes below [`EYE_CLOSED_BELOW`] is closed, both above [`EYE_OPEN_ABOVE`] is
//! open, anything else (one eye closed, a half-open squint) keeps the previous state. A closure
//! counts only when it starts from an observed open state, so eyes closed at the start of the
//! burst never count.

use crate::{
    FaceCheck, IntentFrame, IntentGesture, IntentOutcome, RejectReason, SubjectTag,
    DOUBLE_BLINK_MAX_GAP_MS, DOUBLE_BLINK_MIN_GAP_MS, EYE_CLOSED_BELOW, EYE_OPEN_ABOVE,
    INTENT_WINDOW_MS, LONG_CLOSE_MAX_MS, LONG_CLOSE_MIN_MS, MAX_BURST_FRAMES, MAX_FRAME_GAP_MS,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Eyes {
    Unknown,
    Open,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    Open,
    Closed,
    Ambiguous,
}

/// Pure, total state machine of one burst. It never panics, never allocates and does no I/O.
///
/// It stores no eye score: only the eye state and closure times.
#[derive(Clone, Debug)]
pub struct IntentMachine {
    gesture: IntentGesture,
    outcome: IntentOutcome,
    frames: usize,
    first_t: Option<u64>,
    last_t: Option<u64>,
    subject: Option<SubjectTag>,
    eyes: Eyes,
    /// The current closure started from an observed open state.
    closure_counted: bool,
    /// First closed frame of the current counted closure.
    onset_t: u64,
    /// Last closed frame of the current counted closure.
    last_closed_t: u64,
    /// Double blink: onset of the first closure of the candidate pair.
    first_onset: Option<u64>,
    /// Double blink: the second closure started in time; confirm on the reopening.
    second_closure: bool,
}

impl IntentMachine {
    /// A fresh machine waiting for `gesture`.
    #[must_use]
    pub fn new(gesture: IntentGesture) -> Self {
        Self {
            gesture,
            outcome: IntentOutcome::Pending,
            frames: 0,
            first_t: None,
            last_t: None,
            subject: None,
            eyes: Eyes::Unknown,
            closure_counted: false,
            onset_t: 0,
            last_closed_t: 0,
            first_onset: None,
            second_closure: false,
        }
    }

    /// The gesture this machine waits for.
    #[must_use]
    pub fn gesture(&self) -> IntentGesture {
        self.gesture
    }

    /// The current outcome.
    #[must_use]
    pub fn outcome(&self) -> IntentOutcome {
        self.outcome
    }

    /// Feeds one frame and returns the outcome. A terminal outcome is sticky.
    pub fn observe(&mut self, frame: &IntentFrame) -> IntentOutcome {
        if self.outcome.is_pending() {
            self.outcome = self.judge(frame);
        }
        self.outcome
    }

    fn judge(&mut self, frame: &IntentFrame) -> IntentOutcome {
        self.frames = self.frames.saturating_add(1);
        if self.frames > MAX_BURST_FRAMES {
            return IntentOutcome::Expired;
        }

        let t = frame.t_ms;
        if let Some(last) = self.last_t {
            if t <= last {
                return IntentOutcome::Rejected(RejectReason::NonMonotonicTime);
            }
            if t.saturating_sub(last) > MAX_FRAME_GAP_MS {
                return IntentOutcome::Rejected(RejectReason::FrameGap);
            }
        }
        let first = *self.first_t.get_or_insert(t);
        if t.saturating_sub(first) > INTENT_WINDOW_MS {
            return IntentOutcome::Expired;
        }
        self.last_t = Some(t);

        match frame.face {
            FaceCheck::NotMatched => {
                return IntentOutcome::Rejected(RejectReason::FaceNotMatched);
            }
            FaceCheck::PadFailed => return IntentOutcome::Rejected(RejectReason::PadFailed),
            FaceCheck::Matched(subject) => {
                if *self.subject.get_or_insert(subject) != subject {
                    return IntentOutcome::Rejected(RejectReason::SubjectChanged);
                }
            }
        }

        let Some(reading) = read_eyes(frame.left_eye_open, frame.right_eye_open) else {
            return IntentOutcome::Rejected(RejectReason::InvalidEyeScore);
        };

        match reading {
            Reading::Ambiguous => IntentOutcome::Pending,
            Reading::Closed => {
                match self.eyes {
                    Eyes::Open => {
                        self.closure_counted = true;
                        self.onset_t = t;
                        self.last_closed_t = t;
                        self.on_onset(t);
                    }
                    Eyes::Unknown => self.closure_counted = false,
                    Eyes::Closed => {
                        if self.closure_counted {
                            self.last_closed_t = t;
                        }
                    }
                }
                self.eyes = Eyes::Closed;
                IntentOutcome::Pending
            }
            Reading::Open => {
                let reopened = self.eyes == Eyes::Closed && self.closure_counted;
                self.eyes = Eyes::Open;
                self.closure_counted = false;
                if reopened && self.gesture_done() {
                    IntentOutcome::Confirmed
                } else {
                    IntentOutcome::Pending
                }
            }
        }
    }

    /// A counted closure starts at `t`.
    fn on_onset(&mut self, t: u64) {
        if self.gesture != IntentGesture::DoubleBlink {
            return;
        }
        match self.first_onset {
            Some(first) => {
                let gap = t.saturating_sub(first);
                if gap < DOUBLE_BLINK_MIN_GAP_MS {
                    // Jitter of the same blink: keep the first onset.
                } else if gap < DOUBLE_BLINK_MAX_GAP_MS {
                    self.second_closure = true;
                } else {
                    self.first_onset = Some(t);
                }
            }
            None => self.first_onset = Some(t),
        }
    }

    /// The eyes reopen after a counted closure: is the gesture complete?
    fn gesture_done(&self) -> bool {
        match self.gesture {
            IntentGesture::DoubleBlink => self.second_closure,
            IntentGesture::LongClose => {
                let span = self.last_closed_t.saturating_sub(self.onset_t);
                (LONG_CLOSE_MIN_MS..=LONG_CLOSE_MAX_MS).contains(&span)
            }
        }
    }
}

/// Classifies one frame's eye scores; `None` for a score that is not finite or outside
/// `0.0..=1.0`.
fn read_eyes(left: f32, right: f32) -> Option<Reading> {
    let valid = |s: f32| s.is_finite() && (0.0..=1.0).contains(&s);
    if !valid(left) || !valid(right) {
        return None;
    }
    Some(if left.max(right) < EYE_CLOSED_BELOW {
        Reading::Closed
    } else if left.min(right) > EYE_OPEN_ABOVE {
        Reading::Open
    } else {
        Reading::Ambiguous
    })
}

/// Runs a whole burst; a burst that ends while still pending is [`IntentOutcome::Expired`]
/// (fail closed: no gesture, no unlock).
#[must_use]
pub fn evaluate(gesture: IntentGesture, frames: &[IntentFrame]) -> IntentOutcome {
    let mut machine = IntentMachine::new(gesture);
    for frame in frames {
        if !machine.observe(frame).is_pending() {
            break;
        }
    }
    match machine.outcome() {
        IntentOutcome::Pending => IntentOutcome::Expired,
        terminal => terminal,
    }
}
