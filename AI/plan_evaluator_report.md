# Plan Evaluation Report
- **Date**: 2026-12-02
- **Issue**: GitHub #485 — fix(policy): escalating face back-off and removal of the PAD oracles (part of #477, batch 8)
- **Branch**: `fix/face-backoff-v2`
- **Base commit**: `5db968c`

## 1. Coverage Matrix

| Acceptance line / prior finding | Spec element | Status |
|---|---|---|
| F1 (pass 1): correct #634 pinning test named | §1 scope table, row `soos-pam/tests/pam_feedback_tests.rs` | Confirmed: `test_feedback_unavailable_and_protocol_error_emit_generic_text` is the one that actually breaks; `pam_handle_tests::test_unavailable_feedback_is_a_single_generic_text` is correctly identified as tolerant and zero-evidence |
| F2 (pass 1): `FaceBackoffStore::open` directory contract | §2.3 doc comment | Confirmed: mirrors `validate_store_dir`/`create_store_dir` of `crates/biometric-store/src/store.rs` faithfully |
| F3 (pass 2): self-contradictory error type | §2.3 doc comment, revised | **Resolved** — no `FaceBackoffStoreError` type declared anywhere; `open` stays `-> Self` everywhere it is mentioned (§2.3 signature, §8 test-hook row); fail-soft behaviour reuses the existing file-parse-failure clause coherently |
| F4 (pass 2): missing test hook for directory rejection | §8 test-hook table | **Resolved** — 4 required tests specified (symlink, world/group-writable, foreign-owner, freshly-missing-dir), each with a concrete, falsifiable assertion |
| MINOR: `store.rs:598` citation | §2.5 prose | **Fixed** → now `store.rs:599-605`, verified byte-exact against current `crates/evidence-store/src/store.rs` |
| MINOR: ADR title truncated | §7, §10 | **Fixed** → both occurrences now read "Upstream-Parity PAD Crop Geometry and Multi-Scale Fusion", matching `AI/DECISIONS.md:70` |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `FaceBackoffStoreError` never declared | entire spec (grepped) | No such enum, no `Result` on `open` anywhere; the one textual mention (§2.3) is prose describing a discarded earlier draft | Match |
| `open(...) -> Self` consistent | §2.3 signature + §8 row | Single signature, repeated consistently, infallible | Match |
| `store.rs:599-605` is the bare refusal replaced by eviction | `crates/evidence-store/src/store.rs:599-605` | `if used >= per_uid_cap { return Err(EvidenceStoreError::DailyCapExceeded {...}); }` | Match |
| Mirrors `validate_store_dir`/`create_store_dir` | `crates/biometric-store/src/store.rs:954-999` | Real-dir / not-symlink / root-or-euid-owned / no `FORBIDDEN_STORE_DIR_BITS` (`0o022`) check; `create_store_dir` creates missing dir at `DirBuilder::mode`, re-asserts via `set_permissions` | Match |
| VERIFICATION_MATRIX stale rows LSF3/PDM3 | `AI/VERIFICATION_MATRIX.md:415,597` | Both rows describe the two-bucket text and cite `test_unavailable_feedback_is_a_single_generic_text` / `test_deny_feedback_is_identical_for_every_reason_class` as verified — exactly as the spec says must be amended | Match |
| ADR 2026-09-30 full title | `AI/DECISIONS.md:70` | "Upstream-Parity PAD Crop Geometry and Multi-Scale Fusion" | Match |
| `pad_consensus_tests.rs:113` pins `ConsensusDecision::verdict()` | `crates/policy/tests/pad_consensus_tests.rs` | `Pending(Some(FrameClass::Passing))`/`SpoofVetoed` assertions present (exact line drifted slightly with file edits but the pinning test and its assertions exist as described) | Match |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario: a rejected `state_dir` silently causes the daemon to refuse starting, locking the owner out of face auth entirely.
- Result: PASS. §2.3 explicitly rules this out — directory rejection degrades to in-memory-only state, never blocks startup (`G202-01`).

### Pillar 2 — PAM deadline & concurrency
- Failure scenario: the back-off store's mutex or file I/O blocks the hot path.
- Result: PASS. §2.3 states `check` is a map lookup under mutex on the hot path; `record_veto` persistence runs on `BlockingTasks`, after response-shaping, never in the PAM crate.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario: malformed persisted state or a permanently-rejected directory panics the daemon on restart.
- Result: PASS. §5 "parser allocates nothing per line ... never indexes, so arbitrary bytes cannot panic it (proved by a proptest)"; §2.3 directory failure is logged, not propagated as a panic or `Result::Err`.

### Pillar 4 — Dependencies
- Failure scenario: new back-off/persistence code pulls Tokio or `ort` into `soos-policy`.
- Result: PASS. §11.1 explicitly confirms both new policy modules stay in the portable-macOS set; persistence lives in `soos-daemon` precisely because `soos-policy` must stay zero-I/O (§7 last row, §11.1).

### Pillar 5 — Data confidentiality
- Failure scenario: a rejected, world-writable `state_dir` ends up holding readable per-UID veto history.
- Result: PASS, closed by F2/F4 together: a rejected directory is never written through (§2.3, and F4's 4 tests explicitly assert "no file appears under the symlink target / rejected dir after a `record_veto`"). Would a wrong implementation that silently follows a symlink or an accepted-anyway `0777` dir pass these tests? No — each of the 3 rejection tests would catch exactly that bug via the "no write-through" assertion.

### Pillar 6 — Test integrity
- Failure scenario: the #634 fix is TDD-evidenced by a test that would pass unmodified under the old two-bucket design.
- Result: PASS (resolved by F1 in pass 1, reconfirmed this pass): `test_feedback_unavailable_and_protocol_error_emit_generic_text` is a genuine pinning test on the two-bucket text and will fail under the one-bucket design, giving real Red/Green evidence; `test_unavailable_feedback_is_a_single_generic_text`'s `all.len() <= 2` tolerance is correctly identified as zero-evidence and excluded as the primary proof.

## 4. Findings

None CRITICAL or MAJOR.

- **[MINOR, non-blocking]** The F4 test hooks table does not state the root-conditional pattern the existing idiomatic test (`crates/biometric-store/tests/directory_validation_tests.rs::test_new_ownership_rule_against_effective_uid`) uses for the foreign-owner case (chown to UID 65534 only runs `if euid == 0`; otherwise the foreign-owner branch is simply not exercised). The tester-agent should follow that exact precedent rather than invent a different mechanism (e.g. mocking ownership), to stay consistent with the codebase's established style and to avoid a test that silently can't run as non-root in CI. Non-blocking — the precedent is unambiguous and the spec already names "mirrors `crates/biometric-store/src/store.rs`" as the contract to follow.
- **[MINOR, non-blocking]** The operational question of a `state_dir` that stays rejected across every daemon restart was reviewed: §2.3 implies `record_veto` re-logs on every failed persistence attempt (not just once at `open`), so the operator gets a recurring signal rather than a single silent warning for the life of the process. This is adequate given `G202-01`'s "never lock the owner out" priority and does not need an escalating-warning mechanism; recorded here only as a reviewed-and-accepted design point, not a required change.

## 5. Verdict

Both MAJOR findings from pass 2 (F3, F4) are fully and coherently resolved, both MINOR nits are fixed, the broader end-to-end consistency pass (scope table, type definitions, error taxonomy, constants, invariants, closed/deferred table) surfaced no stale cross-reference or orphaned concept, and all 6 pillars pass under renewed adversarial scrutiny. This spec has been through 2 full revision cycles with substantiated fixes each time; no new CRITICAL or MAJOR issue was found in this third pass.

VALIDATION_VERDICT: APPROVED
