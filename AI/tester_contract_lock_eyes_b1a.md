## Tester Contract — GitHub #840, mascot PRs B0 and B1a

Spec `AI/architect_spec_lock_eyes_mascot.md` revision 3, approved by `AI/plan_evaluator_report.md`
(`5e0f2fad`). Branch `feat/lock-eyes-mascot`, stacked on PR #842 (PR A). Rows LEY20, LEY21,
LEY22 (shackle part), LEY26, LEY28–LEY32. No B1b, B2, B3 or C behaviour is specified here.

The API that the suite fixes beyond spec §2.2 is documented at the top of
`tests/lock-eyes/mascot_helpers.mjs`. It covers:
- `stageTick` returns the band's input, and the caller then runs `Core.tick`, so the QML keeps
  PR A's `Core.tick(` → `Core.faulted(` order;
- `inspectStage`;
- the queue functions `createPointerQueue`, `pushPointerEvent` and `takePointerEvents`;
- `createShackle` and `stepShackle`.

### Suites and red evidence (2026-12-14)

| Suite | Tests | Rows | Red evidence |
|---|---|---|---|
| `tests/lock-eyes/mascot_stage.test.mjs` | 18 | LEY20, LEY26, LEY30, LEY31 | 18 fail: "the walker never reached the ground", "the Canvas is exactly the band rectangle", "five taps are five pokes" |
| `tests/lock-eyes/mascot_gesture.test.mjs` | 22 | LEY29 | 22 fail: "36 events" (unbounded queue), "the queue held 34 events between frames" (no coalescing), "travel 0: one poking step" |
| `tests/lock-eyes/mascot_shape.test.mjs` | 12 | LEY21, LEY22 | 10 fail (constants, `lerpShape`, shackle springs, outlines); 2 guards pass (no polygon resampling, no mouth or keyhole) |
| `tests/lock-eyes/mascot_keepout.test.mjs` | 5 | LEY28 | 5 fail: no walker ever reaches the ground |
| `tests/lock-eyes/mascot_flash.test.mjs` | 3 | LEY31 | 2 fail: "the companion ran"; the rasteriser self-check passes |
| `tests/lock-eyes/mascot_static.test.mjs` | 3 | LEY29, LEY30 | 3 fail: "the stage modes call Core.paintStage", "onPressed exists" |
| `soos-invariants::lock_eyes_mascot_contract` | 11 | LEY28, LEY32, LEY55 (hooks) | 10 fail (mockups missing, unguarded hooks and the Docs §14 call, no backstop `Timer`, no `probe`, no B1a modules, no mascot probe script); `test_ley55_single_try_checker` passes |

PR A is unchanged and green: all 120 PR A Node tests and all 13 `lock_eyes_contract` tests pass.

### Plan-evaluator findings encoded

- **N4 (move coalescing):**
  - a move replaces a move that is last in the queue;
  - only press, release and cancel return "step now", so a 1000 Hz drag for 1 s asks for at most 3 immediate steps;
  - overflow never leaves a lone press or release, and `dropped` saturates;
  - the QML has no "8 pending" step.
- **N5 (backstop timer):** `test_ley55_keystroke_backstop_has_own_timer` requires:
  - exactly one `Timer` with `repeat: false` and `interval: 1000` that reads `Core.stageMode` and calls `root.fault()`;
  - no core step inside that timer;
  - `keystroke()` restarts the timer by its id.
- **N2 (identical lock and preview copies):** not encodable in this repository. The two copies live only in `/etc/nixos/home.nix`, which agents may not test. It stays a stage-I1 procedure item: record a `diff` in the walkthrough.

### Spec ambiguities resolved by the tester

1. **Drag, shake and throw.** They are LEY25 (B1b). They are encoded here only through the
   gesture core of §3.3, without limbs and without landing reactions:
   - a tap on the walker sets the behaviour to `poked`;
   - a drag gives the state `held`;
   - shake raises `dizzy`;
   - the throw clamps apply;
   - a cancel drops the walker with zero velocity;
   - drop heights are as in §4.6.
2. **Flight home and `pk`.** The mockup's back-out overshoot pushes `pk` below 0, while T-SHAPE says "monotonic in pk". The tests
   require `pk` to be non-decreasing during the fall and non-increasing during `fly`. During `fly`, `pk` stays within [−0.25, 1]
   (the overshoot applies to the other shape parameters, not to `pk`).
3. **Keep-out behaviour while grounded.** The behaviour guarantee is checked in state `ground` after a 3 s grace: a walker dropped
   onto a rectangle must walk off it. Random sets always leave the right quarter of the floor free,
   because a keep-out set that covers the whole floor has no defined behaviour in the spec.
4. **The stage watchdog.** It acts on the `reportStageCost` call itself: the 10th consecutive slow frame
   switches the stage to `"notch"` at once, without waiting for the next step.
5. **Time limits that leave room for B1b.** "Reaches the ground" allows 30 s, because B1b's grow phases add about 9 s.

### Migrated existing tests

None. The only edits outside the new files are additive:
- the `core/index.mjs` re-exports and the `takeFallRequest` stub;
- the `mod` line in `tests/invariants/src/lib.rs`;
- the pending matrix rows.

### Flakiness check

Every new test is deterministic: seeded worlds, an injected time base, and no wall clock.
