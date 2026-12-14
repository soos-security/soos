// LEY8 T-EYES (spec sections 5.3, 5.4, D4): upright capsule eyes kept clear of the module
// edges under 60 s of random input per density (frames sampled at 10 Hz), the pupil at most
// 0.55 rx, and an eye that drifts past the middle is classified whole (both eyes are tested
// for every dot).

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, W, H, DAY, feed, makeCtrl, testRng, isEyeClass } from "./helpers.mjs";

const STATES = ["idle", "idle", "idle", "scanning", "not_recognized", "awaiting_intent"];

/// 60 s of random input at 60 Hz; `sample(t, frame, info)` every 100 ms.
function randomRun(density, seed, sample) {
  const ctrl = makeCtrl({ density, seed });
  const r = testRng(seed * 7919);
  let state = "idle";
  let alarm = false;
  let pointer = null;
  for (let t = 0; t < 60000; t += 16) {
    if (r() < 0.004) state = STATES[Math.floor(r() * STATES.length)];
    if (r() < 0.001) alarm = !alarm;
    if (r() < 0.05) pointer = { x: r() * 1727, y: r() * 400 };
    const input = {
      feed: feed(state, { alarm, remoteView: r() < 0.5 }),
      wall: DAY,
      pointer: pointer ?? undefined,
      pokes: r() < 0.004 ? 1 : 0,
      keystrokes: r() < 0.01 ? 1 + Math.floor(r() * 3) : 0,
      passwordRejected: r() < 0.001 ? 1 : 0,
      unlocking: r() < 0.0005,
    };
    Core.tick(ctrl, t, input);
    if (t % 96 === 0) sample(t, Core.frame(ctrl, t), Core.inspect(ctrl));
  }
}


/// A frame of an intent-forward controller whose eyes are open (no blink, lids up).
function openFrame() {
  const ctrl = makeCtrl();
  for (let t = 0; t < 6000; t += 16) {
    Core.tick(ctrl, t, { feed: feed("awaiting_intent"), wall: DAY });
    const info = Core.inspect(ctrl);
    if (t >= 600 && info.blink === 0 && info.lid < 0.05) {
      const fr = Core.frame(ctrl, t);
      assert.equal(fr.eyes.length, 2, "two eye shapes");
      assert.ok(fr.count > 0, "a frame with dots");
      return fr;
    }
  }
  assert.fail("no open-eyed frame within 6 s");
}

for (const density of [124, 160, 200]) {
  test(`LEY8 T-EYES: upright eyes, pupil bound and no lit dot near the outline at density ${density}`, () => {
    const shape = Core.moduleShape(W, H);
    let frames = 0;
    let lit = 0;
    randomRun(density, density, (t, fr, info) => {
      frames++;
      assert.equal(fr.eyes.length, 2, "two eyes");
      assert.equal(fr.count, fr.cls.length);
      const [left, right] = fr.eyes;
      assert.ok(left.cx < right.cx, "the left eye stays left");
      for (const e of fr.eyes) {
        for (const k of ["cx", "cy", "rx", "ry", "pr"]) {
          assert.ok(Number.isFinite(e[k]), `${k} finite at ${t}`);
        }
        assert.ok(e.pr <= 0.55 * e.rx + 1e-9, `pupil ${e.pr} > 0.55 rx ${e.rx} at ${t}`);
        assert.ok(e.rx <= 0.2 * H + 1e-9 && e.ry <= 0.31 * H + 1e-9, `capsule bounds at ${t}`);
        const deformed = info.expr === "jelly" || info.expr === "squeeze" || info.blink > 0.5;
        if (!deformed) assert.ok(e.ry > e.rx, `upright: ry ${e.ry} <= rx ${e.rx} at ${t} (${info.mood})`);
      }
      const step = fr.step;
      for (let i = 0; i < fr.count; i++) {
        const c = fr.cls[i];
        if (c !== Core.CLASS.ON && c !== Core.CLASS.HEART) continue;
        lit++;
        const x = fr.xs[i];
        const y = fr.ys[i];
        for (const [dx, dy] of [
          [-step, 0],
          [step, 0],
          [0, -step],
          [0, step],
        ]) {
          assert.ok(
            Core.insideModule(x + dx, y + dy, shape),
            `lit dot at ${x.toFixed(1)},${y.toFixed(1)} within one dot of the outline at ${t} ms (${info.mood}/${info.expr})`,
          );
        }
      }
    });
    assert.equal(frames, 625);
    assert.ok(lit > frames * 20, `the eyes are lit (${lit} lit dots over ${frames} frames)`);
  });
}

test("LEY8 T-EYES: the eyes sit left and right of the middle at the spec offsets", () => {
  const ctrl = makeCtrl();
  for (let t = 0; t < 3000; t += 16) Core.tick(ctrl, t, { feed: feed("awaiting_intent"), wall: DAY });
  const fr = Core.frame(ctrl, 3000);
  assert.equal(fr.eyes.length, 2, "two eye shapes");
  const [left, right] = fr.eyes;
  // Centre W / 2 +/- 0.62 H, body offset clamped to +/- 0.35 H horizontally.
  assert.ok(Math.abs(left.cx - (W / 2 - 0.62 * H)) <= 0.35 * H + 1e-9, `left ${left.cx}`);
  assert.ok(Math.abs(right.cx - (W / 2 + 0.62 * H)) <= 0.35 * H + 1e-9, `right ${right.cx}`);
  assert.ok(Math.abs(left.cx + right.cx - W) < 0.1 * H, "symmetrical while looking forward");
  assert.ok(Math.abs(left.ry - right.ry) < 0.05 * H, "symmetrical size");
});

test("LEY8 T-EYES: an eye drifting past the middle is classified whole", () => {
  const fr = openFrame();
  const moved = [
    Object.assign({}, fr.eyes[0], { cx: W / 2, cy: H / 2 }),
    Object.assign({}, fr.eyes[1], { cx: W * 10, cy: H * 10 }),
  ];
  let leftHalf = 0;
  let rightHalf = 0;
  for (let i = 0; i < fr.count; i++) {
    const c = Core.classifyDot(fr.xs[i], fr.ys[i], moved);
    if (!isEyeClass(c)) continue;
    if (fr.xs[i] < W / 2) leftHalf++;
    else rightHalf++;
  }
  assert.ok(leftHalf > 10 && rightHalf > 10, `eye dots ${leftHalf} | ${rightHalf}`);
  assert.ok(Math.abs(leftHalf - rightHalf) <= 0.25 * Math.max(leftHalf, rightHalf), `halves ${leftHalf} | ${rightHalf}`);
  // The same eye mirrored to the right edge of the dots is still whole: classification never
  // assumes an eye stays on its own side.
  const swapped = [moved[1], moved[0]];
  let again = 0;
  for (let i = 0; i < fr.count; i++) if (isEyeClass(Core.classifyDot(fr.xs[i], fr.ys[i], swapped))) again++;
  assert.equal(again, leftHalf + rightHalf, "the order of the eyes does not matter");
});

test("LEY8 T-EYES: classifyDot lights the capsule, darkens the pupil and leaves far dots off", () => {
  const fr = openFrame();
  const e = fr.eyes[0];
  const far = Core.classifyDot(5, 5, fr.eyes);
  assert.ok(far === Core.CLASS.OFF, "a dot far from both eyes is off");
  let on = 0;
  let dark = 0;
  for (let i = 0; i < fr.count; i++) {
    const c = fr.cls[i];
    assert.equal(c, Core.classifyDot(fr.xs[i], fr.ys[i], fr.eyes), "frame.cls is classifyDot of frame.eyes (fx aside)");
    const inside = Math.abs(fr.xs[i] - e.cx) < e.rx * 0.5 && Math.abs(fr.ys[i] - e.cy) < e.ry * 0.3;
    if (inside && c === Core.CLASS.ON) on++;
    if (inside && c === Core.CLASS.EYE_DARK) dark++;
  }
  assert.ok(on > 0, "the capsule is lit");
  assert.ok(dark > 0, "the pupil is dark");
});
