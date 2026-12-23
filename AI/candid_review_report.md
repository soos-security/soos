# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/lost-mode-persistent-lock`
- **Base (merge-base)**: `c5a55a98`
- **Reviewed-Diff-Fingerprint**: `8ca6fb4633227c07428355ed01df188ca565d7048feed62b118b461638d401ae`
- **Audited Files**: AI/ARCHITECTURE.md, Docs/IPC_PROTOCOL.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_lost_mode_v2.md,
  AI/walkthroughs/473_lost_mode_persistent_lock_on_arming.md, Docs/DAEMON.md, Docs/PRESENCE_CORE_CRATE.md,
  Docs/REMOTE_COMPANION.md, crates/admin-cli/src/{args,lost_mode,main}.rs,
  crates/admin-cli/tests/it/{lost_mode_cli_tests,lost_mode_persistence_cli_tests,main}.rs,
  crates/daemon/src/{dead_man,dispatcher,lib,lost_mode_guard,main}.rs,
  crates/daemon/tests/it/{lost_mode_guard_tests,main}.rs, crates/presence-core/src/{lost_mode,switch}.rs,
  crates/presence-core/tests/it/{lost_mode_persistence_tests,main}.rs, crates/remote/src/{server,unlock_permit}.rs,
  crates/remote/tests/common/{intruder,ring}.rs,
  crates/remote/tests/it/{lost_mode_other_routes_tests,lost_mode_unlock_refusal_tests,main}.rs,
  nix/module.nix, packaging/soos-daemon.service, tests/invariants/src/{lib,lost_mode_persistence_contract}.rs

## 1. Executive Summary

**Re-review (second pass, same day).** Against the previous approved fingerprint `1d4c0b94…`, only two
files changed, both documentation: `AI/ARCHITECTURE.md` §2 invariant 6 (now: cleared only by root,
persistent under `/var/lib/soos/latch`, arming locks the seat sessions, tap/key/remote unlock refused,
ring/intruder/locate/lock untouched; this closes former MINOR 3) and `Docs/IPC_PROTOCOL.md` §17 and §19
(lost mode or an expired dead-man window is checked first and answers `Unavailable`/`PolicyRefused`,
`soos-remote` maps it to `403 unlock_disabled`, an older companion fails closed with `503`). Every
other file hunk is byte-identical to the reviewed patch (compared per file). The new text matches the
code: `lost_mode_refuses()` runs first in both handlers and `permit_of` maps the pair to `LostMode`.
The §19 row's "(no state read or written)" refers, like the hwkey row below it, to the shared
rate-limit state; strictly the latch is probed and an expired dead-man rule may arm it (SUGGESTION
only). Former MINOR 1 and 2 and SUGGESTIONS 4 and 5 are accepted by the author as residuals listed
in the PR body.

GitHub #908 PR 1: the lost-mode latch moves to the persistent `/var/lib/soos/latch` (probed together
with the legacy `/run/soos` latch, fail closed in both), a runtime latch is adopted at start, a 1 Hz
Tokio task locks the seat sessions on an observed arming (at most 3 bounded attempts), the daemon
refuses request kinds 5 and 8 first while armed (`Unavailable`/`PolicyRefused`), and the companion maps
that pair to the existing `403 unlock_disabled`. The dead-man rule now treats a root clear as an owner
success so the clear sticks. Every change only adds restrictions; no path disarms except the root CLI.
No CRITICAL or MAJOR defect found. Minor robustness and documentation drift items are listed below.

## 2. Test Changes

Mechanical listing on `target/candid_diff.patch`:
- Removed/changed assertions (`^-...assert|#[test]|proptest|should_panic`): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance/epsilon): **none**.
- Inline `mod tests` changes: **none**.
- Modified existing tests: `crates/admin-cli/tests/it/lost_mode_cli_tests.rs`
  (`test_pphy02_cli_status_reports_not_armed_by_default`, `test_pphy02_cli_status_json_reports_armed_field`)
  gain only `--state-dir <same tempdir>`; assertions unchanged. Justified by owner decision 1 of 2026-12-23
  (authorized migration, spec §7 item 3); it is at least as strict (it stops probing the host path).
- Test helpers `crates/remote/tests/common/{intruder,ring}.rs` gain optional `lost_mode`/`unlock_permit`
  wiring defaulting to `None` (no behaviour change for existing tests).
- New tests: LMV1–LMV16 (presence-core, daemon, admin-cli, remote, invariants), including a proptest of
  the lock edge, both request kinds against every key mode, the legacy runtime latch and an odd entry.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Arming fallback: persistent create fails (not `AlreadyExists`) → runtime create → `ArmedUntilReboot`;
  both fail → first error; dispatcher/dead-man log it. `AlreadyArmed` in runtime after a failed state
  create returns `AlreadyArmed` (latch still engaged). PASS.
- Lock edge: `new(true)` never locks; transition arms 3 attempts; `lock_result(false)` with attempts left
  keeps `pending`; `observe(false)` resets. Traced 0/1/3/4 failures. PASS.
- Dead-man clear detection: `seen_engaged` swapped under `enforce_serial`; clear → `record_success`
  before the expiry check, so no immediate re-arm; next expiry re-arms (test LMV6). Clearing while the
  daemon is stopped is not observed (documented limitation). PASS.
- Companion: `(Unavailable, PolicyRefused)` was previously `Protocol` (503); no other daemon path of
  kinds 5/8 emits that pair (checked `handle_remote_unlock_permit`/`_gate` and steps before 6d''), so
  the new mapping cannot mislabel another refusal. Permit is always wired in `remote/src/main.rs:807`.
  Neither interval nor caller failure is recorded. PASS.
- State directory: unit `UMask=0077` makes `DirBuilder` produce `0700`; the explicit `fchmod(0750)` fixes
  it; `CAP_CHOWN` is in both bounding sets so the regroup to `soos` succeeds; `Group=soos` already gives
  the group on create. PASS.
- FINDING (MINOR 1): `main.rs` wires `with_state_dir(LOST_MODE_STATE_DIR)` even when
  `prepare_state_dir` refused it (symlink / foreign owner); `arm()` then writes through the refused path
  (only the final component is `O_EXCL`), whereas the CLI falls back to the runtime latch. Reachable only
  by root (parent `/var/lib/soos` is `0755 root`), so defence in depth only.
- FINDING (MINOR 2): the state directory is a hard-coded host path, not derived from configuration,
  unlike the runtime latch (which deliberately follows `socket_dir` so harness daemons never reach the
  real `/run/soos`). A non-root dev/harness daemon now probes and tries to create the host's
  `/var/lib/soos/latch`; on a host with soos installed and a user outside `soos`, the probe hits
  `EACCES` and fails closed (face refused). Fail-closed, so not a security issue.
- RESOLVED (former MINOR 3): `AI/ARCHITECTURE.md` §2 invariant 6 still says the latch is "cleared only by root or
  a reboot"; spec §7 item 7 asks for every such clause to be amended.

### PAM Concurrency & Deadlines
`crates/pam` untouched; PAM never reads the latch (the daemon gates `Auth`). Lock task bounded by
`LOST_MODE_LOCK_TIMEOUT_MS` via `tokio::time::timeout`; poll is a stat. PASS.
SUGGESTION 4: the task runs blocking `symlink_metadata`, `std::sync::Mutex` (`enforce_serial`) and, on a
clear, the stamp write on a Tokio worker every second; bounded local I/O, but `spawn_blocking` would be
cleaner.

### Panic Safety & Fail-Closed
No `unwrap`/`expect`/indexing in new production code (`PoisonError::into_inner`, `unwrap_or`). Any stat
error in either location → engaged. Lock failure never touches the latch. No path from an error to
`Allow`; refusal precedes key mode and shared limit. PASS.

### Test Integrity & Anti-Weakening
See §2. New tests fail against plausible wrong implementations (e.g. checking only one location,
refusing only kind 5, locking at start, re-arming after clear). PASS.

### Memory, Bounds & Secrets
No file content read; logs carry kinds/counts only (no path, no session id in daemon warnings; the CLI
prints its own path to root). Latch mode `0640` masked to `0600 root:soos`; directory `0750`; never wider.
`O_DIRECTORY|O_NOFOLLOW|O_CLOEXEC` descriptor for checks and `fchmod`/`fchown`. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/` or script changes. Unit files: comment-only changes; nothing
widened (pinned by LMV11). PASS.

### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/main.rs:207-222` — when `prepare_state_dir` returns `Err`, still wiring
  the refused directory as the arming target; consider leaving `state_dir` unset (runtime-only arming,
  probe still both) to match the CLI's fallback.
- **[MINOR]** `crates/daemon/src/main.rs:210,222` — `LOST_MODE_STATE_DIR` is not configurable, so harness
  and dev daemons with a custom `socket_dir` reach the host's real state directory; consider a
  `[lost_mode] state_dir` (default the constant) or deriving it from configuration.
- ~~**[MINOR]** `AI/ARCHITECTURE.md:51` — amend "cleared only by root or a reboot"~~ — fixed in this revision.
- **[SUGGESTION]** `Docs/IPC_PROTOCOL.md` §19 lost-mode row — "(no state read or written)" could say "no
  rate-limit state", since the latch is probed and an expired dead-man rule arms it.
- **[SUGGESTION]** `crates/daemon/src/lost_mode_guard.rs:139-141` — run the per-tick probe/enforce in
  `spawn_blocking`.
- **[SUGGESTION]** `AGENTS.md` crate-size figures: `daemon` `src/` is now ~19,320 lines (~680 below the
  BL7 threshold); refresh the figure and keep PR 2 logic outside the daemon as the spec says.

## 5. Final Verdict

**VERDICT: APPROVED**
