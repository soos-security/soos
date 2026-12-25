# Candid Review Report

- **Date**: 2026-12-25
- **Target Branch**: `feat/remote-interface-rework`
- **Base (merge-base)**: `309fc5b8`
- **Reviewed-Diff-Fingerprint**: `b8d6493f3958772f1293eb8c9d840d992bcdb66e86ee863e7ebc29874c55ace5`
- **Audited Files**: `crates/remote/assets/{index.html,app.js,scene.js,style.css,sw.js}`, `crates/remote/src/{assets.rs,routes.rs,server.rs}`, `crates/remote/tests/it/**` (changed files), `tests/invariants/src/**` (the changed files), `tests/fixtures/**` and `tests/browser/**` (changed files), `AI/architect_spec_phone_interface.md`, `AI/DECISIONS.md` (new entry), `AI/VERIFICATION_MATRIX.md` (changed rows), `AI/walkthroughs/482_phone_interface.md`, `Docs/REMOTE_COMPANION.md` (sections 2e and 2o), `Docs/UI_MOTION.md` (section 14), `Docs/prototypes/phone_app_prototype.html` (scanned, not read line by line). Compared with `origin/main` and with GitHub issue 921.

---

## 1. Executive Summary

Fifth review of the branch, at `c254266c`. This report covers the whole diff: the first review read all of it at `e3e10268`, each later one read its correction in full. The old findings and new attacks were played in a private headless Firefox against a mock of the routes.

The nine findings of the fourth review are gone, from the code and when played. The answer is one rule instead of nine repairs: what could not be read is kept in a list and asked again with the next news of the PC, and the camera is followed while it is open. No CRITICAL and no MAJOR finding is left: the policy header is unchanged, text goes through `textContent`, no protected request was seen to leave before the button of its sheet, and a visitor without a session learns nothing new.

What remains is three MINOR points, all on answers that come late or never, and four NIT. None opens anything, and none stops the merge. Two of the MINOR points come from this correction. Hence APPROVED. The pull request stays a draft for the reasons that it gives itself: the "Added" row of the issue, the browser bench and the check on a real phone.

## 2. Test Changes

- Contract migrations: no weakened rule, no `#[ignore]`, no skipped or focused test, no wider tolerance. RXB-S3 now also requires `running.has("unlock")`. Three new tests: `test_phi8_what_was_missed_is_asked_again` (every reader names itself, seven readers), `test_phi7_the_camera_of_the_pc_is_followed`, `test_phi8_a_sentence_does_not_outlive_its_truth`.
- `PTR-S3`, `RMC-S55`, `PTR-S10`, `PSQ8` and `PPF3` are named in the "Added" row of section 12 of the issue, which still waits for the approval of the owner.
- Run at this fingerprint: `soos-invariants` with the filters `remote_ android_twa intruder_alarm ui_motion`: 389 passed, 0 failed; `soos-remote` with `phone_interface scene_asset test_rmc_funnel_login auth_state`: 9 passed, 0 failed. The full gate runs separately.
- The browser bench has still never run on the new page. RPW1 to RPW5 are "Pending", as they should be.

## 3. Deep Reasoning Audit

### Logic & Architecture

A reader leaves the list when it asks and comes back only when it fails, so one reader has at most one request from the list on its way, and the list never asks by itself. The try that asks everything is not doubled. Played: one request of each kind at load and at a return; with two readers refused for ever, exactly one request each per news of the PC, and none without news; 24 requests in 6 s and 60 in 31 s with the status refused and the stream alive, with growing pauses.

A camera open elsewhere costs one request a second, only while Live is on screen: none on another tab, none under a hidden page, none once it is idle. A device that really takes the camera in the 3 s after "Stop" gets the right words: the press is refused with the reason, and the state follows after the 3 s.

Sign-out was played answered, refused, unanswered, done with its answer lost, and with readers in the list. After a new sign-in everything is asked once and nothing of the session before is drawn.

### PAM Concurrency & Deadlines

Not touched by the diff.

### Panic Safety & Fail-Closed

No new `unwrap`, `expect` or indexing in `crates/remote/src`. Every finding below leaves a button off or a line late; none lets anything through.

### Test Integrity & Anti-Weakening

The new rules pin the text of the functions and fail when the list, the 3 s or the condition of the visible page is taken out. No rule covers a request that never ends.

### Memory, Bounds & Secrets

The list holds at most seven functions and no data. The only rate that is not held to one request at a time is in finding 3; it ends after 45 s when the whole PC is silent, not when the camera alone is slow.

### Supply Chain & Automation

No dependency, workflow or unit change. The style sheet changed in its comments only.

### English-Only Policy

Respected in every file that was read.

## 4. Detailed Findings & Action Items

### MINOR

1. **[MINOR]** `crates/remote/assets/app.js:1114` (`render`, `running.has("unlock")`) with `:1920` — **When the answer to an unlock never comes, "Unlock" stays off without a reason.** Sequence: passkey accepted, the network keeps `POST /api/unlock` without an answer and without an error. After 5 s the line says "The PC did not confirm the unlock.", as it should, but the button does not come back: still off after 46 s and after the page was hidden and shown. Only the end of the request (a browser may wait for minutes) or a reload gives it back. Before this correction the button came back after the 5 s. Action: when the wait for the confirmation is over, also `running.delete("unlock")`. Tried in the bench: off while the request travels, on again after 5 s.
2. **[MINOR]** `crates/remote/assets/app.js:3584` (`startCameraView`, "Camera view stopped") with `:3030` — **"The camera view is already open on another device." is still said for the page's own unused pass, for 10 s.** Sequence: "Start the view", passkey accepted, then the tab is left or the page is hidden before the PC answers. The pass is not used, as intended, and the PC keeps its place reserved for 10 s (`CAMERA_VIEW_TOKEN_TTL_MS`). Back on Live: the false sentence and no button, then all is right (seen at 2 s and 7 s, right at 12 s). It is the rest of the finding 1 of the fourth review, but short, rare, and it ends by itself. Action: words that are true in every case, such as "A camera view is already open on the PC.", since the page cannot know whose place it is; the spec table (`AI/architect_spec_phone_interface.md:335`) has the same sentence.
3. **[MINOR]** `crates/remote/assets/app.js:3285` (`followCamera`) — **The camera is asked each second even when the answers do not come back.** With a camera open elsewhere, Live on screen and a network that holds everything: 44 requests waited after 45 s, when the page declares the PC silent and stops. In a browser that opens six connections to a server, they take the place of every other request: a status request had no answer in 4 s while only the camera was slow, and a lock would wait in the same line. When the network lets go they all reach the PC together, which has 8 places over the Internet; the page came back by itself within 0.5 s in the bench. The ring has asked in the same way since before this branch. Action: no new question while one is on its way. Tried in the bench with one flag: 2 requests instead of 9 for answers of 8 s.

### NIT

4. **[NIT]** `crates/remote/assets/app.js:944` with `:2377` — If the PC did end the session but its answer was lost, the sign-in screen still says "this phone may still be signed in. Open the page again to sign out." after the page was opened again and the PC said that nobody is signed in (seen over the Internet). The line is kept on purpose for a return; this one has then done its time.
5. **[NIT]** `crates/remote/assets/app.js:2362` — A sign-out that gets neither an answer nor an error shows nothing at all: the sheet closes and the app stays (seen for 8 s). The page of before did the same.
6. **[NIT]** The two corrections tried for findings 1 and 3 cost 170 bytes as written, and 52 are left (259,948 of 260,000).
7. **[NIT]** Comments: none that was needed is gone. The reasons that protect somebody are still there (the sheet, the passkey under a hidden page, the pass that is never used, `register()` that may never settle, the storage of the tour). But the budget counts comments, and three corrections in a row had to cut some to fit. Counting the page without its comments, or a little more room, would end that; it is a decision for the owner.

### Findings of the fourth review

| Fourth review | Now |
|---|---|
| 1 camera state read once | gone: freed 0, 20 and 1900 ms after "Stop", never "another device"; a view elsewhere is seen to end within 1.3 s; one refusal is asked again; see finding 2 for what is left |
| 2 ring and alarm after one refusal | gone: right with the next news of the PC |
| 3 notifications and passkeys after one refusal | gone, the same way |
| 4 position of yesterday "today" | gone: "yesterday at" after a day, the date after three |
| 5 "Signed out" without the PC | gone: silent, refused and lost answers say so; see finding 4 |
| 6 "did not confirm the unlock" on an open PC | gone |
| 7 sentence of the notifications | gone |
| 8 "Unlock" offered while its request travels | gone (never offered in 2.3 s); see finding 1 for its price |
| 9 "Arm the alarm" with an unknown alarm | gone |
| 10 weight | finding 6 |

### Findings of the earlier reviews

Still gone, replayed for the most part at this fingerprint: rights drawn at each reading, alarm known with the state, "Ask again", nothing opened under a hidden page (app, sign-in screen, pairing link and tour in a background tab), a browser without `EventSource`, pauses of the tries, a slow passkey under a hidden page (52 s), a check while the PC is silent, late and overtaken answers, clock of the PC set back, position after the page was left, lock buttons, pairing link of a signed-in phone, full-screen camera, animation that throws. Finding 9 of the first review waits for the owner ("Added" row).

## 5. Final Verdict

**VERDICT: APPROVED**

No CRITICAL and no MAJOR finding. Findings 1 to 3 are worth a short correction, in this part or in the next one. Not covered: a real iPhone or Android phone, WebKit and Chromium, a real passkey, a real screen reader, the real service, a run of the Playwright bench, the full workspace gate, and the prototype file line by line.
