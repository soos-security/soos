//! What the daemon tells `soos-remote` about accepted tap unlocks (GitHub #684, the activity
//! notice of a proximity tap unlock; ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From
//! the Paired Phone" item (14)).
//!
//! [`TapNoticeLedger`] keeps one [`TapNoticeRecord`] for the one account whose session a tap may
//! unlock: how many tap unlocks were accepted since the daemon started, when the newest one
//! happened and a 32-bit fingerprint of the paired phone's random device id (the eight hex
//! digits the daemon logs). No history, so the memory is constant, and nothing secret: no key,
//! signature, nonce, address or signal strength can be stored here.
//!
//! Times are caller-supplied Unix milliseconds of the PC clock. Nothing here reads a clock,
//! does I/O or logs.

use crate::device::DeviceId;

/// The accepted tap unlocks of one account. The neutral record (all zero) means "none".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TapNoticeRecord {
    /// Accepted tap unlocks since the daemon started (saturating); `0` when there was none.
    pub sequence: u64,
    /// PC wall clock (Unix milliseconds) of the newest one; `0` when `sequence` is `0`.
    pub last_unix_ms: u64,
    /// [`phone_fingerprint`] of the phone that tapped last; `0` when `sequence` is `0`.
    pub phone: u32,
}

/// First four bytes of `device`, big endian: the eight hex digits the daemon logs for an
/// accepted tap. The other bytes of the id never leave the daemon.
#[must_use]
pub fn phone_fingerprint(device: &DeviceId) -> u32 {
    let [a, b, c, d, ..] = *device.as_bytes();
    u32::from_be_bytes([a, b, c, d])
}

/// One slot: the record of the last account a tap unlocked.
#[derive(Debug, Clone, Default)]
pub struct TapNoticeLedger {
    slot: Option<(u32, TapNoticeRecord)>,
}

impl TapNoticeLedger {
    /// An empty ledger: every UID reads the neutral record.
    #[must_use]
    pub const fn new() -> Self {
        Self { slot: None }
    }

    /// One accepted tap unlock of the session of `uid` by `device` at `now_unix_ms`. A record of
    /// another UID than the stored one replaces it and starts again at 1 (one owner account).
    pub fn record(&mut self, uid: u32, device: &DeviceId, now_unix_ms: u64) {
        let sequence = match self.slot {
            Some((owner, previous)) if owner == uid => previous.sequence.saturating_add(1),
            _ => 1,
        };
        self.slot = Some((
            uid,
            TapNoticeRecord {
                sequence,
                last_unix_ms: now_unix_ms,
                phone: phone_fingerprint(device),
            },
        ));
    }

    /// The record of `uid`; the neutral record for any other UID.
    #[must_use]
    pub fn view(&self, uid: u32) -> TapNoticeRecord {
        match self.slot {
            Some((owner, record)) if owner == uid => record,
            _ => TapNoticeRecord::default(),
        }
    }
}
