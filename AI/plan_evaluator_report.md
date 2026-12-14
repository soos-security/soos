# Plan Evaluation Report
- **Date**: 2026-12-14 (re-evaluation of revision 2, commit `c1ef68b9`; revision 1 `f373a364` was REVISION_REQUIRED with 5 MAJOR and 6 MINOR findings)
- **Issue**: Lock-screen eyes companion, opt-in (GitHub #840, Linear SOOS-63; `AI/BACKLOG.md` section "Lock-Screen Eyes Companion (GitHub #840)" added in revision 2)
- **Branch**: `feat/lock-eyes-companion`
- **Base commit**: `6d691b4e`
- **Plan**: `AI/architect_spec_lock_eyes.md` revision 2, with owner rulings R1–R3 of 2026-12-14:
  - R1: the `soos-gui` switch and the config file are the only toggles.
  - R2: the eyes show on the main monitor only.
  - R3: the sunglasses easter egg is dropped.

## 1. Coverage Matrix

| Acceptance line (issue #840, owner comments, rulings R1–R3) | Spec element | Status |
|---|---|---|
| soos component, quickshell first, reusable and documented | §1.1, §5.2 (Loader plugging), §11 | Covered |
| swaylock and hyprlock assessed | §1.1 | Covered |
| Random gaze and reactions (scan, recognised via the locker's unlock, wrong password, alarm, others) | §4.2, §4.3 | Covered; no recognised state (ADR 2026-10-13 item (2)) |
| Reads only states soos exposes, no camera image | §4.2 | Covered |
| Opt-in, off by default, off at any time; R1 toggles | §3.1, §3.3, §3.4 | Covered |
| R2 main monitor only | §5.2 part B `active` (`surf.screen === Quickshell.screens[0]`, locker override documented) | Covered (finding 4: host check) |
| R3 sunglasses dropped | §4.2, §5.6, T-POKE | Covered |
| Fail-safe: a crash or missing helper leaves the lock screen unchanged | §3.5, §5.2, LEY0, E-LEY0 | Covered (verified, §2) |
| Reduced motion, photosensitivity | §5.8, §5.9, T-RM, T-FLASH | Covered (finding 1: test power) |
| Bounded cost, no busy loop | §5.10 (20 fps awake idle, timers stopped in deep sleep, E-LEY3 merge gate on QV4), §4.1 (no daemon poll while off) | Covered |
| Deterministic, never audible, no bystander leak | §4.3, §5.1, §8, T-RNG, LEY15 | Covered |
| Phases A/B/C and matrix rows | §1.2, §10 (LEY0–LEY49) | Covered |

## 2. Re-verification of the revision-1 findings

| # | Revision-1 finding | Revision-2 resolution | Verified how | Result |
|---|---|---|---|---|
| 1 | MAJOR: a static import can take the locker down | §5.2: no `qmldir` and no `import "SoosLockEyes"`; two locker-side `Loader`s with constant `file:` URLs, `active` gated on `SOOS_LOCK_EYES !== "0"` (and `soosEyes > 0` for part B); no `Loader` inside the module; LEY0, E-LEY0, `test_ley15_plugging_snippet_uses_loaders` | Re-probed on the owner's quickshell 0.3.1 / Qt 6.11.1, offscreen, with three `Loader`s using absolute `file:` URLs: <br>• a module whose `.mjs` contains `async function` gives `status` 3 (Error); <br>• a missing `file:///nonexistent/.../LockEyesFeed.qml` gives 3; <br>• a good module gives 1 (Ready) and runs its core; <br>• in every case the root still loads ("root loaded"). <br>With `SOOS_LOCK_EYES=0` no `Loader` loads anything and the root loads. | Resolved |
| 2 | MAJOR: wrong dialect, no check on the real engine | F4 records the probed facts; §5.1 sets "ES2016 plus verified features" and bans `async`, `await`, `for await`, object rest/spread, `?.`, `??`, class fields, `#private`, BigInt, lookbehind and named groups, `import.meta` and `import(`. `scripts/lock_eyes_qml_check.sh` runs an offscreen quickshell probe (fixed ready line, 10 s cap) from `./save.sh`; E-LEY0 is recorded per PR because CI has no quickshell | The allowed list matches my probes: typed arrays, `Map`, `**`, generators, template literals and array rest work; ES classes (constructor, getter, static) also load on Qt 6.11.1, probed now. The banned list covers both constructs I saw fail (`async function`, object spread) | Resolved |
| 3 | MAJOR: the node directory argument fails, no runtime budget | §9.4: shell glob with `nullglob`, exit 1 on an empty list, `node --test "${files[@]}"`, Node ≥ 20 floor; §9.2: ≤ 90 s on CI (≤ 45 s on the host). T-BOUNDS steps without rasterising (1 frame per simulated second); T-EYES uses 60 s at 10 Hz samples; T-FLASH uses 20 s per mood. `test_ley16_ci_runs_node_suite` pins the glob and the guard | On Node 24, the glob form passes and the directory form fails (probed in revision 1) | Resolved |
| 4 | MAJOR: the API change would edit immutable tests | §4.1: additive `EyesWatchOptions` + `watch_with_eyes(.., eyes: &mut dyn FnMut() -> u16, ..)`. `WatchOptions` and `watch_with_options` stay byte for byte; `main.rs` calls the new function only with `--eyes`. §9.1: "all new tests live in new files; no existing lockstatus test file is edited" | `lockstatus_alarm_tests.rs:528-529, 721, 931` only use `WatchOptions { remote_view, alarm }` and `watch_with_options`, both unchanged. Only `main.rs` builds `WatchOptions` outside the tests | Resolved |
| 5 | MAJOR: T-SCAN cannot pass | §5.5 and §9.2: the same simulation frame is classified with fx on and off; the eye-class sets (`ON`, `HEART`, `EYE_DARK`) must be identical and no eye-class dot may carry glow | The comparison is no longer affected by the scan pupil size. It fails if glow leaks onto an eye dot or if an effect reclassifies an eye dot | Resolved |
| 6 | MINOR: no tick without `--alarm` | §4.1: own 500 ms deadline; `test_ley4_eyes_tick_without_alarm_flag` (2000 ms interval, 4 s back-off) | — | Resolved |
| 7 | MINOR: 123 bytes | §4.1 | — | Resolved |
| 8 | MINOR: watcher and writer | §3.2: owner and mode re-checked on every fstat; stamp widened (ctime, mode, uid); `set_enabled` reads the density under `<path>.lock`; `write_atomic` seam kept as is; three new tests | — | Resolved |
| 9 | MINOR: T-FLASH versus WCAG | §5.9: WCAG pairs, 10° window, 25 % area, saturated-red rule; double blink at most 2 flashes per second | — | Resolved, but see new finding 1 |
| 10 | MINOR: cost | §5.10: 20 fps awake idle; clock timer stopped in deep sleep; E-LEY3 measured on QV4 is the merge gate of PR A (≤ +3 % awake idle, ≤ +1 % asleep, fallback to 15 fps); §4.1: no daemon poll while off; idle cost documented | — | Resolved |
| 11 | MINOR: paths and coverage | `./save.sh`, Docs §14, `Docs/GUI_APPLICATION.md`, arch/rpm/deb packaging in LEY16, LMF5-style `test_ley4_feed_argv_accepted`, backlog entry | Backlog diff checked | Resolved |

## 3. Pillar Analysis (revision 2)

### Pillar 1 — Architecture & threat model
- Failure scenario: the soos package is missing, garbage-collected, or ships a core that QV4 rejects. The part A and B `Loader`s go to Error and the locker loads normally (probed). PASS.
- Failure scenario: an existing `--watch` consumer changes. `--eyes` is opt-in, plain lines stay byte for byte (LEY4), and the GNOME, hyprlock and waybar argv are unchanged. PASS.
- Failure scenario: a success oracle. No recognised state; `ok` follows the locker's unlock. PASS.

### Pillar 2 — PAM deadline & concurrency
- No PAM or daemon change. While the setting is off, `--eyes` now makes no daemon request at all, which is less load than an always-on poller. The setting read is non-blocking (`O_NONBLOCK`, `fstat`), with a FIFO test. PASS.

### Pillar 3 — Panic safety & fail-closed
- Load errors stay inside the `Loader`. Runtime exceptions in the core or painter set `faulted`. A crash of the feed process gives `eyes = 0`, then back-off. `faulted` lasts the rest of the lock and resets on the next one. PASS.

### Pillar 4 — Dependencies
- The `soos-lock-eyes` crate is justified and uses no new external crate. No npm and no `setup-node`. PASS.

### Pillar 5 — Data confidentiality
- Owner and mode are checked on every poll. The read-modify-write runs under the lock. Writes are 0600, atomic and symlink-safe. Nothing is logged and nothing is audible. The core sees no key values. PASS.

### Pillar 6 — Test integrity
- No existing test is edited (finding 4 resolved), and the impossible T-SCAN is fixed.
- Remaining gap: in PR A, the T-FLASH general-flash part cannot fail (new finding 1).

## 4. Findings (revision 2)

1. **[MINOR] The T-FLASH general-flash rule cannot fail for the PR A band.**
   - The WCAG window is 341 × 256 px scaled by `width / 1024`: 639 × 480 = 307 k px on 1080p, so the 25 % threshold is ≈ 77 k px.
   - The band is at most 0.44 × 1920 × (W / 7.6) ≈ 845 × 111 px, so it covers at most 639 × 111 ≈ 71 k px of any window (about 23 %).
   - On a 1024-wide screen: 341 × 59 ≈ 20 k px against a 21.8 k px threshold.
   - Result: a regression that strobes the whole band at 10 Hz (for example a burst ring repeating every frame) would still pass. Only the saturated-red rule can fail.
   - **Required for the tester:** keep the WCAG metric and add a band-local guard: band mean relative luminance shows ≤ 3 flashes (pairs ≥ 0.10) in any 1 s. This is the owner's "no fast flashing" constraint. §5.9 already confirms the reference passes it (double blink ≤ 2 per second, and an eye is a small fraction of the band). State in §5.9 that the 25 % window rule is vacuous for the band and binding only from PR B/C (walker, giant).
2. **[MINOR] Remove the "copied into the locker" option for `LockEyesFeed.qml`** (§5.2 file table).
   - The feed imports `core/index.mjs` relatively.
   - A copied feed in the locker's own configuration either loses that import or becomes a static import, which is exactly the failure mode of revision-1 finding 1.
   - **Required:** "loaded by the locker's part A `Loader` only", to match the snippet and the LEY15 invariant.
3. **[MINOR] One leftover "ES2017 modules"** in the §5.1 lead sentence, line 375. Align it with "ES2016 plus verified features".
4. **[MINOR] Host check for R2 and feed rebinding.**
   - Add to E-LEY1: confirm on the owner's mono-lock that `surf.screen === Quickshell.screens[0]` selects the monitor with the password field, or document the override the owner uses.
   - Prefer a binding (`Binding { target: soosEyesLoader.item; property: "feed"; value: soosEyesFeedLoader.item }`) over the one-shot `onLoaded` assignment. The `soosEyes > 0` gating makes the one-shot form safe today, but a binding cannot go stale if the gating changes in PR B or C.
5. **[PASS notes]**
   - Every MAJOR of revision 1 is resolved and was re-verified on the owner's Qt 6.11.1, on Node 24, and against the immutable lockstatus tests.
   - The owner rulings R1–R3 are applied consistently in §0.1, §3.3, §4.2, §5.2, §5.6, the ADR draft and the backlog entry.
   - Nothing is audible, and no host check plays sound.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

Approved with no CRITICAL or MAJOR finding. Minor findings 1–4 are conditions for Phase 2:
- The tester adds the band-local flash guard (finding 1).
- The developer applies findings 2–4 to the shipped QML, the docs snippet and the spec text. No re-evaluation is needed.
