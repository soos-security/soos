# Architect Spec: Automatic Passkey Prompt on the Web App Sign-In Screen

- **Issue**: GitHub #893 "feat(remote): open the passkey prompt as soon as the web app loads"
- **Branch**: `feat/remote-passkey-auto-prompt` (GitHub-only issue, no backlog id: not registered
  in `scripts/sync_issue.py`; the commit carries `Closes #893`)
- **Owner decisions (2026-12-20, binding)**: OD-1 a fresh page load (or the Android app's cold
  start) that lands on the sign-in screen runs the passkey sign-in once by itself; the button stays.
  OD-2 a session that ends while the app is open also prompts by itself, once, only on a visible
  page (a hidden page prompts once when it becomes visible). OD-3 an explicit Sign out never
  prompts. OD-4 at most one automatic attempt per trigger, never a loop; a cancel or an error
  shows the usual feedback and leaves the button enabled. OD-5 a prompt the browser refuses
  without a user gesture falls back silently to the button. OD-6 sign-in security unchanged.
- **Scope**: `crates/remote/assets/app.js` only. No server, route, header, CSP, cookie, asset-set
  or WebAuthn option change. No Rust production code changes.

## 1. Design

### 1.1 State (top level of `app.js`, next to the sign-in code)

| Name | Initial | Meaning |
|---|---|---|
| `autoSignInFirstScreen` | `true` | no screen (sign-in or app) has been shown by this page yet |
| `autoSignInOnLanding` | `true` | the first landing may prompt; `false` on an `#enroll=` landing |
| `autoSignInArmed` | `false` | one automatic attempt waits for a visible sign-in screen |
| `autoSignInSuppressed` | `false` | Sign out was chosen: the next sign-in screen arms nothing |
| `autoSignInText` | `" "` | the sign-in line to restore after a silent fallback |
| `loginPending` | `false` | a sign-in ceremony (button or automatic) is in flight |

### 1.2 Triggers (`armAutoSignIn(wasSignedOut, message)`, called first thing by `showLogin`)

`wasSignedOut` is the value of `signedOut` before `showLogin` sets it.

1. **First landing** (OD-1): the first screen of the page is the sign-in screen and the page did
   not land on `#enroll=` (a phone that follows the pairing QR code over Funnel has no passkey
   yet; the sign-in screen shows the Tailscale hint, exactly as the tour is never offered there).
2. **Session end** (OD-2): the app screen gives way to the sign-in screen (`wasSignedOut ===
   false` after the first screen), whatever the detector: a `403 login_required` answer
   ("Your session ended, please sign in again") or the auth state read when the page comes back.
3. **Sign out** (OD-3): `requestLogout` sets `autoSignInSuppressed` and clears any armed attempt
   before anything else; the next `showLogin` (always `showLogin("Signed out")`) consumes the flag
   and arms nothing.

A sign-in screen shown again while already signed out (the `pageshow` + start-up double
`resume()`, a `visibilitychange` back to visible) is **not** a trigger. `showApp` clears
`autoSignInFirstScreen` and any armed attempt (a session that came back needs no prompt).

### 1.3 Run (`runAutoSignIn()`, called last thing by `showLogin`)

Runs only when armed, the sign-in screen is shown, `document.visibilityState === "visible"`, no
ceremony is in flight, and `browserCapabilities().webauthn` (without WebAuthn the attempt is
dropped and the screen stays exactly as today: button disabled, `PASSKEY_UNSUPPORTED_TEXT`).
It disarms first, then calls `requestLogin(true)`. A hidden page keeps the attempt armed: the
`visibilitychange` handler already calls `resume()`, whose `showLogin()` runs it once visible.

### 1.4 `requestLogin(automatic)`

- The click handler stays `loginButton.addEventListener("click", requestLogin)`: the first
  argument is then a `MouseEvent`, so only `automatic === true` means automatic.
- After the existing WebAuthn guard, `if (loginPending) { return; }` (no second concurrent
  ceremony); `loginPending = true` before the request, `false` in `.finally`.
- The ceremony is unchanged: `postJson(LOGIN_OPTIONS_PATH, ...)`, `getAssertion(options.body,
  false)` (no credential named, `userVerification: "required"`), `postJson(LOGIN_PATH, ...)`.
- **Gesture refusal (OD-5)**: a refused automatic prompt and a user cancel both reject with
  `NotAllowedError` in every engine (Chromium, Gecko, WebKit), and the specification gives no
  reliable way to tell them apart (no distinct message or property; timing is not reliable). So
  an **automatic** attempt that ends in `NotAllowedError` shows no error: the sign-in line goes
  back to the text the screen showed (`autoSignInText`: empty, or "Your session ended, please
  sign in again") and the button is enabled. Every other failure of an automatic attempt
  (`SecurityError`, a server refusal, a network error) shows the usual fixed text. A tap on the
  button keeps today's feedback for every failure, `NotAllowedError` included.
- `showLogin` while a ceremony is in flight (the second start-up `resume()`) keeps the button
  disabled and the prompt line: `loginButton.disabled = loginPending ||
  !browserCapabilities().webauthn;` and the feedback line is written only when no ceremony runs.

### 1.5 Interactions

- **Feature tour**: offered only by `showApp` (unchanged); `showLogin` still hides it. The prompt
  runs only on the sign-in screen, so they never overlap.
- **Brand reveal** (`reveal.js`): independent script that never reads app state; the browser's
  passkey sheet is browser UI over the page, so the prompt opens at once (OD-1 "at once") and the
  reveal keeps playing or is skipped as today. No coupling is added.
- **Android TWA (#735)**: `Launcher` opens the paired origin (no fragment, no extra parameter),
  so a cold start is a fresh page load: trigger 1 applies. Nothing on the Android side changes.
- **Back-forward cache**: a restored page re-runs `resume()` through `pageshow`; it is not a fresh
  load and arms nothing (the page already showed a screen).

## 2. Security invariants (unchanged)

Same `/api/auth/login/options` challenge and server checks; `getAssertion(options.body, false)`
stays the only sign-in call (no `allowCredentials`, RDB-S1); one `navigator.credentials.get` call
site; no conditional mediation (RMC-S18); no storage of any kind; no browser error text shown
(RXB fixed texts); the guard `!browserCapabilities().webauthn` still precedes every request in
`requestLogin` (RXB-S3).

## 3. Acceptance rows (matrix RAP1–RAP8)

| Id | Requirement |
|---|---|
| RAP1 | First landing on the sign-in screen runs one automatic sign-in |
| RAP2 | Session end while the app is open runs one automatic sign-in on a visible page; a hidden page waits for `visibilitychange` |
| RAP3 | Sign out never runs an automatic sign-in |
| RAP4 | At most one attempt per trigger; repeat sign-in screens arm nothing; no concurrent ceremony |
| RAP5 | An automatic `NotAllowedError` is silent (screen text restored, button enabled); other errors show the fixed text; a tap keeps today's feedback |
| RAP6 | No WebAuthn: no request, screen unchanged; `#enroll=` landing: no automatic prompt |
| RAP7 | Ceremony and security unchanged (same challenge path, `false` names no credential, one `credentials.get`) |
| RAP8 | Docs, ADR, matrix, walkthrough |

## 4. Tests

- New invariant module `tests/invariants/src/remote_auto_sign_in_contract.rs` (RAP-S1..S6), the
  only test file added; `tests/invariants/src/lib.rs` gains one `mod` line.
- Playwright: a new spec file cannot be added without editing the immutable RPW-S3 contract
  (`test_rpw_s3_specs_cover_the_rxb_behaviours` pins the exact spec-file list), and no existing
  spec file is edited. The browser behaviour is therefore proven by a throw-away local spec run
  headless in the pinned Playwright container on the three engines (recorded in the walkthrough),
  and a follow-up needs the owner's go-ahead to extend `SPECS`.

## 5. Amendments After the Plan Evaluation (`AI/plan_evaluator_report.md` F1-F12)

These amendments supersede the paragraphs above where they differ.

- **F1 (bounded requests)**: both sign-in requests run under the existing `beforeDeadline` helper
  with `LOGIN_REQUEST_TIMEOUT_MS` = 15000 and the fixed `LOGIN_TIMEOUT_TEXT` ("The PC did not
  answer in time: check the connection and try again"); a stalled challenge or verification
  request ends the ceremony and gives the button back. No new timer call site (RMO-S9).
- **F2 (suppression lifetime)**: `armAutoSignIn` never clears `autoSignInSuppressed`; only a
  successful sign-in does. Whatever screen comes first after Sign out (a racing `403`, a stale
  resume), nothing arms until the owner signs in again.
- **F3 (browser bench)**: the orchestrator's rule for this change is "new test files only", and
  RPW-S3 pins the spec-file list, so the browser cases stay a local throw-away spec (run on the
  three engines, listed in the walkthrough and the PR body); appending them to
  `signin.spec.mjs` or listing a new file in RPW-S3 needs the owner's go-ahead.
- **F4 (back-forward cache)**: a restored page whose app screen gives way to the sign-in
  screen (the session ended meanwhile) is a session end and prompts once (OD-2); a restored
  sign-in screen does not.
- **F5 (never a loop)**: a session end arms only when no automatic sign-in opened the session
  less than `AUTO_SIGN_IN_REPEAT_MS` = 60000 ms ago (`autoSignInAt`, set on an automatic
  success). Each round would need user verification anyway; the guard makes a session refused
  right after it opens end on the button.
- **F6**: `autoSignInText` is captured when the trigger arms (the session-ended sentence on the
  hidden-page path), which is the sentence restored after a silent refusal.
- **F7 + start-up race**: `showLogin` keeps the line when a ceremony is in flight **or** the
  screen is shown again while signed out without a message (`keepLine`), so the second
  start-up resume never wipes the prompt or an error that arrived first; the unsupported
  sentence still depends on `!browserCapabilities().webauthn` through the unchanged expression.
- **F8**: Chromium refuses a prompt on a page without focus (`NotAllowedError`): an accepted
  OD-5 silent fallback, documented.
- **F9**: no `conditional`, `mediation` or `Tour` word added.
- **F11**: a reload after Sign out is a fresh load and prompts again (no storage): documented.
