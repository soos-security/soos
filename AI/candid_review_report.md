# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/presence-tally-visibility`
- **Base (merge-base)**: `92c34ed`
- **Reviewed-Diff-Fingerprint**: `aa6f0802fdaed07fd0e9521c6361b8ca50db2ee2e8568b0dd365621ebee6b994`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/306_presence_tally_visibility.md, Docs/DAEMON.md, crates/daemon/src/presence/account.rs, crates/daemon/tests/presence_account_tests.rs, crates/daemon/tests/presence_candid_review_tests.rs, crates/daemon/tests/presence_followups_pam_conf_tests.rs, tests/invariants/src/lib.rs, tests/invariants/src/presence_tally_visibility_contract.rs

## 1. Executive Summary
The privatised-prefix refusal is sound. The shared-sticky owner rule is too strict: it requires uid 0, but `pam_faillock` chowns the tally to the target user, so every legitimate tally in a shared sticky directory is refused (fail-closed, presence permanently undeterminable there), contradicting the issue's own verifier note. One MAJOR finding.

## 2. Test Changes (mechanical listing)
- Test files touched: presence_account_tests.rs (import list, one setup line, two new tests), presence_candid_review_tests.rs and presence_followups_pam_conf_tests.rs (one setup line each), new tests/invariants contract.
- Removed/changed assertions: none (the only removed `-` lines are the import list and the closing `.with_realtime_fn(now)` line that gained a chained call). No `#[ignore]`, `should_panic`, tolerance added.
- The three `.with_private_mount_prefixes(Vec::new())` opt-outs are setup-only and are covered by the owner-approved ADR 2026-12-10 item 3. Verified: no assertion changed.

## 3. Deep Reasoning Audit
### Logic & Architecture
- `dir = /var//tmp/x`, `/./tmp/x`: `Path::starts_with` compares components, which normalise repeated and interior-dot separators; matches. `..` is rejected by `parse_dir`, so `/run/user/../x` cannot be configured. `/tmpfoo` correctly not matched. PASS.
- Check applied in `check_tally` via `tally_dir_state` for every policy from `self.policies()` (injected default and vendor ones included), before any filesystem access. PASS.
- Owner check uses `file.metadata()` on the opened fd (after the O_NOFOLLOW open), not a path stat: no TOCTOU. PASS.
- `/run/user` is hidden by `ProtectHome=yes` (systemd.exec: /home, /root, /run/user inaccessible/empty). PASS.
- Real setups: Debian/Fedora default `/run/faillock` is 0755 root, so `Private`, no owner check. PASS. But in a shared sticky dir the owner rule is wrong, see finding 1. FINDING.
- Residual (SUGGESTION): a parent component that is a symlink into `/tmp` is not detected; narrow.
### PAM Concurrency & Deadlines
No PAM crate change. PASS.
### Panic Safety & Fail-Closed
No unwrap/panic added; all new failures map to `Undeterminable`. PASS.
### Test Integrity & Anti-Weakening
New tests fail against a no-op implementation (prefix test) and an owner-less reader. However no test drives the guard through a root-owned sticky directory, so the over-strict uid-0 rule is untested (finding 1). Daemon tests: 62+9+11+45 passed.
### Memory, Bounds & Secrets
No new allocation or logging. PASS.
### Supply Chain & Automation
No Cargo/CI changes. PASS.
### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items
- **[MAJOR]** `crates/daemon/src/presence/account.rs:906-912` (and `:421`) — `SharedSticky` requires `Some(0)`, but `pam_faillock` fchowns the tally to the target user (`0660 user:root`), as the issue #642 verifier notes explicitly say ("owner must be root or the target user"). With a sticky shared `dir` every genuine tally is refused, so presence auto-unlock is permanently `Undeterminable` there. Required: accept `uid == 0 || uid == <target user's uid>` (`evaluate` already has `uid`; thread it into `check_tally`, change `required_uid` to an allow-list of two), and add a guard-level test with a root-owned sticky tally dir covering own-uid tally (accepted), foreign-uid tally (refused). Update the ADR, Docs/DAEMON.md and matrix PTV2 wording ("belong to root") accordingly.
- **[SUGGESTION]** `account.rs` `tally_dir_state` — a symlinked parent component into a private prefix is not detected.

## 5. Final Verdict
**VERDICT: CHANGES_REQUESTED**
