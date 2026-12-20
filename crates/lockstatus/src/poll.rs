//! Polling cadence, error back-off and the `--watch` loop.

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use crate::alarm::ALARM_WATCH_POLL_MS;
use crate::face::{shared_fetch_face, FaceSupport, FaceView};
use crate::format::json_with_options;
use crate::shared::{boottime_now_ms, shared_fetch, Source};
use crate::view::{LockView, Presented};
use crate::{ERROR_BACKOFF_MS, EXCHANGE_BUDGET_MS, MAX_POLL_INTERVAL_MS, MIN_POLL_INTERVAL_MS};

/// Clamps a requested poll interval into `[MIN_POLL_INTERVAL_MS, MAX_POLL_INTERVAL_MS]`.
#[must_use]
pub fn clamp_interval_ms(requested: u64) -> u64 {
    requested.clamp(MIN_POLL_INTERVAL_MS, MAX_POLL_INTERVAL_MS)
}

/// Consecutive-failure back-off (`ERROR_BACKOFF_MS`).
#[derive(Debug, Clone, Default)]
pub struct Backoff {
    failures: u32,
}

impl Backoff {
    /// Delay before the next poll: `interval` after a success (which resets the back-off), else
    /// the larger of `interval` and the back-off step of this failure count.
    pub fn next_delay(&mut self, interval: Duration, ok: bool) -> Duration {
        if ok {
            self.failures = 0;
            return interval;
        }
        self.failures = self.failures.saturating_add(1);
        let step = usize::try_from(self.failures)
            .unwrap_or(usize::MAX)
            .min(ERROR_BACKOFF_MS.len())
            .saturating_sub(1);
        let backoff = ERROR_BACKOFF_MS.get(step).copied().unwrap_or(0);
        interval.max(Duration::from_millis(backoff))
    }
}

/// Polls the user's lock state through [`crate::shared::shared_fetch`].
#[derive(Debug)]
pub struct Poller {
    socket: PathBuf,
    runtime_dir: Option<PathBuf>,
    uid: u32,
    interval: Duration,
    backoff: Backoff,
    last: LockView,
}

impl Poller {
    /// A poller of `uid` through `socket`, coordinated in `runtime_dir`; the interval is clamped.
    #[must_use]
    pub fn new(socket: PathBuf, runtime_dir: Option<PathBuf>, uid: u32, interval_ms: u64) -> Self {
        Self {
            socket,
            runtime_dir,
            uid,
            interval: Duration::from_millis(clamp_interval_ms(interval_ms)),
            backoff: Backoff::default(),
            last: LockView::UNAVAILABLE,
        }
    }

    /// The clamped poll interval.
    #[must_use]
    pub fn interval(&self) -> Duration {
        self.interval
    }

    /// One poll: the view and the delay before the next poll. A busy coordination lock returns
    /// the previous view (unavailable before the first answer).
    pub fn poll(&mut self) -> (LockView, Duration) {
        let outcome = shared_fetch(
            self.runtime_dir.as_deref(),
            &self.socket,
            self.uid,
            Duration::from_millis(EXCHANGE_BUDGET_MS),
            &boottime_now_ms,
        );
        // Only a failed daemon exchange backs off; a cached answer, a busy lock or a missing
        // runtime directory never counts as a daemon failure.
        let ok = outcome.source != Source::Daemon || outcome.view.available();
        let delay = self.backoff.next_delay(self.interval, ok);
        // A busy coordination lock obtained no answer at all: keep the last view (no
        // Scanning -> Idle -> Scanning flicker while another client of the user is polling).
        if outcome.source != Source::LockBusy {
            self.last = outcome.view;
        }
        (self.last, delay)
    }
}

/// Polls the user's lock state and the face-in-view bit through
/// [`crate::face::shared_fetch_face`] (`--watch --eyes`, GitHub #840): the cadence, back-off
/// and busy-lock rules of [`Poller`].
#[derive(Debug)]
pub struct FacePoller {
    socket: PathBuf,
    runtime_dir: Option<PathBuf>,
    uid: u32,
    interval: Duration,
    backoff: Backoff,
    support: FaceSupport,
    last: FaceView,
}

impl FacePoller {
    /// A poller of `uid` through `socket`, coordinated in `runtime_dir`; the interval is clamped.
    #[must_use]
    pub fn new(socket: PathBuf, runtime_dir: Option<PathBuf>, uid: u32, interval_ms: u64) -> Self {
        Self {
            socket,
            runtime_dir,
            uid,
            interval: Duration::from_millis(clamp_interval_ms(interval_ms)),
            backoff: Backoff::default(),
            support: FaceSupport::new(),
            last: FaceView::UNAVAILABLE,
        }
    }

    /// One poll: the view, the bit and the delay before the next poll. A busy coordination lock
    /// returns the previous result (unavailable before the first answer).
    pub fn poll(&mut self) -> (FaceView, Duration) {
        let outcome = shared_fetch_face(
            self.runtime_dir.as_deref(),
            &self.socket,
            self.uid,
            Duration::from_millis(EXCHANGE_BUDGET_MS),
            &boottime_now_ms,
            &mut self.support,
        );
        let ok = outcome.source != Source::Daemon || outcome.view.view.available();
        let delay = self.backoff.next_delay(self.interval, ok);
        if outcome.source != Source::LockBusy {
            self.last = outcome.view;
        }
        (self.last, delay)
    }
}

/// Poll seam of [`watch_with_eyes_face`]: one daemon poll with the face-in-view bit.
pub trait FaceViewSource {
    /// One daemon poll.
    fn poll(&mut self) -> (FaceView, Duration);
}

impl FaceViewSource for FacePoller {
    fn poll(&mut self) -> (FaceView, Duration) {
        FacePoller::poll(self)
    }
}

/// Whether the reader of `fd` went away (`POLLERR`, `POLLHUP` or `POLLNVAL` reported without
/// waiting). Lets `--watch` stop polling the daemon when its reader closed the pipe even while
/// the state is stable and nothing is written. A failed `poll` counts as closed (fail quiet).
#[must_use]
pub fn output_closed(fd: std::os::fd::BorrowedFd<'_>) -> bool {
    use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
    let mut fds = [PollFd::new(fd, PollFlags::empty())];
    match poll(&mut fds, PollTimeout::ZERO) {
        Ok(_) => fds
            .first()
            .and_then(|p| p.revents())
            .is_some_and(|revents| {
                revents.intersects(PollFlags::POLLERR | PollFlags::POLLHUP | PollFlags::POLLNVAL)
            }),
        Err(_) => true,
    }
}

/// Key set of the `--watch` lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WatchKeys {
    /// `state`, `available` and `sequence` (the GNOME Shell extension's contract).
    #[default]
    Base,
    /// The base keys plus `remote_view` (`--remote-view`, GitHub #763): a change of the flag alone
    /// also writes a line.
    WithRemoteView,
}

/// `--watch`: writes one JSON line for the first view and for every change of the presented
/// state, availability or sequence, sleeping the poller delay in between.
///
/// # Errors
///
/// Returns the first write error (for example a closed pipe); `Ok(())` once `keep_running`
/// returns `false`.
pub fn watch<W: Write>(
    poller: &mut Poller,
    out: &mut W,
    keep_running: &dyn Fn() -> bool,
) -> std::io::Result<()> {
    watch_with_keys(poller, out, keep_running, WatchKeys::Base)
}

/// [`watch`] with the key set `keys`: with [`WatchKeys::WithRemoteView`] every line carries the
/// remote view flag and a change of the flag writes a line.
///
/// # Errors
///
/// Returns the first write error (for example a closed pipe); `Ok(())` once `keep_running`
/// returns `false`.
pub fn watch_with_keys<W: Write>(
    poller: &mut Poller,
    out: &mut W,
    keep_running: &dyn Fn() -> bool,
    keys: WatchKeys,
) -> std::io::Result<()> {
    watch_with_options(
        poller,
        out,
        keep_running,
        WatchOptions::from(keys),
        &|| false,
        &mut RealClock::new(),
    )
}

/// Key set and alarm option of `--watch` (GitHub #743 part 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WatchOptions {
    /// Add the `remote_view` key (`--remote-view`).
    pub remote_view: bool,
    /// Add the `alarm` key (`--alarm`) and re-read the alarm signal every
    /// [`crate::alarm::ALARM_WATCH_POLL_MS`].
    pub alarm: bool,
}

impl From<WatchKeys> for WatchOptions {
    /// The key set of `keys`, without the alarm.
    fn from(keys: WatchKeys) -> Self {
        Self {
            remote_view: keys == WatchKeys::WithRemoteView,
            alarm: false,
        }
    }
}

/// Poll seam of the watch loop: one daemon poll, its view and the delay before the next one.
pub trait ViewSource {
    /// One daemon poll.
    fn poll(&mut self) -> (LockView, Duration);
}

impl ViewSource for Poller {
    fn poll(&mut self) -> (LockView, Duration) {
        Poller::poll(self)
    }
}

/// Clock seam of the watch loop (real: [`std::time::Instant`] and [`std::thread::sleep`]).
pub trait WatchClock {
    /// Milliseconds since the clock's origin.
    fn now_ms(&self) -> u64;
    /// Sleeps `duration`.
    fn sleep(&mut self, duration: Duration);
}

/// The real clock of the watch loop.
#[derive(Debug, Clone, Copy)]
pub struct RealClock {
    origin: std::time::Instant,
}

impl RealClock {
    /// A clock whose origin is now.
    #[must_use]
    pub fn new() -> Self {
        Self {
            origin: std::time::Instant::now(),
        }
    }
}

impl Default for RealClock {
    fn default() -> Self {
        Self::new()
    }
}

impl WatchClock for RealClock {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// `--watch` with options: daemon polls at the source's delay, alarm reads (through `alarm`)
/// every [`crate::alarm::ALARM_WATCH_POLL_MS`] when `options.alarm`, one line per change of the
/// key tuple.
///
/// Every iteration calls `keep_running` once, then polls the daemon when its delay has elapsed
/// and reads the alarm when its re-read period has elapsed (both before the one line
/// comparison, so an iteration writes at most one line), then sleeps until the earlier of the
/// two deadlines. With the alarm off the closure is never called and the loop is exactly one
/// poll per iteration followed by the source's delay. The alarm never adds a daemon poll.
///
/// # Errors
///
/// The first write error; `Ok(())` once `keep_running` returns false.
pub fn watch_with_options<W: Write>(
    source: &mut dyn ViewSource,
    out: &mut W,
    keep_running: &dyn Fn() -> bool,
    options: WatchOptions,
    alarm: &dyn Fn() -> bool,
    clock: &mut dyn WatchClock,
) -> std::io::Result<()> {
    let mut last: Option<(Presented, bool, u64, bool, bool)> = None;
    let mut view = LockView::UNAVAILABLE;
    let mut alarm_on = false;
    // Both are due at once: the first iteration polls and reads.
    let mut next_poll = None::<u64>;
    let mut next_alarm = None::<u64>;
    while keep_running() {
        let now = clock.now_ms();
        let mut delay = Duration::ZERO;
        // With the alarm off every iteration polls (one `keep_running` call per daemon poll).
        if !options.alarm || next_poll.is_none_or(|due| now >= due) {
            let (polled, polled_delay) = source.poll();
            view = polled;
            delay = polled_delay;
            let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
            next_poll = Some(clock.now_ms().saturating_add(delay_ms));
        }
        if options.alarm && next_alarm.is_none_or(|due| now >= due) {
            alarm_on = alarm();
            next_alarm = Some(clock.now_ms().saturating_add(ALARM_WATCH_POLL_MS));
        }
        let key = (
            view.presented(),
            view.available(),
            view.sequence,
            options.remote_view && view.remote_view,
            options.alarm && alarm_on,
        );
        if last != Some(key) {
            let mut line = json_with_options(&view, options, alarm_on);
            line.push('\n');
            out.write_all(line.as_bytes())?;
            out.flush()?;
            last = Some(key);
        }
        if options.alarm {
            let wake = next_poll.unwrap_or(0).min(next_alarm.unwrap_or(0));
            clock.sleep(Duration::from_millis(wake.saturating_sub(clock.now_ms())));
        } else {
            // Exactly today's loop: one poll per iteration, then the source's delay.
            clock.sleep(delay);
        }
    }
    Ok(())
}

/// Key set of `--watch --eyes` (GitHub #840, spec `AI/architect_spec_lock_eyes.md` §4.1): the
/// `eyes` key is always present, last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EyesWatchOptions {
    /// Add the `remote_view` key (`--remote-view`).
    pub remote_view: bool,
    /// Add the `alarm` key (`--alarm`).
    pub alarm: bool,
}

/// `--watch --eyes`: [`watch_with_options`] plus the `eyes` key, read through `eyes` every
/// `soos_lock_eyes::EYES_WATCH_POLL_MS` on its own deadline; the daemon is never polled while
/// `eyes` reads 0.
///
/// Every iteration calls `keep_running` once, reads the setting when its 500 ms tick is due,
/// reads the alarm (only with `options.alarm`) when its tick is due, polls the daemon (only
/// while `eyes` is a density) when its delay has elapsed, writes at most one line, then sleeps
/// until the earliest deadline that exists. The setting deadline always exists, so a sleep never
/// exceeds 500 ms and never spins; the daemon deadline exists only while the eyes are on, and an
/// absent deadline is never read as 0. While `eyes` is 0 the line is the unavailable view
/// (`remote_view` false) with `"eyes":0`, and no daemon request or shared-cache lock happens.
///
/// # Errors
///
/// The first write error; `Ok(())` once `keep_running` returns false.
pub fn watch_with_eyes<W: Write>(
    source: &mut dyn ViewSource,
    out: &mut W,
    keep_running: &dyn Fn() -> bool,
    options: EyesWatchOptions,
    alarm: &dyn Fn() -> bool,
    eyes: &mut dyn FnMut() -> u16,
    clock: &mut dyn WatchClock,
) -> std::io::Result<()> {
    let mut poll = || {
        let (view, delay) = source.poll();
        (FaceView { view, face: None }, delay)
    };
    eyes_loop(&mut poll, out, keep_running, options, alarm, eyes, clock)
}

/// [`watch_with_eyes`] with the face-in-view bit (GitHub #840): when the daemon gave the signal
/// (and the view is available) the line carries `"face":true|false` right before `eyes`, and a
/// change of the bit alone writes a line; without a signal every line is byte-identical to
/// [`watch_with_eyes`].
///
/// # Errors
///
/// The first write error; `Ok(())` once `keep_running` returns false.
pub fn watch_with_eyes_face<W: Write>(
    source: &mut dyn FaceViewSource,
    out: &mut W,
    keep_running: &dyn Fn() -> bool,
    options: EyesWatchOptions,
    alarm: &dyn Fn() -> bool,
    eyes: &mut dyn FnMut() -> u16,
    clock: &mut dyn WatchClock,
) -> std::io::Result<()> {
    let mut poll = || source.poll();
    eyes_loop(&mut poll, out, keep_running, options, alarm, eyes, clock)
}

/// What one eyes line shows: presented state, availability, sequence, remote view, alarm, face
/// bit and eyes value (a line is written when it changes).
type EyesLineKey = (Presented, bool, u64, bool, bool, Option<bool>, u16);

/// The loop of [`watch_with_eyes`] and [`watch_with_eyes_face`].
fn eyes_loop<W: Write>(
    poll: &mut dyn FnMut() -> (FaceView, Duration),
    out: &mut W,
    keep_running: &dyn Fn() -> bool,
    options: EyesWatchOptions,
    alarm: &dyn Fn() -> bool,
    eyes: &mut dyn FnMut() -> u16,
    clock: &mut dyn WatchClock,
) -> std::io::Result<()> {
    let line_options = WatchOptions {
        remote_view: options.remote_view,
        alarm: options.alarm,
    };
    let mut last: Option<EyesLineKey> = None;
    let mut view = FaceView::UNAVAILABLE;
    let mut alarm_on = false;
    let mut eyes_value = 0_u16;
    // `None`: due now (eyes, alarm) or not scheduled (daemon, while the eyes are off).
    let mut next_eyes = None::<u64>;
    let mut next_alarm = None::<u64>;
    let mut next_poll = None::<u64>;
    while keep_running() {
        let now = clock.now_ms();
        if next_eyes.is_none_or(|due| now >= due) {
            eyes_value = eyes();
            next_eyes = Some(now.saturating_add(soos_lock_eyes::EYES_WATCH_POLL_MS));
            if eyes_value == 0 {
                // Off: forget the daemon until a tick reads a density again.
                next_poll = None;
                view = FaceView::UNAVAILABLE;
            }
        }
        if options.alarm && next_alarm.is_none_or(|due| now >= due) {
            alarm_on = alarm();
            next_alarm = Some(now.saturating_add(ALARM_WATCH_POLL_MS));
        }
        if eyes_value > 0 && next_poll.is_none_or(|due| now >= due) {
            let (polled, delay) = poll();
            view = polled;
            let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
            next_poll = Some(clock.now_ms().saturating_add(delay_ms));
        }
        let face = view.shown_face();
        let key = (
            view.view.presented(),
            view.view.available(),
            view.view.sequence,
            options.remote_view && view.view.remote_view,
            options.alarm && alarm_on,
            face,
            eyes_value,
        );
        if last != Some(key) {
            let line = eyes_json(&view.view, line_options, alarm_on, face, eyes_value);
            out.write_all(line.as_bytes())?;
            out.flush()?;
            last = Some(key);
        }
        // The earliest deadline that exists; the eyes deadline always does.
        let mut wake = next_eyes.unwrap_or(now);
        if options.alarm {
            if let Some(due) = next_alarm {
                wake = wake.min(due);
            }
        }
        if eyes_value > 0 {
            if let Some(due) = next_poll {
                wake = wake.min(due);
            }
        }
        clock.sleep(Duration::from_millis(wake.saturating_sub(clock.now_ms())));
    }
    Ok(())
}

/// One `--watch --eyes` line with its newline: the keys of [`json_with_options`], then `face`
/// when the daemon gave the signal (GitHub #840), then `eyes`.
fn eyes_json(
    view: &LockView,
    options: WatchOptions,
    alarm: bool,
    face: Option<bool>,
    eyes: u16,
) -> String {
    let base = json_with_options(view, options, alarm);
    let head = base.strip_suffix('}').unwrap_or(&base);
    match face {
        Some(face) => format!("{head},\"face\":{face},\"eyes\":{eyes}}}\n"),
        None => format!("{head},\"eyes\":{eyes}}}\n"),
    }
}
