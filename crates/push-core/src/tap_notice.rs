//! The activity notice of a proximity tap unlock (GitHub #684; ADR 2026-12-19 "Proximity Tap
//! Unlock: Signed Challenge From the Paired Phone" item (14); `Docs/PROXIMITY_TAP_UNLOCK.md`).
//!
//! `soos-daemon` unlocks the owner's session after a verified tap on the paired phone and keeps
//! one record of it: a count, the time of the newest tap unlock and a 32-bit number derived from
//! the phone's random device id. `soos-remote` polls that record with a bounded request and
//! tells the owner's subscribed devices. This module is the pure part of the companion side:
//!
//! - [`TapNoticeWatch`]: turns the daemon's successive readings into notices, once per accepted
//!   tap unlock, and gives the delay before the next poll;
//! - [`TapUnlockNotice`]: the pending notice, merged like the other activity counts;
//! - [`tap_activity_payload`] / [`tap_activity_payload_stamped`]: the activity payload of
//!   [`crate::push`] with one more sentence and three more fields. With an empty tap part the
//!   bytes are those of `activity_payload_with` / `activity_payload_stamped`.
//!
//! This module is private and its items are re-exported from the crate root: the top-level
//! items of `push.rs` and the public modules of the crate are a closed list (invariant SPL20).
//! Nothing here reads a clock, does I/O or logs, and nothing here can hold a key, a signature, a
//! nonce, an address or a signal strength.

use soos_web_crypto::webpush::WebPushError;

use crate::push::{
    render_activity, utc_minute_label, ActivityNotice, ActivityTapPart, AlarmNotice, PushPreviews,
    PushStamp,
};
use crate::{
    TAP_NOTICE_FAST_RETRIES, TAP_NOTICE_IDLE_POLL_INTERVAL_MS, TAP_NOTICE_POLL_INTERVAL_MS,
};

/// Accepted proximity tap unlocks since the last activity notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TapUnlockNotice {
    /// How many; `0` means "none" whatever the other fields hold.
    pub unlocks: u32,
    /// PC wall clock (Unix milliseconds) of the newest one.
    pub last_unix_ms: u64,
    /// The daemon's 32-bit number for the phone that tapped last (shown as eight hex digits).
    pub phone: u32,
}

impl TapUnlockNotice {
    /// Pure fold of two pending notices: the counts add (saturating); the time and the phone
    /// are those of the newer notice, or of the older one when the newer is empty.
    #[must_use]
    pub fn merge(older: &Self, newer: &Self) -> Self {
        let last = if newer.is_empty() { older } else { newer };
        Self {
            unlocks: older.unlocks.saturating_add(newer.unlocks),
            last_unix_ms: last.last_unix_ms,
            phone: last.phone,
        }
    }

    /// Whether nothing is counted.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.unlocks == 0
    }
}

/// One answer of the daemon to a tap unlock notice request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapNoticeReading {
    /// Accepted tap unlocks of the asking account since the daemon started; it restarts with
    /// the daemon.
    pub sequence: u64,
    /// PC wall clock (Unix milliseconds) of the newest one; `0` when there was none.
    pub last_unix_ms: u64,
    /// The daemon's 32-bit number for the phone that tapped last.
    pub phone: u32,
}

/// The outcome of one poll of the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapNoticePoll {
    /// The daemon serves the request: its current record.
    Served(TapNoticeReading),
    /// The daemon answered a refusal: tap unlock is off (the default), or its quota is spent.
    NotServed,
    /// No usable answer: no daemon, an older daemon, both connection slots of the account in
    /// use, a timeout or a malformed answer.
    Failed,
}

/// What follows one poll: the notice to send, if any, and the delay before the next poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapNoticeStep {
    /// The accepted tap unlocks this poll revealed.
    pub notice: Option<TapUnlockNotice>,
    /// Milliseconds to wait before the next poll.
    pub next_poll_ms: u64,
}

/// Follows the daemon's record across polls and reports each accepted tap unlock once.
#[derive(Debug, Clone)]
pub struct TapNoticeWatch {
    started_unix_ms: u64,
    seen: Option<TapNoticeReading>,
    /// Whether the last poll the daemon answered was served.
    serving: bool,
    /// Consecutive polls without a usable answer.
    failures: u32,
}

impl TapNoticeWatch {
    /// A watch of a service run that started at `started_unix_ms` (PC wall clock).
    #[must_use]
    pub const fn new(started_unix_ms: u64) -> Self {
        Self {
            started_unix_ms,
            seen: None,
            serving: false,
            failures: 0,
        }
    }

    /// Takes the outcome of one poll.
    ///
    /// - Not served: no notice, the last reading is kept, the idle delay.
    /// - Failed: no notice, the last reading is kept. While the daemon served the last poll it
    ///   answered, up to [`TAP_NOTICE_FAST_RETRIES`] failures in a row keep the short delay (a
    ///   busy connection slot or a restarting daemon passes quickly); otherwise the idle delay.
    /// - The first reading: a notice of one unlock only when the newest unlock happened after
    ///   this run started (an older one may have been reported by a previous run).
    /// - A larger count: the difference (saturated).
    /// - A smaller count, or the same count with another time or phone: the daemon restarted,
    ///   so every unlock of the new count is new.
    /// - Unchanged: nothing.
    pub fn observe(&mut self, poll: TapNoticePoll) -> TapNoticeStep {
        let reading = match poll {
            TapNoticePoll::Served(reading) => reading,
            TapNoticePoll::NotServed => {
                self.serving = false;
                self.failures = 0;
                return TapNoticeStep {
                    notice: None,
                    next_poll_ms: TAP_NOTICE_IDLE_POLL_INTERVAL_MS,
                };
            }
            TapNoticePoll::Failed => {
                self.failures = self.failures.saturating_add(1);
                let retry = self.serving && self.failures <= TAP_NOTICE_FAST_RETRIES;
                return TapNoticeStep {
                    notice: None,
                    next_poll_ms: if retry {
                        TAP_NOTICE_POLL_INTERVAL_MS
                    } else {
                        TAP_NOTICE_IDLE_POLL_INTERVAL_MS
                    },
                };
            }
        };
        self.serving = true;
        self.failures = 0;
        let new_unlocks = match self.seen {
            None if reading.sequence > 0 && reading.last_unix_ms >= self.started_unix_ms => 1,
            None => 0,
            Some(seen) if reading.sequence > seen.sequence => {
                reading.sequence.saturating_sub(seen.sequence)
            }
            Some(seen) if reading == seen => 0,
            Some(_) => reading.sequence,
        };
        self.seen = Some(reading);
        let notice = (new_unlocks > 0).then(|| TapUnlockNotice {
            unlocks: u32::try_from(new_unlocks).unwrap_or(u32::MAX),
            last_unix_ms: reading.last_unix_ms,
            phone: reading.phone,
        });
        TapNoticeStep {
            notice,
            next_poll_ms: TAP_NOTICE_POLL_INTERVAL_MS,
        }
    }
}

/// The tap part of the payload; `None` for an empty notice, which keeps the exact bytes of an
/// activity notice without a tap unlock.
fn tap_part(tap: &TapUnlockNotice) -> Option<ActivityTapPart> {
    if tap.is_empty() {
        return None;
    }
    let phone = format!("{:08x}", tap.phone);
    let when = utc_minute_label(tap.last_unix_ms);
    let sentence = match tap.unlocks {
        1 => format!("PC unlocked by a tap on the paired phone {phone} at {when}"),
        n => format!("{n} tap unlocks from the paired phone {phone}, the last at {when}"),
    };
    Some(ActivityTapPart {
        sentence: Some(sentence),
        unlocks: tap.unlocks,
        last_unix_ms: tap.last_unix_ms,
        phone,
    })
}

/// The Declarative Web Push JSON of an activity notice with its tap unlock part (at most
/// `MAX_PUSH_PLAINTEXT_BYTES`). The tap sentence follows the intruder alarm sentences; the
/// `soos` object gains `tap_unlocks`, `tap_last_unix_ms` and `tap_phone`; generic previews never
/// name the tap.
///
/// Size: the tap part adds at most 182 bytes. For a host name of at most 131 bytes the payload
/// always fits, even with every count saturated. For the longest valid host name (253 bytes) it
/// fits while every count of the merged notice is below 100. A tap unlock never costs the other
/// parts of the notice: when the payload would exceed the bound, it is built without the tap
/// sentence (the three fields stay), and without the tap part at all when even that does not
/// fit. What remains is the activity notice of before, with its own bound.
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn tap_activity_payload(
    notice: &ActivityNotice,
    alarm: &AlarmNotice,
    tap: &TapUnlockNotice,
    previews: PushPreviews,
    rp_id: &str,
) -> Result<Vec<u8>, WebPushError> {
    render_with_tap(notice, alarm, tap, previews, rp_id, None)
}

/// The activity payload with as much of the tap part as fits the plaintext bound: the sentence
/// and the fields, else the fields only, else nothing of it.
fn render_with_tap(
    notice: &ActivityNotice,
    alarm: &AlarmNotice,
    tap: &TapUnlockNotice,
    previews: PushPreviews,
    rp_id: &str,
    stamp: Option<&PushStamp>,
) -> Result<Vec<u8>, WebPushError> {
    let Some(full) = tap_part(tap) else {
        return render_activity(notice, alarm, None, previews, rp_id, stamp);
    };
    match render_activity(notice, alarm, Some(&full), previews, rp_id, stamp) {
        Err(WebPushError::PlaintextTooLarge) => {}
        other => return other,
    }
    let fields_only = ActivityTapPart {
        sentence: None,
        ..full
    };
    match render_activity(notice, alarm, Some(&fields_only), previews, rp_id, stamp) {
        Err(WebPushError::PlaintextTooLarge) => {}
        other => return other,
    }
    render_activity(notice, alarm, None, previews, rp_id, stamp)
}

/// [`tap_activity_payload`] stamped with the message's sequence number and receipt tag: the
/// form the companion sends.
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn tap_activity_payload_stamped(
    notice: &ActivityNotice,
    alarm: &AlarmNotice,
    tap: &TapUnlockNotice,
    previews: PushPreviews,
    rp_id: &str,
    stamp: &PushStamp,
) -> Result<Vec<u8>, WebPushError> {
    render_with_tap(notice, alarm, tap, previews, rp_id, Some(stamp))
}
