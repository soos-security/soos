# Walkthrough 486 — Infrared lamp lit while the camera streams (GitHub #1002)

Branch `feat/ir-lamp-drive`. ADR 2026-12-26 "Infrared Lamp Driven While the Camera Streams". Spec
and audit `AI/architect_spec_ir_lamp_drive.md`. Matrix ILP1–ILP10, IRA28, CRR20.

## 1. Problem

In the dark, the infrared camera of a Windows Hello laptop gives a black picture: nothing lights its
lamp. Face unlock always falls back to the password at night.

## 2. What the hardware does

`soos-admin camera ir-emitter probe` on the module `3277:0018` found the Microsoft face
authentication control (unit 4, selector 6), set to "disabled". With mode 2, measured in the dark:

| Control | Mean luma of consecutive frames |
|---|---|
| as found | 6, 6, 6, 6 |
| mode 2 (alternating) | 0, 47, 0, 47 |

One frame in two stays dark. An unlit frame that still shows a face fails the infrared gate, and one
such capture refuses the whole request.

## 3. Change

- `crates/camera-v4l/src/ir_lamp.rs`: `light` (USB id check, write, read back, restore on drop),
  `mean_luma`, `UnlitFilter`.
- `v4l_impl.rs`: the lamp is lit just before the stream and restored after its teardown. A failure
  is a warning.
- `capture.rs`: unlit frames are skipped while the lamp is driven.
- `CameraConfig::ir_emitter`, filled by `soos-daemon` and `soos-enroll` with `mode = "auto"` only.

## 4. Tests

- `crates/camera-v4l/tests/ir_lamp_tests.rs`: ILP1–ILP5. The property test found a real defect
  during development: a fully saturated steady stream was taken for an unlit one.
- `crates/camera-v4l/src/v4l_impl/supervisor_tests.rs`: ILP6–ILP8 on a scripted camera.
- `ir_emitter_daemon_config_tests`, `virtual_camera_optin_tests`: ILP9.
- Deliberate defects were introduced one at a time in the lamp, the filter and the supervisor; the
  tests catch every one. The device number check of the production path is verified by review only.
- The independent review found that a slow fade starved the stream; fixed, with a test.
- No existing assertion was changed. Two comments of `ir_emitter_daemon_config_tests.rs` were
  updated because the daemon now drives the lamp.

## 5. Owner check (ILP10)

1. Install this version, then run the `configure` command of `Docs/CAMERA_V4L_CRATE.md` "Driving the
   lamp" and restart `soos-daemon`.
2. In a dark room, open the desktop app: the face is visible and steady.
3. Lock the session and unlock it with the face, then once more with `presence_intent =
   "double_blink"` if that setting is used.
4. Thirty seconds after closing the app, `soos-admin camera ir-emitter probe /dev/video2` shows the
   original value again.

If the face is visible but not recognised, enrol again: the templates were made in another light.

## 6. Limits

- The gap of 3 levels comes from one module.
- The desktop app's direct camera mode (daemon stopped) and 16-bit greyscale modules stay unlit.
- About 15 frames per second are published instead of 30.
- `SIGKILL` may leave the control on; the lamp then lights only while a program uses the camera.
