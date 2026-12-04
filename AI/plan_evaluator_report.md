# Plan Evaluation Report
- **Date**: 2026-12-03
- **Issue**: GitHub #485 (part of #477, batch 8), findings #507 DDEC-01, #515 DPRS-01, #530 EVID-03, applied on the owner rulings of 2026-12-03
- **Branch**: `fix/face-backoff-defaults`
- **Base commit**: `7ec7725` (the merge base with `origin/main`)
- **Note**: condensed plan gate written by the implementing agent (the change is an application of explicit owner rulings to an already merged mechanism, PR #677); the independent review is the candid review of `AI/candid_review_report.md`.

## 1. Coverage Matrix

| Owner ruling | Plan element | Status |
|---|---|---|
| #507: escalation on by default, scoped to spoof vetoes, 40/60 s budget kept | The PR #677 mechanism is already default-on; the budget constants are untouched; the escalation gains a terminal state | Covered |
| #507: persisted counter ending in "password required" | `FaceBackoff::with_password_required_after`, `cooldown_until == u64::MAX`, exempt from decay/prune/eviction, persisted by `FaceBackoffStore` | Covered |
| #507 caveat G202-01: never count empty-room scans or passers-by | The type has no input but `record_veto`, called only on `SpoofVetoed`; a test pins that non-matches never cap | Covered |
| #507 caveat G202-01: reset only from a root peer after a real password success | `EventKind::PasswordSucceeded`, `apply_password_succeeded` (peer UID 0 only), sent from `pam_sm_setcred` when soos did not grant the transaction | Covered, with the documented approximation "any non-soos credential" |
| #515 part 1: per-lock-period cap on non-unlocking presence scans | `PeriodLedger`, 5 `SpoofVetoed`, `SkipReason::PeriodVetoCap`, no camera/PAD/attempt past the cap | Covered |
| #515 part 2: rate-limited counts-only summary | `log_period_summary`, at the cap, every 5 min while counts change, at period end; no embedding or frame | Covered |
| #515: do not seal presence evidence, no per-veto info log | Neither added; a test pins the existing single per-period warn | Covered |
| #530: document the limitation, no wake path | `Docs/EVIDENCE_STORE_CRATE.md`, `Docs/DAEMON.md`; no code | Covered |
| ADR amendment, matrix, walkthrough | `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md` FBO12-FBO17, walkthrough 279 | Covered |

## 2. Facts Verified Against Code

| Fact | Location | Match |
|---|---|---|
| The escalation is already default-on and wired in the daemon | `crates/daemon/src/main.rs` (`build_face_backoff_store`), `FaceBackoffConfig::default()` | Yes |
| `BackoffDecision` is matched exhaustively by existing tests | `crates/policy/tests/face_backoff_tests.rs:87-93` | Yes: so no variant was added, the terminal state answers `CoolingDown` |
| `FaceBackoffConfig` is built with full literals by existing tests | `face_backoff_tests.rs`, `backoff_store_tests.rs` | Yes: so the threshold is a builder, not a field |
| `LockEntry` is built with a literal by an existing test | `crates/daemon/tests/presence_tracker_tests.rs:485` | Yes: so the per-period counters live in a separate ledger |
| `pam_sm_setcred` was a constant `PAM_IGNORE` | `crates/pam/src/lib.rs` | Yes |

## 3. Pillars

Architecture (crates stay small, the new module is `presence/period.rs`, no new crate warranted): pass. PAM deadline and concurrency (the event keeps the 20 ms ceiling, no runtime): pass. Panic safety (`catch_unwind` on the new entry points, no `unwrap`/`expect`): pass. Dependencies (none added): pass. Confidentiality (counts and UIDs only, no frame/embedding/credential logged or sent): pass. Test integrity (no existing test edited): pass.

VALIDATION_VERDICT: APPROVED
