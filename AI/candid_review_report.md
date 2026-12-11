# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `fix/camera-consensus-setup-probe` (GitHub #503, #532, #623)
- **Base (merge-base)**: `cb1eac25`
- **Reviewed-Diff-Fingerprint**: `dbeab93baf57b76c438c89804ad6db54fe100f91c4022387227896d686e28f0d`
- **Audited Files**: `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/321_camera_driver_timestamp.md`, `AI/walkthroughs/322_consensus_suspend_gap.md`,
  `AI/walkthroughs/323_setup_pam_stack_probe.md`, `Docs/CAMERA_V4L_CRATE.md`, `Docs/DAEMON.md`,
  `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `crates/camera-v4l/src/capture.rs`, `crates/camera-v4l/src/v4l_impl.rs`,
  `crates/camera-v4l/src/v4l_impl/supervisor_tests.rs`,
  `crates/camera-v4l/tests/capture_validation_tests.rs`, `crates/daemon/src/consensus.rs`,
  `crates/daemon/src/dispatcher.rs`, `crates/daemon/src/pipeline.rs`,
  `crates/daemon/src/presence/worker.rs`, `crates/daemon/tests/consensus_face_too_close_tests.rs`,
  `crates/daemon/tests/consensus_suspend_gap_tests.rs`,
  `crates/daemon/tests/presence_consensus_tests.rs`,
  `crates/daemon/tests/presence_wake_settle_consensus_tests.rs`, `scripts/pam_stack_probe.sh`,
  `scripts/setup.sh`, `tests/invariants/src/lockscreen_installer_contract.rs`,
  `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_deps_contract.rs`,
  `tests/invariants/src/setup_user_phase_contract.rs`

## 1. Executive Summary

Three grouped fixes from the security review tracking issue #477:

- **#503 (CAMV-02)**: V4L2 frames are stamped with the driver `CLOCK_MONOTONIC` capture time
  (only when `V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC` is set), clamped to
  `[stream_start, publication]`; drained backlog buffers older than `stale_buffer_age_ns` are
  dropped; a recoverable `DriverClockTrust` falls back to the publication stamp after 30 stale
  stamps in a row and re-trusts after 8 fresh ones; a driver sequence jump forces one
  publication past the idle throttle, rate-limited to one per throttle interval.
- **#532 (G203-01)**: the face consensus reads `CLOCK_MONOTONIC` and `CLOCK_BOOTTIME` at start,
  at the top of every iteration and after every inference (before recording the capture); a
  boot clock ahead by more than 50 ms finalizes the run as `Pending`, a clock read failure
  aborts with `Unavailable`/`InternalError`, and `decided()` carries an `Allow`-to-`Pending`
  backstop. Wired into the PAM dispatcher and the presence worker.
- **#623 (SETAB-03)**: a new read-only `scripts/pam_stack_probe.sh` parses (never runs) the
  family's shared auth stack plus `pam.d/gdm-password`; `setup.sh` reports active / GDM-only /
  notify-only / unreadable / inactive / unchecked in detection, plan, enrollment and summary,
  and records `pam_stack` in `setup.json` only when active.

No CRITICAL or MAJOR defect found. Two MINOR observations are listed.

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: `crates/camera-v4l/src/v4l_impl/supervisor_tests.rs`,
  `crates/camera-v4l/tests/capture_validation_tests.rs`,
  `crates/daemon/tests/consensus_face_too_close_tests.rs`,
  `crates/daemon/tests/consensus_suspend_gap_tests.rs` (new),
  `crates/daemon/tests/presence_consensus_tests.rs`,
  `crates/daemon/tests/presence_wake_settle_consensus_tests.rs`, and the four
  `tests/invariants/src/*` contract modules; inline `mod tests` of `capture.rs` extended.
- Removed or changed assertions (`^-` lines with `assert`/`#[test]`/`proptest!`/`should_panic`):
  **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`): **none**. The only
  `tolerance`/`epsilon` hits are the CSG1 documentation and tests of `MAX_SUSPEND_GAP_NS`
  itself.
- Changes to existing tests are setup-only: struct literals gain the new fields
  (`BufferMeta { timestamp_ns: None, sequence: 0 }`, `ConsensusContext { boot_clock: ... }`),
  which keep the previous behaviour (no driver stamp = publication stamp). Justified by the new
  public fields; no assertion touched.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `driver_timestamp_ns`: zero stamp, `usec >= 1e6`, non-monotonic flag and overflow (`u64::MAX`
  seconds) all give `None`; `buffer_timestamp_ns` rejects negative `time_t` (checked via
  `i64::from(i32::MIN)` test). `timestamp_is_monotonic` masks with `0xe000`, so `COPY|MONOTONIC`
  (0x6000) is untrusted. PASS.
- `frame_timestamp_ns` clamps a future driver stamp to `now` (a frame never looks fresher than
  its copy) and a pre-stream stamp to `stream_start` (#331 lower bound preserved). PASS.
- `DriverClockTrust`: tried a driver whose clock is wrong forever (falls back after 30, never
  silences the stream), a flapping clock (fresh run reset by a stale or `None` stamp), a drained
  4-buffer backlog (cannot reach 8 fresh by itself, stale run reset by a fresh buffer). Counters
  saturate. PASS.
- Sequence-jump forcing: a driver skipping on every buffer is limited to one forced publication
  per throttle interval (`last_forced`), test asserts it. Wrap-around handled with
  `wrapping_sub` and the `< 1 << 31` half-range. PASS.
- Stale classification happens after the throttle and before validation; a dropped stale buffer
  does not update `last_published`, consumes no published sequence and is not a rejection
  (cannot trigger a reopen). PASS.
- Consensus: every `break` added sits directly in the outer `loop` (no inner loop), so the run
  finalizes through `decided(..., suspended)`. The post-inference check runs before
  `aggregator.record`, so a capture taken before a suspend is never recorded; the iteration-top
  check catches a suspend while sleeping or before admission. Clock read order (mono-then-boot
  at start, boot-then-mono on check) makes preemption shrink, never inflate, the gap (CSG8).
  PASS.
- Setup probe: walked `auth [success=1 default=ignore] pam_soos.so`, `-auth`, upper-case type,
  multi-word bracket control, `include`/`substack` lines, continuation lines, comments with
  backslashes, `event=password-failed`, unknown `event=` values. Classification matches the
  documented grammar; deviations from Linux-PAM only over-report "active" (safe direction for
  a report-only feature). `setup.sh` validates the probe output (one documented token, absolute
  path, no control characters) and treats anything else as `unchecked`. `FAMILY` and
  `SYSCONFDIR` are resolved (`detect_family`, `resolve_pam_dir`) before both `probe_pam_stack`
  call sites. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. The daemon adds two non-blocking `clock_gettime` calls per
  iteration; no new await point or unbounded wait. The setup probe is bounded by
  `run_bounded 5` (timeout with kill-after) and `head -c 65536` per file, at most five files.
  PASS.

### Panic Safety & Fail-Closed
- No new `unwrap`/`expect`/indexing in production code (`stale_buffer_age_ns` uses
  `checked_div`/`unwrap_or`; the probe uses `${words[i]:-}`). A failing boot clock aborts with
  `Unavailable` (never `Allow`, CSG5/CSG6); a boot clock moving backwards counts as a suspend;
  a suspended run with an `Allow` aggregator is rewritten to `Pending` as a backstop.
  `SpoofVetoed` is left as is (already a denial). PASS.

### Test Integrity & Anti-Weakening
- No assertion removed or weakened (step 3). New tests would fail against plausible wrong
  implementations: publication stamp instead of driver stamp (`test_503_published_frame_carries_driver_timestamp`),
  an unclamped future stamp, a stale buffer published or counted as a rejection, forced
  publication on every jump, a missing post-inference suspend check (CSG2 asserts no further
  inference and `Pending`), and a reversed clock read order (CSG8). The suspend tests inject a
  per-test static offset to stay parallel-safe. PASS.

### Memory, Bounds & Secrets
- No new allocation proportional to input in Rust; `BufferMeta` grows by two scalars. Log lines
  carry the device path, counts and uid only: no frame, embedding or credential. The probe reads
  at most 64 KiB per file, skips non-regular files, and never writes. `setup.json` gains a
  constant enum value only. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/` or hook change. New script is strict bash
  (`set -euo pipefail`), executable, read-only, no `eval`, arguments quoted, `read -a` (no glob
  expansion). PASS.

### English-Only Policy
- Code, comments, docs, matrix rows, ADRs and walkthroughs are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/camera-v4l/src/capture.rs:53-75` / `crates/daemon/src/pipeline.rs:16` —
  frames are now stamped with the driver capture time, which UVC sets near the start of frame
  transfer, while the daemon still accepts only frames at most `MAX_FRAME_AGE_NS` (150 ms) old
  and the camera publishes up to `stale_buffer_age_ns` (250 ms floor, 4 intervals at low fps).
  On a slow driver or a low configured `fps` the effective freshness margin shrinks and frames
  may be published but judged stale by the consensus (fail closed, availability only). Consider
  documenting the interaction or a physical-suite check on low-fps cameras.
- **[MINOR]** `scripts/setup.sh` (`read_state`, `pam_stack` key) — an older `setup.sh`
  (downgraded checkout) re-run against a `setup.json` written with the new `pam_stack` key will
  reject it as invalid state. Only affects downgrades; the key is written only while PAM is
  active. Worth a line in `Docs/PACKAGING_AND_PROVISIONING.md` if downgrades are supported.

## 5. Final Verdict

**VERDICT: APPROVED**
