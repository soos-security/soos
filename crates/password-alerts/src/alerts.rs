//! Failed-password alerts: correlation, bounded history and acknowledgement (ADR 2026-10-06
//! "Failed-Password Alerts in `soos-remote` From the System Journal", architect spec
//! `AI/architect_spec_remote_auth_alerts.md` §4, §5, §6.1). Moved from `soos-remote` by GitHub
//! #671 PR 9 (ADR 2026-12-12 "Extraction of `soos-password-alerts` From `soos-remote`"); the
//! shared runtime, the follower task and the lock-screen resolution stay in
//! `soos_remote::alerts`, next to the fixed-text audit events they emit.
//!
//! - [`Correlator`]: pure state machine turning journal [`Signal`]s into [`Attempt`]s (one
//!   attempt per real password check, pairing window, anchors, bounded buffers).
//! - [`AlertBook`]: bounded history (coalescing, eviction, saturating counts, per-start
//!   epoch, acknowledgement, replay-only marker) and the bounded list of acknowledged records
//!   kept visible for 24 h (GitHub #563).
//! - [`read_ack_file`] / [`write_ack_file`]: the `0600` acknowledgement marker file.
//!
//! O-2: nothing here carries, stores, logs or displays typed text, any part, length or hash
//! of it; the view holds only time, source class, account class, kind and count. This
//! module never logs through `tracing`: state transitions go through the fixed-text audit
//! events of `soos_remote::audit`.

use std::collections::VecDeque;
use std::fmt;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use nix::fcntl::OFlag;

use crate::journal::{
    AccountClass, HelperSide, OwnerLogin, Signal, SourceClass, EXE_DELETED_SUFFIX,
};
use crate::{
    ACKNOWLEDGED_ALERTS_RETENTION_S, ALERTS_EPOCH_HEX_LEN, ALERT_COALESCE_WINDOW_US,
    ANCHOR_WINDOW_US, MAX_ACKNOWLEDGED_ALERTS, MAX_ALERTS_ACK_FILE_BYTES, MAX_ALERT_HISTORY,
    MAX_CANONICAL_HISTORY, MAX_LOCK_SCREEN_PROGRAMS, MAX_PENDING_CHECKS, MAX_RECENT_FAILURES,
    MAX_TRUSTED_LOCK_SCREEN_EXES, PAIR_WINDOW_US, PUSH_MAX_ATTEMPT_AGE_MS,
};
use soos_companion_state::write_atomic;
use soos_web_crypto::{system_random, RandomError, RandomSource};

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptKind {
    /// A wrong password was checked.
    WrongPassword,
    /// An attempt while `pam_faillock` had locked the account.
    LockedOut,
}

/// One failed attempt (no text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt {
    /// Where.
    pub class: SourceClass,
    /// Which account class.
    pub account: AccountClass,
    /// What happened.
    pub kind: AttemptKind,
    /// Journal time (µs).
    pub at_us: u64,
}

/// An unpaired password check.
#[derive(Clone, Copy)]
struct PendingCheck {
    side: HelperSide,
    account: AccountClass,
    at_us: u64,
}

/// A recent `pam_unix` failure kept for pairing.
#[derive(Clone, Copy)]
struct RecentFailure {
    side: HelperSide,
    account: AccountClass,
    at_us: u64,
    paired: bool,
}

/// The most recent trusted failure of a side and account.
#[derive(Clone, Copy)]
struct Anchor {
    side: HelperSide,
    account: AccountClass,
    class: SourceClass,
    at_us: u64,
}

/// Pure state machine (no clock, no I/O). Bounded by `MAX_PENDING_CHECKS`,
/// `MAX_RECENT_FAILURES` and at most 6 anchors (one per side and account class).
pub struct Correlator {
    pending: VecDeque<PendingCheck>,
    recent: VecDeque<RecentFailure>,
    anchors: Vec<Anchor>,
}

impl Default for Correlator {
    fn default() -> Self {
        Self::new()
    }
}

impl Correlator {
    /// An empty correlator.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pending: VecDeque::with_capacity(MAX_PENDING_CHECKS.saturating_add(1)),
            recent: VecDeque::with_capacity(MAX_RECENT_FAILURES.saturating_add(1)),
            anchors: Vec::with_capacity(6),
        }
    }

    /// Rule 3: an anchor of the same side and account at most `ANCHOR_WINDOW_US` older →
    /// its class (and the anchor is refreshed); else root side → `Other`; else dropped.
    fn resolve(&mut self, check: PendingCheck) -> Option<Attempt> {
        let anchor = self
            .anchors
            .iter_mut()
            .find(|a| a.side == check.side && a.account == check.account)
            .filter(|a| check.at_us.saturating_sub(a.at_us) <= ANCHOR_WINDOW_US);
        let class = match (anchor, check.side) {
            (Some(anchor), _) => {
                anchor.at_us = anchor.at_us.max(check.at_us);
                anchor.class
            }
            (None, HelperSide::Root) => SourceClass::Other,
            (None, HelperSide::Owner) => return None,
        };
        Some(Attempt {
            class,
            account: check.account,
            kind: AttemptKind::WrongPassword,
            at_us: check.at_us,
        })
    }

    /// Feeds one signal; returns the attempts it completes (0 or 1, plus up to one resolved
    /// by overflow of the pending checks).
    pub fn push(&mut self, signal: Signal) -> Vec<Attempt> {
        let mut out = Vec::new();
        match signal {
            Signal::Failure {
                class,
                side,
                account,
                at_us,
                trusted,
            } => {
                let paired_check = self.pending.iter().position(|p| {
                    p.side == side
                        && p.account == account
                        && p.at_us.abs_diff(at_us) <= PAIR_WINDOW_US
                });
                let paired = paired_check.is_some();
                if let Some(index) = paired_check {
                    self.pending.remove(index);
                }
                self.recent.push_back(RecentFailure {
                    side,
                    account,
                    at_us,
                    paired,
                });
                while self.recent.len() > MAX_RECENT_FAILURES {
                    self.recent.pop_front();
                }
                if trusted {
                    out.push(Attempt {
                        class,
                        account,
                        kind: AttemptKind::WrongPassword,
                        at_us,
                    });
                    let anchor = Anchor {
                        side,
                        account,
                        class,
                        at_us,
                    };
                    match self
                        .anchors
                        .iter_mut()
                        .find(|a| a.side == side && a.account == account)
                    {
                        Some(existing) => *existing = anchor,
                        None => self.anchors.push(anchor),
                    }
                }
            }
            Signal::Check {
                side,
                account,
                at_us,
            } => {
                if let Some(failure) = self.recent.iter_mut().find(|f| {
                    !f.paired
                        && f.side == side
                        && f.account == account
                        && f.at_us.abs_diff(at_us) <= PAIR_WINDOW_US
                }) {
                    failure.paired = true;
                    return out;
                }
                self.pending.push_back(PendingCheck {
                    side,
                    account,
                    at_us,
                });
                if self.pending.len() > MAX_PENDING_CHECKS {
                    if let Some(oldest) = self.pending.pop_front() {
                        out.extend(self.resolve(oldest));
                    }
                }
            }
            Signal::LockedOut {
                class,
                account,
                at_us,
            } => out.push(Attempt {
                class,
                account,
                kind: AttemptKind::LockedOut,
                at_us,
            }),
        }
        out
    }

    /// Resolves every pending check with `at_us + PAIR_WINDOW_US < now_us`.
    pub fn expire(&mut self, now_us: u64) -> Vec<Attempt> {
        let mut out = Vec::new();
        let mut kept = VecDeque::with_capacity(self.pending.len());
        while let Some(check) = self.pending.pop_front() {
            if check.at_us.saturating_add(PAIR_WINDOW_US) < now_us {
                out.extend(self.resolve(check));
            } else {
                kept.push_back(check);
            }
        }
        self.pending = kept;
        out
    }

    /// Journal time of the oldest pending (unresolved) check, if any.
    #[must_use]
    pub fn oldest_pending_us(&self) -> Option<u64> {
        self.pending.iter().map(|p| p.at_us).min()
    }
}

/// Per-start view identity: 64 random bits, rendered as `ALERTS_EPOCH_HEX_LEN` lowercase
/// hex. `Debug` is redacted; never logged, never persisted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AlertsEpoch(u64);

impl fmt::Debug for AlertsEpoch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AlertsEpoch(<redacted>)")
    }
}

impl AlertsEpoch {
    /// Draws 8 bytes from the crate's `RandomSource`.
    ///
    /// # Errors
    ///
    /// [`RandomError`] when the source fails.
    pub fn draw(random: &RandomSource) -> Result<Self, RandomError> {
        let mut bytes = [0u8; 8];
        random(&mut bytes)?;
        Ok(Self(u64::from_be_bytes(bytes)))
    }

    /// Pure constructor (tests).
    #[must_use]
    pub fn from_u64(value: u64) -> Self {
        Self(value)
    }

    /// Exactly 16 lowercase hex characters (zero-padded).
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("{:016x}", self.0)
    }

    /// Exactly 16 characters of `[0-9a-f]`; anything else (uppercase included) → `None`.
    #[must_use]
    pub fn parse_hex(raw: &[u8]) -> Option<Self> {
        if raw.len() != ALERTS_EPOCH_HEX_LEN
            || !raw
                .iter()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
        {
            return None;
        }
        let text = std::str::from_utf8(raw).ok()?;
        u64::from_str_radix(text, 16).ok().map(Self)
    }
}

/// One history record (several coalesced attempts). An acknowledged record leaves the
/// unacknowledged history for the bounded `acknowledged` list, where it stays visible for
/// `ACKNOWLEDGED_ALERTS_RETENTION_S` (GitHub #563).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AlertRecord {
    /// Seq of the first attempt of the record.
    pub id: u64,
    /// `first_us / 1000`.
    pub first_unix_ms: u64,
    /// `last_us / 1000`.
    pub last_unix_ms: u64,
    /// Where.
    pub source: SourceClass,
    /// Which account class.
    pub account: AccountClass,
    /// What happened.
    pub kind: AttemptKind,
    /// Attempts in the record (saturating).
    pub count: u32,
    /// Seq of the newest attempt of the record.
    #[serde(skip)]
    pub last_seq: u64,
    /// Smallest journal time of the record (µs).
    #[serde(skip)]
    pub first_us: u64,
    /// Largest journal time of the record (µs).
    #[serde(skip)]
    pub last_us: u64,
}

/// Book failure (fixed text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BookError {
    /// The attempt seq counter cannot advance.
    #[error("alert counter overflow")]
    Overflow,
    /// `through` exceeds the highest recorded seq.
    #[error("through is beyond the newest attempt")]
    BeyondNewest,
    /// The acknowledged view belongs to another start (epoch mismatch).
    #[error("the acknowledged view belongs to an earlier start")]
    StaleView,
}

/// Evicted unacknowledged attempts, per kind.
#[derive(Default, Clone, Copy)]
struct Evicted {
    wrong_password: u32,
    locked_out: u32,
    max_seq: u64,
    first_us: Option<u64>,
}

/// What [`AlertBook::record`] did with an attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    /// Stored (new record or coalesced into the newest one).
    Kept,
    /// Replayed from before the start and covered by the loaded marker (rule R): not stored.
    Discarded,
}

/// Bounded alert history of one service start: the unacknowledged records, plus the
/// acknowledged ones of the retention window (GitHub #563).
pub struct AlertBook {
    epoch: AlertsEpoch,
    started_us: u64,
    /// The live floor: `started_us`, lowered by a backward clock step (GitHub #589).
    live_floor_us: u64,
    /// The follower caught up with the journal at least once (GitHub #588).
    caught_up: bool,
    loaded_marker_us: u64,
    records: VecDeque<AlertRecord>,
    /// Acknowledged records, oldest first, at most `MAX_ACKNOWLEDGED_ALERTS` (GitHub #563).
    acknowledged: VecDeque<AlertRecord>,
    next_seq: u64,
    highest_seq: u64,
    ack_high_water_us: u64,
    evicted: Evicted,
}

impl AlertBook {
    /// `acknowledged_until_us`: the marker read from the ack file (0 when absent or
    /// invalid); `started_us`: wall-clock time (µs) of the service start.
    #[must_use]
    pub fn new(acknowledged_until_us: u64, epoch: AlertsEpoch, started_us: u64) -> Self {
        Self {
            epoch,
            started_us,
            live_floor_us: started_us,
            caught_up: false,
            loaded_marker_us: acknowledged_until_us,
            records: VecDeque::with_capacity(MAX_ALERT_HISTORY.saturating_add(1)),
            acknowledged: VecDeque::with_capacity(MAX_ACKNOWLEDGED_ALERTS.saturating_add(1)),
            next_seq: 1,
            highest_seq: 0,
            ack_high_water_us: acknowledged_until_us,
            evicted: Evicted::default(),
        }
    }

    /// Wall-clock time (µs) of the service start.
    #[must_use]
    pub fn started_us(&self) -> u64 {
        self.started_us
    }

    /// The epoch of this book.
    #[must_use]
    pub fn epoch(&self) -> AlertsEpoch {
        self.epoch
    }

    /// The live floor (µs): the service start until a record time below it is observed,
    /// then `now - PUSH_MAX_ATTEMPT_AGE_MS` of that observation (security review 2026-11-10
    /// batch 13, GitHub #589). It never rises.
    #[must_use]
    pub fn live_floor_us(&self) -> u64 {
        self.live_floor_us
    }

    /// Observes the wall clock (µs): a time below the live floor (a backward clock step)
    /// lowers the floor to `now_us - PUSH_MAX_ATTEMPT_AGE_MS`, so an attempt that passes the
    /// age bound is never hidden by the start comparison; a forward step changes nothing.
    pub fn observe_clock(&mut self, now_us: u64) {
        if now_us < self.live_floor_us {
            self.live_floor_us =
                now_us.saturating_sub(PUSH_MAX_ATTEMPT_AGE_MS.saturating_mul(1000));
        }
    }

    /// Bounds the acknowledged high water (and therefore the marker) by `now_us`: a record
    /// dated in the future (clock ahead) never yields a marker after the current time
    /// (GitHub #589).
    pub fn bound_acknowledged_to(&mut self, now_us: u64) {
        self.ack_high_water_us = self.ack_high_water_us.min(now_us);
    }

    /// Records that the follower caught up with the journal (set at every transition to
    /// `active`; it never resets for this book).
    pub fn mark_caught_up(&mut self) {
        self.caught_up = true;
    }

    /// Whether the follower caught up with the journal at least once since the start.
    #[must_use]
    pub fn caught_up(&self) -> bool {
        self.caught_up
    }

    /// Records one attempt (rule R: an attempt replayed from before the start and covered
    /// by the loaded marker is discarded, but still consumes a seq; otherwise it coalesces
    /// into the newest record or starts a new one).
    ///
    /// # Errors
    ///
    /// [`BookError::Overflow`] when the seq counter cannot advance (nothing recorded).
    pub fn record(&mut self, attempt: Attempt) -> Result<Recorded, BookError> {
        let seq = self.next_seq;
        let next = seq.checked_add(1).ok_or(BookError::Overflow)?;
        self.next_seq = next;
        self.highest_seq = seq;
        if attempt.at_us <= self.loaded_marker_us && attempt.at_us < self.live_floor_us {
            // Acknowledged before the restart: listed as acknowledged, never unacknowledged
            // again (GitHub #563).
            if !coalesce_into(self.acknowledged.back_mut(), &attempt, seq) {
                self.acknowledged.push_back(new_record(&attempt, seq));
                self.bound_acknowledged();
            }
            return Ok(Recorded::Discarded);
        }
        if coalesce_into(self.records.back_mut(), &attempt, seq) {
            return Ok(Recorded::Kept);
        }
        self.records.push_back(new_record(&attempt, seq));
        while self.records.len() > MAX_ALERT_HISTORY {
            let Some(oldest) = self.records.pop_front() else {
                break;
            };
            match oldest.kind {
                AttemptKind::WrongPassword => {
                    self.evicted.wrong_password =
                        self.evicted.wrong_password.saturating_add(oldest.count);
                }
                AttemptKind::LockedOut => {
                    self.evicted.locked_out = self.evicted.locked_out.saturating_add(oldest.count);
                }
            }
            self.evicted.max_seq = self.evicted.max_seq.max(oldest.last_seq);
            self.evicted.first_us = Some(
                self.evicted
                    .first_us
                    .map_or(oldest.first_us, |first| first.min(oldest.first_us)),
            );
        }
        Ok(Recorded::Kept)
    }

    /// Acknowledges every record whose `last_seq <= through`, for the current epoch only:
    /// the high water absorbs their newest journal time, then they move from the
    /// unacknowledged history to the acknowledged list (GitHub #563: an acknowledgement never
    /// erases the evidence, whoever sends it).
    ///
    /// # Errors
    ///
    /// [`BookError::StaleView`] when `epoch` differs, [`BookError::BeyondNewest`] when
    /// `through` exceeds the highest recorded seq; nothing changes on either.
    pub fn acknowledge(&mut self, epoch: AlertsEpoch, through: u64) -> Result<(), BookError> {
        if epoch != self.epoch {
            return Err(BookError::StaleView);
        }
        if through == 0 {
            return Ok(());
        }
        if through > self.highest_seq {
            return Err(BookError::BeyondNewest);
        }
        let mut kept = VecDeque::with_capacity(self.records.len());
        while let Some(record) = self.records.pop_front() {
            if record.last_seq <= through {
                self.ack_high_water_us = self.ack_high_water_us.max(record.last_us);
                self.acknowledged.push_back(record);
            } else {
                kept.push_back(record);
            }
        }
        self.records = kept;
        self.bound_acknowledged();
        if through >= self.evicted.max_seq {
            self.evicted = Evicted {
                max_seq: self.evicted.max_seq,
                ..Evicted::default()
            };
        }
        Ok(())
    }

    /// Drops the acknowledged records whose newest attempt is more than
    /// `ACKNOWLEDGED_ALERTS_RETENTION_S` before `now_us` (GitHub #563). A clock step
    /// backwards drops nothing.
    pub fn expire_acknowledged(&mut self, now_us: u64) {
        let retention_us = ACKNOWLEDGED_ALERTS_RETENTION_S.saturating_mul(1_000_000);
        self.acknowledged
            .retain(|record| now_us.saturating_sub(record.last_us) <= retention_us);
    }

    /// Evicts the oldest acknowledged records beyond `MAX_ACKNOWLEDGED_ALERTS`.
    fn bound_acknowledged(&mut self) {
        while self.acknowledged.len() > MAX_ACKNOWLEDGED_ALERTS {
            if self.acknowledged.pop_front().is_none() {
                break;
            }
        }
    }

    /// The marker to persist (rule M): strictly below every attempt known to be
    /// unacknowledged (records, evicted attempts, pending checks), at most the high water.
    #[must_use]
    pub fn marker(&self, oldest_pending_us: Option<u64>) -> u64 {
        let earliest_unacknowledged = self
            .records
            .iter()
            .map(|r| r.first_us)
            .chain(self.evicted.first_us)
            .chain(oldest_pending_us)
            .min();
        match earliest_unacknowledged {
            Some(earliest) => self.ack_high_water_us.min(earliest.saturating_sub(1)),
            None => self.ack_high_water_us,
        }
    }

    /// The view of this book (`reason` is `None`; the runtime fills it for `Unavailable`).
    #[must_use]
    pub fn view(&self, state: AlertsState, lock_screen: LockScreenCoverage) -> AlertsView {
        self.view_with(state, None, Some(lock_screen))
    }

    /// The view with an unavailable reason (used by the alerts runtime of `soos-remote`).
    pub fn view_with(
        &self,
        state: AlertsState,
        reason: Option<UnavailableReason>,
        lock_screen: Option<LockScreenCoverage>,
    ) -> AlertsView {
        let unacknowledged = |kind: AttemptKind| {
            self.records
                .iter()
                .filter(|r| r.kind == kind)
                .fold(0u32, |total, r| total.saturating_add(r.count))
        };
        let newest = self.records.iter().max_by_key(|r| r.last_us);
        AlertsView {
            state,
            reason,
            epoch: Some(self.epoch.to_hex()),
            lock_screen,
            unacknowledged_wrong_password: unacknowledged(AttemptKind::WrongPassword)
                .saturating_add(self.evicted.wrong_password),
            unacknowledged_locked_out: unacknowledged(AttemptKind::LockedOut)
                .saturating_add(self.evicted.locked_out),
            last_unix_ms: newest.map(|r| r.last_unix_ms),
            last_source: newest.map(|r| r.source),
            through: self.highest_seq,
            history: self.records.iter().rev().cloned().collect(),
            acknowledged: self.acknowledged.iter().rev().cloned().collect(),
        }
    }

    /// Test seam: the seq the next recorded attempt receives.
    #[doc(hidden)]
    #[must_use]
    pub fn with_next_seq(mut self, next_seq: u64) -> Self {
        self.next_seq = next_seq;
        self
    }

    /// Test seam: overwrites the `count` of the newest record (no-op without a record).
    #[doc(hidden)]
    pub fn force_newest_count(&mut self, count: u32) {
        if let Some(newest) = self.records.back_mut() {
            newest.count = count;
        }
    }
}

/// Coalesces `attempt` (seq `seq`) into `newest` when source, account and kind match within
/// `ALERT_COALESCE_WINDOW_US`; `false` when it must start a new record.
fn coalesce_into(newest: Option<&mut AlertRecord>, attempt: &Attempt, seq: u64) -> bool {
    let Some(newest) = newest else {
        return false;
    };
    if newest.source != attempt.class
        || newest.account != attempt.account
        || newest.kind != attempt.kind
        || attempt.at_us.abs_diff(newest.last_us) > ALERT_COALESCE_WINDOW_US
    {
        return false;
    }
    newest.count = newest.count.saturating_add(1);
    newest.first_us = newest.first_us.min(attempt.at_us);
    newest.last_us = newest.last_us.max(attempt.at_us);
    newest.last_seq = seq;
    newest.first_unix_ms = newest.first_us / 1000;
    newest.last_unix_ms = newest.last_us / 1000;
    true
}

/// A one-attempt record.
fn new_record(attempt: &Attempt, seq: u64) -> AlertRecord {
    AlertRecord {
        id: seq,
        first_unix_ms: attempt.at_us / 1000,
        last_unix_ms: attempt.at_us / 1000,
        source: attempt.class,
        account: attempt.account,
        kind: attempt.kind,
        count: 1,
        last_seq: seq,
        first_us: attempt.at_us,
        last_us: attempt.at_us,
    }
}

/// Feature state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertsState {
    /// `password_alerts` is off.
    Disabled,
    /// The journal backlog is being read.
    Starting,
    /// Caught up and following.
    Active,
    /// Not working (see the reason); never shown as "no attempts".
    Unavailable,
}

/// Why the feature is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnavailableReason {
    /// The account cannot read the system journal.
    NoJournalAccess,
    /// `journalctl` missing, failed to start, or stopped.
    JournalReaderFailed,
    /// The owner's login could not be resolved.
    OwnerUnresolved,
    /// The attempt counter overflowed.
    Overflow,
    /// The CSPRNG failed when drawing the epoch.
    RngFailed,
}

/// Lock-screen coverage, evaluated at every follower start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LockScreenCoverage {
    /// At least one configured lock-screen program exists as a regular file.
    Monitored,
    /// None does: lock-screen attempts are not monitored.
    NotConfigured,
}

/// JSON of `GET /api/alerts` and of `event: alerts`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AlertsView {
    /// Feature state.
    pub state: AlertsState,
    /// `Some` iff `state == Unavailable`.
    pub reason: Option<UnavailableReason>,
    /// 16 lowercase hex characters; `None` when disabled or without an epoch.
    pub epoch: Option<String>,
    /// `None` when disabled or before the first follower start.
    pub lock_screen: Option<LockScreenCoverage>,
    /// Unacknowledged wrong-password attempts (saturating, evicted included).
    pub unacknowledged_wrong_password: u32,
    /// Unacknowledged attempts while locked out.
    pub unacknowledged_locked_out: u32,
    /// Newest unacknowledged attempt (ms).
    pub last_unix_ms: Option<u64>,
    /// Source of the newest unacknowledged attempt.
    pub last_source: Option<SourceClass>,
    /// Highest attempt seq recorded (0 = none).
    pub through: u64,
    /// Newest first, at most `MAX_ALERT_HISTORY`.
    pub history: Vec<AlertRecord>,
    /// Acknowledged records of the last `ACKNOWLEDGED_ALERTS_RETENTION_S`, newest first, at
    /// most `MAX_ACKNOWLEDGED_ALERTS` (GitHub #563); not counted in the totals.
    pub acknowledged: Vec<AlertRecord>,
}

impl AlertsView {
    /// A view without a book (disabled, or unavailable before a book exists).
    #[must_use]
    pub fn empty(state: AlertsState, reason: Option<UnavailableReason>) -> Self {
        Self {
            state,
            reason,
            epoch: None,
            lock_screen: None,
            unacknowledged_wrong_password: 0,
            unacknowledged_locked_out: 0,
            last_unix_ms: None,
            last_source: None,
            through: 0,
            history: Vec::new(),
            acknowledged: Vec::new(),
        }
    }

    /// The view of a disabled feature.
    #[must_use]
    pub fn disabled() -> Self {
        Self::empty(AlertsState::Disabled, None)
    }
}

/// Settings resolved by `main` (production) or a test.
pub struct AlertSettings {
    /// `None` → `unavailable` / `owner_unresolved`, nothing spawned.
    pub owner_login: Option<OwnerLogin>,
    /// Absolute paths of the trusted lock-screen programs.
    pub lock_screen_programs: Vec<String>,
    /// `None` → acknowledgements live in memory only.
    pub ack_path: Option<PathBuf>,
}

/// Acknowledgement file failure (fixed text; the caller falls back to marker 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AckFileError {
    /// Unreadable, insecure (symlink, mode, owner, not a regular file) or too large.
    #[error("acknowledgement file refused")]
    Refused,
    /// Not the expected JSON object.
    #[error("acknowledgement file malformed")]
    Malformed,
    /// The write failed.
    #[error("acknowledgement file not written")]
    Write,
}

/// On-disk shape of the acknowledgement file.
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct AckFile {
    version: u32,
    acknowledged_until_us: u64,
}

/// The only acknowledgement file version.
const ACK_FILE_VERSION: u32 = 1;

/// Reads the acknowledgement marker: `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, a regular file
/// owned by `owner_uid` with mode exactly `0600`, at most `MAX_ALERTS_ACK_FILE_BYTES`, a JSON
/// object `{"version":1,"acknowledged_until_us":<u64>}`.
///
/// # Errors
///
/// [`AckFileError`] for every invalid file (`Ok(None)` when absent).
pub fn read_ack_file(path: &Path, owner_uid: u32) -> Result<Option<u64>, AckFileError> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags((OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC).bits())
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(AckFileError::Refused),
    };
    let metadata = file.metadata().map_err(|_| AckFileError::Refused)?;
    if !metadata.is_file() || metadata.uid() != owner_uid || metadata.mode() & 0o777 != 0o600 {
        return Err(AckFileError::Refused);
    }
    let limit = u64::try_from(MAX_ALERTS_ACK_FILE_BYTES).unwrap_or(u64::MAX);
    if metadata.len() > limit {
        return Err(AckFileError::Refused);
    }
    let mut bytes = Vec::with_capacity(MAX_ALERTS_ACK_FILE_BYTES.saturating_add(1));
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| AckFileError::Refused)?;
    if bytes.len() > MAX_ALERTS_ACK_FILE_BYTES {
        return Err(AckFileError::Refused);
    }
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(AckFileError::Malformed);
    }
    let parsed: AckFile = serde_json::from_slice(&bytes).map_err(|_| AckFileError::Malformed)?;
    if parsed.version != ACK_FILE_VERSION {
        return Err(AckFileError::Malformed);
    }
    Ok(Some(parsed.acknowledged_until_us))
}

/// Writes the acknowledgement marker atomically (temporary `0600` file with a random
/// suffix, `O_NOFOLLOW`, `fsync`, `rename`, directory `fsync`); a symlink planted at the
/// path is replaced, never written through.
///
/// # Errors
///
/// [`AckFileError::Write`].
pub fn write_ack_file(path: &Path, acknowledged_until_us: u64) -> Result<(), AckFileError> {
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .ok_or(AckFileError::Write)?;
    let bytes = serde_json::to_vec(&AckFile {
        version: ACK_FILE_VERSION,
        acknowledged_until_us,
    })
    .map_err(|_| AckFileError::Write)?;
    write_atomic(path, dir, &bytes, &system_random()).map_err(|_| AckFileError::Write)
}

// ---------------------------------------------------------------------------------------
// Web Push trigger rule
// ---------------------------------------------------------------------------------------

/// Pure (Web Push trigger rule, ADR 2026-10-06 "Web Push Notifications for Failed-Password
/// Alerts Through a Separate Sender Unit"): an attempt is *live* when its journal time is at
/// or after the service start and it is at most `PUSH_MAX_ATTEMPT_AGE_MS` old when recorded.
#[must_use]
pub fn is_live(at_us: u64, started_us: u64, now_us: u64) -> bool {
    at_us >= started_us
        && now_us.saturating_sub(at_us) <= PUSH_MAX_ATTEMPT_AGE_MS.saturating_mul(1000)
}

/// Pure (push trigger after the first catch-up; security review 2026-11-10 batch 13, GitHub
/// #588, amending the Web Push ADR of 2026-10-06): [`is_live`] with the live floor as start
/// or, once the follower has caught up with the journal (`caught_up`), any attempt at or
/// after the floor whatever its age, so a lagging reader delays a push but cannot suppress
/// it. Before the first catch-up the rule is exactly [`is_live`] (the replay is never pushed).
#[must_use]
pub fn is_pushable(at_us: u64, floor_us: u64, now_us: u64, caught_up: bool) -> bool {
    is_live(at_us, floor_us, now_us) || (caught_up && at_us >= floor_us)
}

// ---------------------------------------------------------------------------------------
// Lock-screen resolution (security review 2026-11-10 batch 13, GitHub #590; GitHub #743)
// ---------------------------------------------------------------------------------------

/// The canonical form of a lock-screen path when it is a regular file usable as an `_EXE`
/// value (valid UTF-8, no control byte, no ` (deleted)` suffix); `None` otherwise.
fn canonical_program(path: &str) -> Option<String> {
    let canonical = std::fs::canonicalize(path).ok()?;
    if !std::fs::metadata(&canonical).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let canonical = canonical.into_os_string().into_string().ok()?;
    let usable = !canonical.ends_with(EXE_DELETED_SUFFIX)
        && !canonical.bytes().any(|b| b < 0x20 || b == 0x7f);
    usable.then_some(canonical)
}

/// The trusted lock-screen `_EXE` values (security review 2026-11-10 batch 13, GitHub #590):
/// every configured entry (at most `MAX_LOCK_SCREEN_PROGRAMS`) followed, when it resolves to
/// a regular file, by its canonical path (not repeated when equal). journald's `_EXE` is the
/// kernel-resolved path, so a symlink, a usr-merge alias, `//` or `/./` can only match
/// through its canonical form; the raw entry stays (harmless, and usable once it appears).
/// Used for the initial trust context; the follower then re-resolves the list every
/// `LOCK_SCREEN_RERESOLVE_MS` with [`reresolve_lock_screen_programs`] (GitHub #743).
#[must_use]
pub fn resolve_lock_screen_programs(configured: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(MAX_LOCK_SCREEN_PROGRAMS.saturating_mul(2));
    for raw in configured.iter().take(MAX_LOCK_SCREEN_PROGRAMS) {
        out.push(raw.clone());
        if let Some(canonical) = canonical_program(raw) {
            if canonical != *raw {
                out.push(canonical);
            }
        }
    }
    out
}

/// Canonical lock-screen targets remembered per configured entry across re-resolutions
/// (GitHub #743, spec `AI/architect_spec_intruder_alarm.md` §1a.3): one queue per configured
/// index (at most `MAX_LOCK_SCREEN_PROGRAMS`), newest first, deduplicated, at most
/// `MAX_CANONICAL_HISTORY` targets each, the current one included. No `Debug`: the targets
/// are paths that may name the account.
#[derive(Clone, Default)]
pub struct LockScreenHistory {
    per_entry: Vec<VecDeque<String>>,
}

/// One re-resolution: the trusted list, the next history and the coverage computed from the
/// configured entries' current targets only (R3; remembered targets never count).
#[must_use]
pub fn reresolve_with_coverage(
    configured: &[String],
    previous: &LockScreenHistory,
) -> (Vec<String>, LockScreenHistory, LockScreenCoverage) {
    let mut out = Vec::with_capacity(MAX_TRUSTED_LOCK_SCREEN_EXES);
    let mut per_entry = Vec::with_capacity(MAX_LOCK_SCREEN_PROGRAMS);
    let mut monitored = false;
    for (index, raw) in configured.iter().take(MAX_LOCK_SCREEN_PROGRAMS).enumerate() {
        let mut targets: VecDeque<String> = VecDeque::with_capacity(MAX_CANONICAL_HISTORY);
        if let Some(current) = canonical_program(raw) {
            monitored = true;
            targets.push_back(current);
        }
        if let Some(remembered) = previous.per_entry.get(index) {
            for target in remembered.iter().take(MAX_CANONICAL_HISTORY) {
                if targets.len() >= MAX_CANONICAL_HISTORY {
                    break;
                }
                if targets.contains(target) {
                    continue;
                }
                // Kept only while it is still a usable regular file and its own canonical
                // path: anything else can never equal a kernel-resolved `_EXE`.
                if canonical_program(target).as_deref() == Some(target.as_str()) {
                    targets.push_back(target.clone());
                }
            }
        }
        targets.truncate(MAX_CANONICAL_HISTORY);
        out.push(raw.clone());
        out.extend(targets.iter().filter(|target| *target != raw).cloned());
        per_entry.push(targets);
    }
    out.truncate(MAX_TRUSTED_LOCK_SCREEN_EXES);
    let coverage = if monitored {
        LockScreenCoverage::Monitored
    } else {
        LockScreenCoverage::NotConfigured
    };
    (out, LockScreenHistory { per_entry }, coverage)
}

/// Re-resolves the configured lock-screen entries against the remembered targets (GitHub
/// #743, spec §1a.3). Each configured entry (at most `MAX_LOCK_SCREEN_PROGRAMS`) is pushed
/// raw, then its current canonical target (when it is a usable regular file) and the targets
/// remembered for it in `previous`, newest first, deduplicated, at most
/// `MAX_CANONICAL_HISTORY` per entry. A remembered target that is no longer a usable regular
/// file equal to its canonical path is dropped. The list is at most
/// `MAX_TRUSTED_LOCK_SCREEN_EXES` long.
#[must_use]
pub fn reresolve_lock_screen_programs(
    configured: &[String],
    previous: &LockScreenHistory,
) -> (Vec<String>, LockScreenHistory) {
    let (list, history, _) = reresolve_with_coverage(configured, previous);
    (list, history)
}

/// Lock-screen coverage (GitHub #590): `Monitored` iff at least one entry is a regular file
/// equal to its own canonical path (only such a path can equal journald's `_EXE`); no path
/// is ever echoed; a failure counts as absent.
#[must_use]
pub fn lock_screen_coverage(programs: &[String]) -> LockScreenCoverage {
    let monitored = programs
        .iter()
        .take(MAX_TRUSTED_LOCK_SCREEN_EXES)
        .any(|path| canonical_program(path).is_some_and(|canonical| canonical == *path));
    if monitored {
        LockScreenCoverage::Monitored
    } else {
        LockScreenCoverage::NotConfigured
    }
}
