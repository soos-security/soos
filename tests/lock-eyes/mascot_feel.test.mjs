// The padlock companion's lock-screen feel (GitHub #840, owner feedback of 2026-12-16 on main
// 4fc5fe85, Docs/LOCKSCREEN_WIDGET.md section 14.7, walkthrough 427):
//
// - T-FEEL-OVER: with the lock screen's default (clipKeepOut false) the whole companion is drawn,
//   over a keep-out rectangle too; the core default still cuts it (T-PORT-KEEPOUT);
// - T-FEEL-SCAN: a host that reports `scanning` for minutes does not pin it looking up: the look
//   up is bounded, the library resumes, and only a new scan starts another;
// - T-FEEL-SMOOTH: a moving companion is stepped on every display frame (60 Hz) with the real
//   frame time, every step drawn; resting keeps the timer and its drawing gate;
// - T-FEEL-QML: LockEyesEyes.qml wires all three.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as Core from "../../packaging/quickshell/SoosLockEyes/core/index.mjs";
import { LOOK_UP_MAX_MS } from "../../packaging/quickshell/SoosLockEyes/core/mascot.mjs";
import { planFrame, createPlanState } from "../../packaging/quickshell/SoosLockEyes/core/mascot_plan.mjs";

const SW = 1600;
const SH = 1000;
const BAND_W = Math.max(280, Math.min(960, SW * 0.44));
const BAND_H = BAND_W / 7.6;
const FIELD = { x: 600, y: 780, w: 400, h: 44, kind: "field" };
const CLOCK = { x: 560, y: 300, w: 480, h: 130, kind: "clock" };

function make(seed, extra) {
  const m = Core.createMascot(Object.assign({ seed, density: 124, bandW: BAND_W, bandH: BAND_H, surfaceW: SW, surfaceH: SH }, extra || {}));
  assert.equal(Core.mascotStart(m, null, 0), true);
  return m;
}

function run(m, t0, t1, step, input, each) {
  let t = t0;
  for (; t <= t1; t += step) {
    Core.mascotTick(m, t, input(t));
    if (each) each(t);
    if (!Core.mascotActive(m)) break;
  }
  return t;
}

// Shown dots of a plan in screen coordinates (as T-PORT-KEEPOUT computes them).
function shownDots(P) {
  const out = [];
  for (const pool of P.pools) {
    for (let s = 0; s < pool.high; s++) {
      if (pool.shown[s] !== 1) continue;
      const size = pool.size[s];
      const lx = pool.ox + (pool.def.layer ? pool.rx : 0) + pool.x[s] + size / 2;
      const ly = pool.oy + (pool.def.layer ? pool.ry : 0) + pool.y[s] + size / 2;
      let x = lx + P.back.x;
      let y = ly + P.back.y;
      if (pool.def.frame === "body") {
        const a = (P.body.rot * Math.PI) / 180;
        x = P.body.x + Math.cos(a) * lx - Math.sin(a) * ly;
        y = P.body.y + Math.sin(a) * lx + Math.cos(a) * ly;
      }
      out.push([x, y]);
    }
  }
  return out;
}

const inside = (q) => ([x, y]) => x > q.x && x < q.x + q.w && y > q.y && y < q.y + q.h;

// Grabs the companion after 12 s and holds it over the clock's rectangle.
function holdOverClock(m, clipKeepOut) {
  const opt = (o) => (clipKeepOut === undefined ? o : Object.assign({ clipKeepOut }, o));
  let t = run(m, 0, 12000, 33, () => opt({ keepOut: [FIELD, CLOCK] }));
  const w = Core.mascotWalker(m);
  assert.ok(w !== null && w.state === "ground");
  Core.mascotTick(m, t + 33, opt({ keepOut: [FIELD, CLOCK], events: [{ type: "press", x: w.x, y: w.y, t }] }));
  const cx = CLOCK.x + CLOCK.w / 2;
  const cy = CLOCK.y + CLOCK.h / 2;
  t += 66;
  for (let k = 0; k < 40; k++, t += 33) Core.mascotTick(m, t, opt({ keepOut: [FIELD, CLOCK], events: [{ type: "move", x: cx, y: cy, t }] }));
  assert.equal(Core.inspectMascot(m).state, "held");
  return t;
}

test("T-FEEL-OVER: with clipKeepOut false the whole companion is drawn over a keep-out rectangle", () => {
  const off = make(4, { clipKeepOut: false });
  holdOverClock(off);
  const P = Core.mascotFrame(off);
  const dots = shownDots(P);
  const over = dots.filter(inside(CLOCK)).length;
  assert.ok(over > 100, `dots drawn over the clock: ${over}`);
  // Exactly what an uncut plan of the same recorded frame shows, the plate in one piece.
  const full = createPlanState();
  planFrame(full, off.rec.frame, []);
  assert.equal(dots.length, shownDots(full).length, "every dot of the frame is drawn");
  assert.equal(P.plate.pieces.length, full.plate.pieces.length, "the plate is not cut");
  // The same through the per-step input (the QML passes it every step).
  const viaInput = make(4);
  holdOverClock(viaInput, false);
  assert.equal(shownDots(Core.mascotFrame(viaInput)).filter(inside(CLOCK)).length, over);
  // The core default still cuts it (the contract of T-PORT-KEEPOUT).
  const on = make(4);
  holdOverClock(on);
  assert.equal(shownDots(Core.mascotFrame(on)).filter(inside(CLOCK)).length, 0, "the core default hides dots on the rectangle");
});

test("T-FEEL-SCAN: scanning held for 10 minutes: a bounded look up, then the library runs", () => {
  const m = make(7, { clipKeepOut: false });
  let t = run(m, 0, 12000, 33, () => ({ keepOut: [FIELD, CLOCK] }));
  const seen = new Set();
  let lookUpMs = 0;
  let longest = 0;
  let since = null;
  let starts = 0;
  let total = 0;
  t = run(m, t + 33, t + 600000, 33, () => ({ keepOut: [FIELD, CLOCK], band: { mood: "scan", badStreak: 0 } }), (now) => {
    const w = Core.mascotWalker(m);
    if (w === null) return;
    // Test seam: the mockup's own walk home (weighted up after 40 s out) is kept off so the
    // ten minutes are spent out; it is not part of what this test checks.
    w.born = m.simT;
    total += 33;
    if (w.state === "ground" && w.beh) seen.add(w.beh.type);
    const up = w.beh !== null && w.beh.type === "lookUp";
    if (up) {
      lookUpMs += 33;
      if (since === null) {
        since = now;
        starts++;
      }
      longest = Math.max(longest, now - since);
    } else {
      since = null;
    }
  });
  assert.ok(Core.mascotActive(m), "still out after 10 minutes");
  assert.ok(starts >= 1, "the scan starts a look up");
  assert.ok(longest <= LOOK_UP_MAX_MS + 100, `the look up is bounded: ${longest} ms`);
  assert.ok(longest >= 2000, `the look up keeps the mockup's length: ${longest} ms`);
  assert.equal(starts, 1, "the same scan starts no other look up");
  assert.ok(lookUpMs / total < 0.02, `looking up ${((100 * lookUpMs) / total).toFixed(1)} % of the time`);
  assert.ok(seen.size >= 12, `varied behaviours while scanning: ${[...seen].sort().join(" ")}`);
  // A new transition into scan starts a new look up.
  run(m, t, t + 3000, 33, () => ({ keepOut: [FIELD, CLOCK], band: { mood: "idle", badStreak: 0 } }), () => {
    const w = Core.mascotWalker(m);
    if (w !== null) w.born = m.simT;
  });
  let again = false;
  run(m, t + 3033, t + 4500, 33, () => ({ keepOut: [FIELD, CLOCK], band: { mood: "scan", badStreak: 0 } }), () => {
    const w = Core.mascotWalker(m);
    if (w && w.beh && w.beh.type === "lookUp") again = true;
  });
  assert.ok(again, "a new scan looks up again");
});

test("T-FEEL-SMOOTH: a moving companion steps at 60 Hz with every step drawn; at rest the gate holds", () => {
  const m = make(3);
  let t = run(m, 0, 12000, 33, () => ({ keepOut: [FIELD] }));
  // 60 s at 60 Hz with a jittered frame time, as a compositor delivers it.
  let smooth = 0;
  let drawn = 0;
  let moved = 0;
  const seen = new Set();
  for (let k = 1; k <= 3600; k++) {
    const now = t + (k * 1000) / 60 + (k % 3) - 1;
    const before = Core.mascotSmooth(m);
    const i0 = Core.inspectMascot(m);
    const r = Core.mascotTick(m, now, { keepOut: [FIELD], clipKeepOut: false });
    if (!Core.mascotActive(m)) break;
    const i = Core.inspectMascot(m);
    if (before) {
      smooth++;
      if (r === "frame") drawn++;
      if (i.x !== i0.x || i.y !== i0.y || i.rot !== i0.rot) moved++;
      seen.add(i.behaviour);
    }
    Core.mascotWalker(m).born = m.simT;
  }
  assert.ok(smooth > 600, `stepped at the display rate for ${(smooth / 60).toFixed(1)} s (${[...seen].join(" ")})`);
  assert.equal(drawn, smooth, `every display frame of a moving companion is drawn (${drawn}/${smooth})`);
  assert.ok(moved > smooth * 0.5, `it moved on ${moved} display frames`);
  t += 60000;
  // Resting: the timer's interval and the drawing gate of T-PORT-REST, not the display rate.
  const r = make(5);
  t = run(r, 0, 12000, 33, () => ({ keepOut: [FIELD] }));
  const rw = Core.mascotWalker(r);
  if (rw.state === "ground") rw.begin("stand", r.simT, { dur: 1e12 });
  Core.mascotTick(r, t + 50, { keepOut: [FIELD] });
  if (Core.inspectMascot(r).behaviour === "stand") {
    assert.equal(Core.mascotSmooth(r), false, "resting stays on the timer");
    assert.equal(Core.mascotInterval(r), 50);
  }
  // Capped by the watchdog: back to the timer.
  for (let k = 0; k < 5; k++) Core.reportMascotCost(m, 80);
  assert.equal(Core.mascotSmooth(m), false, "a capped companion leaves the display rate");
});

test("T-FEEL-QML: the lock screen draws it whole and on top, and steps it on every display frame", () => {
  const qml = readFileSync(new URL("../../packaging/quickshell/SoosLockEyes/LockEyesEyes.qml", import.meta.url), "utf8");
  assert.match(qml, /property bool clipKeepOut: false/);
  assert.match(qml, /clipKeepOut: root\.clipKeepOut/);
  const scene = qml.slice(qml.indexOf("id: scene"), qml.indexOf("id: scene") + 400);
  const z = Number((scene.match(/\bz: (\d+)/) || [])[1]);
  assert.ok(z >= 100, `the companion's layer is on top (z ${z})`);
  const fa = qml.slice(qml.indexOf("FrameAnimation {"), qml.indexOf("FrameAnimation {") + 600);
  assert.ok(qml.includes("FrameAnimation {"), "a FrameAnimation steps the moving companion");
  assert.match(fa, /root\.portOut && root\.mascotSmooth/);
  assert.match(fa, /root\.step\(Math\.max\(1, Math\.min\(100, motion\.frameTime \* 1000\)\)\)/);
  assert.match(qml, /root\.tickMs > 0 && !motion\.running/, "the timer stops while the display rate steps it");
});
