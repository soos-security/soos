# Walkthrough 464 — Automatic passkey prompt on the web app sign-in screen

- **Date**: 2026-12-20
- **Issue**: GitHub #893 — **Branch**: `feat/remote-passkey-auto-prompt`
- **Spec**: `AI/architect_spec_remote_passkey_auto_prompt.md`; ADR 2026-12-20 "Automatic Passkey
  Prompt on the Web App Sign-In Screen"
- **Matrix criteria**: RAP1–RAP8 (new)

## 1. Context & Objectives

Signed out, the soos-remote web app (phone browser or the Android TWA shell of #735) showed the
sign-in screen and waited for a tap on *Sign in with passkey*. The owner wants the passkey prompt
at once. Owner decisions of 2026-12-20: a fresh load (or the TWA cold start) landing on the
sign-in screen prompts once by itself; a session that ends while the app is open also prompts
once, only on a visible page; Sign out never prompts; one attempt per trigger, never a loop; a
prompt refused for lack of a user gesture falls back silently to the button; security unchanged.

## 2. Design (`crates/remote/assets/app.js` only)

- State: `autoSignInFirstScreen`, `autoSignInOnLanding`, `autoSignInArmed`,
  `autoSignInSuppressed`, `autoSignInText`, `loginPending`, `autoSignInAt`.
- `showLogin` arms first (`armAutoSignIn(signedOut, message)`) and runs last (`runAutoSignIn()`);
  `showApp` settles (`settleAutoSignIn()`).
- Triggers: first screen of the page (not on an `#enroll=` landing), or the sign-in screen
  replacing the app (session end), unless an automatic sign-in opened that session less than
  `AUTO_SIGN_IN_REPEAT_MS` (60 s) ago. Sign out sets a suppression that only a successful sign-in
  clears. Repeat sign-in screens (the start-up and `pageshow` resumes, a return to the page) are
  not triggers.
- Run gate: armed, no ceremony in flight and WebAuthn present (else dropped), visible page (else
  kept until the `visibilitychange` resume); disarm, then `requestLogin(true)`.
- `requestLogin(automatic)`: unchanged WebAuthn guard first, no second concurrent ceremony, both
  requests bounded by `beforeDeadline` (`LOGIN_REQUEST_TIMEOUT_MS` 15 s, `LOGIN_TIMEOUT_TEXT`),
  same discoverable ceremony. An automatic attempt ending in `NotAllowedError` restores the
  screen's line with no error; other failures and every tap keep the usual fixed texts.
- `showLogin` keeps the feedback line while a ceremony runs or when the screen is shown again
  without a message, so the second start-up resume never wipes the prompt or a result. Side
  effect (plan evaluation N1): a return to the page now keeps the last line ("Signed out",
  "Sign-in cancelled", the timeout sentence) where it used to clear it.

**Gesture refusal.** Chromium (no focus), WebKit (no user gesture) and a user cancel all reject
with `NotAllowedError`; no property or message distinguishes them reliably and timing is not
dependable, so the automatic path treats every `NotAllowedError` as silent. A cancel of the
automatic prompt therefore shows no text; the button is there for a retry, and a tap keeps the
"cancelled or timed out" sentence.

**Interactions.** The tour is offered only by `showApp` and hidden by `showLogin`, so it never
covers the prompt. The brand reveal is an independent overlay; the browser's passkey sheet opens
over it at once ("at once" was the owner's request). The Android `Launcher` opens the paired
origin with no fragment, so its cold start is a fresh load.

## 3. Process

- Phase 1 spec, Phase 1.5 plan evaluation (`AI/plan_evaluator_report.md`): REVISION_REQUIRED with
  three major findings (unbounded requests, suppression consumed by the wrong screen, browser
  coverage) and minor ones; amendments recorded in spec §5 (deadline, suppression until the
  next sign-in, 60 s chain guard, `keepLine`), then re-evaluated.
- Phase 2: new module `tests/invariants/src/remote_auto_sign_in_contract.rs` (RAP-S1–S6), red
  before the implementation (6/6 failing), plus one `mod` line in `tests/invariants/src/lib.rs`.
  No existing test was edited.
- Phase 3 audit: no storage, no new timer call site (RMO-S9), no browser error text shown, no
  credential hint, no `conditional`/`mediation`/`Tour` word, the WebAuthn guard still precedes
  every request, one login challenge per fresh load within the existing per-client limits.

## 4. Browser evidence

RPW-S3 (`remote_playwright_contract`) pins the exact spec-file list of `tests/browser/specs`, and
this change adds test files only, so the browser cases ran as a throw-away spec
(`autosignin.spec.mjs`, kept out of the tree) in the pinned Playwright container
(`--network none`, headless) on Chromium, Firefox and WebKit, 10 cases × 3 engines, all green:
load prompts once with a silent refusal and a tap keeps its text; an automatic success shows the
app; an automatic `SecurityError` shows its sentence; Sign out never prompts (also after a
return to the page); a session end prompts once and keeps its sentence; a hidden page prompts
once it is visible; no WebAuthn sends no request; an `#enroll=` landing never prompts; a stalled
challenge gives the button back after 15 s; a session refused right after an automatic sign-in
prompts no more. The existing `signin`, `degradation` and `pairing` specs stay green on Chromium
and Firefox; the two WebKit `pairing` failures seen locally fail identically with `origin/main`'s
`app.js` (local environment, not this change). Adding the spec to the bench needs the owner's
go-ahead to list it in RPW-S3. Follow-up for the owner: allow appending these cases to `signin.spec.mjs` or listing a new
spec in `SPECS` of RPW-S3. A future bench case of the session-end prompt after an automatic
sign-in must move the frozen clock past `AUTO_SIGN_IN_REPEAT_MS`.

## 5. Owner follow-up

`app.js` is embedded in the `soos-remote` binary (`include_bytes!`), so the owner rebuilds and
reinstalls it (on NixOS: update the flake input and rebuild), restarts the `soos-remote` user
service, then reloads the web app or restarts the Android app once.
