// PR C of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// sections 7.2, 7.5, 9.1-9.3 and 11.1): T-WALL (LEY50), T-WALL-INCR (LEY52), T-GIANT-FAULT
// (LEY49), T-PACE-GIANT (LEY54), determinism and bounds of the pinned wall renderer.
//
// The renderer is the GPU dot renderer of PR #847 (pooled QtQuick Images), so "the incremental
// path equals a full repaint" is checked on the item model: the change records of every frame,
// applied to a model of the QML items, must give exactly the items a full classification of
// that frame shows (membership, lit and pink dots, their places), and a pinned live wall must
// write (almost) nothing.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, feed, makeGiantWorld, gstep, grun, ev, enterLive, pull, trng } from "./giant_helpers.mjs";
import { REC, M_X, M_Y, M_SIZE, M_OPACITY, M_SHOW, M_HIDE } from "../../packaging/quickshell/SoosLockEyes/core/mascot_plan.mjs";
import { quadRow } from "../../packaging/quickshell/SoosLockEyes/core/wall.mjs";

/// A model of the QML items of every wall pool: the change records applied as LockEyesEyes.qml
/// applies them.
function itemModel() {
  return Core.WALL_POOLS.map(() => new Map());
}
function apply(model, wall) {
  let writes = 0;
  if (wall === null) return 0;
  wall.pools.forEach((pool, p) => {
    const items = model[p];
    for (let k = 0; k < pool.nChanges; k++) {
      const o = k * REC;
      const c = pool.changes;
      const slot = c[o];
      const mask = c[o + 5];
      const it = items.get(slot) || { visible: false, x: 0, y: 0, size: 0, opacity: 1 };
      items.set(slot, it);
      writes++;
      if (mask & M_HIDE) {
        it.visible = false;
        continue;
      }
      if (mask & M_X) it.x = c[o + 1];
      if (mask & M_Y) it.y = c[o + 2];
      if (mask & M_SIZE) it.size = c[o + 3];
      if (mask & M_OPACITY) it.opacity = c[o + 4];
      if (mask & M_SHOW) it.visible = true;
    }
    pool.nChanges = 0;
  });
  return writes;
}
function visibleIn(model, name) {
  const p = Core.WALL_POOLS.findIndex((d) => d.name === name);
  return [...model[p].values()].filter((i) => i.visible);
}

/// The full oracle of one frame: every lattice dot inside the outline and its class.
function oracle(w) {
  const G = Core.stageGiant(w.stage);
  const view = G.wallView(w.stage.simT);
  const wall = Core.stageWall(w.stage);
  const p = view.pitch;
  const inside = [];
  const lit = new Map();
  const OFF = 16;
  for (let lj = 0; lj < wall.nr; lj++) {
    const Y = view.gy0 + (lj - OFF) * p;
    if (Y < 0 || Y > w.surfaceH) continue;
    for (let li = 0; li < wall.nc; li++) {
      const X = view.gx0 + (li - OFF) * p;
      if (X < 0 || X > w.surfaceW) continue;
      let ok = true;
      for (let i = 0; i < 4; i++) {
        const a = view.q4[i];
        const b = view.q4[(i + 1) % 4];
        if ((b[0] - a[0]) * (Y - a[1]) - (b[1] - a[1]) * (X - a[0]) < 0) ok = false;
      }
      if (!ok) continue;
      const cell = lj * wall.nc + li;
      inside.push(cell);
      const c = view.classify(X, Y);
      if (c !== 0) lit.set(cell, c);
    }
  }
  return { inside, lit, view };
}

test("LEY50 T-WALL: pitch and dot cap at 1280x720, 1920x1080 and 3840x2160", () => {
  for (const [sw, sh] of [[1280, 720], [1920, 1080], [3840, 2160], [1600, 1000]]) {
    const p = Core.wallPitch(sw, sh);
    assert.ok(Math.abs(p - Math.max(6, sw / 112)) < 1e-9 || p > sw / 112, `${sw}: the mockup's pitch, raised only to cap`);
    const w = makeGiantWorld({ surfaceW: sw, surfaceH: sh });
    grun(w, 300);
    enterLive(w);
    const dots = Core.stageWall(w.stage).shownDots;
    assert.ok(dots <= 12000, `${sw}x${sh}: ${dots} <= 12000`);
    assert.ok(dots > 3000, `${sw}x${sh}: a full wall (${dots})`);
    assert.equal(Core.stageWall(w.stage).dropped, 0, `${sw}x${sh}: no lattice dot dropped`);
  }
});

test("LEY50 T-WALL: the live wall is pinned (lattice origin and scale constant), only eyes change", () => {
  const w = makeGiantWorld();
  grun(w, 300);
  enterLive(w);
  const W = Core.stageWall(w.stage);
  const ref = { x: W.lattice.x, y: W.lattice.y, s: W.lattice.scale, plate: W.plate.version };
  let dimWrites = 0;
  const dimP = Core.WALL_POOLS.findIndex((d) => d.name === "dim");
  for (let i = 0; i < 600; i++) {
    gstep(w, w.t + 33, i % 50 === 0 ? { pointer: { x: 300 + i, y: 400 }, pointerInside: true } : {});
    dimWrites += W.pools[dimP].nChanges;
    assert.equal(W.lattice.x, ref.x);
    assert.equal(W.lattice.y, ref.y);
    assert.equal(W.lattice.scale, ref.s);
  }
  assert.equal(dimWrites, 0, "no dim dot written while live");
  assert.equal(W.plate.version, ref.plate, "the outline is not rebuilt while live");
  assert.ok(Math.abs(W.lattice.scale - 1) < 1e-12, "live items at scale 1");
});

test("LEY52 T-WALL-INCR: after random scripts the items equal a full classification of the frame", () => {
  for (const seed of [1, 2, 3]) {
    const rnd = trng(seed);
    const w = makeGiantWorld({ seed });
    const model = itemModel();
    grun(w, 300);
    // The pull, step by step, every frame applied to the item model.
    const px = w.surfaceW / 2;
    const py = w.bandH * 0.35;
    for (let k = 0; k <= 12; k++) {
      const t = w.t + 33;
      const type = k === 0 ? "press" : k === 12 ? "release" : "move";
      gstep(w, t, { events: [ev(type, px, py + k * 45, t - 3)] });
      apply(model, Core.stageWall(w.stage));
    }
    assert.equal(Core.stageMode(w.stage), "giant");
    for (let i = 0; i < 400; i++) {
      const input = {};
      if (rnd() < 0.3) {
        input.pointer = { x: rnd() * w.surfaceW, y: rnd() * w.surfaceH };
        input.pointerInside = true;
      }
      const g = Core.inspectGiant(w.stage);
      if (g.phase === "live" && rnd() < 0.05) {
        const x = rnd() * w.surfaceW;
        const y = rnd() * w.surfaceH;
        input.events = [ev("press", x, y, w.t + 1), ev("release", x, y, w.t + 5)];
      }
      if (rnd() < 0.01) w.feed = feed("idle", { alarm: rnd() < 0.5 });
      gstep(w, w.t + 33, input);
      apply(model, Core.stageWall(w.stage));
      if (Core.stageMode(w.stage) !== "giant") break;
      if (i % 20 !== 0) continue;
      const o = oracle(w);
      const W = Core.stageWall(w.stage);
      // Membership: the dim items shown are the lattice dots inside the outline.
      assert.equal(visibleIn(model, "dim").length, o.inside.length, `seed ${seed} step ${i}: dim count`);
      for (const cell of o.inside) assert.ok(W.dimSlot[cell] >= 0, `dot ${cell} inside has its item`);
      // Lit and pink: exactly the oracle's, each item at its dot.
      const lit = visibleIn(model, "lit").length + visibleIn(model, "pink").length;
      assert.equal(lit, o.lit.size, `seed ${seed} step ${i}: lit count`);
      assert.equal(visibleIn(model, "halo").length, o.lit.size, "one halo per lit dot");
      for (const [cell, c] of o.lit) {
        assert.equal(W.cls[cell], c, `dot ${cell} class`);
        const pool = c === 1 ? "lit" : "pink";
        const it = model[Core.WALL_POOLS.findIndex((d) => d.name === pool)].get(W.litSlot[cell]);
        const li = cell % W.nc;
        const lj = (cell - li) / W.nc;
        assert.ok(it && it.visible, "its item is shown");
        assert.ok(Math.abs(it.x + it.size / 2 - W.ref * (li + 0.5)) < 1e-6 && Math.abs(it.y + it.size / 2 - W.ref * (lj + 0.5)) < 1e-6, "at its dot");
      }
    }
  }
});

test("LEY52 T-WALL-INCR: a resting live wall writes few items per frame; morph frames stay bounded", () => {
  const w = makeGiantWorld();
  grun(w, 300);
  pull(w, w.surfaceH * 0.5, 300);
  let maxMorph = 0;
  for (let t = w.t + 33; Core.inspectGiant(w.stage).phase !== "live"; t += 50) {
    gstep(w, t);
    const W = Core.stageWall(w.stage);
    maxMorph = Math.max(maxMorph, W.pools.reduce((a, p) => a + p.nChanges, 0));
  }
  assert.ok(maxMorph <= 12000, `morph frame writes ${maxMorph}`);
  let total = 0;
  let frames = 0;
  for (let i = 0; i < 300; i++) {
    gstep(w, w.t + 66);
    total += Core.stageWall(w.stage).pools.reduce((a, p) => a + p.nChanges, 0);
    frames++;
  }
  assert.ok(total / frames < 120, `resting: ${(total / frames).toFixed(1)} writes per frame`);
});

test("LEY50 T-WALL: the outline morphs by parameters (a convex quad, rows as ranges)", () => {
  const q4 = [[10, 0], [110, 0], [90, 50], [30, 50]];
  const r = quadRow(q4, 25);
  assert.ok(Math.abs(r[0] - 20) < 1e-9 && Math.abs(r[1] - 100) < 1e-9, `${r}`);
  const out = quadRow(q4, 60);
  assert.ok(!(out[0] <= out[1]) || out[0] > 1e9, "below the quad: empty");
});

test("LEY49 T-GIANT-FAULT: an exception in the giant removes the wall at once and faults the stage", () => {
  const w = makeGiantWorld();
  grun(w, 300);
  enterLive(w);
  Core.stageGiant(w.stage).wallView = () => {
    throw new Error("injected");
  };
  gstep(w, w.t + 33);
  assert.equal(Core.stageFaulted(w.stage), true);
  assert.equal(Core.stageMode(w.stage), "notch");
  assert.equal(Core.wallShown(w.stage), false);
  assert.equal(Core.stageWall(w.stage).shownDots, 0, "no wall drawn");
});

test("LEY49 T-GIANT-FAULT: slow frames: pitch x1.5, then 15 fps, then the wall goes; one 300 ms frame removes it", () => {
  const w = makeGiantWorld();
  grun(w, 300);
  enterLive(w);
  const before = Core.stageWall(w.stage).shownDots;
  for (let i = 0; i < 5; i++) Core.reportStageCost(w.stage, 60);
  assert.equal(Core.inspectGiant(w.stage).pitchScale, 1.5);
  grun(w, w.t + 300);
  assert.ok(Core.stageWall(w.stage).shownDots < before * 0.6, "fewer dots");
  for (let i = 0; i < 5; i++) Core.reportStageCost(w.stage, 60);
  assert.ok(Core.stageInterval(w.stage, w.t) >= 66, "15 fps");
  for (let i = 0; i < 5; i++) Core.reportStageCost(w.stage, 60);
  assert.equal(Core.stageMode(w.stage), "notch", "removed at once");
  assert.equal(Core.wallShown(w.stage), false);
  const s = makeGiantWorld();
  grun(s, 300);
  enterLive(s);
  Core.reportStageCost(s.stage, 300);
  assert.equal(Core.stageMode(s.stage), "notch", "one 300 ms frame removes it");
  assert.equal(Core.wallShown(s.stage), false);
});

test("LEY54 T-PACE-GIANT: 50 ms while it grows, 33 ms with a pointer, 66 ms at rest, 0 in deep sleep; a key in deep sleep exits at once", () => {
  const w = makeGiantWorld();
  grun(w, 300);
  pull(w, w.surfaceH * 0.5, 300);
  assert.equal(Core.stageInterval(w.stage, w.t), 50);
  grun(w, w.t + 3000);
  gstep(w, w.t + 33, { pointer: { x: 400, y: 300 }, pointerInside: true });
  assert.equal(Core.stageInterval(w.stage, w.t), 33);
  const seen = new Set();
  const end = w.t + 330_000;
  for (let t = w.t + 66; t <= end; t += 66) {
    gstep(w, t);
    seen.add(Core.stageInterval(w.stage, t));
  }
  assert.ok(seen.has(66), "rest at 66 ms");
  const g = Core.inspectGiant(w.stage);
  assert.equal(g.deep, true, "deep sleep after 300 s without input");
  assert.equal(Core.stageInterval(w.stage, w.t), 0, "the timer stops");
  gstep(w, w.t, { keystrokes: 1 });
  assert.equal(Core.inspectGiant(w.stage).phase, "out", "a key (step(0)) still shrinks it at once");
});

test("LEY50 determinism: the same seed and inputs give the same wall, item for item", () => {
  const run = () => {
    const w = makeGiantWorld({ seed: 11 });
    const model = itemModel();
    grun(w, 300);
    pull(w, w.surfaceH * 0.5, 300);
    const rnd = trng(3);
    for (let i = 0; i < 900; i++) {
      gstep(w, w.t + 33, rnd() < 0.2 ? { pointer: { x: rnd() * 1900, y: rnd() * 1000 }, pointerInside: true } : {});
      apply(model, Core.stageWall(w.stage));
    }
    return JSON.stringify(model.map((m) => [...m.entries()]));
  };
  assert.equal(run(), run());
});

test("LEY50 bounds: 10,000 fuzzed steps (NaN events, storms) keep every pool under its cap and never throw", () => {
  const w = makeGiantWorld({ seed: 5 });
  const rnd = trng(9);
  const bad = [NaN, Infinity, -Infinity, 1e12, -1e12];
  for (let i = 0; i < 10000; i++) {
    const input = {};
    const r = rnd();
    const x = r < 0.05 ? bad[Math.floor(rnd() * bad.length)] : rnd() * w.surfaceW;
    const y = rnd() < 0.5 ? w.bandH * 0.3 : rnd() * w.surfaceH;
    if (rnd() < 0.2) input.events = [ev(["press", "move", "release", "cancel"][Math.floor(rnd() * 4)], x, y, w.t + rnd() * 40)];
    if (rnd() < 0.01) input.keystrokes = 1;
    if (rnd() < 0.003) input.unlocking = true;
    if (rnd() < 0.2) {
      input.pointer = { x, y };
      input.pointerInside = true;
    }
    if (i % 2000 === 500) {
      pull(w, w.surfaceH * 0.5, 200);
      continue;
    }
    gstep(w, w.t + 1 + Math.floor(rnd() * 120), input);
    assert.equal(Core.stageFaulted(w.stage), false, `step ${i}`);
    const W = Core.stageWall(w.stage);
    if (W === null) continue;
    W.pools.forEach((p) => {
      assert.ok(p.high <= p.def.cap, `${p.def.name} under its cap`);
      p.nChanges = 0;
    });
  }
  assert.ok(Core.inspectGiant(w.stage).entries > 0, "the fuzz entered giant mode at least once");
  assert.ok(Core.WALL_POOL_TOTAL <= 34000, `bounded wall items: ${Core.WALL_POOL_TOTAL}`);
});
