# 500: The preview frame preparation moves to `soos-vision`

- **Issue**: GitHub #671 (crate granularity). **Branch**: `chore/preview-image-to-vision`
- **Matrix**: SPL25 (new). **ADR**: 2026-12-26 "Preview Frame Preparation Moves From `soos-daemon` to `soos-vision`"

## Why

`crates/daemon/src` had 19,862 lines and BL7 refuses more than 20,000, so a change that adds more than 138 lines to the
daemon would fail. This pull request only makes room; it changes no behaviour.

## What changed

- `crates/daemon/src/preview_image.rs` is now `crates/vision/src/preview_image.rs`. The code is the same. Its imports
  name `soos_frame` instead of the re-export of `soos_camera_v4l` (the same types), and `crate::convert_to_rgb`
  instead of `soos_vision::convert_to_rgb`.
- `crates/daemon/src/lib.rs` re-exports it as `soos_daemon::preview_image`, so `soos_daemon::preview`, the dispatcher
  and the three preview suites are unchanged.
- `soos-vision` depends on `soos-protocol` for two constants. No new third-party dependency.
- RSH16 follows the file: one path constant changes, no assertion does.
- `.github/CODEOWNERS` names the file at its new place, so its owners do not change.
- SPL25 is new: one definition, the former paths, pixels zeroized on drop, no log, file or socket, and no use of the
  preview or of the wire protocol by the authentication modules of `soos-vision`.

| `src/` lines | Before | After |
|---|---:|---:|
| `soos-daemon` | 19,862 | 19,437 |
| `soos-vision` | 3,972 | 4,399 |

## Why not another crate

A new crate would depend on `soos-vision` for the MJPEG decoder, and through it on ONNX Runtime: SPL3 forbids that to
an extracted crate. `soos-preview-jpeg` holds no decoder by design. `soos-frame` depends on `zeroize` only.

## Security

The split spec listed this module with the auth path that stays in the daemon; it only converts pixels, and the ADR
records the departure. It leaves the directory scans of the daemon family; `#![forbid(unsafe_code)]` of `soos-vision`
and the forbidden list of SPL25 replace them.

Who may receive a preview, the quota, the session checks and the place of the call (after the limiter, off the `Auth`
path) stay in the daemon and are not touched. The module is now in a crate that
forbids `unsafe`. The new dependency is a pure crate that every binary linking `soos-vision` already had.

One thing seen and left as it is, because this is a pure move: `PreviewImage` derives `Debug`, which would print
pixels. Nothing in the workspace prints one.

## Build timings

Cold `cargo build --locked -p soos-daemon --timings`, dev profile, `RUSTC_WRAPPER` empty, 16 threads, an empty
target directory each time; one run each, in seconds.

| Run | Total | Critical path | `soos-vision` | `soos-daemon` lib | `soos-daemon` bin |
|---|---:|---|---:|---:|---:|
| before (`00d3c555`) | 25.7 | `zbus`, `soos-inference-ort` and `soos-vision`, then `soos-daemon` lib, then bin | 1.8 | 4.4 | 2.1 |
| after | 23.9 | same | 1.9 | 4.5 | 2.1 |

The critical path is unchanged. The difference of the totals comes from the crates built before ours, not from the
move.

## Checks

- SPL25 and RSH16 failed before the move ("crates/vision/src/preview_image.rs must exist") and pass after it.
- Six planted defects are caught by SPL25: a log line in the module, a write to `std::io`, a constant and a function
  defined again in the daemon, the wire protocol used by `pipeline.rs`, and pixels no longer zeroized on drop.

- Full gate on this change: `cargo fmt --check` and `cargo clippy -D warnings` are clean; 8,433 tests passed, 7 ignored
  and 1 failed. The failure is `test_camera_device_path_uses_stable_by_id`, which depends on the cameras of the
  development PC and also fails on `main` there (GitHub #1027).
- `cargo deny` and the Docker PAM matrix were not run locally; CI runs them.

Not checked: a real camera preview on the PC or on a phone.
