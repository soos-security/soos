# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `chore/unit-hardening`
- **Base (merge-base)**: `a143503`
- **Reviewed-Diff-Fingerprint**: `ddbf989b091e0258dd840f4cb0dcfa63841e5ccde04e3caca9587addf28a58ea`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_unit_hardening.md`, `AI/walkthroughs/270_unit_hardening.md`,
  `Docs/MEMORY_PROTECTION_AND_SWAP.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/daemon/Cargo.toml`, `crates/daemon/src/main.rs`,
  `crates/daemon/src/mlock.rs`, `crates/daemon/tests/core_dump_protection_tests.rs`,
  `crates/daemon/tests/systemd_hardening_tests.rs`, `crates/remote/Cargo.toml`,
  `crates/remote/src/config.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`,
  `crates/remote/src/process_guard.rs`, `crates/remote/tests/config_permission_tests.rs`,
  `crates/remote/tests/process_guard_tests.rs`, `packaging/soos-daemon.service`,
  `packaging/soos-remote.service`, `tests/docker/systemd_unit_acceptance_test.sh`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/unit_hardening_contract.rs`

## 1. Executive Summary

Rebind after a fifth rebase from `a018b15` onto `a143503` (adds only #660, batch 4: remote
reach gates in `crates/remote`, the kill switch and docs). This review covers the conflict
resolution; the batch content was approved at `84b9a28` and is unchanged. The filtered diffs
`git diff a018b15 84b9a28` and `git diff a143503 HEAD` (the two report files excluded;
context, `@@`, `index`, header and blank-only lines dropped) are byte-identical (994 lines
each). The earlier branch commit removing a blank line between two ADR entries of main no
longer appears in the diff (blank-only, no entry text changed).

Overlap with #660: it changed `crates/remote/src/config.rs` (`RemoteGates`, the
`allow_lock`, `allow_lock_funnel` and `camera_view_unlocked` keys, `LoadedConfig.gates`),
`crates/remote/src/lib.rs` (`KILL_SWITCH_PATH`, `MIN_LOCK_INTERVAL_MS` doc) and
`crates/remote/src/main.rs` (gates threaded into `run_service`/`run`, `with_gates`,
`with_kill_switch_path`). These hunks auto-merged with the branch's. Interaction checked:
- The gate keys are parsed in `parse_config_with_android`, which runs only after the batch 15
  `O_NOFOLLOW`, owner/mode and directory checks in `load_config_with_android_for_uid`; an
  insecure `remote.toml` is refused before any gate is read, so a forged file cannot widen
  the gates. The `uid` used is `getuid()`, the same uid the service checks for its stores.
- `main` still calls `disable_core_dumps()` first, before the root refusal and the two config
  reads; the `(android, gates)` tuple change is after it.
- The kill switch read of `/etc/soos/disabled` is a plain stat/open, allowed by
  `SystemCallFilter=@system-service`; `soos-remote.service` has no `Protect*`/`*Paths=`
  directive that would hide `/etc`. #660 did not touch `packaging/soos-remote.service`.
- `crates/remote/src/lib.rs`: `pub mod process_guard;` and `KILL_SWITCH_PATH` are disjoint.

Conflict resolution (registers and the two reports only):
- `AI/DECISIONS.md`: main's batch 4 ADR "Remote Passkey Reach: Camera While Locked, Kill
  Switch, Per-Caller Lock and Unlock Limits" kept verbatim, the batch 15 ADR "Unit Sandboxing
  and Core-Dump Protection" appended once after it; no main line removed.
- `AI/VERIFICATION_MATRIX.md`: main's rows kept, the branch's UHD1-UHD12 rows present once.
- `tests/invariants/src/lib.rs`: `unit_hardening_contract` registered once; no main line
  removed.
- `AI/plan_evaluator_report.md`, `AI/candid_review_report.md`: branch side.

Test run on the rebased head (`CARGO_TARGET_DIR` outside the worktree):
`cargo test -p soos-remote --all-features` 511 passed, 0 failed over 52 test binaries
(`config_permission_tests`, `process_guard_tests` and #660's `remote_reach_tests` included);
`cargo test -p soos-invariants` 990 passed, 0 failed. No test was modified by the
resolution. The findings and verdict of the previous review below carry over unchanged.

Previous rebind (onto `a018b15`):

Rebind after a fourth rebase from `5cdd9c8` onto `a018b15` (adds only #658, batch 7: install,
uninstall, purge and update lifecycle). This review covers the conflict resolution; the batch
content was approved at `6b0871a` and is unchanged. The filtered diffs `git diff 5cdd9c8
6b0871a` and `git diff a018b15 HEAD` (the two report files excluded; context, `@@`, `index`,
header and blank-only lines dropped) are byte-identical.

Overlap with #658: it touched `packaging/arch/soos.install`, `packaging/debian/postinst`,
`packaging/debian/postrm`, `packaging/rpm/soos.spec` and the uninstall/setup scripts, but no
`packaging/*.service` unit and no tmpfiles file. `packaging/soos-daemon.service` and
`packaging/soos-remote.service` therefore carry exactly the batch 15 hardening approved before;
the maintainer scripts only enable, stop or disable the units by name and do not interact with
the sandboxing directives.

Conflict resolution:
- `tests/invariants/src/lib.rs`: main's `install_lifecycle_contract` registration kept, the
  branch's `unit_hardening_contract` appended after it; each registered once.
- `AI/DECISIONS.md`: main's batch 7 ADR "Uninstall, Purge and Update Lifecycle" kept verbatim,
  the batch 15 ADR "Unit Sandboxing and Core-Dump Protection" appended once after it. A branch
  commit removes the stray blank line that sat between two ADR entries on main (blank-only, no
  entry text changed).
- `AI/VERIFICATION_MATRIX.md`: main's ILC1-ILC12 rows and the branch's UHD1-UHD12 rows each
  present once.
- `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/REMOTE_COMPANION.md`: auto-merged; both sides'
  text present (the filtered diff is identical to the approved one).
- `AI/plan_evaluator_report.md`, `AI/candid_review_report.md`: branch side.

Test run on the rebased head (`CARGO_TARGET_DIR` outside the worktree):
`cargo test -p soos-invariants` 986 passed, 0 failed (UHD5, UHD7-UHD9, UHD11, which pin the
unit files, and the ILC contract included). No test was modified by the resolution. The
findings and verdict of the previous review below carry over unchanged.

Previous rebind (onto `5cdd9c8`):

Rebind after a third rebase from `cac8d60` onto `5cdd9c8` (adds #651 batch 2, #649 batch 3,
#650 batch 10, #659 batch 11 and #656 batch 1). This review covers the conflict resolution;
the batch content was approved before and is unchanged. Per changed path, the added and removed
lines of `git diff cac8d60 40f9b95` and `git diff 5cdd9c8 HEAD` are identical (context lines
dropped) for every path except the two report files, which are overwritten by design.

Conflict resolution, hunk by hunk:
- `crates/remote/src/lib.rs`: main added `pub mod logging;` and `pub mod passkey_watch;`
  (batch 1), the branch adds `pub mod process_guard;`. All three kept, alphabetical order.
- `packaging/soos-remote.service`: main added `UnsetEnvironment=RUST_LOG` with its comment
  (batch 1, RPV7, pinned by `remote_passkey_visibility_contract`); the branch adds
  `LimitCORE=0`, `MemorySwapMax=0`, `SystemCallFilter=@system-service`,
  `SystemCallErrorNumber=EPERM`, `RestrictNamespaces=yes` (UHD8). Both blocks kept, main's
  first. `UnsetEnvironment=` is a manager-side environment directive: it implies no
  `PrivateUsers=` (UHD9 deny list still passes) and does not interact with the seccomp filter.
- `tests/invariants/src/lib.rs`: main registered `remote_tailnet_identity_contract`,
  `pam_success_done_contract` and `remote_passkey_visibility_contract`; the branch registers
  `unit_hardening_contract`. All four kept, each once, blank line between registrations.
- `AI/DECISIONS.md`: main's five 2026-11-20 ADRs (batches 2, 3, 10, 11, 1) kept verbatim, the
  batch 15 ADR "Unit Sandboxing and Core-Dump Protection" appended once after them.
- `AI/VERIFICATION_MATRIX.md`: main's sections `remote-tailnet-identity`,
  `setup-remote-defaults`, `pam-success-done`, `enrollment-account-binding` and
  `remote-passkey-visibility` kept, then a blank line and the `unit-hardening` section
  (UHD1-UHD12). Each section heading appears exactly once and is preceded by a blank line.
- `AI/plan_evaluator_report.md`, `AI/candid_review_report.md`: branch side.

Behaviour of both batches after the merge:
- `soos-remote` `main`: batch 1's fixed `service_filter()` tracing init stays first (as the
  env-filter init was before), then batch 15's `disable_core_dumps()` precedes the root refusal,
  argument parse and configuration load (UHD7 passes). No secret is read before the guard.
- Batch 1's passkey watch writes its baseline file next to the credential store with ordinary
  file I/O, its activity push uses the existing sender client socket, and the journal reader
  still `execve`s `journalctl`: all inside `@system-service`. `UMask=0077` is unchanged. The
  baseline file is not `remote.toml`, so batch 15's `O_NOFOLLOW` / mode / owner checks on the
  configuration do not touch it; batch 1's `resolve_passkey_baseline_path` merged cleanly
  beside batch 15's loader changes in `config.rs`.
- `Docs/REMOTE_COMPANION.md` auto-merged with both the `UnsetEnvironment=RUST_LOG` note and
  the seccomp / `LimitCORE` / `MemorySwapMax` section.

Test runs on the rebased head (`CARGO_TARGET_DIR` outside the worktree):
`cargo test -p soos-remote --all-features` 51 suites, 502 passed, 0 failed, 0 ignored
(including `process_guard_tests`, `config_permission_tests`, `log_filter_tests`,
`passkey_watch_tests`, `passkey_visibility_server_tests`, `activity_push_tests`);
`cargo clippy -p soos-remote --all-targets --all-features -- -D warnings` clean;
`cargo test -p soos-invariants` 961 passed, 0 failed (UHD5, UHD7-UHD9, UHD11 and the RPV
contract included); `cargo fmt --all --check` clean. No test was modified by the resolution.
The findings and verdict of the previous review below carry over unchanged.

Previous rebind (onto `cac8d60`):


Rebind after a second rebase from `0cd12be` onto `cac8d60` (adds #657, the macOS port move:
docs, ADR, matrix rows MSR1-MSR4 and invariant tests, no Linux runtime code). The filtered diff
`git diff 0cd12be d2cf886` and `git diff cac8d60 HEAD` (this report excluded; context, `@@`,
`index` and header lines dropped) are identical: 1305 changed lines each, same 25 paths, 1148
insertions and 150 deletions. `AI/DECISIONS.md` (+1/-0) and `AI/VERIFICATION_MATRIX.md`
(+19/-0) only gain lines; the batch 15 ADR, the `unit-hardening` section and UHD1-UHD12 appear
once each, main's ADR "[2026-12-01] macOS Port in This Repository" and MSR1-MSR4 appear once,
no matrix row identifier is duplicated, and walkthrough 270 does not collide with main's 271 or
272. The findings and verdict of the previous review below carry over unchanged.

Re-review after the rebase of security batch 15 (GitHub #492: #519 DRUN-01, #520 DRUN-02,
#593 RCAMB-02, #596 RCFG-01, #598 RCFG-03) from `0cce947` onto `0cd12be` (adds #652, the
`p256 0.14` migration and the Arch `pacman -Syu` matrix harness, and #654, the `url` bump). The
full raw diff against the new merge-base was reviewed, not only the rebase delta.

Rebase integrity: `git range-diff 0cce947..38de322 0cd12be..a8749a0` shows the branch's own
added lines in `AI/DECISIONS.md` and `AI/VERIFICATION_MATRIX.md` are byte-identical before and
after the rebase (only context lines moved). The ADR "Unit Sandboxing and Core-Dump Protection"
appears exactly once, the `unit-hardening` matrix section once, UHD1-UHD12 once each; main's
entries (ADR 2026-11-20 `p256 0.14`, PAU17 migration ADR, SDP28, SDP30) are present once; no
row identifier in the matrix is duplicated. The branch's code, unit and test files are unchanged
by the rebase (every other path that differs between the old and new heads belongs to main).
Walkthrough 270 does not collide with main's 271.

Push-sender fit: the branch does not touch `packaging/soos-push-sender@.service` /
`@.socket`. The `soos-remote` user unit gains only seccomp, `RestrictNamespaces=`,
`LimitCORE=0` and `MemorySwapMax=0`, none of which needs a user namespace (the ADR 2026-10-23
`226/NAMESPACE` failure mode stays excluded by UHD9), and the client's `AF_UNIX` connect and
`SO_PEERCRED` check to `/run/soos-push/<uid>/push.sock` are inside `@system-service`. The
daemon's `InaccessiblePaths=` do not cover `/run/soos-push`. No finding blocks the merge.

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: `crates/daemon/tests/core_dump_protection_tests.rs` (new),
  `crates/daemon/tests/systemd_hardening_tests.rs` (3 tests appended, nothing removed),
  `crates/remote/tests/config_permission_tests.rs` (new), `crates/remote/tests/process_guard_tests.rs`
  (new), `tests/docker/systemd_unit_acceptance_test.sh` (one expected property added, one check
  added), `tests/invariants/src/lib.rs` (module registration), `tests/invariants/src/unit_hardening_contract.rs` (new).
- Removed/changed assertions: none (`^-` grep for `assert|#[test]|proptest!|should_panic` is empty).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline `mod tests` changes: none.
- The 13 removed lines of the patch are doc wording, two `nix` feature lines, one `custom_flags`
  line and one Docker `expected` line that is re-added with `LimitCORE=0` appended.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Order: `disable_core_dumps()` precedes `enable_swap_protection` and `initialize_pipeline` in
  the daemon, and precedes `check_not_root`, `Args::try_parse` and `load_config` in
  `soos-remote` (UHD5/UHD7 pin both by offset on comment-stripped production code). PASS.
- `remote.toml`: `O_NOFOLLOW` → `ELOOP` maps to `Insecure` (a dangling link too, since
  `O_NOFOLLOW` fails before resolution); missing file stays `NotFound`, a directory stays
  `Unreadable` (`O_NONBLOCK` open of a directory succeeds, then `!is_file`). Owner/mode are
  checked on the descriptor (`file.metadata()`), so a swap between check and read is not
  possible for the file. Tried: 0664 file, 0644 file in a 1777 directory, foreign uid — all
  refused; 0644/0400 accepted. PASS.
- Both start-up reads (`load_config`, `load_config_with_android`) go through the same checks. PASS.
- Daemon peer classification after `PR_SET_DUMPABLE 0` in `soos-remote`: `/proc/<pid>/cgroup`
  is `S_IRUGO` without a ptrace check and the daemon unit sets no `ProtectProc=`, so the camera
  view origin check still reads it. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched. N/A — PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing in the new production code; both guards return a plain outcome
  and never abort the start (documented defense in depth). `config.rs` errors fail closed to
  exit 78. PASS.

### Test Integrity & Anti-Weakening
- New tests fail against plausible wrong implementations: a guard that only sets the soft
  limit fails `(0, 0)`; a loader without `O_NOFOLLOW` fails the dangling-link case; a loader
  that checks only `0o002` fails 0620/0660/0770. UHD9 is a deny list over 30 directives that
  each imply `PrivateUsers=` in a user manager. PASS.

### Memory, Bounds & Secrets
- The new log lines are fixed text plus two booleans; no path, login, key or frame is logged.
  The bounded read (`MAX_CONFIG_BYTES + 1`) is unchanged. No `unsafe` added (`nix` safe API;
  `#![forbid(unsafe_code)]` of `soos-remote` intact). PASS.

### Supply Chain & Automation
- Only `nix` features `process` and `resource` are enabled on an already locked crate; no
  `Cargo.lock`, `deny.toml` or workflow change. `bash -n` of the Docker script and
  `cargo fmt --all --check` pass. PASS.

### English-Only Policy
- All added text is English (no non-ASCII Latin letters in the patch). PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/config.rs:1076` — the new group-write refusal makes two
  pre-existing tests depend on the runner's umask: `crates/remote/tests/config_tests.rs:529`
  and `crates/remote/tests/android_app_tests.rs:389` write `remote.toml` with `fs::write`
  (0664 under a `umask 0002`, the default for user-private-group desktops) and would then get
  `Insecure`. CI and this host run with `umask 022`, so the gate stays green; a follow-up may
  set the fixture mode explicitly (setup-only change, assertions untouched).
- **[SUGGESTION]** `crates/remote/src/config.rs:1096` — `check_config_dir` re-stats the parent
  by path (a linked parent is followed), as `credentials::check_parent_dir` does; an
  `O_DIRECTORY | O_NOFOLLOW` open would be stricter if the stores are tightened together.
- **[SUGGESTION]** `crates/remote/src/main.rs:152` — the incomplete-protection warning does not
  name the failed layer (the daemon variant logs both booleans).
- **[SUGGESTION]** The `soos-remote` seccomp filter and `MemorySwapMax=0` have no runtime
  evidence yet (Docker part 4 covers the daemon unit only); record a real-host check of the
  camera view, failed-password alerts and push delivery under the new filter before closing
  #593 and #596.

## 5. Final Verdict

**VERDICT: APPROVED**
