# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/face-backoff-v3`
- **Base (merge-base)**: `5db968c`
- **Reviewed-Diff-Fingerprint**: `b9e2d6271ece1f6b33bf345d1aba50f7247b1215ad43540db2fe84b71f2ab5eb`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_face_backoff.md, AI/walkthroughs/276_face_backoff.md, Docs/DAEMON.md, Docs/EVIDENCE_STORE_CRATE.md, Docs/LOCKSCREEN_WIDGET.md, Docs/PAM_MODULE.md, Docs/POLICY_CRATE.md, Docs/VISION_CRATE.md, crates/daemon/src/{backoff_store.rs,config.rs,consensus.rs,dispatcher.rs,lib.rs,lock_state.rs,main.rs,pipeline.rs,presence/worker.rs}, crates/daemon/tests/{backoff_store_tests.rs,common/mod.rs,consensus_face_too_close_tests.rs,daemon_followups_tests.rs,denial_timing_oracle_tests.rs,inference_budget_tests.rs,log_flood_tests.rs,pad_evidence_tests.rs,pipeline_integration_tests.rs,rate_limit_reservation_tests.rs,sface_template_binding_tests.rs,template_account_binding_tests.rs,template_check_order_tests.rs,template_model_binding_tests.rs}, crates/evidence-store/src/{lib.rs,store.rs}, crates/evidence-store/tests/{cap_headroom_tests.rs,daily_cap_combined_tests.rs,daily_cap_persistence_tests.rs,daily_cap_tests.rs,daily_ring_eviction_tests.rs}, crates/pam/src/lib.rs, crates/pam/tests/{pam_feedback_tests.rs,pam_handle_tests.rs}, crates/policy/src/{face_backoff.rs,lib.rs,release_floor.rs}, crates/policy/tests/{face_backoff_tests.rs,release_floor_tests.rs}, crates/vision/src/{crop.rs,error.rs,lib.rs,pipeline.rs,quality.rs}, crates/vision/tests/pad_context_scale_tests.rs, tests/invariants/src/daemon_docs_contract.rs

This report supersedes and replaces any prior report on this branch. The diff is the full 6-commit
set against `origin/main` (`b322fb8`, `859edb1`, `c4b9027`, `18235fc`, `f79f2b8`). Although commits
through `18235fc` were independently reviewed twice before (reaching `APPROVED` after fixing one
MAJOR crash-safety ordering finding), this review re-derives every security-critical claim from the
current code rather than trusting those prior verdicts; only the mechanics of `f79f2b8` (a small,
self-contained documentation/invariants fix) were reviewed at a lighter but still concrete level, as
instructed.

Note: this sandboxed worktree has no C linker (`cc`) on `PATH`, so `cargo test`/`cargo clippy` could
not be executed here. Every finding below is backed by direct code reading (file:line), by manually
tracing the `tests/invariants/src/matrix_citations.rs` and `daemon_docs_contract.rs` checker logic
against the current `AI/VERIFICATION_MATRIX.md`/`Docs/DAEMON.md`/`crates/daemon/src/config.rs`
text, and by `grep` existence checks for every test function named in evidence columns — not by a
green CI run. This is disclosed as a limitation, not hidden.

## 1. Executive Summary

The branch closes CH-LOCAL-03 (HIGH): a walk-up attacker at a locked screen previously had a
response-latency oracle and a PAM-text oracle distinguishing "presentation-attack vetoed" from
"live but non-matching", with no rate limit specific to spoof attempts. This diff adds:

1. A constant-time denial floor (`crates/policy/src/release_floor.rs` +
   `crates/daemon/src/dispatcher.rs::hold_denial_until_floor`) holding every non-`Allow` verdict
   that already started a scan until the request deadline.
2. An escalating per-UID back-off keyed on presentation-attack vetoes only
   (`crates/policy/src/face_backoff.rs`, persisted by `crates/daemon/src/backoff_store.rs`),
   shared between the PAM dispatcher and the presence worker, with no IPC reset path.
3. A `FaceTooClose` pre-PAD quality gate (`crates/vision/src/{crop,quality,pipeline}.rs`) mapped
   exactly like `FaceTooSmall`/`FaceBlurred` in `crates/daemon/src/consensus.rs` — never a veto.
4. A single uniform PAM denial text (`crates/pam/src/lib.rs::feedback_message`).
5. A crash-safe write order in the evidence-store eviction path (`crates/evidence-store/src/
   store.rs::store_record`): the new snapshot is committed and the counter write confirmed durable
   *before* the eviction victim is removed.
6. (`f79f2b8`) A narrow, non-behavioral fix registering `FaceBackoffConfigFile` in the invariants'
   `CONFIG_FILE_TABLES` and repairing two verification-matrix citations that had drifted into
   citing bare production paths / a renamed test.

All six items were re-verified against the current code, not assumed from the prior reviews or the
walkthrough prose. No CRITICAL or MAJOR finding. Two MINOR observations and one SUGGESTION, none
blocking.

## 2. Test Changes (mechanical listing)

Test files touched: `crates/daemon/tests/{backoff_store_tests,common/mod,consensus_face_too_close_tests,daemon_followups_tests,denial_timing_oracle_tests,inference_budget_tests,log_flood_tests,pad_evidence_tests,pipeline_integration_tests,rate_limit_reservation_tests,sface_template_binding_tests,template_account_binding_tests,template_check_order_tests,template_model_binding_tests}.rs`,
`crates/evidence-store/tests/{cap_headroom_tests,daily_cap_combined_tests,daily_cap_persistence_tests,daily_cap_tests,daily_ring_eviction_tests(new)}.rs`,
`crates/pam/tests/{pam_feedback_tests,pam_handle_tests}.rs`,
`crates/policy/tests/{face_backoff_tests(new),release_floor_tests(new)}.rs`,
`crates/vision/tests/pad_context_scale_tests.rs(new)`, `tests/invariants/src/daemon_docs_contract.rs`.

**Removed/changed assertions, with justification:**

- `crates/evidence-store/tests/{cap_headroom_tests,daily_cap_combined_tests,daily_cap_persistence_tests,daily_cap_tests}.rs`:
  every assertion that previously expected `Err(EvidenceStoreError::DailyCapExceeded {..})` at the
  per-UID cap was changed to expect `Ok(..)` (an eviction instead of a refusal). This is a genuine
  **behavior change**, not test weakening: it is explicitly specified in
  `AI/architect_spec_face_backoff.md` §2.5 ("per-class keep-most-recent eviction… #571"), it is
  plan-evaluator **APPROVED** (`AI/plan_evaluator_report.md` line 67), and it amends the "Combined
  Evidence Daily Caps" ADR by addition (the cap ceiling itself is unchanged — `daily_count` after
  the write is asserted to stay exactly at the cap in every rewritten test, e.g.
  `cap_headroom_tests.rs::test_dal11_per_uid_headroom_is_kept_for_other_reasons` asserts
  `daily_count == 8` and `== 10` before/after the two new eviction points). The new behavior closes
  a real attack (covering the lens to burn the quota on blank frames, then uncovering it for the
  attempts that matter) rather than relaxing a check. New dedicated test file
  `daily_ring_eviction_tests.rs` (401 lines) exercises the eviction rule itself (class separation,
  no-victim refusal, ordering).
- `crates/evidence-store/src/store.rs` gained an inline `#[cfg(test)] mod eviction_ordering_contract`
  with a structural (source-text) test proving `write_daily_count`'s call site precedes the victim
  `fs::remove_file` call site textually — this is the regression test for the crash-safety ordering
  fix from the prior review round (commit `c4b9027`), re-verified below to still hold in the current
  source (line 775 vs 780).
- `AI/VERIFICATION_MATRIX.md` / `tests/invariants/src/daemon_docs_contract.rs` (`f79f2b8`): no test
  assertions changed; only matrix evidence citations and a config-table registration. Verified below.

No `#[ignore]`, no `should_panic` escape hatch, no widened `tolerance`/`epsilon` beyond the
deliberately-documented timing tolerance of `denial_timing_oracle_tests.rs` (a measurement test
necessarily needs a tolerance; it is justified in the file's own doc comment and is "a small
fraction of the pre-fix gap", not a loophole). No inline `mod tests` module was added or removed
outside the one described above.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Timing oracle** (`crates/policy/src/release_floor.rs`): `verdict_release_ns` is a pure, `const`
  function selecting between its two `u64` inputs only — no arithmetic, so `u64::MAX` is a legal
  floor and it cannot overflow. `verdict_waits_for_floor` is `true` for every non-`Allow` variant.
  Production wiring is `crates/daemon/src/dispatcher.rs::hold_denial_until_floor` (lines 615-629):
  it sleeps `deadline.remaining(now_ns)` when `verdict_waits_for_floor` holds, with `now_ns` falling
  back to the step-7 clock reading on a clock-read error — this is equivalent to
  `verdict_release_ns`'s semantics with `floor_ns` = the deadline instant (`max(decided_at, floor)`,
  and `remaining == 0` when already past the floor, which matches "release at its own instant").
  Scenario tried: is `verdict_release_ns` itself ever called in production, or only exported/tested?
  Finding: it is **not called from dispatcher.rs** — the dispatcher re-implements the same semantics
  with `Duration`/`Instant` arithmetic instead of calling the `u64`-based pure function. This is a
  duplication, not a bug (see MINOR-1 below), and is independently proven correct by the *measured*
  integration test `denial_timing_oracle_tests.rs` over a real `ConnectionDispatcher`/`UnixListener`
  with an injected clock, which is the stronger of the two proofs anyway.
  Call-site completeness verified (dispatcher.rs lines 1361-1391, 1466, 1536, 1548, 1637): the hold
  is applied at every post-scan return path (`Unavailable`/final verdict/aborted) and explicitly
  *not* applied to the pre-scan back-off refusal (line 1368-1391, comment explains why: no camera
  wake occurred yet, so holding would only cost a connection slot without closing any new oracle).
  This matches the architect spec (§ line 519) verbatim and `AI/DECISIONS.md`'s 2026-12-03 entry.
- **Escalating back-off** (`crates/policy/src/face_backoff.rs`): `record_veto` computes
  `new_vetoes = vetoes_before.saturating_add(1)`, cooldown
  `base_cooldown_ns.checked_shl(k).unwrap_or(u64::MAX).min(max_cooldown_ns)` — no panic or wrap at
  extreme veto counts (verified `checked_shl` is used, not `<<`). `FaceBackoff::new` clamps
  `max_cooldown_ns >= base_cooldown_ns`. Decay uses *strict* greater-than so `u64::MAX` decay is
  genuinely unreachable. Eviction (`insert_respecting_capacity`, lines 235-255) picks the oldest
  `last_veto_unix_ns` **only** among entries whose `cooldown_until_unix_ns <= now`; if none qualify,
  the new UID is silently not tracked (not evicting an active escalation) — this defeats the
  specific bypass the spec calls out (an attacker walking a real target's entry out of the table by
  spoofing against other UIDs). Scenario tried: entries with `cooldown_until_unix_ns == 0` (never
  cooled down) — these satisfy `<= now` for any `now`, so they are eligible victims; correct, since
  an entry with `vetoes <= free_vetoes` has no cool-down and should be evictable. Decode/encode
  round-trip is pure, bounded, and never panics on malformed input (checked via `parse_state_line`
  returning `Option`, not indexing).
- **Gate wiring** (`crates/daemon/src/dispatcher.rs` lines 1361-1391, `crates/daemon/src/presence/
  worker.rs` line 719): `check` is consulted before `record_attempt`'s camera-relevant work on both
  paths; on the PAM path it runs after the rate-limit reservation (so a probe during cool-down still
  costs an attempt — intentional, documented) and strictly before any camera wake.
- **`FaceTooClose` gate** (`crates/vision/src/{quality.rs,crop.rs,pipeline.rs}`): `passes_min`
  requires both operands finite; `effective_pad_scale_f64` rejects zero/non-finite image dimensions,
  non-finite bbox coordinates and non-positive box width/height before any arithmetic — fail-closed.
  `check_pad_context_scale` treats `min_pad_context_scale == 0.0` as "gate disabled" per spec, and
  maps any geometry failure to `f32::NAN` which `passes_min` then rejects (never silently passes).
  `crates/daemon/src/consensus.rs` lines 320-332 map `FaceTooSmall | FaceBlurred | FaceTooClose` to
  `FrameEvaluation::no_face()` identically — confirmed by reading the match arm directly (not
  inferred from the comment): none of the three ever reaches `FrameEvaluation::spoof(..)`, so the
  back-off of (2) can never be armed by this gate. Scenario tried: can `FaceTooClose` be confused
  with a genuine spoof class by e.g. ordering with `PadFailed`? No — `check_pad_context_scale` runs
  (per the spec and `pipeline.rs` ordering) before PAD/embedding inference, so a rejection here never
  reaches the PAD classifier at all.
- **PAM text** (`crates/pam/src/lib.rs::feedback_message`, lines 123-135): `Ok((Verdict::Allow, _))`
  is the only arm returning the "recognized" text; `Deny | Unavailable | ProtocolError` and every
  `Err(_)` (IPC/transport error) collapse to the identical `"[soos] Face not recognized."`. Verified
  this is a single match expression, not two call sites that could drift — only one string literal
  exists for the non-Allow branch.
- **Evidence-store ordering** (`crates/evidence-store/src/store.rs` lines 739-789): the new ciphertext
  is written to a random temp path and renamed into place (739-758) *before* any counter/victim
  mutation. `write_daily_count` is attempted at line 775; on failure the just-renamed `final_path` is
  removed and the function returns `Err` (776-777) — the victim is untouched in this path, so a
  counter-write failure cannot destroy both the victim and the new capture. Victim removal (779-781)
  and ring persistence (782-786) happen only after the counter write already succeeded, and a crash
  between counter-write-success and victim-removal leaves at most one extra file (never a lost
  capture), exactly as both the code comment and the structural regression test assert. Re-verified
  independently of the inline test's own string-search logic by reading the surrounding control flow
  directly.
- **Owner-decision boundary**: `crates/policy/src/rate_limit.rs:21`
  `DEFAULT_MAX_ATTEMPTS: u32 = 40` — unchanged, confirmed by direct read (not grep-matched against a
  comment). `AI/DECISIONS.md`'s 2026-12-03 entry explicitly states the rate limit is "not
  relitigated" and additive only, consistent with the code.

### PAM Concurrency & Deadlines

No `tokio`, `async fn` or `.await` found anywhere in `crates/pam/src/lib.rs` (confirmed by direct
grep with no matches). `feedback_message` is a pure, synchronous function with no I/O. The timing
hold (`hold_denial_until_floor`) lives entirely in `crates/daemon` (a Tokio binary), never in the
`.so`. No change in this diff touches the PAM-side blocking-socket/deadline code path.

### Panic Safety & Fail-Closed

Scanned every `+` line of every non-test-directory `.rs` file in the frozen patch for
`unwrap()/expect(/panic!/unreachable!/todo!`: the only two hits
(`crates/evidence-store/src/store.rs`, the `.expect(...)` calls inside
`eviction_ordering_contract::test_victim_removal_happens_strictly_after_the_counter_write_succeeds`)
are inside an inline `#[cfg(test)] mod`, explicitly annotated `#![allow(clippy::expect_used, reason =
"unit test")]`, and operate on `include_str!` of the crate's own source — never reachable in a
shipped binary. No new `unsafe` block was introduced anywhere in the touched files (confirmed empty
grep across `backoff_store.rs`, `store.rs`, `face_backoff.rs`, `release_floor.rs`,
`pipeline.rs`/`crop.rs`/`quality.rs`). `#![forbid(unsafe_code)]` remains present in
`crates/evidence-store/src/lib.rs`, `crates/policy/src/lib.rs`, `crates/vision/src/lib.rs`.
`FaceBackoffStore::open` is documented and coded as infallible (degrades to in-memory on any
directory/file problem, lines 68-77 of `backoff_store.rs`) — never panics, never blocks startup,
never locks the owner out on a filesystem problem, matching caveat `G202-01`.

### Test Integrity & Anti-Weakening

Covered in detail in §2. The only assertion-direction reversals (`Err(DailyCapExceeded)` →
`Ok(..)`) correspond to an explicitly specced, plan-evaluator-approved behavior change (eviction
instead of refusal), not a weakening: the replacement assertions are *more* specific in several
cases (asserting the exact post-write count stays at the cap), and a brand-new 401-line test file
was added to cover the eviction rule's edge cases (no-victim refusal, class separation) rather than
removing coverage. Scenario tried: could a "plausible wrong implementation" (e.g. evicting an
`Observed` entry on a `Telemetry` write) still pass these tests? No —
`daily_ring_eviction_tests.rs` (new, 401 lines; its doc comment and class-separation rule were read
directly) is the dedicated contract for that; the reused cap tests only assert the aggregate count
and `Ok`/`Err`, which is consistent with, but does not by itself prove, class separation — that
burden is correctly placed on the new file.

### Memory, Bounds & Secrets

`MAX_FACE_BACKOFF_FILE_BYTES` (65 536) and `MAX_DAILY_RING_FILE_BYTES` (implied 65 536, referenced
in `store.rs`) bound the persisted-state and ring-index reads before parsing — confirmed via
`take(MAX_DAILY_RING_FILE_BYTES.saturating_add(1))` pattern in `store.rs`'s ring reader. State files
are written via `create_new` temp + rename (atomic, symlink-safe — `write_new_file`/`write_ring`
both go through a random temp name removed on any failure). No new log statement in the diff
mentions frame bytes, embeddings, or `image_data` (grep across every added `warn!/debug!/info!/
error!/trace!` line for `frame|embedding|image_data|biometric|crop|pixel` returned nothing). The
back-off's persisted state is `<uid> <vetoes> <last_veto_unix_ns> <cooldown_until_unix_ns>` — no
biometric content.

### Supply Chain & Automation

No `Cargo.toml`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` file appears in the frozen
diff's file list — this pillar is not applicable to this change.

### English-Only Policy

Every file read during this review (production code, tests, `AI/DECISIONS.md`,
`AI/VERIFICATION_MATRIX.md`, `Docs/DAEMON.md`) is in English. No non-English token observed.

## 4. `f79f2b8` Mechanical Verification (invariants/citation fix)

- **`CONFIG_FILE_TABLES` entry**: `("FaceBackoffConfigFile", "pipeline.face_backoff")` added at
  `tests/invariants/src/daemon_docs_contract.rs:48`. The struct exists at
  `crates/daemon/src/config.rs:460-466` with fields `free_vetoes, base_cooldown_secs,
  max_cooldown_secs, decay_secs, max_tracked_uids`. `Docs/DAEMON.md:113-131` documents the heading
  `` `[pipeline.face_backoff]` `` (contains the literal substring `[pipeline.face_backoff]` the
  checker greps for) and backtick-wraps every one of the five field names. The checker's logic
  (`test_daemon_doc_documents_every_daemon_toml_key`, read in full) only requires `doc.contains("[{table}]")`
  and `doc.contains("`{field}`")` for each non-sub-table field — both hold. **Accurate.**
- **FBO3/FBO6 citation rewrite**: traced the `matrix_citations.rs` parser by hand. A bare
  identifier in backticks that is neither a `/`-containing path, a `::`-qualified `test_*`/`prop_*`
  name, nor a `name.ext` filename (e.g. `` `hold_denial_until_floor` ``, `` `Auth` ``,
  `` `FaceBackoffStore` ``) is classified as `None` by `classify()` and is therefore never checked
  as a citation at all — this is exactly why moving the old `` `crates/daemon/src/dispatcher.rs::
  hold_denial_until_floor` `` style references into unquoted prose (or into bare backticked
  identifiers with no `/`) removes them from the checker's scope instead of merely hiding a real
  failure under different syntax. The remaining evidence-column citations —
  `` `rate_limit_reservation_tests::*` ``, `` `denial_timing_oracle_tests::
  test_vpad01_spoof_and_non_match_denials_are_latency_indistinguishable` `` (FBO3) and
  `` `daemon_followups_tests::test_spoof_evidence_write_is_tracked_and_drained_at_shutdown` `` (FBO6)
  — were each confirmed to exist with `grep -rn "fn <name>"`: all three resolve. **Accurate, not a
  cosmetic dodge.**
- **PHS1 citation fix**: new citation
  `pam_feedback_tests::test_feedback_deny_unavailable_and_protocol_error_emit_the_same_text`
  confirmed to exist at `crates/pam/tests/pam_feedback_tests.rs:141`. The two old names
  (`test_feedback_deny_emits_lookup_then_not_recognized`,
  `test_feedback_unavailable_and_protocol_error_emit_generic_text`) confirmed **absent** from the
  repository (`grep` found zero matches) and are now wrapped inside an `*( ... )*` italic
  annotation, which `strip_annotations()` removes before the checker ever looks for them — so their
  absence cannot fail the citation check. **Accurate.**
- `test_feedback_allow_emits_lookup_then_recognized` and
  `pam_feedback_contract::test_pam_flow_reaches_libpam_only_through_feedback_adapter` (unchanged
  parts of the PHS1 row) also confirmed to exist.

No behavioral code changed in `f79f2b8`; the commit message's claim ("non-behavioral... found by
the full invariants suite") is consistent with the diff (`AI/VERIFICATION_MATRIX.md` and
`tests/invariants/src/daemon_docs_contract.rs` only).

## 5. Detailed Findings & Action Items

- **MINOR-1** `crates/policy/src/release_floor.rs` / `crates/daemon/src/dispatcher.rs:608-629` —
  `verdict_release_ns` is the documented "single function deciding when a rendered verdict may be
  written to the PAM client" (file doc comment, line 3), re-exported from `soos_policy::lib.rs:35`,
  and has its own exhaustive/proptest suite — but production code (`hold_denial_until_floor`) does
  not call it; it re-derives the same two-branch logic independently with `Duration`/`Instant`
  arithmetic. The two implementations are currently consistent (verified above) and the integration
  test measures the real one, so this is not a correctness bug, but the "single function" framing
  in the doc comment and the ADR is misleading, and the two could silently diverge on a future edit
  to either without a compiler error. *Suggested follow-up (non-blocking): either have
  `hold_denial_until_floor` call `verdict_release_ns` with `floor_ns = deadline`'s absolute instant,
  or reword the doc comment to say "the policy this module specifies" rather than "the single
  function deciding".*
- **MINOR-2** `AI/DECISIONS.md`'s 2026-12-03 ADR entry and `AI/VERIFICATION_MATRIX.md` FBO3 both
  state the hold is skipped for the back-off refusal "so a refused peer before any scan cannot pin a
  connection slot for a full deadline" — this reasoning is sound for the back-off case (no camera
  observable side effect yet) but the same unheld code path also covers the rate-limit and
  missing-template pre-scan refusals per the dispatcher comment at line 1361-1366; worth double
  checking in a future pass that the pre-scan non-back-off refusals genuinely carry no additional
  observable signal beyond "no camera light" (out of scope for this specific review, flagged for
  future attention only).
- **SUGGESTION** `crates/evidence-store/src/store.rs`'s `eviction_ordering_contract` test proves
  ordering by `include_str!` + substring search on the function's own source — a pragmatic choice
  given the lack of an injectable fault seam (acknowledged in the test's own doc comment), but it is
  fragile to a cosmetic rename of either call-site string; no action required now, just noting the
  test will need a matching update if either line is ever reworded.

None of the above rises to MAJOR or CRITICAL: all are either already mitigated by an independent,
stronger proof (the measured timing test) or are purely textual/documentation risks with no present
security impact.

## 6. Final Verdict

**VERDICT: APPROVED**

Reasons: every security-critical mechanism named in the review scope (timing-oracle fix, escalating
back-off with PAD-veto-only arming and no IPC reset, `FaceTooClose` gate mapped as a non-veto,
uniform PAM denial text, crash-safe evidence eviction ordering, and the unchanged 40/60s rate-limit
owner boundary) was independently re-derived from the current code and found correct, fail-closed,
and panic-free in production paths. The test-assertion reversals in the evidence-store suite are a
specced, approved, better-covered behavior change, not weakening. The `f79f2b8` invariants-citation
commit is mechanically accurate: its new config-table entry and its three rewritten citations all
resolve to real, existing code/tests, and the two removed stale citations are correctly retired
behind a stripped history annotation. Findings are MINOR/SUGGESTION only and do not block.
