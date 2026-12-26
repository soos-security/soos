# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `chore/preview-image-to-vision`
- **Base (merge-base)**: `00d3c555`
- **Reviewed-Diff-Fingerprint**: `1ad20d2a32d15e82392e51c84fb9d37ec20d1fdbee0141a84e036fbc10d47830`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `.github/CODEOWNERS`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/500_preview_image_to_vision.md`, `Cargo.lock`, `Docs/IPC_PROTOCOL.md`, `Docs/MACOS_PORT.md`, `Docs/VISION_CRATE.md`, `crates/daemon/src/lib.rs`, `crates/daemon/src/preview_image.rs` (moved), `crates/vision/Cargo.toml`, `crates/vision/src/lib.rs`, `crates/vision/src/preview_image.rs`, `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/remote_security_hardening_contract.rs`

## 1. Executive Summary

The change (GitHub #671, head `ed3655dd`) moves `preview_image.rs` from `soos-daemon` to `soos-vision` and claims no behaviour change. The review tried to prove that claim wrong and could not: without comments, and with the two import paths renamed, the old and the new file are identical apart from white space.

The first pass, at `b3c18fbc`, found no blocker, three MINOR findings and four suggestions. The three MINOR findings and suggestions 4 to 6 are applied. Suggestion 7 (a dated sentence of `AI/architect_spec_phone_activity.md`) is left as history, which is acceptable. The second pass read the corrections and judged the whole diff again. One optional suggestion is left.

**Run by the reviewer at `ed3655dd`:** `cargo fmt --all -- --check` (clean) and 65 tests of `soos-invariants` selected by name, SPL25 and RSH16 included (all pass).

**Read in the logs of the author, run at `aed92140`:** clippy clean; 8,433 tests passed, 7 ignored, 1 failed. `aed92140` differs from the reviewed head only by the result lines of the walkthrough. The failure is `test_camera_device_path_uses_stable_by_id`: it reads the real cameras of the PC, this diff does not touch it or the code it calls, and GitHub #1027 already describes it.

**Not checked:** `cargo deny` (not installed on this PC), the Docker PAM matrix, macOS and i686 builds (CI runs them); the build timings of the walkthrough; the planted defects, which were read against the test and not replayed; the go-ahead of the owner quoted by the ADR, of which the repository holds no other trace; a real camera preview.

## 2. Test Changes (mechanical listing)

- Test files touched: `crate_split_contract.rs` and `remote_security_hardening_contract.rs`.
- Removed or changed assertions: none.
- New `ignore`, `should_panic` or tolerance: none. Inline test modules: none.
- New: `test_spl25_vision_owns_the_preview_frame_preparation`.
- `remote_security_hardening_contract.rs`: one path constant follows the moved file (RSH16). Its checks on the dispatcher and on the module are unchanged.
- The three preview suites of `soos-daemon` are unchanged. The 41 results of the log under their module names are all `ok`.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **A difference hidden in the move.** Normalised comparison of both files: identical code. `soos_camera_v4l::{Frame, PixelFormat, SensorType}` are re-exports of the `soos_frame` types. PASS.
- **A broken public path.** `soos_daemon::preview_image` and `soos_daemon::preview` still resolve; the dispatcher is untouched. PASS.
- **Build variants.** Forwarding of `download-binaries` and `system-onnxruntime` is unchanged and `soos-protocol` has no feature. The release profile is unchanged. In dev and test builds the module now gets the existing `opt-level = 3` of `soos-vision`: speed only, overflow checks stay on. PASS.
- **Portability.** `soos-protocol` is already in the portable set; MAC2 and MAC4 pass. No dependency cycle. PASS.
- **Placement.** SPL3 forbids `soos-vision` to an extracted crate, so a new crate was not possible as the module stands. The departure from the split spec is now recorded in item (5) of the ADR. PASS.
- **Numbers.** Recounted: daemon 19,862 to 19,437 lines in `src/` and 67,266 to 66,841 in total; vision 3,972 to 4,399 and 12,413 to 12,840; the module has 425. The documents agree. PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not touched. The conversion is still called only in `handle_preview_request`, after the limiter guard and off the `Auth` path (RSH16). PASS.

### Panic Safety & Fail-Closed

- The moved code has no `unwrap`, `expect` or unchecked index; a frame that cannot be converted still gives the explicit empty image. Who may receive a preview is still decided in the daemon. PASS.

### Test Integrity & Anti-Weakening

- **A scan that no longer reads the file.** The module leaves the directory scans of the daemon family. `#![forbid(unsafe_code)]` replaces the unsafe scan, and the forbidden list of SPL25 covers logs, files, sockets, processes and clocks. The other family scans look for D-Bus, lock, proximity and key code, which `soos-vision` has no dependency for. The ADR says so. PASS.
- **SPL25 cannot fail.** It fails on the old layout, on a second definition in the daemon family (a non-`const` `wire_format_code` included, since the correction), on `std::io` and grouped `std::{` imports (since the correction), on a missing wipe, and on the preview or the wire protocol used by another module of `soos-vision`. PASS.

### Memory, Bounds & Secrets

- `Drop for PreviewImage`, the `Zeroizing` buffers and every bound are unchanged. No log, file or socket. `PreviewImage` derives `Debug`, as before the move; the walkthrough says it, and nothing prints one. PASS.

### Supply Chain & Automation

- `Cargo.lock` gains one line, the workspace edge from `soos-vision` to `soos-protocol`; no third-party crate. `.github/CODEOWNERS` names the file at its new place with the same three owners, as the last matching pattern. PASS.

### English-Only Policy

- All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/crate_split_contract.rs:2887` — the chain `strip_prefix(…).filter(…).unwrap_or(head)` is on one line although it is longer than the chain width of rustfmt, and `cargo fmt --check` accepts it. The likely cause is the string over 100 columns in the list of the same loop, which makes rustfmt leave the whole loop alone. No effect on the test. If this file is edited again, move the list to a `const` so that the loop is formatted. Not worth a new diff now.

## 5. Final Verdict

**VERDICT: APPROVED**
