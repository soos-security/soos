# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `feat/ring-default-volume`
- **Base (merge-base)**: `e24960e`
- **Reviewed-Diff-Fingerprint**: `750e18cc4c4382bdca1f7f3b8026b791e17a1d95660769e1083a46926cf2cd3c`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/314_ring_default_volume.md`, `Docs/REMOTE_COMPANION.md`, `Docs/RING_CRATE.md`, `crates/remote/assets/index.html`, `crates/remote/tests/ring_routes_tests.rs`, `crates/ring/src/request.rs`, `crates/ring/tests/request_tests.rs`, `tests/invariants/src/remote_ring_contract.rs`

## 1. Executive Summary

GitHub #741 (owner decision of 2026-12-10): the find-my-PC ring default volume goes from 100 % to 60 %. The
production change is a single constant (`DEFAULT_VOLUME_PERCENT` 100 -> 60 in `crates/ring/src/request.rs`) plus the
phone web app's static slider and label (`index.html`). Every consumer reads the constant: `RingRequest::default_request`
(`request.rs:38`), the absent-`volume_percent` fallback (`crates/remote/src/server/ring_handlers.rs:216`) and
`GET /api/ring` `default_volume_percent` (`crates/remote/src/ring.rs:161`). `app.js` reads the slider value from the DOM
(`app.js:2143`) and never overrides it, so the HTML is the only other place to change, and a new invariant binds it to
the constant. The range (1..=100), the validation (no clamping, `0` refused) and the tone are unchanged. The ADR
amendment, matrix row RNG19, docs and walkthrough 314 are consistent. No findings above MINOR.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Removed or changed assertions (`grep '^-.*assert'` on the frozen patch):
- `crates/remote/tests/ring_routes_tests.rs:315` `default_volume_percent` 100 -> 60, and the absent-field table rows
  `(None, None)` and `(None, Some(61))` 100 -> 60.
- `crates/ring/tests/request_tests.rs:28` `DEFAULT_VOLUME_PERCENT` 100 -> 60; `test_rng_default_request_is_100_percent_30_seconds`
  renamed to `..._60_percent_...`, `volume_percent()` 100 -> 60, `RingRequest::new(100, 30)` -> `new(60, 30)`.
- `tests/invariants/src/remote_ring_contract.rs:475` slider needle `value="100"` -> `value="60"`.

Justification: every change pins exactly the value the owner changed, and the issue authorizes migrating the tests that
pinned 100. The issue text says "two tests"; the diff touches three files (five assertions plus one needle). The
walkthrough states this openly (a first grep missed three). All are the same 100 -> 60 substitution and none loosens a
check: each assertion stays an exact equality. The bound checks (1, 100, 5, 120, 30), the inclusive-bounds rows
`(Some(1), Some(5))` and `(Some(100), Some(120))`, and the never-clamped and zero-refused tests are untouched.

No new `#[ignore]`, `should_panic`, tolerance or `cfg(any())`. No inline `mod tests` touched. One added test:
`test_rng_slider_starts_at_the_default_volume`. It reads the constant from the source and checks the slider `value`
and the label `<span>`, so it fails if the HTML and the constant drift apart, for example a 60 slider against a
constant of 100. It also pins the constant to "60".

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: a consumer still hard-codes 100. I searched `crates/`, `tests/` and `Docs/` for `DEFAULT_VOLUME_PERCENT`,
  `default_volume_percent`, `ring-volume`, and "default" near "100". All server paths use the constant; `app.js` takes
  no default from the status document. PASS.
- Scenario: the page and the API disagree before any interaction. The HTML slider and label are 60, guarded by the new
  invariant. PASS.
- Scenario: the default leaves the valid range. 60 is in 1..=100, and `default_request` builds the struct directly, so
  it does not go through `new`. `test_rng_default_request_is_60_percent_30_seconds` asserts
  `RingRequest::new(60, 30) == Ok(default)`, so the default is valid. PASS.
- Scope: the diff matches the issue scope exactly; no tone or range change, no scope creep. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. N/A, PASS.

### Panic Safety & Fail-Closed
- The production change is a constant value only. The new invariant uses `expect` in test code only. No path reaches
  `Allow` or `PAM_SUCCESS`. PASS.

### Test Integrity & Anti-Weakening
- See section 2. All migrations are owner-authorized, exact-value and non-weakening. PASS.

### Memory, Bounds & Secrets
- No allocation, I/O or logging change. A lower default volume reduces exposure; the start still needs the
  user-verified `Ring` assertion. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. N/A, PASS.

### English-Only Policy
- All added text is English. PASS.

Commands run (NixOS host, `nix develop`):
- `cargo test -p soos-ring --test request_tests`: 7/7 passed.
- `cargo test -p soos-remote --test ring_routes_tests`: 16/16 passed.
- `cargo test -p soos-invariants remote_ring_contract`: 19/19 passed (after `touch`).
- Invariant filters `matrix`, `walkthrough`, `decision`, `adr` and `english`: all passed.
- `cargo fmt --all -- --check`: clean.
- `cargo clippy -p soos-ring -p soos-invariants --all-targets --all-features -D warnings`: clean.

## 4. Detailed Findings & Action Items

- **[MINOR, RESOLVED]** `AI/VERIFICATION_MATRIX.md`: row RNG19 was between RNG8 and RNG9; it now follows RNG18
  (re-review of the delta: one row moved, content unchanged).
- **[MINOR, RESOLVED]** `Docs/REMOTE_COMPANION.md:1784`: the section intro now says "matrix rows RNG1 to RNG19".
- **[SUGGESTION]** `tests/invariants/src/remote_ring_contract.rs:726`: the new invariant pins the literal "60"; the
  equality checks between the constant and the HTML would keep their value if a later owner decision moved the default
  again. This is intentional as written (it pins an owner decision); noted only.

Re-review (fingerprint 750e18cc…): the delta from the previous fingerprint (69c93c17…) is only these two
documentation fixes; no code or test changed.

## 5. Final Verdict

**VERDICT: APPROVED**
