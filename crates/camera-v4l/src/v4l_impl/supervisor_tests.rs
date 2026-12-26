//! Hermetic tests of the V4L2 capture supervisor through a fake [`CaptureBackend`]
//! (GitHub #198, CAM-16; matrix rows CCB1–CCB9, walkthrough 159).
//!
//! The supervisor (`supervise` / `open_and_stream`) runs unchanged on its own
//! `soos-v4l-capture` thread; only the device operations below it (open, `VIDIOC_QUERYCAP`,
//! `VIDIOC_ENUM_FMT`, `VIDIOC_S_FMT`, `VIDIOC_S_PARM`, MMAP stream, DQBUF, teardown) are
//! scripted. Device paths live under a directory that never exists, so the by-id alias lookup of
//! the open path finds nothing and the tests never touch `/dev`. Frames are synthetic byte
//! patterns; nothing is written or logged.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual supervisor test suite uses direct assertions on a scripted backend"
)]

use super::*;
use crate::capture::{BufferMeta, CaptureSource, C9_SHUTDOWN_BUDGET, MAX_STREAM_STALL};
use crate::config::CameraConfigBuilder;
use crate::image_controls::{
    ImageControlSnapshot, ImageControlValue, V4L2_CID_EXPOSURE_AUTO, V4L2_CID_GAIN,
};
use crate::ir_emitter_config::{UsbDeviceId, XuEmitterDescriptor};
use crate::status::CameraErrorKind;
use crate::uvc_xu::{XuControl, XuError, XuQuery};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io;
use std::sync::{Mutex, MutexGuard};

/// Parent of every fake device path; it never exists, so the alias lookup stays hermetic.
const FAKE_DIR: &str = "/nonexistent-soos-ccb";
/// Simulated frame interval of a streaming fake node.
const FAKE_FRAME_INTERVAL: Duration = Duration::from_millis(5);
/// Upper bound for every wait on a supervisor transition (generous for slow CI runners).
const TRANSITION_TIMEOUT: Duration = Duration::from_secs(10);

fn fake_path(name: &str) -> PathBuf {
    Path::new(FAKE_DIR).join(name)
}

/// Behaviour of one MMAP stream started on a fake node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StreamScript {
    /// Valid frames filled with `fill`, forever.
    Frames { fill: u8 },
    /// `count` valid frames, then the node disappears (`ENODEV` on DQBUF, later opens `ENOENT`).
    VanishAfter { fill: u8, count: u32 },
    /// Frames filled with `lit` one time in two and with `unlit` otherwise while the lamp control
    /// is on, always `unlit` while it is off (GitHub #1002).
    Lamp { unlit: u8, lit: u8 },
    /// No frame ever: every DQBUF / poll waits its full timeout and times out.
    Stall,
}

/// Scripted capture node.
#[derive(Debug, Clone)]
struct FakeNode {
    card: String,
    video_capture: bool,
    /// `v4l2_capability.driver` (GitHub #307).
    driver: String,
    /// `v4l2_capability.device_caps` (GitHub #307).
    device_caps: u32,
    fourccs: Vec<FourCC>,
    /// `bytesperline` granted by `VIDIOC_S_FMT`.
    stride: u32,
    /// Length of every delivered buffer.
    frame_len: usize,
    /// errno of the next `open(2)` attempts, one consumed per attempt.
    open_errors: VecDeque<i32>,
    /// errno of the next `VIDIOC_S_FMT` calls, one consumed per call.
    format_errors: VecDeque<i32>,
    /// Scripts of the next streams, one consumed per stream; the last one repeats.
    streams: VecDeque<StreamScript>,
    /// Number of upcoming stream teardowns that panic like `Drop for v4l::io::mmap::Stream`.
    teardown_panics: u32,
    /// `v4l2_capability.bus_info` (batch 14, GitHub #491).
    bus_info: String,
    /// Readable pinned image controls (`id -> value`); empty: nothing to verify (#537).
    controls: BTreeMap<u32, i32>,
    /// `VIDIOC_S_CTRL` succeeds but the value does not change (a control that cannot be restored).
    sticky_controls: bool,
    /// Value of the lamp control and the USB id of the node (GitHub #1002); `None`: the control
    /// cannot be opened.
    lamp: Option<(UsbDeviceId, Vec<u8>)>,
    /// The lamp control refuses every write.
    lamp_refuses: bool,
}

impl FakeNode {
    /// RGB webcam streaming 4x2 YUYV.
    fn rgb(fill: u8) -> Self {
        Self {
            card: "Integrated Camera".into(),
            video_capture: true,
            driver: "uvcvideo".into(),
            device_caps: 0x8420_0001,
            fourccs: vec![FourCC::new(b"YUYV")],
            stride: 8,
            frame_len: 16,
            open_errors: VecDeque::new(),
            format_errors: VecDeque::new(),
            streams: VecDeque::from([StreamScript::Frames { fill }]),
            teardown_panics: 0,
            bus_info: "usb-0000:00:14.0-1".into(),
            controls: BTreeMap::new(),
            sticky_controls: false,
            lamp: None,
            lamp_refuses: false,
        }
    }

    /// IR node advertising 8-bit greyscale only.
    fn ir_grey(fill: u8) -> Self {
        Self {
            card: "Integrated IR Camera".into(),
            fourccs: vec![FourCC::new(b"GREY")],
            stride: 4,
            frame_len: 8,
            ..Self::rgb(fill)
        }
    }

    /// IR node advertising only the 16-bit `Y16 ` deep-greyscale format.
    fn ir_y16(fill: u8) -> Self {
        Self {
            card: "Depth Module".into(),
            fourccs: vec![FourCC::new(b"Y16 ")],
            stride: 8,
            frame_len: 16,
            ..Self::rgb(fill)
        }
    }

    fn with_streams(mut self, streams: &[StreamScript]) -> Self {
        self.streams = streams.iter().copied().collect();
        self
    }

    fn with_open_errors(mut self, errors: &[i32]) -> Self {
        self.open_errors = errors.iter().copied().collect();
        self
    }

    fn with_format_errors(mut self, errors: &[i32]) -> Self {
        self.format_errors = errors.iter().copied().collect();
        self
    }
}

/// What the fake observed (never frame content).
#[derive(Debug, Default)]
struct FakeLog {
    /// Every `open(2)` attempt with its path and time.
    opens: Vec<(PathBuf, Instant)>,
    /// Devices currently open (incremented on a successful open, decremented on close).
    open_handles: usize,
    /// Streams started (`VIDIOC_REQBUFS` + mmap succeeded).
    streams_started: usize,
    /// Streams torn down (dropped through the guard).
    teardowns: usize,
    /// `VIDIOC_S_FMT` requests.
    format_requests: Vec<v4l::Format>,
    /// Calls of the test resolver.
    resolves: usize,
    /// `VIDIOC_S_CTRL` writes `(path, id, value, streams started before the write)`.
    control_writes: Vec<(PathBuf, u32, i32, usize)>,
    /// Lamp control opened (GitHub #1002).
    lamp_opens: usize,
    /// Lamp control writes `(value, streams started, streams torn down)` at the write.
    lamp_writes: Vec<(Vec<u8>, usize, usize)>,
}

#[derive(Debug, Default)]
struct FakeWorld {
    nodes: HashMap<PathBuf, FakeNode>,
    log: FakeLog,
}

/// Locks the world; a poisoned lock (a panicking teardown never holds it) is still readable.
fn lock(world: &Mutex<FakeWorld>) -> MutexGuard<'_, FakeWorld> {
    world.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Default)]
struct FakeBackend {
    world: Arc<Mutex<FakeWorld>>,
}

impl FakeBackend {
    fn with_node(path: &Path, node: FakeNode) -> Self {
        let backend = Self::default();
        backend.insert(path, node);
        backend
    }

    fn insert(&self, path: &Path, node: FakeNode) {
        lock(&self.world).nodes.insert(path.to_path_buf(), node);
    }

    fn log<T>(&self, read: impl FnOnce(&FakeLog) -> T) -> T {
        read(&lock(&self.world).log)
    }

    fn opens_of(&self, path: &Path) -> usize {
        self.log(|log| log.opens.iter().filter(|(p, _)| p == path).count())
    }

    /// A resolver that counts its calls and returns `target`.
    fn resolver(&self, target: PathBuf) -> Arc<dyn DevicePathResolver> {
        let world = Arc::clone(&self.world);
        Arc::new(move || {
            lock(&world).log.resolves += 1;
            Some(target.clone())
        })
    }
}

impl CaptureBackend for FakeBackend {
    type Device = FakeDevice;

    fn open_device(&self, path: &Path) -> io::Result<FakeDevice> {
        let mut world = lock(&self.world);
        world.log.opens.push((path.to_path_buf(), Instant::now()));
        let Some(node) = world.nodes.get_mut(path) else {
            return Err(io::Error::from_raw_os_error(libc::ENOENT));
        };
        if let Some(errno) = node.open_errors.pop_front() {
            return Err(io::Error::from_raw_os_error(errno));
        }
        world.log.open_handles += 1;
        Ok(FakeDevice {
            world: Arc::clone(&self.world),
            path: path.to_path_buf(),
        })
    }
}

struct FakeDevice {
    world: Arc<Mutex<FakeWorld>>,
    path: PathBuf,
}

impl FakeDevice {
    fn node<T>(&self, read: impl FnOnce(&mut FakeNode) -> T) -> Option<T> {
        lock(&self.world).nodes.get_mut(&self.path).map(read)
    }

    fn gone() -> io::Error {
        io::Error::from_raw_os_error(libc::ENODEV)
    }
}

impl Drop for FakeDevice {
    fn drop(&mut self) {
        let mut world = lock(&self.world);
        world.log.open_handles = world.log.open_handles.saturating_sub(1);
    }
}

/// Lamp control of a [`FakeNode`] (GitHub #1002).
struct FakeLampControl {
    world: Arc<Mutex<FakeWorld>>,
    path: PathBuf,
}

impl XuControl for FakeLampControl {
    fn query(
        &mut self,
        unit: u8,
        selector: u8,
        query: XuQuery,
        data: &mut [u8],
    ) -> Result<(), XuError> {
        if (unit, selector) != (4, 6) {
            return Err(XuError::NotFound);
        }
        let mut world = lock(&self.world);
        let counts = (world.log.streams_started, world.log.teardowns);
        let node = world.nodes.get_mut(&self.path).ok_or(XuError::Gone)?;
        let refuses = node.lamp_refuses;
        let value = &mut node.lamp.as_mut().ok_or(XuError::NotFound)?.1;
        match query {
            XuQuery::GetInfo => data.fill(0x03),
            XuQuery::GetLen => data.copy_from_slice(&3u16.to_le_bytes()),
            XuQuery::SetCur if refuses => return Err(XuError::Io(libc::EIO)),
            XuQuery::SetCur => {
                value.copy_from_slice(data);
                world
                    .log
                    .lamp_writes
                    .push((data.to_vec(), counts.0, counts.1));
            }
            _ => data.copy_from_slice(value),
        }
        Ok(())
    }
}

impl CaptureDevice for FakeDevice {
    type Stream<'a> = FakeStream<'a>;
    type LampControl = FakeLampControl;

    fn open_lamp_control(
        &self,
        path: &Path,
    ) -> Result<(Option<UsbDeviceId>, FakeLampControl), XuError> {
        if path != self.path {
            return Err(XuError::NotFound);
        }
        let usb_id = self
            .node(|node| node.lamp.as_ref().map(|(id, _)| *id))
            .flatten()
            .ok_or(XuError::NotFound)?;
        lock(&self.world).log.lamp_opens += 1;
        Ok((
            Some(usb_id),
            FakeLampControl {
                world: Arc::clone(&self.world),
                path: self.path.clone(),
            },
        ))
    }

    fn capabilities(&self) -> io::Result<NodeCapabilities> {
        self.node(|node| NodeCapabilities {
            card: node.card.clone(),
            video_capture: node.video_capture,
            driver: node.driver.clone(),
            device_caps: node.device_caps,
            bus_info: node.bus_info.clone(),
        })
        .ok_or_else(Self::gone)
    }

    fn read_image_controls(&self) -> ImageControlSnapshot {
        self.node(|node| {
            ImageControlSnapshot::from_values(
                node.controls
                    .iter()
                    .map(|(&id, &value)| ImageControlValue { id, value }),
            )
        })
        .unwrap_or_default()
    }

    fn write_image_control(&self, id: u32, value: i32) -> io::Result<()> {
        let mut world = lock(&self.world);
        let started = world.log.streams_started;
        world
            .log
            .control_writes
            .push((self.path.clone(), id, value, started));
        let node = world.nodes.get_mut(&self.path).ok_or_else(Self::gone)?;
        if !node.sticky_controls {
            node.controls.insert(id, value);
        }
        Ok(())
    }

    fn pixel_formats(&self, _path: &Path) -> Vec<FourCC> {
        self.node(|node| node.fourccs.clone()).unwrap_or_default()
    }

    fn frame_sizes(&self, _path: &Path, _fourccs: &[FourCC]) -> Vec<(u32, u32)> {
        Vec::new()
    }

    fn apply_format(&self, requested: &v4l::Format) -> io::Result<v4l::Format> {
        lock(&self.world).log.format_requests.push(*requested);
        self.node(|node| match node.format_errors.pop_front() {
            Some(errno) => Err(io::Error::from_raw_os_error(errno)),
            None => {
                let mut granted = *requested;
                granted.stride = node.stride;
                Ok(granted)
            }
        })
        .ok_or_else(Self::gone)?
    }

    fn apply_frame_interval(&self, numerator: u32, denominator: u32) -> io::Result<(u32, u32)> {
        Ok((numerator, denominator))
    }

    fn start_stream(
        &self,
        _buffer_count: u32,
        poll_timeout: Duration,
    ) -> io::Result<FakeStream<'_>> {
        let (script, frame_len, panic_on_teardown) = self
            .node(|node| {
                let script = if node.streams.len() > 1 {
                    node.streams.pop_front()
                } else {
                    node.streams.front().copied()
                };
                let panic_on_teardown = node.teardown_panics > 0;
                node.teardown_panics = node.teardown_panics.saturating_sub(1);
                (script, node.frame_len, panic_on_teardown)
            })
            .ok_or_else(Self::gone)?;
        let script = script.unwrap_or(StreamScript::Stall);
        lock(&self.world).log.streams_started += 1;
        Ok(FakeStream {
            device: self,
            script,
            poll_timeout,
            delivered: 0,
            frame_len,
            buffer: Vec::new(),
            panic_on_teardown,
        })
    }
}

struct FakeStream<'a> {
    device: &'a FakeDevice,
    script: StreamScript,
    poll_timeout: Duration,
    delivered: u32,
    frame_len: usize,
    buffer: Vec<u8>,
    panic_on_teardown: bool,
}

impl FakeStream<'_> {
    fn timed_out(&self) -> io::Error {
        thread::sleep(self.poll_timeout);
        io::Error::new(io::ErrorKind::TimedOut, "VIDIOC_DQBUF")
    }

    /// The node disappears: DQBUF fails with `ENODEV` and later opens with `ENOENT`.
    fn vanish(&self) -> io::Error {
        lock(&self.device.world).nodes.remove(&self.device.path);
        io::Error::from_raw_os_error(libc::ENODEV)
    }
}

impl CaptureSource for FakeStream<'_> {
    fn wait_ready(&mut self, timeout: Duration) -> io::Result<bool> {
        if self.script == StreamScript::Stall {
            thread::sleep(timeout);
            return Ok(false);
        }
        thread::sleep(FAKE_FRAME_INTERVAL);
        Ok(true)
    }

    fn next_buffer(&mut self) -> io::Result<(&[u8], BufferMeta)> {
        let fill = match self.script {
            StreamScript::Stall => return Err(self.timed_out()),
            StreamScript::VanishAfter { count, .. } if self.delivered >= count => {
                return Err(self.vanish())
            }
            StreamScript::Frames { fill } | StreamScript::VanishAfter { fill, .. } => fill,
            StreamScript::Lamp { unlit, lit } => {
                let on = self.device.node(|node| {
                    node.lamp
                        .as_ref()
                        .is_some_and(|(_, value)| *value == LAMP_ON)
                });
                if on == Some(true) && self.delivered % 2 == 1 {
                    lit
                } else {
                    unlit
                }
            }
        };
        self.delivered = self.delivered.saturating_add(1);
        self.buffer = vec![fill; self.frame_len];
        let meta = BufferMeta {
            bytesused: u32::try_from(self.frame_len).unwrap(),
            error_flag: false,
            timestamp_ns: None,
            sequence: 0,
        };
        Ok((self.buffer.as_slice(), meta))
    }

    fn resync(&mut self) -> io::Result<()> {
        match self.script {
            StreamScript::Stall => Err(self.timed_out()),
            _ => Ok(()),
        }
    }
}

impl Drop for FakeStream<'_> {
    fn drop(&mut self) {
        lock(&self.device.world).log.teardowns += 1;
        // The lock is released before panicking, like the failing `VIDIOC_STREAMOFF` of v4l 0.14.
        if self.panic_on_teardown {
            panic!("VIDIOC_STREAMOFF failed (simulated v4l 0.14 teardown panic)");
        }
    }
}

/// 4x2 capture, no warm-up, auto format, given idle timeout and backoff limits.
fn config(path: &Path, idle_timeout: Duration, min_backoff: Duration) -> CameraConfig {
    CameraConfigBuilder::new()
        .device_path(path)
        .resolution(4, 2)
        .fps(30)
        .warmup_frames(0)
        .idle_timeout(idle_timeout)
        .backoff_limits(min_backoff, min_backoff.saturating_mul(4))
        .build()
}

fn spawn(
    backend: &FakeBackend,
    config: CameraConfig,
    resolver: Option<Arc<dyn DevicePathResolver>>,
) -> V4lCameraManager {
    V4lCameraManager::spawn_inner(config, resolver, backend.clone()).expect("spawn supervisor")
}

/// Polls `condition` every 2 ms until it holds or `TRANSITION_TIMEOUT` elapses.
fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + TRANSITION_TIMEOUT;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        thread::sleep(Duration::from_millis(2));
    }
    condition()
}

/// Waits for a published frame, signalling activity on every poll (as the daemon does).
fn wait_for_frame(camera: &V4lCameraManager) -> Arc<Frame> {
    let mut frame = None;
    assert!(
        wait_until(|| {
            camera.notify_activity();
            frame = camera.latest_frame();
            frame.is_some()
        }),
        "no frame within {TRANSITION_TIMEOUT:?}; health {:?}, status {:?}",
        camera.health(),
        camera.status()
    );
    frame.unwrap()
}

fn is_error_of_kind(status: CameraStatus, expected: CameraErrorKind) -> bool {
    matches!(status, CameraStatus::Error { kind, .. } if kind == expected)
}

/// CCB1: a failing open is retried with exponential backoff (`Recovering`, typed error status,
/// no frame), and the first successful open streams and reports `Ready`.
#[test]
fn test_ccb_open_failure_backs_off_then_recovers() {
    let path = fake_path("video0");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode::rgb(0x40).with_open_errors(&[libc::EACCES, libc::EACCES, libc::EIO]),
    );
    let min_backoff = Duration::from_millis(30);
    let camera = spawn(&backend, config(&path, Duration::ZERO, min_backoff), None);

    assert!(
        wait_until(|| is_error_of_kind(camera.status(), CameraErrorKind::PermissionDenied)),
        "an EACCES open must surface as a PermissionDenied error status, got {:?}",
        camera.status()
    );
    assert_eq!(camera.health(), CameraHealth::Recovering);
    assert!(
        camera.latest_frame().is_none(),
        "no frame before a successful open"
    );

    let frame = wait_for_frame(&camera);
    assert_eq!((frame.width, frame.height), (4, 2));
    assert_eq!(camera.health(), CameraHealth::Streaming);
    assert_eq!(camera.status(), CameraStatus::Ready);

    let opens: Vec<Instant> = backend.log(|log| log.opens.iter().map(|(_, at)| *at).collect());
    assert!(opens.len() >= 4, "three failed opens, then one success");
    // Exponential backoff: min, 2 x min, 4 x min (capped at max = 4 x min).
    for (i, factor) in [1u32, 2, 4].into_iter().enumerate() {
        let gap = opens[i + 1].duration_since(opens[i]);
        assert!(
            gap >= min_backoff * factor,
            "open {} followed open {} after {gap:?}, expected at least {:?}",
            i + 2,
            i + 1,
            min_backoff * factor
        );
    }
    assert_eq!(backend.log(|log| log.resolves), 0);
    camera.stop();
}

/// CCB2: a node streamed by another process fails `VIDIOC_S_FMT` with `EBUSY`: the status is
/// `DeviceBusy`, the device is closed between attempts, the path is never re-resolved, and the
/// camera streams once the other owner releases it.
#[test]
fn test_ccb_busy_device_is_retried_on_the_same_path() {
    let path = fake_path("video0");
    let other = fake_path("video2");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode::rgb(0x41).with_format_errors(&[libc::EBUSY, libc::EBUSY]),
    );
    backend.insert(&other, FakeNode::rgb(0x99));
    let resolver = backend.resolver(other.clone());
    let camera = spawn(
        &backend,
        config(&path, Duration::ZERO, Duration::from_millis(30)),
        Some(resolver),
    );

    assert!(
        wait_until(|| is_error_of_kind(camera.status(), CameraErrorKind::DeviceBusy)),
        "EBUSY at VIDIOC_S_FMT must be classified DeviceBusy, got {:?}",
        camera.status()
    );
    let frame = wait_for_frame(&camera);
    assert_eq!(frame.data[0], 0x41, "frames come from the configured node");
    assert_eq!(camera.current_device_path(), path);
    assert_eq!(
        backend.log(|log| log.resolves),
        0,
        "EBUSY never re-resolves"
    );
    assert_eq!(backend.opens_of(&other), 0);
    assert!(backend.opens_of(&path) >= 3);
    assert_eq!(
        backend.log(|log| log.open_handles),
        1,
        "each failed attempt closed its device handle"
    );
    camera.stop();
}

/// CCB3: frames flow with the negotiated geometry and format and are stamped with the sensor
/// type of the opened node: RGB (YUYV), IR (GREY by card name) and IR deep greyscale (`Y16 `
/// normalised to 8-bit Grey).
#[test]
fn test_ccb_frames_flow_stamped_with_the_sensor_type() {
    let cases = [
        (
            FakeNode::rgb(0x42),
            SensorType::Rgb,
            PixelFormat::Yuyv,
            *b"YUYV",
            16,
        ),
        (
            FakeNode::ir_grey(0x43),
            SensorType::Infrared,
            PixelFormat::Grey,
            *b"GREY",
            8,
        ),
        (
            FakeNode::ir_y16(0x44),
            SensorType::Infrared,
            PixelFormat::Grey,
            *b"Y16 ",
            8,
        ),
    ];
    for (node, sensor, format, wire, len) in cases {
        let path = fake_path("video0");
        let backend = FakeBackend::with_node(&path, node);
        let camera = spawn(
            &backend,
            config(&path, Duration::ZERO, Duration::from_millis(30)),
            None,
        );

        let first = wait_for_frame(&camera);
        assert_eq!(first.sensor_type, sensor, "sensor stamp for {wire:?}");
        assert_eq!(first.format, format);
        assert_eq!((first.width, first.height), (4, 2));
        assert_eq!(first.data.len(), len, "tightly packed {format:?} frame");
        assert!(
            first.timestamp_mono_ns > 0,
            "frames carry the monotonic clock"
        );

        assert!(
            wait_until(|| camera
                .latest_frame()
                .is_some_and(|f| f.sequence > first.sequence)),
            "frames keep flowing"
        );
        assert_eq!(camera.health(), CameraHealth::Streaming);
        assert_eq!(camera.status(), CameraStatus::Ready);
        let requested = backend.log(|log| log.format_requests[0]);
        assert_eq!(requested.fourcc.repr, wire, "wire fourcc requested");
        assert_eq!((requested.width, requested.height), (4, 2));
        camera.stop();
    }
}

/// CCB4: a stream that delivers nothing escalates to `Starved` after `MAX_STREAM_STALL`
/// (frames withdrawn, `Recovering`), the device is torn down and reopened, and a healthy second
/// stream recovers.
#[test]
fn test_ccb_stall_escalates_to_starved_then_reopens() {
    let path = fake_path("video0");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode::rgb(0x45)
            .with_streams(&[StreamScript::Stall, StreamScript::Frames { fill: 0x46 }]),
    );
    let started = Instant::now();
    let camera = spawn(
        &backend,
        config(&path, Duration::ZERO, Duration::from_millis(200)),
        None,
    );

    assert!(
        wait_until(|| is_error_of_kind(camera.status(), CameraErrorKind::Starved)),
        "a stalled stream must report Starved, got {:?}",
        camera.status()
    );
    assert!(
        started.elapsed() >= MAX_STREAM_STALL,
        "Starved only after the stall budget"
    );
    assert_eq!(camera.health(), CameraHealth::Recovering);
    assert!(camera.latest_frame().is_none());
    assert_eq!(
        backend.log(|log| log.teardowns),
        1,
        "stalled stream torn down"
    );
    assert_eq!(
        backend.log(|log| log.open_handles),
        0,
        "device closed while backing off"
    );

    let frame = wait_for_frame(&camera);
    assert_eq!(frame.data[0], 0x46, "second stream delivers");
    assert_eq!(backend.log(|log| log.streams_started), 2);
    assert_eq!(camera.health(), CameraHealth::Streaming);
    assert_eq!(
        backend.log(|log| log.resolves),
        0,
        "Starved never re-resolves"
    );
    camera.stop();
}

/// CCB5: a node that disappears mid-stream (`ENODEV` on DQBUF) reports `DeviceNotFound`, the
/// resolver is consulted, and the supervisor reopens and streams the re-enumerated node.
#[test]
fn test_ccb_vanished_device_is_reresolved_to_the_new_node() {
    let old = fake_path("video0");
    let new = fake_path("video4");
    let backend = FakeBackend::with_node(
        &old,
        FakeNode::rgb(0x47).with_streams(&[StreamScript::VanishAfter {
            fill: 0x47,
            count: 3,
        }]),
    );
    backend.insert(&new, FakeNode::rgb(0x48));
    let resolver = backend.resolver(new.clone());
    let camera = spawn(
        &backend,
        config(&old, Duration::ZERO, Duration::from_millis(30)),
        Some(resolver),
    );

    assert!(
        wait_until(|| camera.latest_frame().is_some_and(|f| f.data[0] == 0x48)),
        "the re-resolved node streams; status {:?}",
        camera.status()
    );
    assert_eq!(camera.current_device_path(), new);
    assert_eq!(camera.health(), CameraHealth::Streaming);
    assert!(backend.log(|log| log.resolves) >= 1);
    assert_eq!(
        backend.opens_of(&old),
        1,
        "the vanished node is not reopened"
    );
    camera.stop();
}

/// CCB6: without a resolver, a vanished node is retried on its configured path forever
/// (`DeviceNotFound`, bounded backoff), never substituted, and streams again when it returns.
#[test]
fn test_ccb_vanished_device_without_resolver_keeps_its_path() {
    let path = fake_path("video0");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode::rgb(0x49).with_streams(&[StreamScript::VanishAfter {
            fill: 0x49,
            count: 2,
        }]),
    );
    let camera = spawn(
        &backend,
        config(&path, Duration::ZERO, Duration::from_millis(20)),
        None,
    );

    assert!(
        wait_until(
            || is_error_of_kind(camera.status(), CameraErrorKind::DeviceNotFound)
                && backend.opens_of(&path) >= 3
        ),
        "a vanished node is retried as DeviceNotFound, status {:?}",
        camera.status()
    );
    assert_eq!(camera.health(), CameraHealth::Recovering);
    assert!(
        camera.latest_frame().is_none(),
        "frames withdrawn after loss"
    );
    assert_eq!(camera.current_device_path(), path);

    backend.insert(&path, FakeNode::rgb(0x4a));
    assert!(
        wait_until(|| camera.latest_frame().is_some_and(|f| f.data[0] == 0x4a)),
        "the returning node streams again"
    );
    camera.stop();
}

/// CCB7: a node without `V4L2_CAP_VIDEO_CAPTURE` is `UnsupportedDevice` and consults the
/// resolver, which moves the supervisor to a real capture node.
#[test]
fn test_ccb_unsupported_node_is_reresolved() {
    let metadata = fake_path("video1");
    let capture = fake_path("video0");
    let backend = FakeBackend::with_node(
        &metadata,
        FakeNode {
            video_capture: false,
            ..FakeNode::rgb(0x4b)
        },
    );
    backend.insert(&capture, FakeNode::rgb(0x4c));
    let resolver = backend.resolver(capture.clone());
    let camera = spawn(
        &backend,
        config(&metadata, Duration::ZERO, Duration::from_millis(20)),
        Some(resolver),
    );

    let frame = wait_for_frame(&camera);
    assert_eq!(frame.data[0], 0x4c);
    assert_eq!(camera.current_device_path(), capture);
    assert_eq!(
        backend.log(|log| log.streams_started),
        1,
        "no stream on the metadata node"
    );
    camera.stop();
}

/// CCB8: past the idle timeout the stream is torn down and the device closed (`Standby`,
/// `Suspended`, no frame); activity reopens the same node and streaming resumes.
#[test]
fn test_ccb_idle_suspend_releases_the_device_and_resumes_on_activity() {
    let path = fake_path("video0");
    let backend = FakeBackend::with_node(&path, FakeNode::rgb(0x4d));
    let camera = spawn(
        &backend,
        config(&path, Duration::from_millis(300), Duration::from_millis(20)),
        None,
    );
    camera.notify_activity();
    wait_for_frame(&camera);

    assert!(
        wait_until(|| camera.status() == CameraStatus::Suspended),
        "no auto-standby, status {:?}",
        camera.status()
    );
    assert_eq!(camera.health(), CameraHealth::Standby);
    assert!(camera.latest_frame().is_none());
    assert!(
        wait_until(|| backend.log(|log| log.open_handles) == 0),
        "the device handle is released in standby"
    );
    assert_eq!(
        backend.log(|log| (log.streams_started, log.teardowns)),
        (1, 1)
    );

    camera.notify_activity();
    assert!(
        wait_until(|| backend.log(|log| log.streams_started) == 2),
        "activity reopens the device"
    );
    camera.notify_activity();
    wait_for_frame(&camera);
    assert_eq!(camera.health(), CameraHealth::Streaming);
    assert_eq!(backend.opens_of(&path), 2);
    camera.stop();
}

/// CCB9: a teardown that panics like `v4l` 0.14 after an idle suspend becomes a recoverable
/// `StreamTeardown` error (`Recovering`, `Io`), never `Dead`; the supervisor reopens, settles in
/// standby and streams again on activity.
#[test]
fn test_ccb_teardown_failure_recovers_instead_of_dying() {
    let path = fake_path("video0");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode {
            teardown_panics: 1,
            ..FakeNode::rgb(0x4e)
        },
    );
    let camera = spawn(
        &backend,
        config(
            &path,
            Duration::from_millis(300),
            Duration::from_millis(300),
        ),
        None,
    );
    camera.notify_activity();
    wait_for_frame(&camera);

    assert!(
        wait_until(|| is_error_of_kind(camera.status(), CameraErrorKind::Io)),
        "a teardown panic must surface as an Io error, status {:?}",
        camera.status()
    );
    assert_eq!(camera.health(), CameraHealth::Recovering);
    assert!(camera.latest_frame().is_none());

    let mut dead = false;
    assert!(
        wait_until(|| {
            dead |= camera.health() == CameraHealth::Dead;
            camera.status() == CameraStatus::Suspended
        }),
        "the supervisor reopens and settles in standby, status {:?}",
        camera.status()
    );
    assert!(!dead, "a teardown failure never marks the camera Dead");
    assert_eq!(
        backend.opens_of(&path),
        2,
        "reopened after the failed teardown"
    );

    camera.notify_activity();
    wait_for_frame(&camera);
    assert_eq!(camera.health(), CameraHealth::Streaming);
    camera.stop();
}

/// CCB10: shutdown of a stalled stream, of a supervisor in a long backoff, and of a streaming
/// session whose teardown panics all complete within the C9 budget, release the device and leave
/// the manager `Stopped` and frame-free.
#[test]
fn test_ccb_shutdown_releases_the_device_within_budget() {
    struct Case {
        node: FakeNode,
        min_backoff: Duration,
        settle: fn(&V4lCameraManager, &FakeBackend) -> bool,
    }
    let cases = [
        Case {
            node: FakeNode::rgb(0x50).with_streams(&[StreamScript::Stall]),
            min_backoff: Duration::from_millis(20),
            settle: |_, backend| backend.log(|log| log.streams_started) == 1,
        },
        Case {
            node: FakeNode::rgb(0x51).with_open_errors(&[libc::EIO; 4]),
            min_backoff: Duration::from_secs(5),
            settle: |camera, _| camera.health() == CameraHealth::Recovering,
        },
        Case {
            node: FakeNode {
                teardown_panics: 1,
                ..FakeNode::rgb(0x52)
            },
            min_backoff: Duration::from_millis(20),
            settle: |camera, _| camera.latest_frame().is_some(),
        },
    ];
    for (index, case) in cases.into_iter().enumerate() {
        let path = fake_path("video0");
        let backend = FakeBackend::with_node(&path, case.node);
        let camera = spawn(
            &backend,
            config(&path, Duration::ZERO, case.min_backoff),
            None,
        );
        assert!(
            wait_until(|| (case.settle)(&camera, &backend)),
            "case {index} never reached its pre-shutdown state"
        );

        let stop = Instant::now();
        camera.stop();
        assert!(
            wait_until(|| camera.status() == CameraStatus::Stopped),
            "case {index}: supervisor did not stop"
        );
        let elapsed = stop.elapsed();
        assert!(
            elapsed <= C9_SHUTDOWN_BUDGET,
            "case {index}: shutdown took {elapsed:?}, budget {C9_SHUTDOWN_BUDGET:?}"
        );
        assert!(camera.latest_frame().is_none());
        assert_ne!(camera.health(), CameraHealth::Dead, "case {index}");
        assert_eq!(
            backend.log(|log| log.open_handles),
            0,
            "case {index}: device released"
        );
        let (started, torn_down) = backend.log(|log| (log.streams_started, log.teardowns));
        assert_eq!(started, torn_down, "case {index}: every stream torn down");
        drop(camera);
    }
}

/// GCV6 (GitHub #307): an explicitly configured v4l2loopback node is refused (fail closed,
/// `UnsupportedDevice`, no stream, no frame) unless the deployment opted in.
#[test]
fn test_gcv_explicit_loopback_node_is_refused_without_opt_in() {
    let path = fake_path("video9");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode {
            driver: "v4l2 loopback".into(),
            ..FakeNode::ir_grey(0x51)
        },
    );
    let camera = spawn(
        &backend,
        config(&path, Duration::ZERO, Duration::from_millis(20)),
        None,
    );
    assert!(
        wait_until(|| is_error_of_kind(camera.status(), CameraErrorKind::UnsupportedDevice)),
        "a virtual node must be refused, got {:?}",
        camera.status()
    );
    assert!(
        wait_until(|| backend.opens_of(&path) >= 2),
        "retried with backoff"
    );
    assert!(camera.latest_frame().is_none());
    assert_eq!(backend.log(|log| log.streams_started), 0, "never streamed");
    camera.stop();
}

/// GCV6 (GitHub #307): an output-capable node is refused like a virtual driver.
#[test]
fn test_gcv_output_capable_node_is_refused() {
    let path = fake_path("video9");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode {
            device_caps: 0x8420_0003,
            ..FakeNode::rgb(0x52)
        },
    );
    let camera = spawn(
        &backend,
        config(&path, Duration::ZERO, Duration::from_millis(20)),
        None,
    );
    assert!(wait_until(|| is_error_of_kind(
        camera.status(),
        CameraErrorKind::UnsupportedDevice
    )));
    assert_eq!(backend.log(|log| log.streams_started), 0);
    camera.stop();
}

/// GCV6 (GitHub #307): `allow_virtual_device` (`[pipeline] allow_virtual_camera`) is the
/// documented opt-in for test setups.
#[test]
fn test_gcv_virtual_node_streams_with_explicit_opt_in() {
    let path = fake_path("video9");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode {
            driver: "vivid".into(),
            ..FakeNode::rgb(0x53)
        },
    );
    let mut cfg = config(&path, Duration::ZERO, Duration::from_millis(20));
    cfg.allow_virtual_device = true;
    let camera = spawn(&backend, cfg, None);
    let frame = wait_for_frame(&camera);
    assert_eq!(frame.data[0], 0x53);
    camera.stop();
}

// ---------------------------------------------------------------------------------------
// IGF8 — stream start stamp (GitHub #331, spec §3.2)
// ---------------------------------------------------------------------------------------

/// IGF8: once the supervisor streams, `stream_started_mono_ns` is the CLOCK_MONOTONIC instant
/// of the stream set-up: after the spawn, never later than the stamp of a frame of that stream.
#[test]
fn test_igf_stream_start_stamp_precedes_the_first_frame() {
    let path = fake_path("video0");
    let backend = FakeBackend::with_node(&path, FakeNode::rgb(0x51));
    let before_spawn = monotonic_nanos();
    let camera = spawn(
        &backend,
        config(&path, Duration::ZERO, Duration::from_millis(20)),
        None,
    );

    let frame = wait_for_frame(&camera);
    let stamp = camera
        .stream_started_mono_ns()
        .expect("a streaming camera reports its stream start");
    assert!(
        stamp >= before_spawn,
        "the stamp is taken after the spawn ({stamp} < {before_spawn})"
    );
    assert!(
        stamp <= frame.timestamp_mono_ns,
        "the stream start ({stamp}) is never later than a frame of that stream ({})",
        frame.timestamp_mono_ns
    );
    assert!(
        stamp <= monotonic_nanos(),
        "the stamp is in the CLOCK_MONOTONIC domain"
    );
    // The stamp belongs to the stream, not to the frame: it stays put while frames flow.
    assert!(wait_until(|| camera
        .latest_frame()
        .is_some_and(|f| f.sequence > frame.sequence)));
    assert_eq!(camera.stream_started_mono_ns(), Some(stamp));
    camera.stop();
    assert_eq!(
        camera.stream_started_mono_ns(),
        None,
        "a stopped camera reports no stream start"
    );
}

/// IGF8: the stamp is withdrawn while the camera is suspended (auto-standby) and a resumed
/// stream carries a strictly later stamp, still not later than its first frame.
#[test]
fn test_igf_stream_start_stamp_is_withdrawn_on_suspend_and_renewed_on_resume() {
    let path = fake_path("video0");
    let backend = FakeBackend::with_node(&path, FakeNode::rgb(0x52));
    let camera = spawn(
        &backend,
        config(&path, Duration::from_millis(300), Duration::from_millis(20)),
        None,
    );
    camera.notify_activity();
    wait_for_frame(&camera);
    let first = camera
        .stream_started_mono_ns()
        .expect("stamp of the first stream");

    assert!(
        wait_until(|| camera.status() == CameraStatus::Suspended),
        "no auto-standby, status {:?}",
        camera.status()
    );
    assert_eq!(
        camera.stream_started_mono_ns(),
        None,
        "a suspended camera reports no stream start"
    );

    camera.notify_activity();
    assert!(
        wait_until(|| backend.log(|log| log.streams_started) == 2),
        "activity reopens the device"
    );
    camera.notify_activity();
    let frame = wait_for_frame(&camera);
    let second = camera
        .stream_started_mono_ns()
        .expect("stamp of the resumed stream");
    assert!(
        second > first,
        "the resumed stream has a strictly later stamp ({second} <= {first})"
    );
    assert!(
        second <= frame.timestamp_mono_ns,
        "the resumed stream start ({second}) is never later than its frame ({})",
        frame.timestamp_mono_ns
    );
    camera.stop();
}

/// IGF8: a camera that never streams (open always fails) never reports a stream start.
#[test]
fn test_igf_stream_start_stamp_is_none_before_any_stream() {
    let path = fake_path("video0");
    let backend = FakeBackend::default();
    let camera = spawn(
        &backend,
        config(&path, Duration::ZERO, Duration::from_millis(20)),
        None,
    );
    camera.notify_activity();
    assert!(
        wait_until(|| backend.opens_of(&path) >= 2),
        "the supervisor retries the missing device"
    );
    assert!(!camera.is_ready());
    assert_eq!(camera.stream_started_mono_ns(), None);
    camera.stop();
}

// ---------------------------------------------------------------------------------------------
// Camera identity pin (security review 2026-11-10 batch 14, GitHub #491; matrix CRR2-CRR6)
// ---------------------------------------------------------------------------------------------

/// A resolver that records the sensor pin it is asked with and always returns `target`.
#[derive(Clone)]
struct PinRecordingResolver {
    target: PathBuf,
    pins: Arc<Mutex<Vec<Option<SensorType>>>>,
}

impl DevicePathResolver for PinRecordingResolver {
    fn resolve(&self) -> Option<PathBuf> {
        self.pins.lock().unwrap().push(None);
        Some(self.target.clone())
    }

    fn resolve_for(&self, pinned: Option<SensorType>) -> Option<PathBuf> {
        self.pins.lock().unwrap().push(pinned);
        Some(self.target.clone())
    }
}

fn controls(pairs: &[(u32, i32)]) -> BTreeMap<u32, i32> {
    pairs.iter().copied().collect()
}

/// CRR2: after an IR node was accepted, a re-resolution to an RGB node never streams: the
/// opened node is refused (`SensorMismatch`, kind `UnsupportedDevice`), the camera stays not
/// ready, and the device change is counted.
#[test]
fn test_crr2_reresolution_to_another_sensor_type_never_streams() {
    let ir_path = fake_path("by-id-ir");
    let rgb_path = fake_path("video0");
    let backend = FakeBackend::with_node(
        &ir_path,
        FakeNode::ir_grey(0x50).with_streams(&[StreamScript::VanishAfter {
            fill: 0x50,
            count: 3,
        }]),
    );
    backend.insert(&rgb_path, FakeNode::rgb(0x51));
    let resolver = backend.resolver(rgb_path.clone());
    let camera = spawn(
        &backend,
        config(&ir_path, Duration::ZERO, Duration::from_millis(20)),
        Some(resolver),
    );
    wait_for_frame(&camera);

    assert!(
        wait_until(|| backend.opens_of(&rgb_path) >= 2
            && is_error_of_kind(camera.status(), CameraErrorKind::UnsupportedDevice)),
        "the RGB node must be refused as another sensor type, status {:?}",
        camera.status()
    );
    assert!(!camera.is_ready());
    assert!(camera.latest_frame().is_none());
    assert_eq!(
        backend.log(|log| log.streams_started),
        1,
        "no stream on the node of another sensor type"
    );
    assert_eq!(camera.identity_changes(), 1);
    camera.stop();
}

/// CRR3: the resolver is asked with no pin before any node was accepted, then with the sensor
/// type of the accepted node; the first adoption is not an identity change.
#[test]
fn test_crr3_resolver_is_asked_with_the_pinned_sensor_type() {
    let missing = fake_path("sentinel");
    let ir_path = fake_path("by-id-ir");
    let backend = FakeBackend::with_node(
        &ir_path,
        FakeNode::ir_grey(0x52).with_streams(&[
            StreamScript::VanishAfter {
                fill: 0x52,
                count: 3,
            },
            StreamScript::Frames { fill: 0x53 },
        ]),
    );
    let pins = Arc::new(Mutex::new(Vec::new()));
    let resolver = PinRecordingResolver {
        target: ir_path.clone(),
        pins: Arc::clone(&pins),
    };
    let camera = spawn(
        &backend,
        config(&missing, Duration::ZERO, Duration::from_millis(20)),
        Some(Arc::new(resolver)),
    );
    wait_for_frame(&camera);
    assert_eq!(camera.current_device_path(), ir_path);
    assert_eq!(
        camera.identity_changes(),
        0,
        "the first adoption is not a change"
    );
    assert_eq!(pins.lock().unwrap().first().copied(), Some(None));

    // The node vanishes once: the resolver is asked with the pin of the accepted node.
    assert!(
        wait_until(|| pins.lock().unwrap().contains(&Some(SensorType::Infrared))),
        "pins asked: {:?}",
        pins.lock().unwrap()
    );
    camera.stop();
}

/// CRR4: a switch to another path after a node was accepted counts exactly one identity
/// change (same sensor type: the new node streams).
#[test]
fn test_crr4_switch_after_an_accepted_node_counts_one_identity_change() {
    let old = fake_path("video0");
    let new = fake_path("video4");
    let backend = FakeBackend::with_node(
        &old,
        FakeNode::rgb(0x54).with_streams(&[StreamScript::VanishAfter {
            fill: 0x54,
            count: 3,
        }]),
    );
    backend.insert(&new, FakeNode::rgb(0x55));
    let resolver = backend.resolver(new.clone());
    let camera = spawn(
        &backend,
        config(&old, Duration::ZERO, Duration::from_millis(20)),
        Some(resolver),
    );
    assert_eq!(camera.identity_changes(), 0);
    assert!(wait_until(|| camera
        .latest_frame()
        .is_some_and(|f| f.data[0] == 0x55)));
    assert_eq!(camera.identity_changes(), 1);
    camera.stop();
}

/// CRR5: the same path answered by a device on another bus is an identity change; the same
/// bus is not.
#[test]
fn test_crr5_reopen_with_another_bus_info_counts_an_identity_change() {
    for (bus, expected) in [("usb-0000:00:14.0-1", 0u64), ("usb-0000:00:14.0-4", 1u64)] {
        let path = fake_path("by-id-cam");
        let backend = FakeBackend::with_node(
            &path,
            FakeNode::rgb(0x56).with_streams(&[StreamScript::VanishAfter {
                fill: 0x56,
                count: 2,
            }]),
        );
        let camera = spawn(
            &backend,
            config(&path, Duration::ZERO, Duration::from_millis(20)),
            None,
        );
        wait_for_frame(&camera);
        assert!(wait_until(|| is_error_of_kind(
            camera.status(),
            CameraErrorKind::DeviceNotFound
        )));
        backend.insert(
            &path,
            FakeNode {
                bus_info: bus.into(),
                ..FakeNode::rgb(0x57)
            },
        );
        assert!(wait_until(|| camera
            .latest_frame()
            .is_some_and(|f| f.data[0] == 0x57)));
        assert_eq!(camera.identity_changes(), expected, "bus {bus}");
        camera.stop();
    }
}

/// CRR6: controls changed behind the daemon are restored to the values of the first accepted
/// open, before the next stream starts.
#[test]
fn test_crr6_tampered_controls_are_restored_before_the_stream() {
    let path = fake_path("video0");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode {
            controls: controls(&[(V4L2_CID_EXPOSURE_AUTO, 3), (V4L2_CID_GAIN, 10)]),
            ..FakeNode::rgb(0x58).with_streams(&[StreamScript::VanishAfter {
                fill: 0x58,
                count: 2,
            }])
        },
    );
    let camera = spawn(
        &backend,
        config(&path, Duration::ZERO, Duration::from_millis(20)),
        None,
    );
    wait_for_frame(&camera);
    assert!(
        backend.log(|log| log.control_writes.is_empty()),
        "nothing to restore at first"
    );
    assert!(wait_until(|| is_error_of_kind(
        camera.status(),
        CameraErrorKind::DeviceNotFound
    )));
    // Another account switched the exposure to manual and the gain to 0 (#537).
    backend.insert(
        &path,
        FakeNode {
            controls: controls(&[(V4L2_CID_EXPOSURE_AUTO, 1), (V4L2_CID_GAIN, 0)]),
            ..FakeNode::rgb(0x59)
        },
    );
    assert!(wait_until(|| camera
        .latest_frame()
        .is_some_and(|f| f.data[0] == 0x59)));
    let writes = backend.log(|log| log.control_writes.clone());
    assert_eq!(
        writes
            .iter()
            .map(|(_, id, value, started)| (*id, *value, *started))
            .collect::<Vec<_>>(),
        vec![(V4L2_CID_EXPOSURE_AUTO, 3, 1), (V4L2_CID_GAIN, 10, 1)],
        "auto exposure first, both before the second stream"
    );
    assert_eq!(
        lock(&backend.world).nodes[&path].controls,
        controls(&[(V4L2_CID_EXPOSURE_AUTO, 3), (V4L2_CID_GAIN, 10)])
    );
    camera.stop();
}

/// CRR6: a control that cannot be restored keeps the camera not ready (no stream).
#[test]
fn test_crr6_controls_that_cannot_be_restored_refuse_to_stream() {
    let path = fake_path("video0");
    let backend = FakeBackend::with_node(
        &path,
        FakeNode {
            controls: controls(&[(V4L2_CID_GAIN, 10)]),
            ..FakeNode::rgb(0x5a).with_streams(&[StreamScript::VanishAfter {
                fill: 0x5a,
                count: 2,
            }])
        },
    );
    let camera = spawn(
        &backend,
        config(&path, Duration::ZERO, Duration::from_millis(20)),
        None,
    );
    wait_for_frame(&camera);
    assert!(wait_until(|| is_error_of_kind(
        camera.status(),
        CameraErrorKind::DeviceNotFound
    )));
    backend.insert(
        &path,
        FakeNode {
            controls: controls(&[(V4L2_CID_GAIN, 0)]),
            sticky_controls: true,
            ..FakeNode::rgb(0x5b)
        },
    );
    assert!(
        wait_until(|| is_error_of_kind(camera.status(), CameraErrorKind::Io)
            && backend.opens_of(&path) >= 4),
        "status {:?}",
        camera.status()
    );
    assert!(!camera.is_ready());
    assert!(camera.latest_frame().is_none());
    assert_eq!(backend.log(|log| log.streams_started), 1);
    camera.stop();
}

const LAMP_OFF: [u8; 3] = [1, 3, 1];
const LAMP_ON: [u8; 3] = [1, 3, 2];
const LAMP_CAMERA: UsbDeviceId = UsbDeviceId {
    vendor: 0x3277,
    product: 0x0018,
};
const UNLIT: u8 = 0;
const LIT: u8 = 47;

/// An infrared node in the dark whose lamp lights one frame in two.
fn lamp_node() -> FakeNode {
    FakeNode {
        lamp: Some((LAMP_CAMERA, LAMP_OFF.to_vec())),
        ..FakeNode::ir_grey(UNLIT).with_streams(&[StreamScript::Lamp {
            unlit: UNLIT,
            lit: LIT,
        }])
    }
}

fn lamp_config(path: &Path, idle_timeout: Duration) -> CameraConfig {
    CameraConfig {
        ir_emitter: Some(
            XuEmitterDescriptor::new(LAMP_CAMERA, 4, 6, LAMP_ON.to_vec(), LAMP_OFF.to_vec())
                .unwrap(),
        ),
        ..config(path, idle_timeout, Duration::from_millis(20))
    }
}

/// Fill bytes of the distinct frames published until `count` were seen.
fn fills(camera: &V4lCameraManager, count: usize) -> Vec<u8> {
    let mut seen = BTreeMap::new();
    assert!(wait_until(|| {
        camera.notify_activity();
        if let Some(frame) = camera.latest_frame() {
            seen.insert(frame.sequence, frame.data[0]);
        }
        seen.len() >= count
    }));
    seen.into_values().collect()
}

/// ILP6 (GitHub #1002): the lamp is lit before the stream starts, only lit frames are published,
/// and the original value is back after the stream is torn down.
#[test]
fn test_ilp6_lamp_is_on_for_the_stream_and_only_lit_frames_are_published() {
    let path = fake_path("video2");
    let backend = FakeBackend::with_node(&path, lamp_node());
    let camera = spawn(&backend, lamp_config(&path, Duration::ZERO), None);
    assert_eq!(fills(&camera, 6), [LIT; 6]);
    assert_eq!(
        backend.log(|log| log.lamp_writes.clone()),
        [(LAMP_ON.to_vec(), 0, 0)],
        "one write, before the stream"
    );
    drop(camera);
    assert_eq!(
        backend.log(|log| log.lamp_writes.clone()),
        [(LAMP_ON.to_vec(), 0, 0), (LAMP_OFF.to_vec(), 1, 1)],
        "the original value is back after the teardown"
    );
}

/// ILP6: standby puts the original value back and a resume lights the lamp again.
#[test]
fn test_ilp6_standby_turns_the_lamp_off_and_resume_turns_it_on() {
    let path = fake_path("video2");
    let backend = FakeBackend::with_node(&path, lamp_node());
    let camera = spawn(
        &backend,
        lamp_config(&path, Duration::from_millis(300)),
        None,
    );
    wait_for_frame(&camera);
    assert!(wait_until(|| camera.status() == CameraStatus::Suspended));
    assert!(wait_until(|| backend.log(|log| log.lamp_writes.len()) == 2));
    assert_eq!(wait_for_frame(&camera).data[0], LIT);
    let values: Vec<Vec<u8>> =
        backend.log(|log| log.lamp_writes.iter().map(|w| w.0.clone()).collect());
    assert_eq!(
        values[..3],
        [LAMP_ON, LAMP_OFF, LAMP_ON].map(|v| v.to_vec())
    );
}

/// ILP6: a teardown that panics still puts the original value back.
#[test]
fn test_ilp6_original_value_is_back_after_a_failed_teardown() {
    let path = fake_path("video2");
    let node = FakeNode {
        teardown_panics: 1,
        ..lamp_node()
    };
    let backend = FakeBackend::with_node(&path, node);
    let camera = spawn(&backend, lamp_config(&path, Duration::ZERO), None);
    wait_for_frame(&camera);
    drop(camera);
    let last = backend.log(|log| log.lamp_writes.last().cloned());
    assert_eq!(last.unwrap().0, LAMP_OFF);
}

/// ILP7: nothing is written without a configured control, on a colour node, on a node of another
/// driver, on another USB id, or when frames are not 8-bit greyscale; the camera streams anyway.
#[test]
fn test_ilp7_no_write_outside_the_configured_infrared_camera() {
    let path = fake_path("video2");
    let lamp = lamp_node().lamp;
    let steady = [StreamScript::Frames { fill: 9 }];
    let other_id = UsbDeviceId {
        vendor: 0x3277,
        product: 0x0019,
    };
    let unconfigured = config(&path, Duration::ZERO, Duration::from_millis(20));
    let configured = lamp_config(&path, Duration::ZERO);
    let cases = [
        ("not configured", lamp_node(), unconfigured),
        (
            "colour node",
            FakeNode {
                lamp: lamp.clone(),
                ..FakeNode::rgb(9)
            },
            configured.clone(),
        ),
        (
            "colour node asked for greyscale",
            FakeNode {
                lamp: lamp.clone(),
                fourccs: vec![FourCC::new(b"YUYV"), FourCC::new(b"GREY")],
                stride: 4,
                frame_len: 8,
                ..FakeNode::rgb(9)
            },
            CameraConfig {
                format: PixelFormat::Grey,
                auto_format: false,
                ..configured.clone()
            },
        ),
        (
            "another driver",
            FakeNode {
                driver: "ipu6".into(),
                ..lamp_node()
            },
            configured.clone(),
        ),
        (
            "another camera",
            FakeNode {
                lamp: Some((other_id, LAMP_OFF.to_vec())),
                ..lamp_node()
            },
            configured.clone(),
        ),
        (
            "16-bit greyscale",
            FakeNode {
                lamp,
                ..FakeNode::ir_y16(9).with_streams(&steady)
            },
            configured,
        ),
    ];
    for (name, node, config) in cases {
        let backend = FakeBackend::with_node(&path, node);
        let camera = spawn(&backend, config, None);
        wait_for_frame(&camera);
        drop(camera);
        assert!(backend.log(|log| log.lamp_writes.is_empty()), "{name}");
    }
}

/// ILP8: a lamp that cannot be opened or written never stops the camera, and an unlit stream is
/// then published as it is (the infrared gate judges it).
#[test]
fn test_ilp8_a_lamp_failure_keeps_the_camera_streaming() {
    let path = fake_path("video2");
    let missing = FakeNode {
        lamp: None,
        ..lamp_node()
    };
    let refusing = FakeNode {
        lamp_refuses: true,
        ..lamp_node()
    };
    for node in [missing, refusing] {
        let backend = FakeBackend::with_node(&path, node);
        let camera = spawn(&backend, lamp_config(&path, Duration::ZERO), None);
        assert_eq!(fills(&camera, 3), [UNLIT; 3]);
        assert_eq!(camera.health(), CameraHealth::Streaming);
        assert_eq!(backend.opens_of(&path), 1, "no reopen");
    }
}
