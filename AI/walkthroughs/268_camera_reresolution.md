# Walkthrough 268 — Fail Safe After a Camera Re-Resolution at Runtime

- **Date**: 2026-12-02 (base `ee96b13`)
- **Issue**: GitHub #491 (security review 2026-11-10, batch 14; tracking #477), findings #502
  `CAMV-01`, #537 `G301-01`, #633 `VPAD-03`, #538 `G302-01`; no backlog id — **Branch**:
  `fix/camera-reresolution`
- **Matrix criteria**: CRR1–CRR19 (CRR20–CRR22 pending follow-ups)
- **ADR**: 2026-12-02 "Camera Identity Pin and Face Suspension After a Camera Change"
- **Spec / plan gate**: `AI/architect_spec_camera_reresolution.md`,
  `AI/plan_evaluator_report.md` (APPROVED)
- **Tester contract**: `AI/tester_contract_camera_reresolution.md`
- **Auditor constraints**: `AI/auditor_constraints_camera_reresolution.md` (CLEARED)

## 1. Context & Objectives

Attack chain CH-LOCAL-04 (documented out of scope, conditional): a hostile USB camera hot-swapped
at a locked PC feeds injected video of the owner to presence. The review named the cheapest
breaking fix: suspend face authentication after a camera re-resolution until a password login.

- **#502**: in auto mode the supervisor re-ran the full auto selection after a device loss and
  fell back to an `Unknown` or the first node, so an IR camera that disappeared was replaced by
  the RGB webcam (weaker colour PAD path), logged at `info` only.
- **#538**: pinning on USB strings is no identity: a gadget clones them. Accepted residual; the
  cheap port pin (`bus_info`) is added and the residual is written into the threat model.
- **#537**: the daemon never verified the exposure controls, which persist across close and
  reopen; another seat account could darken the IR stream behind the daemon.
- **#633**: the PAD modality came from metadata only: an IR node classified `Rgb` streaming YUYV
  or MJPEG took the colour path (no IR gate, 0.85 instead of 0.95).

## 2. What Changed

### 2.1 `soos-camera-v4l`

- `v4l_impl.rs`: the supervisor keeps a `NodeIdentity` (sensor type, `bus_info`, pinned
  controls) from its first accepted open. A later open of another sensor type is refused before
  `VIDIOC_S_FMT` (`CameraError::SensorMismatch`, re-resolution allowed). The resolver is asked
  through the new `DevicePathResolver::resolve_for(pinned)` (default: `resolve()`). A path switch
  after an accepted node, or another `bus_info` on the same path, increments
  `identity_changes` and logs at `warn`.
- `manager.rs`: `CameraManager::identity_changes()` (default 0).
- `resolver.rs`: `resolve_camera_device_matching` (pinned type only, alias first, no fallback).
- `image_controls.rs` (new): `PINNED_IMAGE_CONTROLS`, `ImageControlSnapshot`,
  `changed_controls`, and the three ioctls (`VIDIOC_QUERYCTRL`, `VIDIOC_G_CTRL`,
  `VIDIOC_S_CTRL`, each with a `SAFETY` comment, layouts asserted). The open path restores a
  changed control before the stream; `ControlsTampered` when the restore does not hold.

### 2.2 `soos-daemon`

- `camera_trust.rs` (new): `CameraTrust` (per-account suspension, re-armed by an unlock or login
  logind reports after the change), `rearm_tick`, `run_rearm_monitor` (logind only while
  suspended).
- `dispatcher.rs`: step 8b'' refuses a suspended account before the reservation and the camera
  wake (`Unavailable / CameraUnavailable`, throttled log); an `Allow` reached while the counter
  moved is refused. `with_camera_trust` shares the trust.
- `presence/worker.rs`: `SkipReason::CameraTrustSuspended` after candidate selection,
  `ScanOutcome::CameraChanged` before `UnlockSession`; `with_camera_trust`.
- `pipeline.rs`: `camera_device_resolver` returns `AutoCameraResolver` (unpinned selection
  unchanged; pinned selection never another type; one `warn` per refusal period).
- `main.rs`: one shared `CameraTrust`; the re-arm monitor runs with `enforce_active_session`.

### 2.3 `soos-vision`

- `ir_liveness.rs`: `rgb_is_achromatic`, `ACHROMATIC_CHANNEL_TOLERANCE` (8),
  `MAX_ACHROMATIC_SAMPLES` (4096), `PadInputModality::for_frame_content`; `pipeline.rs` uses it
  in `process_frame` and the analysis path. `Rgb24` keeps the format rule.
- CI follow-up: the V5 latency contract (`bench_tests::test_pipeline_latency_budget_under_150ms_p95`,
  run only with `SOOS_LATENCY_BENCH=1`) feeds a uniform grey YUYV frame (`Frame::new`, stamp
  `Unknown`) with a centred mock face and a live mock PAD. The content rule routed it to the IR
  policy; the primary PAD crop of a uniform frame has a luma standard deviation of 0, so
  `evaluate_ir_gate` returned `LowContrast` and `process_frame` returned
  `IrLivenessGateFailed`. Fix in `for_frame_content`: an `Unknown`-stamped frame whose every pixel
  is identical (`rgb_is_uniform`, new, full scan with early exit) keeps the format rule, because
  uniform content is no sensor evidence and holds no face for a real detector. An `Rgb` stamp
  never gets the exception (CRR17 flat frame still `LowContrast`), and any non-uniform
  achromatic frame still takes the IR policy. Regression tests CRR23
  (`uniform_content_modality_tests.rs`).

## 3. Verification

| Gate | Result |
|---|---|
| `cargo test --no-fail-fast -p soos-camera-v4l -p soos-daemon -p soos-vision --all-features` | 1356 passed, 4 failed under host load average ~70 (`template_account_binding_tests` x2, `sface_template_binding_tests`, `rate_limit_reservation_tests`; an earlier run also failed `supervision_tests::test_mock_health_tracks_streaming_failure_and_standby`), all green when re-run alone (consensus and mock timing, no changed code path) |
| `cargo clippy -p soos-camera-v4l -p soos-daemon -p soos-vision --all-targets --all-features -- -D warnings` | green |
| `cargo test -p soos-invariants` | 1004 passed |
| `cargo fmt --all --check` | green |
| CI follow-up: `SOOS_LATENCY_BENCH=1 cargo test -p soos-vision --all-features`, `cargo clippy -p soos-vision --all-targets --all-features -- -D warnings` | green (bench V5 included) |

TDD red: on `ee96b13` the new tests failed to compile on the missing API only
(`identity_changes`, `bus_info`, `image_controls`, `resolve_for`, `resolve_camera_device_matching`,
`camera_trust`, `AutoCameraResolver`, `rgb_is_achromatic`, `for_frame_content`). The hermetic
supervisor fake gained `bus_info`, a control map, a sticky-write switch and a write log (setup
only; the defaults keep every CCB/GCV/IGF scenario unchanged).

## 4. Decisions and Residuals

- "Until the next password login" is implemented as "until the account's next unlock or login
  that logind reports after the change": the daemon cannot see a password success (no PAM
  success hook), and while face authentication is suspended for the account, such an unlock
  came from a non-face credential (password, another PAM factor, a `soos-remote` passkey, root).
- The control baseline is the daemon's first open (not the driver default), so owner tuning made
  before the daemon starts is kept.
- Residuals (ADR): same-port cloned gadget; gadget present at boot; control changes during a
  stream; IR emitter state (#353, CRR20); all-`Underexposed` reclassification (CRR21); alert or
  push on a camera change (CRR22); no content/metadata disagreement log.

## 5. Sub-Issue Status

| Finding | Status |
|---|---|
| #502 CAMV-01 | Partly: runtime re-resolution pinned, fail closed, `warn`, face suspended; strict IR mode bound to the template stays with #353 |
| #537 G301-01 | Partly: controls pinned and restored; emitter read-back (#353) and the `Underexposed` reclassification deferred |
| #633 VPAD-03 | Fixed for the policy (content decides toward IR); the diagnostic log/`soos-admin camera` surfacing deferred |
| #538 G302-01 | Accepted residual documented (ARCHITECTURE, ADR); port pin added |
