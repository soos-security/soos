# Candid Review Report

- **Date**: 2026-12-14
- **Target Branch**: `feat/lock-eyes-companion` (HEAD `a26e8768`)
- **Base (merge-base)**: `6d691b4e`
- **Reviewed-Diff-Fingerprint**: `8979f062b6f25569d029b078783d7b453e7b05ecca29adec27f164322ec1fd97`
- **Audited Files**: the 82 files of `target/candid_diff.patch`: `crates/lock-eyes/**`,
  `crates/lockstatus/{Cargo.toml,src/args.rs,src/lib.rs,src/main.rs,src/poll.rs,tests/lockstatus_eyes_*.rs}`,
  `crates/gui/{Cargo.toml,src/app.rs,src/app/capture.rs,src/feature_control.rs,src/lib.rs,src/lock_eyes_switch.rs,tests/lock_eyes_switch_tests.rs}`,
  `packaging/quickshell/SoosLockEyes/{LockEyesFeed.qml,LockEyesEyes.qml,core/*.mjs}`,
  `tests/lock-eyes/*.mjs`, `tests/invariants/src/{lib.rs,lock_eyes_contract.rs,lockscreen_adapters_contract.rs,crate_split_contract.rs}`,
  `scripts/{lock_eyes_tests.sh,lock_eyes_qml_check.sh,install.sh,setup.sh,uninstall.sh}`, `save.sh`,
  `.github/workflows/ci.yml`, `nix/package.nix`, `packaging/arch/PKGBUILD`, `packaging/rpm/soos.spec`,
  `Cargo.toml`, `Cargo.lock`, `AGENTS.md`, `AI/{ARCHITECTURE,BACKLOG,DECISIONS,VERIFICATION_MATRIX}.md`,
  `AI/architect_spec_lock_eyes.md`, `AI/auditor_constraints_lock_eyes_a.md`,
  `AI/walkthroughs/423_lock_eyes_band.md`, `Docs/{LOCKSCREEN_WIDGET,LOCK_EYES_CRATE,GUI_APPLICATION,README}.md`,
  `.agents/skills/dev-workflow/references/project-facts.md`.

## 1. Executive Summary

PR A of GitHub #840 adds the opt-in quickshell lock-screen eyes band. The Rust parts are sound:
`soos-lock-eyes` reads the setting through one `O_NOFOLLOW | O_NONBLOCK` descriptor with `fstat`
checks and a bounded `take`, and writes it through the `soos-companion-state` lock and atomic
write. `soos-lockstatus --watch --eyes` is additive: plain `--watch` is unchanged and the daemon is
not polled while the setting is off. The GUI switch uses fixed strings and runs off the UI thread.
The JS core is bounded and deterministic, and the QML has no focus, key, network or sound paths.

One MAJOR defect blocks approval. The QML never mirrors the core's watchdog fault. After ten slow
frames the band stays visible and frozen, and every input recomputes and repaints a full frame on
the locker's GUI thread: each keystroke hook, feed change and pointer move. This is exactly the
slow-machine case the watchdog exists for. It breaks spec §3.5 and constraint C23, and
`Docs/LOCKSCREEN_WIDGET.md` §14.5 says the opposite.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- `grep '^-…assert|#[test]…'` on the frozen patch: **no removed or changed assertion**.
- New escape hatches (`#[ignore]`, `should_panic`, `tolerance`, `epsilon`): **none**.
- `mod tests` hunks: none.
- `git diff d6809c87 -- crates/*/tests tests/invariants tests/lock-eyes` (tests after the red
  contract): exactly three edits, all audit-allowed:
  1. `lockscreen_adapters_contract.rs::test_lka12_dependency_allow_lists`: `"soos-lock-eyes"`
     added to the `soos-lockstatus` `[dependencies]` set, plus a comment (owner-authorized
     migration of 2026-12-14).
  2. `crate_split_contract.rs::test_spl13_companion_state_api_is_closed`: the skip-list line
     `crates/lock-eyes/Cargo.toml`, and the comment and message fixed. The closed API list is
     untouched.
  3. `lib.rs::test_business_crates_forbid_unsafe_code`: `"lock-eyes"` registered. This
     strengthens the test.
- All other test files are new additions from the Phase 2 contract (`d6809c87`).

## 3. Deep Reasoning Audit

### Logic & Architecture
- `watch_with_eyes` (`poll.rs:327-399`). Tried: setting off with and without `--alarm`, the
  0→density→0 transition, and a density change alone. With the setting off, `next_poll` is reset
  to `None` and is never part of the wake. The eyes deadline always exists, so a sleep is never
  over 500 ms and never spins. The first tick with a density polls at once. A change of `eyes`
  alone writes one line. `eyes_json` strips the `}` before the newline. **PASS.**
- `main.rs`: `watch_with_options` is called unchanged without `--eyes`. **PASS.**
- `SettingWatcher::poll` re-checks owner, mode and type on every poll and clears the stamp on a
  failure. Tried a chmod without an mtime change: the stamp includes mode and ctime. **PASS.**
- QML watchdog (`LockEyesEyes.qml:117-139,188-200`, `core/pacing.mjs:47-59`). `reportCost` sets
  `sim.faulted` after 5 + 5 slow frames. The QML only sets `root.faulted` on an exception, so it
  never notices the core's fault. Scenario: after the core faults, `tick` returns early,
  `frameInterval` returns 0, so `frameMs` drops to 0 and `nudge()` steps on every input. Each
  `step(0)` runs `Core.frame` (all 6,400 dots classified) and `requestPaint` (a full repaint),
  and `band.visible` stays true. Result: a frozen band, and slow work driven by the user's
  password keystrokes and pointer moves. **FINDING 1 (MAJOR).**
- `core/index.mjs:77-78` and `core/painter.mjs:85` allocate `cls`, `glow` and `bucket` on every
  frame. That is about 1 MB/s of garbage at 30 fps on the locker's JS heap, against C28 (reuse the
  arrays per frame). **FINDING 2 (MINOR).**
- Feed back-off (`LockEyesFeed.qml:47-66`). The back-off resets only on a line with `eyes > 0`, or
  after 30 s of process life. C24 says "reset after a valid line". This is harmless.
  **SUGGESTION 5.**
- Developer choice 1, the GUI row under the intruder row. Accepted: the spec's Phase 4 log
  records it, and the tour `Feature` set is a closed contract. Unlike the intruder row, this row
  shows on every tab, even on hosts without quickshell. **SUGGESTION 6.**
- Developer choice 2, `soos-lockstatus` from `PATH` with no retry when it is missing.
  - The fail-off outcome is accepted: the eyes stay off and the locker is untouched. This matches
    the hyprlock adapters, and a same-uid `PATH` substitution is covered by the documented
    same-uid model.
  - quickshell's `Process` emits no `exited` when the start fails, so nothing restarts.
  - `Docs/LOCKSCREEN_WIDGET.md` §14.5 still says a missing `soos-lockstatus` is "restarted with
    a 1, 2, 4, 8, 16, 30 s back-off", and the walkthrough does not record the choice.
  - **FINDING 3 (MINOR).**
- The band matches the reference: colours, glow levels `0.07 + 0.09 l`, the halo on lit and
  heart dots, the trapezoid 0.165/0.835 and draw order (`lock-eyes-reference.html:655-684`). R3
  holds: there is no shades, glint or lens code. **PASS.**

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. **PASS (N/A).**

### Panic Safety & Fail-Closed
- No `unwrap`, `expect`, `panic!` or indexing in `crates/lock-eyes/src`,
  `lock_eyes_switch.rs` or the `lockstatus` diff. `u64::try_from(..).unwrap_or` is used.
- Every error maps to `Off` (reader) or to `ROOT_REFUSAL` / `WRITE_FAILED` (GUI), and no path
  leads to "on". A FIFO opens non-blocking and is rejected after `fstat`.
- The QML `try/catch` around tick, frame and paint hides the band only on an exception. The
  watchdog case is Finding 1.

### Test Integrity & Anti-Weakening
- See section 2: only the three allowed edits.
- `scripts/lock_eyes_tests.sh`: 115/115 pass in 13.3 s wall time.
- `cargo test --locked -p soos-lock-eyes -p soos-lockstatus --all-features`: all green.
- `scripts/lock_eyes_qml_check.sh` was not run: quickshell is not on `PATH` here, so it skips
  with a warning (the E-LEY0 host check is pending).
- The red contract has no test of the QML reacting to a core fault, which is why Finding 1 got
  through. The fix belongs in production QML; no test edit is needed.

### Memory, Bounds & Secrets
- Setting reads are bounded (at most 513 bytes). Feed lines are capped at 160 UTF-8 bytes before
  `JSON.parse`. Every core loop is bounded by the grid size or a cap. `dt` is clamped and
  non-finite input is rejected.
- No content, path or OS error text reaches the UI or a log. `tracing::warn!(?action)` logs only
  the enum.
- `write_atomic` writes 0600 with `O_NOFOLLOW`. The config dir is never created; only `soos` is
  created, 0700. Finding 2 covers the allocation churn.

### Supply Chain & Automation
- No new third-party crate.
- CI gains one Lint step that uses the runner's Node, with no `setup-node` and no download.
  `scripts/lock_eyes_qml_check.sh` is isolated: offscreen, display variables unset, private XDG
  directories, `timeout 10`.
- Packaging:
  - install: 0644 files in 0755 directories, refuses a symbolic link.
  - uninstall: removes the files one by one, `rmdir` only, symlink-guarded.
  - The uninstall core-file list is hard-coded, so PR B must extend it.
- Nothing audible was found by grep or review. **PASS.**

### English-Only Policy
- Every added line is English. **PASS.**

## 4. Detailed Findings & Action Items

1. **[MAJOR]** `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml:117-139,188-200` (with
   `core/pacing.mjs:47-59`). The QML never reads the core's watchdog `faulted`.
   - **Defect:** after 5 + 5 slow frames the band stays visible and frozen. `nudge()` then runs
     a full `Core.frame` and repaint on every keystroke hook, feed change and pointer move, on
     the locker's GUI thread. This breaks spec §3.5, C23 and Docs §14.5 ("five more hide it").
   - **Fix:** export a tiny `Core.faulted(ctrl)` (or use `inspect`) and call `root.fault()`
     when it is true, both after `Core.reportFrameCost` in `onPaint` and after `Core.tick` in
     `step()`.
2. **[MINOR]** `packaging/quickshell/SoosLockEyes/core/index.mjs:77-78`, `core/painter.mjs:85`.
   - **Defect:** `cls`, `glow` and `bucket` are new typed arrays on every frame, against C28.
   - **Fix:** keep them on the controller, reallocate only on a density or size change, and
     reuse them per frame.
3. **[MINOR]** `Docs/LOCKSCREEN_WIDGET.md` §14.5 (the "Cost and fail-safe" paragraph).
   - **Defect:** it says a missing `soos-lockstatus` is restarted with back-off. quickshell emits
     no `exited` on a failed start, so a helper missing from the locker's `PATH` leaves the eyes
     off for that lock.
   - **Fix:** document the actual behaviour, and that the helper is resolved through the
     locker's `PATH`, in §14 and walkthrough 423.
4. **[NOTE]** `AI/VERIFICATION_MATRIX.md` LEY18 (E-LEY3) is the merge gate of PR A (C30) and is
   still pending with the owner. It must be recorded before the merge.
5. **[SUGGESTION]** `LockEyesFeed.qml:47-48`: reset `backoffMs` after any valid line, as C24
   says.
6. **[SUGGESTION]** `crates/gui/src/app.rs:2688`: consider showing the eyes row only on the
   overview tab, or only once quickshell is detected, to keep the other tabs uncluttered.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
