# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/setup-pixel-logo`
- **Base (merge-base)**: `03e0d7c8` (`main` merged in the branch by `456e6f72`; earlier reviews were against `58ce053b` and `309fc5b8`)
- **Reviewed-Diff-Fingerprint**: `76d0c3cc9ca5a41fe9ff1a0a2ecc98349acdf2279224488f08091de7d0839fd9`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/483_setup_slats_and_padlock.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `scripts/setup_logo.awk` (removed), `scripts/setup_slats.awk` (new), `setup.sh`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

**Ninth review (same day, commit `9cefc769`, then the merge `456e6f72` of `main`)**: while `sudo` or `doas` asks, what it writes now scrolls in a region between the band and the padlock. This resolves
finding 4, the last one open. The merge brings only `main`'s own files; no conflict marker. One MINOR, cosmetic finding (22), on a Linux console only, resolved since by two
lines of `setup.sh` read and tried in the working tree. No finding is open.

**Eighth review (same day, commit `d4fa053a` on top of `4fe775bb`)**: the padlock keeps its size and scenes and gets a shape of its own: blue, white eyes, pink keyhole and shackle, hops
instead of legs (choice of drawing not debated). It moves by whole cells, which resolves finding 20 at its cause. No CRITICAL, MAJOR or new MINOR finding; one suggestion (21), resolved since by two
changes of wording, read in the working tree; they agree with what was measured. Still open: 4 (MINOR, cosmetic, accepted).

**Seventh review (same day, two lines of `setup.sh` in the working tree on top of `130a4ef3`)**: findings 18 and 19 are resolved. Tried with the functions alone: 28000 steps awake at a question
and on the progress line give no drawing of its sleep, it still blinks when it stands and still sleeps after 30 s; a walk cut by Enter is no longer finished on the problem page (0 of 300, 99
before). 43 `ssc` tests passed. One new suggestion (20). Still open: 4 (MINOR, cosmetic, accepted) and 20.

**Sixth review (same day, commit `130a4ef3` on top of the merge `cb626cb8`)**: the padlock is smaller (5 x 3 cells) and plays short scenes (owner decision, not debated). The merge of `main` changes
none of the 9 files of this branch beyond `main`'s own lines, and has no conflict marker. For a person who runs the setup no defect above MINOR was found: no text covered, no
leftover, nothing outside the window, no error of bash. New: one MINOR, cosmetic finding (18) and one suggestion (19). Finding 9 is resolved; still open: 4 (MINOR, cosmetic, accepted).

**Fifth review (same day, commit `784532b4`, now `0d350d3d`, which replaces `25107645`)**: the two MINOR findings and the two suggestions of the fourth review (14 to 17) are resolved, and the
corrections add no new defect. Still open on the branch: 4 (MINOR, cosmetic, accepted, in the limits of the walkthrough) and 9 (SUGGESTION, one sentence of the walkthrough).

**Fourth review (same day, commit `25107645`, which replaces `fc42f877`)**: the four findings of the third review (10 to 13) are resolved, the random test included. The
rest of the change was tried: the painter that waits with `read -t`, the shorter `draw_bar`, `track` after a step, `Drop for Screen`. Two MINOR findings (14, 15), each in a rare
case, and two suggestions, all resolved since. No CRITICAL or MAJOR finding is open.

**Third review (same day, commit `fc42f877` on top of `b331efb9`)**: the padlock now runs after the progress line and lives right
below the page of a question (owner decision, not debated). For a person who runs the setup, no defect above MINOR was found: no text covered, no leftover,
nothing outside the window, no error of bash, in every size and storm of sizes tried. But the changed test SSC35 waits for a random walk and
**failed in 7 of 15 runs** here, the first plain run of the `ssc` tests included. CI would have failed about one time in three. That MAJOR finding is now resolved.
The points marked "Third review" are new; the rest was found on the earlier versions and is not touched by this commit.

**Re-review (same day, commit `954cf569`)**: the change since the first review (`50595707`) was read line by line and
tried again: `read_key`, `drop_keys`, `load_art`, `widen`, the mood of the padlock, two tests and four documents. Of the 8 findings,
7 are resolved and one MINOR (4, cosmetic) is accepted and written in the limits of walkthrough 483. The change adds no
new defect; one suggestion on a sentence of the walkthrough is new. Sections 2 and 3 hold for the new version, with the additions marked "Re-review".

GitHub #952 gives `./setup.sh` a new look: a band of slats with a pixel logo, an opening played by awk,
a progress line under the running step, and a small padlock. Keys are now read only once they are there.
The engine, the exposure helper and every privileged step are unchanged.

The screen was driven in a pseudo-terminal against a stub PC (no real `sudo`, engine or service), and its
output was replayed in a small terminal emulator that reports writes outside the window and padlock cells
over text. No CRITICAL or MAJOR defect was found in the first two versions.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test file touched: `tests/invariants/src/setup_screen_contract.rs` only. No fixture and no inline `mod tests` changed.
- Removed assertions: 12, all in `test_ssc34_the_logo_is_the_one_of_the_app` (contours of the app, slanted
  characters, three logo sizes). The owner replaced that design; the ADR of 2026-12-26 item (2) and the matrix row SSC34
  record the migration. It becomes `test_ssc34_the_band_is_made_of_slats`.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Harness: `screen_harness` copies the new awk file instead of the old one. `Screen::answer` waits up to 5 s for the line
  that names the keys before it sends Enter or Down. It removes no assertion: keys typed before a question are dropped on
  purpose, so the earlier key was a race of the test.
- SSC1 is stricter: `-rsn1 -t` is banned.
- New: SSC35, SSC36, SSC37.
- Re-review: no assertion removed. SSC16 now checks the rows up to SSC37, SSC34 removes the drawing while the screen is open,
  and SSC36 sends a NUL byte after its key. The last two describe the exact failures reproduced on the first version.
- Third review: SSC35 is rewritten with the owner's new design (place right below the page instead of the last rows). It keeps every older
  condition: one cell at a time, inside the window, still at the password, absent without room, in plain text and at a login at risk; the last
  two are now stricter. SSC16 goes up to SSC38. SSC38 is new. Contract migration recorded in the ADR and the walkthrough: no weakening.
- Fifth review: the assertions of `test_ssc37_the_progress_is_under_its_step` are the same, now run for two locales (the diff shows them as removed and added because of the
  indentation). New: `test_ssc37_a_strange_byte_does_not_hide_the_step`. Both describe failures reproduced on `25107645`.
- Sixth review: one assertion changed, in SSC38: the padlock must be in the four rows above the line instead of five, which is stricter; its jump is looked for one row higher than its new
  height. New conditions: it comes out of the ground from its lowest row (SSC35) and stands three rows high at the end of the build (SSC38). `padlock()` also counts the second pink, the
  shackle, so it sees more. No weakening. For the whole branch the removed assertions are still the 12 of the old SSC34.
- Eighth review, SSC38: the condition "three rows high at 100 of 100", added by the commit before, is removed. It was true only of a walk on legs: a hop now rises one row on purpose. The conditions that
  protect a person stay: inside the four free rows, inside the window, one cell at a time, never back, to the end of the line. The jump at the end of a step is now found by its shut eyes one row higher
  than those of a blink, which a hop cannot give (it does not blink) and sleep cannot reach in this test (30 s without a change). As exact as before, so no weakening.
- Ninth review: SSC35 gains two conditions (the region ends above the padlock, and is removed after the password). Nothing removed.

## 3. Deep Reasoning Audit

### Logic & Architecture

- awk programs: mawk 1.3.4, busybox and GNU awk 5.4.2 (also `--posix`) print the same bytes, for the band and for the
  opening, at 24x80, 31x131, 48x160 and 100x301 with the colour depths tried. Short input is accepted. PASS
- Window sizes 19x59 to 200x80 and 100x300, odd widths included: no cursor position outside the window. PASS
- No `awk` in `PATH`: one-line band, no opening, setup ends with 0. PASS. The drawing removed during a run: the page comes back with a one-line band. PASS (re-review)
- Opening ended by a key at 12 random moments, by Enter, by two new sizes, by Ctrl-C (130), SIGTERM (143) and by the
  end of the terminal (129): the page is complete, no message of bash appears, no process is left. PASS
- Whole run with window changes at the password, during the progress and on the last page, and a run that ends on a
  problem page: padlock cells over text: 0. The body has no ghost, as its outer columns are blank whenever it moves. PASS
- `draw_bar`: count of 0, no count, a count that restarts, no colours read by awk: no division by 0, indexes stay in
  0..33, and `:-` covers an empty array. PASS
- bash 5.2 and 5.3: same result. bash 5.0 and 5.1 were read for, not run.
- `widen` while the sign-in link is written: finding 3 of the first version, resolved.
- Re-review, callers of `read_key`: a question (arrows, Enter, NUL), the page "Make this window taller" (NUL, `q`, a new size), the
  pairing code (NUL, a new size, which gives one new code, then `s`) and the sign-in page through three sizes: right each time. PASS

- Third review, whole runs at 24x80, 20x60, 21x61, 25x81, 40x156 and 60x200, one run through 14 window sizes (too small ones included), one failed run through three
  sizes: every padlock cell was compared with what was there before (blank cells too) and the screen was searched for older padlock cells after each
  drawing. Text covered: 0. Leftovers: 0. Outside the window: 0. Messages of bash: 0. PASS
- Third review, rows of the progress page: 16 rows from `TOP`, so the last is 18 of 20, and 23 of 24. PASS
- Third review, password page at 20x60, 22x80 and 24x80 with three wrong tries: `sudo` ends above the padlock. PASS
- Third review, sleep after 30 s, then a key: it wakes, no `z` stays. PASS
- Third review, `set -euo pipefail`: `LOCK_ROW` is set before `escort` and both are skipped in plain text; `LOCK_GOAL` and `LOCK_X` are bounded in `live` before any use as a
  place; no arithmetic is the last command of a function. PASS

- Fourth review, `draw_bar` against `fc42f877`: 26694 lines compared cell by cell and colour by colour (each head of the light, the count from 0 to 1010 per mille, widths 56, 57, 76, 152,
  with and without the colours of awk, true colour, `NO_COLOR` and ASCII): no difference in a locale that exists. In one that does not: FINDING 15.
- Fourth review, `stroll` alone, 60000 steps at 60, 61 and 80 columns: each walk has 4 to 15 cells, the padlock stays between 0 and the last cell and reaches both. PASS
- Fourth review, the painter: after a SIGKILL of the parent it is gone within 2 s; TERM ends it (each page after a step comes without delay); nothing is ever written to `NAP`, so it cannot return early;
  a new size in the wait is followed. Whole runs through four sizes from 24x80 and 20x60, with bash 5.2 and with bash 5.3 and GNU awk: text covered 0, leftovers 0, outside 0, messages of bash 0. PASS
- Fourth review, `track` after a step: the four tags and `Building [...]` all have a bracket. PASS, but for `grep` on bytes that are not text: FINDING 14.

- Fifth review, `find_reason` with and without the filter: 400 logs made at random from 23 kinds of lines (tags without text, indented, in the middle of a line, after a carriage return, with bytes
  that are not UTF-8, with `\\`, `*` and `$(id)`), for its four callers and in three locales: 4800 cases, no difference. One improvement: a last line without its end is now read. PASS
- Fifth review, `draw_bar` against `25107645`: 26694 lines, no difference; 73 characters and valid UTF-8 with a locale that is not installed. A whole run through four sizes: text covered 0,
  leftovers 0, outside 0. PASS

- Sixth review, whole runs at 24x80, 20x60, 23x61 and 60x200, one through 14 window sizes, one failed run, one minute at a question (it nods off, sleeps, wakes on a key), and one with bash 5.3 and
  GNU awk: text covered 0, leftovers 0 (its `z` included), messages of bash 0, nothing outside the window apart from the instant of a new size. PASS
- Sixth review, `draw_lock`: every drawing named in `setup.sh`, also with its eyes shut, at three places (180 drawings): always 8 half rows of 16 half cells. But a blink while it sits: FINDING 18.
- Sixth review, `act`, `go`, `resting`, `live` under `set -euo pipefail`: empty scenes, a scene cut by a key, by a new step or by the password, a goal outside the page: bounded, no unset variable. PASS

- Eighth review, `stroll`, `escort` and `live` run alone at 56 and 76 columns through all moods, walks cut by a key, a problem page, the password and a jump, both kinds of line, naps and sleep: 33 different
  drawings are reached (blinks and hops included). None has a cell with three colours, each is 8 half rows of 16 half cells, a step moves one cell at most, no walk on a problem page. PASS
- Eighth review, a window that shrinks from 80 to 60 columns at a random moment of a hop, 400 times: always inside. Whole runs at 24x80 and 20x60, one through 14 sizes with two in the middle of
  its way, one with 256 colours (no true colour written): text covered 0, leftovers 0, messages of bash 0. PASS

- Ninth review, seen in the engine of GNOME Terminal (VTE, off screen) with a stub `sudo`: three wrong passwords at 80x24 and 60x20, with and without the lecture. The padlock keeps its rows, each "Sorry, try
  again." and each field stand in their place, the lecture is readable (its first lines leave at 60x20), "3 incorrect password attempts" is seen, and the next page is drawn whole. PASS
- Ninth review, a new size while `sudo` waits (100x30, then 62x21), too small a window (50x15) then back to 80x24: the region follows and the field is in its place. Ctrl-C there: the terminal is given back,
  the message stands on the first row of the normal screen. PASS
- Ninth review, the region exists exactly when the padlock is drawn (`ROWS - ROW >= 8` is the "four free rows" of `stroll 5`), and ends one row above its box. None in plain text. PASS

### PAM Concurrency & Deadlines

- `crates/pam` is not touched. PASS

### Panic Safety & Fail-Closed

- End of the terminal: `read -t 0` reports it as ready, the read fails, exit 129; no spin, in the opening or at a question. PASS
- The terminal settings were the same after every exit tried. PASS
- C10 (third review too): at a login at risk the mood is empty, so no padlock; the warning is still shown in a small window (SSC26, SSC33, SSC35). PASS
- No key answers a question that is not shown: keys typed in the opening are dropped after the page is drawn. PASS
- Re-review, `read -rsn1 -d ''` alone in a pseudo-terminal, bash 5.2 and 5.3, same result: Enter as `\r` and `\n`, and as `\r` without `icrnl`;
  both forms of the arrows, also in one write; a lone Escape, then a letter; NUL alone, five in a row, before Enter, after Escape;
  backslash, `*`, tab, Ctrl-D; characters of 2, 3 and 4 bytes. `drop_keys` with 50 NUL bytes and with a mix: ends at once. End of the terminal with SIGHUP
  ignored, idle, after Escape, after NUL and in `drop_keys`: exit 129 within 0.1 s. PASS

### Test Integrity & Anti-Weakening

- `cargo test --locked -p soos-invariants ssc`: 41 passed. Under load, the suite ran on 4 processors with 12 threads (4
  complete runs read) and SSC35 to SSC37 on 2 processors shared with 6 busy loops (3 rounds each): no failure. The time
  limit of SSC36 (1.5 s for an opening of 1.8 s) and the 30 to 37 cells of SSC37 held. PASS
- Re-review: 41 `ssc` tests passed again on the new version. The runs under load were not repeated.
- Third review: SSC35 failed in 7 of 15 runs, with and without load: FINDING 10. SSC38 passed on 4 processors with 8 threads and on 2 processors with 2 and 4
  busy loops, and failed twice out of twice with 6: FINDING 11. The other 40 tests passed in the 3 runs of the group.
- Fourth review: 42 `ssc` tests passed; again twice on 4 processors with 8 threads; SSC35 20 times, 4 at once; SSC35 to SSC38 twice on 2 processors with 6 busy loops: no failure.
- Fourth review, `Drop for Screen`: `finish` keeps the status it read before the drop, and the standard library sends no signal to a child already waited for, so the code is right and no
  other process can be hit. PASS
- Fifth review: 43 `ssc` tests passed; the two SSC37 passed three times on 2 processors with 6 busy loops.
- Sixth review: 43 `ssc` tests passed. SSC35 and SSC38 passed on 2 processors with 6 busy loops, SSC35 also 4 times at once. The wait of SSC35 has a margin: the first walk now comes after about 10 s
  of the 30 allowed. The painter took 0.34 s of processor time in 8 s (0.29 s for `784532b4`), in line with the spec.
- Eighth review: 43 `ssc` tests passed; SSC35 and SSC38 on 2 processors with 6 busy loops, SSC35 also 4 times at once: no failure.
- Ninth review: 43 `ssc` tests passed; SSC35 three times at once on 2 processors.
- SSC36 fails when all slats rise together (it needs an open centre with a closed edge); SSC35 compares counts at places
  where nothing may be drawn. These were judged by reading, not by mutation.

### Memory, Bounds & Secrets

- C1 to C3: the password is still read by `sudo` only; the link and the code still go straight to the terminal. PASS
- C6: log text still passes through `plain_text`, which removes backslashes, before `printf '%b'`. The rows given to the
  opening come from the script only. PASS
- C7: no `eval`; the opening ends by itself, and by any key. PASS
- `NAP` is inherited by children: it is a private pipe where nothing is written. No effect. PASS

### Supply Chain & Automation

- No dependency, workflow or hook change. awk stays optional. PASS

### English-Only Policy

- PASS ("Lames" is the quoted name of the design the owner chose).

## 4. Detailed Findings & Action Items

Findings of the first version:

1. **[MINOR] RESOLVED** `drop_keys` blocked at a NUL key. Now `-d ''` in both readers. The case that failed (Ctrl-Space at 0.2 s, `q` at 4 s) quits at the first `q`.
2. **[MINOR] RESOLVED** `load_art` kept its key after a failed drawing. The case that ended with `ART[0]: unbound variable` now goes on.
3. **[MINOR] RESOLVED** `widen` wrote the whole band beside the sign-in link. It writes only blue again, as before this branch.
4. **[MINOR] RESOLVED in `9cefc769`** `setup.sh` (`get_password`): the text that `sudo` shows once to a new user runs over the padlock. Cosmetic; in the
   limits of walkthrough 483.
5. **[SUGGESTION] RESOLVED** the mood after "Skip".
6. **[SUGGESTION] RESOLVED** SSC16 and the header of the tests go up to SSC37.
7. **[SUGGESTION] RESOLVED** the ADR, the spec and the walkthrough name the unmerged branch `feat/gnome-lock-designs`.
8. **[SUGGESTION] RESOLVED** `LINES` is now `PAGE_LINES`; the time of GNU awk is written.

New:

9. **[SUGGESTION] RESOLVED in `130a4ef3`** `AI/walkthroughs/483_setup_slats_and_padlock.md`, section 7: "in the smallest window" is not exact. It was seen at 24 x 80, the
   usual size of a new terminal, not only at 20 x 60.

Third review (commit `fc42f877`), as written then, with the state now:

10. **[MAJOR] RESOLVED (a look and a walk in turn, away from a near edge; SSC35 passed 20 of 20)** `tests/invariants/src/setup_screen_contract.rs:1523` with `setup.sh:399` — "it never walks" after 30 s. An idea comes every 15 to 34 steps, one in three is a
    walk, and from the left edge (`LOCK_X=0`, where it starts) `LOCK_X + RANDOM % 25 - 12` is brought back to 0 thirteen times out of 25. So an idea moves it with a chance of 0.16, and it
    falls asleep after 30 s. Computed: 14 to 16 % of the windows see no step in 30 s, so 26 to 30 % of the runs of the test (it opens two windows) fail. Seen: 7 of 15. The same cause makes it
    stand still for a long time on the welcome page, against the spec ("takes a few steps"). Correction: in the production code, make a walk certain and real, for example a fixed
    turn of ideas where every second or third is a walk of at least 3 cells, away from an edge that is near. Do not only lengthen the wait: it sleeps after 30 s.
11. **[MINOR] RESOLVED (10 s at 100; passed under the load that failed)** `tests/invariants/src/setup_screen_contract.rs:1621,1654` — SSC38 gives 8 s for 63 steps of one cell, so a step may not pass about 125 ms, and the painter
    already sleeps 100. On 2 processors with 6 busy loops it does not reach the end: 2 failures of 2. SSC35 to SSC37 of the earlier version held there. Correction: stay longer at 100
    (8 s), or wait for the end of the line instead of a time.
12. **[MINOR] RESOLVED (measured here in the same conditions, 8 s: `origin/main` 0.19 s, `b331efb9` 0.32 s, `fc42f877` 0.48 s, now 0.24 s)** `AI/architect_spec_setup_single_screen.md:129` and `setup.sh:803` — "2.4 ms with the whole progress page" is the time of the functions alone. The painter process measured
    during a run at 24x80 took 0.83 s of processor time in 8 s with its children, about 11 ms a step and 10 % of a processor; `b331efb9` took 0.54 s, `origin/main` 0.24 s. At a question
    the whole loop takes about 2 ms a step, not 0.6. This runs for the whole build. Correction: write the measured cost of the process, and lower it if it is easy (the 73 colours of the line and the sub-shell of the clock are built again at each step).
13. **[SUGGESTION] RESOLVED** `AI/architect_spec_setup_single_screen.md:125` — "after 30 s without anything new it sleeps": not on a problem page nor on the last page, where the mood comes first in `live`.

Fourth review (commit `25107645`), as written then, with the state now:

14. **[MINOR] RESOLVED in `784532b4`** `setup.sh:866` (`work`) — `grep -F '['` takes a log with a byte that is not text for a binary file. Reproduced with bash and GNU grep 3.11 on a stub engine: with a byte that is not UTF-8,
    `grep: (standard input): binary file matches` is written on the screen until the next page; with a NUL byte no line comes out either, so a failed install is named "Check this PC: this step did
    not finish" instead of "Install soos". `fc42f877` did neither. Correction: `grep -aF '['`.
15. **[MINOR] RESOLVED in `784532b4`** `setup.sh:745-764` (`draw_bar`) — the line is cut from strings with `${full:0:i}`. With `LANG` set to a UTF-8 locale that this PC has not generated, bash counts bytes, so characters are cut in
    the middle. Reproduced with `LANG=xx_XX.UTF-8`: 83 characters instead of 73 and bytes that are not UTF-8 in each picture, for the whole build; `fc42f877` drew 73. A new PC can be in that state. Cosmetic.
    Correction: cut strings of spaces, then replace the spaces with `FULL` or `EMPTY`.
16. **[SUGGESTION] RESOLVED in `784532b4`** `setup.sh` (`find_reason`) — after a failure it still reads the whole log line by line in bash, which `work` no longer does for its cost. The same filter would do.
17. **[SUGGESTION] RESOLVED in `784532b4`** `AI/architect_spec_setup_single_screen.md`, "2 to 4 s between two ideas": it is 15 to 34 steps of about 0.1 s, so 1.5 to 3.5 s.

Sixth review (commit `130a4ef3`):

18. **[MINOR] RESOLVED** `setup.sh:398` with `setup.sh:352` — when it blinks while it sits (`cdd00`, `crd00`, `qdd00`), the drawing becomes `csd00`, the one of its sleep, so a `z` shows for 0.2 s although it is awake. Seen
    in 3 of 4 runs on the last page, about 5 s after it opened, and it can happen while it waits for the count. Cosmetic. Smallest correction: no blink while it sits, `|| [[ "${shape}" == ?b* || "${shape:3:1}" == 0 ]]`.
19. **[SUGGESTION] RESOLVED** `setup.sh` (`attempt`, `MOOD=worry`) against `AI/architect_spec_setup_single_screen.md:129` — "it does not walk there": a walk cut by Enter on an earlier page is finished on the problem page, as
    `LOCK_GOAL` stays (99 of 300 simulated cases). Correction: `LOCK_GOAL="${LOCK_X}"` where the mood is set.

Seventh review:

20. **[SUGGESTION] RESOLVED in `d4fa053a`** `setup.sh:1023` — a walk cut there can leave the padlock on an odd half cell. When it later sits, sleeps, hops or jumps there, up to four cells of its
    shackle need three colours (`cdd00`, `cd=41`, `osu41` measured), and a cell has only two: the shackle loses its corners. Cosmetic, until its next walk or key. `choose` avoids it with `LOCK_X=$((LOCK_X / 2 * 2))`; the same here would do.

Eighth review (commit `d4fa053a`):

21. **[SUGGESTION] RESOLVED** `AI/architect_spec_setup_single_screen.md:133` and walkthrough 483, section 6 — "about 0.2 s of processor time in 8 s (3 %)" was measured with a count that stands still, when the padlock
    mostly waits. In a run whose count moves, four measures gave 0.23 to 0.45 s (`4fe775bb`: 0.40 to 0.51 s). Correction: say that the count stood still, or write 3 to 6 %.

Ninth review (commit `9cefc769`):

22. **[MINOR] RESOLVED (the last message comes after the page again with `TERM=linux`; in colour the region is still removed after Ctrl-C at the password)** `setup.sh:604` (`close_screen`) — `\e[r` also moves the cursor to the first row. A Linux console (`TERM=linux`) whose kernel has no alternate screen then gets the last message ("Setup is not finished",
    the path of the log, or the warning of a login at risk) on top of the page, and the prompt of the shell in the middle of its old text. Before, they came after the page. Reproduced by replaying the output with
    `TERM=linux` in an emulator without that screen; not seen on a real console. Correction: no region is ever set in plain text, so write it only in colour: `((DEPTH == 0)) || out '\030\e[r'` before that line.

Not checked: bash 5.0 and 5.1; busybox awk with this commit; a real `sudo`, `sudo-rs`, `doas`, installation, Tailscale or phone; the look in a real terminal window; no mutation of the new tests.

## 5. Final Verdict

No CRITICAL or MAJOR finding is open.

**VERDICT: APPROVED**
