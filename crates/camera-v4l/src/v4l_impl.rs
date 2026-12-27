//! Production V4L2 MMAP camera manager implementation.

use crate::capture::{
    apply_frame_rate, buffer_timestamp_ns, dqbuf_poll_timeout, run_capture_loop,
    validate_deep_grey_format, validate_negotiated_format, BufferMeta, CaptureSource, StreamExit,
    StreamSettings, StreamTargets,
};
use crate::config::CameraConfig;
use crate::deep_grey::{delivered_formats, select_wire_format, DeepGreyFormat};
use crate::error::CameraError;
use crate::frame::{Frame, PixelFormat};
use crate::image_controls::{changed_controls, control_name, ImageControlSnapshot};
use crate::manager::{CameraHealth, CameraManager};
use crate::resolver::{CameraEnumerator, SystemCameraEnumerator, DEFAULT_BY_ID_DIR};
use crate::sensor::{
    classify_sensor_with_hints, device_frame_sizes, explain_sensor_classification, has_ir_token,
    virtual_node_rejection, ClassificationReason, SensorHints, SensorPreference, SensorType,
};
use crate::status::{CameraErrorKind, CameraStatus, CameraStatusCell};
use crate::v4l_guard::{
    enum_formats_guarded, guard_v4l_call, guarded_v4l_drop, mmap_stream_guarded,
    query_caps_guarded, reject_nul_device_path, set_format_guarded, DropGuarded,
};
use arc_swap::ArcSwapOption;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tracing::{debug, error, info, warn};
use v4l::capability::Flags;
use v4l::format::fourcc::FourCC;
use v4l::io::traits::CaptureStream;
use v4l::video::Capture;

/// Source of the device path the capture supervisor should (re)open.
///
/// Consulted by the supervisor after the current device was reported missing or unsuitable
/// (`DeviceNotFound`, `UnsupportedCapability`), so that a camera re-enumerated under a new
/// `/dev/videoN` index after suspend, replug or a boot race is picked up without a restart
/// (GitHub #151). Returning `None` keeps retrying the current path with bounded backoff.
///
/// Once the supervisor accepted a node it pins that node's sensor type for its lifetime and
/// calls [`DevicePathResolver::resolve_for`] with it (security review 2026-11-10 CAMV-01,
/// GitHub #502); an opened node of another sensor type is refused anyway
/// ([`CameraError::SensorMismatch`]).
pub trait DevicePathResolver: Send + Sync {
    /// Returns the device path that should currently be used, if any candidate exists.
    fn resolve(&self) -> Option<PathBuf>;

    /// Returns the device path to use when the supervisor pinned the sensor type `pinned`
    /// (`None`: no node accepted yet). A resolver should return only a node of the pinned type.
    /// The default ignores the pin and calls [`DevicePathResolver::resolve`]; the open-time
    /// check still refuses a node of another type.
    fn resolve_for(&self, pinned: Option<SensorType>) -> Option<PathBuf> {
        let _ = pinned;
        self.resolve()
    }
}

impl<F> DevicePathResolver for F
where
    F: Fn() -> Option<PathBuf> + Send + Sync,
{
    fn resolve(&self) -> Option<PathBuf> {
        self()
    }
}

/// `VIDIOC_QUERYCAP` result the supervisor needs from an opened node.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NodeCapabilities {
    /// Card name, classified by the sensor scorer.
    card: String,
    /// Whether the node advertises `V4L2_CAP_VIDEO_CAPTURE`.
    video_capture: bool,
    /// Driver name, checked by [`virtual_node_rejection`] (GitHub #307).
    driver: String,
    /// `v4l2_capability.device_caps`, checked by [`virtual_node_rejection`].
    device_caps: u32,
    /// `v4l2_capability.bus_info`: another value on the same path is another device (security
    /// review 2026-11-10 G302-01, GitHub #538). Empty when unknown; never compared then.
    bus_info: String,
}

/// Device operations below the capture supervisor (GitHub #198, CAM-16).
///
/// The supervisor state machine (`supervise`, `open_and_stream`, `run_capture_loop`) is generic
/// over this seam so that it runs unchanged against a scripted fake in the hermetic
/// `supervisor_tests` module. Production uses [`V4lBackend`] only (both public spawn functions),
/// which forwards each operation to the guarded `v4l` call it replaced.
trait CaptureBackend: Send + 'static {
    /// Opened capture node.
    type Device: CaptureDevice;

    /// Opens the node (`open(2)`); the raw OS error is kept for classification.
    fn open_device(&self, path: &Path) -> std::io::Result<Self::Device>;

    /// Which names of `path` the resolver does not use because another capture node has them too.
    fn shared_names(&self, path: &Path) -> SharedNames;
}

/// The names of a node that cannot tell it from another node of its module, by the resolver's
/// own rule ([`crate::resolver::CandidateClassification`]).
#[derive(Debug, Clone, Copy, Default)]
struct SharedNames {
    by_id: bool,
    card: bool,
}

/// Operations on one opened node, in the order the open path issues them.
trait CaptureDevice {
    /// MMAP stream started on this node; it borrows the node, so it is torn down first.
    type Stream<'a>: CaptureSource
    where
        Self: 'a;

    /// `VIDIOC_QUERYCAP`.
    fn capabilities(&self) -> std::io::Result<NodeCapabilities>;
    /// `VIDIOC_ENUM_FMT` fourccs (guarded and bounded, empty on error); `path` is used for
    /// logging only.
    fn pixel_formats(&self, path: &Path) -> Vec<FourCC>;
    /// Frame sizes of `fourccs` (guarded, bounded `VIDIOC_ENUM_FRAMESIZES`, empty on error);
    /// `path` is used for logging only.
    fn frame_sizes(&self, path: &Path, fourccs: &[FourCC]) -> Vec<(u32, u32)>;
    /// `VIDIOC_S_FMT`: returns the format the driver granted.
    fn apply_format(&self, requested: &v4l::Format) -> std::io::Result<v4l::Format>;
    /// `VIDIOC_S_PARM`: returns the granted frame interval `(numerator, denominator)`.
    fn apply_frame_interval(&self, numerator: u32, denominator: u32)
        -> std::io::Result<(u32, u32)>;
    /// `VIDIOC_REQBUFS` + `mmap` of `buffer_count` buffers; DQBUF waits at most `poll_timeout`.
    fn start_stream(
        &self,
        buffer_count: u32,
        poll_timeout: Duration,
    ) -> std::io::Result<Self::Stream<'_>>;
    /// Readable, writable, active pinned image controls (GitHub #537). The default reports none,
    /// so a device without controls is never verified.
    fn read_image_controls(&self) -> ImageControlSnapshot {
        ImageControlSnapshot::default()
    }
    /// `VIDIOC_S_CTRL` of one pinned control. The default refuses (`Unsupported`).
    fn write_image_control(&self, id: u32, value: i32) -> std::io::Result<()> {
        let _ = (id, value);
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

/// Production [`CaptureBackend`]: V4L2 through the `v4l` crate and its panic guard.
#[derive(Debug, Clone, Copy, Default)]
struct V4lBackend;

impl CaptureBackend for V4lBackend {
    type Device = v4l::Device;

    // Guarded open (GitHub #314, CAM-NEW-4): a NUL byte in the path is an `InvalidInput`
    // error instead of a `v4l` panic (`CString::new(..).unwrap()`), and any other panic of the
    // call is caught. `open_and_stream` closes the device through the guard.
    fn open_device(&self, path: &Path) -> std::io::Result<v4l::Device> {
        reject_nul_device_path(path)?;
        guard_v4l_call(|| v4l::Device::with_path(path)).and_then(|result| result)
    }

    fn shared_names(&self, path: &Path) -> SharedNames {
        let node = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let opened = node(path);
        crate::resolver::explain_camera_resolution(
            None,
            SensorPreference::RgbOnly,
            &SystemCameraEnumerator::default(),
        )
        .candidates
        .iter()
        .find(|c| node(&c.device.path) == opened)
        .map_or_else(SharedNames::default, |c| SharedNames {
            by_id: c.by_id_hint_ignored,
            card: c.card_hint_ignored,
        })
    }
}

impl CaptureDevice for v4l::Device {
    type Stream<'a> = V4lCaptureSource<'a>;

    // `v4l` 0.14 panics on non-UTF-8 capability strings and on unknown format enums: the
    // guarded calls turn that into an error the supervisor backs off from, instead of a
    // supervisor panic that marks the camera Dead until restart (GitHub #287).
    fn capabilities(&self) -> std::io::Result<NodeCapabilities> {
        query_caps_guarded(self).map(|caps| NodeCapabilities {
            video_capture: caps.capabilities.contains(Flags::VIDEO_CAPTURE),
            device_caps: caps.capabilities.bits(),
            driver: caps.driver,
            card: caps.card,
            bus_info: caps.bus,
        })
    }

    fn read_image_controls(&self) -> ImageControlSnapshot {
        crate::image_controls::read_pinned_controls(self.handle().fd())
    }

    fn write_image_control(&self, id: u32, value: i32) -> std::io::Result<()> {
        crate::image_controls::write_control(self.handle().fd(), id, value)
    }

    fn pixel_formats(&self, path: &Path) -> Vec<FourCC> {
        enum_formats_guarded(self, path)
    }

    fn frame_sizes(&self, path: &Path, fourccs: &[FourCC]) -> Vec<(u32, u32)> {
        device_frame_sizes(self, path, fourccs)
    }

    fn apply_format(&self, requested: &v4l::Format) -> std::io::Result<v4l::Format> {
        set_format_guarded(self, requested)
    }

    fn apply_frame_interval(
        &self,
        numerator: u32,
        denominator: u32,
    ) -> std::io::Result<(u32, u32)> {
        Capture::set_params(
            self,
            &v4l::video::capture::Parameters::new(v4l::fraction::Fraction::new(
                numerator,
                denominator,
            )),
        )
        .map(|params| (params.interval.numerator, params.interval.denominator))
    }

    // Guarded: a half-built buffer arena is released inside `v4l`, which panics on failure.
    fn start_stream(
        &self,
        buffer_count: u32,
        poll_timeout: Duration,
    ) -> std::io::Result<V4lCaptureSource<'_>> {
        let mut stream = mmap_stream_guarded(self, buffer_count)?;
        stream.set_timeout(poll_timeout);
        Ok(V4lCaptureSource {
            handle: stream.handle(),
            stream,
        })
    }
}

/// Encoded [`CameraHealth`] values shared lock-free between the manager and its supervisor.
const HEALTH_STARTING: u8 = 0;
const HEALTH_STREAMING: u8 = 1;
const HEALTH_STANDBY: u8 = 2;
const HEALTH_RECOVERING: u8 = 3;
const HEALTH_DEAD: u8 = 4;

fn encode_health(health: CameraHealth) -> u8 {
    match health {
        CameraHealth::Starting => HEALTH_STARTING,
        CameraHealth::Streaming => HEALTH_STREAMING,
        CameraHealth::Standby => HEALTH_STANDBY,
        CameraHealth::Recovering => HEALTH_RECOVERING,
        CameraHealth::Dead => HEALTH_DEAD,
    }
}

/// Decodes a stored health value; any unknown encoding is treated as `Dead` (fail-closed).
fn decode_health(raw: u8) -> CameraHealth {
    match raw {
        HEALTH_STARTING => CameraHealth::Starting,
        HEALTH_STREAMING => CameraHealth::Streaming,
        HEALTH_STANDBY => CameraHealth::Standby,
        HEALTH_RECOVERING => CameraHealth::Recovering,
        _ => CameraHealth::Dead,
    }
}

/// Returns whether a capture error means the current path no longer designates a usable
/// capture device, so the resolver should be consulted (GitHub #151).
fn warrants_reresolution(err: &CameraError) -> bool {
    matches!(
        err,
        CameraError::DeviceNotFound { .. }
            | CameraError::UnsupportedCapability { .. }
            | CameraError::VirtualDevice { .. }
            | CameraError::SensorMismatch { .. }
            | CameraError::NotColour { .. }
    )
}

/// What the supervisor pinned at its first accepted open (security review 2026-11-10 batch 14,
/// GitHub #491). Kept for the supervisor lifetime.
#[derive(Debug, Clone)]
struct NodeIdentity {
    /// Classification of the first accepted node; every later open must classify identically.
    sensor_type: SensorType,
    /// `bus_info` of the node last accepted (`None` until recorded or when unknown).
    bus_info: Option<String>,
    /// Pinned image controls of the node last accepted (`None` until recorded).
    controls: Option<ImageControlSnapshot>,
}

/// State shared between the manager handle and the `soos-v4l-capture` supervisor thread.
struct SupervisorShared {
    latest_frame: Arc<ArcSwapOption<Frame>>,
    is_ready: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    last_activity: Arc<RwLock<Instant>>,
    health: Arc<AtomicU8>,
    device_path: Arc<RwLock<PathBuf>>,
    status: Arc<CameraStatusCell>,
    /// CLOCK_MONOTONIC stamp of the current stream set-up (0 = unknown), GitHub #331.
    stream_started_ns: Arc<AtomicU64>,
    /// Device changes after a node was accepted (GitHub #491); see
    /// [`CameraManager::identity_changes`].
    identity_changes: Arc<AtomicU64>,
}

impl SupervisorShared {
    /// Counts one device change (saturating).
    fn record_identity_change(&self) {
        let _ = self
            .identity_changes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                Some(count.saturating_add(1))
            });
    }

    fn set_health(&self, health: CameraHealth) {
        self.health.store(encode_health(health), Ordering::Release);
    }

    /// Withdraws readiness and the published frame (fail-closed).
    fn withdraw_frames(&self) {
        self.is_ready.store(false, Ordering::Release);
        self.latest_frame.store(None);
        self.stream_started_ns.store(0, Ordering::Release);
    }
}

/// Hardware-backed camera manager utilizing Linux V4L2 MMAP streaming.
pub struct V4lCameraManager {
    config: CameraConfig,
    latest_frame: Arc<ArcSwapOption<Frame>>,
    is_ready: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    last_activity: Arc<RwLock<Instant>>,
    health: Arc<AtomicU8>,
    device_path: Arc<RwLock<PathBuf>>,
    status: Arc<CameraStatusCell>,
    stream_started_ns: Arc<AtomicU64>,
    identity_changes: Arc<AtomicU64>,
    worker_handle: Option<JoinHandle<()>>,
}

impl V4lCameraManager {
    /// Spawns the background capture worker managing device lifecycle,
    /// warmup auto-exposure discard, lock-free frame swapping, and exponential backoff.
    ///
    /// The configured `device_path` is retried as-is forever (bounded backoff); it is never
    /// substituted by another device. Use [`V4lCameraManager::spawn_with_resolver`] for
    /// auto-selection that follows re-enumeration.
    pub fn spawn(config: CameraConfig) -> Result<Self, CameraError> {
        Self::spawn_inner(config, None, V4lBackend)
    }

    /// Spawns the capture supervisor with a [`DevicePathResolver`] consulted after every
    /// `DeviceNotFound` / `UnsupportedCapability` backoff, so a camera that re-enumerates
    /// under a new node (suspend, replug, boot race) is reopened without a daemon restart.
    pub fn spawn_with_resolver(
        config: CameraConfig,
        resolver: Arc<dyn DevicePathResolver>,
    ) -> Result<Self, CameraError> {
        Self::spawn_inner(config, Some(resolver), V4lBackend)
    }

    fn spawn_inner<B: CaptureBackend>(
        config: CameraConfig,
        resolver: Option<Arc<dyn DevicePathResolver>>,
        backend: B,
    ) -> Result<Self, CameraError> {
        let latest_frame = Arc::new(ArcSwapOption::empty());
        let is_ready = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));
        let last_activity = Arc::new(RwLock::new(Instant::now()));
        let health = Arc::new(AtomicU8::new(HEALTH_STARTING));
        let device_path = Arc::new(RwLock::new(config.device_path.clone()));
        let status = Arc::new(CameraStatusCell::new());
        let stream_started_ns = Arc::new(AtomicU64::new(0));
        let identity_changes = Arc::new(AtomicU64::new(0));

        let shared = SupervisorShared {
            latest_frame: Arc::clone(&latest_frame),
            is_ready: Arc::clone(&is_ready),
            running: Arc::clone(&running),
            last_activity: Arc::clone(&last_activity),
            health: Arc::clone(&health),
            device_path: Arc::clone(&device_path),
            status: Arc::clone(&status),
            stream_started_ns: Arc::clone(&stream_started_ns),
            identity_changes: Arc::clone(&identity_changes),
        };
        let cfg = config.clone();

        let handle = thread::Builder::new()
            .name("soos-v4l-capture".into())
            .spawn(move || {
                run_v4l_supervisor(&backend, cfg, resolver, shared);
            })
            .map_err(|e| CameraError::Io {
                path: config.device_path.clone(),
                source: e,
            })?;

        Ok(Self {
            config,
            latest_frame,
            is_ready,
            running,
            last_activity,
            health,
            device_path,
            status,
            stream_started_ns,
            identity_changes,
            worker_handle: Some(handle),
        })
    }

    /// Returns the device path the supervisor currently targets (it changes only when a
    /// resolver re-resolves the camera after device loss).
    pub fn current_device_path(&self) -> PathBuf {
        self.device_path
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Returns the configuration used by this camera manager.
    pub fn config(&self) -> &CameraConfig {
        &self.config
    }

    fn idle_expired(&self) -> bool {
        let elapsed = {
            let last = self.last_activity.read().unwrap_or_else(|e| e.into_inner());
            last.elapsed()
        };
        !self.config.idle_timeout.is_zero() && elapsed > self.config.idle_timeout
    }
}

impl CameraManager for V4lCameraManager {
    fn latest_frame(&self) -> Option<Arc<Frame>> {
        if !self.is_ready() {
            return None;
        }
        self.latest_frame.load_full()
    }

    fn is_ready(&self) -> bool {
        if self.idle_expired() {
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
    }

    fn stop(&self) {
        self.running.store(false, Ordering::Release);
        self.is_ready.store(false, Ordering::Release);
    }

    fn health(&self) -> CameraHealth {
        let state = decode_health(self.health.load(Ordering::Acquire));
        // A streaming camera past its idle timeout is about to release the device for
        // auto-standby; report the idle state rather than a failure.
        if state == CameraHealth::Streaming && self.idle_expired() {
            return CameraHealth::Standby;
        }
        state
    }

    fn status(&self) -> CameraStatus {
        if self.is_ready() {
            return CameraStatus::Ready;
        }
        match self.status.get() {
            CameraStatus::Ready => CameraStatus::Starting,
            other => other,
        }
    }

    fn stream_started_mono_ns(&self) -> Option<u64> {
        if !self.is_ready() {
            return None;
        }
        match self.stream_started_ns.load(Ordering::Acquire) {
            0 => None,
            ns => Some(ns),
        }
    }

    fn identity_changes(&self) -> u64 {
        self.identity_changes.load(Ordering::Acquire)
    }
}

impl Drop for V4lCameraManager {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        self.is_ready.store(false, Ordering::Release);
        if let Some(handle) = self.worker_handle.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SupervisorAction {
    Shutdown,
    Suspend,
}

/// Whether the supervisor is resuming the device after an idle auto-standby (GitHub #565).
///
/// The context starts when activity wakes the supervisor from standby and lasts until the
/// device streams again, so every `EBUSY` retry of that resume is reported as such.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct StandbyResume {
    pending: bool,
}

impl StandbyResume {
    /// Activity woke the supervisor from auto-standby.
    fn entered(&mut self) {
        self.pending = true;
    }

    /// The device published a frame or the stream ended cleanly: the resume is over.
    fn streamed(&mut self) {
        self.pending = false;
    }

    /// `true` when `err` is a busy device met while resuming from auto-standby.
    fn busy_after_standby(&self, err: &CameraError) -> bool {
        self.pending && err.is_device_busy()
    }
}

/// Journal line for a camera open refused with `EBUSY` (GitHub #565, owner decision Q4 a).
///
/// The daemon holds the device exclusively only while it streams: during auto-standby another
/// seat user (systemd `uaccess` ACL) or a member of the `video` group may open it. The line is
/// written to the journal only, names no holder and never scans `/proc`.
fn device_busy_warning(path: &Path, resuming_from_standby: bool, backoff: Duration) -> String {
    if resuming_from_standby {
        format!(
            "Camera '{}' could not be resumed from auto-standby: another process holds the \
             device (EBUSY); another local user with seat access or a member of the 'video' \
             group may keep it open; face authentication, presence unlock and evidence capture \
             fail closed until it is released (password authentication is unaffected). Backing \
             off for {:?}",
            path.display(),
            backoff
        )
    } else {
        format!(
            "Camera '{}' is held by another process (EBUSY); face authentication fails closed \
             until it is released. Backing off for {:?}",
            path.display(),
            backoff
        )
    }
}

/// Capture thread entry point: runs the supervisor loop inside `catch_unwind`.
///
/// Under `panic = "unwind"` a panic in the capture thread would otherwise end the thread
/// silently while the daemon keeps running with a stale readiness state. A caught panic
/// marks the camera `Dead`, withdraws readiness and frames, and never restarts (fail-closed).
fn run_v4l_supervisor<B: CaptureBackend>(
    backend: &B,
    config: CameraConfig,
    resolver: Option<Arc<dyn DevicePathResolver>>,
    shared: SupervisorShared,
) {
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
        supervise(backend, &config, resolver.as_deref(), &shared);
    }));

    shared.withdraw_frames();
    shared.status.set(CameraStatus::Stopped);
    if outcome.is_err() {
        shared.set_health(CameraHealth::Dead);
        error!(
            "Camera capture supervisor panicked; camera marked dead and unavailable until daemon restart (fail-closed)"
        );
    }
}

/// Supervisor loop handling device reconnection, re-resolution, streaming, exponential
/// backoff, and auto-standby.
fn supervise<B: CaptureBackend>(
    backend: &B,
    config: &CameraConfig,
    resolver: Option<&dyn DevicePathResolver>,
    shared: &SupervisorShared,
) {
    let mut active = config.clone();
    let mut current_backoff = config.min_backoff;
    // No colour camera, or none at all, can last for days: one warning, not one per retry.
    let mut absence_logged = None;
    // Pinned at the first accepted open, for the supervisor lifetime (GitHub #491).
    let mut identity: Option<NodeIdentity> = None;
    let mut resume = StandbyResume::default();

    while shared.running.load(Ordering::Acquire) {
        match open_and_stream(backend, &active, shared, &mut identity) {
            Ok(SupervisorAction::Shutdown) => {
                // Clean shutdown requested
                break;
            }
            Ok(SupervisorAction::Suspend) => {
                resume.streamed();
                absence_logged = None;
                shared.withdraw_frames();
                shared.set_health(CameraHealth::Standby);
                shared.status.set(CameraStatus::Suspended);
                current_backoff = config.min_backoff;

                // Suspended state: wait for notify_activity() or shutdown
                while shared.running.load(Ordering::Acquire) {
                    let recent_activity = {
                        let last = shared
                            .last_activity
                            .read()
                            .unwrap_or_else(|e| e.into_inner());
                        config.idle_timeout.is_zero() || last.elapsed() < config.idle_timeout
                    };
                    if recent_activity {
                        info!(
                            "Camera activity requested on '{}'; resuming from auto-standby",
                            active.device_path.display()
                        );
                        shared.set_health(CameraHealth::Starting);
                        shared.status.set(CameraStatus::Starting);
                        resume.entered();
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
            Err(err) => {
                // A published frame means this attempt streamed successfully: the failure
                // count restarts instead of accumulating across healthy sessions.
                if shared.latest_frame.load().is_some() {
                    shared.status.set(CameraStatus::Starting);
                    resume.streamed();
                    absence_logged = None;
                }
                shared.withdraw_frames();
                shared.set_health(CameraHealth::Recovering);
                shared.status.record_error(err.kind());

                if err.is_device_busy() {
                    warn!(
                        "{}",
                        device_busy_warning(
                            &active.device_path,
                            resume.busy_after_standby(&err),
                            current_backoff
                        )
                    );
                } else if absence_logged == Some(err.kind()) {
                    debug!("{err}");
                } else {
                    absence_logged = Some(err.kind()).filter(|kind| {
                        matches!(
                            kind,
                            CameraErrorKind::NotColour | CameraErrorKind::DeviceNotFound
                        )
                    });
                    warn!(
                        "Camera error on '{}': {}. Backing off for {:?}",
                        active.device_path.display(),
                        err,
                        current_backoff
                    );
                }

                // Sleep backoff with periodic running check
                let sleep_start = Instant::now();
                while shared.running.load(Ordering::Acquire)
                    && sleep_start.elapsed() < current_backoff
                {
                    let rem = current_backoff.saturating_sub(sleep_start.elapsed());
                    thread::sleep(Duration::from_millis(20).min(rem));
                }

                // Exponential backoff doubling up to max_backoff
                current_backoff = (current_backoff.saturating_mul(2)).min(config.max_backoff);

                // Re-resolve the device at most once per backoff period when the current path
                // no longer designates a usable capture device (GitHub #151).
                // Once a node was accepted, the resolver is asked for its sensor type only and a
                // switch is a device change that suspends face authentication (GitHub #491).
                if shared.running.load(Ordering::Acquire) && warrants_reresolution(&err) {
                    let pinned = identity.as_ref().map(|pin| pin.sensor_type);
                    if let Some(new_path) = resolver.and_then(|r| r.resolve_for(pinned)) {
                        if new_path != active.device_path {
                            if let Some(pin) = identity.as_mut() {
                                shared.record_identity_change();
                                pin.bus_info = None;
                                pin.controls = None;
                                warn!(
                                    "Camera re-resolved from '{}' to '{}' ({:?} sensor) after a \
                                     device loss; reopening. Face authentication and presence \
                                     unlock are suspended until the next password unlock or login",
                                    active.device_path.display(),
                                    new_path.display(),
                                    pin.sensor_type
                                );
                            } else {
                                info!(
                                    "Camera re-resolved from '{}' to '{}'; reopening",
                                    active.device_path.display(),
                                    new_path.display()
                                );
                            }
                            {
                                let mut guard = shared
                                    .device_path
                                    .write()
                                    .unwrap_or_else(|e| e.into_inner());
                                guard.clone_from(&new_path);
                            }
                            active.device_path = new_path;
                            current_backoff = config.min_backoff;
                        }
                    }
                }
            }
        }
    }
}

/// Priority order for automatic format negotiation:
/// RGB24 (highest priority, uncompressed) -> YUYV -> NV12 -> MJPEG -> Grey.
pub const FORMAT_PRIORITY: [PixelFormat; 5] = [
    PixelFormat::Rgb24,
    PixelFormat::Yuyv,
    PixelFormat::Nv12,
    PixelFormat::Mjpeg,
    PixelFormat::Grey,
];

/// Negotiates the optimal capture pixel format given supported formats and optional preferred format.
pub fn negotiate_format(
    supported: &[PixelFormat],
    preferred: Option<PixelFormat>,
) -> Result<PixelFormat, CameraError> {
    if supported.is_empty() {
        return Err(CameraError::NoSupportedFormats);
    }

    if let Some(pref) = preferred {
        if supported.contains(&pref) {
            return Ok(pref);
        }
    }

    for &prio in &FORMAT_PRIORITY {
        if supported.contains(&prio) {
            return Ok(prio);
        }
    }

    Err(CameraError::NoCompatibleFormat {
        supported: supported.to_vec(),
    })
}

/// Capture format and sensor classification chosen for an opened device (GitHub #169).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapturePlan {
    /// Pixel format requested with `VIDIOC_S_FMT`.
    pub format: PixelFormat,
    /// Classification of the opened node, stamped on every captured [`Frame`].
    pub sensor_type: SensorType,
}

/// Classifies the opened node and negotiates its capture format.
///
/// The sensor is classified with the same [`crate::classify_sensor`] rule the resolver uses for
/// selection. On an [`SensorType::Infrared`] node with automatic negotiation, `Grey` is
/// preferred when offered so that the IR sensor delivers its native single-channel data; an
/// explicitly configured format is still honored. With no enumerated format, the configured
/// format is used as-is.
///
/// # Errors
///
/// Returns the [`negotiate_format`] error when no supported format is compatible.
pub fn plan_capture(
    card_name: &str,
    supported: &[PixelFormat],
    config: &CameraConfig,
) -> Result<CapturePlan, CameraError> {
    plan_capture_with_hints(card_name, supported, &SensorHints::default(), config)
}

/// [`plan_capture`] with [`SensorHints`] (by-id link name, frame sizes), classified with
/// [`classify_sensor_with_hints`] exactly as the resolver does (GitHub #195).
///
/// # Errors
///
/// Returns the [`negotiate_format`] error when no supported format is compatible.
pub fn plan_capture_with_hints(
    card_name: &str,
    supported: &[PixelFormat],
    hints: &SensorHints,
    config: &CameraConfig,
) -> Result<CapturePlan, CameraError> {
    let sensor_type = classify_sensor_with_hints(card_name, supported, hints);
    let format = if supported.is_empty() {
        config.format
    } else {
        let preferred = if !config.auto_format {
            Some(config.format)
        } else if sensor_type == SensorType::Infrared {
            Some(PixelFormat::Grey)
        } else {
            None
        };
        negotiate_format(supported, preferred)?
    };
    Ok(CapturePlan {
        format,
        sensor_type,
    })
}

/// Maps a V4L2 FourCC to a known `PixelFormat`.
pub fn fourcc_to_pixel_format(fourcc: FourCC) -> Option<PixelFormat> {
    match &fourcc.repr {
        b"RGB3" | b"RGB4" | b"BGR3" => Some(PixelFormat::Rgb24),
        b"YUYV" => Some(PixelFormat::Yuyv),
        b"NV12" => Some(PixelFormat::Nv12),
        b"MJPG" => Some(PixelFormat::Mjpeg),
        b"GREY" | b"Y800" | b"Y8  " => Some(PixelFormat::Grey),
        _ => None,
    }
}

/// Maps a `PixelFormat` to its canonical V4L2 FourCC representation.
pub fn pixel_format_to_fourcc(format: PixelFormat) -> FourCC {
    match format {
        PixelFormat::Yuyv => FourCC::new(b"YUYV"),
        PixelFormat::Rgb24 => FourCC::new(b"RGB3"),
        PixelFormat::Grey => FourCC::new(b"GREY"),
        PixelFormat::Mjpeg => FourCC::new(b"MJPG"),
        PixelFormat::Nv12 => FourCC::new(b"NV12"),
    }
}

/// Classification hints of the node the capture supervisor opens.
///
/// The by-id name is taken when `device_path` is itself a `/dev/v4l/by-id/` link (always the
/// case for an auto-resolved node that udev aliased); a `/dev/videoN` path has none here, and
/// the open path then fills it from the node's by-id alias with [`supervisor_alias_hints`]
/// (GitHub #289). Unlike the
/// resolver, the shared by-id stem rule is deliberately **not** applied: the supervisor sees
/// only the opened node, and keeping the name makes its hints a superset of the resolver's, so
/// it can only classify a node Infrared (stricter IR PAD policy) where the resolver said RGB,
/// never the reverse (ADR 2026-10-01 "Capture Supervisor Keeps the By-Id IR Token on Shared
/// Stems", GitHub #287).
pub fn supervisor_sensor_hints(device_path: &Path, frame_sizes: Vec<(u32, u32)>) -> SensorHints {
    SensorHints {
        by_id_name: crate::resolver::by_id_name_of_path(device_path),
        frame_sizes,
    }
}

/// Completes supervisor hints with the by-id alias of a plain `/dev/videoN` path (GitHub #289).
///
/// When `hints` carries no by-id name (the opened path is not itself a by-id link), the
/// persistent aliases of `by_id_dir` are read through the single bounded scanner
/// ([`SystemCameraEnumerator::by_id_aliases`], at most [`crate::resolver::MAX_BY_ID_ENTRIES`]
/// entries, dangling links skipped) and the name of an alias resolving to the same node is
/// filled in; among several, one carrying an IR token is preferred, otherwise the smallest name.
/// A name already present is never replaced and the frame sizes are kept, so the classifier's
/// input only gains a by-id hint: the scorer is monotonic in it, and a node can only move from
/// `Rgb` to `Infrared` (stricter IR PAD policy), never the reverse. Any I/O failure (missing
/// node or directory) leaves `hints` unchanged.
pub fn supervisor_alias_hints(
    hints: SensorHints,
    device_path: &Path,
    by_id_dir: &Path,
) -> SensorHints {
    if hints.by_id_name.is_some() {
        return hints;
    }
    let Ok(node) = std::fs::canonicalize(device_path) else {
        return hints;
    };
    let names: Vec<String> = SystemCameraEnumerator::with_by_id_dir(by_id_dir)
        .by_id_aliases()
        .into_iter()
        .filter(|(_, target)| *target == node)
        .filter_map(|(alias, _)| {
            alias
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .collect();
    let chosen = names
        .iter()
        .find(|name| has_ir_token(name))
        .or_else(|| names.first())
        .cloned();
    SensorHints {
        by_id_name: chosen,
        ..hints
    }
}

/// Combines the end of a streaming session with the outcome of the guarded stream teardown.
///
/// A streaming error wins (the teardown failure is only logged). After a clean shutdown the
/// teardown failure is logged and the shutdown proceeds. After an idle suspend it becomes a
/// [`CameraError::StreamTeardown`] (an `Io` error): the supervisor backs off and reopens,
/// instead of a supervisor panic that marks the camera `Dead` (GitHub #289).
fn settle_stream_teardown(
    device_path: &Path,
    session: Result<SupervisorAction, CameraError>,
    teardown: std::io::Result<()>,
) -> Result<SupervisorAction, CameraError> {
    let Err(teardown_err) = teardown else {
        return session;
    };
    warn!(
        "Camera stream teardown failed on '{}': {}",
        device_path.display(),
        teardown_err
    );
    match session {
        Ok(SupervisorAction::Suspend) => Err(CameraError::StreamTeardown {
            path: device_path.to_path_buf(),
            reason: teardown_err.to_string(),
        }),
        other => other,
    }
}

/// Plans the capture of a node that must be a colour camera, the only kind an installed build
/// streams (ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven").
///
/// Both halves of a colour and infrared module often carry the same names, with `IR` in them. The
/// supervisor sees one node only, so when a name alone decided it asks the resolver which names
/// are shared and classifies again without them: the colour half the resolver accepts streams.
fn plan_colour_capture<B: CaptureBackend>(
    backend: &B,
    mut card: &str,
    supported: &[PixelFormat],
    mut hints: SensorHints,
    config: &CameraConfig,
) -> Result<CapturePlan, CameraError> {
    let (_, reason) = explain_sensor_classification(card, supported, &hints);
    if matches!(
        reason,
        ClassificationReason::ByIdIrToken | ClassificationReason::CardNameIrMarker
    ) {
        let shared = backend.shared_names(&config.device_path);
        if shared.by_id {
            hints.by_id_name = None;
        }
        if shared.card {
            card = "";
        }
    }
    let found = classify_sensor_with_hints(card, supported, &hints);
    if found != SensorType::Rgb {
        return Err(CameraError::NotColour {
            path: config.device_path.clone(),
            found,
        });
    }
    plan_capture_with_hints(card, supported, &hints, config)
}

/// Opens device, allocates MMAP queue, discards warmup frames, and streams frames into RAM snapshot.
fn open_and_stream<B: CaptureBackend>(
    backend: &B,
    config: &CameraConfig,
    shared: &SupervisorShared,
    identity: &mut Option<NodeIdentity>,
) -> Result<SupervisorAction, CameraError> {
    // The device is closed through the `v4l` guard on every return path (GitHub #314): `Drop
    // for v4l::device::Handle` unwraps `close(2)`. It is declared before the stream, so it is
    // dropped after it.
    let opened = DropGuarded::new(
        backend
            .open_device(&config.device_path)
            .map_err(|e| CameraError::from_io_error(config.device_path.clone(), e))?,
    );
    let device = opened.get().ok_or_else(|| {
        CameraError::from_io_error(
            config.device_path.clone(),
            std::io::Error::from_raw_os_error(libc::ENODEV),
        )
    })?;

    // Guarded in production (`V4lBackend`): a `v4l` panic becomes this error (GitHub #287).
    let caps = device
        .capabilities()
        .map_err(|e| CameraError::QueryCapabilities {
            path: config.device_path.clone(),
            reason: e.to_string(),
        })?;

    if !caps.video_capture {
        return Err(CameraError::UnsupportedCapability {
            path: config.device_path.clone(),
        });
    }

    // A virtual or output-capable node lets a local process inject frames (GitHub #307): it
    // is refused, explicit `camera_device` included, unless the deployment opted in.
    if let Some(rejection) = virtual_node_rejection(&caps.driver, caps.device_caps) {
        if !config.allow_virtual_device {
            return Err(CameraError::VirtualDevice {
                path: config.device_path.clone(),
                reason: rejection.description(),
            });
        }
        warn!(
            "Opening '{}' although it is not a physical camera ({}): allow_virtual_camera is \
             set; never use this outside a test setup",
            config.device_path.display(),
            rejection.as_str()
        );
    }

    // Query hardware-supported formats via VIDIOC_ENUM_FMT
    let fourccs: Vec<FourCC> = device.pixel_formats(&config.device_path);
    // Deep-greyscale IR fourccs (Y8I/Y10/Y12/Y16) are delivered as Grey (GitHub #195).
    let supported = delivered_formats(&fourccs);

    // Classify the opened node on its own hints (`supervisor_sensor_hints`), then negotiate
    // its format. Frames are stamped with the sensor type so an IR node streaming a colour
    // format still takes the IR PAD policy (GitHub #169, #195).
    let hints = supervisor_sensor_hints(
        &config.device_path,
        device.frame_sizes(&config.device_path, &fourccs),
    );
    // A plain `/dev/videoN` path carries no by-id name: look up its alias (GitHub #289). It can
    // only add an IR stamp, never remove one (`supervisor_alias_hints`).
    let hints = supervisor_alias_hints(hints, &config.device_path, Path::new(DEFAULT_BY_ID_DIR));
    let plan = if config.sensor_preference.allows_infrared() {
        plan_capture_with_hints(&caps.card, &supported, &hints, config)?
    } else {
        plan_colour_capture(backend, &caps.card, &supported, hints, config)?
    };
    let target_format = plan.format;

    // Identity pin (GitHub #491): a node of another sensor type than the first accepted node
    // never streams (#502), and another device answering the same path is a device change
    // (#538; a cloned gadget in the same port keeps the same bus and is not detected).
    if let Some(pin) = identity.as_mut() {
        if plan.sensor_type != pin.sensor_type {
            warn!(
                "Camera '{}' is classified {:?} but the pinned sensor is {:?}; refusing it \
                 (camera not ready, password fallback)",
                config.device_path.display(),
                plan.sensor_type,
                pin.sensor_type
            );
            return Err(CameraError::SensorMismatch {
                path: config.device_path.clone(),
                expected: pin.sensor_type,
                found: plan.sensor_type,
            });
        }
        if !caps.bus_info.is_empty() {
            match pin.bus_info.as_deref() {
                Some(recorded) if recorded != caps.bus_info => {
                    shared.record_identity_change();
                    warn!(
                        "Camera '{}' is now answered on bus '{}' instead of '{}': another \
                         device. Face authentication and presence unlock are suspended until \
                         the next password unlock or login",
                        config.device_path.display(),
                        caps.bus_info,
                        recorded
                    );
                    pin.bus_info = Some(caps.bus_info.clone());
                    pin.controls = None;
                }
                Some(_) => {}
                None => pin.bus_info = Some(caps.bus_info.clone()),
            }
        }
    }

    let wire_format = select_wire_format(target_format, &fourccs);
    let fourcc = wire_format.fourcc();

    let req_format = v4l::Format::new(config.width, config.height, fourcc);
    // uvcvideo reports a node streamed by another process (e.g. the daemon) as EBUSY here,
    // not at open(): classify it as `DeviceBusy` (GitHub #150).
    let actual_format = device.apply_format(&req_format).map_err(|e| {
        CameraError::from_ioctl_error(config.device_path.clone(), e, |reason| {
            CameraError::SetFormat {
                path: config.device_path.clone(),
                width: config.width,
                height: config.height,
                format: target_format,
                reason,
            }
        })
    })?;

    // Honour what the driver granted, not what was requested (GitHub #192): the fourcc may be
    // substituted (e.g. when VIDIOC_ENUM_FMT failed and the configured format was requested
    // blindly) and rows may be padded.
    // A deep-greyscale fourcc (Y8I/Y10/Y12/Y16, GitHub #195) has a known 16-bit layout: it is
    // validated with its wire stride and normalised to Grey in the capture loop.
    let deep_grey = DeepGreyFormat::from_fourcc(actual_format.fourcc);
    let negotiated = match deep_grey {
        Some(_) => validate_deep_grey_format(
            target_format,
            actual_format.width,
            actual_format.height,
            actual_format.stride,
        ),
        None => validate_negotiated_format(
            target_format,
            actual_format.fourcc.repr,
            actual_format.width,
            actual_format.height,
            actual_format.stride,
        ),
    };
    let layout = negotiated.map_err(|e| CameraError::SetFormat {
        path: config.device_path.clone(),
        width: config.width,
        height: config.height,
        format: target_format,
        reason: e.to_string(),
    })?;
    if layout.substituted {
        warn!(
            "Camera '{}' substituted {:?} for the requested {:?}; frames are labelled {:?}",
            config.device_path.display(),
            layout.format,
            target_format,
            layout.format
        );
    }

    // Image controls (GitHub #537): pinned at the first accepted open, restored at every later
    // open before the stream starts; a control that cannot be restored refuses the stream.
    let controls = verify_image_controls(device, &config.device_path, identity.as_ref())?;
    match identity.as_mut() {
        Some(pin) => {
            if pin.controls.is_none() {
                pin.controls = Some(controls);
            }
        }
        None => {
            *identity = Some(NodeIdentity {
                sensor_type: plan.sensor_type,
                bus_info: (!caps.bus_info.is_empty()).then(|| caps.bus_info.clone()),
                controls: Some(controls),
            });
        }
    }

    // Request the configured frame rate (VIDIOC_S_PARM, GitHub #193). Drivers without
    // frame-interval control keep their default rate: best-effort, logged, never fatal.
    let granted = apply_frame_rate(&config.device_path, config.fps, |numerator, denominator| {
        device.apply_frame_interval(numerator, denominator)
    })
    .granted_fps();

    // Bounded DQBUF wait (GitHub #194): three frame intervals clamped to 150-250 ms, so the
    // capture thread re-checks `running` at least every 250 ms and Drop completes within the
    // 500 ms Criterion C9 budget even on a stalled camera. Consecutive timeouts escalate to
    // `Starved` after MAX_STREAM_STALL.
    let poll_timeout = dqbuf_poll_timeout(granted.unwrap_or(config.fps));

    // Guarded in production (`V4lBackend::start_stream` uses `mmap_stream_guarded`); the poll
    // timeout is applied to the new stream before its first DQBUF, as before.
    let mut source = device.start_stream(4, poll_timeout).map_err(|e| {
        CameraError::from_ioctl_error(config.device_path.clone(), e, |reason| {
            CameraError::StreamCreate {
                path: config.device_path.clone(),
                reason,
            }
        })
    })?;
    // Stream set-up instant (GitHub #331): v4l 0.14 issues VIDIOC_STREAMON at the first
    // dequeue of `run_capture_loop`, so this stamp is never later than a frame of this stream.
    // A clock failure stores 0 (unknown).
    shared
        .stream_started_ns
        .store(monotonic_nanos(), Ordering::Release);

    info!(
        "Camera stream initialized on '{}' ({}x{}, {:?}, stride {}, sensor {:?}, poll {:?})",
        config.device_path.display(),
        layout.width,
        layout.height,
        layout.format,
        layout.bytes_per_line,
        plan.sensor_type,
        poll_timeout
    );

    let settings = StreamSettings {
        config,
        device_path: &config.device_path,
        layout,
        sensor_type: plan.sensor_type,
        poll_timeout,
        deep_grey,
    };
    let targets = StreamTargets {
        latest_frame: &shared.latest_frame,
        is_ready: &shared.is_ready,
        running: &shared.running,
        last_activity: &shared.last_activity,
        health: &shared.health,
        streaming_health: HEALTH_STREAMING,
    };
    let session = match run_capture_loop(&mut source, &settings, &targets, &monotonic_nanos) {
        Ok(StreamExit::Shutdown) => Ok(SupervisorAction::Shutdown),
        Ok(StreamExit::Suspend) => {
            info!(
                "Camera idle timeout reached on '{}'; releasing device handle for auto-standby",
                config.device_path.display()
            );
            Ok(SupervisorAction::Suspend)
        }
        Err(err) => Err(err),
    };
    // `Drop for mmap::Stream` issues VIDIOC_STREAMOFF and panics on any failure but ENODEV;
    // dropping through the guard turns that into a recoverable error (GitHub #289). The stream
    // borrows `device`, so it is torn down here, before the device handle closes.
    let teardown = guarded_v4l_drop(source);
    settle_stream_teardown(&config.device_path, session, teardown)
}

/// Reads the pinned image controls of the opened node and, when a baseline exists, restores
/// every control whose value changed (GitHub #537). Returns the current snapshot (the baseline
/// to record when none exists yet).
///
/// # Errors
///
/// [`CameraError::ControlsTampered`] when a changed control still differs after the restore.
fn verify_image_controls<D: CaptureDevice>(
    device: &D,
    device_path: &Path,
    identity: Option<&NodeIdentity>,
) -> Result<ImageControlSnapshot, CameraError> {
    let current = device.read_image_controls();
    let Some(baseline) = identity.and_then(|pin| pin.controls.as_ref()) else {
        return Ok(current);
    };
    let changed = changed_controls(baseline, &current);
    if changed.is_empty() {
        return Ok(current);
    }
    for pinned in &changed {
        warn!(
            "Camera '{}' control {} was changed outside soos-daemon; restoring {}",
            device_path.display(),
            control_name(pinned.id),
            pinned.value
        );
        if let Err(err) = device.write_image_control(pinned.id, pinned.value) {
            warn!(
                "Camera '{}' control {} could not be restored: {}",
                device_path.display(),
                control_name(pinned.id),
                err
            );
        }
    }
    let restored = device.read_image_controls();
    if changed_controls(baseline, &restored).is_empty() {
        Ok(restored)
    } else {
        warn!(
            "Camera '{}' image controls could not be restored; refusing to stream (camera not \
             ready, password fallback)",
            device_path.display()
        );
        Err(CameraError::ControlsTampered {
            path: device_path.to_path_buf(),
        })
    }
}

/// [`CaptureSource`] over a V4L2 MMAP stream.
struct V4lCaptureSource<'a> {
    stream: v4l::io::mmap::Stream<'a>,
    handle: Arc<v4l::device::Handle>,
}

impl CaptureSource for V4lCaptureSource<'_> {
    fn wait_ready(&mut self, timeout: Duration) -> std::io::Result<bool> {
        let timeout_ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        self.handle
            .poll(libc::POLLIN, timeout_ms)
            .map(|ready| ready > 0)
    }

    fn next_buffer(&mut self) -> std::io::Result<(&[u8], BufferMeta)> {
        let (buf, meta) = CaptureStream::next(&mut self.stream)?;
        // GitHub #503: keep the driver capture time (trusted only on CLOCK_MONOTONIC) and the
        // driver sequence. A negative `timeval` field is invalid and leaves the stamp untrusted.
        #[allow(
            clippy::useless_conversion,
            reason = "time_t is i32 on 32-bit targets and i64 on 64-bit targets"
        )]
        let timestamp_ns = buffer_timestamp_ns(
            meta.flags.bits(),
            i64::from(meta.timestamp.sec),
            i64::from(meta.timestamp.usec),
        );
        Ok((
            buf,
            BufferMeta {
                bytesused: meta.bytesused,
                error_flag: meta.flags.contains(v4l::buffer::Flags::ERROR),
                timestamp_ns,
                sequence: meta.sequence,
            },
        ))
    }

    fn resync(&mut self) -> std::io::Result<()> {
        CaptureStream::dequeue(&mut self.stream).map(|_| ())
    }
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

#[cfg(test)]
#[allow(
    clippy::panic,
    reason = "Unit tests use direct assertions on the teardown outcome"
)]
mod tests {
    use super::*;

    fn panic_error() -> std::io::Error {
        std::io::Error::other(crate::v4l_guard::V4L_PANIC_MESSAGE)
    }

    #[test]
    fn test_cag_teardown_failure_after_suspend_backs_off() {
        let path = Path::new("/dev/video0");
        let settled =
            settle_stream_teardown(path, Ok(SupervisorAction::Suspend), Err(panic_error()));
        match settled {
            Err(err @ CameraError::StreamTeardown { .. }) => {
                assert_eq!(err.kind(), crate::status::CameraErrorKind::Io);
                assert!(!warrants_reresolution(&err), "same device, plain backoff");
            }
            other => panic!("expected StreamTeardown, got {other:?}"),
        }
    }

    #[test]
    fn test_cag_teardown_failure_keeps_shutdown_and_streaming_errors() {
        let path = Path::new("/dev/video0");
        assert!(matches!(
            settle_stream_teardown(path, Ok(SupervisorAction::Shutdown), Err(panic_error())),
            Ok(SupervisorAction::Shutdown)
        ));
        assert!(matches!(
            settle_stream_teardown(path, Err(CameraError::Starved), Err(panic_error())),
            Err(CameraError::Starved)
        ));
        for action in [SupervisorAction::Shutdown, SupervisorAction::Suspend] {
            assert_eq!(
                settle_stream_teardown(path, Ok(action), Ok(())).ok(),
                Some(action)
            );
        }
        assert!(matches!(
            settle_stream_teardown(path, Err(CameraError::Starved), Ok(())),
            Err(CameraError::Starved)
        ));
    }

    /// COW5 (GitHub #565): a resume from auto-standby refused with `EBUSY` names the standby,
    /// the possible foreign holders and the fail-closed consequence, in the journal only.
    #[test]
    fn test_cow_busy_resume_from_standby_warning_names_foreign_holders() {
        let path = Path::new("/dev/v4l/by-id/usb-test-video-index0");
        let line = device_busy_warning(path, true, Duration::from_millis(400));
        for needle in [
            "/dev/v4l/by-id/usb-test-video-index0",
            "auto-standby",
            "EBUSY",
            "another local user",
            "'video' group",
            "fail closed",
            "400ms",
        ] {
            assert!(line.contains(needle), "missing {needle:?} in {line:?}");
        }
    }

    /// COW6 (GitHub #565): any other `EBUSY` keeps a plain line, and neither line claims the
    /// daemon is the only possible owner nor reports a `/proc` holder scan.
    #[test]
    fn test_cow_busy_warning_outside_resume_stays_plain_and_scan_free() {
        let path = Path::new("/dev/video0");
        let plain = device_busy_warning(path, false, Duration::from_millis(100));
        assert!(
            plain.contains("/dev/video0") && plain.contains("EBUSY"),
            "{plain:?}"
        );
        assert!(!plain.contains("auto-standby"), "{plain:?}");
        let resumed = device_busy_warning(path, true, Duration::from_millis(100));
        for line in [&plain, &resumed] {
            assert!(!line.contains("only owner"), "{line:?}");
            assert!(!line.contains("/proc"), "{line:?}");
        }
    }

    /// COW7 (GitHub #565): the resume context lasts until the device streams again, so every
    /// `EBUSY` retry after a standby keeps the explicit warning, and a stream clears it.
    #[test]
    fn test_cow_resume_context_lasts_until_a_frame_is_published() {
        let busy = CameraError::Simulated {
            code: libc::EBUSY,
            message: "busy".into(),
        };
        let other = CameraError::Starved;
        let mut resume = StandbyResume::default();
        assert!(!resume.busy_after_standby(&busy));
        resume.entered();
        assert!(resume.busy_after_standby(&busy));
        assert!(
            resume.busy_after_standby(&busy),
            "a retry keeps the context"
        );
        assert!(!resume.busy_after_standby(&other), "not a busy device");
        resume.streamed();
        assert!(!resume.busy_after_standby(&busy));
    }
}

#[cfg(test)]
mod supervisor_tests;
