# `soos-camera-v4l` Crate — V4L2 MMAP Capture Manager

## Overview

The `soos-camera-v4l` crate provides warm camera streaming and snapshot capabilities for `soos-daemon`. In facial recognition authentication, camera initialization latency (100–300ms) would violate the 150ms real-time authentication budget. To circumvent this, the camera manager continuously captures frames in a dedicated background OS thread, updating an atomic `ArcSwapOption<Frame>` snapshot in RAM.

`Frame`, `PixelFormat` and `SensorType` are defined in the pure crate `soos-frame` and re-exported unchanged by this crate (`src/frame.rs`, `src/sensor.rs`; GitHub #367, `Docs/FRAME_CRATE.md`), so every `soos_camera_v4l::` path keeps working.

When an authentication request arrives, consumer vision pipelines query `latest_frame()`, retrieving an $O(1)$ lock-free snapshot in under 100 microseconds without touching camera hardware or kernel MMAP buffers directly.

---

## Architectural Principles

1. **Daemon Ownership Among soos Components**: Of the soos binaries, only `soos-daemon` opens `/dev/video*` while it runs (`soos-enroll` and the GUI direct mode only while it is stopped). The PAM module (`pam_soos.so`) never links this crate or accesses video devices. The daemon holds the device exclusively only while it streams; the operating system still lets other seat users (`uaccess` ACL) and `video` group members open it, for example during auto-standby. A resume from auto-standby refused with `EBUSY` is logged as such (`device_busy_warning`, GitHub #565, `Docs/DAEMON.md` §6.3).
2. **Persistent Hardware Addressing (Criterion C4)**: Defaults to `/dev/v4l/by-id/...` stable paths, avoiding numerical device index races (`/dev/video0`) upon system restart.
3. **Lock-Free RAM Snapshotting (Criterion C2)**: Background capture publishes frames using `arc_swap::ArcSwapOption`, guaranteeing < 5ms p95 retrieval latency.
4. **Auto-Exposure Warmup Discard (Criterion C5)**: Discards the first 15–30 frames (default 20) during startup to let sensor auto-exposure and white balance stabilize before advertising `is_ready() == true`.
5. **Idle Power Management**: Automatically drops capture rate to 5 FPS after 60 seconds of inactivity to conserve CPU and camera thermals. Restores full capture rate immediately upon `notify_activity()`.
6. **Error Recovery with Bounded Backoff (Criterion C3 & C7)**: Handles `ENODEV`, `EBUSY`, and `EIO` without crashing. Uses exponential backoff (100ms → 200ms → 400ms → cap at 5,000ms) with fail-closed availability reporting. Seamlessly re-initializes and warms up when a hot-unplugged device is reconnected.
7. **Hardware-Free Mocking (Criterion C1)**: Provides `MockCameraManager` for testing in headless CI and Docker environments. It is compiled unconditionally (it is part of the public API used by `soos-enroll --mock` and `soos-gui --mock`); the `mock-camera` Cargo feature exists but gates nothing (GitHub #314, S1).
8. **Automatic Format Negotiation (Criterion C6)**: Discovers device capabilities via `VIDIOC_ENUM_FMT` and automatically negotiates capture format across preference priority `RGB24 -> YUYV -> NV12 -> MJPEG -> Grey` with graceful fallback. `plan_capture` classifies the opened node with `classify_sensor`; on an `Infrared` node auto negotiation prefers `Grey`, and every captured `Frame` is stamped with the node's `SensorType` (`Frame::sensor_type`, GitHub #169) so the IR PAD policy applies even when an IR node streams a colour format.
9. **Dual-Sensor Device Discrimination (Criterion C8)**: Distinguishes RGB color sensors from Infrared sensors (e.g. on ThinkPad dual-camera laptops) and selects according to `sensor_preference`. The code default is `SensorPreference::PreferIr` (`CameraConfig::default`, also the `soos-enroll` default); `PreferRgb` and `Any` are explicit overrides. Grey frames and every frame tagged `SensorType::Infrared` are subject to the format-aware PAD policy of `soos-vision` (GitHub #169, see "IR Sensors and Emitter Requirements" below).
10. **Device Re-Resolution (CSH1–CSH4, GitHub #151)**: `V4lCameraManager::spawn_with_resolver` takes a `DevicePathResolver` (any `Fn() -> Option<PathBuf> + Send + Sync`) that the supervisor consults once per backoff period after `DeviceNotFound` / `UnsupportedCapability`, so a camera re-enumerated under a new `/dev/videoN` (suspend, replug, boot race) is reopened without a restart. `V4lCameraManager::spawn` never substitutes the configured path. **Identity pin (security review 2026-11-10 batch 14, GitHub #491):** the supervisor pins the sensor type of the first node it accepts (all open checks passed) for its lifetime. A later open of a node classified otherwise is refused before `VIDIOC_S_FMT` with `CameraError::SensorMismatch` (kind `UnsupportedDevice`, camera not ready, re-resolution allowed), and the resolver is asked with `DevicePathResolver::resolve_for(Some(sensor))` (the default method calls `resolve`; the daemon's `AutoCameraResolver` returns only a node of that type through `resolve_camera_device_matching`, never the `Unknown` or first-node fallback). Before any node was accepted (boot race, sentinel) the resolver is asked with `None` and the plain auto selection applies. `CameraManager::identity_changes()` counts device changes after a node was accepted: a re-resolution to another path (logged at `warn`) and another device answering the same path (`VIDIOC_QUERYCAP` `bus_info` differs on a reopen, `warn`). The daemon suspends face authentication when it increases (`Docs/DAEMON.md` §6.1). USB descriptor strings (card name, by-id name, VID:PID, serial) are chosen by the device and are never an identity: a gadget that clones them and takes the port of the removed camera keeps the alias and the bus and is not detected (documented residual, G302-01 #538). **Image control pin (G301-01, GitHub #537, `image_controls.rs`):** the exposure-related controls of `PINNED_IMAGE_CONTROLS` (auto exposure, autogain, auto exposure priority, absolute exposure, gain, brightness, contrast, saturation, backlight compensation; only readable, writable, active, non-volatile scalar controls) are recorded at the first accepted open; every later open of the same device compares them after `VIDIOC_S_FMT` and restores a changed control (auto modes first, `warn` line with the control name and value) before the stream starts; a control that still differs refuses the stream (`CameraError::ControlsTampered`, kind `Io`, plain backoff). A device change resets the recorded controls. Values changed by the owner while the daemon runs are restored as well (restart `soos-daemon` after tuning a camera). Changes made during a stream and the IR emitter state are not checked (the daemon never drives the emitter, #353). `stable_device_path` maps an enumerated node to its `/dev/v4l/by-id/...` link by delegating to the resolver's single bounded by-id scanner (`SystemCameraEnumerator::by_id_aliases`, `MAX_BY_ID_ENTRIES`).
11. **Truthful Lifecycle Health (CSH5–CSH6, GitHub #153)**: `CameraManager::health()` returns a `CameraHealth` (`Starting`, `Streaming`, `Standby`, `Recovering`, `Dead`). Unlike `is_ready()`, it distinguishes an idle auto-standby (healthy, `is_operational() == true`) from a missing/busy device. The supervisor runs inside `catch_unwind`; a panic marks the camera `Dead`, withdraws frames and is never restarted (fail-closed).

---

## Public API

### `CameraManager` Trait
```rust
pub trait CameraManager: Send + Sync {
    /// Lock-free lookup of the latest stabilized video frame.
    fn latest_frame(&self) -> Option<Arc<Frame>>;

    /// Returns true if the camera is healthy and warmup has finished.
    fn is_ready(&self) -> bool;

    /// Wakes the camera from idle power saving (5 FPS) to full FPS.
    fn notify_activity(&self);

    /// Requests shutdown of background capture threads.
    fn stop(&self);

    /// Lifecycle state for health reporting (default derived from `is_ready()`).
    fn health(&self) -> CameraHealth;

    /// User-presentable lifecycle state (default: derived from `is_ready()`).
    fn status(&self) -> CameraStatus { /* Ready or Starting */ }

    /// CLOCK_MONOTONIC stamp of the current stream set-up (default: `None`, GitHub #331).
    fn stream_started_mono_ns(&self) -> Option<u64> { None }
}
```

`stream_started_mono_ns` is the instant at which the current capture stream was set up (buffers
mapped), immediately before its first dequeue, which issues `VIDIOC_STREAMON` (v4l 0.14 starts
the stream lazily); it is never later than the `timestamp_mono_ns` of a frame of that stream.
`V4lCameraManager` stores it right after `start_stream` succeeds, clears it whenever frames are
withdrawn (suspend, error, shutdown, panic) and returns `None` while not ready.
`MockCameraManager::set_stream_started_mono_ns` is a test hook returned regardless of readiness
(`None` by default). Only the daemon's presence worker reads it, to settle the sensor's
auto-exposure before presence evaluation; the PAM path never does.

### Daemon Health Integration
`soos-daemon` attaches its camera manager to `HealthState` (`HealthState::attach_camera`);
`camera_ready` in every `StatusResponse` / `soos-admin status` is then
`camera.health().is_operational()`, evaluated at snapshot time. The daemon also logs every camera
state transition (500 ms poll). In auto-selection mode (`device_path` left at the
`/dev/v4l/by-id/default-camera` sentinel) the supervisor re-enumerates on device loss; an explicit
`device_path` is retried as-is, so a by-id link that udev creates late is picked up without the
daemon switching to another camera.

### `CameraStatus`, `CameraErrorKind` & `CameraStatusCell` (GitHub #155, CAM-07)
- `CameraError::kind()` classifies every error into a stable, detail-free `CameraErrorKind`:
  `DeviceNotFound` (`ENOENT`/`ENODEV`/`ENXIO`), `DeviceBusy` (`EBUSY`), `PermissionDenied`
  (`EACCES`/`EPERM`, including when wrapped in the generic `Io` variant), `UnsupportedDevice`
  (capabilities or format negotiation), `Starved`, `Io`, plus `Source*` kinds for remote frame
  sources such as the `soos-daemon` preview proxy (`SourceUnreachable`, `SourceUnauthorized`,
  `SourceRateLimited`, `SourceUnavailable`, `SourceProtocol`).
- `CameraStatus` is `Starting | Ready | Suspended | Stopped | Error { kind, failures }`, where
  `failures` counts consecutive failed attempts of the same kind (saturating) and restarts after
  a successful streaming session.
- `V4lCameraManager` records every supervisor failure in a `CameraStatusCell` (the existing
  `warn!` log is kept), reports `Suspended` during auto-standby and `Stopped` after shutdown.
  `MockCameraManager::status()` reports injected faults (`set_error`, `set_starved`).
- `MockCameraManager::notify_activity` publishes a frame (and readiness) only once the initial
  warmup has produced its first stabilized frame. Before that it refreshes the idle clock only:
  `soos-gui --mock` calls it for every analyzed frame, and the warmup thread used to withdraw the
  forced frame on its next tick, so the status flapped between `Ready` and `Starting`. Once
  stabilized, activity still serves a frame immediately and ends any re-warmup (after a suspension,
  or after an injected error / starvation clears); the capture thread decrements the warmup counter
  saturating, so that concurrent reset can never wrap it (`mock_warmup_activity_tests`).
- `MockCameraManager::push_frame` makes the mock ready and, like the wake frame, ends a warmup in
  progress (the initial one, or the re-warmup after a cleared injected error). The capture
  thread's error back-off and warmup tick read their condition and withdraw readiness inside one
  transition lock that `set_error`, `push_frame` and the wake frame also take, so a tick decided
  on a stale view can no longer turn a pushed frame's `Ready` back into `Starting`
  (`camera_status_tests::test_mock_pushed_frame_readiness_survives_the_capture_warmup`,
  walkthrough 398).
- The status carries no frame data, device contents or biometric material.

### `CameraConfig` & `CameraConfigBuilder`
Configures:
- `device_path`: Path to video device (`/dev/v4l/by-id/...`)
- `width` & `height`: Frame resolution (default: 640×480)
- `format`: Pixel format (`PixelFormat::Yuyv`, `Rgb24`, `Grey`, `Mjpeg`, `Nv12`) (default: `Yuyv`)
- `auto_format`: Automatic priority-based format negotiation (default: true)
- `sensor_preference`: Dual-sensor device preference (`SensorPreference::PreferRgb`, `PreferIr`, `Any`) (default: `PreferIr`)
- `fps`: Full streaming frame rate (default: 30), requested from the driver with `VIDIOC_S_PARM`
  (GitHub #193) through `capture::apply_frame_rate`, which takes the ioctl as a closure; the
  granted interval is logged, the poll timeout follows the granted rate, and a driver without
  frame-interval control keeps its default rate (`FrameRateOutcome::Refused`, a warning, never
  fatal)
- `idle_fps`: Publication rate once more than half of `idle_timeout` has elapsed (default: 5).
  It throttles frame publication only (`CameraConfig::publish_fps`, identical in the mock and the
  V4L2 manager); the hardware keeps streaming at `fps` until auto-standby
- `idle_timeout`: Inactivity before auto-standby releases the device (default: 10s);
  `Duration::ZERO` disables both auto-standby and the idle throttle
- `warmup_frames`: Discarded startup frames (default: 20). This is the library default: `soos-daemon` does not use this default: it runs with `DAEMON_DEFAULT_WARMUP_FRAMES` (0, `crates/daemon/src/config.rs`) whether or not `/etc/soos/daemon.toml` exists, unless `[pipeline] warmup_frames` is set (GitHub #205, `Docs/DAEMON.md` §1.4)
- `min_backoff` & `max_backoff`: Error backoff limits (default: 100ms to 5s)
- `ir_emitter`: Infrared lamp control driven while the matching camera streams (default: None),
  set from `[camera.ir_emitter]` with `mode = "auto"` (GitHub #1002, see "Driving the lamp")
- `allow_virtual_device`: Opt-in to open a virtual or output-capable node (default: false);
  set from `[pipeline] allow_virtual_camera` (GitHub #307, see "Virtual and Output-Capable Nodes")

These are the `CameraConfig::default()` / `CameraConfigBuilder` values. `soos-daemon` builds its
camera configuration from `/etc/soos/daemon.toml`: a `[pipeline]` section without `warmup_frames`
discards **0** frames (instant wake, matrix CLP2) and `idle_timeout_secs` overrides `idle_timeout`.
The page is checked against the code by `soos-invariants::camera_docs_contract` (GitHub #197).

### Shared Camera Resolver (`resolver.rs`, GitHub #152)

`soos-daemon`, `soos-enroll` and `soos-gui` (direct mode) all resolve the device through
`resolve_camera_device(explicit, preference, &dyn CameraEnumerator) -> CameraResolution`, so that
enrollment and authentication always use the same sensor:

1. An explicit path (anything but the sentinels `""`, `auto`, `default` and
   `AUTO_CAMERA_DEVICE` = `/dev/v4l/by-id/default-camera`, see `is_auto_camera_device`) is returned
   verbatim (`CameraResolutionSource::Explicit`). Callers order their explicit sources
   (CLI flag, then `[pipeline] camera_device`).
2. Otherwise the enumerated V4L2 capture nodes are ranked by `select_camera_device` with the
   `SensorPreference` (default `PreferIr`; `parse_sensor_preference` accepts
   `prefer_ir`/`ir`, `prefer_rgb`/`rgb`, `any`). The selected node is reported through its
   `/dev/v4l/by-id/` alias when one exists (Criterion C4). Aliases are only matched against capture
   nodes, so a metadata node (`...-video-index1`) is never selected (`AutoDetected`).
3. Without any capture node the sentinel is returned (`Fallback`).

`SystemCameraEnumerator` reads `/sys/class/video4linux` and at most `MAX_BY_ID_ENTRIES` (64)
by-id aliases (dangling aliases skipped); tests inject a hermetic `CameraEnumerator`.
`CameraConfig::explicit_device()` returns `None` for a sentinel `device_path`.

### Capture-Path Validation (`capture.rs`, GitHub #192, #193, #194)

- **Driver-returned format.** After `VIDIOC_S_FMT`, `validate_negotiated_format` reads the
  returned fourcc, width, height and `bytesperline`. A substituted fourcc is adopted (warning, and
  frames are labelled with it) only when its layout is known: `RGB3`, `YUYV`, `NV12`, `MJPG`,
  `GREY`/`Y800`/`Y8  `. `BGR3`, `RGB4` or any other fourcc fails as `CameraError::SetFormat`
  (`UnsupportedDevice`). A stride below one row, zero dimensions and odd NV12 dimensions are
  rejected; `bytesperline == 0` means tight rows.
- **Captured buffers.** `validate_captured_buffer` skips `V4L2_BUF_FLAG_ERROR` buffers, rejects a
  `bytesused` larger than the mapping, rejects uncompressed buffers shorter than
  `(rows - 1) * stride + row_bytes` and removes row padding, so every published frame has exactly
  `PixelFormat::expected_buffer_size` bytes; an MJPEG frame is its `bytesused` prefix and an empty
  one is rejected. `MAX_CONSECUTIVE_REJECTED_FRAMES` (30) consecutive rejections end the stream
  with `BufferDequeue`, so the supervisor backs off and reopens the device instead of silently
  dropping frames.
- **Bounded DQBUF wait (Criterion C9).** `dqbuf_poll_timeout(fps)` is three frame intervals
  clamped to `MIN_DQBUF_POLL_TIMEOUT`..`MAX_DQBUF_POLL_TIMEOUT` (150-250 ms), computed from the
  granted rate. The capture thread polls the device with it and re-checks its shutdown flag after
  every poll, so `Drop` waits for at most one poll (< `C9_SHUTDOWN_BUDGET`, 500 ms). Consecutive
  timeouts covering `MAX_STREAM_STALL` (2 s, the previous single-poll tolerance) report
  `CameraError::Starved`. After a timeout or a signal interruption (`EINTR`) inside `v4l`'s
  `next()` (whose re-queued buffer is still owned by the driver) the loop dequeues and discards one
  buffer before calling `next()` again, so no buffer is queued twice and the device is not
  reopened. Only a timeout spends the stall budget: `EINTR` (in `next()`, `wait_ready` or the
  resync) never counts toward `Starved` (GitHub #285).
- **Driver capture time and sequence (GitHub #503).** `V4lCaptureSource::next_buffer` copies the
  driver timestamp and `sequence` of every dequeued buffer into `BufferMeta` (`timestamp_ns`,
  `sequence`). The timestamp is trusted only when `V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC` is set
  (`buffer_timestamp_ns` over the signed `timeval` fields, `timestamp_is_monotonic`,
  `driver_timestamp_ns`; a zero, negative, out-of-range or overflowing
  stamp is untrusted). A published frame's `timestamp_mono_ns` is `frame_timestamp_ns`: the
  trusted driver stamp clamped between the stream set-up (read at loop entry, so the #331 bound
  below still holds) and the publication clock, or the publication clock when there is no trusted
  stamp. A frame therefore never looks fresher than its capture, so the daemon's 150 ms freshness
  rule (`is_frame_fresh`) and the presence `not_before_ns` bound measure the age of the image, not
  of the copy. A buffer at least `stale_buffer_age_ns(fps)` old (4 frame intervals, at least
  `MIN_STALE_BUFFER_AGE` = 250 ms) is the backlog drained after a capture-thread stall and is not
  published; it is not a rejection and does not consume a frame `sequence`. After
  `MAX_CONSECUTIVE_STALE_BUFFERS` (30) stale buffers in a row (a backlog holds at most the 4 MMAP
  buffers), the driver clock is distrusted (one warning) and the publication stamp is used, so a
  driver with a mislabelled clock is not silenced. The trust is recoverable: while distrusted,
  every buffer is published with the publication stamp, and `MIN_CONSECUTIVE_FRESH_BUFFERS` (8,
  twice the MMAP buffers, so a drained backlog cannot complete it) fresh driver stamps in a row
  restore it (one info line); a stale or missing stamp restarts that run. The state machine is
  the pure `DriverClockTrust::classify` (`BufferStamp`, `DriverClockEvent`). A jump in the
  driver sequence (`driver_sequence_jumped`: frames dropped while every buffer was full) publishes
  the next valid fresh buffer past the `idle_fps` throttle, so it replaces any backlog frame
  already published; at most one such forced publication happens per throttle interval, so a
  driver that skips on every buffer cannot defeat the throttle. `Frame::sequence` stays the per-stream publication counter.
- **Deep-greyscale buffers (GitHub #195).** A driver-returned `Y8I`/`Y10`/`Y12`/`Y16` format is
  validated by `validate_deep_grey_format` (2 bytes per pixel, wire stride kept) and every buffer by
  `validate_deep_grey_buffer`, which applies the same error-flag, `bytesused` and short-buffer
  checks before `DeepGreyFormat::to_grey8` produces the packed `Grey` payload.

### Hermetic Node Enumeration (`sensor.rs`, GitHub #198)

`enumerate_capture_devices()` is a thin wrapper over
`enumerate_capture_devices_with(sysfs_dir, dev_dir, &dyn V4lNodeProbe)`:

- only `video<decimal>` entries of `/sys/class/video4linux` (`SYSFS_VIDEO4LINUX_DIR`) are
  considered, in numeric order (`video2` before `video10`); sub-devices, radio and VBI nodes are
  never opened;
- the scan is bounded: at most `MAX_SYSFS_ENTRIES` (256) entries are read and at most
  `MAX_VIDEO_NODES` (64) nodes are probed;
- a node is listed only if the probe reports `V4L2_CAP_VIDEO_CAPTURE` **and** at least one
  decodable pixel format (deep-greyscale IR fourccs count as `Grey`, GitHub #195), so uvcvideo metadata nodes, codec nodes and nodes that cannot be opened
  (`EACCES`, `ENODEV`) are skipped;
- `SystemV4lNodeProbe` issues the real `VIDIOC_QUERYCAP` / `VIDIOC_ENUM_FMT` ioctls; tests inject
  a fixture-table probe (`enumeration_tests.rs`).

When the auto-selected node has no `/dev/v4l/by-id/` alias, the resolver returns the
`/dev/videoN` node itself (ADR 2026-09-30 "Hermetic V4L2 Enumeration and `/dev/videoN`
Auto-Selection").

### Opt-in Hardware Smoke Tests

`tests/hardware_smoke_tests.rs` scans, resolves and streams one frame from the real camera. The
tests are `#[ignore]`d and also return early unless `SOOS_HW_TESTS=1`:

```bash
SOOS_HW_TESTS=1 cargo test -p soos-camera-v4l --test hardware_smoke_tests -- --ignored
```

### Hermetic Supervisor Tests (Capture Backend Seam, GitHub #198)

The capture supervisor (`supervise`, `open_and_stream` and the streaming loop in `v4l_impl.rs`)
is generic over two crate-private traits, so its state machine is tested without a camera:

| Trait | Operation | Production (`V4lBackend`) |
|---|---|---|
| `CaptureBackend` | `open_device` | `v4l::Device::with_path` |
| `CaptureDevice` | `capabilities` | `query_caps_guarded` (`card`, `VIDEO_CAPTURE` flag) |
| | `pixel_formats` | `enum_formats_guarded` |
| | `frame_sizes` | `device_frame_sizes` (bounded `VIDIOC_ENUM_FRAMESIZES`) |
| | `apply_format` | `set_format_guarded` (`VIDIOC_S_FMT`) |
| | `apply_frame_interval` | `VIDIOC_S_PARM` |
| | `start_stream` | `mmap_stream_guarded` + DQBUF poll timeout; the stream is a `CaptureSource` borrowing the device |

Error classification, sensor hints and the by-id alias lookup, format validation, deep-greyscale
normalisation, the guarded teardown (`guarded_v4l_drop`), idle suspend, stall escalation and the
backoff / re-resolution loop all stay in the shared supervisor code, so production behaviour is
unchanged; `V4lCameraManager::spawn` and `spawn_with_resolver` always use `V4lBackend` and the
public API is unchanged. The `#[cfg(test)]` module `v4l_impl::supervisor_tests` drives the real
supervisor thread through a scripted fake (open errors, `EBUSY` at `VIDIOC_S_FMT`, RGB / IR /
`Y16 ` nodes, stalled streams, `ENODEV` mid-stream, missing `VIDEO_CAPTURE`, teardown panics)
and observes it only through `CameraManager` (matrix CCB1–CCB12).

Frame-size hints (`device_frame_sizes`) are read through `enum_framesizes_guarded`, which
issues `VIDIOC_ENUM_FRAMESIZES` itself inside the panic guard and stops after
`MAX_FRAME_SIZE_HINTS` indices per fourcc (`enumerate_indexed_bounded`), because `v4l`'s own
`enum_framesizes` loops until the driver returns an error. A truncated list keeps its first
entries and is logged at debug level with the node path only (matrix CCB13, CCB14).
Format lists (`enum_formats_guarded`) are read the same way: `VIDIOC_ENUM_FMT` is issued
inside the guard, only `pixelformat` is read (the description `v4l` unwraps is never decoded),
and at most `MAX_ENUMERATED_FORMATS` (64) indices are queried per node; an index-0 error is an
empty list, as before (matrix CCB15). The fake's device paths live
under a directory that never exists, so nothing under `/dev` is touched.

### Busy-Device Classification (GitHub #150)

A uvcvideo node streamed by another process opens successfully and only fails at
`VIDIOC_S_FMT` / `VIDIOC_REQBUFS` / `VIDIOC_DQBUF` with `EBUSY`. `CameraError::from_ioctl_error`
classifies `EBUSY` as `DeviceBusy` and `ENODEV`/`ENOENT` as `DeviceNotFound` (raw OS error kept);
the supervisor logs a dedicated "held by another process" warning (`CameraError::is_device_busy`).

### Sensor Classification Hints and Deep-Greyscale IR Formats (GitHub #195, CAM-13)

The V4L2 card name is capped at 31 bytes, and the RGB and IR nodes of one laptop camera often
report the **same** truncated name (for example `Integrated Camera: Integrated C`). IR modules that
also advertise YUYV used to be classified RGB, and IR modules exposing only deep-greyscale
fourccs were dropped from enumeration. Classification now uses an ordered scorer,
`classify_sensor_with_hints(card_name, formats, &SensorHints)` (strongest signal first):

1. a whole `IR` token (or `infrared`) in the `/dev/v4l/by-id/` link name
   (`SensorHints::by_id_name`), which udev builds from the untruncated USB product string;
2. an IR marker in the card name (the historic markers, the truncated `" I"` suffix, or an `IR`
   token such as `Integrated_IR_Camera`);
3. a non-empty format list without any colour format (greyscale only);
4. the IR frame-size signature `is_ir_frame_size_signature`: every enumerated size is at most
   `IR_SIGNATURE_MAX_WIDTH` x `IR_SIGNATURE_MAX_HEIGHT` (640x400, e.g. 340x340, 400x400,
   640x360); any VGA or larger size rules it out;
5. otherwise any colour format means `Rgb`, and nothing at all means `Unknown`.

`classify_sensor(card, formats)` is the same scorer with empty hints (unchanged results).
`resolve_camera_device` builds the hints of every node (by-id alias name, and
`CameraEnumerator::frame_sizes`, a provided trait method that returns no sizes by default;
`SystemCameraEnumerator` enumerates `VIDIOC_ENUM_FRAMESIZES`, bounded by `MAX_FRAME_SIZE_HINTS`
= 64, stepwise ranges contribute their maximum only) and selects with
`select_camera_device_with`. The capture supervisor classifies the opened node with
`plan_capture_with_hints` and the hints of `supervisor_sensor_hints(device_path, frame_sizes)`
(the single builder of the open path): the by-id name is taken when the configured `device_path`
is itself a `/dev/v4l/by-id/` link (always the case for an auto-resolved node that udev aliased),
and the frame sizes are enumerated from the opened node. When the configured path is a
`/dev/videoN` node (GitHub #289), the open path then completes the hints with
`supervisor_alias_hints(hints, device_path, by_id_dir)` (`by_id_dir` = `DEFAULT_BY_ID_DIR`): the
node's persistent alias is looked up through the single bounded scanner
`SystemCameraEnumerator::by_id_aliases` (`MAX_BY_ID_ENTRIES` = 64, dangling links skipped) and its
name is filled in (an alias carrying an IR token is preferred when several resolve to the node).
A name already present is never replaced, so the lookup only adds a by-id hint: an IR node that
streams a colour format under an ordinary card name but whose USB product string carries `IR` is
now stamped `SensorType::Infrared`, and no node is ever moved from `Infrared` to `Rgb`
(`supervisor_alias_hint_tests::*`). A node without an alias keeps the card name, format and frame
size classification.

Deep-greyscale fourccs (`deep_grey.rs`): `Y8I` (interleaved stereo, left sensor kept), `Y10`,
`Y12` and `Y16` (little-endian 16-bit containers) are mapped by `delivered_formats` to
`PixelFormat::Grey`, so such a node is enumerated (`capture_device_from_probe`) and classified
Infrared. When `Grey` is negotiated and the node has no native 8-bit greyscale fourcc,
`select_wire_format` requests the deep format (priority `Y16 > Y12 > Y10 > Y8I`) and every buffer
is normalised to packed 8-bit greyscale by `DeepGreyFormat::to_grey8` (honours `bytesperline`,
drops a truncated buffer) before a `Frame` is published. `PixelFormat` itself is unchanged.

Not covered hermetically: `bus_info`, `driver` and `device_caps` are not used for classification,
because both nodes of one USB camera share them (they are shown by `soos-admin camera`, see
below); real-hardware validation of the frame-size signature is a follow-up.

**Shared by-id stems (GitHub #195, candid review finding 3 of walkthrough 109).** udev builds the
by-id name from the USB vendor, product and serial strings, so every interface of a composite
RGB+IR module shares the stem (`by_id_stem` strips the trailing `-video-index<N>`). When the
product string carries an `IR` token, both nodes used to be classified Infrared and `PreferIr`
picked the first one, often the RGB node. The resolver now withholds a by-id name from the
classifier when another *capture* node shares its stem
(`CandidateClassification::by_id_hint_ignored`), so the next rules (card name, greyscale-only
formats, frame-size signature, colour formats) decide. Metadata nodes are not candidates and never
make a stem "shared". The capture supervisor classifies only the opened node and cannot see its
siblings, so it still uses the by-id name (fail-closed: at worst the stricter IR PAD policy). This
is deliberate (ADR 2026-10-01 "Capture Supervisor Keeps the By-Id IR Token on Shared Stems",
GitHub #287): the supervisor's hints are a superset of the resolver's and the scorer is monotonic
in the by-id hint, so the supervisor can stamp a node `Infrared` where the resolver said `Rgb`,
never the reverse (`supervisor_classification_tests::*`). Applying the resolver's rule there would
turn exactly those nodes from `Infrared` into `Rgb` and weaken their PAD policy. Cost: the RGB node
of such a composite module streams under the IR PAD policy (more `Deny`, password fallback).

**Explained resolution.** `explain_camera_resolution` returns a `CameraResolutionReport`: the
classification of every candidate with the scorer rule that decided it
(`explain_sensor_classification`, `ClassificationReason`: `by_id_ir_token`,
`card_name_ir_marker`, `greyscale_only_formats`, `ir_frame_size_signature`, `colour_formats`,
`no_signal`) and the `SelectionReason` of the answer (`explicit_device`,
`preferred_sensor_matched`, `fallback_unknown_sensor`, `fallback_first_candidate`,
`any_preference_first_candidate`, `no_capture_node`). `resolve_camera_device` is implemented on
top of it, so the report and the daemon's decision cannot diverge; it logs the classification and
selection labels, plus an extra `info` line when the frame-size signature alone classified the
selected node as Infrared (the weakest rule, candid review finding 6 of walkthrough 109).

### Camera Diagnostics (`diagnostics.rs`, GitHub #256, CAM-17)

`soos-admin camera list` and `soos-admin camera probe <device>` render
`collect_camera_diagnostics(sysfs_dir, dev_dir, aliases, &dyn V4lDeviceProbe, preference,
explicit)` and `probe_camera_node(path, aliases, &dyn V4lDeviceProbe)`:

- `V4lDeviceProbe::details` returns `V4lNodeDetails` (driver, card, bus_info, `device_caps`, every
  fourcc, frame sizes) or a `ProbeFailure` (`permission_denied` for `EACCES`/`EPERM`, `busy` for
  `EBUSY`, `not_found` for `ENOENT`/`ENODEV`/`ENXIO`, `io_error` otherwise). Production uses
  `SystemV4lDeviceProbe`, which issues only `VIDIOC_QUERYCAP`, `VIDIOC_ENUM_FMT` and
  `VIDIOC_ENUM_FRAMESIZES`: no format is set, no buffer is mapped, no frame is read (enforced by
  the invariant `tests/invariants/src/camera_diagnostics_contract.rs`).
- Every `video<N>` node listed in sysfs is reported (same bounded scan as the enumeration), each
  with a `NodeStatus`: `candidate`, `not_video_capture`, `no_decodable_format`, `probe_failed`,
  or `Rejected(VirtualNodeRejection)` rendered as `rejected_virtual_driver`,
  `rejected_output_capable` or `rejected_mem_to_mem` (see "Virtual and Output-Capable Nodes"
  below; GitHub #307). A rejected node is never a candidate.
  At most `MAX_DIAGNOSTIC_FOURCCS` (64) fourccs and `MAX_FRAME_SIZE_HINTS` frame sizes are kept;
  driver-supplied strings are cut to `MAX_V4L_TEXT_CHARS` (32) and control characters or
  bidirectional overrides are replaced (`sanitize_v4l_text`, `sanitize_display_text`), because a
  USB device chooses its own product string.
- The decision is the shared resolver's: the probed candidates are handed to
  `explain_camera_resolution` as a `CameraEnumerator`, with the aliases of
  `SystemCameraEnumerator::by_id_aliases` (the single bounded by-id scanner).

```bash
sudo soos-admin camera list                        # every node, then selected + reason
sudo soos-admin camera list --sensor-preference rgb --json
sudo soos-admin camera probe /dev/v4l/by-id/usb-Vendor_Cam-video-index0
```

`camera list` exits with status 1 when no device would be selected, `camera probe` when the node
is not a usable capture candidate. Run it as root (or a member of the `video` group), otherwise
nodes show `probe_failed: permission_denied`. Tests: `camera_diagnostics_tests::*` (fixture probe,
no camera) and `camera_command_tests::*` (table and JSON snapshots).

**Daemon configuration (GitHub #287).** `camera list` resolves with `[pipeline] camera_device` and
`[pipeline] sensor_preference` of `/etc/soos/daemon.toml` (`DEFAULT_DAEMON_CONFIG_PATH`,
`--config <PATH>` reads another file). The daemon's loader lives in the `soos-daemon` binary crate
(Tokio, ONNX Runtime), which the non-biometric CLI does not link, so
`soos_admin_cli::daemon_config::read_daemon_camera_settings` reads only these two keys through
the shared reader `soos_camera_v4l::daemon_config` (below), with the daemon's field types and the
shared vocabulary (`parse_sensor_preference`, `is_auto_camera_device`), at most
`MAX_DAEMON_CONFIG_BYTES` (1 MiB). Precedence for each setting:
`--device` / `--sensor-preference` (`--sensor-preference` counts only when typed, never the clap
default), then the file, then the soos-daemon default (auto-detection, `prefer_ir`). A sentinel
device (`auto`, `default`, empty, `/dev/v4l/by-id/default-camera`) means auto-detection wherever it
comes from, so `--device auto` overrides a configured device. A missing, non-regular, unreadable,
oversized or malformed file (TOML error or a camera key of the wrong type, which the daemon
refuses too) falls back to the defaults. The settings used and their origin are printed on stderr
(the JSON on stdout keeps its schema), including a note when `sensor_preference` is not recognized
(the daemon ignores it). Tests: `camera_config_tests::*`. `scripts/install.sh` runs the command
through `scripts/camera_report.sh` at the end of a live install (informational, bounded, never
fatal; `Docs/PACKAGING_AND_PROVISIONING.md` §3.2).

### Shared `daemon.toml` Camera Reader (`daemon_config.rs`, GitHub #289)

`soos-admin camera list`, `soos-enroll` and `soos-gui` (direct mode) read `[pipeline]
camera_device` and `[pipeline] sensor_preference` through one implementation,
`soos_camera_v4l::daemon_config::read_daemon_camera_config(path)` (ADR 2026-10-01 "One Shared
`daemon.toml` Camera Reader"). It lives in this crate because all three clients already depend on
it, it owns the vocabulary (`parse_sensor_preference`, `is_auto_camera_device`), and it pulls in
neither Tokio nor ONNX Runtime (only `toml`, already locked by `soos-daemon`).
`soos-daemon` itself loads the whole file through the same open and bound,
`soos_camera_v4l::daemon_config::read_daemon_config_text(path)` (GitHub #315), so the daemon and
its clients share one reader (`Docs/DAEMON.md` §1).

- **Pin with `O_PATH`, check the handle, then reopen it (GitHub #291).** The path is first opened
  with `O_PATH | O_CLOEXEC` (`OpenOptionsExt::custom_flags`): the name is resolved and the inode
  pinned, but no driver `open` runs and nothing can block. `fstat` on that handle must report a
  regular file of at most `MAX_DAEMON_CONFIG_BYTES`; only then is the pinned inode reopened for
  reading through `/proc/self/fd/<n>` with `O_RDONLY | O_NONBLOCK | O_CLOEXEC`, and the reopened
  handle must have the same device and inode numbers and still be a regular file. The read is
  bounded by `MAX_DAEMON_CONFIG_BYTES` (checked from `fstat` and again on the bytes read). A FIFO
  or a character device swapped in place of the file is refused at once (`NotARegularFile`)
  without being opened, so its driver's `open` side effects (controlling terminal, camera power-up,
  tape rewind) never happen. When `/proc` is not mounted, or the reopen fails for any other
  reason, the file is `Unreadable` (never `NotFound`): the callers apply the defaults with a note.
  There is no path-based `metadata()` before the open, so nothing can be swapped between check and
  use.
- **Symbolic links are followed**, exactly like `soos-daemon` follows them, so the clients resolve
  the camera from the very file the daemon reads when `/etc` is symlink-managed (stow, NixOS,
  ostree): otherwise `soos-enroll` could enroll with a different camera than the one the daemon
  authenticates with. A link to a FIFO or a device node still ends at the `fstat` check
  (`NotARegularFile`, promptly); a dangling link is `NotFound`.
- **File-level failures** (`DaemonConfigError`: `NotFound`, `NotARegularFile`, `Unreadable`, `TooLarge`, `Malformed` for a TOML / UTF-8 error or a `[pipeline]` that is not a
  table) are returned to the caller, which uses the soos-daemon defaults (auto-detection,
  `prefer_ir`) and prints a note.
- **A key of the wrong type** (`camera_device = 5`, `sensor_preference = [..]`) falls back to its
  own default and is listed in `DaemonCameraConfig::mistyped_keys`; the other key still applies.
  `DaemonCameraConfig::warnings()` names the key, never its value (the same holds for an
  unrecognized `sensor_preference` string). The configuration path in a note goes through the
  same sanitizer as the `soos-admin` note (`diagnostics::sanitize_display_text`: control
  characters and bidirectional overrides become `?`). `soos-enroll` prints the notes on stderr
  (`[WARN] camera settings: <path>: ...`); `soos-gui` logs them with `tracing::warn!`
  (`soos_enrollment_cli::service::resolve_camera_device_from_config_reported`).
- **`soos-admin camera list` mirrors the daemon** (matrix CVF3): a mistyped camera key is reported
  as `Malformed` and the defaults are shown, because soos-daemon refuses to start with such a
  file and the diagnostic must say the configuration is broken. `soos-enroll` and `soos-gui`
  degrade per key instead, so they keep working with the rest of the configuration.

Tests: `daemon_config_reader_tests::*` (this crate), `camera_config_shared_reader_tests::*`
(admin), `daemon_config_shared_reader_tests::*` (enrollment), invariant
`tests/invariants/src/diagnostics_parity_contract.rs` (matrix DGP4–DGP7).

### Virtual and Output-Capable Nodes (`sensor.rs`, GitHub #307, CAM-NEW-3)

A v4l2loopback node streaming `GREY` is classified `Infrared` and would win under `PreferIr`,
or be adopted on re-resolution after the real camera disappeared: any local process able to
write to the loopback could then inject frames. `virtual_node_rejection(driver, device_caps)`
refuses, in this order:

| Reason (`VirtualNodeRejection`) | Rule | `soos-admin camera list` status |
|---|---|---|
| `MemToMem` | `device_caps & V4L2_MEM_TO_MEM_CAPS` (`VIDEO_M2M`, `VIDEO_M2M_MPLANE`) | `rejected_mem_to_mem` |
| `OutputCapable` | `device_caps & V4L2_OUTPUT_CAPABLE_CAPS` (`VIDEO_OUTPUT`, `VBI_OUTPUT`, `SLICED_VBI_OUTPUT`, `VIDEO_OUTPUT_OVERLAY`, `VIDEO_OUTPUT_MPLANE`, `SDR_OUTPUT`, `META_OUTPUT`) | `rejected_output_capable` |
| `VirtualDriver` | `driver` (trimmed, case-insensitive) in `VIRTUAL_CAPTURE_DRIVERS` = `v4l2 loopback`, `v4l2loopback`, `akvcam`, `vivid`, `vimc` (v4l2loopback with `exclusive_caps=1` hides its output bit) | `rejected_virtual_driver` |

- `V4lNodeCapabilities` carries `driver` and `device_caps`; `enumerate_capture_devices_with` drops
  rejected nodes (debug log with the node and the reason), so auto-selection and re-resolution
  never see them. The diagnostics apply the same rule and report the reason.
- The capture supervisor checks every node it opens, an explicit `camera_device` included: a
  rejected node fails with `CameraError::VirtualDevice { path, reason }` (`UnsupportedDevice`
  kind, retried with backoff, re-resolution consulted) unless `CameraConfig::allow_virtual_device`
  is set. The opt-in is `[pipeline] allow_virtual_camera = true` in `/etc/soos/daemon.toml`
  (boolean, `false` when absent or mistyped), read by the shared reader
  (`DaemonCameraConfig::allow_virtual_camera`) and honoured by `soos-gui` direct mode and
  `soos-enroll` (`CameraDeviceChoice::allow_virtual_camera`, same read as the device
  resolution); `soos-daemon` reads it in its own typed loader (`[pipeline] allow_virtual_camera`
  → `CameraConfig::allow_virtual_device`, a startup warning when `true`, a non-boolean value is
  a startup error; GitHub #318). With it the supervisor logs a warning and streams. ADR 2026-10-02 "Virtual V4L2 Nodes Are Never Biometric
  Cameras".
- Tests: `gcv_review_tests::*` (rule, enumeration, diagnostics, opt-in),
  `supervisor_tests::test_gcv_explicit_loopback_node_is_refused_without_opt_in`,
  `supervisor_tests::test_gcv_output_capable_node_is_refused`,
  `supervisor_tests::test_gcv_virtual_node_streams_with_explicit_opt_in`.

### NUL Bytes in Device Paths (`v4l_guard.rs`, GitHub #314, CAM-NEW-4)

`v4l` 0.14 `Device::with_path` unwraps `CString::new`, so a `camera_device` holding a NUL byte
used to panic the probe or the capture supervisor (camera `Dead` until restart). Every node is now
opened through `v4l_guard::open_device_guarded`: a NUL byte is `ErrorKind::InvalidInput`, the call
runs inside the panic guard, and the returned `GuardedDevice` closes the descriptor through the
guard (`Drop for v4l::device::Handle` unwraps `close(2)`). The shared `daemon.toml` reader ignores
such a `camera_device` like a mistyped key (listed in `mistyped_keys`, auto-detection applies);
the `soos-daemon` loader refuses it at load time with a configuration error (GitHub #318).
The capture supervisor opens through `V4lBackend::open_device` (same NUL check, call inside the
guard) and closes through `DropGuarded`. The invariant
`tests/invariants/src/gcv_review_contract.rs` forbids any other `Device::with_path` /
`Device::new` in the crate.

### `v4l` 0.14 Panic Guard (`v4l_guard.rs`, GitHub #287)

`v4l` 0.14 converts kernel structures with `unwrap`/`expect`: `Capabilities::from` unwraps
`str::from_utf8` on the driver, card and bus strings, the `VIDIOC_ENUM_FMT` description is
unwrapped the same way, and `Format::from` expects known field-order and colour-space values. A
USB device chooses its own product string, so a non-UTF-8 card name panics inside the crate.
`guard_v4l_call` runs one call under `catch_unwind` and returns `io::Error` (`ErrorKind::Other`,
`V4L_PANIC_MESSAGE`; the panic payload is dropped because it may quote device bytes). Every
`VIDIOC_QUERYCAP`, `VIDIOC_ENUM_FMT` and `VIDIOC_S_FMT` of the crate goes through
`query_caps_guarded`, `enum_formats_guarded` and `set_format_guarded`:

- daemon enumeration (`SystemV4lNodeProbe`, frame-size hints): the node is skipped like a node
  whose ioctls fail;
- `soos-admin` diagnostics (`SystemV4lDeviceProbe`): `probe_failed: io_error` (the whole probe also
  keeps its outer guard);
- capture open path (`open_and_stream`): `CameraError::QueryCapabilities` or `SetFormat`
  (`UnsupportedDevice`), so the supervisor backs off and retries instead of the supervisor panic
  that marks the camera `Dead` until the daemon restarts.

Stream creation and teardown are guarded as well (GitHub #289): `mmap_stream_guarded` wraps
`Stream::with_buffers` (a half-built buffer arena is released inside `v4l`, which panics when
`munmap` or `VIDIOC_REQBUFS(0)` fails), and `open_and_stream` drops the capture source with
`guarded_v4l_drop` (`Drop for mmap::Stream` panics on a failing `VIDIOC_STREAMOFF` other than
`ENODEV`) before the device handle closes. A teardown panic after an idle suspend becomes
`CameraError::StreamTeardown` (`CameraErrorKind::Io`): the supervisor backs off and reopens
(`Recovering`, not `Dead`); after a shutdown it is logged and the shutdown proceeds; after a
streaming error that error is kept. Frames are withdrawn on every one of these paths, so
authentication stays fail-closed. Any other panic of a streaming session is still caught by the
supervisor's own `catch_unwind` (camera `Dead`, fail-closed).

**Known upstream limitation: double teardown panic aborts (GitHub #291, #293).** One teardown
failure cannot be guarded from this crate:

- *Condition* (`v4l` 0.14.0, `src/io/mmap/stream.rs` and `src/io/mmap/arena.rs`): while a
  capture stream is dropped, `Drop for Stream` gets an error other than `ENODEV` from
  `VIDIOC_STREAMOFF` and panics; Rust then still drops the stream's `Arena` field during that
  unwind, and `Drop for Arena` also gets an error other than `ENODEV` from `munmap` or
  `VIDIOC_REQBUFS(0)` and panics a second time. Both ioctls must fail on a device that still
  answers (an unplugged device returns `ENODEV`, which both drops ignore). A single failure of
  either drop is caught by `guarded_v4l_drop` / `mmap_stream_guarded` as described above.
- *Effect*: a panic while panicking always aborts the process (`SIGABRT`), whatever the panic
  strategy; no `catch_unwind` can stop it. In `soos-daemon` this is fail-closed for
  authentication: the socket goes away, every pending and new `pam_soos.so` request ends in
  `PAM_IGNORE` (the next PAM module, usually the password, decides), never `PAM_SUCCESS`, and
  systemd restarts the daemon (`Restart=on-failure`, `RestartSec=2`, bounded by
  `StartLimitBurst=5` in 320 s, `packaging/soos-daemon.service`). An evidence or template write
  under way at that moment leaves at most a temporary file, removed by the first startup sweep
that finds it at least `TEMP_SWEEP_MIN_AGE` (60 s) old. In
  `soos-enroll`, `soos-gui` and `soos-admin` the command aborts; nothing partial is stored
  because every store write is an atomic rename.
- *Why it stays*: only `v4l` can provide a fallible teardown (a `stop` / `release` returning the
  error instead of panicking in `Drop`). Leaking the stream (`ManuallyDrop` / `mem::forget`,
  which leaks the buffer mappings and the handle reference on every failure) and forking or
  patching `v4l` (supply-chain cost) were both rejected (ADR 2026-10-01 "By-Id Alias Lookup for
  Plain Capture Nodes; Silent, Guarded v4l Teardown", restated by ADR 2026-10-01 "Evidence Sweep
  Lists Partitions Through Their Descriptor; v4l Double Teardown Panic Left Upstream"). Revisit
  when a `v4l` release offers a fallible teardown.

Panic hook: a panic the guard catches never reaches the process panic hook. The first guarded
call installs once (`install_v4l_panic_hook_filter`, idempotent, public) a wrapper hook that is
silent while the current thread is inside a guarded call (a thread-local depth counter, so
nesting works and other threads are unaffected) and forwards every other panic to the hook
installed before it (the daemon's `tracing` hook, Rust's default hook in the CLIs). The wrapper is
never swapped per call nor removed; a host hook installed later replaces it, which only restores
the report. Such a host calls `install_v4l_panic_hook_filter()` right after its own `set_hook`
(GitHub #291): when the current hook is not the live filter, it is wrapped again (it keeps
reporting every other panic); when it already is, it is put back unchanged, so repeated calls never
stack filters (`v4l_panic_hook_filter_installations()` counts the wraps). The live filter is
recognized by the heap address of its closure, compared only while a liveness token owned by that
closure is alive, so a later allocation at the same address is never mistaken for it.
`soos-daemon` installs its `tracing` hook at start-up and calls `install_v4l_panic_hook_filter()`
right after, before the camera is opened; `soos-admin`, `soos-enroll` and `soos-gui` install no
hook of their own.

The invariants `tests/invariants/src/camera_vision_followups_contract.rs` and
`tests/invariants/src/camera_alias_guard_contract.rs` forbid direct calls elsewhere in the
crate. Tests: `v4l_panic_guard_tests::*` (injected panic and the real non-UTF-8
`Capabilities::from` panic), `v4l_panic_hook_filter_tests::*` (silent guarded panics, reported
unguarded panics on any thread), `v4l_panic_hook_reinstall_tests::*` (re-installation on top of
a later host hook, no double wrapping) and `v4l_teardown_guard_tests::*`.

---

## IR Sensors and Emitter Requirements (GitHub #169, #378, #1002)

On an IR sensor the capture is usable only if the near-infrared (typically 850 or 940 nm) emitter
is lit while frames are captured. With `[camera.ir_emitter] mode = "auto"`, `soos-daemon` and
`soos-enroll` light it while they stream (see "Driving the lamp" below). By default (`"off"`, or no
section) soos writes nothing to the camera.

- **Emitter must be active during capture.** Many UVC IR cameras only enable their emitter through
  a UVC extension-unit control that the stock `uvcvideo` driver does not set. Find it with
  `soos-admin camera ir-emitter probe`, save it with `configure`, then check in the desktop app
  that the face is visibly lit in the dark. (`soos-admin camera ir-emitter` reimplements in Rust
  the probing idea of the community tool `linux-enable-ir-emitter`, MIT, without copying code.)
- **Unlit crops are rejected, never accepted.** Without IR illumination the PAD crop is dark or
  flat; the IR gate of `soos-vision` rejects it (`IrLivenessGateFailed`: `Underexposed`,
  `LowContrast` or `LowTexture`) and the daemon treats it as a spoof capture, so the request ends
  in `Deny` / `PadFailed` and PAM falls back to the password. A missing emitter therefore degrades
  availability, not security.
- **Strobing emitters.** Emitters that light only alternate frames can produce unlit captures in
  which a face is still detected; such a capture vetoes the whole request (fail-closed). When soos
  drives the lamp it does not publish the unlit frames. When something else lights a strobing
  lamp, they are published and judged: configure the control in soos instead, or select the RGB
  sensor (`sensor_preference = "rgb"` in the daemon `[pipeline]` section). The strobe classifier
  below is the first step to turn this into a liveness signal.
- **Liveness on IR is uncalibrated.** MiniFASNetV2 is RGB-trained; on Grey frames the pipeline
  applies a stricter, conservative threshold (`DEFAULT_IR_PAD_THRESHOLD = 0.95`) whose value is not
  derived from measurements. Calibration on captured IR frames, or running PAD on the RGB sibling
  sensor / an IR-trained model, is a hardware follow-up (GitHub #172 / PAD-06).

### Extension-unit control (`uvc_xu`, `ir_emitter`, `ir_emitter_config`)

- `uvc_xu::XuControl` is the request seam; `UvcXuDevice` sends `UVCIOC_CTRL_QUERY`
  (`_IOWR('u', 0x21, struct uvc_xu_control_query)`, `0xC010_7521` on 64-bit) to an open V4L2
  node. It is the **only `unsafe` block** added by this work: the descriptor is owned for the
  call, the `#[repr(C)]` struct mirrors the kernel ABI (layout asserted by a unit test), the data
  pointer covers exactly the request size (1..=64 bytes, `GET_LEN` 2, `GET_INFO` 1, checked
  first) and the kernel keeps no pointer. `UvcXuDevice::open` refuses anything but a V4L2
  character device before `open(2)` and re-checks the opened descriptor.
- `XuReadOnly` refuses `SET_CUR` without forwarding it; `probe_xu_controls` scans units
  `1..=PROBE_MAX_UNIT_ID` (32) × selectors `1..=PROBE_MAX_SELECTOR` (32) with `GET_LEN`,
  `GET_INFO` and `GET_CUR` only, at most `MAX_PROBE_QUERIES` (4096) requests; `ENOENT`/`EINVAL`
  skip a selector, `Busy`/`Io` skip it and count (the scan aborts after
  `MAX_PROBE_CONTROL_ERRORS` = 16, so a pathological device that times out every request at the
  uvcvideo control timeout of about 5 s bounds the probe to about 80 s), `PermissionDenied` and
  `Gone` abort at once.
- `ir_emitter::IrEmitter` (`capability`, `set(On|Off)`, `get`, `commanded`) is implemented by
  `UvcXuEmitter`, which checks `GET_INFO`/`GET_LEN` and reads the original value when opened and
  writes it back on `restore()` and on drop (a failed write keeps it dirty, so the restore is
  still attempted; a failed restore says to replug the camera or reboot).
- `ir_emitter_config` parses `[camera.ir_emitter]` fail-closed (see `Docs/DAEMON.md`) and reads
  the USB id of a node from the canonical sysfs parent of `video<N>/device` (bounded reads).
- With the `mock-camera` feature: `ir_mock::MockXuControl` (request spy, fault injection),
  `MockIrEmitter` with `MockEmitterBehavior` (`Controllable`, `NativeAlternating`, `Steady`,
  `Absent`), `synthetic_ir_frame`, `MockCameraManager::new_ir` (Grey frames stamped `Infrared`
  whose luma follows the mock emitter) and `MockCameraManager::step_frame` (one frame now, even
  while frozen).

### Driving the lamp (`ir_lamp`, GitHub #1002)

- `CameraConfig::ir_emitter` holds the control to drive (`IrEmitterSettings::active_descriptor`,
  `Some` only with `mode = "auto"`). Just before each stream the supervisor opens the control and
  calls `ir_lamp::light`: `on` is written and read back. The guard it returns writes the original
  value back once the stream is torn down: standby, shutdown, stream error or panic.
- Nothing is written unless the node is `Infrared`, driven by `uvcvideo`, streaming 8-bit `Grey`,
  has the configured USB id, and the control was opened on the device number of the stream.
- A failure is one `warn` line and a stream without the lamp, never a `CameraError`. A dark face is
  then refused by the IR gate, as without the setting.
- Modules of the Microsoft face authentication control light **one frame in two**. While the lamp
  is driven, `UnlitFilter` compares the mean luma of every buffer with the three before it; one
  that is `UNLIT_LUMA_GAP` (3 levels) or more below the brightest is not published, nor is the
  first buffer of a stream. A 30 fps module then publishes about 15 frames per second. Where the
  lamp changes the mean by less than 3 levels (daylight, a distant face), every frame is
  published.
- At most 3 frames are withheld in a row, and a frame 3 levels brighter than the one just before
  it is always published, so a slow fade never starves the stream.
- A withheld frame is never judged, so it cannot veto a request either. The published frames pass
  the same IR gate, PAD, thresholds and consensus, and this is not liveness evidence.
- At about 15 frames per second, `presence_intent = "double_blink"` has little margin: one lit
  frame lost, or skipped because judging the one before took longer than 67 ms, exceeds its 100 ms
  limit and rejects the burst (fail closed).
- The requests run on the capture thread: a module that stops answering delays the shutdown by the
  `uvcvideo` control timeout.
- `SIGKILL` or a power cut may leave the control on. soos then takes that value for the original one
  until the camera is replugged or the host restarts; the lamp lights only while a program streams
  from the camera.
- Not covered: the direct camera mode of the desktop app while `soos-daemon` is stopped, and 16-bit
  greyscale modules.

Example, from the first module measured (`3277:0018`, Microsoft control: unit 4, selector 6, one
entry for interface 3, mode 1 = off, 2 = alternating):

```bash
sudo soos-admin camera ir-emitter configure /dev/video2 --unit 4 --selector 6 \
  --on 010302000000000000 --off 010301000000000000 --mode auto --test-on-device
sudo systemctl restart soos-daemon
```

### Strobe classification (`strobe`)

`classify_strobe` turns 8 to 64 `LumaSample`s (frame mean luma, sequence number, commanded
state) into `Controllable` (commanded states followed, `min(on) − max(off) >= 12`),
`NativeAlternating` (sequence parity separates lit and unlit frames by at least 12),
`Absent` (every sample below 20) or `Steady` (spread below 12); anything else fails closed. A
commanded pattern that is a function of `sequence % p` for `p` in 2..=4 is refused as
`AmbiguousPattern`, because a natively strobing module would satisfy it too. `StrobeMonitor`
classifies consecutive blocks; a change of class (or a failed block) is sticky and
`StrobeStatus::vetoes_allow()` is true for everything but `Stable`. The thresholds are provisional
and uncalibrated (hardware row IRA25).

### `soos-admin camera ir-emitter`

- `soos-admin camera ir-emitter probe <DEVICE> [--unit N] [--config PATH] [--json]`: root only,
  Infrared `uvcvideo` capture nodes only; read-only scan of the controls, with the USB id of the
  node and whether the configured `[camera.ir_emitter]` matches it.
- `soos-admin camera ir-emitter configure <DEVICE> --unit U --selector S --on HEX --off HEX
  [--mode off|auto] [--config PATH] [--dry-run] [--test-on-device]`: checks the control
  read-only (`GET_INFO`, `GET_LEN` equal to the payload length) and writes the managed block of
  the daemon configuration atomically (no-follow bounded read, fresh temporary file, mode at most
  0644, identity re-check before the rename; a section defined outside the managed block is
  refused). `--mode` defaults to `off`; `--mode auto` is accepted only after a successful
  `--test-on-device` in the same run. `--test-on-device` is the only device write: with SIGINT,
  SIGTERM, SIGHUP, SIGQUIT and SIGTSTP blocked, it writes `on`, reads it back, writes `off`, reads
  it back and restores the original value on every path (at most `MAX_DEVICE_TEST_QUERIES` = 11
  requests including the pre-checks and the drop-time restore retry, enforced with `XuBudget`;
  the opened descriptor must have the device number of the classified Infrared node). SIGKILL and
  SIGSTOP cannot be blocked: a killed run may leave the control in its last written state
  (replug the camera or reboot). It does not capture frames, so it proves that the control
  accepts the payloads, not that the emitter lights; check that visually.
- No known-device database is shipped yet: no entry could be verified on IR hardware (assumed
  owner decision AD-1 of `AI/architect_spec_ir_emitter_control.md`).

## Verification Matrix Mapping

| Matrix ID | Criterion | Verification Method | Status |
|---|---|---|---|
| **C1** | `mock-camera` feature provides functional `MockCameraManager` | `mock_camera_tests::test_mock_camera_generates_frames_and_readiness` | Validated |
| **C2** | Fresh frame available in < 5ms via `ArcSwap` | `bench_latency_tests::test_arcswap_frame_retrieval_latency_under_5ms` | Validated |
| **C3** | Handles `ENODEV`, `EIO`, `EBUSY` without panic | `error_recovery_tests::test_error_recovery_enodev_without_panic` | Validated |
| **C4** | Hardware selection by `/dev/v4l/by-id/` rather than index | `config_hardware_tests::test_config_by_id_path_selection` | Validated |
| **C5** | Drops the first `warmup_frames` frames after startup for auto-exposure (20 in `CameraConfig::default()`; a daemon.toml `[pipeline]` section without the key sets 0, matrix CLP2) | `warmup_tests::test_warmup_frames_discard_before_ready`, `mock_warmup_activity_tests::test_notify_activity_during_warmup_never_publishes_ready` | Validated |
| **C6** | Priority format negotiation (`RGB24 -> YUYV -> NV12 -> MJPEG -> Grey`) | `format_negotiation_tests::test_format_negotiation_prefers_rgb24` | Validated |
| **C7** | Graceful hot-unplug recovery on `ENODEV` | `hotunplug_tests::test_camera_hotunplug_recovery` | Validated |
| **C8** | Dual-sensor discrimination (RGB vs IR preference) | `dual_sensor_tests::test_dual_sensor_prefers_rgb` | Validated |
| **CSR1–CSR2** | Single shared camera resolver (GitHub #152) | `resolver_tests::*` | Verified |
| **CCP1–CCP4** | Ordered sensor scorer and deep-greyscale IR formats (GitHub #195) | `sensor_hint_classification_tests::*` | Verified |
| **CSR5** | `EBUSY`/`ENODEV` from capture ioctls classified (GitHub #150) | `error_recovery_tests::test_set_format_ebusy_maps_to_device_busy` | Verified |
| **CSH1–CSH4** | Re-resolution after `ENODEV`, bounded pacing, no silent substitution, by-id addressing | `supervision_tests::test_supervisor_reresolves_device_after_enodev` (and siblings) | ✅ Verified |
| **CSH5–CSH6** | Truthful `CameraHealth`, standby vs failure, panic → `Dead` | `supervision_tests::test_supervisor_panic_marks_camera_dead` (and siblings) | ✅ Verified |
| **GRE5** | `CameraError::kind()` classification and `CameraManager::status()` reporting | `camera_status_tests::*` | ✅ Verified |
| **CHT1–CHT3** | Hermetic enumeration: capture-only, non-empty formats, numeric order, bounded scan, IR alias or `/dev/videoN` (GitHub #198) | `enumeration_tests::test_enumerate_filters_empty_format_nodes` (and siblings) | ✅ Verified |
| **CDX1–CDX6** | Explained classification and selection, shared by-id stems, metadata-only diagnostics with fixture probe (GitHub #256, #195, #198) | `camera_diagnostics_tests::*` | ✅ Verified |
| **CDX7–CDX10** | `soos-admin camera list\|probe` arguments, snapshots, exit status, sanitizing, metadata-only invariant (GitHub #256) | `camera_command_tests::*`, `tests/invariants/src/camera_diagnostics_contract.rs` | ✅ Verified |
| **CVF1–CVF3** | `camera list` reads `camera_device` / `sensor_preference` of `daemon.toml`, flags override, bounded read and fallback with a note (GitHub #287) | `camera_config_tests::*` | ✅ Verified |
| **DGP4–DGP7** | One shared `daemon.toml` reader: open-then-`fstat`, no FIFO hang, symbolic links followed like the daemon, per-key fallback for a wrongly typed key (GitHub #289) | `daemon_config_reader_tests::*` | ✅ Verified |
| **CVF4** | `v4l` 0.14 panics become probe / open errors (GitHub #287) | `v4l_panic_guard_tests::*` | ✅ Verified |
| **CVF5** | The supervisor keeps the shared by-id IR token, never downgrading Infrared (GitHub #287) | `supervisor_classification_tests::*` | ✅ Verified |
| **CAG1–CAG2** | A plain `/dev/videoN` capture path takes its by-id alias name, bounded, never downgrading Infrared (GitHub #289) | `supervisor_alias_hint_tests::*` | ✅ Verified |
| **CAG3** | Panics caught by the `v4l` guard stay out of the process panic hook; other panics still reach it (GitHub #289) | `v4l_panic_hook_filter_tests::*` | ✅ Verified |
| **CAG4** | Stream creation / teardown panics become recoverable errors (GitHub #289) | `v4l_teardown_guard_tests::*` | ✅ Verified |
| **GCV4–GCV6** | Virtual / output-capable / M2M nodes never auto-selected, reported rejected with a reason, explicit device refused unless `allow_virtual_camera` (GitHub #307) | `gcv_review_tests::test_gcv_loopback_grey_node_is_not_enumerated_and_uvc_is_chosen`, `supervisor_tests::test_gcv_explicit_loopback_node_is_refused_without_opt_in` (and siblings) | ✅ Verified |
| **GCV14** | NUL byte in a device path is an error, never a `v4l` panic (GitHub #314) | `gcv_review_tests::test_gcv_nul_byte_device_path_never_panics`, `gcv_review_tests::test_gcv_nul_byte_camera_device_is_refused_at_config_load` | ✅ Verified |
| **ILP1–ILP8** | Infrared lamp lit while the matching camera streams, original value restored, unlit frames not published (GitHub #1002) | `ir_lamp_tests::*`, `supervisor_tests::test_ilp6_lamp_is_on_for_the_stream_and_only_lit_frames_are_published` (and siblings) | ✅ Verified |
| **IRA1–IRA24** | UVC XU emitter control, `[camera.ir_emitter]`, strobe classification, mocks, `soos-admin camera ir-emitter` (GitHub #378) | `ir_emitter_config_tests::*`, `uvc_xu_tests::*`, `ir_emitter_tests::*`, `strobe_classification_tests::*`, `ir_mock_camera_tests::*` | ✅ Verified |
| **CCB1–CCB15** | Hermetic supervisor state machine through the capture-backend seam: backoff, busy, sensor stamps, `Starved`, `ENODEV` re-resolution, idle suspend, teardown panic, shutdown; bounded frame-size and format enumeration (GitHub #198) | `supervisor_tests::*`, `v4l_guard::test_ccb_endless_enumeration_is_truncated_at_the_bound` (and siblings) | ✅ Verified |
