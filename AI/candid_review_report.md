# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `fix/invariants-no-host-systemctl`
- **Base (merge-base)**: `42cb8d8a`
- **Reviewed-Diff-Fingerprint**: `8bbdd48f4f5da8cbb1b7c65ce107cf0e39b68c306ac1b3b1abf66ba9290663c3`
- **Audited Files**: `tests/invariants/src/install_lifecycle_contract.rs`

## 1. Executive Summary

The change is test-harness only. `run_postrm` (ILC8 helper) already redirected `/var/lib/soos`,
`/run/soos` and `/etc/soos` into a scratch directory before executing `packaging/debian/postrm`.
On a host booted with systemd, the `remove` branch still ran the real `systemctl daemon-reload`
(guarded only by `[ -d /run/systemd/system ]`), which reaches the host's systemd and can trigger a
polkit password prompt. The diff adds a fourth redirection, `/run/systemd/system` to
`<scratch>/no-systemd` (never created), so the guard is false and `systemctl` is never invoked.
A new precondition assertion fails loudly if the postrm guard literal ever disappears, so the
redirection cannot silently become a no-op. No production code, no packaging script and no
existing assertion changed.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `tests/invariants/src/install_lifecycle_contract.rs` (helper `run_postrm`).
- Removed or changed assertions (`^-` lines with `assert`/`#[test]`): **none**. The only removed
  line is the last `.replace("/etc/soos", ...)` call, re-added unchanged with a trailing
  `.replace(...)` chained after it.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none**.
- Inline test modules touched: none.
- Added: one `assert!(src.contains("/run/systemd/system"), ...)` precondition (strengthens the
  helper) and one `.replace` redirection.

ILC8 acceptance assertions (`remove` keeps the key, `purge` removes keys/templates/evidence/models/
state, keeps `state/pam-backup`, removes an empty `/etc/soos`, keeps a non-empty one; keys
destroyed first) are untouched. Nothing is weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: does the new replacement alter what ILC8 observes? The only `/run/systemd/system`
  occurrence in `packaging/debian/postrm` is line 42, inside the `remove` branch, guarding
  `systemctl daemon-reload || true`. Disabling it does not touch any file ILC8 asserts on, and the
  real call is `|| true`, so exit status semantics are unchanged. PASS.
- Scenario: replacement ordering collisions. `/run/soos` is not a prefix of `/run/systemd/system`
  and vice versa; the scratch path comes from `std::env::temp_dir()` (`soos_ilc_<tag>_<pid>`) and
  does not contain any of the four literals in a normal environment, so earlier substitutions
  cannot create a later match. PASS (pre-existing assumption, unchanged).
- Scenario: `<scratch>/no-systemd` exists by accident. `scratch()` recreates the directory empty
  and nothing writes `no-systemd`, so `[ -d ... ]` is false. PASS.
- Scenario: postrm drops the guard in the future. The new assertion fails with a clear message
  instead of letting the test reach the host systemd silently. PASS.

### PAM Concurrency & Deadlines
Not affected: no `crates/pam` change. PASS.

### Panic Safety & Fail-Closed
Test code only; `assert!` in tests is expected. No production path changed. PASS.

### Test Integrity & Anti-Weakening
No assertion removed or relaxed; one precondition assertion added. The test still executes the
real postrm text (only path literals substituted), so a regression in the purge/remove logic is
still caught. PASS.

### Memory, Bounds & Secrets
No allocations of concern, no secrets, scratch paths only. The change removes a side effect on the
host (an unprivileged test run no longer asks polkit to reload systemd). PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. PASS.

### English-Only Policy
Comment and assertion message are in English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/install_lifecycle_contract.rs:943` — the doc comment of
  `run_postrm` still says "its three system paths"; it now redirects four. Optional wording fix.

No CRITICAL, MAJOR or MINOR findings.

## 5. Final Verdict

**VERDICT: APPROVED**
