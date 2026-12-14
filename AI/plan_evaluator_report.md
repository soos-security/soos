# Plan Evaluation Report

- **Date**: 2026-12-14 (this re-evaluates revision 3, commit `f35b043e`; revision 2 at `b370d3be` was REVISION_REQUIRED with 1 BLOCKING, 3 MAJOR and 16 MINOR findings, report `6448db3f`)
- **Issue**: Lock-screen mascot: padlock companion and giant mode (GitHub #840, Linear SOOS-63; `AI/BACKLOG.md` section "Lock-Screen Eyes Companion (GitHub #840)")
- **Branch**: `feat/lock-eyes-mascot` (based on `feat/lock-eyes-companion`, PR #842, not merged)
- **Base commit**: `6d691b4e` (`origin/main`); evaluated head `f35b043e`
- **Plan**: `AI/architect_spec_lock_eyes_mascot.md` revision 3
  - New PR cut: B0, B1a, B1b, B2, B3, C.
  - New parts: the §3.3a pointer queue, the §3.6 hook guards, and the staged `mono-lock` procedure of §16.
- **Checked against**:
  - `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/BACKLOG.md`, `AI/VERIFICATION_MATRIX.md`;
  - the PR A code and tests on this branch;
  - `AI/auditor_constraints_lock_eyes_a.md`;
  - the owner's `/etc/nixos/home.nix`, read only and not edited.

## 1. Coverage Matrix: revision 2 findings

Each finding was verified in the spec body, not only in the §15 table.

| # | Finding (rev. 2) | Where resolved in the body | Status |
|---|---|---|---|
| 1 | BLOCKING: a throwing hook blocks the unlock or drops keys | §3.6: module hooks are single `try` blocks; locker calls are `try { if (…) …hook(); } catch (e) {}` as the first statement. §16 I1 (2)–(4) use the guarded form. §0.2 (b)(c) were rewritten. Static `test_ley55_hooks_never_throw` and `test_ley55_locker_hook_calls_guarded` added; E-LEY9 adds a throwing hook on a preview copy | **Resolved** |
| 2 | MAJOR: one event of each kind per step | §2.2 `events` input; §3.3a FIFO of `{type, x, y, t}` (32 entries, arrival order, `step(0)` on release, cancel and 8 pending). §3.3 handles a release and the next press in one step, and a press during an active gesture cancels the old one first. T-GESTURE and T-PULL-POKE add two taps in one step and 30 taps at 8 Hz; T-GIANT-EXIT adds a double tap whose release and press share a step | **Resolved** (see new finding N4) |
| 3 | MAJOR: §16 deadlock and no load-safety net | §16 steps 1–7: stages are applied from the PR branch before the merge, on a clean work tree, with local commits before and after. Checks: `nix-instantiate --parse`, an offscreen scene probe in preview mode, distinct preview ids. The owner then runs `is-active` and a preview. Rollback is written down | **Resolved** (see new findings N1–N3) |
| 4 | MAJOR: pointer fail-safe not pinned | §3.1–§3.2: `mouse.accepted = false` first, then `stageAccepts` inside `try` (a throw faults). `enabled` is bound to `!root.faulted && stage !== null`. `fault()` drops the stage; `rebuild()` recreates it in `"notch"`. The other handlers only enqueue, inside `try`. Static `test_ley32_mascot_pointer_failsafe` | **Resolved** |
| 5 | Keystroke details | `keystroke()` runs `step(0)` outside `"notch"`, pinned statically. A key during the grow reverses into the fast shrink; a key during a pull springs it back and refuses the release (§7.1, §7.4, T-GIANT-EXIT) | Resolved |
| 6 | QML backstop, dynamic `lockerHooks` | §7.4 backstop; §3.5 `lockerHooks` false → shrink | Resolved (see N5 on where the check runs) |
| 7 | Watchdog routing, timer rule | §2.3 cost routing keeps the `reportFrameCost` → `faulted` order that `review_fixes` pins; §9.2 takes the minimum of the non-zero intervals | Resolved |
| 8 | Image upload, full clears | §9.4: compositor CPU recorded, dirty-rectangle clears (≤ 8), a half-resolution `canvasSize` fallback | Resolved |
| 9 | Flash and long-run budget | Every frame is rasterised at 480 × 270 by a new rasteriser; 250 ms steps for the 24 h run; a short-pull storm added | Resolved (leftover sentence, N6) |
| 10 | PR A test traps | §10 "Traps" (`Loader` count, "copied into", "lens", "shades"); §0.3 rewords the magnifier in the mockups | Resolved |
| 11 | Reduced-motion contradictions | §4.7 and §6: the stage is never entered in reduced motion; T-RM-STAGE and T-HOME rewritten | Resolved |
| 12 | Probe entry points | §11.3: `debugFall()` and `debugGiant()` only enqueue synthesized events and are gated on `probe === true`; `test_ley55_probe_entry_points_gated` | Resolved |
| 13 | Bookkeeping | §14 backlog rewrite in B1a; the mockups move to LEY32 (B0); LEY41 = E-LEY7 only; `REST_CLASS` listed; PR A constraints 19 and 25 superseded (§3.6) | Resolved |
| 14 | Size of B1 | §1: B0 (docs only), B1a ≈ 1,000 lines, B1b ≈ 900 lines | Resolved |
| 15 | I2 leaves interactive UI uncovered | I2 adds `foot` (verified: `id: foot` exists at home.nix line 1529); any other `kind` is a plain keep-out; the function's `try` returns `[]` | Resolved |
| 16 | Alarm composite, static wall | §8 | Resolved |
| 17 | Accidental flick | `PULL_FLICK_MIN = 0.05`; jitter case in T-GIANT-ENTRY | Resolved |
| 18 | Time base | §3.3a: `t = Date.now()` from QML; deltas clamped to [1, 1000] ms | Resolved |
| 19 | E-LEY9 incomplete | §11.4 additions | Resolved |
| 20 | C depends on B3 | §1, §7.3: `core/pointer.mjs` base created in B1a | Resolved |

Owner rulings M1–M10, O1–O5 and safeguards (a)–(f) stay mapped as in the revision 2 report.

What changed for the safeguards:
- **(a) and (c)** now hold on the locker side as well.
- **(d)** is pinned on the QML side by the pointer fail-safe and the cost routing.

No PR A test needs editing.

## 2. Facts Verified Against Code (new or changed in revision 3)

| Fact cited by the plan | Location | Actual | Match |
|---|---|---|---|
| `review_fixes` order: `reportFrameCost(` then `faulted(` in `onPaint`, before the next `MouseArea` token | `tests/lock-eyes/review_fixes.test.mjs` | as cited; §2.3 keeps it | Yes |
| PR A hook bodies are not pinned by any PR A test | `lock_eyes_contract.rs`, `tests/lock-eyes/*` | only `step` and `accept` bodies are read | Yes (wrapping them in `try` is free) |
| mono-lock ids `pill`, `clock`, `centre`, `foot` | `/etc/nixos/home.nix` lines 1127, 1151, 1257, 1529 | all present inside `component Face` | Yes |
| `/etc/nixos` is a git work tree the agent's user can write | `ls -ld`, `git -C /etc/nixos` | owner `belzebuth`; **the tree is dirty today** (`configuration.nix`, `flake.nix`, `flake.lock`, `home.nix` modified, one staged file) | Step 1 will stop and ask, as designed |
| Unlock from a TTY with `loginctl unlock-session` | home.nix `lockCmd` comment; mono-lock `dbus-monitor` on `Session.Unlock` | logind's `Unlock` is handled **by mono-lock itself**; Hyprland does not act on it. `misc:allow_session_lock_restore = true` (home.nix line 6854) lets a restarted locker take over | Recovery path wrong for a **dead** locker (N1) |
| Preview mode starts no lock and no unlock process | home.nix: `dbus-monitor` and the state-file `test` run only when `!root.preview`; `onActiveChanged` returns in preview; PAM only on submit; `WlSessionLock.locked: !root.preview && root.active` | as stated; `capsCheck` (`sh` reading `/sys/class/leds`) runs | Yes |
| The flake builds soos from `git+file:///home/belzebuth/Documents/soos` | `/etc/nixos/flake.nix` line 62 | as cited; the override replaces the **whole** soos input | Yes (N3) |

## 3. Pillar Analysis (re-run on the revised and new parts)

### Pillar 1 — Architecture and threat model
- Scenario: `unlocking()` throws inside `succeed()`. The guard swallows it and `reallySucceed()` runs. PASS.
- Scenario: the PR branch build is deployed before the merge through `--override-input soos`. It also replaces `pam_soos.so` (used by `sudo`) and the daemon with unmerged code. This is acceptable with the owner's knowledge, but it is unstated. N3 (MINOR).

### Pillar 2 — Concurrency and the locker's GUI thread
- Scenario: a 1,000 Hz mouse drags the walker. With "8 pending events → `step(0)`", the stage steps and requests a paint about 125 times a second, above the 33 ms frame budget. N4 (MINOR).
- Scenario: the release of tap 1 and the press of tap 2 fall in one step. They are processed in arrival order: two pokes. PASS.

### Pillar 3 — Fail-closed and stuck wall
- Scenario: `stageAccepts` throws. `accepted` is already false, and the module faults. PASS.
- Scenario: a core bug keeps `giant` while the frame timer is 0. The backstop "1 s after a keystroke" needs a clock of its own to run. N5 (MINOR).
- Scenario: a broken scene and a dead locker while the session is locked. The documented `loginctl unlock-session` does nothing (Hyprland ignores it, and the listener is the dead locker). N1 (MINOR: the probe and the unlocked-rebuild rule make this unlikely, but the recovery text must be right).
- Scenario: the scene probe passes, but the lock-surface copy has a runtime binding error. In preview mode `WlSessionLock` is not locked, so the surface delegate is compiled but never instantiated. Compile errors (syntax, unknown type, duplicate id) are caught; binding errors in the lock copy are not. Such errors are non-fatal (the eyes stay off) and are caught by the owner's host checks. N2 (MINOR).

### Pillar 4 — Dependencies
- No change. PASS.

### Pillar 5 — Data confidentiality
- Scenario: the queue carries key data. It carries only pointer type, coordinates and time, and hooks keep no arguments. PASS.
- Scenario: the scene probe reads the owner's data. It runs with a temporary `HOME` and XDG directories, so the setting is off and the preview feed reads nothing real. PASS.

### Pillar 6 — Test integrity
- No PR A test is edited, and the traps are documented. The new tests can fail against plausible wrong implementations:
  - fixed-order event handling fails the "release + press in one step" double tap;
  - an unguarded hook fails `test_ley55_hooks_never_throw`;
  - a flick without minimum travel fails the jitter case.
- PASS.

## 4. Findings (revision 3)

All revision 2 findings are resolved (§1). Six new findings, all MINOR, are to be applied by the B1a developer and by the agent doing stage I1. Each fix is local and needs no spec revision cycle.

1. **[MINOR] N1 — the dead-locker recovery path is wrong.**
   - Problem: §16 step 6 says to run `loginctl unlock-session` from a TTY "if a broken scene ever leaves a locked session with a dead locker". On this host, logind's `Unlock` is consumed by mono-lock's own `dbus-monitor`, and Hyprland does not act on it, so with a dead locker it does nothing.
   - Replace it with this sequence, from a TTY:
     - `sudo nixos-rebuild switch --rollback`;
     - `systemctl --user -M belzebuth@ restart mono-lock`. The previous scene relocks from its state file, which `misc:allow_session_lock_restore = true` allows;
     - unlock with the password.
   - Keep `loginctl unlock-session` only for a live locker.

2. **[MINOR] N2 — the scene probe does not instantiate the lock-surface copy.** In preview mode `WlSessionLock` stays unlocked, so the I1–I3 bindings inside `WlSessionLockSurface` are compiled but never evaluated. Make the lock and preview copies textually identical except for the ids, so that the preview run exercises the same bindings, and record that `diff` in the walkthrough. Also say what the probe stubs replace: the module path, and `soos-lockstatus` (a missing binary in the temporary `PATH` is fine).

3. **[MINOR] N3 — owner-facing details of the staged procedure.**
   - (a) `--override-input soos …?ref=<branch>` deploys the whole PR build, including `pam_soos.so` for `sudo` and the daemon, not only the QML. Write this in the step-5 owner note.
   - (b) The `/etc/nixos` tree is dirty today, so step 1 stops until the owner commits his own changes.
   - (c) Step 4's `git commit -am` should be `git commit -- home.nix`, so that a file the owner modifies between steps 1 and 4 is never committed by the agent.

4. **[MINOR] N4 — moves flood the queue.** Coalesce consecutive `move`s: a new `move` replaces a queued `move` that is last in the queue. Trigger an immediate `step(0)` only on `press`, `release` and `cancel`, not on "8 pending". Also, the "drop the oldest complete press–release pair" overflow rule loses a tap. State that it is unreachable, since every release steps at once, or drop it. Add a T-GESTURE case: a 1,000 Hz move stream for 1 s causes at most about 30 steps beyond the frame timer's.

5. **[MINOR] N5 — where the backstop runs.** The "still giant 1 s after a keystroke → `fault()`" check needs its own one-shot QML `Timer` (1 s, restarted by `keystroke()`, checking `Core.stageMode`). The frame timer may be at 0, and the check must not depend on the suspect core step. Pin it with a static test.

6. **[MINOR] N6 — leftover sentence in §11.1.** "Long runs step the simulation without rasterising (one rasterised frame per simulated second)" contradicts the new "long runs never rasterise". Delete the parenthesis.

## 5. Verdict

Revision 3 resolves every finding of revision 2 in the body of the spec, not only in the §15 table:
- the hook guards (§3.6, I1);
- the ordered pointer queue (§3.3a);
- the pinned pointer fail-safe (§3.1–§3.2);
- the staged, probed and reversible `mono-lock` procedure (§16).

The safeguards against lock-out now hold on both sides of the hook boundary. No PR A test needs editing. The six new findings are MINOR. They are fixes to wording and implementation detail, and the B1a tester and developer and the stage I1 agent apply them.

VALIDATION_VERDICT: APPROVED
