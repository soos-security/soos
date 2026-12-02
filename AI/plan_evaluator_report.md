# Plan Evaluation Report
- **Date**: 2026-12-02
- **Issue**: Security review 2026-11-10 batch 14, "fail safe after a camera re-resolution at runtime" (GitHub #491; findings #502, #537, #633, #538; no backlog id)
- **Branch**: `fix/camera-reresolution`
- **Base commit**: `ee96b13`
- **Plan**: `AI/architect_spec_camera_reresolution.md`

## 1. Coverage Matrix
| Acceptance line / regression test of the issue | Spec element | Status |
|---|---|---|
| #491: suspend presence and face authentication after a camera re-resolution until the next password login, log at warn | §3.1 identity counter, §4.1 `CameraTrust`, §4.2, §4.3, §4.4 monitor | Covered |
| #491: never take the PAD modality from device metadata alone | §5 `for_frame_content` | Covered |
| #491: verify camera controls and emitter state | §3.3 control pin; emitter read-back deferred to #353 (the daemon never drives the emitter) | Partly (stated) |
| #491: strict IR mode (#353) | Out of scope, stated in §1 | Deferred |
| #502 regression: IR node lost, enumerator returns only an RGB node: no switch, camera not ready | §3.1 `resolve_for`, §3.2 matching resolution, open-time `SensorMismatch` | Covered |
| #502 regression: another by-id stem classified Infrared | §3.1 switch counted as an identity change, face suspended (the string pin is not an identity, #538) | Covered (suspension, not refusal) |
| #502 better fix (3): security event on a camera change | `warn` line only; alert/push out of scope | Partly (stated) |
| #537 regression: tampered controls get the baseline write and a read-back before the first frame | §3.3 open-path rule | Covered (baseline = first accepted open, not driver defaults) |
| #537 regression: an all-`Underexposed` run is not `PadFailed` and stores no evidence | Not in "What to change"; deferred | Deferred (stated) |
| #633 regression: YUYV U=V=128 with `Rgb`, L8 MJPEG with `Unknown` run the IR gate | §5 | Covered |
| #538: document USB strings as attacker-controlled; check on every open | §3.1 `bus_info` on every reopen, §10 ARCHITECTURE line | Covered (residual named) |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Re-resolution kinds | `crates/camera-v4l/src/v4l_impl.rs` `warrants_reresolution` | `DeviceNotFound \| UnsupportedCapability \| VirtualDevice` | Yes |
| Re-resolution logged at info | `v4l_impl.rs` `supervise` | `info!("Camera re-resolved ...")` | Yes |
| Auto resolver | `crates/daemon/src/pipeline.rs` `camera_device_resolver` | closure over `auto_select_camera_device` | Yes |
| Fallback chain | `crates/camera-v4l/src/sensor.rs` `select_camera_device_with` | wanted, `Unknown`, first | Yes |
| `CameraResolution::sensor_type` exists | `resolver.rs` | `Option<SensorType>` | Yes |
| No control ioctl in the open path | `open_and_stream` | caps, ENUM_FMT, frame sizes, S_FMT, S_PARM, stream | Yes |
| Colour modality for YUYV/NV12/MJPEG | `crates/vision/src/ir_liveness.rs` `from_pixel_format` | `Color` | Yes |
| A flat RGB24 frame keeps the colour path (existing contract) | `crates/vision/tests/ir_pad_policy_tests.rs::test_rgb_frame_keeps_rgb_threshold_and_skips_ir_gate` | asserted | Yes: the plan excludes `Rgb24` |
| Mock camera YUYV content | `crates/camera-v4l/src/mock.rs` `generate_synthetic_frame` | byte ramp `i*31`, chroma not neutral | Yes: the mock stays colour |
| Seat-bound predicate | `crates/daemon/src/session_policy.rs` `check_local_seat_session_of` | uid, active, local, seat, class `user` | Yes |
| logind bounds | `crates/daemon/src/presence/mod.rs` | connect 1000 ms, call 500 ms, 16 seat sessions | Yes |

## 3. Pillar Analysis
### Pillar 1 — Architecture & threat model
- Failure scenario considered: an attacker plugs a UVC gadget with the cloned strings into the port of the removed camera; the alias and `bus_info` are identical, so no identity change is seen and the gadget streams.
- Result: FINDING (accepted, documented): this is the named residual of #538 ("hardware camera replacement" stays out of scope). The plan states it in §1 and §10.
- Failure scenario considered: the re-arm is triggered by a session the attacker can create without a credential (autologin of another account).
- Result: PASS: re-arm is per UID; an autologin account needs no face authentication anyway.

### Pillar 2 — PAM deadline & concurrency
- Failure scenario considered: the trust check blocks the dispatcher (mutex held across I/O).
- Result: PASS: `CameraTrust` performs no I/O under its lock; the monitor releases it before any D-Bus call.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario considered: the camera changes between the start of a consensus and its `Allow` (the new device streams within the decision window).
- Result: PASS: §4.2/§4.3 re-check the counter after `Allow`; tests must cover both paths.
- Failure scenario considered: a poisoned trust mutex.
- Result: PASS: poison-tolerant; the state only ever moves toward suspended until a re-arm.
- Failure scenario considered: a camera whose read-back never equals the written value loops writes every backoff.
- Result: FINDING (MINOR): bounded by the backoff (at most every 5 s), camera not ready (fail closed); acceptable, documented.

### Pillar 4 — Dependencies
- Result: PASS: no new crate; raw ioctls through `v4l::v4l2::ioctl` like `uvc_xu.rs`.

### Pillar 5 — Data confidentiality
- Failure scenario considered: control logs leak frame content.
- Result: PASS: control ids/values and device paths only; no frame, embedding or user name is logged by the new code.

### Pillar 6 — Test integrity
- Failure scenario considered: the dispatcher check placed after the attempt reservation would still return `Unavailable` and pass a verdict-only test.
- Result: FINDING (MAJOR, fixed in the test plan): the contract must assert that the remaining attempts and the camera wake counter are unchanged.
- Failure scenario considered: re-arm on any unlocked session (no transition) passes a test that only unlocks after a lock.
- Result: FINDING (MAJOR, fixed in the test plan): a session already unlocked at the baseline must not re-arm.
- Failure scenario considered: an inactive (fast user switching) session seen locked but not bound, later unlocked and bound, never re-arms.
- Result: FINDING (MAJOR, fixed in spec §4.1: locked ids are recorded whether bound or not).
- Existing contracts kept: CCB1–CCB9 (supervisor), `test_rgb_frame_keeps_rgb_threshold_and_skips_ir_gate`, `camera_health_tests` (resolver signature unchanged). The supervisor fake gains a `bus_info` field and control storage (setup only, no assertion touched).

## 4. Findings
- **[MAJOR]** Locked-seen tracking must include unbound sessions — spec §4.1 amended (done).
- **[MAJOR]** Tests must prove "no attempt, no wake" for a suspended UID and "no re-arm without a transition" — tester contract.
- **[MINOR]** Same-port cloned gadget, gadget at boot, mid-stream control changes and emitter state are residuals — ADR and ARCHITECTURE.
- **[MINOR]** A pin of `Rgb` set during a boot race refuses a later IR node after the RGB node disappears — fail closed, documented (a restart re-selects).

## 5. Verdict
VALIDATION_VERDICT: APPROVED
