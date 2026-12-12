# Walkthrough 364 — Extraction of `soos-preview-jpeg` from `soos-remote` (PR 2 of the split)

- **Date**: 2026-12-12
- **Issue**: GitHub #671 (split part), PR 2 of the sequence in spec section 6 — **Branch**: `chore/extract-preview-jpeg`
- **Spec**: `AI/architect_spec_split_remote_daemon.md` sections 4–6 (rules 1–10, acceptance A1–A10)
- **ADRs**: 2026-12-10 "Split of `soos-remote` Into Domain Crates" (owner answer Q7) and 2026-12-12 "Extraction of
  `soos-preview-jpeg` From `soos-remote`" (the decisions of this PR)
- **Matrix criteria**: SPL12 verified; SPL1–SPL9 implemented for PR 1 and this PR; SPL10 partial (agent-box figures
  only); RLC9, RLC11 and RLC13 re-pointed

## 1. Context

Wave A of the split of `soos-remote` moves the pure leaves out first. PR 1 moved the web cryptography
(`soos-web-crypto`, walkthrough 356). This PR moves the JPEG path of the live camera view, with the `jpeg-encoder`
dependency and its crate-scoped `IJG` licence exception, and changes no behaviour.

## 2. What moved

| From | To | Change |
|---|---|---|
| `crates/remote/src/camera_jpeg.rs` | `crates/preview-jpeg/src/camera_jpeg.rs` | one import line (`crate::config::CameraWidth` → `crate::CameraWidth`) |
| `CameraWidth` in `crates/remote/src/config.rs` | `crates/preview-jpeg/src/lib.rs` | verbatim with its derives and doc lines; `config.rs` re-exports it |
| 7 constants of `crates/remote/src/lib.rs` (`CAMERA_FULL_WIDTH`, `CAMERA_HALF_WIDTH`, `CAMERA_MIN_SOURCE_DIM`, `CAMERA_MAX_SOURCE_WIDTH`, `CAMERA_MAX_SOURCE_HEIGHT`, `CAMERA_MAX_SCRATCH_BYTES`, `MAX_CAMERA_JPEG_BYTES`) | `crates/preview-jpeg/src/lib.rs` | verbatim with their doc lines; `lib.rs` re-exports them |
| `crates/remote/tests/camera_jpeg_tests.rs` | `crates/preview-jpeg/tests/` | `use` lines only |

`soos_remote` keeps every moved path (`soos_remote::camera_jpeg`, `soos_remote::config::CameraWidth`, the 7 constants
at the crate root), so the camera adapter (`camera.rs`) and every test file that stays compile unchanged. The
compile-time relations of `crates/remote/src/lib.rs` over these constants (scratch buffer against the preview message
size, half width against full width, the `u16` bound) stay there.

The spec table names 6 constants; `CAMERA_FULL_WIDTH` moves as well because the moved test asserts
`CAMERA_HALF_WIDTH * 2 == CAMERA_FULL_WIDTH` and may not depend on `soos-remote` (SPL2), so its body stays
byte-identical (ADR item (1)).

`crates/remote/Cargo.toml` loses `jpeg-encoder` and gains `soos-preview-jpeg`. The new crate depends on `soos-protocol`,
`jpeg-encoder`, `zeroize` and `thiserror` (and `proptest` for tests); no Tokio, no `zbus`. `Cargo.lock` gains the
package entry only (no new external crate). The workspace pin `=0.7.1`, the `[profile.dev.package.jpeg-encoder]`
opt-level and the `IJG` exception of `deny.toml` are unchanged.

## 3. Invariants

- `REMOTE_FAMILY_SRC_DIRS` (`tests/invariants/src/remote_companion_contract.rs`) gains `crates/preview-jpeg/src`, so
  every family scan reads the moved module (spec rule 5); SPL4's fixture plants a pattern in the new crate too.
- `crate_split_contract`: the new crate joins SPL1 (registration), SPL2 (its only soos edge is `soos-protocol`;
  `soos-remote` gains the edge), SPL3 and SPL7 (now one constant list per extracted crate with its re-exports); SPL12 is
  new: the module and `CameraWidth` moved and are re-exported, `jpeg-encoder = { workspace = true }` is in
  `crates/preview-jpeg` and in no other production table of any member, the workspace pin and the `IJG` exception are
  unchanged.
- Planned Contract Migrations (spec rule 6, ADR item (4)), each asserting the same property on the new owner: RBS-S6,
  RMC-S4, LC-2 inside RLC-S1 (the `cargo tree` decoder and feature checks also run for `-p soos-preview-jpeg`, the
  `simd` and target-table checks cover both manifests, `crates/remote` must not regain the direct dependency), and the
  `camera_jpeg.rs` path of RLC-S3, RLC-S4, RLC-S5, RLC-S10 and the M13 cooldown scan. RLC-S2 is unchanged.
- One pre-existing line found by the new SPL12 scan: `crates/daemon/Cargo.toml` `[dev-dependencies]` names
  `jpeg-encoder` to build the MJPEG fixtures of the daemon's remote preview conversion contract (RSH16). It is
  test-only and stays; SPL12 lists it as the single closed exception (ADR item (2)).
- `test_business_crates_forbid_unsafe_code` lists `preview-jpeg` (21 crates).

## 4. Test counts (SPL6)

`cargo test --locked -p <package> --all-features -- --list`, before (`origin/main` `ec63762`) and after:

| Test file | Before (`soos-remote`) | After (`soos-preview-jpeg`) |
|---|---:|---:|
| `camera_jpeg_tests.rs` | 9 | 9 |
| `soos-remote` total | 782 | 773 |
| `soos-remote` + `soos-preview-jpeg` | 782 | 782 (773 + 9) |

The `--list` outputs differ only by the nine moved tests: every other `soos-remote` test binary lists the same tests
before and after.

## 5. Build timings (SPL10, secondary data point)

Measured on the shared 2-core agent box, dev profile, every workspace source touched inside the build lock before each
run, the shared target directory already holding every external dependency (so these are the workspace-crate costs
only). The "before" wall time was not re-measured for this PR; the figure of walkthrough 356 (94 s after PR 1, same
box) is the reference. The owner-laptop figures of spec rule 9 are still to be recorded.

| Measure | Before | After |
|---|---:|---:|
| `cargo test --no-run -p soos-remote` wall time | 94 s (walkthrough 356) | 117 s (box shared with other builds) |
| `soos-remote` test targets run by `cargo test` | 72 | 71 |
| `cargo test --no-run -p soos-preview-jpeg` wall time | — | 2 s |
| `cargo test -p soos-preview-jpeg` (build and run) | — | 3 s |

The JPEG module is small (about 390 lines), so the expected gain is the `jpeg-encoder` build leaving the `soos-remote`
unit's direct graph and the JPEG tests running without Tokio, as the spec estimates ("small").

## 6. TDD

Red: with the invariant changes of section 3 written first and the code not yet moved,
`cargo test --locked -p soos-invariants --all-features -- crate_split remote_camera remote_companion remote_battery`
failed 14 tests (SPL1–SPL4, SPL7, SPL12, RBS-S6, RMC-S4, RLC-S1, RLC-S3, RLC-S4, RLC-S5, RLC-S10 and the M13 scan).
Green after the move, the registration and the matrix re-pointing; the first full invariant run then failed only
SPL12 on the daemon's test-only dev-dependency, resolved as described in section 3.

## 7. Remaining

PRs 3–10 of spec section 6. The owner-laptop timings of PR 1 and of this PR (SPL10). GitHub #671 stays open.
