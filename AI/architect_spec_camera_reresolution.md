# Architect Spec: Fail Safe After a Camera Re-Resolution at Runtime

Security review 2026-11-10, remediation batch 14 (GitHub #491, tracking #477), branch
`fix/camera-reresolution`. No backlog id: the branch is not registered in
`scripts/sync_issue.py`; the commit carries `Refs` lines for the finding issues.

Attack chain defused (documented out of scope, conditional): CH-LOCAL-04, a hostile USB camera
hot-swapped at a locked PC feeds injected owner video to presence. The cheapest breaking fix
named by the review is applied: face authentication is suspended after a camera change at
runtime until the next unlock or login that does not use the face.

## 1. Findings and Scope

| Finding | Issue | Severity | Decision |
|---|---|---|---|
| CAMV-01 | #502 | LOW | Fix the runtime part: the sensor type of the first accepted node is pinned for the daemon lifetime; re-resolution never falls back to another sensor type; a device change suspends face authentication and presence until a non-face unlock or login, logged at `warn`. Strict IR mode (sensor type bound to the template, IRA28) stays with #353. |
| G301-01 | #537 | LOW | Fix the control part: the image controls that drive exposure are pinned to their values at the first accepted open and verified (and restored) at every reopen; a mismatch that cannot be restored refuses to stream. Emitter read-back stays with #353 (the daemon never drives the emitter). |
| VPAD-03 | #633 | LOW | Fix: a YUYV, NV12 or MJPEG frame from a node classified `Rgb`/`Unknown` whose content is achromatic takes the IR PAD policy (IR gate, stricter threshold). |
| G302-01 | #538 | INFO | Accepted residual, documented: USB descriptor strings are never an identity. The cheap port pin (`bus_info` change on a reopen of the same path counts as a camera change) is added; a cloned gadget in the same port is the residual. |

Out of scope (do not over-reach): hostile USB hot-swap in the same port (CH-LOCAL-04 residual),
a gadget present at boot (start-up selection, `plan_camera_device` unchanged), strict IR mode
and active-IR challenge (#353), alerts or Web Push of a camera change, `uaccess` removal by udev.

## 2. Blast Radius

| Crate | Module | Change |
|---|---|---|
| `soos-camera-v4l` | `image_controls.rs` (new, adapter) | Pinned control ids, snapshot, comparison, `VIDIOC_QUERYCTRL` / `VIDIOC_G_CTRL` / `VIDIOC_S_CTRL` |
| `soos-camera-v4l` | `v4l_impl.rs` | Supervisor identity pin (sensor type, `bus_info`, controls), identity change counter, `resolve_for` |
| `soos-camera-v4l` | `manager.rs` | `CameraManager::identity_changes` (default `0`) |
| `soos-camera-v4l` | `resolver.rs` | `resolve_camera_device_matching` (no fallback) |
| `soos-camera-v4l` | `error.rs`, `status.rs` | `SensorMismatch`, `ControlsTampered` |
| `soos-daemon` | `camera_trust.rs` (new) | `CameraTrust`, re-arm monitor |
| `soos-daemon` | `pipeline.rs` | `AutoCameraResolver` |
| `soos-daemon` | `dispatcher.rs` | `with_camera_trust`, trust check before the reservation, epoch re-check after `Allow` |
| `soos-daemon` | `presence/worker.rs` | `with_camera_trust`, `SkipReason::CameraTrustSuspended`, `ScanOutcome::CameraChanged` |
| `soos-daemon` | `main.rs` | Spawn the re-arm monitor |
| `soos-vision` | `ir_liveness.rs`, `pipeline.rs` | Content-based PAD modality |

Consumers of changed public items: `CameraManager` implementors (camera-v4l, daemon tests, gui,
enrollment-cli) keep compiling through the default method; `PipelineComponents` is unchanged;
`camera_device_resolver(&CameraConfig)` keeps its
signature and returns the new resolver behind the same trait object; `NodeCapabilities` is
private (the hermetic supervisor fake gains a `bus_info` field, setup only).

## 3. Camera Crate

### 3.1 Supervisor identity pin (#502, #538)

```rust
/// What the supervisor pinned at its first accepted open (private).
struct NodeIdentity {
    /// Classification of the first accepted node; every later open must classify identically.
    sensor_type: SensorType,
    /// `v4l2_capability.bus_info` of the node last accepted (`None` until recorded).
    bus_info: Option<String>,
    /// Pinned image controls of the node last accepted (`None` until recorded).
    controls: Option<ImageControlSnapshot>,
}
```

- `supervise` holds `Option<NodeIdentity>` for its lifetime; `open_and_stream` takes
  `&mut Option<NodeIdentity>`.
- First accepted open (all checks below pass): the identity is recorded (sensor type, bus info,
  controls) before `start_stream`.
- Later opens: `plan.sensor_type != identity.sensor_type` returns
  `CameraError::SensorMismatch { path, expected, found }` before `VIDIOC_S_FMT`; the camera stays
  not ready (password fallback). `warrants_reresolution` includes `SensorMismatch`.
- `bus_info`: a non-empty `bus_info` different from the recorded one on a reopen means another
  device answers the same path (alias reused): `identity_changes += 1`, `warn`, the recorded bus
  info is replaced and the control baseline is reset (new device). Empty strings never compare.
- Re-resolution: the supervisor calls `resolver.resolve_for(identity.map(|i| i.sensor_type))`.
  When the returned path differs from the active one: if an identity exists,
  `identity_changes += 1` and a `warn` line says face authentication is suspended; the bus info
  and control baseline are reset (the sensor type pin stays). Without an identity (nothing
  accepted yet: boot race, sentinel) the switch is the first adoption, logged at `info`, not
  counted.

```rust
pub trait DevicePathResolver: Send + Sync {
    fn resolve(&self) -> Option<PathBuf>;
    /// Path to use when the supervisor pinned `pinned` (None: nothing accepted yet).
    /// Default: `self.resolve()` (the open-time check still refuses another sensor type).
    fn resolve_for(&self, pinned: Option<SensorType>) -> Option<PathBuf> { self.resolve() }
}
```

- `SupervisorShared::identity_changes: Arc<AtomicU64>` (saturating increments);
  `V4lCameraManager` implements `CameraManager::identity_changes()` with an `Acquire` load.

```rust
// manager.rs
/// Number of times the device behind this manager changed at runtime (re-resolution to another
/// path after a node was accepted, or another device on the same path). Monotonic; 0 when the
/// manager cannot tell (mock, remote sources). Never decreases.
fn identity_changes(&self) -> u64 { 0 }
```

### 3.2 Matching resolution (#502)

```rust
// resolver.rs
/// Auto resolution restricted to `pinned`: the first enumerated capture node classified
/// `pinned` (same classification as `explain_camera_resolution`), addressed by its by-id alias
/// when one exists. Never falls back to another sensor type, the `Unknown` class or the first
/// node; `None` when no such node exists.
pub fn resolve_camera_device_matching(
    preference: SensorPreference,
    pinned: SensorType,
    enumerator: &dyn CameraEnumerator,
) -> Option<PathBuf>
```

`preference` is accepted for symmetry and logging only (the pin decides).

### 3.3 Image control pin (#537)

New module `image_controls.rs` (adapter; the only `unsafe` is the three ioctls, each with a
`// SAFETY:` comment; layouts asserted by unit tests).

| Constant | Value |
|---|---|
| `V4L2_CID_BRIGHTNESS` | `0x0098_0900` |
| `V4L2_CID_CONTRAST` | `0x0098_0901` |
| `V4L2_CID_SATURATION` | `0x0098_0902` |
| `V4L2_CID_AUTOGAIN` | `0x0098_0912` |
| `V4L2_CID_GAIN` | `0x0098_0913` |
| `V4L2_CID_BACKLIGHT_COMPENSATION` | `0x0098_091c` |
| `V4L2_CID_EXPOSURE_AUTO` | `0x009a_0901` |
| `V4L2_CID_EXPOSURE_ABSOLUTE` | `0x009a_0902` |
| `V4L2_CID_EXPOSURE_AUTO_PRIORITY` | `0x009a_0903` |
| `PINNED_IMAGE_CONTROLS: [u32; 9]` | auto modes first: `EXPOSURE_AUTO`, `AUTOGAIN`, `EXPOSURE_AUTO_PRIORITY`, `EXPOSURE_ABSOLUTE`, `GAIN`, `BRIGHTNESS`, `CONTRAST`, `SATURATION`, `BACKLIGHT_COMPENSATION` |

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageControlValue { pub id: u32, pub value: i32 }

/// At most `PINNED_IMAGE_CONTROLS.len()` values, ids from that list, no duplicate id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageControlSnapshot { values: Vec<ImageControlValue> }
impl ImageControlSnapshot {
    /// Keeps the first value of each pinned id, in `PINNED_IMAGE_CONTROLS` order; other ids drop.
    pub fn from_values(values: impl IntoIterator<Item = ImageControlValue>) -> Self;
    pub fn values(&self) -> &[ImageControlValue];
    pub fn is_empty(&self) -> bool;
}
/// Baseline values (in pinned order) of every id present in both snapshots with another value.
/// An id missing from either side never counts (unsupported, inactive or unreadable).
pub fn changed_controls(baseline: &ImageControlSnapshot, current: &ImageControlSnapshot)
    -> Vec<ImageControlValue>;
pub const fn control_name(id: u32) -> &'static str;
```

Device seam (`CaptureDevice`, private trait):

```rust
/// Readable, writable, active pinned controls (default: empty snapshot, no verification).
fn read_image_controls(&self) -> ImageControlSnapshot { ImageControlSnapshot::default() }
/// `VIDIOC_S_CTRL` (default: `ErrorKind::Unsupported`).
fn write_image_control(&self, id: u32, value: i32) -> std::io::Result<()>;
```

Production read: per id `VIDIOC_QUERYCTRL`; skipped on any error, on flags `DISABLED`,
`INACTIVE`, `READ_ONLY`, `WRITE_ONLY` or `VOLATILE`, and on a type other than integer (1),
boolean (2), menu (3) or integer menu (9); then `VIDIOC_G_CTRL` (skipped on error). Bound: 9 ids,
18 ioctls.

Open-path rule (after `VIDIOC_S_FMT`, before the stream): no baseline: record the snapshot.
Otherwise `changed_controls(baseline, current)`; empty: continue. Not empty: `warn` (control
names and values only), write each baseline value (errors logged), re-read, compare again; still
changed: `CameraError::ControlsTampered { path }` (kind `Io`, plain backoff, no re-resolution,
camera not ready). Mid-stream changes are not detected (residual; the next reopen restores).

## 4. Daemon

### 4.1 `camera_trust.rs` (new)

```rust
pub const MAX_CAMERA_TRUST_SESSIONS: usize = 64;   // baseline / locked-seen ids
pub const MAX_CAMERA_TRUST_UIDS: usize = 64;       // re-armed UIDs
pub const CAMERA_TRUST_POLL_INTERVAL_MS: u64 = 1000;

pub struct CameraTrust { /* std::sync::Mutex<TrustState>, poison-tolerant */ }
impl CameraTrust {
    pub fn new() -> Self;                                  // not suspended
    /// Folds the camera counter in; `true` exactly when a new suspension starts
    /// (`identity_changes` above the last seen value): re-armed UIDs, baseline and
    /// locked-seen ids are cleared. A lower value is ignored (never re-arms).
    pub fn sync(&self, identity_changes: u64) -> bool;
    pub fn is_suspended(&self) -> bool;                    // a camera change was seen
    /// `sync`, then: not suspended, or `uid` re-armed since the last change.
    pub fn face_allowed(&self, uid: u32, identity_changes: u64) -> bool;
    /// While suspended: the first snapshot after a change is the baseline (every session id,
    /// no re-arm); every snapshot records the ids of locked sessions, bound or not (an
    /// inactive session of fast user switching is locked but not bound); a session re-arms
    /// its UID when it is bound (`check_local_seat_session_of(uid)`) and unlocked, and was
    /// seen locked since the change or is absent from the baseline (a new login). Returns the newly re-armed UIDs. A set over its bound resets
    /// the baseline and the locked-seen ids (fail closed: stays suspended longer); a UID over
    /// `MAX_CAMERA_TRUST_UIDS` is not recorded (stays suspended).
    pub fn observe_sessions(&self, snapshot: &[LogindSessionState]) -> Vec<u32>;
}

/// One monitor step: `sync` (warn once per new suspension); when suspended, `connect` (bounded
/// `DBUS_CONNECT_TIMEOUT_MS`) and `seat_sessions` (bounded `DBUS_CALL_TIMEOUT_MS`), then
/// `observe_sessions` (info line per re-armed UID). No D-Bus traffic while not suspended.
pub async fn rearm_tick<L: PresenceLogind>(logind: &L, trust: &CameraTrust,
    camera: &dyn CameraManager) -> RearmTick;
pub enum RearmTick { Trusted, Suspended { rearmed: Vec<u32> }, LogindUnavailable }
/// Loops `rearm_tick` every `CAMERA_TRUST_POLL_INTERVAL_MS` (plus `reconnect_backoff` after
/// failures) until `shutdown` is `true`.
pub async fn run_rearm_monitor<L: PresenceLogind>(logind: L, trust: Arc<CameraTrust>,
    camera: Arc<dyn CameraManager>, shutdown: watch::Receiver<bool>);
```

Semantics of "next password login": logind reports an unlock or a new login of that account
while its face authentication is suspended. Face cannot produce it, so it was a password or
another non-face PAM factor, a `soos-remote` passkey unlock, or root (`loginctl`). Per UID.

### 4.2 Dispatcher (`Auth`)

Step 8b'' (after the template binding checks, before the attempt reservation and the camera
wake): `epoch = pipe.camera.identity_changes()`; `if self.camera_trust.sync(epoch)` warn once;
`if !face_allowed(uid, epoch)`: throttled `warn` (`log_rejection`), `Unavailable /
CameraUnavailable` (PAM_IGNORE), no attempt, no capture. After a consensus `Allow`:
`pipe.camera.identity_changes() != epoch` turns it into `Unavailable / CameraUnavailable` (warn).

### 4.3 Presence worker

After candidate selection (step 7): not `face_allowed(uid, epoch)` → `SkipReason::CameraTrustSuspended`
(`"camera_trust_suspended"`), no attempt. Before `UnlockSession` (step 13, after the lid and
kill-switch re-checks): `identity_changes() != epoch` → `ScanOutcome::CameraChanged`
(`NotRecognized` on the lock-state board).

### 4.4 Wiring

`ConnectionDispatcher::with_camera_trust` and `PresenceWorker::with_camera_trust` share one
`Arc<CameraTrust>` created in `main.rs` (each defaults to a private trust: a suspension then
lasts until restart; `PipelineComponents` is unchanged because fourteen test fixtures build it
as a struct literal). `main.rs`
spawns `run_rearm_monitor(ZbusLogind::new(), ...)` when `enforce_active_session` (the harness
mode without logind keeps a suspension until restart). `camera_device_resolver` returns an
`AutoCameraResolver` (system enumerator): `resolve()` unchanged; `resolve_for(Some(t))` =
`resolve_camera_device_matching`, logging one `warn` when it starts refusing (another sensor
type is present but no `t` node), `info` when a match returns.

## 5. Vision (#633)

```rust
pub const ACHROMATIC_CHANNEL_TOLERANCE: u8 = 8;   // max(R,G,B) - min(R,G,B), about +-2.5 chroma
pub const MAX_ACHROMATIC_SAMPLES: usize = 4096;   // evenly strided pixels
/// `true` when every sampled pixel of an RGB24 buffer has a channel spread within the
/// tolerance; `false` for an empty or non-multiple-of-3 buffer.
pub fn rgb_is_achromatic(rgb: &[u8]) -> bool;
impl PadInputModality {
    /// `for_frame`, then: a `Yuyv`, `Nv12` or `Mjpeg` frame whose converted RGB content is
    /// achromatic is `Monochrome` (fail closed toward the IR policy). `Rgb24` keeps the format
    /// rule (no NIR UVC node streams RGB24; contract `test_rgb_frame_keeps_rgb_threshold...`).
    pub fn for_frame_content(frame: &Frame, rgb: &[u8]) -> Self;
}
```

`process_frame` and the analysis path call `for_frame_content(frame, rgb)`.

## 6. Error Taxonomy

| Condition | Result | PAM |
|---|---|---|
| `SensorMismatch` / `ControlsTampered` | camera not ready, `Unavailable / CameraUnavailable` | `PAM_IGNORE` |
| Face suspended for the UID | `Unavailable / CameraUnavailable`, no attempt | `PAM_IGNORE` |
| Camera changed during the consensus | `Unavailable / CameraUnavailable` | `PAM_IGNORE` |
| Presence suspended / changed | skip / `CameraChanged`, session stays locked | n/a |
| Achromatic colour-format frame | IR gate + `max(pad, ir_pad)` threshold | unchanged mapping |

No path produces `Allow` from a new state.

## 7. Latency Budget

Dispatcher: one atomic load and one uncontended mutex per request (no I/O). Supervisor: at most
18 extra ioctls per open (not per frame). Vision: at most 4096 pixel samples per frame. The PAM
budget arithmetic is unchanged.

## 8. Invariants Touched

ARCHITECTURE §2 invariant 5 (a missing camera degrades to password fallback, never to
authorization), "disconnected or captured webcams" in scope, "hardware camera replacement" out of
scope (residual named), ADR 2026-10-02 "Virtual V4L2 Nodes Are Never Biometric Cameras"
(unchanged), ADR 2026-09-30 sensor classification (IR misclassified as colour now fails toward IR).

## 9. Test Hooks

Hermetic supervisor fake (`v4l_impl/supervisor_tests.rs`): `FakeNode` gains `bus_info` and a
control map with a tamper hook; resolver fake recording the pin it was asked for. Daemon: a
camera wrapper with a settable `identity_changes`, `MockPresenceLogind` for the monitor,
`build_pipeline` / `build_worker` fixtures. Vision: mock detector/PAD harness of
`ir_sensor_policy_tests.rs`.

## 10. Documentation / ADR

ADR 2026-12-02 "Camera Identity Pin and Face Suspension After a Camera Change"; matrix component
`camera-reresolution` (CRR1..); ARCHITECTURE threat model line on USB descriptor strings;
`Docs/CAMERA_V4L_CRATE.md`, `Docs/DAEMON.md`, `Docs/VISION_CRATE.md`; walkthrough 268.
