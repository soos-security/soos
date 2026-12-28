# Walkthrough 498 — Colour cameras only until infrared is proven

- **Date**: 2026-12-26
- **Issue**: owner decisions of 2026-12-26 (no backlog id) — **Branch**: `feat/colour-camera-only`
- **Matrix criteria**: CCO1–CCO20 (new); ASG3, CHT3, CSR1, CSR2 (default changed)
- **ADR**: 2026-12-26 "Colour Cameras Only Until Infrared Is Proven"

## 1. Context & Objectives

soos chose an infrared camera first, while its liveness and recognition models are trained on colour pictures. No
measurement shows that the infrared path stops a photo. The owner decided: colour cameras only, for everyone, with no
setting to bring infrared back in an installed soos; without a usable colour camera, the password.

## 2. Architect Design

`AI/architect_spec_colour_camera_only.md`. Two barriers, each complete on its own:

1. the camera: only a node classified as colour is chosen, and the capture supervisor refuses any other node before it
   sets a format or starts a stream;
2. the picture: a face in a picture without colour is refused before any liveness or recognition model.

No threshold changed. The PAM module is untouched.

## 3. What each machine does

| Machine | Before | Now |
|---|---|---|
| Colour camera only | colour | colour |
| Colour and infrared | infrared | colour |
| Infrared only | infrared | password, with a message that says why |
| `camera_device` set to an infrared node | infrared | password, with a message; never replaced by another camera |
| `sensor_preference = "prefer_ir"` | infrared | colour, with a warning that the setting is ignored |
| Colour camera unplugged from a dual machine | stays on the same type | password until it is back; never infrared |

## 4. Side effects handled

- **Absence lock.** An unavailable camera locks the session. On an infrared-only machine that would lock again after
  every unlock, so the watch is held there until a colour camera has worked once, with a warning. A camera that is only
  missing or unplugged still locks.
- **Shared names.** Some modules give the same name, with "IR" in it, to both cameras. The colour half is recognized by
  its twin: a camera with the same name that only delivers grey.
- **Dim light.** A colour camera in very little light gives a grey picture. It used to count as an attack and arm the
  back-off; it is now an unusable picture.
- **Existing faces.** Still accepted. New ones record that a colour camera was used; `soos-enroll list` advises to enrol
  the others again.

## 5. Tester Contract

The new tests were written first. Red evidence on 2026-12-26: `soos-camera-v4l`, `soos-vision` and
`soos-biometric-store` did not compile against them (`no variant ... RgbOnly`, `no variant ... NoColour`, `no method
... with_colour_camera`).

Existing tests that expected infrared by default were adapted with the owner's agreement. The default they name is now
the colour camera, or they opt in to infrared explicitly. No assertion was removed and no threshold in a test changed.

| Test | Before | Now |
|---|---|---|
| `dual_sensor_tests::test_default_sensor_preference_is_prefer_ir` | default is `PreferIr`, picks the infrared node | renamed `..._is_colour_only`: default is `RgbOnly`, picks the colour node |
| `resolver_tests::test_no_config_prefers_ir_by_id_alias` | default picks the infrared alias | renamed `test_prefer_ir_selects_ir_by_id_alias`: `PreferIr` picks it |
| `enumeration_tests::test_scan_then_resolve_prefers_ir_capture_node_alias` | default preference | explicit `PreferIr` |
| `supervisor_tests`: `test_ccb_frames_flow_stamped_with_the_sensor_type`, `test_crr2_reresolution_to_another_sensor_type_never_streams`, `test_crr3_resolver_is_asked_with_the_pinned_sensor_type` | default preference | explicit `PreferIr`; skipped in a build without `infrared-lab` |
| `ir_pad_policy_tests`, `ir_sensor_policy_tests`, `content_modality_tests` (shared helper); `pad_ensemble_tests::test_pipeline_monochrome_ensemble_uses_ir_threshold` | default pipeline | `allow_monochrome: true` |
| `pipeline_integration_tests` (`test_169_*`), `verify_pad_report_tests` (shared helper) | default pipeline | `allow_monochrome: true` for the grey frames |
| `config_tests::test_pipeline_default_sensor_preference_is_prefer_ir` | `PreferIr` | renamed `..._is_colour_only`: `RgbOnly` |
| `camera_resolution_tests::test_daemon_default_sentinel_handled_like_auto` | infrared alias | colour alias |
| `daemon_review_minor_tests::test_drm_known_sensor_preference_has_no_warning` | no warning for `prefer_ir`, `RGB`, `any` | none for `RGB`; exactly one for `prefer_ir` and `any` (infrared ignored), and never "not recognized" |
| `camera_resolver_parity_tests`, `daemon_config_shared_reader_tests`, `device_resolution_hermetic_tests` | infrared alias expected | colour alias expected; `test_no_config_prefers_ir_for_daemon_cli_and_gui` renamed `test_no_config_uses_the_colour_camera_for_daemon_cli_and_gui`; the "node without alias" cases use the colour node |
| `camera_config_tests`, `camera_config_shared_reader_tests` (`soos-admin`) | default shown as `prefer_ir` | default shown as `colour_only` |

## 6. Auditor Constraints

| # | Constraint | Verified by |
|---|---|---|
| 1 | No setting of an installed build brings infrared back; a node recognized as infrared never streams, and a picture without colour is never judged (`Rgb24` pictures excepted: spec section 9) | CCO1, CCO3, CCO6, CCO9, CCO17, CCO18 |
| 2 | A refused camera is an error, never a success; PAM keeps `PAM_IGNORE` | CCO11, CCO12; PAM unchanged |
| 3 | Unplugging a camera cannot turn the absence lock off | CCO14 |
| 4 | The colour mark never enters an authentication decision | only `soos-enroll list` and one start-up log line read it |
| 5 | Logs carry device paths, sensor types and counts only | diff |

## 7. Independent review

The first review (`AI/candid_review_report.md`) asked for changes and found no path that lets an infrared picture
through. Fixed: the colour half of a module whose card name says "IR" was refused; the absence lock could still loop when
the infrared camera appeared after the daemon started; repeated refusals filled the log; the packaging check missed
continuation lines; stale documents.

The second review confirmed those and found two gaps in the new absence check. Fixed: a webcam that worked at the login
screen and was unplugged before the session opened was forgotten; the check had no time limit. It is also stopped from
choosing an odd infrared module before a plain colour camera, and a camera that stays missing is logged once.

Left as is: on a module with "IR" in its shared name, each camera wake lists the cameras once more. The delay is not
measured on such a machine.

Merge with `main` of 2026-12-27: `main` now cuts off an inference that overruns the deadline of a request (walkthrough
503). A picture without colour keeps its meaning there: neither a pass nor an attack, and a face in view for the
lock-screen eyes. A cut-off inference is answered as a denial whether or not its picture had colours.

## 8. Owner checks (one PC, 2026-12-26 and 2026-12-27)

- `soos-admin camera list` selects the colour camera of a module that also has an infrared one.
- Enrolled again in colour. `sudo` still asks for the password: `[auth] elevation = "deny"` is the default and this
  change keeps it.
- Lock screen with the real face: 4 unlocks out of 9 tries. The journal shows 3 of the 5
  refusals judged as attacks; the cause of the other two is unknown.
- Lock screen with a photo on a phone: no unlock in 18 tries, but the daemon judged 4 of them at most. The others fell in
  the cool-down that follows refused attacks.
- Not tried: the message for an infrared `camera_device`.

Scores (CCO20): `soos-enroll verify`, daemon stopped, normal room light. Each run judges one picture, while an unlock needs
three passing pictures in a row and none judged as an attack. The threshold is 0.85.

| Presented | Pictures | No face found | Judged | Passed | Scores |
|---|---|---|---|---|---|
| Real face | 20 | 2 | 18 | 15 | 0.747 to 0.993 |
| Photo on a phone | 20 | 3 | 17 | 0 | 0.000 to 0.003 |
| Video on a phone (two series) | 40 | 11 | 29 | 0 | 0.000 to 0.024 |
| Paper print (two series) | 40 | 3 | 37 | 0 | 0.006 to 0.563 |

What this shows:

- The real face is recognized with a wide margin: similarity 0.836 to 0.881 for a threshold of 0.50.
- 3 of 18 real pictures were judged as attacks, about one in six (4 % to 41 % at 95 % confidence). This fits 3 of the 5
  refused unlocks.
- With no pass, the true rate per picture is below about 7 % for the phone (46 pictures) and 8 % for paper (37), at 95 %
  confidence. This assumes independent pictures and holds for these presentations only.
- Paper is the closest attack: two pictures of the first series reached 0.55 and 0.56. The second series, which tried to
  repeat that position, reached 0.252 at most. The threshold must not be lowered.

## 9. Not proven

- One person, one camera, one phone, one light and one print, whose printer type was not recorded. The inkjet and laser
  comparison is still open, and so are masks and cut-out prints.
- The pictures were judged one at a time. The full lock screen path has seen 4 photo attacks at most.
- `soos-enroll verify` drops the first 20 pictures after it opens the camera; the daemon drops none by default. The
  scores come from a settled camera, and an unlock that has to start the camera may judge less well exposed pictures.
  In the lock screen tries above, the soos app kept the camera running.
- This change removes the unproven infrared path. It does not change the liveness model or its threshold.
