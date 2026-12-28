# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `feat/remote-interface-rework`
- **Base (merge-base)**: `565c788d`
- **Reviewed-Diff-Fingerprint**: `ea3b70b71366e133494cc28b1ba883c66bba7558886d303a98c727659088a41b`
- **Audited Files**: this round, the merge `55f5f8b5` as a whole, compared by script, with the changes of `main` outside the phone page (#1046, #1048) read for their effect on its texts, not reviewed again; the tenth round, the 7 files of `a4a976c8` (`crates/remote/assets/{app.js,index.html}`, `tests/invariants/src/{remote_phone_interface,remote_tour}_contract.rs`, `Docs/REMOTE_COMPANION.md`, `AI/architect_spec_phone_interface.md`, `AI/walkthroughs/482_phone_interface.md`); the ninth round, at `1613c1e0`, the 19 files that both sides changed (`AI/{ARCHITECTURE,BACKLOG,DECISIONS,VERIFICATION_MATRIX}.md`, `Docs/{REMOTE_COMPANION,UI_MOTION}.md`, `LICENSES/Geist-OFL.txt`, `scripts/build_fonts.py`, `crates/remote/assets/{app.js,index.html}`, `crates/remote/src/{routes,server}.rs`, `crates/remote/tests/it/main.rs`, `tests/invariants/src/{android_twa_contract,intruder_alarm_contract,lib,remote_battery_contract,remote_brand_contract,remote_companion_contract,remote_tour_contract}.rs`), and in full `crates/remote/assets/{index.html,app.js,scene.js}`, the branch diff of `crates/remote/src` and `crates/companion-http`, `crates/remote/tests/it/phone_interface_tests.rs`. The other files of the diff are byte-identical to `c1281af9`, except `AI/walkthroughs/482_phone_interface.md` (read); they were covered by the eight earlier rounds and were not read again line by line.

---

## 1. Executive Summary

Eleventh review of the branch, at `55f5f8b5`, a confirmation after `main` (`565c788d`: #1046, #1048) was merged in. The branch's own change is the same, line for line, as the one approved at `a4a976c8`; nothing of `main` is undone; no text of the page is made untrue. No new finding: three NIT remain. Hence APPROVED.

The tenth review was at `a4a976c8`. The ninth read the merge of `main` (`dd2839b9`) into the branch approved at `c1281af9`, and the whole page again: the merge undoes nothing of `main` and loses nothing of the branch, and the security rules of the page hold. The tenth read `a4a976c8`, the answer to its findings: seven files, of which one sentence of the script, four of the markup, two contracts and three documents. No logic, no Rust production code and no style changed. The two MINOR findings are gone. No CRITICAL, MAJOR or MINOR finding was left.

Sections 2 and 3 describe the ninth round where they do not name `a4a976c8` or `55f5f8b5`.

## 2. Test Changes

- `a4a976c8`, `remote_tour_contract.rs`: one pinned sentence follows the page ("in Settings" in place of "in Settings, Phone"); three guide rows must now also name the desktop app, so the check is stricter. `remote_phone_interface_contract.rs` (PHI7): the row of the alarm must carry its own sentence and must not carry the old one; the check of the three other rows stays. Nothing is weakened.
- Merge: `remote_brand_contract.rs` takes from `main` the one-path wordmark, the viewBox `0 0 512 64`, the blue icon square and the two pale spikes; it keeps the branch's rule "no star in the page". The constant `ICON_PATHS` went away with the old drawing. The six other contracts and `tests/it/main.rs` carry every line that each side added. No assertion of `main` or of the branch was lost.
- Whole diff against `main`: 248 removed and 498 added lines with an assertion or a test attribute. By name, 14 tests are replaced under a new name and 30 are new (28 `phi`, 2 of the font). The migrations are those of section 12 of the specification, read in the earlier rounds. No `#[ignore]`, `test.skip`, `test.only` or `test.fixme` is added.
- The browser bench has 59 tests, the number that RPW5 now gives. The CI run itself was not looked up.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Merge `55f5f8b5`, by script.** The report aside, the added and removed lines of `dd2839b9..4867c13c` and of `565c788d..55f5f8b5` are identical, file by file and in order; so are those of `dd2839b9..565c788d` and of `4867c13c..55f5f8b5`. The trees `crates/remote` and `crates/companion-http` are the same objects as before the merge, and `main` changed neither of them, nor `crates/settings`, the unit of the service or `scripts/setup.sh`. No conflict marker is left. PASS.
- **Texts after #1046 and #1048.** The eyes of the lock screen became a fixed bar and the desktop app no longer lets `pkexec` ask in a terminal. The page speaks of neither. "The lock screen flashes until you disarm the alarm or unlock the PC" is about the red vignette, which #1046 leaves as it was; the rows of Settings that the page names did not change. PASS.
- **Merge, by script.** For each file that both sides changed, every line added by a side since `309fc5b8` was looked for at `HEAD`, and every removed line was checked not to be back. The only lines of `main` missing are the old tour of `app.js` and the old header of `index.html`, which the branch replaces; their new content (one-shape logo, "Settings in the soos desktop app" in six guide rows, path of the onboarding crate) is in the new page. The only lines of the branch missing are the old logo, the old "Features" texts, one matrix count (58 to 59) and one path. No file outside the branch differs from `main`; `app.js` is byte-identical to `c1281af9`. PASS.
- **Logo.** The path of the header equals `WORDMARK_PATH`; `icon.svg`, the PNG files and the manifest equal those of `main`. Seen drawn in both themes. PASS.
- **`GET /api/activity`.** Its row in the router, its web session on both paths, its `Touch::Keep` and its fetch-metadata check are those of `main`. The page never calls it. PASS.
- **`GET /api/auth/state`.** Anonymous over Funnel: `mode` and `authenticated` only (returned before anything else is read). Tailnet without a session: the answer of `main`. `lock`, `locate` and `camera_while_unlocked` need `ctx.web_session()`, the test that `/api/activity` uses too. They follow the order of the real refusals (`off`, then `tailnet_only` over Funnel only). Whether the history is on is not told. PASS.
- **Texts against today's desktop app.** The tour, the row of the alarm and the three guide rows are now true: battery, ring and wrong passwords have a switch in "Alerts and view", and the row of the alarm in "Protection" gives the line to write. Also true: Settings, Phone, "Show the code"; removing a passkey or a notification device under Settings, Phone; Settings for the camera, the ring, the position, the wrong passwords and the notifications. The colour-only camera (#1012) contradicts no text.

### PAM Concurrency & Deadlines

Not touched by the diff.

### Panic Safety & Fail-Closed

No new `unwrap`, `expect` or indexing in production Rust. Unknown words of the PC fall back to fixed texts.

### Test Integrity & Anti-Weakening

See section 2. At `a4a976c8` this review ran the `remote_` contracts of `soos-invariants`: 315 passed, 0 failed. The author reports the full gate at `1613c1e0` (`fmt` and `clippy` clean, 9,043 tests passed, 0 failed) and the tests of `soos-invariants` and `soos-remote` after the commit; this review did not repeat them. At `55f5f8b5` it ran no Rust test: a full gate was running in the worktree.

### Memory, Bounds & Secrets

- **Policy header**: identical to `main`, byte for byte. The font answer changes the cache line only.
- **Network and storage**: every `fetch` goes to a path of the same origin. The four outside addresses are navigation targets of a tap. No HTML insertion, `eval`, cookie, `navigator.userAgent` or `navigator.platform`. One `localStorage` key, as in `main`; the database of `sw.js` is the one of `main`, and its new message is one fixed word.
- **Protected actions**: unlock, camera, ring, position, lost mode, disarm and threshold all go through `askFirst`, then `getAssertion` with `userVerification: "required"`. Played: opening the question sends nothing; a press before 0.5 s sends nothing; a real press sends only the options request; "Cancel" aborts the check and no action request leaves.
- **Position**: in memory only, erased at a new request, at the end of the session and at `pagehide`; an answer that comes after the end of the session is dropped; never in an address of soos.
- **Anonymous visitor**: played, the page asks for `/api/auth/state` and a sign-in challenge, and shows no state and no bar.

### Supply Chain & Automation

No `Cargo` file, workflow or dependency change against `main`. `scripts/build_fonts.py` and the licence of the font are now those of `main`.

### English-Only Policy

Respected. No e-mail address, real host name or home path in the added lines.

## 4. Detailed Findings & Action Items

| Ninth review | At `a4a976c8` |
|---|---|
| F1 [MINOR] the tour sends to "Settings, Phone" for every function | gone |
| F2 [MINOR] the alarm "can be turned on" in Settings | gone, held by PHI7 |
| F3 [NIT] three guide rows name only the file | gone, held by the tour contract |
| F4 [NIT] old state for a second after a long pause | open, left on purpose, see below |
| F5 [NIT] the weight of a first load leaves out the font | gone: the document says "without the font" and gives its weight |
| F6 [NIT] "Nothing was recorded lately." with the history on | open, left to #921.2 |

- **F4 [NIT]** `crates/remote/assets/app.js:4515` — Leaving it for #921.2 is accepted: one second at most, the same as `main`, the server decides every action, the question closes when the state changes, and `remote_auto_sign_in_contract.rs:216` pins the start of that listener, so the fix needs a contract change or another listener. The reason given in the walkthrough is only half right: the tick that comes within the second already runs `loseThePc()` during such a check, and `closeQuestion()` spares a check that is on its way.
- **F6 [NIT]** `crates/remote/assets/app.js`, `renderThread` — As in the ninth review.
- **F7 [NIT]** `Docs/REMOTE_COMPANION.md:1047`, `AI/architect_spec_phone_interface.md:73` — Both still say that every function that is off uses the sentence "It can be turned on in soos on the PC, in Settings."; the alarm is now an exception. The prototype keeps the old tour sentence too. Fix with the next change of these files.

The NIT of the earlier rounds on `followCamera`, `unlockFailed` and the sign-out stay as they were: that code did not change.

## 5. Final Verdict

**VERDICT: APPROVED**

No CRITICAL, MAJOR or MINOR finding. Six files of the page weigh 259,449 bytes for a budget of 260,000. Not covered: the full gate, whose result on `55f5f8b5` was not known when this was written, and the browser bench on this commit; Chromium, WebKit, a real phone, a screen reader; the real service, tailnet or Funnel; `style.css` and the prototype line by line.
