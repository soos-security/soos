// PR C of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// sections 7.3, 8 and 11.1): T-GIANT-BRAIN (LEY51) and the giant's photosensitivity bounds
// (LEY53, the parts the item renderer exposes: ripples brighten dim dots only, at most one new
// ring every 450 ms, steady alarm colour, monotonic dim ramps).

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, feed, makeGiantWorld, gstep, grun, ev, enterLive, pull } from "./giant_helpers.mjs";
import { VALENTINE } from "./helpers.mjs";

const LIB = { search: 15000, slowBlink: 8000, doze: 30000, wink: 10000, roll: 20000, yawn: 25000, clock: 15000, knock: 40000, icon: 60000, heart: 40000 };

let last = null;
function observe(w, ms, step = 100) {
  const acts = [];
  let rest = 0;
  let total = 0;
  const end = w.t + ms;
  const G = Core.stageGiant(w.stage);
  for (let t = w.t + step; t <= end; t += step) {
    gstep(w, t);
    const A = G.giant && G.giant.act;
    if (A && A !== last && !(last && last.t0 === A.t0 && last.name === A.name)) {
      last = A;
      acts.push({ name: A.name, t0: A.t0 });
    }
    total++;
    if (!A || A.name === "rest" || A.name === "doze") rest++;
  }
  return { acts, restShare: rest / total };
}

test("LEY51 T-GIANT-BRAIN: 30 minutes without a pointer it rests most of the time, cooldowns hold", () => {
  const w = makeGiantWorld({ keepOut: [{ x: 700, y: 300, w: 400, h: 120, kind: "clock" }] });
  grun(w, 300);
  enterLive(w);
  // Keep it out of deep sleep: a tap every 4 minutes (a glance) is input.
  const G = Core.stageGiant(w.stage);
  const all = [];
  let restShare = 0;
  for (let k = 0; k < 7; k++) {
    const o = observe(w, 4 * 60_000);
    all.push(...o.acts);
    restShare += o.restShare / 7;
    G.giant.lastInput = w.stage.simT;
  }
  assert.ok(restShare >= 0.5, `rest share ${restShare.toFixed(2)}`);
  const lastAt = {};
  let repeats = 0;
  let picks = 0;
  const hist = [];
  for (const a of all) {
    if (a.name === "rest") continue;
    picks++;
    if (lastAt[a.name] !== undefined) assert.ok(a.t0 - lastAt[a.name] >= LIB[a.name] - 1, `${a.name} cooldown`);
    lastAt[a.name] = a.t0;
    if (hist.slice(0, 2).includes(a.name)) repeats++;
    hist.unshift(a.name);
  }
  assert.ok(picks >= 20, `activities picked: ${picks}`);
  assert.ok(repeats / picks < 0.15, `repeats among the last two are rare (${repeats}/${picks})`);
  assert.ok(!all.some((a) => a.name === "heart"), "no heart outside 14 February");
  assert.ok(new Set(all.map((a) => a.name)).size >= 6, "a varied library");
});

test("LEY51 T-GIANT-BRAIN: the heart only on 14 February, the clock only with a clock rectangle", () => {
  const v = makeGiantWorld({ wall: VALENTINE });
  grun(v, 300);
  enterLive(v);
  let heart = false;
  for (let k = 0; k < 10 && !heart; k++) {
    heart = observe(v, 120_000).acts.some((a) => a.name === "heart");
    Core.stageGiant(v.stage).giant.lastInput = v.stage.simT;
  }
  assert.ok(heart, "a heart on 14 February");
  const n = makeGiantWorld();
  grun(n, 300);
  enterLive(n);
  const acts = [];
  for (let k = 0; k < 7; k++) {
    acts.push(...observe(n, 4 * 60_000).acts);
    Core.stageGiant(n.stage).giant.lastInput = n.stage.simT;
  }
  assert.ok(!acts.some((a) => a.name === "clock"), "no clock glance without a clock rectangle");
});

test("LEY51 T-GIANT-BRAIN: pointer reactions (follow, cross-eyed between the eyes, flinch at a rush)", () => {
  const w = makeGiantWorld();
  grun(w, 300);
  enterLive(w);
  const G = Core.stageGiant(w.stage);
  // Follow: the gaze turns to a pointer on the left.
  for (let i = 0; i < 20; i++) gstep(w, w.t + 33, { pointer: { x: 100 + i, y: 540 }, pointerInside: true });
  assert.ok(G.gx < -0.5, `follows to the left (${G.gx.toFixed(2)})`);
  // Cross-eyed: resting between the eyes.
  const geo = G.giantGeom();
  gstep(w, w.t + 33, { pointer: { x: w.surfaceW / 2, y: geo.eyeY }, pointerInside: true });
  // (The jump there is fast: a 700 ms surprise first, then the stare.)
  grun(w, w.t + 1500, 33, () => ({ pointer: { x: w.surfaceW / 2, y: geo.eyeY }, pointerInside: true }));
  assert.ok(G.s.cross > 0.8, `cross-eyed (${G.s.cross.toFixed(2)})`);
  // Flinch: a rush at an eye.
  let flinched = false;
  for (let i = 0; i < 6; i++) {
    gstep(w, w.t + 33, { pointer: { x: 100 + i * 150, y: geo.eyeY }, pointerInside: true });
    if (G.giant.flinchAt) flinched = true;
  }
  assert.ok(flinched, "a rush at an eye flinches");
});

test("LEY53 T-FLASH-GIANT: ripples only brighten dim dots, at most one new ring per 450 ms and 4 alive", () => {
  const w = makeGiantWorld();
  grun(w, 300);
  enterLive(w);
  let maxWaves = 0;
  const G = Core.stageGiant(w.stage);
  const starts = [];
  for (let i = 0; i < 60; i++) {
    const x = 200 + (i % 7) * 200;
    gstep(w, w.t + 100, { events: [ev("press", x, 700, w.t + 50), ev("release", x, 700, w.t + 60)] });
    // Two taps never form a double tap here (200 px apart).
    for (const wv of G.giant.waves) if (!starts.includes(wv.born)) starts.push(wv.born);
    maxWaves = Math.max(maxWaves, G.giant.waves.length);
    const W = Core.stageWall(w.stage);
    for (const cell of W.wave) assert.equal(W.cls[cell], 0, "a ripple dot is a dim dot");
  }
  assert.equal(Core.inspectGiant(w.stage).phase, "live");
  for (let i = 1; i < starts.length; i++) assert.ok(starts[i] - starts[i - 1] >= 450, "one ring per 450 ms");
  assert.ok(maxWaves <= 4, `${maxWaves} rings alive`);
});

test("LEY53 T-FLASH-GIANT: the dim ramps are monotonic each way; the alarm red is steady", () => {
  const w = makeGiantWorld();
  grun(w, 300);
  pull(w, w.surfaceH * 0.5, 300);
  let prev = -1;
  while (Core.inspectGiant(w.stage).phase === "in") {
    gstep(w, w.t + 50);
    const d = Core.stageWall(w.stage).dimRect;
    assert.ok(d >= prev - 1e-9, "the grow darkens monotonically");
    prev = d;
  }
  w.feed = feed("idle", { alarm: true });
  grun(w, w.t + 3000, 33, () => {
    const W = Core.stageWall(w.stage);
    const lit = W.pools.find((p) => p.def.name === "lit");
    if (Core.inspectGiant(w.stage).alarm) assert.equal(lit.tint, "red");
    return {};
  });
  gstep(w, w.t + 33, { keystrokes: 1 });
  prev = 2;
  while (Core.stageMode(w.stage) === "giant") {
    gstep(w, w.t + 33);
    const d = Core.stageWall(w.stage).dimRect;
    assert.ok(d <= prev + 1e-9, "the shrink lightens monotonically");
    prev = d;
  }
});
