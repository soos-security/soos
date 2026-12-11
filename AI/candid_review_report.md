# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `feat/intruder-alarm-engine` (GitHub #743, part 1b)
- **Base (merge-base)**: `8d8a666ad`
- **Reviewed-Diff-Fingerprint**: `686b3215e957da13974b9222dbae062ce79b1c4bde67dbb6334626ebd0c3bac8`
- **Audited Files**: .agents/skills/dev-workflow/references/project-facts.md, AGENTS.md, AI/ARCHITECTURE.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/auditor_constraints_intruder_alarm_1b.md, AI/walkthroughs/316_intruder_alarm_engine.md, Cargo.lock, Cargo.toml, Docs/GUI_APPLICATION.md, Docs/INTRUDER_CRATE.md, Docs/README.md, Docs/REMOTE_COMPANION.md, crates/gui/Cargo.toml, crates/gui/src/app.rs, crates/gui/src/app/capture.rs, crates/gui/src/feature_control.rs, crates/gui/src/intruder_switch.rs, crates/gui/src/lib.rs, crates/gui/tests/intruder_switch_tests.rs, crates/intruder/Cargo.toml, crates/intruder/src/lib.rs, crates/intruder/src/machine.rs, crates/intruder/src/state_file.rs, crates/intruder/src/strobe.rs, crates/intruder/tests/machine_tests.proptest-regressions, crates/intruder/tests/machine_tests.rs, crates/intruder/tests/state_file_tests.rs, crates/intruder/tests/strobe_tests.rs, crates/remote/Cargo.toml, crates/remote/src/alerts.rs, crates/remote/src/audit.rs, crates/remote/src/config.rs, crates/remote/src/intruder.rs, crates/remote/src/lib.rs, crates/remote/src/main.rs, crates/remote/src/push.rs, crates/remote/src/ring.rs, crates/remote/src/routes.rs, crates/remote/src/server.rs, crates/remote/src/server/intruder_handlers.rs, crates/remote/src/server/ring_handlers.rs, crates/remote/tests/alerts_server_tests.rs, crates/remote/tests/android_app_tests.rs, crates/remote/tests/android_push_tests.rs, crates/remote/tests/battery_server_tests.rs, crates/remote/tests/common/camera.rs, crates/remote/tests/common/harness.rs, crates/remote/tests/common/intruder.rs, crates/remote/tests/intruder_config_tests.rs, crates/remote/tests/intruder_engine_tests.rs, crates/remote/tests/intruder_push_tests.rs, crates/remote/tests/intruder_status_tests.rs, crates/remote/tests/lock_screen_reresolve_tests.rs, crates/remote/tests/offline_server_tests.rs, crates/remote/tests/passkey_visibility_server_tests.rs, crates/remote/tests/push_server_tests.rs, crates/remote/tests/server_tests.rs, scripts/install_remote.sh, tests/invariants/src/intruder_alarm_contract.rs, tests/invariants/src/lib.rs, tests/invariants/src/remote_battery_contract.rs, tests/invariants/src/remote_companion_contract.rs

## 1. Executive Summary

Part 1b adds the pure `soos-intruder` crate (machine, armed-state file codec, strobe timing),
the alarm engine in `soos-remote` (the only ring start without a passkey, fed only from live
lock-screen journal attempts), the read-only `GET|HEAD /api/intruder-alarm` status route, push
alarm counts, the `soos-gui` arm switch, and the ADR amendments. I reviewed the raw diff against
`AI/architect_spec_intruder_alarm.md` (Part 0, 1b, revision 3, owner answers D1–D7, Q1–Q10) and
the auditor constraints C1–C22. The passkey-free start cannot be reached from any HTTP route.
One ring plays at a time. The kill switch leaves the alarm armed but inert. The expiry uses the
monotonic clock. State-file I/O is symlink-safe, FIFO-safe and atomic. No blocking call runs on
the current-thread runtime. The four deviations recorded in walkthrough 316 are justified by the
contract tests and do not weaken the threat model.

I ran these checks: `cargo test --locked -p soos-intruder -p soos-remote --all-features` on the
machine, state-file, strobe, intruder config, engine, status and push binaries (27 + 16 + 3 + 8
+ 29 + 7 + 12 tests, all green); `cargo clippy --locked -p soos-intruder -p soos-remote
--all-targets --all-features -- -D warnings` (clean); `cargo test -p soos-invariants -- ia1b
rmc_s4 rbs_s6 forbid` (34 passed). I found no CRITICAL and no MAJOR finding, and five MINOR or
SUGGESTION items.

**Re-review delta (commit 50427bb, CI fix for `--all-features`).** The `readme-capture` feature's
`SoosApp` literal in `crates/gui/src/app/capture.rs` gains `intruder: None`,
`intruder_paths: FeaturePaths::system()` and `intruder_error: None`. With `intruder: None`,
`render_intruder_row` returns at once, and the capture app never probes or writes the alarm state
(`FeaturePaths::system()` only builds paths). This is a compile fix only, with no behaviour,
security or test change. PASS.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- `grep '^-[^-].*(assert|#[test]|…)'`: **no removed or changed assertion line** in the patch.
- `grep '^+.*(#[ignore|should_panic|tolerance|epsilon)'`: one hit only, line 180 of the auditor
  constraints document (C22 text), not code.
- `mod tests`: none.
- Pre-existing test files modified (diff `8d8a666ad..HEAD`):
  - **M3** `tests/invariants/src/lib.rs`: `"intruder"` appended to the forbid-unsafe list. This
    strengthens the test. Authorized.
  - **M4** `remote_companion_contract.rs::test_rmc_s4_remote_is_a_leaf_crate`: the allow-list
    gains `soos-intruder`. Every other check and the reverse-dependency loop are unchanged.
    Authorized.
  - **M5** `remote_battery_contract.rs::test_rbs_s6_no_new_dependency`: the expected set gains
    `soos-intruder` and the message names #743. The check is still exact set equality.
    Authorized.
  - **11 additive literals** `intruder: soos_remote::config::IntruderConfig::default(),` in the
    `alerts_server`, `android_app`, `android_push`, `battery_server`, `common/camera`,
    `common/harness`, `lock_screen_reresolve`, `offline_server`, `passkey_visibility_server`,
    `push_server` and `server` tests. I verified that each file has exactly one `+` line and no
    `-` line. Authorized.
- **Test 27 rewrite (9ba3244)**, `test_ita9_real_supervisor_unlock_restores_volume`, in a file
  this branch creates. I verified the claim against `git show 9ba3244`:
  - `rig.typos(3)` became three spaced `push_typo` calls.
  - The single flush became 250 ms clock steps, each followed by a bounded real-time look (50 ms)
    for a start in flight.
  - The `Ringing` assertion is the same predicate; only the captured variable changed
    (`control` → `probe`).
  - The assertions that follow (100 %, unlock stop, exact restore, `Stopping(Unlocked)`) are not
    touched.

  The cause given is credible: the real supervisor measures `START_DEADLINE_MS` on the manual
  clock while it fsyncs in real time. Production keeps `spawn_blocking` (C3). This is a timing
  change only, not a weakening.
- The proptest regression file is new and kept.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Passkey-free start unreachable over HTTP (C1).**
  - `trigger` is a private `async fn` of `IntruderRuntime`, called only from `apply`, which only
    the engine loop calls.
  - The `mpsc::Sender` is created in `attempt_channel` and moved into the sink closure only. It
    is not in `Shared`, `ServerState` or any handler-reachable struct.
  - `Shared.intruder` exposes only the `pub(crate)` `snapshot()` to `intruder_handlers`.
  - The status handler never steps the machine, never reads the file, never takes `start_lock`.
  - `RingRequest::new(` appears only in `ring_handlers.rs` and `intruder.rs`, built from
    `ALARM_VOLUME_PERCENT` and `ALARM_DURATION_S`, with a const assert on the ring bounds.
  - `with_intruder_engine_probe` is a library builder that `main.rs` never calls.
  - No route produces a `SourceClass::LockScreen` attempt: attempts come only from the journal
    follower, under the unchanged `is_pushable` live rule. The replay before the first catch-up
    is never live.
  - PASS.
- **One ring at a time and preemption (C8, C9).**
  - Every owner change in the engine happens under `start_lock`. A busy ring that is not ours
    (owner `Find` or `None`) is preempted: `abort_watcher`, then `stop_and_wait` in
    `spawn_blocking` (bounded by `STOP_DEADLINE_MS`), then compare-then-clear of `Find`.
  - The audit line is written only when the owner was `Find`.
  - The kill switch is re-checked after the preemption.
  - `abort_watcher` runs again before `set_owner(Intruder)`, so a leftover find watcher cannot
    stop the alarm. The watcher also breaks when the owner is not `Find`.
  - A find start during the alarm is refused by the unchanged precheck. Stops of the engine
    happen only while the owner is `Intruder`.
  - Scenario tried: a find ring ends naturally and a find start races the engine's owner clear
    within one tick. `run_start` overwrites the owner with `Find`, and the engine then sees
    `owner != Intruder`, so the machine re-arms. PASS.
- **Kill switch armed but inert (C15).** The kill switch is tracked in every state. Arming under
  it is allowed. Failures are ignored as `KillSwitch`. An engage resets the count and stops our
  ring. A release moves the floor. The status reason `kill_switch` takes priority, after
  `engine_failed`. PASS.
- **10-minute expiry (C10, C11).**
  - `mono_ms` comes from a tokio `Instant` against an epoch fixed once in `IntruderRuntime`, so
    it survives a restart. Suspend time is excluded, as spec T3 says.
  - `saturating_sub` with `>= 600_000`, checked before counting.
  - The interval uses `MissedTickBehavior::Delay`.
  - PASS.
- **Deviations in walkthrough 316, judged.**
  1. *A failure's own `now_us` never lowers the floor.* Test 3 requires it. The effect is at most
     one tick after a backward wall-clock step during which failures are `BeforeFloor`. That
     direction misses a count; it can never raise a false alarm. Only root or NTP can step the
     wall clock. Acceptable.
  2. *`Lock{false}` resets only after a `Locked` observation or with a ring in flight.* Counting
     needs `Locked`, so with `Unknown` or `Unlocked` the count is already 0. Only the floor move
     differs. Without this rule, F7 (`lock_state_not_reported`, test 25) could never rise: the
     fresh read made for a failure would make that same failure `BeforeFloor`. Every stop rule
     of D1, Q1 and T1 is kept. Acceptable.
  3. *No `version` watch.* Nothing subscribes to it in 1b (1c polls). There is no behavioural
     effect. Acceptable.
  4. *`setup.sh` not touched.* This leaves a §1b.13 documentation item undone (see finding 1).
- **Config (C20).** The threshold range is checked with the feature off. `password_alerts` is
  checked, then `ring`, after `RingRequiresRpId`. There is no `as` cast. PASS.
- **Push (C16).** The counts are additive and saturating. The keys are present iff the alarm
  notice is not empty, so `activity_payload` is byte-identical. Generic previews are unchanged.
  `note_alarm` returns at once when push is inactive and takes one `std` mutex. PASS.

### PAM Concurrency & Deadlines

- Not affected: `crates/pam` is untouched.
- On the companion's current-thread runtime:
  - The state-file read, the kill-switch stat and the machine steps run inline and are bounded.
  - The ring `start` and `stop_and_wait` run in `spawn_blocking`.
  - Stops use the non-blocking `control.stop`.
  - Logind reads use the bounded `fresh_read`.
  - No `std` mutex guard is held across an `.await`: each machine guard is dropped in its own
    block before the await. Clippy is clean.
- Shutdown: `closing` → the engine stops its own ring (`Shutdown`). `serve` awaits the wrapper
  under `RING_RESTORE_DEADLINE_MS`, aborts it (which cascades through `AbortOnDrop`), and only
  then calls `finish_ring`.
- PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect`, `panic!` or indexing in the new production code. `unwrap_or` and
  `unwrap_or_else(PoisonError::into_inner)` are used throughout.
- A `JoinError` from the start maps to `AudioUnavailable`, which leads to a silent push and a
  re-arm.
- The engine restarts after a panic, and gives up after 5 panics within 60 s. `engine_failed` is
  then visible in the status and an alarm ring is stopped. The engine never ends `serve`.
- An unreadable state file, a missing path, or an engine without alerts all count as
  **disarmed**. That is fail-safe toward "no false alarm", as Q7 and C7 require.
- An unreadable kill-switch flag counts as engaged.
- PASS.

### Test Integrity & Anti-Weakening

See section 2: no assertion was removed, the migrations are authorized, and the test 27 claim
holds. The machine proptest (512 cases) and the engine tests under paused time would fail
against plausible wrong implementations:
- counting while unlocked;
- a missing preemption;
- a stamp-only change detection;
- a find watcher stopping the alarm.

Gap: the auditor's recommended additive T-c test (status over Funnel without a session gives
`403`, `POST` gives `405`) was not written (see finding 4). I verified both by code: the route is
absent from `is_funnel_public`, and `route()` maps `POST` to `MethodNotAllowed`.

### Memory, Bounds & Secrets

- **`read_state`**:
  - opens with `O_NOFOLLOW|O_CLOEXEC|O_NONBLOCK`; `ELOOP` and `ENXIO` map to `NotRegular`;
  - checks with fstat (never `lstat`-then-open): a regular file, the owner uid, `mode & 0o077`,
    the size;
  - reads through `take(257)`, allocates 257 bytes, and re-checks the length after the read;
  - parses with `deny_unknown_fields` and checks the version.
- **`write_state`**:
  - refuses a parent directory not owned by the uid or group- or other-writable, before creating
    anything;
  - uses a unique temp name (`pid.nanos.attempt`), created with `create_new` + `0600` +
    `O_NOFOLLOW`, with at most 3 attempts;
  - re-checks the uid and mode with fstat, writes, fsyncs and renames, then fsyncs the
    directory;
  - removes the temp file on error, and never chmods or calls `create_dir_all`.
- **GUI**: refuses as root before computing any path; writes only the state file; probes
  `remote.toml` through the bounded `O_NOFOLLOW|O_NONBLOCK` user-file read.
- **The attempt channel** is bounded at 32 and uses `try_send`, with a rate-gated drop line.
- **Audit lines** are field-less static callsites. `ArmSource` is the only parameter. No path,
  account, count, volume or device appears in them. The `debug!(?error)` prints only the
  path-free `RingError` enum.
- **The status document** carries no time, account, source or path.
- PASS.

### Supply Chain & Automation

- The new crate depends on `serde`, `serde_json`, `thiserror` and `libc` (flag constants only,
  under `#![forbid(unsafe_code)]`).
- Dev-dependencies: `nix`, `tempfile`, `proptest`.
- No new external crate. `Cargo.lock` gains only the package and its consumer edges.
- `install_remote.sh` adds commented template lines only.
- No workflow change.
- PASS.

### English-Only Policy

I scanned every added line for non-English text. Only typographic symbols (→, ≤, µ, §) and
English prose remain. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/setup.sh` (not in the diff): spec §1b.13 asks for commented
  `intruder_alarm` lines in the `setup.sh` template, and that item is left owed in walkthrough
  316 §7. More importantly, `setup.sh` rewrites `remote.toml` from `COMPANION_KEYS` and
  `CARRIED_KEYS` only. A rerun of setup therefore silently drops an owner's
  `intruder_alarm = true` and `intruder_alarm_threshold`. The alarm then turns off, and the GUI
  row disappears without a word. This does not affect the owner's NixOS host. Track it for 1c:
  carry the two keys, validated, the way `CARRIED_KEYS` are carried, without ever turning them
  on.
- **[MINOR]** `crates/remote/src/intruder.rs:367-371`: when `trigger` runs while our own previous
  alarm ring is still `Stopping`, `control.start` fails. That gives `ring failed` and a
  `silent: 1` push ("could not ring") although the ring had just played. The window is a few
  milliseconds: a disarm, re-arm and threshold failures within one stop. The case is harmless
  but misleading. Optionally, wait for `Idle` with `stop_and_wait` in that branch too.
- **[MINOR]** `crates/remote/src/intruder.rs:225-229`: a disarm caused by a deleted state file
  (`Ok(None)`) writes no `disarmed` audit line, because the source is unknown. Unreadable states
  are audited; plain deletion is silent. That is consistent with the documented same-uid
  residual, but a fixed `intruder alarm disarmed source=file` line (or a reuse of the unreadable
  line) would make a silent disarm visible in the journal.
- **[SUGGESTION]** `crates/remote/tests/intruder_status_tests.rs`: add the auditor's T-c test.
  `GET /api/intruder-alarm` over Funnel without a session should give `403 login_required`, and
  `POST` should give `405`. Both hold today by code.
- **[SUGGESTION]** `crates/gui/src/app.rs:531-536`: `probe_intruder` runs on the UI thread when
  a `Refreshed` outcome arrives, instead of inside the runner's snapshot. The reads are bounded
  and non-blocking, and run once per refresh, so this is acceptable. Folding the probe into
  `FeatureSnapshot` would keep all file I/O off the UI thread.

## 5. Final Verdict

**VERDICT: APPROVED**
