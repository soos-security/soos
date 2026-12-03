# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/face-backoff-v3`
- **Base (merge-base)**: `eb69744`
- **Reviewed-Diff-Fingerprint**: `a99ffc6603f73247f56a2806e16bc6f9da40f69e267a91ec477e06b236c55119`
- **Audited Files**: the 60 files of `eb69744..HEAD` (policy `face_backoff.rs`/`release_floor.rs`, daemon `backoff_store.rs`/`dispatcher.rs`/`presence/worker.rs`/`pipeline.rs`/`config.rs`/`consensus.rs`/`main.rs`, vision `crop.rs`/`pipeline.rs`/`quality.rs`, evidence-store `store.rs`, pam `lib.rs`, their tests, AI/ and Docs/ files). Deepest pass on the back-off code and on the delta `f1603bc..HEAD`.

Static review only: no cargo build, clippy or test was run. Test results quoted by the requester were not re-verified. This report supersedes the previous one (fingerprint `bd77c1be...`, CHANGES_REQUESTED) in full.

## 1. Executive Summary

The previous MAJOR F1 (cool-down wrapped to 0 from veto 58) and MINOR F2 (`CLOCK_REALTIME` failure read as 0) are fixed correctly and completely. I found no remaining CRITICAL or MAJOR defect. Three non-blocking suggestions remain (clock-step behaviour, store-open clock fallback, ring file name validation).

## 2. Test Changes (mechanical listing)

Re-run of the step-3 greps on `target/candid_diff.patch`:
- Removed or changed assertions: `pam_feedback_tests.rs` (two tests merged into one stricter test for #634, same exact text for Deny/Unavailable/ProtocolError), `pam_handle_tests.rs` (`all.len() <= 2` tightened to `== 1`), the evidence-store `daily_cap_*`/`cap_headroom_*` files (`DailyCapExceeded` expectations migrated to eviction expectations, ceiling still asserted; justified by #571), `denial_timing_oracle`/matrix rows (text only). All justified by the cited issues; none is a weakening.
- `face_service_scope_tests.rs` and the other daemon fixtures: pure addition of `min_pad_context_scale: 0.0` (and the back-off store argument) to shared fixtures; no assertion removed.
- Delta since `f1603bc`: only additions (`backoff_clock_failure_tests.rs`, two policy tests, one presence test); `4dce84b` replaces a manual modulo with `is_multiple_of`, same semantics.
- No `#[ignore]`, `should_panic` or new epsilon; the only tolerance is the documented `TOLERANCE_MS` of the timing-oracle measurement.

## 3. Deep Reasoning Audit

### Logic & Architecture
- F1 fix, `crates/policy/src/face_backoff.rs:196-205`: `1_u64.checked_shl(k)` is `None` only for `k >= 64`, otherwise exactly `2^k`; `base.checked_mul(2^k)` is `None` on any overflow; both map to `u64::MAX`, clamped by `max_cooldown_ns` (which `new()` raises to at least `base`). The sequence is therefore monotonic non-decreasing and capped for every `k` (u32 `k` saturates at 2^32, so `checked_shl` returns `None`, still the cap). Tried base = 30 s, k = 54..4e9: cap. Tried base = 1, k = 63: 2^63 clamped to max. Tried `max < base`: raised. PASS.
- `base_cooldown_ns == 0` would yield no cool-down, but `config.rs:259` rejects 0 at load and the default is 30 s. PASS.
- Other readers of the back-off time: `check` (`entry`/`is_decayed` use `saturating_sub`), `record_veto`, `prune`, `decode_state` (`saturating_sub`), `insert_respecting_capacity` (`<=` compare). No other shift or unchecked arithmetic on the time. `retry_after_ns` is clamped to `max_cooldown_ns` in both `check` and `record_veto`. PASS.
- F2 fix, `dispatcher.rs:1556-1576`: a failed read at the Auth gate returns `Unavailable/InternalError` before any camera wake, so PAM maps it to `PAM_IGNORE` (password still works). The gate's instant is passed to `record_spoof_veto(uid, unix_now_ns)` (`dispatcher.rs:698-705`, call at `:1834`), which uses `now.max(gate)` or the gate on failure, never 0. `presence/worker.rs:719-721` skips the tick as `ClockUnavailable` before an attempt is consumed; `:759` uses the same max/gate idiom. The grep of `unix_now_nanos`/`unix_clock_fn` shows these are the only readers feeding the back-off; no `unwrap_or(0)` remains on that path. PASS.
- `crates/daemon/src/pipeline.rs:185`: `build_face_backoff_store` still opens the store with `current_unix_nanos().unwrap_or(0)`. With `now = 0` `decode_state` drops nothing (`0.saturating_sub(last) = 0`), so persisted entries are kept: fail-safe direction (see S1).
- Fail-closed scenario tried: attacker keeps vetoing while the clock read fails: every Auth is `Unavailable` (no scan), every presence tick is skipped, so no veto can be lost or cool-down bypassed. PASS.
- Eviction (#571, `store.rs`): a victim is removed only after the counter write succeeded (structural test enforces the order); the global cap check is skipped only when a victim exists (file in, file out); a missing or oversize ring only loses eviction, never the cap. Observed writers evict Telemetry first, then the oldest Observed (newest wins by design); Telemetry never evicts Observed. PASS (see S2).

### PAM Concurrency & Deadlines
- `crates/pam/src/lib.rs` change is text selection only: no thread, async or blocking change. The new daemon-side gate response is immediate; holds remain bounded by the request deadline. PASS.

### Panic Safety & Fail-Closed
- No new `unwrap`/`expect`/indexing in production paths of the diff (`policy`, `daemon` back-off code, `store.rs` ring code use `Option`/`let-else`/saturating ops; mutex poisoning recovered). Every non-Allow reaches `PAM_IGNORE`. No error converted into Allow. PASS.

### Test Integrity & Anti-Weakening
- New policy tests (veto 57 vs 58 with the default base, monotonic cap over a long sequence): against the old `base.checked_shl(k)` code veto 58 returns 0 (the requester measured "veto 57 gave 900000000000 ns, veto 58 gave 0 ns"); I confirmed by reasoning: `30e9 = 2^10 * 29296875`, so `base << 54` has no bit left in 64 and equals 0. They fail without the fix and pass with it.
- `backoff_clock_failure_tests.rs`: with `unwrap_or(0)` the gate sees time 0, `check` finds every `cooldown_until > 0` still cooling or no entry (depending on decay), and the first scenario expects `Unavailable/InternalError`, so the old code returns Deny/PadFailed instead (matches the measured failure). The alternating clock (gate succeeds, record fails) makes the old code stamp vetoes at 0, which decay at once (`FIXED_UNIX_NS - 0 > decay`), so the escalation never starts; the test asserts the escalation. `is_multiple_of(2)` over a shared static is only used by one test, which the doc comment states. The presence test expects `Skipped(ClockUnavailable)`; the old code scanned (measured `Scanned(Unlocked)`). All can fail against a plausible wrong implementation. PASS.

### Memory, Bounds & Secrets
- Back-off state file: bounded read, `O_NOFOLLOW`, `create_new` temp mode 0600, fsync, rename, validated directory; tracked UIDs bounded. Logs carry paths, counts and error text only, no frame, embedding or credential. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change in the diff. n/a.

### English-Only Policy
- Added code, comments, docs, walkthrough 278 and matrix rows are English. PASS.

## 4. Detailed Findings & Action Items

No CRITICAL, MAJOR or MINOR finding.

- **[SUGGESTION] S1** `crates/daemon/src/pipeline.rs:185` — `build_face_backoff_store` falls back to `0` when the startup clock read fails. Behaviour is fail-safe (nothing is decayed or dropped), but it is the last `unwrap_or(0)` on the back-off path; consider a `warn!` or a comment saying why 0 is the safe value.
- **[SUGGESTION] S2** `crates/evidence-store/src/store.rs` (`read_ring`/victim removal, `fs::remove_file(target_dir.join(&victim.filename))`) — the file name read back from the ring file is joined without checking that it contains no `/` or `..`. The ring is root-owned (0600, daemon-written), so this is not exploitable by an unprivileged user; a one-line rejection of names with path separators would make it defence in depth.
- **[SUGGESTION] S3** `crates/policy/src/face_backoff.rs:185` — `last_veto = max(now, entry.last)` and absolute `cooldown_until` mean a root-initiated forward then backward `CLOCK_REALTIME` step can keep a UID cooling down until the old instant (the gate still refuses until `now >= cooldown_until`; only the reported `retry_after_ns` is clamped). Impact is a face-only lockout of one UID, password unaffected, and requires root; document it next to the `CLOCK_REALTIME` note or clamp `cooldown_until` to `now + max_cooldown_ns`.
- **[SUGGESTION, owner policy, non-blocking]** the 40/60 s numeric budget and the 3 free / 30 s / 15 min / 1 h defaults of the back-off remain an owner decision (#507), recorded as open in the PR.

## 5. Final Verdict

Not verified: build, clippy and test outcomes (static only; the requester's measurements were taken on trust); `tests/invariants` behaviour (75 pre-existing FHS failures reported by the requester); the full text of `AI/VERIFICATION_MATRIX.md` rows beyond FBO11 and the eviction tests beyond the structural reading of `store.rs`; vision `crop.rs`/`pipeline.rs` (#632) were reviewed in the previous pass and not re-audited line by line here.

**VERDICT: APPROVED**
