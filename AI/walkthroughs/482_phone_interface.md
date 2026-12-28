# Walkthrough 482 — New interface of the phone page (GitHub #921, part 1)

Branch `feat/remote-interface-rework`. ADR 2026-12-25 "New Interface of the Phone Page". Spec
`AI/architect_spec_phone_interface.md`. Page `Docs/REMOTE_COMPANION.md` section 2e, motion `Docs/UI_MOTION.md` section
14, prototype `Docs/prototypes/phone_app_prototype.html`. Matrix PHI1–PHI12 and the migrated rows of the page.

## 1. What changes for a person

- Five tabs in place of one long page: **PC**, **Live**, **Protect**, **Activity**, **Settings**. The look is the one of
  the desktop app, light and dark. No function is gone.
- **PC** says one state in large letters, with a monitor whose bands shut when it is locked, and one main button.
- Every protected action asks its question in a sheet of the page, then asks for the passkey in the same sheet. A
  double tap or a held key never confirms, and "Cancel" really stops the check.
- **Protect**: a function that is off keeps its place and says where to turn it on. The volume of the ring is a drawing
  of how far it reaches.
- **Activity** answers first ("3 wrong passwords", when, and whether the PC is locked now), then shows the thread of the
  day. "It was me" is the acknowledgement of before.
- The position has "Copy" and two buttons: the map app of the phone, and Google Maps.
- The start-up is a curtain of light that falls into the background, in about 3.5 s. A touch skips it.
- When the PC does not answer, nothing old is shown as current and the page tries again by itself.

## 2. How it is built

- `index.html` holds every screen. `app.js` keeps the logic function by function and writes text, classes and data
  attributes. `scene.js` replaces `reveal.js`: every drawing, every movement and every style written by script.
- No library, no build step, no new route, no change of the policy header, of the unit or of the programs that
  `soos-remote` may run.
- `GET /api/auth/state` tells a caller with a web session, and nobody else, what is open to it (PHI1–PHI3).

Defects of before that are corrected (section 15 of the spec): the ring stayed on the sign-in screen; an old "Locked"
or "Unlocked" came back after a failed return to the page; "Locate refused (403)"; functions offered although they were
off; "Your session ended" said to someone who never signed in; every request sent twice at each load; a browser without
passkeys told that locking still works.

Found while testing in a browser, and corrected:

- A phone without memory for a canvas left the page covered after the start-up. The background now has its own guard.
- The gesture that skips the start-up could reach the tour that opens after it. What waits for the end now runs once
  every listener is gone.
- The level of the battery of an ended session stayed in the page. It is erased with the rest.

Found by the independent review, and corrected with a test for each:

- A question stayed open behind a hidden page, and a passkey check outlived the state it was asked for (PHI5).
- "Lock the PC" in Live and "Not you? Lock it" could be pressed twice (PHI5).
- Where the browser has no full screen for an element (iPhone), the next tile covered the camera (PHI7).
- A phone that was already signed in over the Internet did not reach the screen of its pairing link (PPF1, PPF2).
- One refused request froze a ring or an alarm on screen (PHI8).
- With motion, "Show it" lost the focus and could leave the place out of the screen (PTR-S7).
- A late refusal of a cancelled question, an overtaken state, old attempts after a loss, a position asked for before
  signing out, and lost mode on a PC that had opened again are no longer shown (PHI5, PHI8, LOC-S7).
- The state of the alarm was asked twice at load; a refused animation blocked the page (PHI10, RMO-S7).
- One test of the browser bench named a text that no longer exists: a rule now checks them all.

A second review of these corrections found one defect that they had brought, and four small ones, corrected too:

- When the PC refused its status while its stream worked, the page asked again without a pause (more than a hundred
  requests a second, seen in a test). The pause between two tries now grows until the state itself is read (PHI8).
- A slow passkey check was stopped after 45 s under a hidden page, because the page had closed the stream itself. A
  silent PC now closes a question, not a check (PHI5).
- The button of the camera, the ring, the alarm, lost mode and the position could be pressed again while its request was
  on its way (PHI7).
- A true answer was thrown away when the clock of the PC had been set back. The order now comes from the stream, not
  from the clock (PHI8).
- "Looking for the position" stayed after the page was left. A live line without text is now hidden by clipping, so
  that a screen reader hears its next words (RXB-S7).

A third review found one defect that the first two had missed, and three small points, corrected too:

- Right after "This phone is linked", lost mode and the position stayed off with "No passkey is registered yet" until
  the PC changed state. The rights are now drawn each time the PC gives them (PHI7).
- When the PC came back between two tries, a ringing alarm could stay unknown for 30 s. The ring, the alarm and the
  camera are asked at once (PHI8).
- "Ask again" is off while the PC is silent, so the last position stays. A hidden page never opens the stream (PHI8).

A fourth review looked for every value that the page reads once and does not follow. All of them are closed together:

- After "Stop", the page could say that the camera was open "on another device", with no button left. The camera is now
  followed while a view is open, and the view that just ended here is never taken for another one (PHI7).
- One refused answer left the notifications, the passkeys, the camera, the ring or the alarm without their state. One
  list of what was missed is asked again with each news of the PC (PHI8).
- A position of yesterday said "today", "The PC did not confirm the unlock" stayed on an open PC, "Signed out" was said
  when the PC had not answered, "Unlock" and "Arm the alarm" came back too early (PHI7, PHI8).

The fifth review approved the page and left three small points, corrected as well: "Unlock" comes back after 5 s when no
answer ever comes; the camera is asked one question at a time, so that a slow network does not fill with them; the page
says "A camera view is already open on the PC." because it cannot know whose view it is (PHI7).

## 3. Contracts that changed

The list was approved with GitHub #921 (section 12). The rows marked "added" were found while building, on 2026-12-25:
section 12 names them too, and the owner approved them on 2026-12-26. Every other test is untouched, and every
migrated test says in its own comment what it checked before. No rule on behaviour, privacy or security is relaxed.

| Contract | Before | Now |
|---|---|---|
| RMC-S8, LOC-S7, LOC-S10 | two https addresses in `app.js`; one maps button | a third address, Google Maps; three ways out, each built on the tap from the position in memory, by one function; every ban unchanged |
| RMC-S18, RXB-S3, RMO-S9, `test_rmc_unlock_is_opt_in_and_documented` | the box of the browser before the first request; "Unlock now" | the button of the sheet before the first request, which must be there; "Unlock the PC" |
| RMC-S30, RMC-S43, RJA11 | "Acknowledge", a list "Acknowledged in the last 24 hours", three sentences on the alerts | "It was me", lines of the thread that end with "Seen", one sentence for the same cases |
| RMC-S38, PSQ8 (added), RAN-S6 | words of the notifications | the new words, as exact; the nine titles of the passkey check |
| RMC-S45 to RMC-S47 | 55 roles, opaque pairs, 17 bindings | the exact value of every role in both themes; contrast of 32 bindings against every colour that the cascade can show behind the glass, the worst one must pass; same thresholds |
| RMC-S49 to RMC-S53 | `reveal.js` first; no `href` in a drawing; two live cards; two stars; one browser colour | `scene.js` first; only the signs of the same page; the exact list of the live lines; the star in the icons only; one colour per theme |
| RMO-S2 to RMO-S4, RMO-S6 to RMO-S12 | tokens, nine keyframes, six shadows, five `:has()`, entries of the cards, stars that wait, lists in steps | exact number of declarations, five tokens of the phone, one keyframes block, seven shadows, one `:has()`, a movement always applies what was asked, a line that waits (5 s limit kept), no list in steps |
| RBR-S1 to RBR-S9, RBR-S11 | the V17 reveal of `reveal.js` | the curtain of `scene.js`: skip, cap, reduced motion, removal and bans keep their checks; the drawings have their own exact list |
| RXB-S7, RXB-S8 | five `:has()` fallbacks; twelve files | classes in place of four of them; `scene.js` in place of `reveal.js`, and the font: thirteen files |
| RXB (`PASSKEY_UNSUPPORTED_TEXT`), section 15 item 7 | "lock and status still work on the tailnet" | only what is always true |
| RLC-S6, full screen | "Start camera view"; "Portrait" was the turned picture | "Start the view"; "Portrait" is the picture as taken, "Landscape" the turned one |
| RBS-S4 | one line "Battery 80 %, charging" | a figure and one word, hidden and empty until the PC gives a level |
| ROA-S4 | a card "Offline history" | lines of the thread; "Nothing was recorded lately" only when both histories were read and are empty |
| RNG-F5, ITA texts | a slider, a select of ten options, a live card | the same limits; the number between "Less" and "More", saved by its own button; three small live lines |
| RPV (2), PPF1, PPF2, PPF3 (added), ATW3 | text of the prompt in four places; the pairing card | the one sheet for every ceremony; the screen "Link this phone", the same single intent link |
| RMC-S55, PTR-S10 (the guide of the page; added) | the words "Unlock now" and "Skip tour" | "Unlock the PC" and "Skip", every other word kept |
| PTR-S3 (names only; added), PTR-S5 to PTR-S9 | a card at the top of the page with ten steps | a sheet of four pages and a guide; the storage exception, the wording shared with the desktop app and the bans unchanged |
| `test_rac_web_routes_serve_only_allow_listed_assets`, `test_rmc_funnel_login_issues_a_host_cookie_session` | `reveal.js`; the exact answer of the sign-in state | `scene.js`; the three new fields for a signed-in caller |
| RPW (bench) | seven files for the old page | the same seven files for the new page: a step opens the tab, a step confirms the sheet; four titles renamed, new ones for what is new |

## 4. Checks

Played in a headless Firefox against a small test server that answers like `soos-remote`: every screen in light and
dark, widths of 320 to 430 px, a tablet, a computer and a phone lying down; sixteen scenarios (question before a
request, cancel while the options travel, cancel while the passkey waits, refusal, lock, lock not confirmed, the PC
stops, camera, session needed, sign out, alarm number, position, attempts, link); the start-up skipped by Escape,
Ctrl+Escape and a touch, with the tour still open and unseen after it; at rest, no frame is asked for and
nothing is drawn but the line "Updated … ago", once a second.

The defects of the independent reviews were played on the page of before, where they showed, then on the corrected page,
where they do not.

Ninety-four ways to break `app.js`, `scene.js`, `style.css` and `index.html` were tried one by one: a test fails for
each of them. Six went unnoticed at first and gave four more rules (PHI7, PHI8, RBR-S8).

| Measure | Before | Now | Budget of #921 |
|---|---:|---:|---:|
| First load, without a font | 225.4 kB | 259.9 kB | 260 kB |
| Font, once | none | 19.7 kB | 30 kB |
| Requests before the page can be used, besides the page | 3 | 3 | 3 |
| Frames asked for at rest | 0 | 0 | 0 |

## 5. The letters of the design (2026-12-26)

The owner agreed to Geist. The page has one font file, 400 to 600, that the PC serves (RMC-S54, PHI13).

- `scripts/build_fonts.py` makes it from the official release, whose SHA-256 it checks: Latin letters and the signs of
  the page, digits of one width. The same source gives the same bytes.
- `app.js` asks for it with a class, without preload. Text is there at once in the font of the phone, and stays so when
  the file is refused.
- Its name is the start of its hash, so this one answer may be kept by the browser. The mandatory headers and the policy
  did not change by a byte.
- Contracts: twelve files become thirteen, `@font-face` and `url(` go from "never" to this one rule, word for word. The
  three readers of the style sheet take that rule out before they read the others.
- Seen in Firefox with invented data, at 390 x 844 and 320 x 568.

## 6. Limits and what is left

- Not seen on a real iPhone nor on a real Android phone: PHI12, by the owner. The passkey of the tests is a stand-in.
- The browser bench (`tests/browser`, Chromium, Firefox and WebKit) cannot run on this machine, which has no Playwright:
  the CI job "Browser" runs it. It never blocks, so its log has to be read. Run of 2026-12-26, before the font: 58 of 58
  tests pass in each engine.
- The two pictures of the README show the old page. They are made with an installed Chrome
  (`scripts/capture_readme_web.sh`), which this machine does not have: #921.5.
- Locks and unlocks of the day, the map, the corner given by the Android app and the battery of the phone are #921.2 to
  #921.4, each in its own pull request.

## Brought up to date with `main` (2026-12-28)

- The logo of the page and its icon are the one-shape logo of GitHub #1005.
- The guide says "Settings in the soos desktop app": the page "Features" went away with GitHub #920, and since #1042 and
  #1043 the app makes these changes itself.
- `Docs/REMOTE_COMPANION.md` keeps the look of the new page and takes the texts of `main`. In section 2m, how to turn the
  ring off comes right after who may ring, and the limits come before the tools: the section grew on both sides, and
  RNG-F6 asks for these sentences near its start.
- `GET /api/activity` is in `main` and needs a web session. The page does not call it yet: that is #921.2.
- Texts that an independent review found out of date with the desktop app of today: the tour sent people to "Settings,
  Phone" for every function (now "in Settings", PTR-S5); the intruder alarm said that the app can turn it on, while
  Settings, Protection gives the line to write (PHI7); three rows of the guide named only the file, although the app has
  their switch. Each new sentence is held by a contract.
- Left on purpose: after a long pause the page can show the state of before for up to a second, as the page of `main`
  does. The correction touches the way a passkey check survives a hidden page, so it goes with #921.2. There too:
  "Nothing was recorded lately" while the PC keeps a history of locks.
