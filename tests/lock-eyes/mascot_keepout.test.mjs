// PR B1a of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// revision 3, section 3.4, owner ruling O2, plan-evaluator finding 15): LEY28 T-KEEPOUT.
//
// The companion keeps the locker's rectangles clear (the field, the status line, the clock and
// the bottom row of controls): at most 4 rectangles, invalid ones dropped, any kind other than
// "field" or "clock" (missing or "" included) is a plain keep-out rectangle, and the central
// 50 % x 50 % rectangle is the default when none is valid. Behaviour: a walker standing on the
// floor never overlaps a rectangle grown by one dot pitch (after a 3 s grace to walk out of one
// it landed in). Paint: every companion frame ends by clearing every rectangle.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, SW, SH, makeWorld, stepWorld, fallen, intersects, grow, testRng, run, press, moveTo, releaseAt } from "./mascot_helpers.mjs";
import { recordingContext } from "./helpers.mjs";

const DEFAULT = { x: 0.25 * SW, y: 0.25 * SH, w: 0.5 * SW, h: 0.5 * SH };

function near(a, b, tol = 0.5) {
  return Math.abs(a.x - b.x) <= tol && Math.abs(a.y - b.y) <= tol && Math.abs(a.w - b.w) <= tol && Math.abs(a.h - b.h) <= tol;
}

test("LEY28 T-KEEPOUT: validation - at most 4, invalid dropped, plain kinds, default central rectangle", () => {
  const w = makeWorld();
  fallen(w);
  const t0 = w.t + 33;
  stepWorld(w, t0, { keepOut: [] });
  let k = Core.inspectStage(w.stage).keepOut;
  assert.equal(k.length, 1, "the default when none is given");
  assert.ok(near(k[0], DEFAULT), JSON.stringify(k[0]));

  stepWorld(w, t0 + 33, {
    keepOut: [
      { x: NaN, y: 0, w: 10, h: 10 },
      { x: 0, y: 0, w: -5, h: 10 },
      { x: 0, y: 0, w: 10, h: 0 },
      { x: 0, y: Infinity, w: 10, h: 10 },
      null,
      "field",
    ],
  });
  k = Core.inspectStage(w.stage).keepOut;
  assert.equal(k.length, 1, "only invalid entries: the default");
  assert.ok(near(k[0], DEFAULT));

  const six = [
    { x: 600, y: 500, w: 500, h: 60, kind: "field" },
    { x: 700, y: 200, w: 300, h: 120, kind: "clock" },
    { x: 650, y: 380, w: 420, h: 300, kind: "" },
    { x: 100, y: 900, w: 1500, h: 60 },
    { x: 0, y: 0, w: 10, h: 10, kind: "field" },
    { x: 20, y: 20, w: 10, h: 10 },
  ];
  stepWorld(w, t0 + 66, { keepOut: six });
  k = Core.inspectStage(w.stage).keepOut;
  assert.equal(k.length, 4, "the first 4");
  for (let i = 0; i < 4; i++) assert.ok(near(k[i], six[i]), `rect ${i}`);
  assert.equal(k[0].kind, "field");
  assert.equal(k[1].kind, "clock");
  assert.ok(k[2].kind !== "field" && k[2].kind !== "clock", "an empty kind is a plain rectangle");
  assert.ok(k[3].kind !== "field" && k[3].kind !== "clock", "a missing kind is a plain rectangle");
  stepWorld(w, t0 + 99, { keepOut: [{ x: 1, y: 2, w: 3, h: 4, kind: "weird" }, { x: 5, y: 6, w: 7, h: 8, kind: 42 }] });
  k = Core.inspectStage(w.stage).keepOut;
  assert.equal(k.length, 2);
  for (const r of k) assert.ok(r.kind !== "field" && r.kind !== "clock");
});

/// Runs 10 simulated minutes of the free companion with `keepOut`; returns the ground frames
/// checked. Asserts the behaviour guarantee on every frame after the grace.
function freeRun(seed, keepOut, minutes = 10) {
  const w = makeWorld({ seed });
  let t = fallen(w, 50, 30_000, () => ({ keepOut }));
  const end = t + minutes * 60_000;
  let groundSince = -1;
  let checked = 0;
  let falls = 0;
  for (; t < end; t += 50) {
    stepWorld(w, t, { keepOut });
    const s = Core.inspectStage(w.stage);
    if (s.mode !== "companion") {
      // It went home: poke it down again.
      run(w, t + 50, t + 3300, 50, [], () => ({ keepOut }));
      t += 3300;
      const p = { x: SW / 2, y: w.bandH * 0.35 };
      const evs = [];
      for (let i = 0; i < 5; i++) evs.push({ type: "press", x: p.x, y: p.y, t: t + 100 + i * 500 }, { type: "release", x: p.x, y: p.y, t: t + 160 + i * 500 });
      run(w, t, t + 3300, 50, evs, () => ({ keepOut }));
      t += 3300;
      falls++;
      groundSince = -1;
      continue;
    }
    if (s.walker.state !== "ground") {
      groundSince = -1;
      continue;
    }
    if (groundSince < 0) groundSince = t;
    if (t - groundSince < 3000) continue;
    assert.ok(s.pitch > 0 && Number.isFinite(s.pitch), `pitch ${s.pitch}`);
    const used = s.keepOut;
    for (const r of used) {
      assert.ok(!intersects(s.walker.bbox, grow(r, s.pitch)), `seed ${seed}: walker ${JSON.stringify(s.walker.bbox)} (${s.walker.behaviour}) inside ${JSON.stringify(r)} at ${t}`);
    }
    checked++;
  }
  return { checked, falls };
}

test("LEY28 T-KEEPOUT: the bottom row and a field rectangle stay clear over 10 simulated minutes", () => {
  const keepOut = [
    { x: 0.35 * SW, y: 0.45 * SH, w: 0.3 * SW, h: 0.08 * SH, kind: "field" },
    { x: 0.3 * SW, y: 0.9 * SH, w: 0.45 * SW, h: 0.1 * SH, kind: "" },
  ];
  const r = freeRun(11, keepOut);
  assert.ok(r.checked > 2000, `${r.checked} ground frames checked`);
});

test("LEY28 T-KEEPOUT: random keep-out sets (0-4 rectangles, invalid ones mixed in) over 10 simulated minutes", () => {
  const rnd = testRng(28);
  for (let run_ = 0; run_ < 3; run_++) {
    const n = Math.floor(rnd() * 5);
    const keepOut = [];
    for (let i = 0; i < n; i++) {
      if (rnd() < 0.2) {
        keepOut.push({ x: NaN, y: 1, w: 1, h: 1 });
        continue;
      }
      const w = (0.05 + rnd() * 0.25) * SW;
      const h = (0.03 + rnd() * 0.2) * SH;
      // Inside x in [0.1 W, 0.75 W]: the right quarter of the floor always stays free.
      keepOut.push({ x: 0.1 * SW + rnd() * (0.65 * SW - w), y: (0.3 + rnd() * 0.7) * (SH - h), w, h, kind: ["field", "clock", "", undefined][Math.floor(rnd() * 4)] });
    }
    const r = freeRun(100 + run_, keepOut);
    assert.ok(r.checked > 1000, `run ${run_}: ${r.checked} ground frames`);
  }
});

test("LEY28 T-KEEPOUT: a walker dropped onto a rectangle walks off it", () => {
  const keepOut = [{ x: 0.3 * SW, y: 0.88 * SH, w: 0.4 * SW, h: 0.12 * SH, kind: "" }];
  const w = makeWorld({ seed: 5 });
  let t = fallen(w, 33, 30_000, () => ({ keepOut }));
  const s = Core.inspectStage(w.stage);
  // Carry it above the middle of the rectangle and let it go.
  const evs = [press(s.walker.x, s.walker.y, t + 50), moveTo(SW / 2, SH * 0.7, t + 300), moveTo(SW / 2, SH * 0.7, t + 600), releaseAt(SW / 2, SH * 0.7, t + 610)];
  t = run(w, t, t + 2000, 33, evs, () => ({ keepOut }));
  let clearAt = -1;
  for (const end = t + 20_000; t < end; t += 33) {
    stepWorld(w, t, { keepOut });
    const q = Core.inspectStage(w.stage);
    if (q.walker && q.walker.state === "ground" && !intersects(q.walker.bbox, grow(keepOut[0], q.pitch))) {
      clearAt = t;
      break;
    }
  }
  assert.ok(clearAt > 0, "it left the rectangle");
});

test("LEY28 T-KEEPOUT: every companion frame ends by clearing every keep-out rectangle", () => {
  const keepOut = [
    { x: 600, y: 500, w: 500, h: 60, kind: "field" },
    { x: 700, y: 200, w: 300, h: 120, kind: "clock" },
    { x: 100, y: 900, w: 300, h: 60, kind: "" },
  ];
  const w = makeWorld();
  let t = fallen(w, 33, 30_000, () => ({ keepOut }));
  for (let i = 0; i < 40; i++, t += 33) {
    stepWorld(w, t, { keepOut });
    const sink = [];
    Core.paintStage(recordingContext(sink), Core.stageFrame(w.stage, t));
    let lastDraw = -1;
    for (let k = 0; k < sink.length; k++) if (["fill", "fillRect", "stroke"].includes(sink[k][0])) lastDraw = k;
    assert.ok(lastDraw >= 0, "the frame drew something");
    const clears = sink.slice(lastDraw + 1).filter(([name]) => name === "clearRect").map(([, a]) => ({ x: a[0], y: a[1], w: a[2], h: a[3] }));
    for (const r of keepOut) {
      assert.ok(clears.some((c) => c.x <= r.x + 0.5 && c.y <= r.y + 0.5 && c.x + c.w >= r.x + r.w - 0.5 && c.y + c.h >= r.y + r.h - 0.5),
        `frame ${i}: no final clearRect covers ${JSON.stringify(r)}`);
    }
  }
  // The default rectangle is cleared too when the locker gives none.
  stepWorld(w, t, { keepOut: [] });
  const sink = [];
  Core.paintStage(recordingContext(sink), Core.stageFrame(w.stage, t));
  const clears = sink.filter(([name]) => name === "clearRect").map(([, a]) => ({ x: a[0], y: a[1], w: a[2], h: a[3] }));
  assert.ok(clears.some((c) => near(c, DEFAULT, 1)), "the default rectangle is cleared");
});
