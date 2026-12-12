//! Mock camera manager implementation for hardware-free simulation and testing.

use crate::config::CameraConfig;
use crate::error::CameraError;
use crate::frame::{Frame, PixelFormat};
use crate::manager::{CameraHealth, CameraManager};
use crate::status::{CameraErrorKind, CameraStatus};
use arc_swap::ArcSwapOption;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Generates one frame from `(width, height, sequence, timestamp_mono_ns)`.
type FrameSource = Arc<dyn Fn(u32, u32, u64, u64) -> Frame + Send + Sync>;

/// Synthetic frame generator and fault injector for headless CI and unit testing.
pub struct MockCameraManager {
    config: CameraConfig,
    latest_frame: Arc<ArcSwapOption<Frame>>,
    is_ready: Arc<AtomicBool>,
    starved: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    warmup_remaining: Arc<AtomicUsize>,
    /// Set once the initial warmup has published its first stabilized frame.
    stabilized: Arc<AtomicBool>,
    sequence: Arc<AtomicU64>,
    frozen: Arc<AtomicBool>,
    active_error: Arc<RwLock<Option<CameraError>>>,
    last_activity: Arc<RwLock<Instant>>,
    /// Serializes the readiness transitions of the capture thread (error back-off, warm-up
    /// tick) with those of the test hooks (`set_error`, `push_frame`, the wake frame of
    /// `notify_activity`): a thread decision taken on a stale view can no longer withdraw the
    /// readiness a hook has just granted (walkthrough 397).
    transition: Arc<Mutex<()>>,
    /// Test hook of `stream_started_mono_ns` (0 = `None`), GitHub #331.
    stream_started_ns: AtomicU64,
    /// Frame generator of [`MockCameraManager::new_ir`] (`None`: the default synthetic frame).
    frame_source: Option<FrameSource>,
    worker_handle: Option<JoinHandle<()>>,
}

/// Takes the readiness transition lock; a poisoned lock is recovered (it guards no data).
fn lock_transition(transition: &Mutex<()>) -> MutexGuard<'_, ()> {
    transition.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Generates one frame through `source`, or the default synthetic frame.
fn make_frame(
    source: Option<&FrameSource>,
    config: &CameraConfig,
    sequence: u64,
    timestamp_mono_ns: u64,
) -> Frame {
    match source {
        Some(source) => source(config.width, config.height, sequence, timestamp_mono_ns),
        None => generate_synthetic_frame(
            config.width,
            config.height,
            config.format,
            sequence,
            timestamp_mono_ns,
        ),
    }
}

/// Stores a new frame into the ArcSwapOption slot only if its sequence number is >=
/// the current frame's sequence number, enforcing strict monotonic visibility.
fn store_frame_monotonic(latest: &ArcSwapOption<Frame>, new_frame: Arc<Frame>) {
    latest.rcu(|current| {
        if let Some(cur) = current.as_ref() {
            if new_frame.sequence < cur.sequence {
                return Some(Arc::clone(cur));
            }
        }
        Some(Arc::clone(&new_frame))
    });
}

impl MockCameraManager {
    /// Creates and starts a new mock camera manager with the given configuration.
    pub fn new(config: CameraConfig) -> Self {
        Self::with_frame_source(config, None)
    }

    /// Creates a mock camera whose frames are synthetic near-infrared frames (Grey, stamped
    /// `Infrared`, whatever `config.format`), lit or unlit as `scene` says at generation time
    /// (GitHub #378). `mock-camera` feature only.
    #[cfg(feature = "mock-camera")]
    pub fn new_ir(config: CameraConfig, scene: crate::ir_mock::MockIrScene) -> Self {
        let source: FrameSource = Arc::new(move |width, height, sequence, timestamp| {
            crate::ir_mock::synthetic_ir_frame(
                width,
                height,
                sequence,
                timestamp,
                scene.is_lit(sequence),
            )
        });
        Self::with_frame_source(config, Some(source))
    }

    /// Generates exactly one frame now (next sequence number, current monotonic time) through
    /// the frame source, stores it and returns it, even while frozen; readiness, warm-up and
    /// activity are not touched (GitHub #378, deterministic IR mock tests). `mock-camera` only.
    #[cfg(feature = "mock-camera")]
    pub fn step_frame(&self) -> Option<Arc<Frame>> {
        let seq = self.sequence.fetch_add(1, Ordering::SeqCst);
        let frame = Arc::new(make_frame(
            self.frame_source.as_ref(),
            &self.config,
            seq,
            monotonic_nanos(),
        ));
        store_frame_monotonic(&self.latest_frame, Arc::clone(&frame));
        Some(frame)
    }

    fn with_frame_source(config: CameraConfig, frame_source: Option<FrameSource>) -> Self {
        let latest_frame = Arc::new(ArcSwapOption::empty());
        let is_ready = Arc::new(AtomicBool::new(false));
        let starved = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));
        let frozen = Arc::new(AtomicBool::new(false));
        let warmup_remaining = Arc::new(AtomicUsize::new(config.warmup_frames));
        let stabilized = Arc::new(AtomicBool::new(false));
        let sequence = Arc::new(AtomicU64::new(0));
        let active_error = Arc::new(RwLock::new(None));
        let last_activity = Arc::new(RwLock::new(Instant::now()));
        let transition = Arc::new(Mutex::new(()));

        let latest_clone = Arc::clone(&latest_frame);
        let ready_clone = Arc::clone(&is_ready);
        let starved_clone = Arc::clone(&starved);
        let running_clone = Arc::clone(&running);
        let frozen_clone = Arc::clone(&frozen);
        let warmup_clone = Arc::clone(&warmup_remaining);
        let stabilized_clone = Arc::clone(&stabilized);
        let sequence_clone = Arc::clone(&sequence);
        let error_clone = Arc::clone(&active_error);
        let activity_clone = Arc::clone(&last_activity);
        let transition_clone = Arc::clone(&transition);
        let cfg = config.clone();
        let source_clone = frame_source.clone();

        let handle = thread::Builder::new()
            .name("soos-mock-camera".into())
            .spawn(move || {
                let _start_time = Instant::now();

                let full_frame_interval = Duration::from_micros(
                    1_000_000u64.checked_div(cfg.fps as u64).unwrap_or(33_333),
                );

                while running_clone.load(Ordering::Acquire) {
                    let is_frozen = frozen_clone.load(Ordering::Acquire);
                    if is_frozen {
                        thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                    // Check if an error is injected. The check and the withdrawal it decides are
                    // one transition: a `set_error(None)` + `push_frame` cannot land between them.
                    let backing_off = {
                        let _transition = lock_transition(&transition_clone);
                        let has_error = {
                            let guard = error_clone.read().unwrap_or_else(|e| e.into_inner());
                            guard.is_some()
                        };
                        let is_starved = starved_clone.load(Ordering::Acquire);
                        if has_error || is_starved {
                            ready_clone.store(false, Ordering::Release);
                            latest_clone.store(None);
                            warmup_clone.store(cfg.warmup_frames, Ordering::Release);
                        }
                        has_error || is_starved
                    };
                    if backing_off {
                        thread::sleep(Duration::from_millis(20));
                        continue;
                    }

                    // Handle warmup frame discard at configured frame rate. Reading the counter
                    // and withdrawing readiness are one transition: a pushed frame or a wake
                    // frame that ended the warm-up is never undone by a stale tick.
                    let warming_up = {
                        let _transition = lock_transition(&transition_clone);
                        let remaining = warmup_clone.load(Ordering::Acquire);
                        if remaining > 0 {
                            ready_clone.store(false, Ordering::Release);
                            // Saturating: kept as a guard although the hooks now zero the
                            // counter under the same lock; a plain `fetch_sub` would wrap.
                            let _ = warmup_clone.fetch_update(
                                Ordering::AcqRel,
                                Ordering::Acquire,
                                |r| r.checked_sub(1),
                            );
                        }
                        remaining > 0
                    };
                    if warming_up {
                        sequence_clone.fetch_add(1, Ordering::SeqCst);
                        thread::sleep(full_frame_interval);
                        if warmup_clone.load(Ordering::Acquire) == 0 {
                            // Warmup completed: refresh activity timestamp so idle timeout starts from here
                            let mut guard =
                                activity_clone.write().unwrap_or_else(|e| e.into_inner());
                            *guard = Instant::now();
                        }
                        continue;
                    }

                    // Compute capture interval based on idle timeout
                    let now = Instant::now();
                    let elapsed_idle = {
                        let last = activity_clone.read().unwrap_or_else(|e| e.into_inner());
                        now.duration_since(*last)
                    };

                    if !cfg.idle_timeout.is_zero() && elapsed_idle > cfg.idle_timeout {
                        // Suspended state: camera device is closed, privacy LED extinguished. The
                        // idle check is taken again under the transition lock: a frame pushed
                        // since the reading above is never withdrawn.
                        let suspended = {
                            let _transition = lock_transition(&transition_clone);
                            let still_idle = {
                                let last = activity_clone.read().unwrap_or_else(|e| e.into_inner());
                                last.elapsed() > cfg.idle_timeout
                            };
                            if still_idle {
                                ready_clone.store(false, Ordering::Release);
                                latest_clone.store(None);
                                warmup_clone.store(cfg.warmup_frames, Ordering::Release);
                            }
                            still_idle
                        };
                        if !suspended {
                            continue;
                        }

                        // Sleep in suspended state until activity is notified or stopped
                        while running_clone.load(Ordering::Acquire) {
                            let recent_activity = {
                                let last = activity_clone.read().unwrap_or_else(|e| e.into_inner());
                                cfg.idle_timeout.is_zero()
                                    || Instant::now().duration_since(*last) < cfg.idle_timeout
                            };
                            if recent_activity {
                                break;
                            }
                            thread::sleep(Duration::from_millis(15));
                        }
                        continue;
                    }

                    // Idle throttled state: when idle for more than half idle_timeout
                    // Same rule as the V4L2 manager (GitHub #193).
                    let effective_fps = cfg.publish_fps(elapsed_idle);
                    let frame_interval = Duration::from_micros(
                        1_000_000u64
                            .checked_div(effective_fps as u64)
                            .unwrap_or(33_333),
                    );

                    let seq = sequence_clone.fetch_add(1, Ordering::SeqCst);
                    // Generate synthetic frame with true CLOCK_MONOTONIC timestamp
                    let mono_ns = monotonic_nanos();
                    let frame = make_frame(source_clone.as_ref(), &cfg, seq, mono_ns);

                    {
                        // The starvation check and the publish (or the withdrawal) are one
                        // transition, like the error back-off and the warm-up tick.
                        let _transition = lock_transition(&transition_clone);
                        if starved_clone.load(Ordering::Acquire) {
                            ready_clone.store(false, Ordering::Release);
                            latest_clone.store(None);
                            continue;
                        }

                        store_frame_monotonic(&latest_clone, Arc::new(frame));
                        // Camera has completed warmup and is healthy: publish ready flag after
                        // frame store
                        ready_clone.store(true, Ordering::Release);
                        stabilized_clone.store(true, Ordering::Release);
                    }

                    // Responsive sleep checking running_clone and starved_clone in small increments
                    let sleep_start = Instant::now();
                    while running_clone.load(Ordering::Acquire)
                        && !starved_clone.load(Ordering::Acquire)
                        && sleep_start.elapsed() < frame_interval
                    {
                        let is_idle_expired = !cfg.idle_timeout.is_zero() && {
                            let last = activity_clone.read().unwrap_or_else(|e| e.into_inner());
                            last.elapsed() > cfg.idle_timeout
                        };
                        if is_idle_expired {
                            break;
                        }
                        let rem = frame_interval.saturating_sub(sleep_start.elapsed());
                        thread::sleep(Duration::from_millis(5).min(rem));
                    }
                }
            })
            .ok();

        Self {
            config,
            latest_frame,
            is_ready,
            starved,
            running,
            frozen,
            warmup_remaining,
            stabilized,
            sequence,
            active_error,
            last_activity,
            transition,
            stream_started_ns: AtomicU64::new(0),
            frame_source,
            worker_handle: handle,
        }
    }

    /// Creates a mock camera manager with default configuration.
    pub fn new_default() -> Self {
        Self::new(CameraConfig::default())
    }

    /// Configures an active simulated error (e.g. ENODEV, EBUSY, EIO).
    pub fn set_error(&self, error: Option<CameraError>) {
        let _transition = lock_transition(&self.transition);
        let mut guard = self.active_error.write().unwrap_or_else(|e| e.into_inner());
        *guard = error;
        if guard.is_some() {
            self.is_ready.store(false, Ordering::Release);
            self.latest_frame.store(None);
        }
    }

    /// Freezes frame generation without dropping readiness, simulating a frozen sensor.
    pub fn set_frozen(&self, frozen: bool) {
        self.frozen.store(frozen, Ordering::Release);
    }

    /// Simulates frame starvation (no new frames generated).
    pub fn set_starved(&self, starved: bool) {
        self.starved.store(starved, Ordering::Release);
        if starved {
            self.is_ready.store(false, Ordering::Release);
            self.latest_frame.store(None);
        }
    }

    /// Overrides the ready status directly.
    pub fn set_ready(&self, ready: bool) {
        if ready {
            let mut guard = self
                .last_activity
                .write()
                .unwrap_or_else(|e| e.into_inner());
            *guard = Instant::now();
        }
        self.is_ready.store(ready, Ordering::Release);
    }

    /// Sets remaining warmup frames before becoming ready.
    pub fn set_warmup_remaining(&self, frames: usize) {
        self.warmup_remaining.store(frames, Ordering::Release);
        if frames > 0 {
            self.is_ready.store(false, Ordering::Release);
        }
    }

    /// Injects a specific frame into the latest frame slot and makes the camera ready. The
    /// frame also ends a warm-up in progress (the initial one, or the re-warm-up after a cleared
    /// injected error), like the wake frame of `notify_activity`, so the capture thread does not
    /// withdraw the readiness it just gained (walkthrough 397).
    pub fn push_frame(&self, frame: Frame) {
        let _transition = lock_transition(&self.transition);
        let mut guard = self
            .last_activity
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Instant::now();
        drop(guard);

        self.sequence
            .fetch_max(frame.sequence.saturating_add(1), Ordering::SeqCst);
        store_frame_monotonic(&self.latest_frame, Arc::new(frame));
        self.warmup_remaining.store(0, Ordering::Release);
        self.is_ready.store(true, Ordering::Release);
    }

    /// Sets the value returned by `stream_started_mono_ns`, regardless of readiness
    /// (`None` or `Some(0)` mean unknown). Test hook of GitHub #331; the default is `None`.
    pub fn set_stream_started_mono_ns(&self, ns: Option<u64>) {
        self.stream_started_ns
            .store(ns.unwrap_or(0), Ordering::Release);
    }

    /// Returns the current configuration.
    pub fn config(&self) -> &CameraConfig {
        &self.config
    }
}

impl CameraManager for MockCameraManager {
    fn latest_frame(&self) -> Option<Arc<Frame>> {
        self.latest_frame.load_full()
    }

    fn is_ready(&self) -> bool {
        if self.starved.load(Ordering::Acquire) {
            return false;
        }
        let elapsed = {
            let last = self.last_activity.read().unwrap_or_else(|e| e.into_inner());
            last.elapsed()
        };
        if !self.config.idle_timeout.is_zero() && elapsed > self.config.idle_timeout {
            return false;
        }
        self.is_ready.load(Ordering::Acquire)
    }

    fn notify_activity(&self) {
        let mut guard = self
            .last_activity
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Instant::now();
        // Released before the transition lock: `push_frame` takes them in the other order.
        drop(guard);

        // Fulfill CameraManager contract ("immediately restoring full FPS") and
        // guarantee fresh frame availability for incoming auth requests under CI load.
        // Never during the initial warmup (Criterion C5): no stabilized frame exists yet, and the
        // warmup thread would withdraw it on its next tick (Ready/Starting flapping).
        if self.stabilized.load(Ordering::Acquire)
            && !self.starved.load(Ordering::Acquire)
            && !self.frozen.load(Ordering::Acquire)
            && self.running.load(Ordering::Acquire)
        {
            let _transition = lock_transition(&self.transition);
            let has_error = self
                .active_error
                .read()
                .map(|g| g.is_some())
                .unwrap_or(false);
            if !has_error {
                let seq = self.sequence.fetch_add(1, Ordering::SeqCst);
                let mono_ns = monotonic_nanos();
                let frame = make_frame(self.frame_source.as_ref(), &self.config, seq, mono_ns);
                store_frame_monotonic(&self.latest_frame, Arc::new(frame));
                // The wake frame ends any re-warmup started after the first stabilized frame
                // (suspension, or a cleared injected error / starvation), so the capture thread
                // does not withdraw the readiness it just gained.
                self.warmup_remaining.store(0, Ordering::Release);
                self.is_ready.store(true, Ordering::Release);
            }
        }
    }

    fn stop(&self) {
        self.running.store(false, Ordering::Release);
        self.is_ready.store(false, Ordering::Release);
    }

    fn health(&self) -> CameraHealth {
        let has_error = self
            .active_error
            .read()
            .map(|g| g.is_some())
            .unwrap_or(true);
        if has_error || self.starved.load(Ordering::Acquire) {
            return CameraHealth::Recovering;
        }
        let idle_expired = {
            let last = self.last_activity.read().unwrap_or_else(|e| e.into_inner());
            !self.config.idle_timeout.is_zero() && last.elapsed() > self.config.idle_timeout
        };
        if idle_expired {
            return CameraHealth::Standby;
        }
        if self.is_ready.load(Ordering::Acquire) {
            CameraHealth::Streaming
        } else {
            CameraHealth::Starting
        }
    }

    fn status(&self) -> CameraStatus {
        let injected = {
            let guard = self.active_error.read().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().map(CameraError::kind)
        };
        if let Some(kind) = injected {
            return CameraStatus::Error { kind, failures: 1 };
        }
        if self.starved.load(Ordering::Acquire) {
            return CameraStatus::Error {
                kind: CameraErrorKind::Starved,
                failures: 1,
            };
        }
        if !self.running.load(Ordering::Acquire) {
            return CameraStatus::Stopped;
        }
        if self.is_ready() {
            CameraStatus::Ready
        } else {
            CameraStatus::Starting
        }
    }

    fn stream_started_mono_ns(&self) -> Option<u64> {
        match self.stream_started_ns.load(Ordering::Acquire) {
            0 => None,
            ns => Some(ns),
        }
    }
}

impl Drop for MockCameraManager {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        self.is_ready.store(false, Ordering::Release);
        if let Some(handle) = self.worker_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Helper function to generate synthetic frame buffers.
fn generate_synthetic_frame(
    width: u32,
    height: u32,
    format: PixelFormat,
    sequence: u64,
    timestamp_mono_ns: u64,
) -> Frame {
    let size = format.expected_buffer_size(width, height).unwrap_or(
        (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(2),
    );

    let mut data = vec![0u8; size];
    let mut val: u8 = 0;
    for byte in data.iter_mut() {
        *byte = val.wrapping_mul(31);
        val = val.wrapping_add(1);
    }

    Frame::new(data, width, height, timestamp_mono_ns, format, sequence)
}

/// Returns the current monotonic clock timestamp in nanoseconds.
fn monotonic_nanos() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: Stack-allocated timespec pointer is valid and non-null for clock_gettime.
    let ret = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    if ret != 0 {
        return 0;
    }
    // `try_from` instead of `cast_unsigned`: `time_t` and `c_long` are 32-bit on i686 and
    // armv7, where the unsigned cast is a `u32` and the product would saturate (GitHub #291).
    match (u64::try_from(ts.tv_sec), u64::try_from(ts.tv_nsec)) {
        (Ok(sec), Ok(nsec)) => sec.saturating_mul(1_000_000_000).saturating_add(nsec),
        _ => 0,
    }
}
