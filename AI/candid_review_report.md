# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/remote-interface-rework`
- **Base (merge-base)**: `309fc5b8`
- **Reviewed-Diff-Fingerprint**: `4565997aae197ae062629711b1ba3d0c86399d856f5b80648145340c1be70b38`
- **Audited Files**: this round, the 7 files of `d04a4fb1`, all of them among those of the round before; the seventh round, in depth, the 23 files of `9b740f31`: `crates/companion-http/{src/http.rs,tests/http_tests.rs}`, `crates/remote/assets/{app.js,style.css,geist-6db7e691.woff2}`, `crates/remote/src/{assets.rs,routes.rs}`, `crates/remote/tests/it/scene_asset_tests.rs`, `scripts/build_fonts.py`, `LICENSES/Geist-OFL.txt`, `tests/browser/specs/cards.spec.mjs`, `tests/fixtures/{mod.rs,tests/readme_fixture_tests.rs}`, `tests/invariants/src/{remote_brand_contract,remote_cross_browser_contract,remote_motion_contract}.rs`, `Docs/REMOTE_COMPANION.md`, `AI/{ARCHITECTURE,BACKLOG,DECISIONS,VERIFICATION_MATRIX,architect_spec_phone_interface}.md`, `AI/walkthroughs/482_phone_interface.md`. Earlier rounds: the rest of the branch (`crates/remote/assets/{index.html,app.js,scene.js,style.css,sw.js}`, `crates/remote/src`, `crates/remote/tests/it`, `tests/invariants/src`, `tests/fixtures`, `tests/browser`, the documents; `Docs/prototypes/phone_app_prototype.html` scanned, not read line by line).

---

## 1. Executive Summary

Eighth review of the branch, at `d04a4fb1`. Rounds one to six covered the diff up to `ce5d4854`. The seventh read `9b740f31`, which serves the font Geist to the phone page, in depth. This one read `d04a4fb1`, the answer to its findings: seven files, of which one value of the style sheet, one more check, and texts. The older code was not read again.

The font is the only answer that a browser may keep, the policy header did not change, nothing else lost `no-store`, a visitor without a session learns nothing new, and the page works the same when the file is refused or late. Findings 1 to 7 of the seventh review are gone. No CRITICAL, MAJOR or MINOR finding is left; two NIT remain besides those of older code. Hence APPROVED.

## 2. Test Changes

- `ASSET_FILES` (RMC-S54, RMO-S12), `ASSET_NAMES` (RAC8) and the count of RXB-S8: 12 to 13 files, still exact lists. Section 12 of the specification names this change.
- `@font-face` and `url(` (RMC-S49, RXB-S8): from "never" to one rule, compared word for word and taken out once. A second `@font-face`, a second `url(`, another `font-display` or the font named in `:root` still fail (each was tried).
- `css_rules` of two contracts and RXB-S7 take the same rule out before they read the others. Every other rule is read as before.
- RMC-S54 gains: one font, its size, its hash, no name of it in `index.html`, one line in `app.js`, the licence file.
- New: `test_the_font_is_the_only_answer_that_is_kept`, `test_the_font_is_served_and_is_the_only_file_that_is_kept`, and one browser test. No `#[ignore]`, no skipped test, no wider tolerance.
- Nothing was found that the old tests refused and the new ones accept, beyond the one font.
- `d04a4fb1` only adds to RMC-S54: `--font` may be set in `:root` and `.geist` and nowhere else. The other test lines that it changes are comments and messages.
- Mutations, in a separate copy of the code at `9b740f31`: ten of eleven were caught (cache on every status, on the style sheet or on the icon; an extra header line; `font-display: block`; the font in `:root`; two rules; a second address; a font loaded by `scene.js`; one more byte in the file). The eleventh, another `--font` in some other rule, was played again at `d04a4fb1` and now fails.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Cache.** `replacen` changes the first `no-store` of the head, before the extra headers are added. Status text and content type are fixed texts that cannot hold that word, so only the cache line can change. `HEAD` goes through the same function. Refusals (`503`, `404`, `405`, `421`) are JSON with `no-store`. The event stream and the camera stream have their own heads, which do not pass there. PASS.
- **Page without the font.** Played in a private headless Firefox against a mock of the routes, at 390 and 320 px and with large text, with the font served, refused with `503` and three seconds late: same state, no script error, nothing wider than the screen. The font is asked for after `app.js`, so after the question on the session. PASS. The words of the bar, which touched each other at 320 px with large text, now fit in their buttons at 320 and 390 px at every size that was tried (15 px at most).
- **iPhone.** The rule that follows the text size of the system sets `font` on `html`; the body takes its family from `--font`, which `.geist` replaces. By reading, both work together. Not seen on an iPhone.

### PAM Concurrency & Deadlines

Not touched by the diff.

### Panic Safety & Fail-Closed

No new `unwrap`, `expect` or indexing in production code. A font that never comes leaves the font of the phone.

### Test Integrity & Anti-Weakening

See section 2. At `d04a4fb1`, this review ran the `remote_` contracts of `soos-invariants`: 313 passed, 0 failed; the author reports 1,767 passed for the whole crate and a clean clippy. The full gate was run on the commit before, `9b740f31`: `fmt` and `clippy` pass; 8,366 tests pass and one fails, `test_camera_device_path_uses_stable_by_id` (`crates/enrollment-cli/tests/model_id_tests.rs:73`). It asks the real cameras of the machine and got `/dev/video2`, which has no link in `/dev/v4l/by-id` there. The branch changes neither `enrollment-cli` nor `camera-v4l`. It was not run on `main` for comparison.

### Memory, Bounds & Secrets

- A visitor of the Funnel without a session gets the font as he gets `app.js`: same file for everybody, no cookie, same limits of connections (two at once for one visitor). The slot is given back once the 20 kB are written.
- `private` keeps the file out of shared caches. The one thing kept on the phone is a public font.

### Supply Chain & Automation

- `scripts/build_fonts.py` with fontTools 4.69.1 and brotli 1.2.1 gives the same 19,744 bytes, again at `d04a4fb1`, SHA-256 `6db7e6911c3f...`. It refuses a source file with another hash. No build or installation runs it.
- In the file: 340 characters, every character written in the four files of the page is there; weights 400 to 600; all digits of one width at 400, 500 and 600; copyright and licence records kept.
- `LICENSES/Geist-OFL.txt` is the file that came with the sources, byte for byte. No reserved font name.
- The author reports that the sources were downloaded at the tag v1.10.0 and that their git blob hashes are those of the repository at that tag. This review did not check it on GitHub. The file calls itself version 1.800.

### English-Only Policy

Respected.

## 4. Detailed Findings & Action Items

### NIT

1. **[NIT]** The first load weighs 259,889 bytes for a budget of 260,000. Ten comments of the style sheet were removed or cut to make room; one told where the palette comes from (`crates/gui/src/theme.rs`). More room, or a count without comments, is a decision for the owner.
2. **[NIT]** `scripts/build_fonts.py:10` — The new line sends two files to `crates/gui/fonts/`, a folder that comes with the desktop branch (#920) and does not exist here. Both branches add this script: when the first one is merged, the other must take the same text, or git reports a conflict on the whole file.

### Findings of the seventh review

| Seventh review | Now |
|---|---|
| 1 PHI13 "Verified" before the browser test ran | gone: the row says that this test is to be read in the next run |
| 2 four rows of the matrix with twelve files or `no-store` everywhere | gone |
| 3 sentences of the specification on the font | gone: they say what the code and the tests do |
| 4 old words in comments, messages and the walkthrough | gone |
| 5 name of the built file | gone: written in the header of the script |
| 6 words of the bar that touch at 320 px | gone, measured |
| 7 `--font` in some other rule | gone, refused by RMC-S54 |
| 8 weight of the first load | finding 1 |

### Findings of the earlier reviews

The NIT 1 to 4 of the sixth review concern code that did not change (`followCamera`, `unlockFailed`, the line after a lost sign-out, a sign-out without an answer): they stay, not replayed here. NIT 5 (runs named by their date only) stays. NIT 6 is finding 1. The "Added" row of section 12 is written as approved by the owner on 2026-12-26; this review cannot check that.

## 5. Final Verdict

**VERDICT: APPROVED**

No CRITICAL, MAJOR or MINOR finding. Not covered: the full gate on `d04a4fb1`, a real iPhone or Android phone, Chromium and WebKit, a run of the browser bench on this commit, the real service behind a real Funnel, and the origin of the font sources on GitHub.
