# `soos-preview-jpeg` Crate — JPEG Path of the Live Camera View

## 1. Purpose

`soos-preview-jpeg` (`crates/preview-jpeg`) holds the pure JPEG path of the live camera view of the remote companion
`soos-remote`: it validates one daemon preview frame (Grey, YUYV or RGB24 only), converts it (with the optional 2x2
box downscale) into one exactly sized, zeroized buffer and encodes it as a baseline JPEG into a fixed-capacity,
zeroized sink that never grows. It is PR 2 of the split of `soos-remote` (GitHub #671, spec
`AI/architect_spec_split_remote_daemon.md` sections 4 to 6, ADR 2026-12-10 "Split of `soos-remote` Into Domain
Crates", ADR 2026-12-12 "Extraction of `soos-preview-jpeg`", matrix SPL1–SPL10 and SPL12). The code was moved
verbatim from `crates/remote/src`; no bound, message or behaviour changed (ADR 2026-10-07 "Live Camera View in
`soos-remote` Through the Daemon Preview Channel" still governs it).

It is a leaf business crate: `#![forbid(unsafe_code)]`, no Tokio, no `zbus`, no logging, no clock, no I/O and no
image decoder. Its only soos dependency is `soos-protocol` (the `PREVIEW_FORMAT_*` wire codes). Only `soos-remote`
depends on it (SPL2).

## 2. Modules

| Item | Role | Moved from |
|---|---|---|
| `lib` | `CameraWidth` (output width mode, `Full` by default, `Half` the 2x2 downscale) and the 7 constants of the JPEG path: `CAMERA_FULL_WIDTH` 640, `CAMERA_HALF_WIDTH` 320, `CAMERA_MIN_SOURCE_DIM` 16, `CAMERA_MAX_SOURCE_WIDTH` 640, `CAMERA_MAX_SOURCE_HEIGHT` 480, `CAMERA_MAX_SCRATCH_BYTES` 921 600, `MAX_CAMERA_JPEG_BYTES` 524 288 | `crates/remote/src/config.rs` (`CameraWidth`), `crates/remote/src/lib.rs` (constants) |
| `camera_jpeg` | frame validation and conversion (`convert_frame`), the bounded sink (`JpegSink`), the encoder entry points (`encode_preview_jpeg`, `encode_preview_jpeg_into`), `JpegFrame`, `JpegSettings`, `PixelKind`, `FrameError` | `crates/remote/src/camera_jpeg.rs` |

## 3. Compatibility with `soos-remote`

`soos-remote` keeps every moved path working through re-exports (spec rule 2): `soos_remote::camera_jpeg` is the moved
module, `soos_remote::config::CameraWidth` the moved enum, and the 7 constants stay reachable at the `soos_remote`
crate root. The compile-time relations that also involve companion constants (for example
`CAMERA_MAX_SCRATCH_BYTES + 1024 <= MAX_PREVIEW_MESSAGE_SIZE` and `CAMERA_HALF_WIDTH * 2 == CAMERA_FULL_WIDTH`) stay
in `crates/remote/src/lib.rs`.

## 4. Tests

`crates/preview-jpeg/tests/camera_jpeg_tests.rs`, moved from `crates/remote/tests/` with its test bodies unchanged
(only the `use` lines changed; same test count before and after). It builds without Tokio, `zbus` or any other crate
of the companion.

```sh
cargo test --locked -p soos-preview-jpeg --all-features
```

## 5. Dependencies and licence

`soos-protocol`, `jpeg-encoder`, `zeroize` and `thiserror` from `[workspace.dependencies]`; `proptest` for tests only.
`jpeg-encoder` (pinned `=0.7.1`, default features, never `simd`) left `crates/remote/Cargo.toml` with this crate:
`crates/preview-jpeg/Cargo.toml` is now the only production manifest that names it (LC-2, SPL12); the only
other line is the pre-existing `[dev-dependencies]` entry of `soos-daemon` that builds the MJPEG fixtures of its remote
preview conversion tests (RSH16), a closed exception pinned by SPL12. Its licence is
`(MIT OR Apache-2.0) AND IJG`; the `IJG` exception of `deny.toml` stays scoped to `jpeg-encoder` alone and is
unchanged.
