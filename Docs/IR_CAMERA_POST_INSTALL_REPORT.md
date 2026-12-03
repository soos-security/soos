# IR Camera Post-Install Debug Report

- **Date**: 2026-12-03
- **Host**: Arch Linux (kernel 7.3.6), systemd, `soos-daemon` installed as a system service
- **Camera**: USB `3277:0096` Shinetech "ASUS FHD webcam" (one USB device, two sensors)
- **Status**: GUI preview fixed; IR emitter state **not yet verified** (needs root probe)

## 1. Symptom

After installation the IR camera did not work: `soos-gui` showed "Camera unavailable".

## 2. Findings

### 2.1 Camera enumeration (working)

| Node | Card | Role |
|---|---|---|
| `/dev/video0` | ASUS FHD webcam | RGB capture (MJPG, YUYV, up to 1920x1080) |
| `/dev/video1` | ASUS FHD webcam | metadata node (not a capture candidate) |
| `/dev/video2` | ASUS IR camera | IR capture (`GREY`, 640x360, 15 fps) |
| `/dev/video3` | ASUS IR camera | metadata node (not a capture candidate) |

The daemon auto-selects `/dev/video2` (`sensor_type=Infrared`, classification
`card_name_ir_marker`, preference `PreferIr`), negotiates `GREY 640x360`, reaches
`camera_state=streaming`, and then drops to `standby` after the idle timeout. `soos-admin status`
reports Camera Capture READY and overall HEALTHY. The first status line `camera_ready: false`
at start-up is the normal `starting` state, not a failure.

Observation: the IR node (`/dev/video2`) has **no** `/dev/v4l/by-id/` link; the only by-id link of
the IR sensor points at its metadata node (`video3`). Auto-selection is unaffected, but an
explicit `device_path` cannot use a stable by-id path for this camera.

### 2.2 Root cause of "Camera unavailable" (fixed)

The daemon refused the live preview for the unprivileged GUI peer:

```
WARN Preview request refused by authorization policy peer_uid=1000 target_uid=1000
     reason=preview is disabled for unprivileged peer UID 1000
```

`[preview] enabled` defaults to `false` and `allowed_uids` to `[]`
(`Docs/DAEMON.md`, preview table). `/etc/soos/daemon.toml` did not exist.

**Fix applied** (`/etc/soos/daemon.toml`):

```toml
[preview]
enabled = true
allowed_uids = [1000]
```

Verified with `/usr/libexec/soos/soos-daemon --check-config` (valid), then
`sudo systemctl restart soos-daemon`; the unit is active and the camera streams again.
The UID must be replaced by the UID of each user who needs the GUI preview, and that user needs
an active local seat session.

### 2.3 Likely remaining issue: IR emitter is never switched on

`[camera.ir_emitter] mode = "auto"` is validated but **not acted upon**: the daemon never drives
the near-infrared emitter (`Docs/DAEMON.md`, "`[camera]` and `[camera.ir_emitter]`";
GitHub #378, epic #353; strict IR mode lands later). Many UVC IR cameras, probably including this
one, keep the emitter off until a vendor extension-unit control is written, so frames can be black
or very dark. This is **unconfirmed**: no frame has been inspected yet.

## 3. Pitfalls hit during debugging

- `soos-daemon` is not on `PATH`; the binary is `/usr/libexec/soos/soos-daemon`.
- Running that binary by hand as a normal user fails with
  `BiometricStore(Io(PermissionDenied))`. This is expected (the store needs root) and harmless.
  Never run a second copy next to the service: both would contend for `/dev/video2` and the socket.
  Use `systemctl` and `journalctl -u soos-daemon` instead.
- `soos-admin camera ir-emitter probe` needs root; it could not be run unattended.

## 4. Next steps

1. Open `soos-gui` and check whether the IR preview is lit or black.
2. If black or very dark, run the read-only probe as root and keep the output:
   `sudo soos-admin camera ir-emitter probe /dev/video2`
3. From the probe output, determine the emitter unit, selector and on/off payloads, then use
   `soos-admin camera ir-emitter configure ... --test-on-device` (root, writes only under
   `--test-on-device`, restores on exit) to write a `[camera.ir_emitter]` block.
4. Remember that `mode = "auto"` has no runtime effect yet. Until the daemon drives the emitter,
   an external tool or an always-on emitter setting may be needed for IR authentication.
5. Consider a follow-up issue: expose a stable by-id path for IR nodes whose by-id link points at
   the metadata node.

## 5. Useful commands

```bash
systemctl status soos-daemon
journalctl -u soos-daemon -b | grep -iE "camera|preview"
soos-admin status
soos-admin camera list
/usr/libexec/soos/soos-daemon --check-config
```
