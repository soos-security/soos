# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/face-backoff-v3`
- **Base (merge-base)**: `f944682`
- **Reviewed-Diff-Fingerprint**: `dcec254c5868082801ca99b0bf53f53190d050b17a9e17205af121d8b293c5bd`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_face_backoff.md,
  AI/walkthroughs/276_face_backoff.md, Docs/DAEMON.md, Docs/EVIDENCE_STORE_CRATE.md,
  Docs/LOCKSCREEN_WIDGET.md, Docs/PAM_MODULE.md, Docs/POLICY_CRATE.md, Docs/VISION_CRATE.md,
  crates/daemon/src/{backoff_store.rs,config.rs,consensus.rs,dispatcher.rs,lib.rs,lock_state.rs,
  main.rs,pipeline.rs,presence/worker.rs}, crates/daemon/tests/{backoff_store_tests.rs,
  common/mod.rs,consensus_face_too_close_tests.rs,daemon_followups_tests.rs,
  denial_timing_oracle_tests.rs,inference_budget_tests.rs,log_flood_tests.rs,pad_evidence_tests.rs,
  pipeline_integration_tests.rs,rate_limit_reservation_tests.rs,sface_template_binding_tests.rs,
  template_account_binding_tests.rs,template_check_order_tests.rs,template_model_binding_tests.rs},
  crates/evidence-store/src/{lib.rs,store.rs}, crates/evidence-store/tests/{cap_headroom_tests.rs,
  daily_cap_combined_tests.rs,daily_cap_persistence_tests.rs,daily_cap_tests.rs,
  daily_ring_eviction_tests.rs}, crates/pam/src/lib.rs, crates/pam/tests/{pam_feedback_tests.rs,
  pam_handle_tests.rs}, crates/policy/src/{face_backoff.rs,lib.rs,release_floor.rs},
  crates/policy/tests/{face_backoff_tests.rs,release_floor_tests.rs},
  crates/vision/src/{crop.rs,error.rs,lib.rs,pipeline.rs,quality.rs},
  crates/vision/tests/pad_context_scale_tests.rs, tests/invariants/src/daemon_docs_contract.rs

This report **replaces** the file entirely (no concatenation with any prior report). It is a fresh,
from-scratch review of the complete diff now on the branch: 8 commits on top of `origin/main`
(`b322fb8`, `859edb1`, `c4b9027`, `18235fc`, `4a59cb9`, `f79f2b8`, `0ee59ee`, `d0a6321`), merge-base
now `f944682`. Three prior reviews reached `APPROVED` on earlier states of this branch; this review
does not defer to them — every claim below was re-derived from the current code.

**Tooling disclosure (read before trusting any "no clippy issue" statement below)**: this sandboxed
NixOS worktree has no `cc`/C linker on `PATH` (`cargo --version` → 1.95.0, no `rustc` binary
directly reachable, no `cargo fmt` subcommand installed). **No `cargo build`, `cargo test` or
`cargo clippy` was run in this review.** CI runs toolchain 1.98.1. Every finding below, including
the clippy-lint analysis in §3.2, is backed by direct source reading and `grep`, not by a green
tool run. This is stated plainly, not hidden.

## 2. Test Changes (mechanical listing, with justification)

Ran the skill's mechanical listing commands against `target/candid_diff.patch` (6498 lines, 51
files). Findings:

- **Evidence-store daily-cap tests** (`cap_headroom_tests.rs`, `daily_cap_combined_tests.rs`,
  `daily_cap_persistence_tests.rs`, `daily_cap_tests.rs`) have several `Err(DailyCapExceeded)`
  assertions changed to `.expect(...)` / `assert!(.is_ok())`. **Justified**: GitHub #571 / PPHY-03
  (`AI/architect_spec_face_backoff.md` §2.5, §8) changed the daily-cap behavior itself from "refuse
  once the per-UID quota for the day is spent" to "evict the oldest same-class entry, one-in-one-out,
  once a victim exists" — closing the "cover the lens for ten failures, burn the quota on frames of
  nothing, then uncover and make the attempts that matter uncaptured" gap. Every changed test comment
  cites #571/PPHY-03 and explains the new expected behavior before asserting it; none of the changes
  make an assertion looser than the new contract requires (each still pins an exact count or an exact
  success/failure split). A new file, `daily_ring_eviction_tests.rs` (401 lines), is the actual TDD
  Red/Green evidence for the eviction policy itself (per-class keep-most-recent, Observed never
  evicted by Telemetry, Telemetry only evicts Telemetry) — this is new coverage, not weakened old
  coverage.
- **`daily_cap_persistence_tests.rs::test_234_concurrent_writers_never_exceed_the_cap`**:
  `assert_eq!(ok, 3)` → `assert_eq!(ok, 8, ...)`. Consistent with the same #571 behavior change:
  under eviction every one of the 8 concurrent same-class writes now succeeds (one-in-one-out), and
  the test still separately asserts storage never exceeds the cap (`store.daily_count(...) == 3`
  unchanged below it) — the capacity invariant this test exists for is still checked, just the
  success/failure split of the writes themselves changed to match the new contract.
- **`pam_feedback_tests.rs` / `pam_handle_tests.rs`**: `test_feedback_deny_emits_lookup_then_not_recognized`
  and `test_feedback_unavailable_and_protocol_error_emit_generic_text` merged into
  `test_feedback_deny_unavailable_and_protocol_error_emit_the_same_text`; `test_unavailable_feedback_is_a_single_generic_text`
  tightened `all.len() <= 2` → `assert_eq!(all.len(), 1, ...)`. **Justified and strengthening, not
  weakening**: GitHub #634 / VPADB-01 made `Deny` share the exact text `Unavailable`/`ProtocolError`
  already used; the old `<= 2` assertion could never fail under either a one-bucket or a two-bucket
  design (acknowledged explicitly in the new doc comment, citing the plan-evaluator's own finding
  F1), so tightening it to `== 1` is a quality fix, confirmed correct by the code at
  `crates/pam/src/lib.rs:131-133` (see §3.1).
- No `#[ignore]`, no `#[cfg(any())]`, no new `should_panic`, no loosened numeric tolerance outside
  the two legitimate, already-justified timing-tolerance constants in
  `denial_timing_oracle_tests.rs` (`TOLERANCE_MS`, documented rationale in the file's own doc
  comment) and `pad_context_scale_tests.rs` (float comparison tolerance, unrelated to security
  logic). No inline `mod tests` changes outside the new structural pinning test added to
  `crates/evidence-store/src/store.rs` (see §3.1, eviction-ordering).
- **Overall verdict on test integrity**: every assertion change traces to a cited, documented
  behavior change in the architect spec, and no change makes a test pass against a plausibly wrong
  implementation that the pre-change test would have caught. CLEAR.

## 3. Deep Reasoning Audit

### 3.1 Logic & Architecture

**Timing-oracle fix (VPAD-01, GitHub #631)** — `crates/policy/src/release_floor.rs` +
`crates/daemon/src/dispatcher.rs::hold_denial_until_floor`.

- `release_floor.rs` is 36 lines of pure, `#![forbid(unsafe_code)]`-protected logic:
  `verdict_waits_for_floor` is `!matches!(verdict, Verdict::Allow)` (every non-`Allow` verdict
  waits, with no reason-class branch — so a PAD veto and a plain non-match are indistinguishable by
  design, not just by accident); `verdict_release_ns` only *selects* between its two `u64` inputs
  (no arithmetic), so it cannot overflow and `u64::MAX` is a legal `floor_ns`. Verified by direct
  reading — this is exactly the exhaustive 3-row truth table the doc comment claims.
- `dispatcher.rs::hold_denial_until_floor` (line 615) sleeps for `deadline.remaining(now_ns)` when
  the verdict is non-`Allow` and some budget remains; `RequestDeadline::remaining_at`
  (`crates/daemon/src/inference.rs:137`) takes the *minimum* of the client-bound deadline and the
  `Instant`-domain outer `connection_timeout` bound, so the hold can never push a response past
  either bound — the floor is capped by the same deadline the request was already bounded by, not
  an independent unbounded wait. Clock-read failure falls back to the caller-supplied
  `fallback_ns` rather than panicking or hanging. All four call sites (`dispatcher.rs:1466, 1536,
  1548, 1637`) route every denial path (`Unavailable` on model error, a rendered `Verdict`, and the
  final aborted/timed-out branch) through this one function, so there is one source of truth for
  the hold, not four re-implementations.
- Scenario tried: could an attacker induce the dispatcher to answer *before* the floor by racing the
  clock or forcing a `now_nanos()` error? `unwrap_or(fallback_ns)` with `fallback_ns` always being an
  earlier, real reading (never a sentinel like `0` that would let `remaining` be computed as
  negative/huge) — `remaining_at` uses `saturating_sub`/`saturating_duration_since`, so a stale
  fallback only ever *shortens* the apparent remaining budget, which the deadline framework already
  tolerates (it would just release slightly early, not leak the identity of the failure class,
  since both classes go through the identical code path). PASS.
- `denial_timing_oracle_tests.rs` (395 lines) measures real wall-clock latency of a spoof-vetoed vs.
  a live-non-match request over a real `ConnectionDispatcher`/`UnixListener`, not merely asserting a
  constant exists — matching the spec's own stated bar for proof (§8, "the distinguishability test
  explicitly required"). The tolerance rationale is documented and is a small fraction of the
  pre-fix gap it must still distinguish from "fixed". PASS.

**Escalating face back-off (DDEC-01, GitHub #507)** — `crates/policy/src/face_backoff.rs` +
`crates/daemon/src/backoff_store.rs`.

- `face_backoff.rs` is pure (`BTreeMap<u32, FaceBackoffEntry>`, zero I/O, zero clock reads — every
  entry point takes `now_unix_ns` from the caller, `CLOCK_REALTIME` domain so the cool-down survives
  a reboot). Escalation arithmetic (`checked_shl` with `.unwrap_or(u64::MAX)` before `.min(max_cooldown_ns)`)
  cannot overflow or wrap for any `k`. `is_decayed` uses strict `>` against `decay_ns`, so
  `decay_ns == u64::MAX` really is "never forget" (no finite elapsed time can exceed it) — verified
  against the doc comment's own claim. `new` clamps `max_cooldown_ns` up to `base_cooldown_ns`
  when misconfigured, preventing the escalation from *shrinking*, which would otherwise be a latent
  security regression hidden in config. `insert_respecting_capacity` only evicts a victim whose
  cool-down has already ended, which the code explicitly documents as closing a bypass: an attacker
  could otherwise walk a real target's entry out of the bounded table (`max_tracked_uids`) by
  presenting spoofed vetoes against other UIDs, resetting the target's escalation level. Verified
  this guard is unconditional (not behind a feature flag) and applies even when the table is
  completely full of cooling-down entries (decision is still computed/returned for the new UID, but
  nothing is persisted — explicit, documented, not a silent drop of the *decision*).
- `backoff_store.rs` (daemon-side persistence) never fails startup or auth on a directory/file
  problem — `open` is `#[must_use] -> Self`, infallible, with every rejection path degrading to the
  in-memory `FaceBackoff` (plan-evaluator finding F3, confirmed: no `FaceBackoffStoreError` type
  exists anywhere in the crate). Directory validation mirrors `biometric-store`'s symlink/owner/mode
  checks exactly (`FORBIDDEN_STORE_DIR_BITS`, `STORE_DIR_MODE`, reused constants, not re-derived).
  File read is TOCTOU-safe (`O_NOFOLLOW | O_NONBLOCK`, bound-read via `.take(MAX+1)`, size checked
  after read rather than trusting a pre-`open` `stat`). Persisted write is a proper atomic sequence:
  `create_new` temp file in the same directory at mode `0600`, `write_all`, `sync_all`, `rename`,
  then a best-effort directory `sync_all` — matches the stated contract exactly, verified by reading
  `write_state_file` end to end. `Mutex` poisoning is handled with
  `.unwrap_or_else(PoisonError::into_inner)` rather than `.unwrap()`, so a panicking holder (there
  should be none, since this file contains no `unwrap`/`expect`/`panic!` outside the test module)
  cannot wedge every subsequent auth attempt. PASS on all scenarios tried: misconfigured
  `max_cooldown_ns < base_cooldown_ns`, table saturated with cooling-down UIDs, directory replaced
  by a symlink mid-run, write failing mid-rename.

**`FaceTooClose` gate (VPAD-02, GitHub #632)** — `crates/vision/src/quality.rs`,
`crates/vision/src/pipeline.rs`, `crates/daemon/src/consensus.rs`.

- `pipeline.rs::check_pad_context_scale` fails closed on a non-computable geometry (`effective_pad_scale`
  returning `None` is mapped to `f32::NAN` before the comparison) and `quality.rs::passes_min`
  explicitly requires both operands finite before comparing, so `NaN` on either side rejects rather
  than silently passing (`NaN >= x` is `false` in IEEE-754, but the function does not rely on that
  implicitly — it checks `.is_finite()` first, which is the more defensive and auditable form).
  `min_pad_context_scale == 0.0` is the documented, explicit escape hatch to disable the gate, not an
  accidental one.
- `consensus.rs:320-330` maps `FaceTooClose` into the *same* arm as `FaceTooSmall`/`FaceBlurred` →
  `FrameEvaluation::no_face()`, never a spoof veto and never a pass, exactly as GitHub #507's
  back-off must only ever be armed by a presentation-attack veto, never by a quality-gate miss on a
  genuine user leaning toward the camera (the comment at the call site cites this requirement
  explicitly, consistent with caveat `G202-01` referenced throughout `face_backoff.rs`). Verified by
  reading the full match arm list — no other arm independently constructs a spoof veto from this
  error variant. PASS.

**Uniform PAM text (VPADB-01, GitHub #634)** — `crates/pam/src/lib.rs::feedback_message`.

- Lines 124-134: `Ok((Verdict::Allow, _))` → the success text; the single remaining arm
  `Ok((Verdict::Deny | Verdict::Unavailable | Verdict::ProtocolError, _)) | Err(_)` → the one
  "[soos] Face not recognized." text. Every non-`Allow` branch, including a transport-level
  `IpcError`, collapses to the identical string — confirmed there is no other arm in the `match` and
  no `ReasonClass`-keyed branch anywhere nearby that could reintroduce a second text on some other
  call path. The doc comment correctly states the specific oracle this closes: before the fix,
  `Unavailable` (reached when the last evaluated capture passed *both* PAD and identity and only
  the k-of-n consensus was missing) read differently from `Deny`, certifying to an attacker that
  their artefact had beaten liveness and identity. PASS.

**Evidence-eviction ordering (crash-safety, GitHub #571, previously found MAJOR and already
fixed)** — `crates/evidence-store/src/store.rs::store_record` (~line 540-790).

- Re-verified the exact ordering from scratch: new snapshot `write_new_file` + symlink-check +
  `rename` into `final_path` happens *first* (lines ~734-751); only after that succeeds does
  `write_daily_count` run (line 775), and only after *that* succeeds is the victim removed (lines
  779-781) and the ring persisted. The in-code comment correctly states the crash property: a
  failure between the counter write and the victim removal leaves one extra file on disk (cleaned up
  by the next write or retention), never losing the newest capture, and a counter-write failure
  rolls back the new snapshot (`fs::remove_file(&final_path)`) while the victim — not yet
  removed — survives. This is the correct fix for the MAJOR finding from the prior review (victim
  removed before the counter write was confirmed, which could lose both the victim and the new
  capture on a crash in between).
- The structural pinning test (`store.rs` inline `#[cfg(test)]` module, ~line 1770-1800,
  `test_victim_removal_happens_strictly_after_the_counter_write_succeeds`) `include_str!`s the file
  itself and asserts the byte offset of the victim-removal call is strictly after the
  `write_daily_count` call site — a deterministic, structural proof that survives refactoring of
  the surrounding logic as long as the ordering invariant holds, and fails immediately if a future
  change reorders them. This is a legitimate and clever "test the source" pattern for an invariant
  that is otherwise hard to assert behaviorally (the race window is a crash between two syscalls).
  Confirmed both `.expect(...)` calls flagged by my panic-free grep (§3.3) are inside this test
  module, not production code.

**Owner-decision boundary** — `crates/policy/src/rate_limit.rs::RateLimitConfig::DEFAULT_MAX_ATTEMPTS`.

- `rate_limit.rs` is **not** in the diff's file list at all (confirmed: `grep` for the file path in
  the patch only matches prose references inside `AI/DECISIONS.md`/`AI/architect_spec_face_backoff.md`,
  never a `diff --git` header for the file itself). Read directly from the working tree:
  `pub const DEFAULT_MAX_ATTEMPTS: u32 = 40;` and `DEFAULT_WINDOW_DURATION_NS` = 60 s, exactly as the
  architect spec states ("40, unchanged"). Confirmed this branch does not touch the owner-decision
  value. PASS.

### 3.2 Clippy / `print_stderr` Fix (this round's specific focus)

Commit `d0a6321` removes a 4-line `eprintln!(...)` from
`crates/daemon/tests/backoff_store_tests.rs::test_foreign_owned_state_dir_degrades_without_panicking_and_never_writes_through_the_symlink`
(confirmed exact function via `git show d0a6321`), replacing it with a plain comment and keeping the
unconditional `return;` when `euid != 0`. Read the referenced idiom,
`crates/biometric-store/tests/directory_validation_tests.rs::test_new_ownership_rule_against_effective_uid`
(lines 154-169): it gates the foreign-owner assertions behind `if euid == 0 { ... }` with **no**
`else` branch at all — confirmed the commit's claim that this matches that idiom "exactly" is
correct; the new code is actually slightly more conservative (an explicit early `return` plus a
comment vs. an implicit fallthrough), but the externally observable behavior (silent skip when not
root, no diagnostic output) is the same.

Searched the **entire** frozen diff (`target/candid_diff.patch`, all 51 files, both added and
removed lines, not just the one commit) for any other `eprintln!`, `println!`, `print!` or
`eprint!` invocation:

```
grep -nE '\b(eprintln!|println!|print!|eprint!)\(' target/candid_diff.patch
```

**Zero matches anywhere in the diff** — including context lines. I additionally grepped the whole
`crates/` tree (not just the diff) for these macros to check whether any *already-existing*,
untouched call site could newly trip `clippy::print_stderr`/`print_stdout` once CI's stricter
toolchain runs over files this PR touches transitively (e.g. via a workspace-wide `-D warnings`
lint pass): the only hits are in `crates/enrollment-cli/src/main.rs` (a CLI binary that legitimately
prints to stdout/stderr for its interactive UI), which is **not part of this diff** and was already
compiling clean under CI's existing lint configuration before this branch (enrollment-cli is a
`bin` crate, which conventionally carries an allow for these print lints; this diff does not touch
or interact with that crate). No other crate in the workspace contains any print macro, touched or
untouched.

**Disclosed limitation**: I could not run `cargo clippy` in this sandbox (no `cc`, no `rustc`
binary, `cargo` reports 1.95.0 vs. CI's pinned 1.98.1) to confirm the fix actually silences the
lint end-to-end; this conclusion rests entirely on source inspection and the fact that CI already
flagged exactly this one call site on the real toolchain, which the commit removes. I did not
claim, and did not attempt to fake, a clippy run.

### 3.3 PAM Concurrency & Deadlines

No `tokio`, `async`, or thread spawn appears in `crates/pam/` (checked `crates/pam/src/lib.rs`, the
only production file in the diff for this crate). `feedback_message` is pure, synchronous string
selection — no I/O, no blocking call, nothing that could affect a deadline. PASS; unaffected by this
diff beyond the text change already covered in §3.1.

### 3.4 Panic Safety & Fail-Closed

Grepped every added line across all 20 production (non-test) files touched by this diff
(`backoff_store.rs`, `config.rs`, `consensus.rs`, `dispatcher.rs`, `lib.rs`, `lock_state.rs`,
`main.rs`, `pipeline.rs`, `presence/worker.rs` in `daemon`; `store.rs`, `lib.rs` in `evidence-store`;
`lib.rs` in `pam`; `face_backoff.rs`, `lib.rs`, `release_floor.rs` in `policy`; `crop.rs`, `error.rs`,
`lib.rs`, `pipeline.rs`, `quality.rs` in `vision`) for `.unwrap()`, `.expect(`, `panic!`,
`unreachable!`, `todo!`. The **only** two hits are the two `.expect(...)` calls inside the new
`#[cfg(test)]` module of `evidence-store/src/store.rs` discussed in §3.1 (the structural ordering
pinning test) — both inside a test function, both documented, acceptable per the project's own
convention of `#[allow(clippy::unwrap_used, clippy::expect_used, ...)]` on contractual test
suites. **Zero** panic-capable calls in production code added by this diff. `FaceBackoffStore::open`
is explicitly infallible by design (§3.1); `write_state_file` returns `Result` and the one caller
(`record_veto`) only logs on `Err`, never panics or propagates to the auth decision. PASS.

### 3.5 Test Integrity & Anti-Weakening

Covered fully in §2. No CRITICAL or MAJOR finding; all changes are either strengthening (PAM text
test tightened from `<= 2` to `== 1`) or correctly track a documented, cited behavior change
(evidence-store eviction policy, GitHub #571/PPHY-03).

### 3.6 Memory, Bounds & Secrets

- `MAX_FACE_BACKOFF_FILE_BYTES = 65_536` bounds the back-off state read; `read_bounded_state_file`
  reads at most `MAX+1` bytes via `.take(...)` and rejects anything over the bound after the read,
  never trusting a pre-`open` size. No frame, embedding or credential appears anywhere in
  `face_backoff.rs`/`backoff_store.rs` — the persisted format is four decimal integers per UID
  (`uid vetoes last_veto_unix_ns cooldown_until_unix_ns`), confirmed by reading `encode_state`/
  `parse_state_line`. `warn_rejected_dir` logs only the path and mode bits, never a username or any
  biometric datum, matching its own doc comment's stated constraint. PASS.
- Evidence-store eviction touches only filenames/ring metadata, never frame content beyond what the
  pre-existing encrypted-at-rest path already handled; no new plaintext exposure. PASS.

### 3.7 Supply Chain & Automation

`Cargo.lock` is touched only by the `origin/main` merge commit (`0ee59ee`), isolated and re-verified
in this round: `git diff 4a59cb9 f944682 -- Cargo.lock` shows exactly one dependency bump,
`pin-project-lite` 0.2.17 → 0.2.19 (checksum updated accordingly), matching the stated upstream fix
for a yanked version. No other `Cargo.toml`/`Cargo.lock`/`deny.toml`/`.github/`/`scripts/`/
`.githooks/` file is in this diff. No supply-chain concern.

### 3.8 English-Only Policy

Scanned the diff for common French function words as whole-word matches
(`le|la|les|est|et|pour|avec|être|dans|sur|donc|alors`) — **zero matches**. Spot-checked the
non-ASCII character hits (en dashes `--`/`×`/`≥`/typographic quotes) and confirmed they are
ordinary English technical prose punctuation, not foreign-language leakage. PASS.

## 4. Detailed Findings & Action Items

No CRITICAL or MAJOR findings.

- **[MINOR]** `crates/daemon/tests/backoff_store_tests.rs` (post-`d0a6321`) — the silent `return;`
  on a non-root test run (mirroring `biometric-store`'s idiom) means this one assertion silently
  never executes in ordinary (non-root) CI/local runs, same as the file it mirrors. This is an
  accepted, pre-existing pattern across the workspace, not something this fix introduced or made
  worse — flagging only because an entirely root-gated assertion is inherently weaker test coverage
  than one that can run in both modes; not a blocking issue for this PR.
- **[SUGGESTION]** `AI/candid_review_report.md` (this file) is now the sole historical record of
  this review round; no action needed, noted for traceability continuity with the three prior
  rounds.

## 5. Final Verdict

**VERDICT: APPROVED**

Reasons: every security-critical mechanism re-verified from scratch in this round (constant-time
denial floor, escalating face back-off with its anti-bypass eviction-capacity rule, the
`FaceTooClose` quality-gate-not-spoof-veto mapping, the now-uniform PAM denial text, the
evidence-store crash-safe eviction ordering, and the unchanged 40/60s rate-limit boundary) holds up
under independent, from-scratch source inspection; the `d0a6321` clippy fix correctly removes the
one `eprintln!` CI's real toolchain flagged, exactly matches the established no-message root-gated
idiom it cites, and a full-diff grep found no other print-macro call site that could trip the same
lint; the `origin/main` merge touched only `Cargo.lock`'s `pin-project-lite` bump, re-confirmed
isolated and benign; and no test change weakens a contract — every changed assertion traces to a
cited, documented behavior change, with the PAM text test actually tightened. The inability to run
`cargo test`/`cargo clippy` in this sandbox is disclosed as a limitation of the review environment,
not elided, and does not change the verdict given the depth of direct source verification performed
against every area explicitly called out for this round.
