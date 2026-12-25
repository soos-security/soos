# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/setup-pixel-logo`
- **Base (merge-base)**: `309fc5b8`
- **Reviewed-Diff-Fingerprint**: `11c46a55c93e8c5a1a046675e78245e47dce5e2a7bb9358af874511404353758`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/483_setup_slats_and_padlock.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `scripts/setup_logo.awk` (removed), `scripts/setup_slats.awk` (new), `setup.sh`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

**Re-review (same day, commit `954cf569`)**: the change since the first review (`50595707`) was read line by line and
tried again: `read_key`, `drop_keys`, `load_art`, `widen`, the mood of the padlock, two tests and four documents. Of the 8 findings,
7 are resolved and one MINOR (4, cosmetic) is accepted and written in the limits of walkthrough 483. The change adds no
new defect; one suggestion on a sentence of the walkthrough is new. Sections 2 and 3 hold for the new version, with the additions marked "Re-review".

GitHub #952 gives `./setup.sh` a new look: a band of slats with a pixel logo, an opening played by awk,
a progress line under the running step, and a small padlock. Keys are now read only once they are there.
The engine, the exposure helper and every privileged step are unchanged.

The screen was driven in a pseudo-terminal against a stub PC (no real `sudo`, engine or service), and its
output was replayed in a small terminal emulator that reports writes outside the window and padlock cells
over text. No CRITICAL or MAJOR defect was found, in the first version or in this one.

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

### PAM Concurrency & Deadlines

- `crates/pam` is not touched. PASS

### Panic Safety & Fail-Closed

- End of the terminal: `read -t 0` reports it as ready, the read fails, exit 129; no spin, in the opening or at a question. PASS
- The terminal settings were the same after every exit tried. PASS
- C10: at a login at risk the mood is empty, so no padlock; the warning is still shown in a small window (SSC26, SSC33, SSC35). PASS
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
4. **[MINOR] ACCEPTED** `setup.sh` (`get_password`): the text that `sudo` shows once to a new user runs over the padlock. Cosmetic; in the
   limits of walkthrough 483.
5. **[SUGGESTION] RESOLVED** the mood after "Skip".
6. **[SUGGESTION] RESOLVED** SSC16 and the header of the tests go up to SSC37.
7. **[SUGGESTION] RESOLVED** the ADR, the spec and the walkthrough name the unmerged branch `feat/gnome-lock-designs`.
8. **[SUGGESTION] RESOLVED** `LINES` is now `PAGE_LINES`; the time of GNU awk is written.

New:

9. **[SUGGESTION]** `AI/walkthroughs/483_setup_slats_and_padlock.md`, section 7: "in the smallest window" is not exact. It was seen at 24 x 80, the
   usual size of a new terminal, not only at 20 x 60.

Not checked: bash 5.0 and 5.1; a real `sudo`, `doas`, installation, Tailscale or phone.

## 5. Final Verdict

No CRITICAL or MAJOR finding.

**VERDICT: APPROVED**
