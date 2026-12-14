// LEY11 T-RM (spec section 5.8, C2): with reduced motion the gaze approaches with k = 5, and
// there is no stretch, shake, hop, jelly, sweep, ripple, spark, darting or jitter; blinks last
// 420 ms (190 ms with full motion); the fifth poke squeezes and never requests the fall.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, feed, makeCtrl, testRng } from "./helpers.mjs";

const STATES = ["idle", "scanning", "not_recognized", "awaiting_intent", "idle"];

/// 60 s of random input; `check(prev, info, dt)` after every tick.
function storm(reduced, check, seed = 5) {
  const ctrl = makeCtrl({ reduced, seed });
  const r = testRng(seed);
  let state = "idle";
  let alarm = false;
  let prev = Core.inspect(ctrl);
  for (let t = 0; t < 60_000; t += 16) {
    if (r() < 0.005) state = STATES[Math.floor(r() * STATES.length)];
    if (r() < 0.002) alarm = !alarm;
    Core.tick(ctrl, t, {
      feed: feed(state, { alarm }),
      wall: DAY,
      pointer: r() < 0.1 ? { x: r() * 1727, y: r() * 600 } : undefined,
      pokes: r() < 0.01 ? 1 : 0,
      keystrokes: r() < 0.02 ? 3 : 0,
      passwordRejected: r() < 0.002 ? 1 : 0,
      unlocking: r() < 0.001,
    });
    const info = Core.inspect(ctrl);
    check(prev, info, t, ctrl);
    prev = info;
  }
  return ctrl;
}

test("LEY11 T-RM: no stretch, shake, hop, ripple, spark, glow, darting or fall with reduced motion", () => {
  let alarmTicks = 0;
  let pokesSeen = 0;
  storm(true, (prev, info, t, ctrl) => {
    assert.equal(info.stretch, 0, `stretch at ${t}`);
    assert.equal(info.shake, 0, `shake at ${t}`);
    assert.equal(info.hop, 0, `hop at ${t}`);
    assert.equal(info.ripples, 0, `ripples at ${t}`);
    assert.equal(info.sparks, 0, `sparks at ${t}`);
    assert.equal(info.fallRequested, false, `fall at ${t}`);
    assert.notEqual(info.expr, "jelly", `jelly at ${t}`);
    if (info.mood === "alarm") {
      alarmTicks++;
      assert.equal(info.tgx, 0, "no darting in the alarm");
      assert.equal(info.tgy, 0, "no darting in the alarm");
    }
    if (info.pokes > 0) pokesSeen++;
    if (t % 480 === 0) assert.ok(Core.frame(ctrl, t).glow.every((g) => g === 0), `glow at ${t}`);
  });
  assert.ok(alarmTicks > 100, "the storm reached the alarm");
  assert.ok(pokesSeen > 0, "the storm poked");
});

test("LEY11 T-RM: the gaze approaches its target with k = 5 at most", () => {
  storm(true, (prev, info, t) => {
    if (!(info.dt > 0)) return;
    const bound = (1 - Math.exp(-5 * info.dt)) + 1e-9;
    assert.ok(
      Math.abs(info.gx - prev.gx) <= Math.abs(info.tgx - prev.gx) * bound + 1e-9,
      `gx moved ${info.gx - prev.gx} towards ${info.tgx} at ${t}`,
    );
    assert.ok(
      Math.abs(info.gy - prev.gy) <= Math.abs(info.tgy - prev.gy) * bound + 1e-9,
      `gy moved ${info.gy - prev.gy} towards ${info.tgy} at ${t}`,
    );
  });
  // Full motion is faster (k = 18 idle, 26 alarm): the same bound fails somewhere.
  let faster = false;
  storm(false, (prev, info) => {
    if (!(info.dt > 0)) return;
    const bound = 1 - Math.exp(-5 * info.dt);
    if (Math.abs(info.gx - prev.gx) > Math.abs(info.tgx - prev.gx) * bound + 1e-6) faster = true;
  });
  assert.ok(faster, "full motion moves faster than k = 5");
});

test("LEY11 T-RM: full motion has stretch, shake and hop where reduced motion has none", () => {
  const peaks = (reduced) => {
    const ctrl = makeCtrl({ reduced });
    const p = { stretch: 0, shake: 0, hop: 0 };
    for (let t = 0; t < 9000; t += 16) {
      Core.tick(ctrl, t, {
        feed: feed(),
        wall: DAY,
        // Fast pointer jumps from edge to edge (gaze saccades), a wrong password, an unlock.
        pointer: t < 3000 ? { x: (Math.floor(t / 400) % 2) * 1727, y: 100 } : undefined,
        passwordRejected: t === 3504 ? 1 : 0,
        unlocking: t === 6000,
      });
      const info = Core.inspect(ctrl);
      assert.ok(info.stretch <= 0.28 + 1e-9, `stretch ${info.stretch} over 0.28`);
      p.stretch = Math.max(p.stretch, info.stretch);
      p.shake = Math.max(p.shake, Math.abs(info.shake));
      p.hop = Math.max(p.hop, info.hop);
    }
    return p;
  };
  const full = peaks(false);
  assert.ok(full.stretch > 0.02, `stretch ${full.stretch}`);
  assert.ok(full.shake > 0.05, `head shake ${full.shake}`);
  assert.ok(full.hop > 0.1, `hop ${full.hop}`);
  assert.deepEqual(peaks(true), { stretch: 0, shake: 0, hop: 0 });
});

/// The durations (ms) of the blink episodes (blink > 0) of an idle controller over 30 s.
function blinkDurations(reduced) {
  const ctrl = makeCtrl({ reduced, seed: 9 });
  const runs = [];
  let since = null;
  for (let t = 0; t < 30_000; t += 5) {
    Core.tick(ctrl, t, { feed: feed(), wall: DAY, keystrokes: t % 5000 === 0 ? 1 : 0 });
    const b = Core.inspect(ctrl).blink;
    if (b > 0 && since === null) since = t;
    if (b === 0 && since !== null) {
      runs.push(t - since);
      since = null;
    }
  }
  return runs;
}

test("LEY11 T-RM: blinks last 420 ms with reduced motion and 190 ms otherwise", () => {
  const slow = blinkDurations(true);
  assert.ok(slow.length >= 3, `blinks: ${slow}`);
  for (const d of slow) assert.ok(d >= 400 && d <= 440 * 2 + 280, `reduced blink of ${d} ms`);
  assert.ok(slow.some((d) => d >= 400 && d <= 440), `a single reduced blink of about 420 ms: ${slow}`);
  const fast = blinkDurations(false);
  assert.ok(fast.length >= 3, `blinks: ${fast}`);
  for (const d of fast) assert.ok(d >= 175, `blink of ${d} ms`);
  assert.ok(fast.some((d) => d >= 175 && d <= 205), `a single blink of about 190 ms: ${fast}`);
});

test("LEY11 T-RM: the fifth poke squeezes and never requests the fall", () => {
  const ctrl = makeCtrl({ reduced: true });
  const times = [1008, 1504, 2000, 2496, 2992];
  const after = [];
  for (let t = 0; t < 3500; t += 16) {
    Core.tick(ctrl, t, { feed: feed(), wall: DAY, pokes: times.includes(t) ? 1 : 0 });
    if (times.includes(t)) after.push(Core.inspect(ctrl));
  }
  assert.equal(after[4].expr, "squeeze");
  assert.ok(after.every((s) => !s.fallRequested));
  assert.ok(after.every((s) => s.expr !== "jelly"), "no jelly wobble with reduced motion");
});
