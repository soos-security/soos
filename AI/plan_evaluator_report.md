# Plan Evaluation Report
- **Date**: 2026-12-20
- **Issue**: GitHub #893 — feat(remote): open the passkey prompt as soon as the web app loads (GitHub-only, no backlog id)
- **Branch**: `feat/remote-passkey-auto-prompt`
- **Base commit**: `069f571e`
- **Spec**: `AI/architect_spec_remote_passkey_auto_prompt.md` (owner decisions OD-1..OD-6 of 2026-12-20 are binding and are not re-debated here)

## 1. Coverage Matrix
| Acceptance line | Spec element | Status |
|---|---|---|
| RAP1 first landing runs one automatic sign-in | §1.2 trigger 1, §1.3 run | Covered (behaviour proof weak, F3) |
| RAP2 session end prompts once on a visible page, hidden page waits | §1.2 trigger 2, §1.3 armed-while-hidden | Covered; focus caveat (F8), `autoSignInText` capture (F6) |
| RAP3 Sign out never prompts | §1.2 trigger 3 (`autoSignInSuppressed` consumed by next `showLogin`) | Gap: suppression lifecycle race (F2) |
| RAP4 one attempt per trigger, no loop, no concurrent ceremony | §1.2 repeat screens, §1.4 `loginPending` | Partial: no-loop argument missing (F5); hung ceremony locks the button (F1) |
| RAP5 silent automatic `NotAllowedError`, fixed text otherwise, tap unchanged | §1.4 gesture refusal | Covered; feedback expression hazard (F7) |
| RAP6 no WebAuthn: no request; `#enroll=`: no prompt | §1.3 drop, §1.1 `autoSignInOnLanding` | Covered |
| RAP7 ceremony and security unchanged | §1.4, §2 | Covered (RDB-S1, RMC-S18, RXB-S3 stay satisfiable; wording hazard F9) |
| RAP8 docs, ADR, matrix, walkthrough | §3 row RAP8 | Covered (ADR title / walkthrough number not named in the spec) |
| Existing bench specs stay green unchanged | §4 (implicit) | Verified below (§2) |

## 2. Facts Verified Against Code
| Fact cited / relied on | Code location | Actual value | Match |
|---|---|---|---|
| Start-up calls `resume()` twice (explicit + `pageshow`, which also fires on a fresh load) | `app.js` end: `window.addEventListener("pageshow", resume); … resume();` | yes | Yes |
| `visibilitychange` to visible calls `resume()` | `app.js` ~3669 | yes | Yes |
| `requestLogout` always ends in `showLogin("Signed out")` in `.finally` | `app.js` 1538; RTI contract `remote_tailnet_identity_contract.rs:103-114` | yes; contract checks order cleanup < logout and `.finally(` + `showLogin("Signed out")` | Yes (adding a flag first keeps it green) |
| Session-end detectors call `showLogin("Your session ended, please sign in again")` | 14 `showLogin(` sites (status 403, alerts ack, lock, unlock, ring, intruder, camera…) | yes | Yes |
| `showLogin` derives the feedback from `loginButton.disabled` | `app.js` 560-561 | `setText(loginFeedback, loginButton.disabled ? PASSKEY_UNSUPPORTED_TEXT : message \|\| " ")` | Hazard (F7) |
| `readEnrollLanding()` runs before the first `resume()` | `app.js` end | yes | Yes |
| RXB-S3: every `loginButton.disabled =` RHS is `true` or contains `browserCapabilities().webauthn`; guard precedes `postJson(` in `requestLogin` | `remote_cross_browser_contract.rs:756-790` | `loginPending \|\| !browserCapabilities().webauthn` passes | Yes |
| RXB setText args never `error`/`err`/`.message`; `requestLogin` contains `failureText(error, PASSKEY_ERROR_TEXTS, "Sign-in cancelled")` | `remote_cross_browser_contract.rs:1020-1045` | kept by the plan | Yes |
| RDB-S1 `top_level_item(app, "function requestLogin(")` + `getAssertion(options.body, false)` exactly once; one `navigator.credentials.get` | `remote_direct_biometric_contract.rs:143-171, 236` | `requestLogin(automatic)` still matches the prefix | Yes |
| RMC-S18 forbids the substring `conditional` anywhere in app.js (comments included) | `remote_passkey_contract.rs:352-366` | yes | Hazard (F9) |
| PTR-S7: `showLogin` body must not contain `Tour`; `offerTour()` only from `showApp` | `remote_tour_contract.rs:1317-1326` | yes | Yes (hazard F9) |
| PTR tour functions must not name `requestLogin`, `showLogin`, `resume(` | `remote_tour_contract.rs:1235-1275` | plan adds nothing to tour code | Yes |
| RPW-S3 pins the spec-file list exactly, but titles only by `contains(test("<title>"…)` | `remote_playwright_contract.rs:550-605` | new `test(...)` blocks in an existing spec file are allowed | Spec claim wrong (F3) |
| Fixture server answer to `POST /api/auth/login/options` | `tests/fixtures/mod.rs` `route()`: `if method != "GET" { NotFound }` | 404 text/plain → `postJson` body `{}` → `fixedError("Sign-in refused (404)")`, caught; `getAssertion` never reached | n/a |
| Default fixture auth state | `AUTH_STATE_BODY` | `mode: tailnet, authenticated: true` (never the sign-in screen) | n/a |
| Login challenge budget | `companion-identity/src/lib.rs`, `remote/src/lib.rs` | per hint 2 pending (oldest evicted), 16 anonymous, TTL 120 s; `MAX_OPTIONS_PER_WINDOW = 10` / 60 s | Fine (F12) |
| Framing cannot trigger the prompt | `companion-http/src/http.rs:280-283` | `frame-ancestors 'none'`, `X-Frame-Options: DENY` | Yes |

### Existing browser bench under the planned code (must stay green unchanged)
- `signin.spec.mjs` "sign-in screen renders…": auto attempt → options 404 → "Sign-in refused (404)", button re-enabled; assertions (`toBeEnabled`, feedback not `PASSKEY_UNSUPPORTED_TEXT`) hold; no page error (rejection is caught). Chromium/Firefox never reach a real `credentials.get`, so no hang. Green, provided F7 is respected (otherwise flaky).
- `signin.spec.mjs` both Sign-out tests: start signed in (`showApp`), Sign out → suppressed → feedback "Signed out", request order unchanged (`["push-unsubscribe","logout"]` / `["logout"]`; no options POST). Green.
- `degradation.spec.mjs` without WebAuthn: attempt dropped, button disabled, fixed sentence. Green.
- `pairing.spec.mjs` Funnel `#enroll=` landings: `autoSignInOnLanding = false`, no POST. Tailnet landings never show sign-in (T9's "no POST" assertion holds). Green.
- `cards`, `tour`, `reveal`, `motion`: tailnet default state, never on the sign-in screen. Green.

## 3. Pillar Analysis
### Pillar 1 — Architecture & threat model
- Scenario: a hostile site frames the page to fire prompts on load. Excluded: `frame-ancestors 'none'` + DENY, and WebAuthn in a cross-origin frame needs a permission policy. PASS.
- Scenario: auto-prompt changes server trust. No server/route/CSP change; same discoverable challenge path. PASS.
### Pillar 2 — Deadlines & concurrency (web-app analogue)
- Scenario: the start-up `resume()` and the `pageshow` `resume()` both reach `showLogin`: the second sees `wasSignedOut === true`, arms nothing, `loginPending` keeps the button disabled. PASS.
- Scenario: `/api/auth/login/options` (or verify) hangs over a stalled Funnel link on cold start: `loginPending` never clears, and the spec's new `loginButton.disabled = loginPending || …` removes today's recovery (every `showLogin` re-enabled the button). The user, who never tapped anything, sees a disabled button and a prompt line until reload. FINDING F1 (MAJOR).
- Scenario: Sign out → a stream/status 403 lands first and consumes `autoSignInSuppressed` → a stale in-flight `resume()` returns `authenticated: true` → `showApp` → `.finally` `showLogin("Signed out")` now has `wasSignedOut === false` → session-end trigger → prompt after an explicit Sign out. FINDING F2 (MAJOR).
- Scenario: auto sign-in succeeds, `showApp`, then an immediate `login_required` (server inconsistency, session take-over) → trigger 2 → prompt → success → … Each turn needs user verification, so it is human-gated, but the spec gives no argument or guard for OD-4 "never a loop". FINDING F5 (MINOR).
### Pillar 3 — Fail-closed
- Scenario: silent `NotAllowedError` hides a real cancel → only on automatic attempts, button enabled, OD-5. Server refusals still shown. PASS.
- Scenario: a wrong implementation keeps the existing `loginButton.disabled ? PASSKEY_UNSUPPORTED_TEXT : …` line after adding `loginPending` to `disabled`: every start-up's second `showLogin` then shows "This browser cannot use passkeys…" during the prompt. FINDING F7 (MINOR).
### Pillar 4 — Dependencies
- No dependency, crate or asset-set change. PASS.
### Pillar 5 — Data confidentiality
- No storage (RMC-S18 ban kept), no browser error text, `autoSignInText` holds only fixed texts. PASS. Consequence: a reload after Sign out prompts again (F11).
### Pillar 6 — Test integrity
- The trigger logic (the whole feature) is proven only by static token-shape contracts and a throw-away local Playwright run; a wrong `wasSignedOut` order, a missing `#enroll=` check or the F2 race would pass every static check. The spec's reason ("a new spec file needs RPW-S3 edited, no existing spec file is edited") overlooks that new `test(...)` blocks can be appended to an existing spec file without changing any existing test or RPW-S3. FINDING F3 (MAJOR).
- An uncommitted Phase 2 draft (`tests/invariants/src/remote_auto_sign_in_contract.rs`, `mod` line in `tests/invariants/src/lib.rs`) already exists before this gate and pins exact `requestLogin` shapes that F1/F2 change. FINDING F10 (MINOR).

## 4. Findings
- **F1 [MAJOR]** Hung sign-in request locks the sign-in screen. `postJson` has no deadline; with `loginPending` in `loginButton.disabled`, no `showLogin` re-enables the button, and the attempt was started without the user. **Amendment**: bound both network steps of `requestLogin` with the existing `beforeDeadline(promise, deadline, text)` helper and a new fixed text constant (e.g. `SIGN_IN_SLOW_TEXT`), so `.finally` always runs; state the bound in §1.4 and add a RAP4 test asserting `beforeDeadline(` wraps `postJson(LOGIN_OPTIONS_PATH` and `postJson(LOGIN_PATH`. The `getAssertion` step is already bounded by `timeout: options.timeout_ms`.
- **F2 [MAJOR]** Sign-out suppression is consumed by the first `showLogin`, which may not be the Sign-out one; a stale `showApp` in between turns the final `showLogin("Signed out")` into a session-end trigger (OD-3 violation). **Amendment**: `autoSignInSuppressed` is set first in `requestLogout` and cleared only by a successful sign-in in `requestLogin` (next to `resume()` in the success branch), never by `showLogin`/`showApp`; while set, `armAutoSignIn` arms nothing. A tailnet Sign out is unaffected (no Funnel session end there). Add a RAP3 test for "cleared only in the success branch".
- **F3 [MAJOR]** The behaviour is not proven by a repeatable test. RPW-S3 pins the file list and requires titles by `contains`, so appending new `test(...)` blocks to `tests/browser/specs/signin.spec.mjs` is allowed and changes no existing test. **Amendment**: add bench tests there, counting `POST /api/auth/login/options` via `page.route` (answer 200 with a synthetic options body; `ensureWebAuthnSurface`, or a init-script stub of `credentials.get` that rejects `NotAllowedError`): (a) a fresh load prompts exactly once despite the double `resume()`; (b) Sign out → zero; (c) a 403 `login_required` on `/api/status` after showing the app → exactly one, feedback restored to "Your session ended, please sign in again", button enabled; (d) a further `visibilitychange`/`pageshow` → still one; (e) a Funnel `#enroll=` landing → zero. Without WebAuthn → zero is already covered by the degradation spec, plus a request count.
- **F4 [MINOR]** §1.5 "Back-forward cache … arms nothing" contradicts §1.2 trigger 2: a restored page that showed the app and whose session ended meanwhile does prompt (the `pageshow` `resume()` → `showLogin()` with `wasSignedOut === false`). That matches OD-2; **amendment**: correct the §1.5 wording to "a restored page on the sign-in screen arms nothing; a restored app screen whose session ended is a session end (trigger 2)".
- **F5 [MINOR]** OD-4 "never a loop" has no argument for trigger 2 following an automatic sign-in (immediate `login_required` after success, e.g. a session take-over under `MAX_WEB_SESSIONS`/`WEB_SESSION_EVICT_IDLE_MS`). **Amendment**: trigger 2 arms only if an authenticated status was accepted (`accept(view)`) since the app screen was shown, or state the human-gated argument explicitly in §1.2.
- **F6 [MINOR]** `autoSignInText` capture point is unspecified. On the hidden path the arming `showLogin("Your session ended…")` is followed by the running `showLogin()` that writes `" "`. **Amendment**: capture the text written by the `showLogin` that runs the attempt (the line the user actually sees), right before `requestLogin(true)`.
- **F7 [MINOR]** `showLogin` chooses `PASSKEY_UNSUPPORTED_TEXT` from `loginButton.disabled`. **Amendment**: §1.4 must state that the unsupported text depends on `!browserCapabilities().webauthn` (or the feedback write sits inside `if (!loginPending)`), never on `loginButton.disabled`; add a static check.
- **F8 [MINOR]** Chromium rejects `credentials.get` on an unfocused document with `NotAllowedError`; on a hidden→visible return the attempt is disarmed and silently dropped if focus has not arrived yet (the auth-state round trip usually covers it). **Amendment**: note it in §1.3 and the walkthrough as an accepted OD-5 fallback (optionally gate the run on `document.hasFocus()` and keep the attempt armed until the next `showLogin`; no `focus` listener loop).
- **F9 [MINOR]** Existing contract wording hazards: RMC-S18 bans the substring `conditional` anywhere in app.js (comments included; the spec's own phrase "no conditional mediation" must not be copied into a comment), the draft RAP-S4 bans `mediation`, PTR-S7 bans `Tour` in the `showLogin` body. **Amendment**: list these in §2 for the developer.
- **F10 [MINOR]** A Phase 2 contract draft exists before this gate and pins `requestLogin` shapes that F1/F2 alter. **Amendment**: the tester revises it after the spec revision (it is uncommitted, so not yet an immutable contract).
- **F11 [MINOR]** A reload after Sign out prompts again (OD-1 fresh load; storage is banned by RMC-S18). **Amendment**: state it as expected behaviour in §1.2 and `Docs/REMOTE_COMPANION.md`.
- **F12 [INFO]** Each fresh load now issues one login challenge (10 options per minute per hint, 2 pending per hint with oldest eviction); a silent fallback followed by a tap uses two. Within bounds; no change needed.

## 5. Verdict
Three MAJOR findings (F1 hung ceremony without recovery, F2 Sign-out suppression race against OD-3, F3 no repeatable behaviour test) require a spec revision before Phase 2 is finalised. Existing contracts (RXB-S3, RDB-S1, RMC-S18, PTR-S7, RTI, RPW-S3) and the existing browser bench stay green under the planned code.

Initial verdict (superseded by section 6): REVISION_REQUIRED.

## 6. Re-evaluation (amended spec section 5 and the implementation in `crates/remote/assets/app.js`)

| Finding | Resolution checked in code | Status |
|---|---|---|
| F1 hung request | `requestLogin` wraps both `postJson(LOGIN_OPTIONS_PATH…)` and `postJson(LOGIN_PATH…)` in `beforeDeadline(…, Date.now() + LOGIN_REQUEST_TIMEOUT_MS, LOGIN_TIMEOUT_TEXT)` (15000 ms, fixed text); `.finally` always clears `loginPending` and re-enables the button. `setTimeout(` count unchanged (5 on main, 5 now). | Resolved |
| F2 Sign-out race | `requestLogout` sets `autoSignInSuppressed = true` and disarms first; `armAutoSignIn` returns early while suppressed and never clears it; only the success branch of `requestLogin` clears it. A racing 403 or a stale `showApp` can no longer arm. | Resolved |
| F3 repeatable browser test | Not added: the orchestrator's rule for this change is "new test files only" and RPW-S3 pins the file list. Evidence instead: a throw-away spec, 10 cases, green on Chromium, Firefox and WebKit, recorded in the walkthrough and PR body. | Accepted residual risk, downgraded to MINOR: the walkthrough and PR body must name a follow-up (owner go-ahead to append the cases to `signin.spec.mjs` or extend `SPECS`) |
| F4 bfcache wording | Section 5 F4 matches the code (restored app screen with an ended session prompts once; restored sign-in screen does not). | Resolved |
| F5 never a loop | `sessionEnd` requires `Date.now() - autoSignInAt >= AUTO_SIGN_IN_REPEAT_MS` (60000); `autoSignInAt` is set only on an automatic success. Chain bounded to one extra prompt after a manual sign-in. | Resolved |
| F6 restored line | `autoSignInText` captured on arming; together with `keepLine`, the hidden-page path keeps the session-ended sentence on screen, so the restored text equals the visible text. | Resolved |
| F7 unsupported sentence | The feedback write sits inside `if (!keepLine)`, and `keepLine` is true whenever `loginPending`, so `loginButton.disabled` there equals `!browserCapabilities().webauthn`. | Resolved |
| F8 focus | Documented as an accepted OD-5 silent fallback. | Resolved |
| F9 wording | No `conditional`, `mediation` or `Tour` in the new code; RXB-S3 RHS `loginPending \|\| !browserCapabilities().webauthn` passes; guard still precedes the first `postJson(`. | Resolved |
| F10 draft contract | `remote_auto_sign_in_contract.rs` now pins `beforeDeadline(postJson(…))`, `keepLine`, the repeat guard. | Resolved |
| F11 reload after Sign out | Documented. | Resolved |

New observations (non-blocking):
- **N1 [MINOR]** `keepLine` also keeps a stale line on later resumes ("Signed out", "Sign-in cancelled", a timeout text) where today a resume reset it to blank. Harmless (fixed texts only) and it is what keeps the start-up prompt line; mention it in the walkthrough.
- **N2 [INFO]** A device clock set backwards after an automatic sign-in makes `Date.now() - autoSignInAt` negative, which suppresses the session-end prompt until the clock catches up. This fails safe (the button still works).
- **N3 [INFO]** Under `page.clock.setFixedTime`, `Date.now()` is frozen, so a bench case for "session end after an automatic sign-in" can never re-arm. Future bench cases must advance the clock past `AUTO_SIGN_IN_REPEAT_MS`.
- Trigger logic re-checked: the click handler passes a `MouseEvent`, so only `requestLogin(true)` is automatic. The first screen consumes `autoSignInFirstScreen` before the session-end branch, so a Funnel `#enroll=` landing never arms. The second start-up `showLogin` (`wasSignedOut === true`) arms nothing. A hidden page keeps the attempt until the `visibilitychange` resume. `showApp` settles the landing and any armed attempt.

No CRITICAL or MAJOR finding remains.

VALIDATION_VERDICT: APPROVED
