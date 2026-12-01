# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `chore/unit-hardening`
- **Base (merge-base)**: `cac8d60`
- **Reviewed-Diff-Fingerprint**: `c3a238dc11ea00b3307088dd2d2e39c278f4ccae2423d40cdcdada0b00c4c793`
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
