# Candid Review Report

- **Date**: 2026-12-20
- **Target Branch**: `feat/remote-passkey-auto-prompt`
- **Base (merge-base)**: `069f571e`
- **Reviewed-Diff-Fingerprint**: `8ab7a7c892cda2cc16c8a7dfcf35eff59a5e8ba50a3a07a207b150265e4b51ae`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_remote_passkey_auto_prompt.md`, `AI/walkthroughs/464_remote_passkey_auto_prompt.md`, `Docs/REMOTE_COMPANION.md`, `crates/remote/assets/app.js`, `tests/invariants/src/lib.rs`, `tests/invariants/src/remote_auto_sign_in_contract.rs`

## 1. Executive Summary

The change makes the `soos-remote` web app run the existing discoverable passkey sign-in by
itself once on a first-landing sign-in screen and once when a session ends while the app is
open (GitHub #893). It is presentation-only: no server route, header, CSP, cookie or WebAuthn
option changes. It adds a `loginPending` single-ceremony guard and a 15 s bound on each of the
two sign-in HTTP requests. The diff touches no Rust production code, no PAM or daemon path and no
dependency. I found no CRITICAL or MAJOR defect. Two MINOR observations are listed below.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: `tests/invariants/src/lib.rs` (one new `#[cfg(test)] mod` line, nothing
  removed) and the new `tests/invariants/src/remote_auto_sign_in_contract.rs` (6 tests, RAP-S1
  to RAP-S6).
- Removed or changed assertions: none. The only `^-` hit for `assert` is
  `return postJson(LOGIN_PATH, "login", assertionBody(credential));` in `app.js`, which is
  production JavaScript, not a test.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline test modules changed: none.
- Existing contracts that pin the same functions (`remote_cross_browser_contract`,
  `remote_direct_biometric_contract`, `remote_tour_contract`, `remote_battery_contract`,
  `remote_offline_contract`, `remote_tailnet_identity_contract`) were not modified. They still
  pass against the new code: `cargo test -p soos-invariants --all-features remote_` gives
  281 passed and 1 failed. The failure is the known NixOS `/usr/bin/bash` issue in
  `setup_user_phase_contract` U17, which predates this change and is unrelated to it.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Possible loop.** Scenario: the server refuses each new session immediately. A session ends,
  which arms one automatic attempt. That attempt succeeds and sets `autoSignInAt`. The next
  refusal comes less than 60 s later, so `sessionEnd` is false and nothing is armed. The repeat
  rate is therefore at most one prompt per 60 s, and every prompt needs user verification.
  PASS.
- **Duplicate resumes.** Scenario: the start-up resume and the `pageshow` resume both call
  `showLogin()`. The second call sees `firstScreen=false` and `wasSignedOut=true`, so it arms
  nothing. It also keeps the line because `loginPending` is set. PASS.
- **Hidden page.** Scenario: the session ends while the page is hidden. The attempt stays armed,
  and the `visibilitychange` resume runs it. If the auth state then shows the session is valid,
  `showApp` calls `settleAutoSignIn` and the attempt is dropped. PASS.
- **Sign out.** Scenario: Sign out, then a racing `403`. `autoSignInSuppressed` is set before
  any request and is cleared only on a sign-in that returns 200. If the logout POST fails,
  `.finally` still shows the sign-in screen and the attempt stays suppressed. PASS.
- **Enrolment landing.** Scenario: an `#enroll=` landing. `autoSignInOnLanding=false` is set
  before `buildTourCard()` and before the first resume. PASS.
- **Button click.** Scenario: a button tap passes the click event as `automatic`. The checks use
  `automatic === true`, so a tap never takes the automatic path. PASS.

### PAM Concurrency & Deadlines
Not applicable: the diff does not touch `crates/pam`, the daemon or IPC. PASS.

### Panic Safety & Fail-Closed
- **Errors.** Every error path ends on the sign-in screen with the button enabled again
  (`.finally`). No path skips the server's `/api/auth/login` verification.
- **Silent refusal.** The silent branch requires `automatic === true`, `fixed !== true` and
  `name === "NotAllowedError"`. Our own fixed errors, including the timeout, therefore still
  show their text. PASS.

### Test Integrity & Anti-Weakening
- **What the tests check.** The new tests compare whole function bodies after removing
  whitespace. I tried a plausible wrong implementation: drop the `autoSignInSuppressed` check,
  invert the 60 s comparison, or put `requestLogin(true)` before the disarm. RAP-S2 and RAP-S3
  each fail on that implementation.
- **Write counts.** The counted writes (`autoSignInSuppressed = ` ×3, `autoSignInAt = ` ×2,
  `autoSignInFirstScreen = ` ×3, `autoSignInOnLanding = ` ×2) match the source.
- **Browser behaviour.** It is not exercised by CI, because RPW-S3 pins the bench file list.
  The walkthrough states this openly and leaves it to the owner. PASS (see MINOR 2).

### Memory, Bounds & Secrets
- **Requests and storage.** The new timeouts bound the challenge request and the verification
  request. The ceremony itself is human time, bounded by the browser through
  `options.timeout_ms`. No storage is used: RAP-S5 checks for no `localStorage` or
  `sessionStorage` in the new functions.
- **What is shown.** No browser error text reaches the screen; `failureText` maps errors to
  fixed sentences only.
- **WebAuthn call.** There is still exactly one `navigator.credentials.get`, with
  `userVerification: "required"` and no `mediation`. PASS.

### Supply Chain & Automation
No change to `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hooks. PASS.

### English-Only Policy
All added code, comments and documents are in English; the only non-ASCII characters are
typographic dashes and the matrix check mark. `node --check` accepts `app.js`. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/assets/app.js` `requestLogin`: `beforeDeadline` rejects after
  15 s but does not abort the `fetch` behind it. A `/api/auth/login` that completes late can
  create a server session while the screen shows `LOGIN_TIMEOUT_TEXT`. Nothing fails open: the
  next resume simply shows the app. An `AbortController` would make the screen and the server
  agree. Optional.
- **[MINOR]** `tests/browser/specs/signin.spec.mjs:13`: the first test expects
  `#login-button` to be enabled on a funnel landing. The page now starts an automatic ceremony
  on that landing, which disables the button until `/api/auth/login/options` fails or is
  answered. The test stays green only because, with `--network none`, that request fails
  quickly; the walkthrough reports a local green run. The Browser workflow is advisory. A
  follow-up should route `login/options` explicitly in that spec, together with the pending
  owner decision on adding the automatic-prompt cases to the bench.

## 5. Final Verdict

**VERDICT: APPROVED**
