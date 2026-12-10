# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/remote-session-cap`
- **Base (merge-base)**: `356419f`
- **Reviewed-Diff-Fingerprint**: `b7a7b429fefd40441f0431afaa2dd23f13045da2aa99822996a111c0fd834422`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/303_remote_session_cap.md, crates/remote/src/lib.rs, crates/remote/src/logind.rs, crates/remote/tests/config_tests.rs, crates/remote/tests/session_cap_tests.rs

## 1. Executive Summary
Fixes GitHub #609 (RUNL-03): `MAX_LISTED_SESSIONS` 256 -> 8192 (logind default `SessionsMax`) and the owner filter moves into the pure `select_own_sessions`. Filtering semantics are unchanged apart from the bound. No CRITICAL or MAJOR finding; two minor wording/robustness notes.

## 2. Test Changes (mechanical listing)
- `crates/remote/tests/config_tests.rs:77-78`: one assertion changed, `MAX_LISTED_SESSIONS` 256 -> 8192. Justified by the owner ruling of 2026-12-10 recorded in ADR item (3) of AI/DECISIONS.md. No other assertion in the file changed (verified in the patch: a single removed assertion line).
- `crates/remote/tests/session_cap_tests.rs`: new, 3 tests, no `#[ignore]`, `should_panic` or tolerance.
- No removed or weakened check elsewhere.

## 3. Deep Reasoning Audit
### Logic & Architecture
Old: len > 256 -> error; filter uid, filter valid id; own > 16 -> error. New: len > 8192 -> error; one filter with uid && valid id (same set); own > 16 -> error. Order of the two bounds is the same. Path: `OwnedObjectPath::to_string()` (Display) equals `as_str()`; `session_properties(&path)` takes `&str`. Session-id validation is preserved (test `..._id_filter_still_apply`). Tried: 300 foreign sessions plus owner (found), 8192 vs 8193 boundary, 17 own sessions, `../evil` id: PASS. logind's `SessionsMax` default is 8192 (logind.conf); logind refuses sessions beyond it, so another account cannot exceed the bound on a default system. PASS.
### PAM Concurrency & Deadlines
Not touched. PASS.
### Panic Safety & Fail-Closed
No unwrap/expect/indexing in production code; over-bound still returns `TooManySessions` (fail closed). PASS.
### Test Integrity & Anti-Weakening
New tests fail against the old 256 bound (RSC1 and RSC2) and against a missing id filter or own cap (RSC3). PASS.
### Memory, Bounds & Secrets
The bound is checked after `message.body().deserialize`, so it never bounded the decode itself (true before this change too); the real decode bound is the D-Bus maximum message size, and 8192 rows is about 1 MB. The extra `String` per row (path) is at most 8192 small allocations per poll. No secrets. PASS with note M1.
### Supply Chain & Automation
No Cargo, CI or script change. PASS.
### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `crates/remote/src/lib.rs:128` and `AI/DECISIONS.md` (new ADR, item 1) — the wording "the decoded listing stays bounded" slightly overstates: the cap is applied after decoding, so the decode is bounded by the bus message size limit, not by this constant. Behavior is unchanged from before; optional wording fix.
- **[SUGGESTION]** `crates/remote/src/logind.rs:330-337` — `path.to_string()` allocates per foreign row; filtering on uid before building `ListedSession` would avoid up to 8192 allocations. Not required.
- Gate: `cargo test -p soos-remote --all-features` 635 passed, 0 failed; clippy `-D warnings` clean; `cargo fmt --check` clean.

## 5. Final Verdict
**VERDICT: APPROVED**
