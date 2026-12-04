# Walkthrough 279 — Face Back-off Enabled by Default, Ending in Password Required

- **Date**: 2026-12-03
- **Issue**: GitHub #485 (security review 2026-11-10, remediation batch 8; part of tracking
  issue #477), findings #507 `DDEC-01`, #515 `DPRS-01`, #530 `EVID-03` — the three findings that
  walkthrough 278 left deferred on an owner decision. No backlog id (GitHub-only review
  findings) — **Branch**: `fix/face-backoff-defaults`
- **Matrix criteria**: FBO12–FBO17
- **ADR**: "[2026-12-03] Face Back-off Enabled by Default, Ending in Password Required;
  Presence Lock-Period Cap; EVID-03 Documented" (amends ADR 2026-10-02 "Presence Auto-Unlock
  Through logind" item (8) Rate limit and accepted risk (b); completes ADR 2026-12-03
  "Escalating Face Back-off and Removal of the PAD Oracles")

## 1. Context & Objectives

Walkthrough 278 merged the *mechanism* (PR #677) and deliberately left three findings open
because they changed a recorded decision. The owner has now ruled; this change applies the
rulings. They are not revisited here:

- **#507 `DDEC-01`**: enable the escalation by default, scoped to spoof vetoes. Keep the
  40-attempts/60 s budget; the escalation is additive. The persisted per-UID counter weighs
  spoof vetoes only and ends in "password required". Caveat `G202-01` is the whole difficulty:
  never count empty-room presence scans or passers-by, and accept the reset only from a root peer
  after a real password success.
- **#515 `DPRS-01`**: the review's "better, lower-risk fix", both parts: a per-lock-period cap on
  non-unlocking presence scans (stop presence for the period after N `SpoofVetoed`) and a
  rate-limited per-period summary with counts of `SpoofVetoed` and `NoMatch`. No embeddings, no
  frames; presence evidence is **not** sealed (decision (9) stays) and no per-veto info log.
- **#530 `EVID-03`**: document the limitation, do not wake the camera.

Chain broken: CH-LOCAL-03 (walk-up PAD tuning at a locked PC). After PR #677 the attacker paid a
bounded cool-down ladder but could keep going forever at about 4 trials an hour; now the 10th
spoof veto ends face for that UID until a password succeeds, and one lock period of presence
gets at most 5 vetoed scans.

## 2. Architect Design (condensed)

| Piece | Where | What |
|---|---|---|
| Terminal state | `crates/policy/src/face_backoff.rs` | `FaceBackoff::with_password_required_after(n)`, `password_required`, `reset_uid -> bool`; marker `cooldown_until == u64::MAX`; exempt from decay, prune, load-time decay, eviction. A builder, not a `FaceBackoffConfig` field, so every existing literal and `FaceBackoff::new` keep the bounded ladder |
| Persistence and reset | `crates/daemon/src/backoff_store.rs` | `with_password_required_after`, `password_required`, `reset` (persists; nothing written for an untracked UID) |
| Config | `crates/daemon/src/config.rs`, `pipeline.rs` | `[pipeline.face_backoff] password_required_vetoes` (default 7 charged vetoes, `0` refused), applied in `build_face_backoff_store` |
| Wire | `crates/protocol/src/types.rs` | `EventKind::PasswordSucceeded = 1` |
| Reset authorization | `crates/daemon/src/dispatcher.rs` | `apply_password_succeeded`: root peer only, named UID only, never a response |
| Reset source | `crates/pam/src/lib.rs` | `pam_sm_setcred(PAM_ESTABLISH_CRED)` on the face line sends the event when the process did not grant the transaction by face (bounded 8-UID memory) |
| Presence cap and summary | `crates/daemon/src/presence/period.rs`, `worker.rs` | `PeriodLedger`, `SkipReason::PeriodVetoCap`, `log_period_summary` |
| #530 | `Docs/EVIDENCE_STORE_CRATE.md`, `Docs/DAEMON.md` | Plain statement of the limitation |

Design decisions and rejected alternatives are in the ADR; the two that matter most:

- **Reset from setcred, not from a new stack line.** libpam runs `pam_setcred` only after the
  stack authenticated the user, and every shipped stack already carries the face line, so no
  packaged stack file changes. A line after the password module needs different jump arithmetic
  on Arch, a `sufficient` stack on Fedora leaves no line after a success, and the packaged
  stacks are pinned by the Docker matrix, which cannot be run on this host.
- **Counters outside `LockEntry`.** `crates/daemon/tests/presence_tracker_tests.rs` builds
  `LockEntry` with a struct literal (a contract that must not be edited), so the per-period
  counts live in a separate ledger keyed by `(session id, lock epoch)` and pruned from the
  tracker each tick (bounded by the tracker's 16 sessions).

## 3. Plan Evaluation and Audit (condensed)

`AI/plan_evaluator_report.md` was rewritten for this branch. Auditor constraints applied:
no `unwrap`/`expect` in the new PAM path (the one shared list uses `unwrap_or_else(into_inner)`);
`catch_unwind` on the new `sm_setcred` and the C entry; every path ends `PAM_IGNORE`, none can
return `PAM_SUCCESS`; the PAM list is bounded (8); the ledger is bounded by the tracker; the new
log lines carry counts and UIDs only (the repository's own log audit, `logging_audit_test`,
forbids the words `password`, `credential`, `frame`, `embedding` in a one-line log macro, which
shaped the messages); no frame or embedding is logged or stored.

## 4. Tester Contract (written first, red before green)

| Row | Test file |
|---|---|
| FBO12 | `crates/policy/tests/face_backoff_password_required_tests.rs` |
| FBO13 | `crates/daemon/tests/backoff_password_required_store_tests.rs`, `face_backoff_password_required_config_tests.rs` |
| FBO14 | `crates/daemon/tests/password_succeeded_reset_tests.rs`, `crates/protocol/tests/event_password_succeeded_tests.rs` |
| FBO15 | `crates/pam/tests/setcred_password_succeeded_tests.rs` |
| FBO16 | `crates/daemon/tests/presence_period_tests.rs`, `presence_period_logging_tests.rs` |

No existing test was modified or weakened. The summary log test lives in its own binary because
the capture subscriber is thread-local and the first run, inside the busier binary, saw none of
the worker's lines (a `tracing` callsite-interest interaction with tests that run the same
callsites without a subscriber); the assertions did not change when it moved.

## 5. Verification Results

Filled in at the end of the work; see the pull request body for the exact commands and output.

## 6. Known Limitations

- An unprivileged lock screen (`hyprlock`, `swaylock`) is a non-root peer: a password typed there
  does not clear the terminal state. The next `sudo`, `su`, TTY or display-manager login does.
  Accepted by the ruling (a reset any peer can send is forgeable).
- `PasswordSucceeded` is sent for any non-soos credential the stack accepted (a fingerprint or
  U2F factor placed before the password counts too), an approximation of "real password success".
- The terminal state is per UID and persists until reset: a person who triggers 10 spoof vetoes
  against the owner's UID forces the owner to type a password once (never a lockout: the
  password path is untouched).
- A `soos-remote` alert kind for face spoof vetoes was not part of the ruling and stays open.
- `cargo-deny` and the Docker PAM matrix were not run locally (CI only).
