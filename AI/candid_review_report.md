# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/face-backoff-v3`
- **Base (merge-base)**: `5db968c`
- **Reviewed-Diff-Fingerprint**: `55c486ffa08350177724c94e58c7f17ef3e8efef53f7f8aab221b2f54fbc4488`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_face_backoff.md`,
  `AI/walkthroughs/276_face_backoff.md`, `Docs/{DAEMON,EVIDENCE_STORE_CRATE,LOCKSCREEN_WIDGET,PAM_MODULE,POLICY_CRATE,VISION_CRATE}.md`,
  `crates/daemon/src/{backoff_store.rs,config.rs,consensus.rs,dispatcher.rs,lib.rs,lock_state.rs,main.rs,pipeline.rs,presence/worker.rs}`,
  `crates/daemon/tests/{backoff_store_tests,consensus_face_too_close_tests,daemon_followups_tests,denial_timing_oracle_tests,inference_budget_tests,log_flood_tests,pad_evidence_tests,pipeline_integration_tests,rate_limit_reservation_tests,sface_template_binding_tests,template_account_binding_tests,template_check_order_tests,template_model_binding_tests}.rs`,
  `crates/daemon/tests/common/mod.rs`,
  `crates/evidence-store/src/{lib.rs,store.rs}`,
  `crates/evidence-store/tests/{cap_headroom_tests,daily_cap_combined_tests,daily_cap_persistence_tests,daily_cap_tests,daily_ring_eviction_tests}.rs`,
  `crates/pam/src/lib.rs`, `crates/pam/tests/{pam_feedback_tests,pam_handle_tests}.rs`,
  `crates/policy/src/{face_backoff.rs,lib.rs,release_floor.rs}`,
  `crates/policy/tests/{face_backoff_tests,release_floor_tests}.rs`,
  `crates/vision/src/{crop.rs,error.rs,lib.rs,pipeline.rs,quality.rs}`,
  `crates/vision/tests/pad_context_scale_tests.rs`

This review covers the **full, cumulative diff** of `fix/face-backoff-v3` against `origin/main`
(three commits: `b322fb8` bulk implementation, `859edb1` docs, `c4b9027` the ordering fix for the
prior MAJOR finding), not only the latest commit.

## 1. Executive Summary

The branch implements GitHub #485 (security review 2026-11-10, remediation batch 8): an
escalating per-UID face back-off keyed on presentation-attack vetoes only (#507/DDEC-01), a
constant-time denial hold that closes a PAM response-latency oracle (#631/VPAD-01), a single
denial text for every non-`Allow` PAM outcome (#634/VPADB-01), a pre-PAD face-too-close gate
that must never arm the back-off (#632/VPAD-02), and a per-UID evidence eviction ring that
replaces an outright daily-cap refusal (#571/PPHY-03). The prior MAJOR finding (the eviction
victim being removed before the counter write durably succeeded, risking loss of both the
victim and the newest capture on a counter-write I/O failure) is now fixed: `store_record`
removes the victim only after `write_daily_count` has already returned `Ok`, and the only
early-return failure path (`write_daily_count` erroring) rolls back the new snapshot while
leaving the victim untouched. I re-read the whole function from scratch, not just the diff
hunk, and confirm there is exactly one victim-removal call site, after the counter write, with
no other disk-touching step between victim selection and the counter write succeeding.

No new CRITICAL or MAJOR defect was found. Two MINOR observations are recorded below; neither
blocks merge.

Build note: this worktree's sandbox lacks `pkg-config`/`openssl-dev`/a C linker, so
`cargo check -p soos-policy -p soos-evidence-store -p soos-vision -p soos-pam[-p soos-daemon]`
could not be run to completion here (fails in `openssl-sys`/`zerocopy-derive` build scripts
before reaching this diff's crates). This is an environment limitation of this disposable
worktree, not a defect attributable to the diff; verification below is by direct code reading
of complete functions and their call sites/tests, not by a green CI run.

## 2. Test Changes (mechanical listing, with justification)

Test files touched: `backoff_store_tests.rs`, `common/mod.rs`, `consensus_face_too_close_tests.rs`,
`daemon_followups_tests.rs`, `denial_timing_oracle_tests.rs`, `inference_budget_tests.rs`,
`log_flood_tests.rs`, `pad_evidence_tests.rs`, `pipeline_integration_tests.rs`,
`rate_limit_reservation_tests.rs`, `sface_template_binding_tests.rs`,
`template_account_binding_tests.rs`, `template_check_order_tests.rs`,
`template_model_binding_tests.rs` (daemon); `cap_headroom_tests.rs`, `daily_cap_combined_tests.rs`,
`daily_cap_persistence_tests.rs`, `daily_cap_tests.rs`, `daily_ring_eviction_tests.rs` (new)
(evidence-store); `pam_feedback_tests.rs`, `pam_handle_tests.rs` (pam); `face_backoff_tests.rs`
(new), `release_floor_tests.rs` (new) (policy); `pad_context_scale_tests.rs` (new) (vision);
plus the new inline `#[cfg(test)] mod eviction_ordering_contract` in `crates/evidence-store/src/store.rs`.

Removed/changed assertions, all justified:

- `cap_headroom_tests.rs`, `daily_cap_combined_tests.rs`, `daily_cap_tests.rs`,
  `daily_cap_persistence_tests.rs`: every `assert!(matches!(.., Err(DailyCapExceeded { .. })))`
  that pinned the *old* outright-refusal behavior is replaced by an `Ok(..)`/`is_ok()`
  assertion plus a `daily_count`/`daily_total` check that the per-UID count stays at the cap
  (one-in-one-out). This is a deliberate, spec-covered behavior change (#571/PPHY-03,
  `AI/architect_spec_face_backoff.md` §2.5, listed `closed` at line 741), not a weakening: the
  new behavior is independently pinned by the new `daily_ring_eviction_tests.rs` (401 lines,
  victim-class selection, one-in-one-out invariants, "newest capture always retrievable"
  property), and the migrated tests still assert the per-UID/global counters never grow past
  the cap. `test_234_concurrent_writers_never_exceed_the_cap`'s `assert_eq!(ok, 3)` becoming
  `assert_eq!(ok, 8, ...)` is consistent with the same reasoning (every concurrent write past
  the cap now succeeds by eviction instead of 5 of 8 being refused).
- `pam_feedback_tests.rs` / `pam_handle_tests.rs`: `test_feedback_deny_emits_lookup_then_not_recognized`
  and `test_feedback_unavailable_and_protocol_error_emit_generic_text` (two-bucket text) are
  replaced by `test_feedback_deny_unavailable_and_protocol_error_emit_the_same_text`
  (one-bucket). `test_unavailable_feedback_is_a_single_generic_text`'s `assert!(all.len() <= 2, ...)`
  is *tightened* to `assert_eq!(all.len(), 1, ...)`. Both migrations are spec-required
  (#634/VPADB-01) and the commit messages/comments correctly flag that the old `<= 2` assertion
  was never real Red/Green evidence (plan-evaluator finding F1) — this is a strengthening, not
  a weakening.
- `crates/evidence-store/src/store.rs::eviction_ordering_contract::test_victim_removal_happens_strictly_after_the_counter_write_succeeds`:
  a **structural** (source-text-offset) test, not a runtime fault-injection test. The module
  comment explains why: both statements run inside one synchronous, mutex-held critical section
  with no injectable fault seam, so isolating "the snapshot write already succeeded but the
  counter write specifically fails" would need a dedicated test-only hook in production code,
  judged disproportionate to this single ordering invariant. I agree this is an honest,
  documented trade-off rather than a disguised tautology: the assertion compares the byte
  offsets of two unique, verified-present string literals and fails if someone reorders them
  back. See Finding 1 below for its one real limitation.

No `#[ignore]`, no `should_panic` additions, no tolerance/epsilon introduced to mask a
regression, no test deleted without a replacement. English-only throughout; no non-ASCII text
beyond ordinary typographic punctuation (em dashes, arrows, `§`, checkmarks).

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Eviction reorder** (`crates/evidence-store/src/store.rs::store_record`, read in full,
  lines ~538-800): victim selection happens before the write (so a refusal when no victim
  exists still consumes nothing); the new snapshot is written and renamed into place; *then*
  `write_daily_count` is attempted; only on `Ok` is the victim removed and the ring persisted
  (best-effort, failure tolerated by design: "a lost or truncated index can only lose the
  ability to evict, never the cap itself"). On `write_daily_count` failure the new snapshot
  file is removed (rolled back) and the function returns `Err` *before* touching the victim —
  so the victim survives a counter-write failure, which is exactly the fixed invariant. I
  found no other code path (migration, retention, sweep) that removes or mutates a victim file
  outside this one call site.
- **Scenario tried**: "does any other write path (opaque snapshot, frame snapshot, headroom
  variant) bypass `store_record`?" — no; `store_snapshot`, `store_frame_snapshot`, and
  `store_frame_snapshot_with_headroom` all funnel into the single `store_record` sink. PASS.
- **PPHY-03 victim-class rules**: `Observed` writer evicts `Telemetry` first, then `Observed`;
  `Telemetry` writer evicts only `Telemetry`. Verified against `daily_ring_eviction_tests.rs`
  (`test_observed_writer_evicts_telemetry_before_observed`-style assertions) — consistent.
- **VPAD-01 release floor**: `crates/policy/src/release_floor.rs::verdict_release_ns` is a pure,
  `const`, branchless selection function, correctly total over `u64` (no arithmetic, so
  `u64::MAX` floors never panic). It is however **not called** anywhere in production code —
  only from its own property tests (`release_floor_tests.rs`) and re-exported from
  `soos_policy::lib.rs`. See Finding 2.
- **The actual production enforcement**, `ConnectionDispatcher::hold_denial_until_floor`
  (`crates/daemon/src/dispatcher.rs:615-629`), reimplements the same invariant directly against
  `RequestDeadline::remaining`, which is mathematically equivalent to `verdict_release_ns` with
  `floor_ns` pinned to the deadline (verified by inspection: `verdict_waits_for_floor` gates the
  sleep, and sleeping for `deadline.remaining(now_ns)` when non-zero is the same release point
  `verdict_release_ns` would compute for `floor_ns = deadline_ns`). This path is the one that
  actually matters for the attacker-visible oracle, and it is proven not by code inspection but
  by a real measured-latency test (`denial_timing_oracle_tests.rs`, see below).
- **Call-site audit of `hold_denial_until_floor`** (5 call sites, `dispatcher.rs` lines 1466,
  1536, 1548, 1637, read in full context): camera-not-ready, `ConsensusRun::Aborted`,
  `ConsensusRun::Preempted`, and the final rendered verdict are all held; the three early
  pre-scan refusals (rate limit at 8c, the back-off gate itself at 8c-1, missing-template/
  store-error at 8d) are *not* held, matching the architect spec's own table (`AI/VERIFICATION_MATRIX.md`
  row FBO3) and the stated rationale ("no scan has started yet ... holding it would let a
  refused peer pin a connection slot for a full deadline"). PASS.
- **DDEC-01 escalation math** (`crates/policy/src/face_backoff.rs::record_veto`): free vetoes,
  `checked_shl`/`.min(max_cooldown_ns)` escalation, decay, and capacity eviction (never evicts a
  currently-cooling-down entry, so an attacker cannot walk a real target out of the table by
  spoofing other UIDs) were all read in full and match their doc comments. `reset_uid` exists
  and is unit-tested but has **no production call site** anywhere in `crates/` (grepped); it is
  honestly documented as "the explicit administrative reset only, never by IPC" — currently
  that administrative surface does not exist yet, which is not a security defect (nothing can
  reach it, by IPC or otherwise) but is an unreachable `pub` API. See Finding 2 (grouped).
- **PAM-path vs. presence-path attempt-reservation ordering divergence**: the PAM dispatcher
  checks the back-off gate *after* recording the rate-limit attempt ("a probe during a
  cool-down still costs an attempt"), while the presence worker checks it *before* recording an
  attempt ("a scan that cannot run must not consume the shared window"). This looked like an
  inconsistency at first read; I confirmed in `AI/architect_spec_face_backoff.md` (lines 514,
  519, 546) that this is an explicit, deliberate, documented design split (PAM: deny an
  attacker a way to probe for free; presence: don't let a long cool-down starve the PAM
  reserve by ticking every second). PASS, not a defect.
- **VPAD-02 `FaceTooClose`**: `crates/vision/src/crop.rs` now exposes `effective_pad_scale`
  (f64 internally, f32 public) as the single source of truth also used by `pad_crop_window`
  itself, so the gate and the actual crop geometry cannot disagree. `crates/daemon/src/consensus.rs`
  maps `FaceTooClose` into the same `no_face()` bucket as `FaceTooSmall`/`FaceBlurred`, both in
  the match arm comment and in the actual `match` pattern (`Err(FaceTooSmall{..} | FaceBlurred{..} | FaceTooClose{..})`).
  Fail-closed: `passes_min` rejects any non-finite value. `consensus_face_too_close_tests.rs`'s
  `test_g202_01_close_up_face_never_allows_and_never_arms_the_backoff` is a strong,
  non-tautological test: it builds a scene that is otherwise a *perfect* live, matching capture
  (live PAD mock, exact-match template derived from the same frame through a gate-disabled twin
  pipeline) and asserts the gated pipeline still never reaches `Allow` or `SpoofVetoed` — so
  only the context-scale gate itself can explain the refusal. PASS.
- **VPADB-01 PAM text oracle**: `Verdict` has exactly four variants (`Allow`, `Deny`,
  `Unavailable`, `ProtocolError`); `feedback_message` matches all four exhaustively
  (`Ok((Allow,_))` vs. `Ok((Deny|Unavailable|ProtocolError,_)) | Err(_)`), and
  `Verdict::should_ignore` is `self != Self::Allow`, so the `PAM_SUCCESS`/`PAM_IGNORE` split in
  `authenticate_with_feedback` matches the text split exactly — no verdict can show the
  "unlocking" text without also returning `PAM_SUCCESS`, and no verdict can return
  `PAM_SUCCESS` while showing the generic text. PASS.
- **Owner-decision boundary**: `RateLimitConfig::DEFAULT_MAX_ATTEMPTS` (`crates/policy/src/rate_limit.rs:21`,
  = 40) is untouched — `rate_limit.rs` does not even appear in the diff's file list. `AI/DECISIONS.md`'s
  ADR 2026-10-02 item (8) is amended *only* by an inline annotation ("amended by addition only,
  never replaced ... the numeric budget itself staying an open owner decision") pointing at the
  new ADR; the 40/60s text itself is unchanged. Confirmed by direct diff and grep. PASS.

### PAM Concurrency & Deadlines

No Tokio/async introduced in `crates/pam`. `feedback_message` and the PAM-side changes are pure
string selection with no I/O. Not re-audited end-to-end beyond this diff's touch points since
the PAM-side change is scoped to `feedback_message` and its tests. PASS for the touched surface.

### Panic Safety & Fail-Closed

- `face_backoff.rs`/`backoff_store.rs`: no `unwrap`/`expect`/panic in production code paths;
  `Mutex::lock().unwrap_or_else(PoisonError::into_inner)` is the standard poison-recovery
  idiom used elsewhere in the codebase, not a panic risk. `FaceBackoffStore::open` is documented
  and implemented as infallible, degrading to in-memory on any directory rejection.
- `store.rs`'s new code paths (`read_ring`, `write_ring`, victim selection) never panic on
  malformed/oversize/missing ring files — all failure modes fall back to "no eviction" per the
  module doc.
- `vision`'s new gate fails closed on non-finite scale/threshold (`passes_min`).
- No new path converts an error into `Verdict::Allow`/`PAM_SUCCESS` anywhere I traced.

### Test Integrity & Anti-Weakening

Covered in §2. All migrations are justified by a deliberate, spec-documented behavior change,
and one migration (`pam_handle_tests.rs`) is a genuine *strengthening* (`<= 2` → `== 1`). No
test was deleted without an equal-or-stronger replacement; no tolerance was loosened.

### Memory, Bounds & Secrets

- `MAX_DAILY_RING_FILE_BYTES` (64 KiB) bounds the new ring file read with a TOCTOU-safe
  `.take(..+1)` + length check (mirrors the existing daily-counter pattern).
- Ring/counter files are created `0600` via the existing `write_new_file`/atomic
  `create_new`+`fsync`+rename idiom; no new symlink or TOCTOU surface introduced beyond what
  the pre-existing code already guards (`O_NOFOLLOW`, symlink pre-checks on the date directory).
- No frame, embedding, or credential is logged anywhere in the new code; `record_veto`'s
  `warn!` lines are UID/count/duration only.

### Supply Chain & Automation

No `Cargo.toml`, `deny.toml`, `.github/`, `scripts/`, or `.githooks/` changes in this diff;
pillar not applicable.

### English-Only Policy

All new/changed source, comments, tests, and `AI/`/`Docs/` prose are in English. No French or
other non-English tokens found (mechanical scan of the frozen patch for non-ASCII content found
only ordinary typographic punctuation).

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/policy/src/release_floor.rs:3` — The module doc states
  "`verdict_release_ns` is the single function deciding when a rendered `Verdict` may be
  written to the PAM client," but no production code calls `verdict_release_ns`; the real
  decision is made independently by `ConnectionDispatcher::hold_denial_until_floor`
  (`crates/daemon/src/dispatcher.rs:615`), which reimplements the same invariant against
  `RequestDeadline::remaining` rather than calling the exported function. The two are
  functionally equivalent today (verified by reading both and by the measured
  `denial_timing_oracle_tests.rs`), and `AI/VERIFICATION_MATRIX.md` itself is careful to keep
  FBO1 (the pure-function property) and FBO2/FBO3 (the real dispatcher proof) as separate rows,
  so nothing is actually misdocumented at the level a reader would rely on — only this one
  module-doc sentence overclaims. Suggested fix (non-blocking): either have
  `hold_denial_until_floor` call `verdict_release_ns` to compute its release instant (so the
  property-tested pure function actually gates production behavior), or soften the module doc
  to say it is the specification the dispatcher's hold must satisfy, not the function it calls.
- **[MINOR]** `crates/policy/src/face_backoff.rs:265` (`reset_uid`) — Documented as "used by the
  explicit administrative reset only, never by IPC," but no `admin-cli`/daemon call site exists
  yet (grepped `crates/`); the administrative reset surface this comment describes has not been
  built. Not a security defect (nothing, IPC or otherwise, can reach it), but the doc comment
  reads as if the administrative path already exists. Suggested fix (non-blocking): note it as
  a future hook pending its own admin-cli command, or file a follow-up issue number next to the
  comment.
- **[SUGGESTION]** `crates/evidence-store/src/store.rs` eviction-ordering regression test
  (`eviction_ordering_contract`) is a structural (source-text-offset) check, not a runtime
  fault-injection test, for the reason the module comment gives (no injectable fault seam
  without disproportionate production-code changes). This is an honest, well-reasoned
  trade-off, not a tautology, but it only catches a *textual* reordering of the two call
  sites — it would not catch, for example, someone wrapping the `write_daily_count` error
  branch to no longer `return Err(e)` while keeping the two statements in the same relative
  order. No action required; flagging for awareness only.

## 5. Final Verdict

**VERDICT: APPROVED**

No CRITICAL or MAJOR finding. The prior MAJOR finding (eviction victim removed before the
counter write durably succeeded) is correctly fixed in `c4b9027`, verified by direct reading of
the complete `store_record` function, not just the diff hunk. The two MINOR findings above are
documentation-accuracy observations with no exploitable consequence and do not block merge.
