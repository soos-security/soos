// E-LEY3 (the cost gate of PR A, failed on the owner's host at +30 % to +78 % of one core):
// the band repaints only what changed. A frame identical on screen paints nothing; the calm
// moods coalesce tiny changes and cap the paint rate; a partial repaint uses the painter
// whitelist, keeps its strips inside the module, never cuts a dot, puts every edge on the
// device pixel grid, and draws each dot of its strips exactly once; the sleeping "z" moves in
// 500 ms steps; the bounded classification of frame() equals classifyDot.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { Core, makeCtrl, feed, DAY, recordingContext, testRng } from "./helpers.mjs";

const PIXELS = [1, 0.5, 1 / 1.5];

function run(ctrl, from, to, step, inputAt = () => ({})) {
  let t = from;
  for (; t < to; t += step) Core.tick(ctrl, t, { feed: feed(), wall: DAY, ...inputAt(t) });
  return t;
}

test("E-LEY3: an unchanged frame plans no paint; the first plan is full", () => {
  const ctrl = makeCtrl();
  run(ctrl, 0, 2000, 50);
  const fr = Core.frame(ctrl, 2000);
  const first = Core.planPaint(ctrl, fr, 2000, 0.5);
  assert.equal(first.full, true, "a fresh canvas is painted whole");
  Core.paintedFrame(ctrl, fr, 2000);
  assert.equal(Core.planPaint(ctrl, Core.frame(ctrl, 2000), 2000, 0.5), null, "nothing changed");
  Core.invalidatePaint(ctrl);
  assert.equal(Core.planPaint(ctrl, Core.frame(ctrl, 2000), 2000, 0.5).full, true);
});

test("E-LEY3: calm moods paint at most 15 times a second and asleep at most 3", () => {
  for (const px of PIXELS) {
    const ctrl = makeCtrl({ W: 845, H: 845 / 7.6 });
    let t = 0;
    const paints = { idle: [], sleep: [] };
    while (t < 60000) {
      t += Core.frameInterval(ctrl, t) || 100;
      Core.tick(ctrl, t, { feed: feed(), wall: DAY });
      const fr = Core.frame(ctrl, t);
      const plan = Core.planPaint(ctrl, fr, t, px);
      const mood = Core.inspect(ctrl).mood;
      if (plan !== null) {
        Core.paintedFrame(ctrl, fr, t);
        if (paints[mood]) paints[mood].push(t);
      }
    }
    for (let i = 1; i < paints.idle.length; i++) {
      assert.ok(paints.idle[i] - paints.idle[i - 1] >= 66, `idle paints ${paints.idle[i - 1]} and ${paints.idle[i]}`);
    }
    const sleepSpan = paints.sleep.length > 1 ? (paints.sleep.at(-1) - paints.sleep[0]) / 1000 : 0;
    assert.ok(sleepSpan > 20, "the run sleeps");
    assert.ok(paints.sleep.length / sleepSpan <= 3, `${paints.sleep.length} sleep paints in ${sleepSpan} s`);
  }
});

test("E-LEY3: partial repaints stay inside the module, on the pixel grid, never cut a dot", () => {
  for (const px of PIXELS) {
    for (const density of [124, 160, 200]) {
      const ctrl = makeCtrl({ density, seed: density });
      const r = testRng(density);
      let partials = 0;
      let t = 0;
      while (t < 40000) {
        t += Core.frameInterval(ctrl, t) || 100;
        const inp = { feed: feed(), wall: DAY };
        if (r() < 0.01) inp.pointer = { x: r() * 1700, y: r() * 900 };
        Core.tick(ctrl, t, inp);
        const fr = Core.frame(ctrl, t);
        const plan = Core.planPaint(ctrl, fr, t, px);
        if (plan === null) continue;
        const sink = [];
        if (plan.full) Core.paintBand(recordingContext(sink), fr);
        else {
          partials++;
          Core.paintPartial(recordingContext(sink), fr, plan);
          const shape = Core.moduleShape(fr.W, fr.H);
          for (const q of plan.rects) {
            for (const v of [q.x0, q.x1, q.y0, q.cy1]) {
              assert.ok(Math.abs(v / px - Math.round(v / px)) < 1e-6, `edge ${v} on the ${px} grid`);
            }
            for (const [x, y] of [[q.x0, q.y0], [q.x1, q.y0], [q.x0, q.y1], [q.x1, q.y1]]) {
              assert.ok(Core.insideModule(x, y, shape), `corner ${x},${y} inside the module`);
            }
            for (let i = 0; i < fr.count; i++) {
              const dx = Math.min(Math.abs(fr.xs[i] - q.x0), Math.abs(fr.xs[i] - q.x1));
              const dy = Math.min(Math.abs(fr.ys[i] - q.y0), q.y1 < fr.H ? Math.abs(fr.ys[i] - q.y1) : Infinity);
              const inX = fr.xs[i] > q.x0 - fr.dotR && fr.xs[i] < q.x1 + fr.dotR;
              const inY = fr.ys[i] > q.y0 - fr.dotR && fr.ys[i] < q.y1 + fr.dotR;
              if (inX && inY) assert.ok(dx >= fr.dotR - 1e-6 || dy >= fr.dotR - 1e-6 || (fr.xs[i] > q.x0 && fr.xs[i] < q.x1 && fr.ys[i] > q.y0 && fr.ys[i] < q.y1), `dot ${i} cut by a strip edge`);
            }
          }
          // Each dot centre inside a strip gets exactly one dot arc of radius dotR.
          const inside = (x, y) => plan.rects.some((q) => x > q.x0 && x < q.x1 && y > q.y0 && y < q.y1);
          const dotArcs = sink.filter(([n, a]) => n === "arc" && Math.abs(a[2] - fr.dotR) < 1e-9);
          let expected = 0;
          for (let i = 0; i < fr.count; i++) if (inside(fr.xs[i], fr.ys[i])) expected++;
          assert.equal(dotArcs.length, expected, "one arc per dot of the strips");
          assert.ok(sink.filter(([n]) => n === "fill").length <= 16);
        }
        Core.paintedFrame(ctrl, fr, t);
      }
      assert.ok(partials > 10, `partial repaints happen (${partials}) at density ${density}, pixel ${px}`);
    }
  }
});

test("E-LEY3: the bounded classification of frame() equals classifyDot", () => {
  const ctrl = makeCtrl({ density: 200 });
  const r = testRng(7);
  const states = ["idle", "scanning", "not_recognized", "awaiting_intent"];
  for (let t = 0; t < 30000; t += 33) {
    const inp = { feed: feed(states[Math.floor(r() * 4)], { alarm: r() < 0.1 }), wall: DAY };
    if (r() < 0.05) inp.pokes = 1 + Math.floor(r() * 4);
    if (r() < 0.05) inp.passwordRejected = 1;
    Core.tick(ctrl, t, inp);
    if (t % 330 !== 0) continue;
    const fr = Core.frame(ctrl, t);
    for (let i = 0; i < fr.count; i++) {
      assert.equal(fr.cls[i], Core.classifyDot(fr.xs[i], fr.ys[i], fr.eyes), `dot ${i} at ${t}`);
    }
  }
});

test("E-LEY3: the QML repaints only on a planned change", () => {
  const qml = readFileSync(new URL("../../packaging/quickshell/SoosLockEyes/LockEyesEyes.qml", import.meta.url), "utf8");
  assert.ok(qml.includes("Core.planPaint("), "step() plans the paint");
  assert.ok(/if \(root\.plan !== null\)\s*band\.requestPaint\(\)/.test(qml), "no plan, no paint");
  assert.ok(qml.includes("Core.paintPartial("), "partial repaints");
  assert.ok(qml.includes("Core.paintedFrame("), "the canvas state is recorded after a paint");
});
