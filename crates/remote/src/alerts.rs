//! Failed-password alerts: the shared runtime and the journal follower task (ADR 2026-10-06
//! "Failed-Password Alerts in `soos-remote` From the System Journal", architect spec
//! `AI/architect_spec_remote_auth_alerts.md` §4, §5, §6.1).
//!
//! The correlator, the bounded history, the view types and the acknowledgement marker file
//! live in `soos-password-alerts` (GitHub #671 PR 9, ADR 2026-12-12 "Extraction of
//! `soos-password-alerts` From `soos-remote`") and are re-exported here at their former paths.
//! This module keeps:
//!
//! - [`is_live`] / [`is_pushable`]: the Web Push trigger rule.
//! - The lock-screen resolution ([`resolve_lock_screen_programs`],
//!   [`reresolve_lock_screen_programs`], [`lock_screen_coverage`]).
//! - The follower task and the shared runtime used by `server.rs`.
//!
//! O-2: nothing here carries, stores, logs or displays typed text, any part, length or hash
//! of it; the view holds only time, source class, account class, kind and count. This
//! module never logs through `tracing`: state transitions go through the fixed-text audit
//! events of `audit.rs`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

pub use soos_password_alerts::alerts::{
    read_ack_file, write_ack_file, AckFileError, AlertBook, AlertRecord, AlertSettings,
    AlertsEpoch, AlertsState, AlertsView, Attempt, AttemptKind, BookError, Correlator,
    LockScreenCoverage, Recorded, UnavailableReason,
};

use crate::audit;
use crate::auth::RandomSource;
use crate::journal::{
    classify_entry, parse_entry, FollowStart, JournalCursor, JournalError, JournalLines,
    JournalSource, LineRead, TrustContext,
};
use crate::server::UnixClock;
use crate::{
    ALERTS_MARKER_FLUSH_MIN_INTERVAL_MS, HISTORY_REBUILD_WINDOW_S, JOURNAL_BATCH_PAUSE_MS,
    JOURNAL_IDLE_TICK_MS, JOURNAL_LAG_MAX_MS, JOURNAL_LINES_PER_BATCH, JOURNAL_RESTART_MAX_MS,
    JOURNAL_RESTART_MIN_MS, JOURNAL_STABLE_RUN_MS, LOCK_SCREEN_RERESOLVE_MS, MAX_CANONICAL_HISTORY,
    MAX_LOCK_SCREEN_PROGRAMS, MAX_TRUSTED_LOCK_SCREEN_EXES, PUSH_MAX_ATTEMPT_AGE_MS,
};

// ---------------------------------------------------------------------------------------
// Runtime shared with `server.rs` and the follower task (spec §5)
// ---------------------------------------------------------------------------------------

/// Mutable state behind the runtime's mutex (never held across an await or a file write).
struct RuntimeState {
    book: Option<AlertBook>,
    correlator: Correlator,
    state: AlertsState,
    reason: Option<UnavailableReason>,
    coverage: Option<LockScreenCoverage>,
}

/// Marker persistence state (its own mutex: compute, write and record form one section).
struct FlushState {
    last_written: u64,
    write_failed: bool,
    pending: bool,
    last_flush: Option<Instant>,
}

/// Why an acknowledgement was refused after the header checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AckRefusal {
    /// No book (RNG failure) or a poisoned mutex → `503 unavailable`.
    Unavailable,
    /// Epoch mismatch → `409 stale_view`.
    StaleView,
    /// `through` beyond the newest attempt → `400 bad_request`.
    BeyondNewest,
}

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

/// Receives each live attempt the book kept. Called by `AlertsRuntime::deliver_live` after
/// the alerts runtime mutex is released, so the push scheduler mutex is never taken under it;
/// it must not block, await or do I/O.
pub(crate) type LiveAttemptSink = Arc<dyn Fn(Attempt) + Send + Sync>;

/// The alert state shared by the server routes, the event streams and the follower.
pub(crate) struct AlertsRuntime {
    /// Web Push trigger (only when push is active).
    live_sink: Option<LiveAttemptSink>,
    /// Intruder alarm trigger (GitHub #743; only when `intruder_alarm` is on), independent of
    /// push.
    intruder_sink: Option<LiveAttemptSink>,
    inner: Mutex<RuntimeState>,
    flush: Mutex<FlushState>,
    /// Bumped on every visible change; streams subscribe.
    version: watch::Sender<u64>,
    /// Last acknowledgement that reached the rate gate.
    pub(crate) ack_gate: tokio::sync::Mutex<Option<Instant>>,
    ack_path: Option<PathBuf>,
    clock: UnixClock,
}

impl AlertsRuntime {
    /// Set-up at service start: draws the epoch, reads the ack file, creates the book.
    /// Returns the runtime and, when a follower must run, its plan. `wired == false`
    /// (enabled without a journal source) is `unavailable` / `journal_reader_failed`.
    pub(crate) fn setup(
        settings: Option<&AlertSettings>,
        random: &RandomSource,
        clock: UnixClock,
        file_owner_uid: u32,
        owner_uid: u32,
        live_sink: Option<LiveAttemptSink>,
        intruder_sink: Option<LiveAttemptSink>,
    ) -> (Arc<Self>, Option<TrustContext>) {
        let mut inner = RuntimeState {
            book: None,
            correlator: Correlator::new(),
            state: AlertsState::Starting,
            reason: None,
            coverage: None,
        };
        let mut last_written = 0;
        let mut context = None;
        let ack_path = settings.and_then(|s| s.ack_path.clone());
        match AlertsEpoch::draw(random) {
            Err(_) => {
                inner.state = AlertsState::Unavailable;
                inner.reason = Some(UnavailableReason::RngFailed);
                audit::alerts_unavailable();
            }
            Ok(epoch) => {
                let marker = match ack_path
                    .as_deref()
                    .map(|p| read_ack_file(p, file_owner_uid))
                {
                    Some(Ok(Some(marker))) => marker,
                    Some(Err(_)) => {
                        audit::alerts_ack_not_persisted();
                        0
                    }
                    Some(Ok(None)) | None => 0,
                };
                let started_us = clock().saturating_mul(1000);
                // A marker after the start (written while the clock ran ahead) would hide
                // genuine attempts until real time passes it: invalid, like an unreadable file
                // (GitHub #589).
                let marker = if marker > started_us {
                    audit::alerts_ack_not_persisted();
                    0
                } else {
                    marker
                };
                last_written = marker;
                inner.book = Some(AlertBook::new(marker, epoch, started_us));
                let owner = settings.and_then(|s| s.owner_login.clone().map(|login| (s, login)));
                match (settings, owner) {
                    (None, _) => {
                        inner.state = AlertsState::Unavailable;
                        inner.reason = Some(UnavailableReason::JournalReaderFailed);
                        audit::alerts_unavailable();
                    }
                    (Some(_), None) => {
                        inner.state = AlertsState::Unavailable;
                        inner.reason = Some(UnavailableReason::OwnerUnresolved);
                        audit::alerts_unavailable();
                    }
                    (Some(_), Some((settings, owner_login))) => {
                        context = Some(TrustContext {
                            owner_uid,
                            owner_login,
                            lock_screen_programs: resolve_lock_screen_programs(
                                &settings.lock_screen_programs,
                            ),
                        });
                    }
                }
            }
        }
        let runtime = Arc::new(Self {
            live_sink,
            intruder_sink,
            inner: Mutex::new(inner),
            flush: Mutex::new(FlushState {
                last_written,
                write_failed: false,
                pending: false,
                last_flush: None,
            }),
            version: watch::Sender::new(0),
            ack_gate: tokio::sync::Mutex::new(None),
            ack_path,
            clock,
        });
        (runtime, context)
    }

    fn now_us(&self) -> u64 {
        (self.clock)().saturating_mul(1000)
    }

    fn lock_inner(&self) -> Option<MutexGuard<'_, RuntimeState>> {
        self.inner.lock().ok()
    }

    /// A receiver of the version counter (streams).
    pub(crate) fn subscribe(&self) -> watch::Receiver<u64> {
        self.version.subscribe()
    }

    fn bump(&self) {
        self.version.send_modify(|v| *v = v.wrapping_add(1));
    }

    /// The current view, cloned under the mutex; a poisoned mutex is `unavailable`.
    pub(crate) fn view(&self) -> AlertsView {
        let now_us = self.now_us();
        let Some(mut inner) = self.lock_inner() else {
            return AlertsView::empty(
                AlertsState::Unavailable,
                Some(UnavailableReason::JournalReaderFailed),
            );
        };
        let reason = if inner.state == AlertsState::Unavailable {
            inner.reason
        } else {
            None
        };
        let (state, coverage) = (inner.state, inner.coverage);
        match inner.book.as_mut() {
            Some(book) => {
                // The acknowledged list past its retention window is dropped (GitHub #563).
                book.expire_acknowledged(now_us);
                book.view_with(state, reason, coverage)
            }
            None => {
                let mut view = AlertsView::empty(inner.state, reason);
                view.lock_screen = inner.coverage;
                view
            }
        }
    }

    /// Changes the state; audit events once per transition; bumps the version.
    fn set_state(
        &self,
        inner: &mut RuntimeState,
        state: AlertsState,
        reason: Option<UnavailableReason>,
    ) {
        if inner.state == state && inner.reason == reason {
            return;
        }
        let was = inner.state;
        inner.state = state;
        inner.reason = reason;
        if state == AlertsState::Unavailable && was != AlertsState::Unavailable {
            audit::alerts_unavailable();
        }
        if state == AlertsState::Active {
            if let Some(book) = inner.book.as_mut() {
                book.mark_caught_up();
            }
            if was != AlertsState::Active {
                audit::alerts_active();
            }
        }
        self.bump();
    }

    fn set_state_locked(&self, state: AlertsState, reason: Option<UnavailableReason>) {
        if let Some(mut inner) = self.lock_inner() {
            self.set_state(&mut inner, state, reason);
        }
    }

    /// Rule P: computes the marker and writes it when it differs from the last written
    /// value (`force`: at once; otherwise at most once per
    /// `ALERTS_MARKER_FLUSH_MIN_INTERVAL_MS`). The book mutex is released before the write;
    /// compute, write and record are serialised by the flush mutex (no await inside).
    fn flush(&self, force: bool) {
        let Ok(mut flush) = self.flush.lock() else {
            return;
        };
        let marker = {
            let Some(inner) = self.lock_inner() else {
                return;
            };
            let Some(book) = inner.book.as_ref() else {
                return;
            };
            // Never a marker after the current time (GitHub #589).
            book.marker(inner.correlator.oldest_pending_us())
                .min(self.now_us())
        };
        if marker == flush.last_written {
            flush.pending = false;
            return;
        }
        let Some(path) = self.ack_path.as_deref() else {
            flush.last_written = marker;
            flush.pending = false;
            return;
        };
        let now = Instant::now();
        let throttled = flush.last_flush.is_some_and(|last| {
            now.duration_since(last) < Duration::from_millis(ALERTS_MARKER_FLUSH_MIN_INTERVAL_MS)
        });
        if !force && throttled {
            flush.pending = true;
            return;
        }
        flush.last_flush = Some(now);
        flush.pending = false;
        match write_ack_file(path, marker) {
            Ok(()) => {
                flush.last_written = marker;
                flush.write_failed = false;
            }
            Err(_) => {
                if !flush.write_failed {
                    audit::alerts_ack_not_persisted();
                }
                flush.write_failed = true;
            }
        }
    }

    fn flush_pending(&self) -> bool {
        self.flush.lock().is_ok_and(|flush| flush.pending)
    }

    /// Applies an acknowledgement and persists the marker (a write failure keeps the
    /// in-memory acknowledgement).
    pub(crate) fn acknowledge(
        &self,
        epoch: AlertsEpoch,
        through: u64,
    ) -> Result<AlertsView, AckRefusal> {
        {
            let Some(mut inner) = self.lock_inner() else {
                return Err(AckRefusal::Unavailable);
            };
            let Some(book) = inner.book.as_mut() else {
                return Err(AckRefusal::Unavailable);
            };
            match book.acknowledge(epoch, through) {
                Ok(()) => book.bound_acknowledged_to(self.now_us()),
                Err(BookError::StaleView) => return Err(AckRefusal::StaleView),
                Err(BookError::BeyondNewest | BookError::Overflow) => {
                    return Err(AckRefusal::BeyondNewest)
                }
            }
        }
        self.flush(true);
        self.bump();
        Ok(self.view())
    }

    /// Records attempts; `true` on seq overflow (the state is then `unavailable` /
    /// `overflow`). The live attempts are returned instead of being handed to the live sink
    /// here: the caller passes them to [`AlertsRuntime::deliver_live`] after releasing the
    /// `inner` mutex, so the sink (which takes the push scheduler lock) never runs under it.
    fn record(&self, inner: &mut RuntimeState, attempts: Vec<Attempt>) -> (bool, Vec<Attempt>) {
        let mut changed = false;
        let mut overflow = false;
        let now_us = self.now_us();
        let mut live = Vec::new();
        for attempt in attempts {
            let Some(book) = inner.book.as_mut() else {
                break;
            };
            book.observe_clock(now_us);
            match book.record(attempt) {
                Err(_) => {
                    overflow = true;
                    break;
                }
                Ok(Recorded::Discarded) => {}
                Ok(Recorded::Kept) => {
                    changed = true;
                    if (self.live_sink.is_some() || self.intruder_sink.is_some())
                        && is_pushable(
                            attempt.at_us,
                            book.live_floor_us(),
                            now_us,
                            book.caught_up(),
                        )
                    {
                        live.push(attempt);
                    }
                }
            }
        }
        if overflow {
            self.set_state(
                inner,
                AlertsState::Unavailable,
                Some(UnavailableReason::Overflow),
            );
        } else if changed {
            self.bump();
        }
        (overflow, live)
    }

    /// Hands live attempts to the live sink; called with no runtime mutex held.
    fn deliver_live(&self, live: Vec<Attempt>) {
        for attempt in live {
            if let Some(sink) = &self.live_sink {
                sink(attempt);
            }
            if let Some(sink) = &self.intruder_sink {
                sink(attempt);
            }
        }
    }

    /// The feature state and the lock-screen coverage, for the intruder alarm status (GitHub
    /// #743); a poisoned mutex is `unavailable`.
    pub(crate) fn state_and_coverage(&self) -> (AlertsState, Option<LockScreenCoverage>) {
        self.lock_inner()
            .map_or((AlertsState::Unavailable, None), |inner| {
                (inner.state, inner.coverage)
            })
    }

    fn set_coverage(&self, coverage: LockScreenCoverage) {
        if let Some(mut inner) = self.lock_inner() {
            if inner.coverage != Some(coverage) {
                inner.coverage = Some(coverage);
                self.bump();
            }
        }
    }
}

/// The canonical form of a lock-screen path when it is a regular file usable as an `_EXE`
/// value (valid UTF-8, no control byte, no ` (deleted)` suffix); `None` otherwise.
fn canonical_program(path: &str) -> Option<String> {
    let canonical = std::fs::canonicalize(path).ok()?;
    if !std::fs::metadata(&canonical).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let canonical = canonical.into_os_string().into_string().ok()?;
    let usable = !canonical.ends_with(crate::journal::EXE_DELETED_SUFFIX)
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
fn reresolve_with_coverage(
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

/// The unavailable reason of a journal failure.
fn reason_of(err: JournalError) -> UnavailableReason {
    match err {
        JournalError::NoAccess => UnavailableReason::NoJournalAccess,
        JournalError::NotFound | JournalError::Spawn | JournalError::ProbeTimeout => {
            UnavailableReason::JournalReaderFailed
        }
    }
}

/// Doubles the backoff up to `JOURNAL_RESTART_MAX_MS`.
fn next_backoff(backoff: Duration) -> Duration {
    backoff
        .saturating_mul(2)
        .min(Duration::from_millis(JOURNAL_RESTART_MAX_MS))
}

/// `from + after`, or `from` when not representable (fail-closed: fires at once).
fn later(from: Instant, after: Duration) -> Instant {
    from.checked_add(after).unwrap_or(from)
}

/// Where the next follower starts, and which entries it skips.
struct Resume {
    first: bool,
    cursor: Option<JournalCursor>,
    last_seen_us: Option<u64>,
}

impl Resume {
    fn next_start(&self, now_us: u64) -> (FollowStart, Option<u64>) {
        if self.first {
            let since = (now_us / 1_000_000).saturating_sub(HISTORY_REBUILD_WINDOW_S);
            return (FollowStart::Since { unix_s: since }, None);
        }
        if let Some(cursor) = self.cursor.clone() {
            return (FollowStart::AfterCursor(cursor), None);
        }
        let last = self.last_seen_us.unwrap_or(0);
        (
            FollowStart::Since {
                unix_s: last / 1_000_000,
            },
            self.last_seen_us,
        )
    }
}

/// How one follower run ended.
enum RunEnd {
    /// The child ended (EOF or read error).
    Ended { got_line: bool },
    /// The attempt counter overflowed: the follower stops for good.
    Overflow,
}

/// Processes one parsed line; returns `true` on overflow.
fn process_line(
    runtime: &AlertsRuntime,
    context: &TrustContext,
    line: &[u8],
    follow: &mut FollowRun,
    resume: &mut Resume,
) -> bool {
    let Ok(entry) = parse_entry(line) else {
        return false;
    };
    if follow
        .skip_through_us
        .is_some_and(|skip| entry.realtime_us <= skip)
    {
        return false;
    }
    resume.last_seen_us = Some(
        resume
            .last_seen_us
            .map_or(entry.realtime_us, |last| last.max(entry.realtime_us)),
    );
    if let Some(cursor) = entry.cursor.clone() {
        resume.cursor = Some(cursor);
    }
    follow.newest_us = follow.newest_us.max(entry.realtime_us);
    let (overflow, live) = {
        let Some(mut inner) = runtime.lock_inner() else {
            return false;
        };
        // Lag (GitHub #588): an `active` view returns to `starting` while the reader reads
        // entries more than `JOURNAL_LAG_MAX_MS` old, and becomes `active` again at an entry
        // newer than the spawn and at most half that old (hysteresis), or at an idle tick.
        let lag_us = runtime.now_us().saturating_sub(entry.realtime_us);
        let lag_max_us = JOURNAL_LAG_MAX_MS.saturating_mul(1000);
        if inner.state == AlertsState::Active && lag_us > lag_max_us {
            runtime.set_state(&mut inner, AlertsState::Starting, None);
        } else if entry.realtime_us >= follow.started_us
            && inner.state == AlertsState::Starting
            && lag_us <= lag_max_us / 2
        {
            runtime.set_state(&mut inner, AlertsState::Active, None);
        }
        let mut attempts = Vec::new();
        if let Some(signal) = classify_entry(&entry, context) {
            attempts.extend(inner.correlator.push(signal));
        }
        attempts.extend(inner.correlator.expire(follow.newest_us));
        runtime.record(&mut inner, attempts)
    };
    runtime.deliver_live(live);
    drop(entry);
    if !overflow {
        runtime.flush(false);
    }
    overflow
}

/// The idle tick: catch-up (`Starting` → `Active`), expiry with the wall clock, pending
/// marker flush. Returns `true` on overflow.
fn idle_tick(runtime: &AlertsRuntime) -> bool {
    let now_us = runtime.now_us();
    let (overflow, live) = {
        let Some(mut inner) = runtime.lock_inner() else {
            return false;
        };
        if inner.state == AlertsState::Starting {
            runtime.set_state(&mut inner, AlertsState::Active, None);
        }
        let attempts = inner.correlator.expire(now_us);
        runtime.record(&mut inner, attempts)
    };
    runtime.deliver_live(live);
    if !overflow {
        let force = runtime.flush_pending();
        runtime.flush(force);
    }
    overflow
}

/// Per-run state of one follower.
struct FollowRun {
    started_us: u64,
    skip_through_us: Option<u64>,
    newest_us: u64,
}

/// The lock-screen re-resolution state of the follower task (GitHub #743, spec §1a.3). It
/// lives outside the restart loop, so remembered targets survive follower restarts; it is
/// owned by the follower task alone (no lock).
struct LockScreenRefresh {
    /// The validated configured entries (`AlertSettings.lock_screen_programs`).
    configured: Vec<String>,
    history: LockScreenHistory,
    last: Instant,
}

impl LockScreenRefresh {
    fn new(configured: Vec<String>) -> Self {
        Self {
            configured,
            history: LockScreenHistory::default(),
            last: Instant::now(),
        }
    }

    /// Re-resolves now (inline, bounded `canonicalize`/`metadata` calls), replaces the trusted
    /// list and updates the coverage (bumped only on a change).
    fn run(&mut self, runtime: &AlertsRuntime, context: &mut TrustContext) {
        let (list, history, coverage) = reresolve_with_coverage(&self.configured, &self.history);
        context.lock_screen_programs = list;
        self.history = history;
        self.last = Instant::now();
        runtime.set_coverage(coverage);
    }

    /// Re-resolves once `LOCK_SCREEN_RERESOLVE_MS` has passed since the last re-resolution.
    fn run_if_due(&mut self, runtime: &AlertsRuntime, context: &mut TrustContext) {
        let interval = Duration::from_millis(LOCK_SCREEN_RERESOLVE_MS);
        if Instant::now().saturating_duration_since(self.last) >= interval {
            self.run(runtime, context);
        }
    }
}

/// Reads one follower until it ends (bounded batches, idle ticks).
async fn run_lines(
    runtime: &AlertsRuntime,
    context: &mut TrustContext,
    refresh: &mut LockScreenRefresh,
    lines: &mut dyn JournalLines,
    follow: &mut FollowRun,
    resume: &mut Resume,
) -> RunEnd {
    let idle = Duration::from_millis(JOURNAL_IDLE_TICK_MS);
    let mut idle_at = later(Instant::now(), idle);
    let mut got_line = false;
    let mut in_batch = 0usize;
    loop {
        let read = tokio::select! {
            read = lines.next_line() => Some(read),
            () = tokio::time::sleep_until(idle_at) => None,
        };
        let Some(read) = read else {
            idle_at = later(Instant::now(), idle);
            refresh.run_if_due(runtime, context);
            if idle_tick(runtime) {
                return RunEnd::Overflow;
            }
            continue;
        };
        idle_at = later(Instant::now(), idle);
        match read {
            LineRead::End => return RunEnd::Ended { got_line },
            LineRead::Overlong => {
                got_line = true;
                refresh.run_if_due(runtime, context);
            }
            LineRead::Line(bytes) => {
                got_line = true;
                // Before the line is classified: the line that crosses the interval is
                // already judged against the re-resolved list (R2).
                refresh.run_if_due(runtime, context);
                if process_line(runtime, context, &bytes, follow, resume) {
                    return RunEnd::Overflow;
                }
            }
        }
        in_batch = in_batch.saturating_add(1);
        if in_batch >= JOURNAL_LINES_PER_BATCH {
            in_batch = 0;
            tokio::time::sleep(Duration::from_millis(JOURNAL_BATCH_PAUSE_MS)).await;
            idle_at = later(Instant::now(), idle);
        }
    }
}

/// The follower task: probe, follow, catch up, restart with backoff. Never returns while
/// the server runs (after a seq overflow it parks forever); aborted at shutdown, which
/// drops (kills) the child. `configured` is the validated `lock_screen_programs` list,
/// re-resolved at each follower start and every `LOCK_SCREEN_RERESOLVE_MS` during a run
/// (GitHub #743).
pub(crate) async fn run_follower(
    runtime: Arc<AlertsRuntime>,
    source: Arc<dyn JournalSource>,
    mut context: TrustContext,
    configured: Vec<String>,
) {
    let min_backoff = Duration::from_millis(JOURNAL_RESTART_MIN_MS);
    let mut backoff = min_backoff;
    let mut resume = Resume {
        first: true,
        cursor: None,
        last_seen_us: None,
    };
    let mut refresh = LockScreenRefresh::new(configured);
    loop {
        refresh.run(&runtime, &mut context);
        if let Err(err) = source.probe().await {
            runtime.set_state_locked(AlertsState::Unavailable, Some(reason_of(err)));
            tokio::time::sleep(backoff).await;
            backoff = next_backoff(backoff);
            continue;
        }
        runtime.set_state_locked(AlertsState::Starting, None);
        let (start, skip_through_us) = resume.next_start(runtime.now_us());
        let by_cursor = matches!(start, FollowStart::AfterCursor(_));
        let mut lines = match source.follow(start).await {
            Ok(lines) => lines,
            Err(err) => {
                runtime.set_state_locked(AlertsState::Unavailable, Some(reason_of(err)));
                tokio::time::sleep(backoff).await;
                backoff = next_backoff(backoff);
                continue;
            }
        };
        resume.first = false;
        let mut follow = FollowRun {
            started_us: runtime.now_us(),
            skip_through_us,
            newest_us: 0,
        };
        let run_started = Instant::now();
        let end = run_lines(
            &runtime,
            &mut context,
            &mut refresh,
            lines.as_mut(),
            &mut follow,
            &mut resume,
        )
        .await;
        drop(lines);
        let got_line = match end {
            RunEnd::Overflow => {
                // The state is already `unavailable` / `overflow`; stop for good without
                // ending `serve`.
                std::future::pending::<()>().await;
                return;
            }
            RunEnd::Ended { got_line } => got_line,
        };
        let ran = run_started.elapsed();
        if by_cursor && !got_line && ran < Duration::from_secs(1) {
            resume.cursor = None;
        }
        runtime.set_state_locked(
            AlertsState::Unavailable,
            Some(UnavailableReason::JournalReaderFailed),
        );
        if ran >= Duration::from_millis(JOURNAL_STABLE_RUN_MS) {
            backoff = min_backoff;
        }
        tokio::time::sleep(backoff).await;
        backoff = next_backoff(backoff);
    }
}
