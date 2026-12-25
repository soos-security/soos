# Candid Review Report

- **Date**: 2026-12-25
- **Target Branch**: `feat/remote-interface-rework`
- **Base (merge-base)**: `309fc5b8`
- **Reviewed-Diff-Fingerprint**: `9dacb7681dfd7e0c8b1ebd396c8b801ebd28e43a88572875219beebf4307fd59`
- **Audited Files**: `crates/remote/assets/{index.html,app.js,scene.js,style.css,sw.js}`, `crates/remote/src/{assets.rs,routes.rs,server.rs}`, `crates/remote/tests/it/**` (changed files), `tests/invariants/src/**` (the changed files), `tests/fixtures/**` and `tests/browser/**` (changed files), `AI/architect_spec_phone_interface.md`, `AI/DECISIONS.md` (new entry), `AI/VERIFICATION_MATRIX.md` (changed rows), `AI/walkthroughs/482_phone_interface.md`, `Docs/REMOTE_COMPANION.md` (sections 2e and 2o), `Docs/UI_MOTION.md` (section 14), `Docs/prototypes/phone_app_prototype.html` (scanned, not read line by line). Compared with `origin/main` and with GitHub issue 921.

---

## 1. Executive Summary

Sixth review of the branch, at `e737d0f6`, one small commit after the approval of `c254266c`. This report covers the whole diff: the first review read all of it at `e3e10268`, each later one read its correction in full. The change was played in a private headless Firefox against a mock of the routes, and the log of the browser bench was read.

The three MINOR findings of the fifth review are gone, from the code and when played, and the change broke nothing that was found. No CRITICAL, MAJOR or MINOR finding is left: the policy header is unchanged, text goes through `textContent`, no protected request was seen to leave before the button of its sheet, and a visitor without a session learns nothing new. Six NIT remain, two of them older than the branch. Hence APPROVED.

The browser bench has now run on the new page, on the commit before this one (`2a511877`): 57 of 58 tests pass in each of the three engines, and the one that failed expected a sentence of the page of before.

## 2. Test Changes

- Contract migrations: no weakened rule, no `#[ignore]`, no skipped or focused test, no wider tolerance. This commit pins the single question of `followCamera`, the sentence of a busy camera and the return of "Unlock".
- `tests/browser/specs/degradation.spec.mjs:150`: one exact sentence replaced by another exact sentence, the one that the three engines reported. The two checks that follow it (button visible, its words) are unchanged; they were not reached in that run. `tests/browser` is in the list that the owner approved (section 12 of the issue).
- `PTR-S3`, `RMC-S55`, `PTR-S10`, `PSQ8` and `PPF3` are named in the "Added" row of section 12, which still waits for the approval of the owner.
- Matrix against the log of the CI run 51835957033: RPW1 to RPW4 are right (sign-in 3, cards 7, tour 4 and movements 3 tests, all passed in the three engines). BRV9, BRV10 and BRV11 are right: each of the 25 tests that they name passed in the three engines. RPW5 is right: 8 of its 9 tests passed, and it waits for the next run.
- Run at this fingerprint: `soos-invariants` with the filters `remote_ android_twa intruder_alarm ui_motion`: 389 passed, 0 failed; `soos-remote` with `phone_interface scene_asset test_rmc_funnel_login auth_state`: 9 passed, 0 failed. The full gate runs separately.

## 3. Deep Reasoning Audit

### Logic & Architecture

`followCamera` never asks twice about the same answer, so one question at most is on its way: 3 questions in 13 s when an answer takes 5 s, one each second when it is quick. The follow goes on after every interruption that was played: Live left while the question is on its way and opened after or before its answer, the PC lost meanwhile with the question answered late or dropped, a question that never ends followed by a loss. A stop just before or just after an answer never shows a busy camera (camera freed at once or after 1.5 s, answers of 0, 0.3 and 0.7 s).

"Unlock" comes back 5 s after an unlock that got no answer. A second one is then asked and sent as usual; the end of the first request does not offer the button again while the second waits for its confirmation, except in finding 2.

### PAM Concurrency & Deadlines

Not touched by the diff.

### Panic Safety & Fail-Closed

No new `unwrap`, `expect` or indexing in `crates/remote/src`. Every finding below is a line that is late or a button that waits; none lets anything through.

### Test Integrity & Anti-Weakening

Nothing was loosened. The bench is advisory: its job is green although a test failed, so its log has to be read again after the next run, as the walkthrough says.

### Memory, Bounds & Secrets

No unbounded rate of requests is left in what this branch adds: the tries have growing pauses, a missed reader is asked once per news of the PC, the camera one question at a time.

### Supply Chain & Automation

No dependency, workflow or unit change.

### English-Only Policy

Respected in every file that was read.

## 4. Detailed Findings & Action Items

### NIT

1. **[NIT]** `crates/remote/assets/app.js:3294` (`followCamera`) — The price of one question at a time: if that one answer never comes while the PC goes on answering the rest, "A camera view is already open on the PC." stays although the camera is free (seen 17 s after it was freed). It ends with the request, with a loss of the PC, or when the page is hidden and shown. Rare, and better than what it replaces.
2. **[NIT]** `crates/remote/assets/app.js:1864` (`unlockFailed`) — When a first unlock hangs and a second one is sent, a late refusal of the first one writes over the second: "The PC is busy, try again", with the button on again, while the second is on its way; the line then stays under "Unlocked" (seen). Nothing leaves without a new passkey. The page of before had the same path.
3. **[NIT]** `crates/remote/assets/app.js:944` with `:2378` — If the PC did end the session but its answer was lost, the sign-in screen still says "this phone may still be signed in. Open the page again to sign out." after the page was opened again and the PC said that nobody is signed in. Kept from the fifth review.
4. **[NIT]** `crates/remote/assets/app.js:2363` (`requestLogout`) — A sign-out that gets neither an answer nor an error shows nothing at all. Kept from the fifth review; the page of before did the same.
5. **[NIT]** `AI/VERIFICATION_MATRIX.md:2354` to `:2358` and the rows BRV9 to BRV11 — "CI run of 2026-12-25" names neither the run nor its commit, which is the one before this code. The number of the run would let a reader find the log.
6. **[NIT]** The first load weighs 259,933 bytes for a budget of 260,000. The budget counts comments, and each correction had to cut some to fit; none that was needed is gone. More room, or a count without comments, is a decision for the owner.

### Findings of the fifth review

| Fifth review | Now |
|---|---|
| 1 "Unlock" off when the answer never comes | gone: back after 5 s with "The PC did not confirm the unlock." |
| 2 "another device" for the page's own unused pass | gone: the sentence is true in every case, in the page and in the spec |
| 3 camera asked each second without an answer | gone: one question at a time |
| 4 sign-out line that outlives its truth | finding 3 |
| 5 sign-out without an answer | finding 4 |
| 6 and 7 weight and comments | finding 6 |

### Findings of the earlier reviews

Still gone. Those of the fourth review and the ways out of a session were replayed at this fingerprint; the others were replayed at `c254266c`, and the code that they concern did not change since. Finding 9 of the first review waits for the owner ("Added" row).

## 5. Final Verdict

**VERDICT: APPROVED**

No CRITICAL, MAJOR or MINOR finding. Not covered: a real iPhone or Android phone, a real passkey, a real screen reader, the real service, a run of the browser bench on this very commit, the full workspace gate, and the prototype file line by line.
