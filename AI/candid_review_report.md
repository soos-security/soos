# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/sonar-presence-integration`
- **Base (merge-base)**: `e0a52290`
- **Reviewed-Diff-Fingerprint**: `1219c92ffc88b3ea21fe156754b37804833163135857d5e5b1125e25a5443121`
- **Audited Files**: `.github/workflows/fuzz.yml`, `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/449_sonar_presence_integration.md`, `Cargo.lock`,
  `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/PRESENCE_CORE_CRATE.md`, `Docs/SONAR_CRATE.md`,
  `Docs/SONAR_HELPER_CRATE.md`, `crates/daemon/src/{config,dispatcher,lib,main,sonar_report}.rs`,
  `crates/daemon/src/presence/worker.rs`, `crates/daemon/src/presence/worker/{absence_lock,sonar}.rs`,
  `crates/daemon/tests/it/{main,presence_sonar_tests,sonar_intake_tests}.rs`,
  `crates/presence-core/src/{lib,skip_reason,sonar}.rs`,
  `crates/presence-core/tests/it/{main,sonar_scheduler_tests}.rs`, `crates/protocol/fuzz/{Cargo.toml,README.md}`,
  `crates/protocol/fuzz/fuzz_targets/decode_sonar_report.rs`, `crates/protocol/src/{lib,sonar}.rs`,
  `crates/protocol/tests/sonar_report_tests.rs`, `crates/sonar-helper/Cargo.toml`,
  `crates/sonar-helper/src/{cli,lib,link,main}.rs`, `crates/sonar-helper/tests/it/{link_tests,main}.rs`,
  `tests/invariants/src/{lib,sonar_presence_contract}.rs`

## 1. Executive Summary

**Re-review (round 2).** This round covers the full diff at `0be7fd17`. That is the first review's
diff (`6220d9bc`) plus the fix commit "fix(sonar): ask the sonar after every non-camera check",
which addresses all four earlier findings.

1. `link.camera_needed` now runs inside `absence_sample` and returns
   `Err((SonarCameraOff, keep = true))`. It runs only after the opt-in, template, account,
   lid-closed, PAM-priority and camera-trust checks, and just before `wake_camera`. With the sonar
   off, `self.sonar` is `None`. Both the moved call and the `new_period` reset sit behind
   `if let Some`, so the camera-only watch is unchanged: same calls, same order, same skips. The
   "sonar off = bit-for-bit" claim holds, and the new
   `test_spi8_closed_lid_with_present_is_the_camera_only_watch` compares an on and an off watcher
   tick for tick.
2. The helper now opens one connection per report (connect, write 13 bytes, close). It no longer
   holds one of the two per-UID permits between reports. The per-connection `seq` is now
   documented as an order check only, not a replay guard. That is acceptable, because storage is
   keyed by the `SO_PEERCRED` UID.
3. The connect runs on a short-lived thread, bounded at 250 ms.
   - **Threads:** an `AtomicBool` swap allows at most one connect thread at a time. A connect that
     never returns blocks only further sends, which fails safe to the camera-only watch. Threads
     cannot accumulate.
   - **File descriptors:** a connection made after the sender stopped waiting has a dropped
     receiver, so `try_send` fails and the stream is closed at once. A connection that finishes
     just before the receiver drops is buffered in the channel and closed when the channel drops.
     At most one pending fd exists, and none leak.
   - **Bounds:** the write is bounded at 250 ms. `Drop` waits at most 1 s, using a `DoneSignal`
     that also fires on unwind, and joins only a finished thread.
4. The `Disabled` and `PeerNotAllowed` refusals are logged as `warn` again, through
   `log_rejection` and with the UID and reason only.

The SPI11 order contract was rewritten in this unmerged PR and is stricter: it asserts
due < sample < lid < trust < consult < wake, and exactly one consult. No merged test was touched.
Targeted suites pass after touching the sources:
- protocol: 7;
- presence-core: 10 + 106;
- daemon `it -- sonar`: 18;
- sonar-helper: 44;
- invariants `sonar`: 14.

No new findings. The round-1 analysis below still applies, apart from the resolved items marked in
§4.


GitHub #819 PR 3 wires the user-level sonar helper's verdicts into the root daemon. It adds a one-way
13-byte frame (tag `0xA4`) on the existing socket, an admission path in the dispatcher, a per-UID
board, and a pure scheduler in `soos-presence-core`. That scheduler may only skip a camera sample on
a due tick of the #811 absence watch. I tried to find an unlock path, a lock that is never taken, a
mis-routing, a skipped admission step, and an unbounded resource. I found none. The sonar cannot
produce a watch sample. `StayOff` needs a fresh (≤ 3 s, `CLOCK_BOOTTIME`, daemon-side receive time)
`Present` and a camera owner match less than `sonar_max_unconfirmed_s` ago. A camera miss clears the
confirmation, so a forged `Present` delays a lock by at most the bound. With the sonar off,
`ConnectionDispatcher.sonar` and `PresenceWorker.sonar` are `None`. The only observable change for a
`0xA4` frame is its log line. Targeted suites pass. I found three MINOR items and one SUGGESTION, and
none of them blocks the merge.

## 2. Test Changes

Mechanical listing of `target/candid_diff.patch`:
- Removed or changed assertions (`^-` lines with assert/test attributes): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none**. The single grep hit
  is the word "tolerates" in the ADR text of `AI/DECISIONS.md`, not test code.
- Inline `mod tests` changes: **none**.
- Test files touched (all additions): `crates/protocol/tests/sonar_report_tests.rs` (new),
  `crates/daemon/tests/it/{presence_sonar_tests,sonar_intake_tests}.rs` (new),
  `crates/daemon/tests/it/main.rs` (+2 `mod` lines),
  `crates/presence-core/tests/it/sonar_scheduler_tests.rs` (new),
  `crates/presence-core/tests/it/main.rs` (doc comment + `mod` line),
  `crates/sonar-helper/tests/it/{link_tests,main}.rs` (new / +1 `mod`),
  `tests/invariants/src/{lib.rs,sonar_presence_contract.rs}` (new module). No existing test was
  weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Dispatcher routing.** `decode_client_message` already treats every last byte `>= 0x80` as a tag
  and refuses `0xA4` as `UnknownTag`. A legacy untagged frame always ends below `0x80`. So routing
  payloads that end in `0xA4` to `decode_sonar_report` cannot capture a valid `Request` or `Event`.
  Normal messages never reach the new branch. **PASS**.
- **Skipped admission steps.** The sonar branch runs after the connection permit (per-UID cap,
  subordinate bucket, root origin), the `max_requests_per_connection` and lifetime caps, and the
  bounded frame read under `connection_timeout`. It returns before Step 5+, which only applies to
  `Request`/`Event`. The auth-reserved connection is refused explicitly. Root and subordinate peers
  are refused. A sonar report gets no answer, no attempt, no camera wake and no session call. **PASS**.
- **Restrict-only.** `CameraPlan` has only `Sample`/`StayOff`. `SonarLink::camera_needed` returns
  early with `SkipReason::SonarCameraOff`, before `absence_sample`. Nothing is recorded in
  `AbsenceWatch`, and `last_seen_ns` still moves only on camera `Seen`. A lock is therefore always a
  camera `Missed` decided by `watch.record`. The extra delay is bounded by `max_unconfirmed_s`
  (≤ 300 s, validated at startup) plus one tick. The locked-session scan path does not reference
  `self.sonar` (SPI8 / SPI11). **PASS**.
- **Period changes.** `follow()` sets `last_sample_ns = None`, so the first tick of a new period is
  always due, and the `new_period` → `link.reset()` reset cannot be skipped by `NotDue`. The
  worker-wide watch reset also resets the link. A different UID's period cannot inherit a
  confirmation. **PASS**.
- **Clocks.** The scheduler and the board both use daemon `CLOCK_BOOTTIME`, and the client sends no
  timestamp. A future-dated report or confirmation (`checked_sub` = `None`) samples. A boot-clock
  failure samples (`camera_needed` → `true`) or clears the confirmation (`record_camera`). **PASS**.
- **Config.** `sonar_enabled` without `absence_lock = "on"` is a startup error. Range `10..=300` is
  enforced both in the file parser and in `SonarConfig::validate`. Unknown `*sonar*` keys anywhere in
  the TOML are a hard error that names the sanitized key path, never the value. In `main.rs` the
  board exists only with sonar, presence and session enforcement all on. **PASS**.
- See MINOR-1 (lid-closed ordering) and MINOR-2 (per-UID connection permit).

### PAM Concurrency & Deadlines
- The diff does not touch `crates/pam`. The PAM module never sends or receives the frame (SPI11).
  The auth-reserved permit is unchanged. **PASS**.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing in the new production code. The decoders use slice pattern
  `try_from` and `split_last`. A poisoned board lock reads as "no report" (camera samples). The
  seat-check timeout or a join error is refused as `NoLocalSession`. No error path leads to
  `StayOff` or to any `Allow`. **PASS**.

### Test Integrity & Anti-Weakening
- I checked whether a scheduler that always returns `StayOff` would pass. It would fail
  `test_spi3_*` (NoReport/Stale/verdict/NotConfirmed), `prop_spi4_*` and
  `test_spi8_forged_present_cannot_prevent_the_lock`, because `locked` would stay false. A dispatcher
  that admitted everything would fail `test_spi9_*` (sonar off, no seat, sequence, quota).
  The tests are not vacuous. **PASS**.
- Executed (shared target, build lock):
  - `soos-protocol --test sonar_report_tests`: 7 passed.
  - `soos-presence-core`: 10 + 106 passed.
  - `soos-daemon --test it -- sonar`: 17 passed.
  - `soos-sonar-helper`: 43 passed.
  - `soos-invariants --lib -- sonar`: 14 passed.
- Flaky `presence_intent_tests::test_dbi20_*`: the diff changes the worker only inside
  `absence_watch` when `self.sonar` is `Some`, plus a `None` field and a reset call. It does not
  plausibly affect the intent path's timing.

### Memory, Bounds & Secrets
- **Frame size.** `read_client_frame` keeps `MAX_MESSAGE_SIZE`, and the body is a strict 8 bytes.
- **Bounded state.** The board holds at most 8 UIDs (LRU) and the quota tracks at most 16 UIDs. Each
  connection stores one `Option<u32>`.
- **Seat-check load.** The seat check uses the same `spawn_blocking` plus 250 ms pattern as the
  existing event path. The per-UID quota is charged before the scan, so there are at most about 8
  scans/s per real account (subordinate UIDs are refused earlier).
- **Replay and seq.** The seq rule is per connection, so a replay across connections is possible.
  It is acceptable: storage is keyed by the `SO_PEERCRED` UID, so only that UID can speak for itself.
- **Logs.** Logs carry the UID, the verdict class and the refusal reason only. The unknown cause is
  dropped, and no level, sample or time is logged. **PASS**.

### Supply Chain & Automation
- `fuzz.yml` only adds `decode_sonar_report` to the existing matrix. No new action, permission or
  interpolation. The fuzz target is registered in `fuzz/Cargo.toml` and its assertions are sound.
  `soos-protocol` is added to `soos-sonar-helper` as a dev-dependency only (`Cargo.lock` +1).
  **PASS**.

### English-Only Policy
- No non-ASCII French text found in the patch. Code, docs, matrix and walkthrough 449 are in
  English. Matrix IDs SPI1–SPI12 are unique, and walkthrough 449 is unique. **PASS**.

## 4. Detailed Findings & Action Items

All four round-1 items below are **RESOLVED** in `0be7fd17`; no open findings.

- **[MINOR]** `crates/daemon/src/presence/worker/absence_lock.rs:125`. The sonar gate runs before
  `absence_sample`, so on a `StayOff` tick these checks are skipped for up to `max_unconfirmed_s`:
  - the cheap lid-closed check (`:200`, `Missed(LidClosed)` → lock);
  - the opt-in, template and account checks;
  - the camera-trust checks.

  An owner who closes the lid and walks away while the built-in microphone hears a stable echo is
  locked up to the bound later, instead of at `absence_lock_delay_s`. This stays within the
  documented bound, so it does not block. Consider evaluating `lid_closed` (and the non-camera
  refusals) before consulting the sonar in a follow-up.
- **[MINOR]** `crates/sonar-helper/src/link.rs:199` and `Docs/IPC_PROTOCOL.md:528`. The helper holds
  one persistent connection that the 1 s heartbeat never lets idle out. It therefore permanently
  takes one of the owner's `DEFAULT_MAX_CONNECTIONS_PER_UID` = 2 permits. While the sonar runs, a
  second persistent user client (GUI preview, lock-state poller) leaves no regular slot. Other
  clients are then refused with "Connection limit reached" warnings (`Auth` still has its reserve,
  so this fails closed). The ADR and docs do not mention this permit budget. Document it, or
  consider connect-per-burst.
- **[MINOR]** `crates/sonar-helper/src/link.rs:199/164`. `UnixStream::connect` is blocking and has no
  timeout; it can block when the listen backlog is full. `Drop` joins the thread, so helper shutdown
  could hang on a saturated daemon. The monitor loop is never blocked, because the mutex is released
  before the connect.
- **[SUGGESTION]** `crates/daemon/src/dispatcher.rs:1285`. With the sonar off, a well-formed `0xA4`
  frame used to log `warn` "Rejected client message". It now logs `debug` "Sonar report refused:
  disabled". The connection is still closed with no answer, so behaviour is otherwise identical.
  Consider keeping `warn` for the `Disabled` and `PeerNotAllowed` refusals, so probing stays visible.

## 5. Final Verdict

**VERDICT: APPROVED**
