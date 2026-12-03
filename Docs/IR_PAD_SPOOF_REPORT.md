# IR Camera PAD Rejection Report (SPOOF on Genuine Face)

- **Date**: 2026-12-03
- **Host**: Arch Linux (kernel 7.3.6), `soos-daemon` running as a systemd system service
- **Camera**: USB `3277:0096` Shinetech "ASUS FHD webcam" (RGB node `/dev/video0`, IR node `/dev/video2`)
- **Follows**: `Docs/IR_CAMERA_POST_INSTALL_REPORT.md`
- **Status**: Root cause confirmed on hardware (known design limitation); RGB workaround applied and working (enrollment done, face unlock confirmed by the owner); IR PAD work deferred to a separate branch and PR

## 1. Symptom

With the live preview working, the IR stream is well lit and the face pipeline succeeds:

| Telemetry | Value |
|---|---|
| Face count | 1 |
| Detection score | 74.08% |
| Head yaw / pitch / roll | 4.7° / 2.8° / -4.6° |
| Anti-spoof (PAD) | **SPOOF (0.01)**, liveness gauge 1% |

`soos-enroll enroll` then fails on every frame:

```
[ERROR] Vision pipeline error: Presentation attack detected: liveness score 0.029 is below threshold 0.950
```

A second IR run, after switching `sensor_preference` back to `prefer_ir` to re-test, gave the same
result with a sharper, well-lit image: face count 1, detection 72.54%, yaw 1.1° / pitch 3.3° /
roll -8.4°, inference 22.8 ms, **Anti-Spoof SPOOF (0.00)**, liveness gauge 0%. Lighting and
emitter are therefore ruled out as causes: the score stays at 0.00 to 0.03 for a good IR image.

The user was a genuine live face in front of the camera. Not having an enrolled profile is
unrelated: the PAD check runs before and during enrollment.

## 2. Root cause

- The daemon auto-selects the IR node (`sensor_preference = prefer_ir`, the code default).
- Frames from that node are `GREY` 640x360 and are tagged `SensorType::Infrared`.
- The PAD model (MiniFASNetV2) is trained on **colour** captures. Replicated-grey near-infrared
  input is out-of-distribution, so its scores are uncalibrated (`Docs/VISION_CRATE.md`,
  "IR" policy table; walkthrough 86, GitHub #169).
- Monochrome frames use a stricter threshold: `max(pad_threshold, DEFAULT_IR_PAD_THRESHOLD = 0.95)`
  versus 0.85 for colour.
- Observed scores (0.01 to 0.03) are far below even the colour threshold, so lowering the threshold
  could not help. `pad_threshold` is also bounded below by `MIN_PAD_THRESHOLD = 0.50`
  (GitHub #170), and PAD can never be disabled from the config file.
- IR PAD calibration on captured hardware frames is an open follow-up (GitHub #172 / PAD-06). The
  walkthrough 206 notes that the original owner had an RGB camera only, so this is likely among the
  first IR-hardware runs against the PAD.

Conclusion: the setup is correct. The IR emitter is evidently active (well-lit face), detection and
pose work, and the PAD rejection is a documented limitation of the current IR path.

## 3. Workaround: use the RGB sensor

`sensor_preference` belongs to `[pipeline]` (`Docs/DAEMON.md`, section 1.4) and is read by both
`soos-daemon` and `soos-enroll` through the shared camera resolver
(`Docs/ENROLLMENT_CLI.md`, `--camera-device`), so one change covers both.

```bash
printf '\n[pipeline]\nsensor_preference = "prefer_rgb"\n' | sudo tee -a /etc/soos/daemon.toml
/usr/libexec/soos/soos-daemon --check-config
sudo systemctl restart soos-daemon
sudo soos-enroll enroll --help        # then run the enroll command for the target user
```

Notes:
- Append only if `/etc/soos/daemon.toml` has no `[pipeline]` table yet. A duplicate table is a
  TOML error; otherwise add the key to the existing table.
- `/etc/soos/daemon.toml` currently holds only the `[preview]` table
  (`enabled = true`, `allowed_uids = [1000]`).
- The colour path uses the 0.85 threshold and the input the model was trained on. It needs
  reasonable lighting.
- Trade-off: IR works in the dark and is harder to fool with a phone screen, but has no calibrated
  PAD today. RGB is the supported path until #172 lands.

Decision (2026-12-03): set up the RGB sensor now (`sensor_preference = "prefer_rgb"`), and handle the
IR PAD in a separate effort (model training or integration) on its own topic branch and pull
request, for example `feat/ir-pad-model`. Candidate integration point: an additional PAD ensemble
member through `VisionPipeline::with_additional_pad_model` (GitHub #212). Not started.

## 4. Verification checklist (to do)

1. After the restart, `soos-admin camera list` still shows both sensors; the daemon log line
   `Auto-selected camera device ...` should now name `/dev/video0` with `sensor_type=Rgb`.
2. Open `soos-gui`: the Anti-Spoof (PAD) field should read live with a score above 0.85.
3. `sudo soos-enroll enroll ...` completes without `Presentation attack detected`.
4. `sudo soos-enroll verify ...` returns `Allow`.

## 5. Follow-ups for the project

- Report the measured IR scores (0.00 to 0.03, ASUS `3277:0096`, GREY 640x360) on GitHub #172 as
  calibration data; no frames or embeddings may be attached (project privacy rules).
- The IR node of this camera has no usable `/dev/v4l/by-id/` link (the link points at the metadata
  node `video3`), so a stable by-id `camera_device` cannot be used for it.
- `[camera.ir_emitter] mode = "auto"` is not acted upon yet (GitHub #378 / #353). It was not needed
  here because the emitter already lit the scene.

## 6. Evidence

Screenshots of the `soos-gui` diagnostic view were taken during the runs (IR preview with detection
box, landmarks, telemetry and the SPOOF gauge). They show the user's face and are deliberately
**not stored in the repository**: biometric imagery must not enter git (project rule: never log or
store frames). The numbers above are the evidence kept. Anyone reproducing this should capture
their own screenshot locally.
