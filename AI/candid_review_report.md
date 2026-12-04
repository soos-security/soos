# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/face-backoff-defaults`
- **Base (merge-base)**: `b893040`
- **Reviewed-Diff-Fingerprint**: `e2d01dcaa29267059c1bf8ff949fc8f708d63e1befb5846a689b54083bc416f8`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/279_face_backoff_defaults.md`, `Docs/{DAEMON,EVIDENCE_STORE_CRATE,IPC_PROTOCOL,PAM_MODULE,POLICY_CRATE}.md`, `crates/daemon/src/{backoff_store,config,dispatcher,pipeline}.rs`, `crates/daemon/src/presence/{mod,period,worker}.rs`, `crates/pam/src/lib.rs`, `crates/policy/src/face_backoff.rs`, `crates/protocol/src/types.rs`, plus 9 new test files (daemon x5, pam, policy, protocol).

## 0. Merge of `main` (2026-12-04)

`main` advanced past this branch's base. Two conflicts, both resolved without touching reviewed
code: `AI/DECISIONS.md`, where both sides append an ADR to the register (kept both, chronological),
and `AI/candid_review_report.md`, the rolling single-branch review file (kept this branch's). The
merge moved the merge-base, so the fingerprint above was recomputed; the findings and verdict below
stand.

## 1. Executive Summary

The change makes the escalating face back-off end in a terminal "password required" state, resets it only on a `PasswordSucceeded` event from a root peer, adds a per-lock-period cap and a counts-only summary on the presence path, and documents EVID-03. I found no CRITICAL or MAJOR defect. The invariants asked about hold: nothing converts an error to `PAM_SUCCESS`, no frame, embedding or credential is logged, only spoof vetoes are counted, and every existing test is untouched. Three MINOR items and two SUGGESTIONs are listed in section 4. None of them blocks the push.

## 2. Test Changes (mechanical listing)

- Test files in the patch: 9, all with `new file mode` (`crates/daemon/tests/{backoff_password_required_store,face_backoff_password_required_config,password_succeeded_reset,presence_period_logging,presence_period}_tests.rs`, `crates/pam/tests/setcred_password_succeeded_tests.rs`, `crates/policy/tests/face_backoff_password_required_tests.rs`, `crates/protocol/tests/event_password_succeeded_tests.rs`).
- Removed or changed assertion lines (`^-.*assert|#[test]|...`): none in code. The only grep hits are prose lines of `AI/DECISIONS.md`, which are edited in place as the ADR text.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` added or removed: none.
- Production signature change: `FaceBackoff::reset_uid` now returns `bool`. Its only callers are `FaceBackoffStore::reset` and the new policy tests, so no test was relaxed.
- Conclusion: zero existing tests modified, weakened or deleted.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Terminal state: `record_veto` sets `cooldown_until = u64::MAX` once `charged >= threshold`. Default 7 with 3 free vetoes makes the 10th veto terminal, which matches the docs.
  - `is_decayed`, `prune` and `decode_state` all exempt it, so it never decays.
  - `insert_respecting_capacity` never evicts it, because `u64::MAX <= now` is false.
  - `check` reports `CoolingDown` and `retry_after` is clamped to `max_cooldown_ns`. PASS.
- Config: `password_required_vetoes = 0` is refused at load. `with_password_required_after(0)` drops stale terminal entries, so an operator is never locked out by an old file. PASS.
- Reset authorization: `apply_password_succeeded` requires `peer_uid == 0` (kernel `SO_PEERCRED`) and `event.uid = Some`. `handle_event` dispatches it before any `PasswordFailed` logic. An unprivileged peer gets a `debug!` and nothing else, and root-peer resets that find no entry cost no disk I/O. PASS.
- Counting scope (G202-01): in the presence worker only `ScanOutcome::SpoofVetoed` is counted toward the cap and arms the back-off. `NoMatch` goes only into the summary counter. Empty-room, no-face, camera or skip outcomes (`_ => None`) are not counted. PASS.
- Cap: `is_capped` is applied to `due` before the template read, camera wake and rate-limit attempt. The skip reason is `PeriodVetoCap`. Ledger memory is bounded because `retain_live` drops periods the tracker no longer holds.
- Scenario tried: a lock period that restarts after a `tracker.clear()` (logind error, kill switch, no template) gets a fresh epoch and therefore a fresh cap. See MINOR-2.
- Summary: the first counted scan of a period does not report, the cap always reports once, and later reports are at most one per 5 min and only when counts changed. The end of the period reports only unreported counts. No per-veto info log was added. PASS.

### PAM Concurrency & Deadlines
- `pam_sm_setcred` adds no thread or runtime. The only blocking operation is `ipc::notify_event`, bounded by `EVENT_TIMEOUT_MS` (20 ms) with a non-blocking connect.
- The username to UID lookup (`getpwnam_r`) runs again in setcred and is not interruptible. It was already performed in `pam_sm_authenticate` of the same transaction, so it is normally cached. See SUGGESTION-1.
- A missing or unreachable daemon returns `PAM_IGNORE` immediately. PASS.

### Panic Safety & Fail-Closed
- `setcred_flow` runs under `syslog::catch_entry`. The C export additionally runs under `catch_c_entry`, with null `pamh` guarded by `as_mut()` and argv read through `collect_argv_logged` (bounded).
- Every path returns `PAM_IGNORE`. The only `PAM_SUCCESS` is still the `Allow` branch, which now also calls `note_face_grant`.
- `FACE_GRANTS` is a bounded `Vec` (8). `remove(0)` is guarded by `len >= 8`, poison is handled with `into_inner`, and there is no `unwrap`, `expect` or indexing.
- A stale grant only suppresses a later report, so face stays refused (fail closed). PASS.
- An older daemon fails to decode kind 1 and drops the connection, which is also fail closed. PASS.

### Test Integrity & Anti-Weakening
- See section 2. The new tests cover threshold, decay immunity, persistence, `0` disabling, the root-only reset, setcred flag, event-line and face-grant gating, and period cap and logging. PASS.

### Memory, Bounds & Secrets
- The ledger holds integer counters only. The summary log carries `uid`, counts and flags, with no user name, score, frame or embedding. The dispatcher log adds only a `password_required` bool.
- The persisted state file is unchanged in format and still bounded by `max_tracked_uids`. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` changes. N/A.

### English-Only Policy
- Code, comments, docs, ADR and walkthrough are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/pam/src/lib.rs:244-264` (`setcred_flow`) — `pam_setcred(PAM_ESTABLISH_CRED)` proves the stack authenticated the user, not that a password was typed. A `sudo` timestamp or `NOPASSWD` rule, `pam_rootok` (`su` by root) and `pam_permit` stacks also reach it. The reset still needs a root peer and only targets the PAM user, so it adds no new attacker capability (a user who has `NOPASSWD` does not need the face). Optional fix: add one sentence to `Docs/PAM_MODULE.md` and `AI/DECISIONS.md` listing these cases as part of the accepted approximation.
- **[MINOR]** `crates/daemon/src/presence/worker.rs:622-682,997` with `crates/daemon/src/presence/period.rs` — every `tracker.clear()` (logind error, kill switch, no template) gives the same physical lock a new epoch, which resets the per-period cap. Triggering it needs a transient fault or a root action, and the persisted back-off (10 vetoes) still bounds the attacker, so no change is required. Optional fix: add one sentence to `Docs/DAEMON.md` saying the cap is per observed lock period.
- **[MINOR]** `crates/daemon/src/backoff_store.rs:130-140` (`reset`) — when the persist write fails, the in-memory reset applies but the terminal state returns after a daemon restart. This is fail closed and only logged at `warn`. No action is required.
- **[SUGGESTION-1]** `crates/pam/src/lib.rs:258-263` — call `take_face_grant` before the UID lookup where the UID is already known, or cache the UID from `pam_sm_authenticate`, to avoid a second NSS lookup per login. Optional.
- **[SUGGESTION-2]** `crates/daemon/src/dispatcher.rs:1058-1061` — the `PasswordSucceeded` branch returns before `event_gate` and so has no rate limit. It is harmless today (an unprivileged peer is rejected at once and a root peer's no-op costs no I/O), but a one-line comment would stop a future change from adding I/O ahead of the root check.

## 5. Final Verdict

No CRITICAL or MAJOR finding after a real search of the invariants listed in the review brief (no `PAM_SUCCESS` on error, no sensitive logging, root-only reset, G202-01 counting scope, panic safety, bounded memory, test integrity, English-only).

VERDICT: APPROVED
