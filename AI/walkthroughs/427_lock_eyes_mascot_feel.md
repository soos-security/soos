# Walkthrough 427 — Lock-screen companion: drawn over everything, bounded scan, display-rate motion

GitHub #840. Branch `fix/lock-eyes-mascot-feel`, from `main` at `4fc5fe85` (PR #847,
walkthrough 425). Owner feedback after testing `main` on the real lock screen:

1. "It must go over everyone, whatever happens, on the lock screen; otherwise it is hidden by
   things that are not needed."
2. "It is in scanning mode all the time."
3. "It is not fluid enough (too few fps)."

## 1. Drawn over everything

`mascot_plan.mjs` hid every dot, glyph and plate piece that met a keep-out rectangle, so on the
lock screen (field, clock, centre, bottom row) whole parts of the companion vanished.
`createMascot` now takes `clipKeepOut` (default true, the contract `T-PORT-KEEPOUT` and
`T-PORT-SHIM` pin) and `mascotTick` takes it per step; when false, `planFrame` receives no
rectangles. `LockEyesEyes.qml` has `property bool clipKeepOut: false` and passes it every step,
and its companion layer (`scene`) has `z: 100`, above the band's Canvas and the MouseArea (it
takes no input, so presses still reach the MouseArea and the locker). The behavioural keep-out is
unchanged: walks never target the far side of a rectangle and a blocked floor is left, which
keeps the field's presses free.

## 2. Bounded look up at a scan

On the owner's host soos reports `scanning` continuously while locked. The mockup's walker starts
`lookUp` on the transition into the "scan" mood, and `lookUp` ends only once the mood is no longer
"scan", so the companion stared up for the whole lock. `LockWalker.brain` (`core/mascot.mjs`, a
lock-screen line) now ends a look up after `LOOK_UP_MAX_MS` (2.8 s); the brain then picks its next
behaviour from the library. The mood stays "scan", so the triggers start no other look up until a
new transition into it. The eye model's scan case only sways the gaze target and dilates the pupil
slightly; while the companion is out the walker sets the gaze, so nothing else is pinned.

## 3. Display-rate motion

The companion was stepped by `Timer { interval: Math.max(33, root.tickMs) }` with the nominal
interval: at most 30 fps, and a late frame stretched time. The mockup's simulation is dt-generic
(`mascotTick` sub-steps any advance by 50 ms at most, the walker clamps to 40 ms), so it can run at
any rate. A `FrameAnimation` (`motion`) now steps it on every display frame with the real
`frameTime` (clamped to 1–100 ms) while `Core.mascotSmooth(m)` is true: out, not capped by the
watchdog, not in a resting behaviour (`mascotInterval` is 33 ms). The frame timer stops while
`motion` runs and keeps everything else: the band, the stage, the resting companion at 20 fps
with the drawing gate of walkthrough 425 §8, and the capped companion at 15 fps. At 60 Hz the
mockup runs at its own browser rate (`requestAnimationFrame`).

## 4. Tests

The 215 existing Node tests and the 25 `lock_eyes` invariants are untouched and pass.
`tests/lock-eyes/mascot_feel.test.mjs` adds 4: `T-FEEL-OVER` (held over the clock with
`clipKeepOut: false`, over 100 dots on the rectangle, the same dots as an uncut plan of the frame,
the plate uncut; the core default still shows none there), `T-FEEL-SCAN` (10 minutes of "scan": one
look up of 2.0–2.9 s, under 2 % of the time looking up, 12+ behaviours; a new scan looks up again),
`T-FEEL-SMOOTH` (60 s at a jittered 60 Hz: every display frame of a moving companion is drawn;
resting and capped stay on the timer) and `T-FEEL-QML` (the property, its wiring, the layer's z and
the FrameAnimation). `scripts/lock_eyes_mascot_qml_check.sh` passes offscreen.

## 5. Measurement (offscreen only)

quickshell 0.3.1, `QT_QPA_PLATFORM=offscreen`, software scene graph, 1280 × 720, 20 s after
landing, CPU of the quickshell process (no window opened on the desktop):

| Mode | Before: drawn frames/s, CPU | After: drawn frames/s, CPU |
|---|---|---|
| walking (forced) | 30.3, 63 % | 51.6, 96 % |
| free run | 21.9, 51 % | 28.4, 68 % (moving 24 % of the time in that run) |

The software scene graph saturates one core offscreen, so walking reaches about 52 instead of 60
frames there; on the host's GPU scene graph the display rate is expected. The CPU cost while it
moves grows about in proportion to the frames (walking measured 25.4 % on the host at 30 fps:
expect roughly 40–50 % at 60 Hz). The owner prefers smoothness over CPU; the host figure is
pending (coordinator).
