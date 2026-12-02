# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `fix/camera-reresolution`
- **Base (merge-base)**: `39bc4d5`
- **Reviewed-Diff-Fingerprint**: `5c7cc61700476624d6d8e8fb627ad43966353a93c1266bceeaef4085b74599ab`
- **Audited Files**: AI/ARCHITECTURE.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_camera_reresolution.md, AI/auditor_constraints_camera_reresolution.md, AI/tester_contract_camera_reresolution.md, AI/walkthroughs/268_camera_reresolution.md, Docs/CAMERA_V4L_CRATE.md, Docs/DAEMON.md, Docs/VISION_CRATE.md, crates/camera-v4l/src/{error,image_controls,lib,manager,resolver,status,v4l_impl}.rs, crates/camera-v4l/src/v4l_impl/supervisor_tests.rs, crates/camera-v4l/tests/camera_reresolution_tests.rs, crates/daemon/src/{camera_trust,dispatcher,lib,main,pipeline}.rs, crates/daemon/src/presence/worker.rs, crates/daemon/tests/camera_trust_tests.rs, crates/vision/src/{ir_liveness,lib,pipeline}.rs, crates/vision/tests/content_modality_tests.rs, crates/vision/tests/uniform_content_modality_tests.rs

## 1. Executive Summary

Re-review after a rebase onto `origin/main` `39bc4d5` (adds only #666, batch 17 key protection)
and one new production commit `c223e75` (CI follow-up for the V5 latency bench). Ignoring
context and hunk headers, the branch diff below `c223e75` is identical to the approved diff; the
registers only gain this branch's entries, each once (ADR "Camera Identity Pin and Face Suspension
After a Camera Change" once, directly after the batch 17 ADR with no blank line; matrix
`key-protection` and `camera-reresolution` sections once each). `cargo fmt --all --check` passes.

New commit: `PadInputModality::for_frame_content` keeps the format rule (colour path) for a
`Yuyv`/`Nv12`/`Mjpeg` frame only when it is stamped `SensorType::Unknown` **and** every converted
RGB pixel is identical (`rgb_is_uniform`, full scan with early exit). `Rgb`-stamped frames and any
non-uniform achromatic frame still take the IR policy; `Infrared` and `Grey` are unchanged. This
restores exactly the pre-batch-14 (`main`) behaviour for that narrow class, so no deny that exists
on `main` becomes an `Allow`. The earlier findings are carried over below. No CRITICAL or MAJOR
defect.

### Prior summary (carried over)

Rebind after rebasing onto `origin/main` `37e1ddf` (adds only #664, batch 13: `crates/remote`
alerts and docs). The branch diff against the new base is identical to the approved diff at
`4f9e97e` on `ee96b13` (`ae34992b…`), ignoring context, hunk headers and blank-only lines; the
registers (`AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`) only gain this branch's entries, each
once. `cargo fmt --all --check` passes. All findings below are carried over unchanged.


Security batch 14 (GitHub #491; #502, #537, #538, #633). The capture supervisor pins the sensor
type, `bus_info` and nine exposure-related image controls of the first accepted node. Later opens
refuse a node of another sensor type before `S_FMT` (`SensorMismatch`), and the pinned resolver
never falls back to another type, `Unknown` or the first node. A changed control is restored
before streaming, and one that cannot be restored refuses the stream (`ControlsTampered`).
A path switch or a `bus_info` change increments a monotonic `identity_changes` counter. The daemon
keeps one shared `CameraTrust`. When the counter rises, PAM `Auth` returns
`Unavailable/CameraUnavailable` before the attempt reservation and the camera wake, and presence
skips the account before the wake. An `Allow` whose consensus spans a counter change is refused,
and so is a presence unlock in the same case. Each UID is re-armed only by a logind-observed
transition on a bound local-seat session (seen locked and then unlocked, or a new session).
Achromatic YUYV/NV12/MJPEG content takes the IR PAD route, which is a strict superset of the colour
route. The review found no CRITICAL or MAJOR defect.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Removed or changed assertions/`#[test]` lines: **none** (grep output empty).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance/epsilon): none. The hits are doc
  text about `ACHROMATIC_CHANNEL_TOLERANCE`, which is a production constant tested by CRR19.
- Inline test modules: one new `mod tests` in `crates/camera-v4l/src/image_controls.rs` (CRR6 ABI
  and invalid-fd tests).
- `crates/camera-v4l/src/v4l_impl/supervisor_tests.rs`: the existing fake gets setup-only
  additions: the `bus_info` field and default, the `controls` map, the `sticky_controls` flag, the
  `control_writes` log, and the `read_image_controls`/`write_image_control` fake impls. The import
  of `BTreeMap` is added. New tests are appended after the last existing test. No existing
  assertion was altered.
- New test files: `camera_reresolution_tests.rs`, `camera_trust_tests.rs` (CRR8-CRR16),
  `content_modality_tests.rs` (CRR17-CRR19).

- Commit `c223e75`: one new file `crates/vision/tests/uniform_content_modality_tests.rs` (CRR23,
  four tests). `content_modality_tests.rs` (CRR17-CRR19), `camera_trust_tests.rs`,
  `camera_reresolution_tests.rs` and `supervisor_tests.rs` are untouched since the approved commit
  `a644663` (`git log` per file). The latency bench test is not modified; the fix is in production.
  Existing CRR17/CRR18 inputs were rechecked against the new exception: the CRR17 flat frame is
  stamped `Rgb` (still `LowContrast`), the CRR17 checker frames are non-uniform, the CRR18 NV12
  frames are `Rgb`-stamped, and `GREY_16X8_JPEG` (stamped `Unknown`) decodes to 8 distinct luma
  values (checked with Pillow), so it stays `Monochrome`.

## 3. Deep Reasoning Audit

### Uniform-content exception (commit `c223e75`)
- Can an attacker exploit it? It needs a frame stamped `Unknown` (production only when the node
  classifier has no format and no hint, `sensor.rs` `NoSignal`; a stamp is a classifier output, not
  attacker data) **and** a converted frame in which every RGB pixel is identical. Such a frame has
  zero spatial information: it cannot contain a face or a presentation, a real detector returns no
  face, and even a hallucinated detection would still need the colour PAD threshold and an
  embedding match. A single differing byte anywhere (no sampling) removes the exception
  (CRR23 `nearly`). -> PASS.
- Deny-to-Allow? For the exempted class the result equals `main` (format rule `Color`), so no deny
  present on `main` is relaxed. Relative to the unmerged batch-14 rule it relaxes only frames that
  cannot hold a face. `Rgb` stamps (the #633 surface) never get it; `Infrared`/`Grey` return before
  the match. -> PASS.
- `rgb_is_uniform` bounds and panics: `as_chunks::<3>` (stable 1.88; MSRV 1.92, toolchain
  1.98.1) cannot panic for `N = 3`; empty, 1-, 2- or 4-byte buffers return `false` (non-empty
  `rest` or no first pixel); no indexing or arithmetic; O(n) over the already-bounded converted
  frame, evaluated only after `rgb_is_achromatic` and the `Unknown` check (short-circuit). -> PASS.
- A spoof verdict or a sub-threshold score on the exempted frame is still `PadFailed` at the colour
  threshold (CRR23 test 2). -> PASS.

### Logic & Architecture
- An IR pin followed by a re-resolution to an RGB node is refused. Both the pinned resolver and the
  open-time check refuse it, and the check sits before `select_wire_format`/`S_FMT`.
  `SensorMismatch` warrants re-resolution, and that re-resolution only re-queries for the pinned
  type -> PASS.
- The first adoption after a boot race (no pin yet) does not count as an identity change, and the
  existing fallback order is unchanged -> PASS (CRR3).
- A path switch after acceptance counts once and clears the `bus_info`/controls baselines; the new
  node's baseline is then recorded without a second count -> PASS.
- A different `bus_info` on the same path counts and re-baselines the controls; an empty
  `bus_info` is never compared -> PASS. A clone in the same port is an accepted residual (#538, ADR).
- Control ordering: auto modes come first, so a restored auto mode deactivates its manual control
  before that control is compared. Attacks tried: (a) baseline auto, attacker switches to manual
  exposure with a tiny absolute value -> the `exposure_auto` diff is restored; (b) baseline manual,
  attacker switches to auto -> the auto diff is restored. Missing-on-either-side controls are not
  counted, but an attacker cannot make a pinned control disappear without changing a pinned
  master -> PASS.
- Controls are verified at open only. Changes made during a stream are an ADR-documented residual.

### PAM Concurrency & Deadlines
- `crates/pam` is untouched. The re-arm monitor runs in the daemon (Tokio), and every logind call
  is bounded (`DBUS_CONNECT_TIMEOUT_MS`, `DBUS_CALL_TIMEOUT_MS`) with backoff. It reads logind
  only while suspended -> PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/`panic!` in added production lines. The mutex uses
  `unwrap_or_else(PoisonError::into_inner)` and the counter is saturating -> PASS.
- The dispatcher gate 8b'' sits after the template checks (8b/8b') and before the 8c reservation
  and the `wake_camera` call. The response is `Unavailable/CameraUnavailable` (PAM ->
  `PAM_IGNORE`, password fallback) -> PASS (CRR12).
- An `Allow` with a counter change during the consensus becomes `Unavailable`. Presence re-checks
  the counter after all post-Allow re-checks and before `UnlockSession` -> PASS (CRR13, CRR15).
- Re-arm abuse attempts:
  - Another local account cannot change the victim's `LockedHint` (logind restricts it to the
    session owner or root).
  - SSH and other non-seat sessions fail `check_local_seat_session_of`.
  - A new seat session for the victim requires a login, which is password-only while suspended.
  - Re-arm is keyed by the session's UID, the same `uid_hint` used for the template lookup and the
    8b' account binding, so a re-armed account never unlocks another.
  - A session unlocked before the first snapshot sits in the baseline and is never seen locked, so
    it stays suspended (fail closed).
  - Overflow past 64 sessions resets the baseline (fail closed).
  - Without `enforce_active_session` no monitor runs, and the suspension lasts until restart.
  - Residual by design: code running as the owner can flip its own `LockedHint`, and a
    `soos-remote` passkey unlock re-arms (documented owner interpretation).
  -> PASS.
- No `PAM_SUCCESS`/`Allow` path is added from any error -> PASS.

### Test Integrity & Anti-Weakening
- No assertion removed or changed. The fake additions are setup only. The new tests would fail
  against plausible wrong implementations: a resolver ignoring the pin, a counter bumped on the
  first adoption, a restore after stream start (the write log records `streams_started`),
  sticky-control acceptance, and Allow-after-change -> PASS.

### Memory, Bounds & Secrets
- Unsafe code: three ioctls (`QUERYCTRL`, `G_CTRL`, `S_CTRL`) in the adapter crate `camera-v4l`
  (`#![deny(clippy::undocumented_unsafe_blocks)]`), each with a `// SAFETY:` comment. The structs
  are `#[repr(C)]` and match `videodev2.h`: `v4l2_queryctrl` is 68 bytes with `type`@4,
  `minimum`@40 and `flags`@56, and `v4l2_control` is 8 bytes. The request codes
  `0xC0445624`/`0xC008561B`/`0xC008561C` equal `_IOWR('V',36/27/28)`, and both the layout and the
  codes are asserted by tests. The pointers are to exclusively borrowed stack values, and the fd is
  owned by the live `v4l::Device` for the call. On error, the result is discarded or propagated
  with no read of uninitialised memory (the structs are fully initialised). The flag and type
  constants match the kernel (`DISABLED` 0x1, `READ_ONLY` 0x4, `INACTIVE` 0x10, `WRITE_ONLY` 0x40,
  `VOLATILE` 0x80; INTEGER/BOOLEAN/MENU/INTEGER_MENU = 1/2/3/9) -> PASS.
- Business crates still `#![forbid(unsafe_code)]` (`protocol`, `policy`, `vision`, `frame`), and
  the daemon's new module also forbids it. No unsafe code is added outside `camera-v4l` -> PASS.
- Bounds: at most 9 controls (18 ioctls per read plus at most 9 writes). Session and UID sets are
  capped at 64. Achromatic sampling is capped at 4096 pixels and rejects empty or ragged buffers
  -> PASS.
- Logs contain paths, `bus_info`, control names/values, UIDs and session ids only. No frames,
  embeddings or credentials are logged -> PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook changes. `as_chunks` is already used
  in the workspace (toolchain 1.98.1) -> PASS.

### English-Only Policy
- Code, comments, docs and walkthrough are in English -> PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `Docs/VISION_CRATE.md:162-170` - the content-modality paragraph still says an IR node
  classified `Unknown` always takes the IR policy; it does not mention the uniform-`Unknown`
  exception (`rgb_is_uniform`) that the ADR item (5), the rustdoc and the walkthrough now describe.
  Add one sentence in a follow-up.
- **[SUGGESTION]** `crates/camera-v4l/src/image_controls.rs` - controls changed while a stream is
  running are only caught at the next open. This is documented as a residual in the ADR, and a
  periodic `G_CTRL` read during streaming could close it later.
- **[SUGGESTION]** `AI/walkthroughs/268_camera_reresolution.md` - `267` is absent on this branch.
  It is presumably reserved by a parallel batch; confirm there is no numbering collision at merge.

## 5. Final Verdict

**VERDICT: APPROVED**
