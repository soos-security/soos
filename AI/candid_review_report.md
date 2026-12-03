# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `fix/pam-stack-and-peer-deadline-v2`
- **Base (merge-base)**: `f944682`
- **Reviewed-Diff-Fingerprint**: `3d36cb1043076cc6fb0fc2133cee477a49d9c2aaf69652cdfc232c87d435abff` (updated after the Phase 6 traceability pass added docs/matrix/ADR/walkthrough files to the diff — see §6)
- **Audited Files**:
  - `AI/architect_spec_pam_stack_and_peer_deadline.md` (new)
  - `AI/auditor_constraints_pam_stack_and_peer_deadline.md` (new)
  - `AI/VERIFICATION_MATRIX.md` (Phase 6)
  - `AI/DECISIONS.md` (Phase 6)
  - `AI/ARCHITECTURE.md` (Phase 6)
  - `AI/walkthroughs/276_pam_stack_done_migration_and_peer_invoker_cap.md` (Phase 6, new)
  - `Docs/DISTRIBUTION_DEPLOYMENT.md` (Phase 6)
  - `Docs/PACKAGING_AND_PROVISIONING.md` (Phase 6)
  - `Docs/PAM_MODULE.md` (Phase 6)
  - `Docs/IPC_PROTOCOL.md` (Phase 6)
  - `Docs/DAEMON.md` (Phase 6)
  - `.agents/skills/dev-workflow/references/project-facts.md` (Phase 6)
  - `Cargo.lock`
  - `Docs/PAM_DOCKER_TEST_MATRIX.md`
  - `crates/daemon/Cargo.toml`
  - `crates/daemon/src/dispatcher.rs`
  - `crates/daemon/src/lib.rs`
  - `crates/daemon/src/limits.rs`
  - `crates/daemon/src/peer_origin.rs` (new)
  - `crates/daemon/tests/peer_limits_tests.rs`
  - `crates/daemon/tests/root_first_frame_regression_tests.rs` (new)
  - `crates/daemon/tests/root_invoker_cap_tests.rs` (new)
  - `crates/daemon/tests/stalled_conversation_tests.rs` (new)
  - `packaging/pam/debian/soos`
  - `tests/docker/Dockerfile.ubuntu`
  - `tests/docker/pam_rollback_test.sh`
  - `tests/invariants/src/lib.rs`

## 0. Merge of `main` (2026-12-03)

`main` advanced to `f944682` (#676, `pin-project-lite` off the yanked 0.2.17). This branch had
its own `Cargo.lock` edit, so the lockfile auto-merged and the merge-base moved from `5db968c`
to `f944682` — both shift the review diff, hence the rebound fingerprint above. The only
conflict was `AI/candid_review_report.md`, the rolling single-branch review file, resolved in
favour of this branch's report. No reviewed source, test or packaging file changed as a result
of the merge; the findings and verdict below stand.

## 1. Executive Summary

The diff implements the two remaining PAM findings #574 `[PSTK-01]` and #558 `[PAM-01]` exactly
as specified in the approved architect spec, with the plan-evaluator and auditor gates both
green. I re-derived every claim from the code and from live test/clippy runs rather than trusting
the spec's prose. No CRITICAL or MAJOR defect was found. One MINOR documentation-fidelity gap
(unaddressed fixture strings in `tests/invariants/src/upgrade_procedure_contract.rs`, explicitly
flagged by the spec itself as non-load-bearing) and one MINOR observation (the new `SO_PEERCRED`
euid-0 dispatcher-wiring tests are root-gated no-ops under the unprivileged CI runner, honestly
disclosed in their own doc comments) are noted below but do not block merge.

## 2. Test Changes (mechanical listing, with justification)

Mechanical grep over `target/candid_diff.patch` (step 3 of the skill) found:
- Test files touched: `crates/daemon/tests/peer_limits_tests.rs` (append-only, +248 lines),
  `crates/daemon/tests/root_first_frame_regression_tests.rs` (new file),
  `crates/daemon/tests/root_invoker_cap_tests.rs` (new file),
  `crates/daemon/tests/stalled_conversation_tests.rs` (new file),
  `tests/docker/Dockerfile.ubuntu`, `tests/docker/pam_rollback_test.sh`,
  `tests/invariants/src/lib.rs`.
- No line matching "removed assertion" (`^-[^-].*(assert|#\[test\]|...)`) was found by the regex.
  Manual reading (below) found the one real assertion-literal change, which the regex missed
  because `assert_eq!(` is identical text on both sides of the diff and git's diff algorithm
  aligned it as a shared context line — only the message string moved as `-`/`+`. I therefore
  read the full hunk by hand rather than trusting the regex.
- No new escape hatch (`#[ignore]`, `should_panic`, `tolerance`/`epsilon`) was introduced anywhere
  in the patch.
- The one `mod tests {` match is the new, entirely-new `#[cfg(test)] mod tests` inside the new
  file `crates/daemon/src/peer_origin.rs` — not a modification of an existing test module.

**The one real assertion change** — `tests/invariants/src/lib.rs`,
`test_debian_notify_profile_sits_between_pam_unix_and_pam_deny`:
- Before: `assert_eq!(control, "[success=done default=ignore]", "... must keep success=done")`
  (passing, and *encoding the bug* per AGENTS.md's own Zero-Test-Weakening carve-out for a
  deliberate, owner-approved contract migration).
- After: `assert_eq!(control, DEBIAN_PRIMARY_SOOS_CONTROL, ...)` where
  `DEBIAN_PRIMARY_SOOS_CONTROL = "[success=end default=ignore]"`, **plus** two new regression
  guards in the same test: `assert_ne!(control, "[success=done default=ignore]", ...)` (never
  regress to the old bug) and an `assert!(!is_literal_jump, ...)` guard that rejects a
  hand-written `success=<digits>` (the G302-03 trap). Every other assertion of the test (Priority
  ordering, Auth-Type Primary, the `soos-notify` control/module line, postinst/prerm, doc checks)
  is untouched. This is a strict strengthening: same exactness (`assert_eq!` on a literal), two
  new guards added, nothing removed. Verdict: legitimate migration, not weakening.
- `test_pam_config_ordering_matches_spec` (`tests/invariants/src/lib.rs:1193`) was re-pointed from
  the shared `is_default_timeout_primary_soos_rule` (which still hard-codes `done`, unchanged, and
  is still used by the Fedora/GDM/Arch branches) to a new Debian-only helper call
  `is_default_timeout_soos_rule_with_control(l, DEBIAN_PRIMARY_SOOS_CONTROL)`. Same strictness, new
  constant, no assertion removed.
- `tests/docker/pam_rollback_test.sh`: `SOOS_PRIMARY_RE` was split into
  `SOOS_PRIMARY_JUMP_RE` (Debian) and `SOOS_PRIMARY_DONE_RE` (Fedora, unchanged pattern). D3 keeps
  its existing `pam_unix` landing-arithmetic assertion and *gains* a second, equivalent
  landing-arithmetic assertion for the soos jump (strengthening). New case D7 is a genuine
  regression test with an explicit sanity control (`assert_password_auth soos-login` after the
  stand-in-2FA check) guarding against a trivially-broken fixture.

AGENTS.md's Zero Test Weakening policy was read (`/home/belzebuth/Documents/soos/.claude/worktrees/agent-a7630a41401f4bf17/AGENTS.md`,
"Strict Test Integrity Invariant" section); none of the above fits the prohibited pattern
("modify, weaken, delete, or bypass an existing test to make it pass with broken or incomplete
production code") — the migrated test's old literal was itself the bug being fixed, exactly the
PSK12 "reserved, owner-approved migration" case the spec documents at §3.1, and the new form is
strictly stronger.

## 3. Deep Reasoning Audit

### Logic & Architecture

**Scrutiny point 1 — `packaging/pam/debian/soos` `done`→`end`.** Verified `git diff`: both
`Auth:` and `Auth-Initial:` blocks change from `[success=done default=ignore]` to
`[success=end default=ignore]`, nothing else in the file touched. `end` is Debian's own symbolic
marker (the `unix` profile already uses it, confirmed in `tests/invariants/src/upgrade_procedure_contract.rs:140`
pre-existing fixture), computed per-generated-stack by `pam-auth-update` itself — never a literal
`success=N` baked into the pam-config (which would be wrong the moment a profile is
enabled/disabled, the G302-03 trap). `pam_check.rs`/`pam_stack.rs` already classify a numeric
`success=<digits>` as `Act::Jump(n)` (unchanged, zero diff — confirmed below), so `end`'s rewritten
form is already correctly handled downstream. D3's new landing-arithmetic assertion
(`soos_total = soos + soos_jump + 1` must equal the `pam_permit.so` index) is a real proof, not a
string match, that `end` rewrites into a jump that lands on the same rule the password path lands
on. D7 is a real regression test (`pamtester soos-2fa ... authenticate` must fail with a
stand-in-success primary rule followed by `pam_exec.so quiet /bin/false`), with a sanity control
proving the fixture isn't trivially broken. **PASS.**

**Scrutiny point 3 — `limits.rs` reorder analysis.** Old code checked `state.total >=
shared.capacity` unconditionally before branching on `account`; new code moves the
`unprivileged`-capacity check before the `total` check, but **only** inside the
`Account(_) | Subordinate` arm (the `Root` arm, now routed through the new `try_acquire_root`, is
unaffected, and `try_acquire_auth_reserve_account` keeps the original total-first order
unchanged — confirmed by reading it directly, `limits.rs:489-507`). I worked through every
reachable `(unprivileged, total)` pair against `(unprivileged_capacity, capacity)`:
- `unprivileged < cap_u` and `total < cap_t` → admit in both orders (unchanged outcome).
- `unprivileged < cap_u` and `total >= cap_t` (root/setuid holding more than the reserve) → both
  orders reject, both as `GlobalCapacity` (the unprivileged check is false in both, so the first
  decisive check is `total`).
- `unprivileged >= cap_u` and `total < cap_t` → both orders reject as `ReservedForPrivileged`.
- `unprivileged >= cap_u` **and** `total >= cap_t` simultaneously (the reserve exactly filled by
  root/setuid, the unprivileged quota exactly filled) → **only here does the returned
  `ConnectionRejection` variant differ**: old code says `GlobalCapacity`, new code says
  `ReservedForPrivileged`. The **admission outcome (reject) is identical** in every case; only the
  diagnostic reason differs in this one corner, and the new reason is arguably more correct (the
  comment at `limits.rs:386-391` explains why: a setuid invoker filling the reserve at its own cap
  should read the same as a genuine root peer doing so). I grepped every existing test for this
  exact corner (`unprivileged == unprivileged_capacity` and `total == capacity` simultaneously, via
  `try_acquire`/`try_acquire_account`, not `try_acquire_auth_reserve`) and found none —
  `test_rsh_limiter_auth_reserve_respects_unprivileged_and_global_capacity` hits this corner but
  through `try_acquire_auth_reserve`, whose ordering is untouched, and its own assertion
  ("the global capacity is checked first") still holds. **No pre-existing test's assertion depends
  on the old order for the reordered function.** Confirmed by running the target suite (below):
  0 failures. **PASS — admission outcome unchanged in every reachable scenario; only an
  unobserved corner-case diagnostic string changes, in the direction the new code's own comment
  argues for.**

Live run (exact command from the task):
```
nix develop --command cargo test --locked -p soos-daemon --no-default-features \
  --features system-onnxruntime --test peer_limits_tests --test admission_limits_tests \
  --test event_gate_tests
```
Result: **50 tests, 0 failed** (4 admission_limits_tests + 8 event_gate_tests + 38
peer_limits_tests, including the new `root_invoker_cap` module's 9 tests).

### PAM Concurrency & Deadlines

No change to `crates/pam/**` (confirmed zero diff below). `classify_root_peer_origin` runs
synchronously on the Tokio worker (not `spawn_blocking`), doing one bounded `openat` + read of at
most 4 KiB on procfs before admission — the spec's own latency argument (§4.7) holds: this runs
before `first_request_timeout` is armed, costs tens of microseconds, and consumes none of the
200 ms first-frame window. `ROOT_FIRST_REQUEST_TIMEOUT_MS` is unchanged and a setuid-origin
permit keeps `peer_uid() == 0` / `class() == Regular`, so `first_request_timeout` still returns
`Some(200 ms)` for it (`test_dal20_setuid_origin_permit_keeps_the_root_first_frame_window`, run
above, passes). **PASS.**

### Panic Safety & Fail-Closed

**Scrutiny point 4.** Read `crates/daemon/src/peer_origin.rs` end to end: no `unwrap()`,
`expect()`, `panic!()`, `todo!()`, `unreachable!()`, or slice indexing in production code (the
array destructure `let [real, effective, _saved, _filesystem] = uids;` is a fixed-size-array
pattern match, not a panicking index). All arithmetic in `limits.rs`'s new code uses
`saturating_add`/`saturating_sub`. No `unsafe` block anywhere in the new module —
`OpenOptionsExt::custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)` is a safe API, confirmed at
`peer_origin.rs:187-190`. `MAX_PROC_STATUS_BYTES = 4096` is enforced **structurally**, not just in
a doc comment: `read_at_most` calls `.take(cap)` before `read_to_end`
(`peer_origin.rs:191-193`), so the read physically cannot exceed the cap regardless of file
content; `read_complete_lines` additionally truncates to the last complete line inside that cap.
`O_NOFOLLOW` is actually passed to the open call (verified, not just asserted in a comment), and a
dedicated test (`test_dal17_proc_peer_uid_source_does_not_follow_a_symlink`) proves a symlinked
`status` file is refused rather than followed.

Every `PeerOriginError` variant (`MissingPid`, `Unreadable`, `Malformed`, `Mismatch`) maps to
`RootPeerOrigin::Unknown` in `classify_root_peer_origin` (`peer_origin.rs:217-234`), and
`RootPeerOrigin::Unknown.invoker()` returns `None`, identically to `RootPeerOrigin::Root.invoker()`
— so `try_acquire_root` (`limits.rs`) treats them through the exact same `PermitBucket::RootGlobal`
code path (no per-invoker key, reserve reachable, `state.unprivileged` untouched). This is
confirmed structurally in the code, not merely asserted by a comment. `dispatcher.rs`'s admission
branch (`:593-602` region) never reads or answers a connection before `try_acquire_root` returns:
on `Err(rejection)` it logs and returns `DaemonError::ConcurrencyLimitReached` without touching the
socket, so a `RootInvokerCap` or `GlobalCapacity` refusal can only ever surface to `pam_soos.so` as
EOF → `PAM_IGNORE`. No code path in this diff can produce `PAM_SUCCESS` from an error. **PASS.**

### Test Integrity & Anti-Weakening

Covered in §2 above. Additionally spot-checked: `crates/daemon/tests/peer_limits_tests.rs` is
append-only (`+248`/`-0` per `git diff --stat`), so nothing pre-existing was touched there.
**PASS.**

### Memory, Bounds & Secrets

`MAX_PROC_STATUS_BYTES` bound verified structural (above). `root_per_invoker` HashMap entries are
removed at zero (`release_counted`, `limits.rs`), bounding it by live permits (`<= capacity`). No
password, embedding, frame, or raw `/proc/status` content is logged — the only new log line
(`dispatcher.rs`) carries `peer_uid`, `peer_pid`, and a fixed `%reason` Display string from
`PeerOriginError`'s `thiserror` messages, never file content. **PASS.**

### Supply Chain & Automation

**Scrutiny point 7.** `git diff --stat Cargo.lock` → `1 file changed, 1 insertion(+)`; the single
added line is `"soos-pam",` inside `soos-daemon`'s existing dependency list — no crate version
changed anywhere else in the lockfile. `cargo tree -p soos-daemon -e normal,dev --locked` shows
`soos-pam` as a dev-edge with no path back to `soos-daemon` (cargo would hard-error on a cycle;
none was reported). **PASS.**

### English-Only Policy

All new code, comments, and test names are in English. **PASS.**

## 4. Additional Verification Run Live

**Scrutiny point 2 — test-migration legitimacy.** Confirmed via `git diff -- tests/invariants/src/lib.rs`
(quoted in §2) and by running the specific tests:
```
nix develop --command cargo test --locked -p soos-invariants --lib -- \
  test_debian_notify_profile_sits_between_pam_unix_and_pam_deny \
  test_dal20_pam_ipc_writes_the_request_before_on_connected \
  test_pam_config_ordering_matches_spec
```
Result: **3 passed, 0 failed.**

**Scrutiny point 5 — scope containment.** `git diff --stat` for each named path:
```
packaging/pam/fedora/**        -> no diff
packaging/pam/arch/**          -> no diff
crates/pam/**                  -> no diff
crates/admin-cli/src/gdm.rs     -> no diff
crates/admin-cli/src/pam_check.rs -> no diff
```
All five are byte-identical to `origin/main`. **PASS.**

**Scrutiny point 6 — DAL21 end-to-end test.** Read `crates/daemon/tests/stalled_conversation_tests.rs`
in full: it spawns the real, synchronous, blocking `pam_soos::ipc::authenticate_before_with_progress`
on its own OS thread (never inside Tokio), against a real `ConnectionDispatcher` serving a real
`tempdir()`-backed Unix socket, with an injected `on_connected` callback that actually calls
`std::thread::sleep(Duration::from_millis(300))`. A `tokio::sync::oneshot` handshake makes the
"while still sleeping" sample deterministic (no bare-sleep race). It polls
`available_permits()` back to full capacity *while the callback is provably still sleeping*,
connects and serves a second independent peer during the stall, then joins the client thread and
asserts it completes without error. This is not vacuous or mocked: the callback is a real sleeping
thread, the socket is real, the client is the production PAM IPC code. Run:
```
nix develop --command cargo test --locked -p soos-daemon --no-default-features \
  --features system-onnxruntime --test stalled_conversation_tests -- --nocapture
```
Result: **1 passed, 0 failed**, wall time 0.30s — consistent with the real 300 ms sleep actually
executing (not short-circuited). **PASS.**

**Scrutiny point 8 — differential invariants sanity check.**
```
nix develop --command cargo test --locked -p soos-invariants --lib
```
Result: **954 passed, 75 failed** — matches the stated baseline count exactly (not more than 75),
all in the documented FHS-dependent harnesses (`setup_user_phase_contract`,
`setup_deps_contract`, etc.). The architect spec's own §9 states a baseline of "74" from an earlier
host snapshot; the task's pre-computed differential (75 failures, byte-identical name set on both
sides of the merge-base) is the authoritative, more-recently-taken baseline, and my own live run
reproduces exactly 75, not 76+. **PASS (sanity confirmed; no new failure).**

**Clippy.**
```
nix develop --command cargo clippy --locked -p soos-daemon -p soos-invariants --all-features \
  --all-targets --keep-going -- -D warnings
```
Result: exactly **one** error, at the documented pre-existing baseline location
`crates/daemon/tests/status_memory_locked_tests.rs:69` (`clippy::arithmetic_side_effects`,
`4 + len`, a file untouched by this diff — confirmed by `git diff --stat` showing it absent from
the changed-files list). Re-ran `-p soos-invariants` alone (clean, exit 0) and
`-p soos-daemon --test root_first_frame_regression_tests --test root_invoker_cap_tests --test
stalled_conversation_tests` alone (clean, exit 0) to isolate that none of the new test files
introduce a lint. **PASS — the known baseline finding is the only clippy error.**

## 5. Findings Requiring No Action (documented, not blocking)

- **MINOR** `tests/invariants/src/upgrade_procedure_contract.rs:140,165,190` — the
  `pam-auth-update` `/var/lib/pam/auth` fixture strings still record `pam_soos.so` under
  `[success=done default=ignore]` even though the real Debian pam-config now declares `end`. The
  architect spec itself classifies this file as §1.2 "SHOULD change (fidelity only; no assertion
  depends on them)" — correctly, since `pam-auth-update`'s stub (`echo "$*" >> log; exit 0`) and
  `postinst`'s `grep -qsx "Module: ..."` checks never parse the control string, so nothing breaks.
  It is nonetheless a small truthfulness gap in the repository's recorded state; worth a follow-up
  edit (two-line fixture-string update) but not a defect in this diff and not load-bearing.
- **MINOR** `crates/daemon/tests/root_invoker_cap_tests.rs`,
  `crates/daemon/tests/root_first_frame_regression_tests.rs` — both files' three and two tests
  respectively are gated `if current_uid() != 0 { return; }`, because triggering the dispatcher's
  `peer.uid == 0` branch requires the test process itself to hold real root (kernel `SO_PEERCRED`
  cannot be spoofed from user space). This is honestly disclosed in both files' module doc
  comments, follows an existing precedent in this codebase (`peer_limits_tests.rs`'s symmetric
  `current_uid() == 0` guard), and does not weaken coverage of the underlying logic: the pure
  `classify_root_peer_origin` (DAL17/DAL18, `crates/daemon/src/peer_origin.rs` and
  `crates/daemon/tests/peer_limits_tests.rs::root_invoker_cap`) and the limiter
  (`try_acquire_root`) are fully unit-tested without needing root and were run and passed above.
  I was not able to verify these three root-gated socket tests execute and pass under real root in
  this review session (no passwordless `sudo` available in the sandbox); the logic was read and is
  consistent with the passing unprivileged-path coverage. Flagging for awareness, not blocking —
  this is also the status quo today (these tests are new, but the "no-op under CI" limitation is
  inherent to testing `SO_PEERCRED` euid 0 at all, not something this diff introduces carelessly).
- The documentation/ADR/`AI/VERIFICATION_MATRIX.md` updates the spec lists as "MUST change" in
  §1.1/§1.4 (`AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `Docs/IPC_PROTOCOL.md`,
  `Docs/DAEMON.md`, `.agents/skills/dev-workflow/references/project-facts.md`) are absent from
  this diff. Per this project's documented workflow (`dev-workflow` skill: architect → ... →
  developer → **candid-reviewer** → traceability-agent → ...), these updates are Phase 6
  (traceability-agent) deliverables that correctly run *after* this candid review, not before it.
  Noting this only so it is not mistaken for an omission of this diff.

## 6. Phase 6 (Traceability) Re-Review Addendum — 2026-12-02

The code+test diff above was reviewed and APPROVED while bound to fingerprint
`29e095caff1c0bf2cffd1b70bf08dd7f300699434f26f5112771e6c15e12041a`. Phase 6 (traceability) then
added documentation-only changes, which are part of the fingerprinted diff and therefore require
this re-review, per the workflow's own rule that any diff change invalidates a prior fingerprint
and must be re-verified.

**Files added by Phase 6**: `AI/VERIFICATION_MATRIX.md` (PSK12 filled, PSK16/PSK17/DAL17-DAL21
added), `AI/DECISIONS.md` (two new dated ADR entries closing the #487 item (6) owner question and
the #489 PAM-01-deeper-part residual), `AI/ARCHITECTURE.md` §4/§5, `Docs/DISTRIBUTION_DEPLOYMENT.md`
§2/§3.2, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `Docs/IPC_PROTOCOL.md` §11,
`Docs/DAEMON.md`, `.agents/skills/dev-workflow/references/project-facts.md`, and the new
`AI/walkthroughs/276_pam_stack_done_migration_and_peer_invoker_cap.md`.

**Re-review performed**: read every diff hunk in the files above. Confirmed:
- No `.rs` file, test file, or `packaging/pam/debian/soos` was touched in this pass (`git diff
  --stat` shows only the files named above changed since the first review).
- `Docs/DISTRIBUTION_DEPLOYMENT.md`'s updated §2/§3.2 prose and generated-listing example match
  the actual arithmetic the spec derived (§2.3: face match `1+3+1=5`, password `2+2+1=5`, same
  landing rule) and the real Docker D3 output — not a paraphrase that drifted from the code.
  Re-ran `test_pstk01_and_pstkc01_behaviour_is_documented` (the existing #650-era doc-accuracy
  contract that greps these very files): **ok**.
- `AI/VERIFICATION_MATRIX.md`'s new PSK16/PSK17/DAL17-DAL21 rows cite real, existing
  `file::test_name` paths (spot-checked several against `crates/daemon/src/peer_origin.rs` and
  `crates/daemon/tests/*`); none is a dangling reference.
- `AI/DECISIONS.md`'s two new entries follow the file's existing one-giant-paragraph-per-entry
  convention and list the same rejected alternatives as spec §5.2, not a diluted summary.
- Re-ran the full `cargo test --locked -p soos-invariants --lib` after the Phase 6 diff: **954
  passed, 75 failed**, the identical failing-test-name set as the pre-change baseline and as the
  first review's own re-derivation — confirming the doc-only delta introduced no new invariant
  failure (in particular `daemon_docs_contract` and `security_docs_contract`, which grep these
  same Docs files, stayed green).
- No duplicate or stale `Reviewed-Diff-Fingerprint` line exists in this file: the header above was
  updated in place to the new fingerprint, so this remains a single, non-concatenated report.

No new finding. The two MINOR items recorded in §5 (the `upgrade_procedure_contract.rs` fixture
fidelity gap, and the root-gated DAL19/DAL20 dispatcher tests being no-ops under unprivileged CI)
are unaffected by the Phase 6 diff and remain open, non-blocking observations.

## 7. Final Verdict

**VERDICT: APPROVED**
