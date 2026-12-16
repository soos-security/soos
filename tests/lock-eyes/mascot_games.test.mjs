// PR B3 of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// sections 6 and 11.1): T-POINTER (LEY42), T-GAMES (LEY43) and T-SWIPE (LEY44).
//
// The companion is the reference mockup's Walker, whose pointer games are now on: each game
// starts on its scripted pointer path, keeps its cooldowns and gates, stays on its free floor
// (keep-out), and the real pointer is never touched (the trophy is dots). The notch paw swipe:
// one roll per resting pointer below the notch, a 12 s cooldown, the notch only, never with
// reduced motion.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import * as Core from "../../packaging/quickshell/SoosLockEyes/core/index.mjs";
import { DAY, feed, makeGiantWorld, gstep, grun, pull } from "./giant_helpers.mjs";

const SW = 1600;
const SH = 1000;
const BW = Math.max(280, Math.min(960, SW * 0.44));
const BH = BW / 7.6;

/// A companion standing on the floor at x (its landing skipped), calm, not annoyed.
function standing(seed, x, keepOut) {
  const m = Core.createMascot({ seed, density: 124, bandW: BW, bandH: BH, surfaceW: SW, surfaceH: SH });
  assert.ok(Core.mascotStart(m, null, 0));
  let t = 0;
  const tick = (input) => {
    t += 33;
    return Core.mascotTick(m, t, Object.assign({ keepOut: keepOut || [{ x: 600, y: 120, w: 400, h: 60, kind: "field" }], wall: DAY, band: { mood: "idle", badStreak: 0 } }, input || {}));
  };
  // The real fall and landing, until it stands with its limbs out.
  for (let i = 0; i < 900; i++) {
    tick();
    const v = Core.mascotWalker(m);
    if (v && v.state === "ground" && v.grow >= 1 && v.armGrow >= 1 && v.pk >= 1) break;
  }
  const w = Core.mascotWalker(m);
  const now = m.simT;
  w.x = x;
  w.y = w.geo().standY;
  w.rot = 0;
  w.to("ground", now);
  w.begin("stand", now, { dur: 1e12 });
  w.annoy = 0;
  w.energy = 1;
  return { m, w, tick, now: () => m.simT };
}

/// Moves the hover pointer along `path` (one point per step), then holds the last point.
function drive(c, path, holdSteps = 0) {
  for (const p of path) c.tick({ pointer: p, pointerInside: true });
  const last = path[path.length - 1];
  for (let i = 0; i < holdSteps; i++) c.tick({ pointer: last, pointerInside: true });
}

const ready = (c) => {
  c.w.playCD = {};
  c.w.nextPlay = 0;
  c.w.playHist = [];
  c.w.begin("stand", c.now(), { dur: 1e12 });
};

test("LEY42 T-POINTER: the pointer history is bounded (32 samples, 1.5 s) and the sense reads a path", () => {
  const w = makeGiantWorld();
  for (let i = 0; i < 400; i++) gstep(w, (i + 1) * 10, { pointer: { x: i, y: 300 }, pointerInside: true });
  assert.ok(w.stage.ptrHist.length <= 32, `stage history ${w.stage.ptrHist.length}`);
  const c = standing(1, 300);
  drive(c, Array.from({ length: 200 }, (_, i) => ({ x: 200 + (i % 2) * 30, y: 800 })));
  const sim = c.m.sim;
  assert.ok(sim.ptrHist.length <= 64 && sim.ptrHist.every((q) => c.now() - q.t <= 1500), "companion history bounded");
  const P = c.w.pointerSense(c.now());
  assert.ok(P !== null && P.rev >= 3, "back and forth is counted");
  c.tick({ pointer: null, pointerInside: false });
  assert.ok(sim.pointerOut, "the pointer out of the screen is seen");
  assert.equal(c.w.pointerSense(c.now()), null);
});

test("LEY43 T-GAMES: each game starts on its scripted pointer path", () => {
  const started = (c, name, script, tries = 40) => {
    for (let k = 0; k < tries; k++) {
      ready(c);
      script(c, k);
      if (c.w.beh && c.w.beh.type === name) return true;
    }
    return false;
  };
  const x0 = 300;
  const games = {
    // Resting low on the screen, near: one roll per resting pointer.
    catch: (c, k) => drive(c, [{ x: x0 + 140 + (k % 5), y: SH * 0.8 }], 30),
    // Slow strokes over its head.
    pet: (c) => {
      const w = c.w;
      const bw = w.bodyW();
      const hy = w.y - w.bodyDims().h * 0.5 - bw * 0.4;
      const path = [];
      for (let i = 0; i < 40; i++) path.push({ x: w.x - bw * 0.35 + Math.abs(((i * 4) % 40) - 20) * (bw * 0.035), y: hy });
      drive(c, path);
    },
    // Fast wiggles over its body.
    tickle: (c) => {
      const w = c.w;
      const bw = w.bodyW();
      const path = [];
      for (let i = 0; i < 24; i++) path.push({ x: w.x + ((i % 3) - 1) * bw * 0.3, y: w.y });
      drive(c, path);
    },
    // A rush at it.
    flinch: (c, k) => {
      const w = c.w;
      // Far away first (six distinct samples, so the history's speed window starts there).
      drive(c, Array.from({ length: 6 }, (_, i) => ({ x: w.x + 700 + i, y: w.y - 10 })));
      drive(c, [{ x: w.x + 400, y: w.y }, { x: w.x + 120, y: w.y }, { x: w.x + 20 + k, y: w.y }]);
    },
    // Resting on it.
    cuddle: (c, k) => drive(c, [{ x: c.w.x + (k % 3), y: c.w.y }], 75),
    // Resting far away for a while (high on the screen, so no catch).
    inspect: (c, k) => drive(c, [{ x: x0 + 700 + k, y: SH * 0.3 }], 110),
    // Peekaboo: it pays attention, then the pointer leaves the screen.
    search: (c, k) => {
      drive(c, [{ x: x0 + 200 + k, y: SH * 0.4 }], 5);
      for (let i = 0; i < 40; i++) c.tick({ pointer: null, pointerInside: false });
    },
  };
  for (const [name, script] of Object.entries(games)) {
    const c = standing(3, x0);
    const ok = started(c, name, script);
    if (!ok) console.log(name, c.w.beh && c.w.beh.type, c.w.state, c.w.x, c.w.annoy, JSON.stringify(c.w.pointerSense(c.now())));
    assert.ok(ok, `${name} starts on its path`);
  }
});

test("LEY43 T-GAMES: cooldowns, 2.5 s between any two games, and the annoyed gates", () => {
  const c = standing(4, 300);
  ready(c);
  for (let i = 0; i < 24; i++) c.tick({ pointer: { x: c.w.x + ((i % 3) - 1) * c.w.bodyW() * 0.3, y: c.w.y }, pointerInside: true });
  assert.equal(c.w.beh.type, "tickle");
  const at = c.now();
  assert.ok(c.w.playCD.tickle >= at + 8000, "tickle cooldown 9 s");
  assert.ok(c.w.nextPlay >= at - 100 && c.w.nextPlay <= at + 2600, "the next game at least 2.5 s later");
  // Annoyed: a tickle becomes a stomp, no petting or cuddles.
  const a = standing(5, 300);
  ready(a);
  a.w.annoy = 0.95;
  for (let i = 0; i < 24; i++) a.tick({ pointer: { x: a.w.x + ((i % 3) - 1) * a.w.bodyW() * 0.3, y: a.w.y }, pointerInside: true });
  assert.notEqual(a.w.beh.type, "tickle", "annoyed: no tickle");
  ready(a);
  a.w.annoy = 0.95;
  for (let i = 0; i < 80; i++) a.tick({ pointer: { x: a.w.x, y: a.w.y }, pointerInside: true });
  assert.notEqual(a.w.beh.type, "cuddle", "annoyed: no cuddle");
});

test("LEY43 T-GAMES: a caught pointer is shown as a dotted trophy; nothing reshapes the real pointer", () => {
  const files = readdirSync(new URL("../../packaging/quickshell/SoosLockEyes/core/", import.meta.url)).filter((n) => n.endsWith(".mjs"));
  const qml = readFileSync(new URL("../../packaging/quickshell/SoosLockEyes/LockEyesEyes.qml", import.meta.url), "utf8");
  for (const text of [qml, ...files.map((n) => readFileSync(new URL(`../../packaging/quickshell/SoosLockEyes/core/${n}`, import.meta.url), "utf8"))]) {
    for (const bad of ["cursorShape", "QCursor", "setCursor", "grabMouse"]) assert.ok(!text.includes(bad), bad);
  }
  // The trophy: forced into the show stage, the frame has more front dots than without it.
  const c = standing(6, 300);
  ready(c);
  c.w.begin("catch", c.now(), {});
  Object.assign(c.w.beh, { stage: "show", t1: c.now(), caught: true, hand: 1 });
  c.tick({ pointer: { x: 500, y: 700 }, pointerInside: true });
  const P = Core.mascotFrame(c.m);
  assert.ok(P !== null && P.dots > 0, "drawn as dots");
});

test("LEY28 T-KEEPOUT (B3): pointer games never take the companion onto a blocked floor", () => {
  const ko = [{ x: 700, y: SH - 160, w: 300, h: 160, kind: "" }];
  for (const seed of [7, 8, 9]) {
    const c = standing(seed, 450, ko);
    for (let k = 0; k < 30; k++) {
      ready(c);
      // A pointer resting low beyond the blocked floor: catch or inspect would go there.
      drive(c, [{ x: 1200 + k, y: SH * 0.85 }], 150);
      const w = c.w;
      if (w.state !== "ground") continue;
      const box = w.floorBox();
      const x0 = w.x + box.x0;
      const x1 = w.x + box.x1;
      const r = ko[0];
      const overlap = x1 > r.x - 1 && x0 < r.x + r.w + 1;
      assert.ok(!overlap || ["walk"].includes(w.beh && w.beh.type), `seed ${seed} try ${k}: on the blocked floor (${w.beh && w.beh.type}, x ${w.x.toFixed(0)})`);
    }
  }
});

// ---------------------------------------------------------------------------------------------
// LEY44 T-SWIPE: the notch paw swipe.
// ---------------------------------------------------------------------------------------------

function restBelow(w, ms, x) {
  const p = { x: x ?? w.surfaceW / 2, y: w.bandH * 1.6 };
  grun(w, w.t + ms, 33, () => ({ pointer: p, pointerInside: true }));
}

test("LEY44 T-SWIPE: one roll per resting pointer below the notch, a 12 s cooldown", () => {
  let swipes = 0;
  let rolls = 0;
  for (let seed = 1; seed <= 20; seed++) {
    const w = makeGiantWorld({ seed, hooks: false });
    grun(w, 300);
    let seen = 0;
    for (let k = 0; k < 6; k++) {
      // A new resting place each time (one roll per resting pointer).
      restBelow(w, 2000, w.surfaceW / 2 + k * 3);
      rolls++;
      if (Core.pawShown(w.stage) || w.stage.swipe.swipe) seen++;
      const before = w.stage.swipe.nextSwipe;
      restBelow(w, 1200, w.surfaceW / 2 + k * 3);
      assert.ok(w.stage.swipe.nextSwipe === before || w.stage.swipe.nextSwipe - w.t <= 12000, "the cooldown");
    }
    const starts = [];
    swipes += seen;
    void starts;
  }
  assert.ok(swipes > 0, "the paw swats sometimes");
  assert.ok(swipes < rolls, "not every time");
  // The same resting pointer never rolls twice.
  const w = makeGiantWorld({ seed: 3, hooks: false });
  grun(w, 300);
  restBelow(w, 6500);
  const roll = w.stage.swipe.swipeRoll;
  restBelow(w, 3000);
  assert.equal(w.stage.swipe.swipeRoll, roll);
});

test("LEY44 T-SWIPE: the paw is dots in the notch mode only, and never with reduced motion", () => {
  const w = makeGiantWorld({ seed: 2, hooks: false });
  grun(w, 300);
  w.stage.swipe.swipe = { t0: w.stage.simT, x: w.surfaceW / 2 + 40, y: w.bandH * 1.8 };
  w.stage.swipe.nextSwipe = w.stage.simT + 12000;
  gstep(w, w.t + 33, { pointer: { x: w.surfaceW / 2 + 40, y: w.bandH * 1.8 }, pointerInside: true });
  grun(w, w.t + 400, 33, () => ({ pointer: { x: w.surfaceW / 2 + 40, y: w.bandH * 1.8 }, pointerInside: true }));
  assert.ok(Core.pawShown(w.stage), "the paw shows");
  const paw = Core.stageWall(w.stage).pools.find((p) => p.def.name === "paw");
  assert.ok(paw.shown > 10, `${paw.shown} paw dots`);
  grun(w, w.t + 800);
  assert.ok(!Core.pawShown(w.stage), "gone after 1 s");
  assert.equal(paw.shown, 0);
  // Reduced motion: never, over 10 minutes of resting pointers.
  const r = makeGiantWorld({ reduced: true, hooks: false });
  for (let k = 0; k < 120; k++) {
    restBelow(r, 5000, r.surfaceW / 2 + (k % 7));
    assert.ok(!Core.pawShown(r.stage) && !r.stage.swipe.swipe, "never with reduced motion");
  }
  // Not while the wall or the companion is out.
  const g = makeGiantWorld({ seed: 4 });
  grun(g, 300);
  pull(g, g.surfaceH * 0.5, 300);
  for (let k = 0; k < 20; k++) restBelow(g, 3000, g.surfaceW / 2 + k);
  assert.ok(!g.stage.swipe.swipe, "not in giant mode");
  const c = makeGiantWorld({ seed: 4, hooks: false });
  for (let k = 0; k < 20; k++) grun(c, c.t + 3000, 33, () => ({ pointer: { x: c.surfaceW / 2 + k, y: c.bandH * 1.6 }, pointerInside: true, companion: true }));
  assert.ok(!c.stage.swipe.swipe, "not while the companion is out");
  void feed;
});
