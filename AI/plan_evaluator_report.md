# Plan Evaluation Report (PR 2: lock-screen sign, second pass)
- **Date**: 2026-12-23
- **Issue**: Lost mode v2, PR 2: the lock-screen sign (GitHub #908, owner decision 4 of 2026-12-23; GitHub-only, no backlog id)
- **Branch**: `feat/lost-mode-lock-screen-sign`, rebased onto `origin/main` `d4f63d89` (PR #910 merged)
- **Spec evaluated**: `AI/architect_spec_lost_mode_v2.md` section 8 and its "Revision 1 (plan evaluation of PR 2)"; test plan LMS1-LMS10
- **Evidence**: the working tree (`git diff HEAD`, the untracked walkthrough 474), read against the revision. Nothing was built or run here. The caller reports green per-crate tests and clippy for protocol, presence-core, lockstatus and lock-widget, green daemon lost-mode tests, and only the 124 known shell-harness failures in the invariants.
- **PR 1 (for the record)**: sections 0-5 and 7 (LMV1-LMV16) were APPROVED on the second pass of 2026-12-23 and merged as PR #910.

## 0. Pass 1 summary
Pass 1 of PR 2 returned REVISION_REQUIRED. Finding 1 was MAJOR: with a contact line, the widget's sign overlapped the widget box, so partial repaints erased its first line. Findings 2-8 were MINOR: font coverage, contact allow-list, quota test, Pango markup, the blink on a transient failure, full-surface damage at strobe rate, and traceability.

## 1. Resolution of pass-1 findings (verified in code)

| # | Revision answer | Code evidence | Status |
|---|---|---|---|
| 1 MAJOR | Text moved to the top | `lost_sign::text_rect`: `y = 3 * frame_px`, full width inside the side bands, height `lines * (GLYPH_H + 3) * scale`. The widget box sits around 78 % of the height, so they are far apart. `paint_lost_sign` clips the text to `text_rect`. The partial path only repaints `layout.widget`, which no longer meets the sign. `test_lms8_text_never_meets_the_widget_box`: 8 sizes (800×600 to 3840×2160, plus portrait 1080×1920), 1 and 2 lines, empty intersection, and every `sign_rects` rectangle inside the surface | RESOLVED |
| 2 MINOR | ASCII font | `font.rs` gains the ASCII letters and `. , @ - / ( ) ' ! ?`; `#` stays `None` (LKA10 and LMS8 still pin it). `test_lms8_usual_contact_lines_draw` draws three usual contacts in full, the docs example among them | RESOLVED |
| 3 MINOR | Allow-list | `lost_mode_contact_char_is_allowed`: printable ASCII minus `< > &`; Latin-1 `A1..=AC`, `AE..=FF` (so no NBSP or soft hyphen); Latin Extended-A/B; Greek with the unassigned code points carved out (`0378..=0385`, `0387`, `038B`, `038D`, `03A2`); Cyrillic `0400..=045F`; dashes, quotes, bullet, ellipsis, currency signs. Nothing combining, nothing Cf, no private use. LMS2 now refuses a tag character, CGJ, VS16, U+0301, U+3164, U+E000, `<b>`, `&amp;` and U+00AD, and accepts Greek with curly quotes | RESOLVED |
| 4 MINOR | Quota test | `test_lms6_burst_is_rate_limited`: 12 requests from one UID; at least one is `ProtocolError`/`RateLimited`, sent as a plain `Response`. Sharing with `LockState` is still only pinned statically (LMS9 checks for `lock_state_limiter` and `check_and_record`) | RESOLVED (note N1) |
| 5 MINOR | Pango | `< > &` are refused by the allow-list; `Docs/LOCKSCREEN_WIDGET.md` §16.4 (line ~1502) explains why | RESOLVED |
| 6 MINOR | Hysteresis | `wayland.rs` `spawn_sign_poller`: `SIGN_FAILURES_TO_HIDE = 3`. A failed poll keeps what is shown; only an explicit answer or 3 failures in a row change it. The start state is hidden (`sent = None`, so nothing is shown before the first success). The docs note that QML `triggeredOnStart` refreshes the sign when the screen locks | RESOLVED (note N2) |
| 7 MINOR | Damage | On partial repaints with the vignette, `sign_rects` (4 bands plus the text block) is damaged instead of the whole surface | RESOLVED |
| 8 MINOR | Traceability | `AI/VERIFICATION_MATRIX.md` LMS1-LMS10 (10 rows, ✅). Walkthrough `474_lost_mode_lock_screen_sign.md` exists. `AI/DECISIONS.md` and `Docs/PRESENCE_CORE_CRATE.md` are amended. IPC §20 cites "LMS1-LMS7" for the protocol, daemon and lockstatus evidence files it lists, which is accurate for that section | RESOLVED |

## 2. Facts re-verified
| Fact | Actual | Match |
|---|---|---|
| BL7 `crates/daemon/src` | 19,432 lines (limit 20,000); the revision added nothing to the daemon `src/` beyond config | Yes |
| Wire disjointness, discreet default, read-only order, fail-off client | Unchanged since pass 1 (see the pass-1 analysis: marker 0xCD first byte, `answer` returns `(false, "")`, step 6d0 after `SO_PEERCRED` and before `authorize_auth`, `catch_unwind` with exit 0) | Yes |
| No existing test edited | The edited test files are the new LMS files and the two `mod` lines only | Yes |

## 3. Pillar re-check
- **Architecture**: unchanged and PASS. The revision adds no new I/O path; the widget hysteresis lives in its own thread.
- **Deadline**: PAM is untouched. Each sign exchange is still bounded at 250 ms. PASS.
- **Fail-closed / fail-off**: the hysteresis can keep a shown sign for at most about 6 s after the daemon goes away. That is a display, never a decision, and it errs on the visible side. PASS.
- **Confidentiality**: the allow-list closes the invisible-character and markup gaps. PASS.
- **Test power**: a layout regression that moved the text back into the widget box would fail `test_lms8_text_never_meets_the_widget_box`. Re-allowing `<` or a Cf character would fail LMS2. Dropping a glyph would fail `test_lms8_usual_contact_lines_draw`. PASS.

## 4. Findings (non-blocking notes)
- **N1 [MINOR]** `test_lms6_burst_is_rate_limited` proves the sign is rate-limited, but not that the limit is the one shared with `LockState`. Only the LMS9 string pin covers sharing. An optional follow-up would add one `LockState` request after the burst and expect it to be refused.
- **N2 [MINOR]** The QML snippet still blanks the sign on one failed poll (`--lost-mode` prints nothing on failure, by design). The widget has hysteresis; quickshell relies on the daemon being reliable within its quota, as documented. This is accepted as the owner-visible cost of a byte-identical "hidden or failed" CLI output.

## 5. Verdict
The MAJOR finding is resolved and has a geometry test that can fail. Every MINOR finding is resolved or reduced to a note. The plan and the code meet owner decision 4 and the #908 acceptance line: a read-only channel without privilege, the steady frame and text in the reference widget and in `Docs/LOCKSCREEN_WIDGET.md`, the discreet default tested on the signal, and an invariant on the docs snippet.

VALIDATION_VERDICT: APPROVED
