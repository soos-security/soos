# Walkthrough 278 — Escalating Face Back-off and Removal of the PAD Oracles

- **Date**: 2026-12-03
- **Issue**: GitHub #485 (security review 2026-11-10, remediation batch 8; part of tracking
  issue #477), findings #507 `DDEC-01` (partial), #631 `VPAD-01` (closed), #515 `DPRS-01`
  (partial), #530 `EVID-03` (partial), #571 `PPHY-03` (closed), #632 `VPAD-02` (closed),
  #634 `VPADB-01` (closed) — no backlog id (GitHub-only review finding) — **Branch**:
  `fix/face-backoff-v3`
- **Matrix criteria**: FBO1–FBO11, amended rows LSF3 and PDM3
- **ADR**: "[2026-12-03] Escalating Face Back-off and Removal of the PAD Oracles" (amends ADR
  2026-10-13 "Read-Only Lock-Screen State Channel" item (3), the "Combined Evidence Daily
  Caps" ADR, and ADR 2026-10-02 "Presence Auto-Unlock Through logind" item (8) by addition
  only)

## 1. Context & Objectives

Breaks CH-LOCAL-03 (HIGH): a walk-up attacker at a locked PC got unattended, near-silent PAD
tuning with a timing oracle and a text oracle, and an unlimited number of trials.

- **#507 DDEC-01**: the face attempt budget (40/60 s, shared by every face request) never
  escalates, so an attacker gets about 43,000 hands-free presentation trials a day through
  the presence path alone.
- **#631 VPAD-01**: response latency told a PAD rejection (ends after about one inference)
  apart from a non-match (runs close to the full client budget) — a presentation-attack
  timing oracle.
- **#515 DPRS-01**: the unattended-presence attack is unbounded in time (follows from #507 on
  the presence path specifically).
- **#530 EVID-03**: `PasswordFailed` evidence is only captured while the camera is already
  warm, a roughly 10 s window.
- **#571 PPHY-03**: the per-UID daily evidence cap kept only the first 10 snapshots; covering
  the lens for ten wrong passwords burned the quota before the attempt that mattered.
- **#632 VPAD-02**: no upper face-size / minimum effective PAD context-scale gate, so a
  close-up artefact strips the model's trained context window.
- **#634 VPADB-01**: the PAM text `"Face verification unavailable."` revealed that the last
  capture had passed PAD and matched the owner — a text oracle layered on top of the timing
  one.

## 2. Owner Decision Boundary (read first)

The 40-attempts-per-60 s face budget (`RateLimitConfig::DEFAULT_MAX_ATTEMPTS`, ADR 2026-10-02
item (8) / risk (b)) is an open owner decision; the owner has not ruled. This batch:

- leaves `DEFAULT_MAX_ATTEMPTS = 40` and `DEFAULT_WINDOW_DURATION_NS = 60 s` **untouched**;
- adds the escalation as a **separate, additive** mechanism keyed on **spoof vetoes only**, a
  dimension the ADR never discusses;
- expresses every escalation parameter as a **configuration value** with a default, so a
  future ruling changes a default, not a design;
- does **not** close #507: the numeric sliding-window budget stays the owner's call. #515 and
  part of #530 stay open for the same reason (a `soos-remote` alert kind for spoof vetoes and
  sealing presence vetoes as evidence both reverse ADR 2026-10-02 decision (9), and waking the
  camera from `PasswordFailed` reverses a deliberate property) — both are owner calls this
  batch does not make.

## 3. Architect Design

Spec: `AI/architect_spec_face_backoff.md` (812 lines, 3 revision cycles).

- **`soos-policy` (new, pure, zero-I/O)**: `release_floor.rs` — `verdict_release_ns`, a
  `const` function selecting `decided_at_ns` for `Allow` and `max(decided_at_ns, floor_ns)`
  for everything else. `face_backoff.rs` — `FaceBackoff`/`FaceBackoffConfig`/
  `BackoffDecision`, a clockless per-UID escalating cool-down keyed on spoof vetoes, plus a
  pure line codec for persistence.
- **`soos-daemon` (new)**: `backoff_store.rs` — `FaceBackoffStore`, the one place this state
  touches disk (`/var/lib/soos/state/face-backoff.state`, mode `0600`), with the same
  directory-validation contract as `biometric-store`'s `validate_store_dir`; a rejected or
  uncreatable directory degrades to a non-persisted in-process back-off and never blocks
  startup.
- **`soos-daemon` (wiring)**: `dispatcher.rs` — the back-off gate (step 8c-1, after the rate
  limit attempt, before the camera wake), the denial hold (`hold_denial_until_floor`, applied
  to every post-scan return path, never to a pre-scan refusal), veto recording (step 8g, on
  the blocking pool next to the spoof-evidence write), and the `Pending(Some(Passing)) ->
  Deny` rendering. `presence/worker.rs` — the same back-off gate before the shared attempt is
  recorded, and veto recording on a `SpoofVetoed` outcome.
- **`soos-vision`**: `crop.rs` — `effective_pad_scale`, the single source of truth for
  `pad_crop_window`'s silent scale cap. `quality.rs`/`pipeline.rs`/`error.rs` —
  `min_pad_context_scale` config field (default 1.5), the `check_pad_context_scale` gate
  before any crop/PAD/embedding inference, `VisionError::FaceTooClose`.
- **`soos-daemon` consensus**: `FaceTooClose` mapped exactly like `FaceTooSmall`/`FaceBlurred`
  — never a veto (caveat `G202-01`).
- **`soos-evidence-store`**: `SnapshotClass::{Observed, Telemetry}` derived from
  `CapHeadroom::class()`, a per-UID per-date write-order ring index
  (`.daily_ring.<uid>`), and keep-most-recent eviction within a class once the per-UID cap is
  reached, replacing the bare refusal.
- **`soos-pam`**: `feedback_message` collapses `Deny`/`Unavailable`/`ProtocolError` to one
  text.

## 4. Plan Evaluation

`AI/plan_evaluator_report.md` (branch `fix/face-backoff-v2`, base `5db968c`, matching this
branch's merge-base): `VALIDATION_VERDICT: APPROVED` after 2 revision cycles (F1 pass 1: the
actual #634 pinning test correctly identified as `pam_feedback_tests`, not the tolerant
`pam_handle_tests` assertion; F2 pass 1: `FaceBackoffStore::open` directory contract; F3 pass
2: removed a self-contradictory `FaceBackoffStoreError` type while `open` stays infallible; F4
pass 2: four required directory-rejection test hooks specified). All 6 pillars (architecture,
PAM deadline/concurrency, panic safety, dependencies, confidentiality, test integrity) pass.

## 5. Tester Contract

Written before the implementation (inherited WIP commit, Phase 2 Red evidence recorded in
file doc comments):

| Row(s) | Test file |
|---|---|
| FBO1 | `crates/policy/tests/release_floor_tests.rs` (exhaustive + proptest) |
| FBO2 | `crates/daemon/tests/denial_timing_oracle_tests.rs` (measured, injected-clock, real dispatcher) |
| FBO4 | `crates/policy/tests/face_backoff_tests.rs` (escalation, decay, capacity, saturating-shift, codec fuzz) |
| FBO5 | `crates/daemon/tests/backoff_store_tests.rs` (happy path, 3 directory-rejection cases, missing-dir creation, oversize file) |
| FBO7 | `crates/pam/tests/pam_feedback_tests.rs`, `pam_handle_tests.rs` (tightened) |
| FBO8 | `crates/vision/tests/pad_context_scale_tests.rs` |
| FBO9 | `crates/daemon/tests/consensus_face_too_close_tests.rs` |
| FBO10 | `crates/evidence-store/tests/daily_ring_eviction_tests.rs` |

**Test integrity note (`AGENTS.md` "Zero Test Weakening")**: no test assertion was weakened.
Four defects were found and fixed in the inherited test *fixtures* (not the production
contracts they test):

1. `daily_ring_eviction_tests.rs::test_covered_lens_burning_quota_never_evicts_the_later_observed_capture`
   asserted `daily_count == per_uid_cap` after *every* write of a 10-write flood, including
   the first four writes before the cap is even reached — mathematically impossible under
   correct ramp-up behaviour. Fixed to `per_uid_cap.min(i)`, which still proves the ring never
   exceeds the cap once reached.
2. `consensus_face_too_close_tests.rs` derived its "perfect match" enrollment template by
   running the *same* too-close scene through the *same* pipeline that now correctly rejects
   it (`FaceTooClose`), so the harness's own "pre-fix sanity" panic fired once the #632 gate
   landed. Fixed by deriving the template through a second, gate-disabled twin pipeline
   (`min_pad_context_scale: 0.0`) sharing the same detector/PAD/extractor — enrollment
   predates this scene's own gate check, never the thing under test.
3. `denial_timing_oracle_tests.rs` built its mock camera at `320x240` while its mock detector
   assumed a `640x480` canvas (`MockFaceDetector::new_centered_face(640, 480, ..)`), so the
   face box exceeded the frame's own height and tripped the #632 gate as an unrelated side
   effect (`FaceTooClose { scale: 0.83, .. }`). Fixed by matching the camera resolution to the
   detector's assumed canvas, the same pattern already used in several sibling daemon
   fixtures (`common/mod.rs`, `daemon_followups_tests.rs`, `inference_budget_tests.rs`).
4. The same test's 6-sample sequential run of spoof vetoes against one dispatcher ran straight
   into the *default* `FaceBackoffConfig` (free_vetoes = 3): samples 5–6 were refused by the
   back-off gate itself before any scan started — a refusal deliberately **not** held per
   spec §2.7(b) — making them return near-instantly for a reason unrelated to the VPAD-01
   property under test. Fixed by wiring the dispatcher with
   `FaceBackoffConfig { free_vetoes: u32::MAX, .. }` for this fixture only, isolating the two
   independent mechanisms (#631 and #507) exactly as the spec's own §0 describes them.

A fifth, pre-existing clippy finding (`crates/policy/tests/face_backoff_tests.rs:197`,
`assert!(retry_after_ns <= u64::MAX)`, flagged by `clippy::absurd_extreme_comparisons` on
1.95.0) was tightened to `assert!(retry_after_ns <= config.max_cooldown_ns)`, matching the
sibling assertion in the next test and preserving the same bound, now expressed meaningfully.

## 6. Auditor Constraints (CLEARED)

1. `soos-policy` stays zero-I/O and clockless: both new modules take every clock reading from
   the caller; persistence lives only in `soos-daemon`.
2. No `unwrap`/`expect`/`panic` in production code on any new path; `FaceBackoffStore::open`
   is infallible by construction (no error type exists for it to return).
3. Every PAM pathway still ends in `PAM_IGNORE`; no verdict path was changed to ever answer
   `PAM_SUCCESS`.
4. `FaceTooClose` is mapped to `no_face()`, never a veto — proven by a dedicated contract test
   with a scene that would otherwise be a perfect live match.
5. The back-off state file is `0600`, the directory `0700`, both root-owned; a rejected
   directory degrades gracefully and is never a reason to fail closed on the whole pipeline.
6. No sensitive datum (frame, embedding, password) is logged by any new code path; the
   back-off log lines carry only `uid`, `vetoes` and durations.
7. The denial hold never exceeds the request deadline (`RequestDeadline::remaining` caps it),
   so it cannot itself create a PAM-side timeout that would be a different oracle.

## 7. Implementation

- `crates/policy/src/{release_floor.rs, face_backoff.rs, lib.rs}` (new modules + re-exports).
- `crates/daemon/src/backoff_store.rs` (new); `dispatcher.rs`, `consensus.rs`, `config.rs`,
  `pipeline.rs`, `main.rs`, `presence/worker.rs`, `lib.rs` (wiring, validation, gate
  placement).
- `crates/vision/src/{crop.rs, quality.rs, pipeline.rs, error.rs, lib.rs}` (the context-scale
  gate and its single source of truth).
- `crates/evidence-store/src/{store.rs, lib.rs}` (`SnapshotClass`, the ring index, the
  eviction).
- `crates/pam/src/lib.rs` (`feedback_message`).
- `crates/daemon/src/lock_state.rs` (header correction: the VPAD-01 fix closes the same early-
  end oracle on the raw PAM response, not only on this board).
- Docs: `Docs/PAM_MODULE.md` §8, `Docs/DAEMON.md` §1.4 (`[pipeline.evidence]`,
  `[pipeline.face_backoff]`, new), `Docs/EVIDENCE_STORE_CRATE.md` §4.3.2 (new), `Docs/
  LOCKSCREEN_WIDGET.md` §2, `Docs/POLICY_CRATE.md` §4.1–4.2 (new), `Docs/VISION_CRATE.md`
  §2.6.1 (new) and its matrix-mapping table.
- `AI/DECISIONS.md` (new ADR, three amendment annotations), `AI/VERIFICATION_MATRIX.md`
  (FBO1–FBO11, amended LSF3/PDM3).

## 8. Verification Results

NixOS host: `cargo test --locked --workspace --all-targets --all-features` cannot run here
(the default `download-binaries` ONNX Runtime feature needs a network fetch of a binary
incompatible with this host; `Docs/NIXOS.md` §2.1, §10). Every command below substitutes
`--no-default-features --features system-onnxruntime` (the same substitution
`Docs/NIXOS.md`'s distribution build command makes), which is feature-equivalent for every
crate this change touches.

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --locked --workspace --all-targets --no-default-features --features
  system-onnxruntime -- -D warnings`: one pre-existing error only
  (`crates/daemon/tests/status_memory_locked_tests.rs:69`, `clippy::arithmetic_side_effects`,
  raised only by local rustc 1.95.0 vs. the CI-pinned 1.98.1; `Docs/NIXOS.md`); no new error.
- `cargo test --locked -p soos-policy --all-features`: all green (`face_backoff_tests`,
  `release_floor_tests` included).
- `cargo test --locked -p soos-vision --no-default-features --features system-onnxruntime`:
  all green (`pad_context_scale_tests` included).
- `cargo test --locked -p soos-daemon --no-default-features --features system-onnxruntime`:
  all green after the fixture fixes of §5, including `denial_timing_oracle_tests` (stable
  across 4 consecutive runs) and `consensus_face_too_close_tests`.
- `cargo test --locked -p soos-evidence-store --all-features`: all green after the §5 fix
  (`daily_ring_eviction_tests` included).
- `cargo test --locked -p soos-pam --all-features`: all green.
- `cargo test --locked -p soos-invariants --lib` + differential run against `merge-base`
  (`Docs/NIXOS.md` §10 method): identical failing-test-name sets, confirming no new
  invariant failure.
- `cargo deny --locked check`: not installed locally; CI-only (`Docs/NIXOS.md`, host facts).
- `cargo test --locked --workspace --all-targets --no-default-features --features
  system-onnxruntime` (full run, `--no-fail-fast` not used): stopped at the first unrelated
  failure, `crates/biometric-store/tests/systemd_creds_adapter_tests.rs` (needs `/bin/cat` and
  `systemd-creds` at FHS paths absent on NixOS; untouched by this diff). Every crate this
  change touches was independently verified green above.

## 9. Known Limitations / Deferred

- **#507 (partial)**: the numeric 40/60 s sliding-window budget stays the owner's call (§2).
- **#515 (partial)**: the back-off now bounds presence presentation trials in time, but a
  `soos-remote` alert kind for spoof vetoes and sealing presence vetoes as evidence both need
  an ADR amendment the owner has not made.
- **#530 (partial)**: the ~10 s warm-camera window is documented as the accepted minimal
  mitigation; waking the camera from `PasswordFailed` is deliberately not implemented.
- `cargo-deny` and the full `--all-features` workspace test were not run locally on this
  NixOS host; CI is authoritative for both.

## 10. Post-Merge Update (after #675 and #674 landed)

- **Merge**: `main` (`eb69744`) merged into the branch; conflicts kept both sides (dispatcher
  fields and constructors, `main.rs` wiring, both ADR amendments of the 2026-10-02 presence
  entry, both matrix components). This walkthrough was renumbered 276 → 278.
- **Semantic merge fixes**: the shared fixture of `crates/daemon/tests/face_service_scope_tests.rs`
  (from #674) now sets `min_pad_context_scale: 0.0` like the other shared daemon fixtures
  (its 640x480 mock box on 320x240 frames tripped the #632 gate; no assertion changed), and
  `CONFIG_FILE_TABLES` in `tests/invariants/src/daemon_docs_contract.rs` declares 12 entries.
- **Escalation wrap (MAJOR, fixed)**: `base_cooldown_ns.checked_shl(k)` only rejects
  `k >= 64`; with the 30 s default every set bit is shifted out from `k = 54` (veto 58), so the
  cool-down fell back to 0 and a persistent attacker escaped the back-off. Now
  `base * 2^k` with a checked multiplication (`crates/policy/src/face_backoff.rs`), pinned by
  `test_default_config_escalation_never_falls_back_to_zero` and
  `test_non_power_of_two_base_escalation_is_monotonic_up_to_saturation` (both failed first).
- **Clock failure (MINOR, fixed)**: a failed `CLOCK_REALTIME` read fell back to `0`. The PAM
  gate now answers `Unavailable`/`InternalError`, the presence gate skips as
  `ClockUnavailable`, and a veto is stamped with the gate's instant when the later read fails
  (FBO11; three new tests, all failed first).
