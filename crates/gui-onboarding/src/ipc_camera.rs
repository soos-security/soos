//! IPC Camera Manager proxying live preview frames from `soos-daemon` over Unix domain socket.
//!
//! Authorization contract (GitHub #143): the daemon serves `RequestKind::PreviewFrame` only to
//! a root peer or to a UID explicitly listed in its `[preview]` configuration. A refusal arrives
//! as a standard `Response` (`ProtocolError`) bound to the request nonce; this client surfaces it
//! as [`IpcPreviewError::Unauthorized`] and stops polling instead of hammering the daemon.
//!
//! Preview payloads are validated by [`frame_from_preview`] (GitHub #314, S2): an unknown wire
//! format or a payload whose length disagrees with the geometry is a protocol error. An empty
//! preview after the first frame means the daemon camera failed (GitHub #306): the frozen frame
//! is withdrawn and the source is reported unavailable until frames resume. The daemon sends
//! frames of an infrared sensor as greyscale (wire format 1, GitHub #305); the pipeline refuses
//! them here as it does there (ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven").

use arc_swap::ArcSwapOption;
use soos_camera_v4l::{
    CameraErrorKind, CameraManager, CameraStatus, CameraStatusCell, Frame, PixelFormat,
};
use soos_protocol::codec::{decode, decode_preview};
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    PreviewResponse, ReasonClass, Request, RequestId, RequestKind, Response, Verdict,
    CURRENT_VERSION, MAX_MESSAGE_SIZE, MAX_PREVIEW_MESSAGE_SIZE, MAX_RESPONSE_FUTURE_SKEW_NS,
};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// Read timeout applied to every preview exchange with the daemon.
const PREVIEW_READ_TIMEOUT: Duration = Duration::from_millis(2500);
/// Write timeout applied to every preview exchange with the daemon.
const PREVIEW_WRITE_TIMEOUT: Duration = Duration::from_millis(500);
/// Poll interval targeting roughly 30 preview frames per second, measured from one request to
/// the next (see [`frame_cadence_delay`]); below the daemon default of 40 requests per second.
pub const PREVIEW_POLL_INTERVAL: Duration = Duration::from_millis(33);
/// Back-off applied after the daemon reported a rate-limit refusal.
const RATE_LIMIT_BACKOFF: Duration = Duration::from_millis(250);
/// Back-off applied while the daemon reports itself unavailable.
const UNAVAILABLE_BACKOFF: Duration = Duration::from_millis(100);
/// Delay between reconnection attempts after a transport failure.
const RECONNECT_DELAY: Duration = Duration::from_millis(200);

/// A camera that gives nothing for this long is not warming up: on a PC without a colour camera the
/// service answers without a picture for ever.
const WARM_UP: Duration = Duration::from_secs(5);

/// Without a question from the app for this long, no page shows the camera: the service is asked for
/// nothing, so its camera goes to sleep.
const REST_AFTER: Duration = Duration::from_secs(2);

/// Failure reported by the daemon (or the transport) for a preview request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IpcPreviewError {
    /// The daemon refused to serve preview frames to this peer (`[preview]` policy).
    #[error("soos-daemon reported this user is not authorized to receive the camera preview")]
    Unauthorized,
    /// The daemon throttled this peer (`[preview] max_requests_per_sec`).
    #[error("soos-daemon rate-limited the camera preview requests")]
    RateLimited,
    /// The daemon accepted the request but could not serve it (clock or internal error).
    #[error("soos-daemon reported the camera preview as unavailable")]
    Unavailable,
    /// The reply violated the wire protocol (bounds, codec or nonce binding).
    #[error("soos-daemon returned a malformed camera preview reply")]
    Protocol,
    /// Socket connection, read or write failure.
    #[error("I/O error while talking to the soos-daemon socket")]
    Io,
}

impl IpcPreviewError {
    /// Classifies this failure for the user-visible camera status (CAM-07).
    pub fn kind(self) -> CameraErrorKind {
        match self {
            Self::Unauthorized => CameraErrorKind::SourceUnauthorized,
            Self::RateLimited => CameraErrorKind::SourceRateLimited,
            Self::Unavailable => CameraErrorKind::SourceUnavailable,
            Self::Protocol => CameraErrorKind::SourceProtocol,
            Self::Io => CameraErrorKind::SourceUnreachable,
        }
    }
}

/// Camera manager implementation querying real-time video frames from `soos-daemon`
/// via the `/run/soos/daemon.sock` IPC socket.
pub struct IpcCameraManager {
    latest_frame: Arc<ArcSwapOption<Frame>>,
    is_ready: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    /// The app asked for a picture since the thread last looked.
    wanted: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<IpcPreviewError>>>,
    status: Arc<CameraStatusCell>,
    worker_handle: Option<JoinHandle<()>>,
}

impl IpcCameraManager {
    /// Spawns a background thread streaming preview frames from the specified Unix domain socket path.
    pub fn spawn<P: AsRef<Path>>(socket_path: P) -> Self {
        let path = socket_path.as_ref().to_path_buf();
        let latest_frame = Arc::new(ArcSwapOption::empty());
        let is_ready = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));
        let wanted = Arc::new(AtomicBool::new(true));
        let last_error = Arc::new(Mutex::new(None));
        let status = Arc::new(CameraStatusCell::new());

        let worker = WorkerState {
            latest_frame: Arc::clone(&latest_frame),
            had_frame: AtomicBool::new(false),
            empty_since: Mutex::new(None),
            is_ready: Arc::clone(&is_ready),
            running: Arc::clone(&running),
            wanted: Arc::clone(&wanted),
            last_error: Arc::clone(&last_error),
            status: Arc::clone(&status),
        };

        let handle = thread::Builder::new()
            .name("soos-gui-ipc-cam".to_string())
            .spawn(move || {
                run_ipc_camera_worker(path, &worker);
            })
            .ok();

        Self {
            latest_frame,
            is_ready,
            running,
            wanted,
            last_error,
            status,
            worker_handle: handle,
        }
    }

    /// Spawns an IPC camera manager pointing to the default daemon socket `/run/soos/daemon.sock`.
    pub fn spawn_default() -> Self {
        Self::spawn("/run/soos/daemon.sock")
    }

    /// Probes whether the daemon socket is alive and accepting connections.
    pub fn probe<P: AsRef<Path>>(socket_path: P) -> bool {
        UnixStream::connect(socket_path).is_ok()
    }

    /// Performs one authorization round-trip: connects, sends a single preview request and
    /// reports whether the daemon is willing to serve this user (an empty preview counts as
    /// authorized, a `Response` refusal does not).
    ///
    /// # Errors
    ///
    /// Returns the [`IpcPreviewError`] describing why the preview stream is not usable.
    pub fn probe_preview<P: AsRef<Path>>(socket_path: P) -> Result<(), IpcPreviewError> {
        let mut stream = UnixStream::connect(socket_path).map_err(|_| IpcPreviewError::Io)?;
        configure_stream(&stream);
        let uid = nix::unistd::getuid().as_raw();
        request_preview(&mut stream, uid).map(|_| ())
    }

    /// Returns the most recent failure reported by the daemon or the transport, if any.
    /// Cleared as soon as a frame is successfully received.
    pub fn last_error(&self) -> Option<IpcPreviewError> {
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl CameraManager for IpcCameraManager {
    fn latest_frame(&self) -> Option<Arc<Frame>> {
        if !self.is_ready() {
            return None;
        }
        self.latest_frame.load_full()
    }

    fn is_ready(&self) -> bool {
        self.is_ready.load(Ordering::Acquire)
    }

    fn notify_activity(&self) {
        self.wanted.store(true, Ordering::Release);
    }

    fn stop(&self) {
        self.running.store(false, Ordering::Release);
        self.is_ready.store(false, Ordering::Release);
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
}

impl Drop for IpcCameraManager {
    fn drop(&mut self) {
        self.stop();
        if let Some(handle) = self.worker_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Shared state between the manager and its polling worker thread.
struct WorkerState {
    latest_frame: Arc<ArcSwapOption<Frame>>,
    /// Whether a frame was ever received (an empty preview then means a camera failure).
    had_frame: AtomicBool,
    /// Since when the answers hold no picture.
    empty_since: Mutex<Option<Instant>>,
    is_ready: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    wanted: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<IpcPreviewError>>>,
    status: Arc<CameraStatusCell>,
}

impl WorkerState {
    fn set_error(&self, error: Option<IpcPreviewError>) {
        let previous = std::mem::replace(
            &mut *self.last_error.lock().unwrap_or_else(|e| e.into_inner()),
            error,
        );
        match error {
            Some(err) => {
                self.status.record_error(err.kind());
                if previous != Some(err) {
                    tracing::warn!(error = %err, "soos-daemon camera preview failure");
                }
            }
            None => {
                self.status.set(CameraStatus::Ready);
                if previous.is_some() {
                    tracing::info!("soos-daemon camera preview recovered");
                }
            }
        }
    }

    /// Whether the answers have held no picture for longer than a camera needs to start.
    fn is_late(&self) -> bool {
        let mut since = self.empty_since.lock().unwrap_or_else(|e| e.into_inner());
        since.get_or_insert_with(Instant::now).elapsed() >= WARM_UP
    }

    fn forget_empty(&self) {
        *self.empty_since.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn not_ready(&self) {
        self.is_ready.store(false, Ordering::Release);
    }

    /// Nobody looks: nothing of the last picture is kept, and the next one is a first one.
    fn rest(&self) {
        self.not_ready();
        self.latest_frame.store(None);
        self.had_frame.store(false, Ordering::Release);
        self.forget_empty();
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.status.set(CameraStatus::Starting);
    }
}

fn configure_stream(stream: &UnixStream) {
    let _ = stream.set_read_timeout(Some(PREVIEW_READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(PREVIEW_WRITE_TIMEOUT));
}

/// Generates a fresh 256-bit request nonce binding the daemon reply to this request.
fn fresh_request_id() -> Result<RequestId, IpcPreviewError> {
    let mut nonce: RequestId = [0u8; 32];
    getrandom::fill(&mut nonce).map_err(|_| IpcPreviewError::Io)?;
    Ok(nonce)
}

/// Sends one `PreviewFrame` request and decodes the reply.
///
/// A reply that decodes as a standard `Response` is always a refusal: bound to the request nonce
/// and fresh, it is mapped to the matching [`IpcPreviewError`], otherwise it is
/// [`IpcPreviewError::Protocol`]. Any other reply must decode as a bounded `PreviewResponse`.
fn request_preview(stream: &mut UnixStream, uid: u32) -> Result<PreviewResponse, IpcPreviewError> {
    let request_id = fresh_request_id()?;
    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::PreviewFrame,
        request_id,
        uid_hint: uid,
        service: "soos-gui".to_string(),
        deadline_monotonic_ns: u64::MAX,
    };
    let encoded_req = encode_request(&req).map_err(|_| IpcPreviewError::Protocol)?;
    stream
        .write_all(&encoded_req)
        .and_then(|()| stream.flush())
        .map_err(|_| IpcPreviewError::Io)?;

    let mut len_bytes = [0u8; 4];
    stream
        .read_exact(&mut len_bytes)
        .map_err(|_| IpcPreviewError::Io)?;
    let declared_size =
        usize::try_from(u32::from_be_bytes(len_bytes)).map_err(|_| IpcPreviewError::Protocol)?;
    if declared_size == 0 || declared_size > MAX_PREVIEW_MESSAGE_SIZE {
        return Err(IpcPreviewError::Protocol);
    }

    let total_size = declared_size.saturating_add(4);
    // The reply holds camera pixels: wiped on drop (GitHub #314, CAM-NEW-6).
    let mut buf = Zeroizing::new(vec![0u8; total_size]);
    if let Some(prefix) = buf.get_mut(..4) {
        prefix.copy_from_slice(&len_bytes);
    }
    let payload_slot = buf.get_mut(4..).ok_or(IpcPreviewError::Protocol)?;
    stream
        .read_exact(payload_slot)
        .map_err(|_| IpcPreviewError::Io)?;

    // A refusal is a small standard `Response` echoing our nonce. Like pam_soos.so and
    // soos-admin test-pam (GitHub #289), its CLOCK_MONOTONIC stamps are checked with the shared
    // skew bound: a stale, unstamped or future-dated `Response` is a protocol error, never a
    // verdict (a clock read failure passes 0 and is rejected too, fail closed).
    if declared_size <= MAX_MESSAGE_SIZE {
        if let Ok(resp) = decode::<Response>(&buf) {
            // Never retried as a frame: a foreign nonce can also decode as a `PreviewResponse`.
            if !resp.matches_request(&request_id)
                || resp
                    .check_freshness(monotonic_now_ns(), MAX_RESPONSE_FUTURE_SKEW_NS)
                    .is_err()
            {
                return Err(IpcPreviewError::Protocol);
            }
            return Err(map_refusal(&resp));
        }
    }

    decode_preview::<PreviewResponse>(&buf).map_err(|_| IpcPreviewError::Protocol)
}

/// Reads `CLOCK_MONOTONIC` in nanoseconds, the clock `soos-daemon` stamps responses with.
/// Returns 0 (rejected by `Response::check_freshness`) when the clock cannot be read.
fn monotonic_now_ns() -> u64 {
    nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC)
        .ok()
        .and_then(|ts| {
            let secs = u64::try_from(ts.tv_sec()).ok()?;
            let nanos = u64::try_from(ts.tv_nsec()).ok()?;
            Some(secs.saturating_mul(1_000_000_000).saturating_add(nanos))
        })
        .unwrap_or(0)
}

fn map_refusal(resp: &Response) -> IpcPreviewError {
    match resp.verdict {
        Verdict::ProtocolError if resp.reason_class == ReasonClass::RateLimited => {
            IpcPreviewError::RateLimited
        }
        Verdict::ProtocolError | Verdict::Deny => IpcPreviewError::Unauthorized,
        Verdict::Unavailable => IpcPreviewError::Unavailable,
        Verdict::Allow => IpcPreviewError::Protocol,
    }
}

// Wire format code of the explicit empty preview (shared `soos-protocol` constant).
use soos_protocol::types::PREVIEW_FORMAT_EMPTY;

/// Maps a preview wire format code to its pixel format; `None` for an unknown code.
fn pixel_format_from_wire(format: u8) -> Option<PixelFormat> {
    match format {
        0 => Some(PixelFormat::Rgb24),
        1 => Some(PixelFormat::Grey),
        2 => Some(PixelFormat::Yuyv),
        3 => Some(PixelFormat::Nv12),
        4 => Some(PixelFormat::Mjpeg),
        _ => None,
    }
}

/// Validates one preview reply and turns it into a camera frame.
///
/// - `Ok(None)`: the explicit empty preview (no pixel data; the daemon has no frame ready).
/// - `Ok(Some(frame))`: a known wire format (`0` RGB24, `1` Grey, `2` YUYV, `3` NV12, `4`
///   MJPEG) with non-zero dimensions whose payload is exactly the uncompressed size of the
///   geometry (any non-empty length for MJPEG, bounded by the codec). The pixel bytes are moved
///   into the frame (zeroized on drop). A greyscale frame, how the daemon sends infrared frames
///   (GitHub #305), is a Monochrome PAD source.
///
/// # Errors
///
/// [`IpcPreviewError::Protocol`] for an unknown format code (the empty code `255` included when
/// data is present), a zero dimension with data, or a payload length that disagrees with the
/// geometry (GitHub #314, S2). Unknown codes used to be decoded as RGB24.
pub fn frame_from_preview(resp: &mut PreviewResponse) -> Result<Option<Frame>, IpcPreviewError> {
    if resp.data.is_empty() {
        return Ok(None);
    }
    if resp.format == PREVIEW_FORMAT_EMPTY || resp.width == 0 || resp.height == 0 {
        return Err(IpcPreviewError::Protocol);
    }
    let format = pixel_format_from_wire(resp.format).ok_or(IpcPreviewError::Protocol)?;
    if let Some(expected) = format.expected_buffer_size(resp.width, resp.height) {
        if resp.data.len() != expected {
            return Err(IpcPreviewError::Protocol);
        }
    }
    Ok(Some(Frame::new(
        std::mem::take(&mut resp.data),
        resp.width,
        resp.height,
        resp.timestamp_monotonic_ns,
        format,
        resp.sequence,
    )))
}

/// Delay before the next preview request when the previous exchange took `elapsed`.
///
/// Keeps a fixed cadence of [`PREVIEW_POLL_INTERVAL`] between requests: sleeping the full
/// interval after each reply would add the round trip and decode time to every frame (about 27
/// instead of 30 frames per second). A slow exchange polls again immediately.
#[must_use]
pub fn frame_cadence_delay(elapsed: Duration) -> Duration {
    PREVIEW_POLL_INTERVAL.saturating_sub(elapsed)
}

/// Outcome of one polling iteration, deciding how the worker loop continues.
enum PollStep {
    /// Keep polling on the same connection at the frame cadence ([`frame_cadence_delay`]).
    Cadence,
    /// Keep polling on the same connection after the given back-off.
    Continue(Duration),
    /// The service ended a connection that was answering, as it does every 30 s: connect again at
    /// once. It is a failure only if that connection fails too.
    Renew,
    /// Drop the connection and reconnect after `RECONNECT_DELAY`.
    Reconnect,
    /// Stop the worker permanently (authorization refused).
    Stop,
}

/// One request. `answered`: this connection has already answered one.
fn poll_once(stream: &mut UnixStream, uid: u32, state: &WorkerState, answered: bool) -> PollStep {
    let started = Instant::now();
    match request_preview(stream, uid).and_then(|mut resp| frame_from_preview(&mut resp)) {
        Ok(Some(frame)) => {
            state.latest_frame.store(Some(Arc::new(frame)));
            state.had_frame.store(true, Ordering::Release);
            state.forget_empty();
            state.set_error(None);
            state.is_ready.store(true, Ordering::Release);
            PollStep::Cadence
        }
        Ok(None) => {
            // Before the first frame an empty preview means the daemon camera is warming up, for a
            // few seconds. After it, the daemon camera failed (GitHub #306): withdraw the frozen frame and
            // its overlays and say so, instead of staying Ready on the last frame.
            if state.had_frame.load(Ordering::Acquire) || state.is_late() {
                state.not_ready();
                state.latest_frame.store(None);
                state.set_error(Some(IpcPreviewError::Unavailable));
                PollStep::Continue(UNAVAILABLE_BACKOFF)
            } else {
                PollStep::Cadence
            }
        }
        Err(IpcPreviewError::Unauthorized) => {
            state.set_error(Some(IpcPreviewError::Unauthorized));
            state.not_ready();
            PollStep::Stop
        }
        Err(IpcPreviewError::RateLimited) => {
            state.set_error(Some(IpcPreviewError::RateLimited));
            PollStep::Continue(RATE_LIMIT_BACKOFF)
        }
        Err(IpcPreviewError::Unavailable) => {
            state.set_error(Some(IpcPreviewError::Unavailable));
            state.not_ready();
            PollStep::Continue(UNAVAILABLE_BACKOFF)
        }
        // A service that hangs is not one that hung up.
        Err(IpcPreviewError::Io) if answered && started.elapsed() < RECONNECT_DELAY => {
            PollStep::Renew
        }
        Err(err @ (IpcPreviewError::Protocol | IpcPreviewError::Io)) => {
            state.set_error(Some(err));
            state.not_ready();
            PollStep::Reconnect
        }
    }
}

fn run_ipc_camera_worker(socket_path: PathBuf, state: &WorkerState) {
    let uid = nix::unistd::getuid().as_raw();
    let mut asked = Instant::now();
    let mut wanted = || {
        if state.wanted.swap(false, Ordering::AcqRel) {
            asked = Instant::now();
        }
        asked.elapsed() < REST_AFTER
    };

    while state.running.load(Ordering::Acquire) {
        if !wanted() {
            state.rest();
            thread::sleep(UNAVAILABLE_BACKOFF);
            continue;
        }
        // shortcut: no deadline for a hung service whose queue is full (the pages stop reading the
        // picture after 1 s), needed when a page shows more than that.
        let mut stream = match UnixStream::connect(&socket_path) {
            Ok(s) => s,
            Err(_) => {
                state.forget_empty();
                state.set_error(Some(IpcPreviewError::Io));
                state.not_ready();
                thread::sleep(RECONNECT_DELAY);
                continue;
            }
        };
        configure_stream(&stream);
        let mut answered = false;
        let mut renew = false;

        while state.running.load(Ordering::Acquire) && wanted() {
            let started = Instant::now();
            let step = poll_once(&mut stream, uid, state, answered);
            answered = true;
            match step {
                PollStep::Cadence => thread::sleep(frame_cadence_delay(started.elapsed())),
                PollStep::Continue(delay) => thread::sleep(delay),
                PollStep::Renew => {
                    renew = true;
                    break;
                }
                PollStep::Reconnect => break,
                PollStep::Stop => {
                    state.running.store(false, Ordering::Release);
                    break;
                }
            }
        }

        drop(stream);
        if renew {
            continue;
        }
        // A service that comes back starts its camera again.
        state.forget_empty();
        state.not_ready();
        if state.running.load(Ordering::Acquire) {
            thread::sleep(UNAVAILABLE_BACKOFF);
        }
    }
}
