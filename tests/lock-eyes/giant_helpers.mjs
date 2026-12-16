// Shared helpers of the giant mode and pointer games suites (GitHub #840, PRs B3 and C, spec
// AI/architect_spec_lock_eyes_mascot.md sections 6, 7 and 11.1). Not a test file.
//
// A "world" is one QML step loop without QML: the stage step, then the band's tick, as
// LockEyesEyes.qml runs them. Pointer events carry their own `t` (ms), as the QML stamps them.

import { Core, DAY, feed } from "./helpers.mjs";

export { Core, DAY, feed };

export const GW = 1920;
export const GH = 1080;
export const EPOCH = 1_700_000_000_000;

export function makeGiantWorld(o = {}) {
  const surfaceW = o.surfaceW ?? GW;
  const surfaceH = o.surfaceH ?? GH;
  const bandW = Math.max(280, Math.min(960, surfaceW * 0.44));
  const bandH = bandW / 7.6;
  const seed = o.seed ?? 7;
  const density = o.density ?? 124;
  const band = Core.createController({ seed, reduced: o.reduced === true, density, W: bandW, H: bandH, surfaceW, surfaceH });
  const stage = Core.createStage({ seed, reduced: o.reduced === true, density, bandW, bandH, surfaceW, surfaceH });
  return {
    band,
    stage,
    bandW,
    bandH,
    surfaceW,
    surfaceH,
    t: 0,
    pokes: 0,
    feed: feed(),
    hooks: o.hooks !== false,
    keepOut: o.keepOut ?? [],
    wall: o.wall ?? DAY,
  };
}

/// One QML step to `t` (ms of the step clock).
export function gstep(w, t, input = {}) {
  const full = Object.assign(
    { feed: w.feed, wall: w.wall, pointer: null, pointerInside: false, events: [], keepOut: w.keepOut, lockerHooks: w.hooks },
    input,
  );
  const bin = Core.stageTick(w.stage, w.band, t, full);
  w.pokes += bin && typeof bin.pokes === "number" ? bin.pokes : 0;
  Core.tick(w.band, t, bin);
  w.t = t;
  return bin;
}

/// Steps from w.t to `until` every `dt` ms; `fn(t)` may return extra input for that step.
export function grun(w, until, dt = 33, fn = null) {
  for (let t = w.t + dt; t <= until; t += dt) gstep(w, t, fn ? fn(t) ?? {} : {});
}

export const ev = (type, x, y, t) => ({ type, x, y, t: EPOCH + t });

/// A point on the notch (its centre, a little below the top).
export function notchPoint(w) {
  return { x: w.surfaceW / 2, y: w.bandH * 0.35 };
}

/// Pulls the notch down by `dy` px over `ms` ms (moves every 33 ms) and releases it; the
/// events are fed in the steps they arrive in. Returns the stage mode after the release step.
export function pull(w, dy, ms = 400, extra = {}) {
  const p = notchPoint(w);
  const t0 = w.t;
  gstep(w, t0 + 33, Object.assign({ events: [ev("press", p.x, p.y, t0 + 20)] }, extra));
  const n = Math.max(1, Math.round(ms / 33));
  for (let k = 1; k <= n; k++) {
    const t = t0 + 33 + k * 33;
    gstep(w, t, Object.assign({ events: [ev("move", p.x, p.y + (dy * k) / n, t - 5)] }, extra));
  }
  const tr = t0 + 33 + (n + 1) * 33;
  gstep(w, tr, Object.assign({ events: [ev("release", p.x, p.y + dy, tr - 5)] }, extra));
  return Core.stageMode(w.stage);
}

/// Pulls into giant mode (45 % of the height) and runs until the wall is live.
export function enterLive(w) {
  pull(w, w.surfaceH * 0.45);
  grun(w, w.t + 3000);
  return Core.inspectGiant(w.stage);
}

/// The wall's lit dots as a set of cell ids, and a full recompute of the same frame's classes
/// over every lattice dot (the oracle of the incremental planner).
export function litCells(wall) {
  return new Set(wall.lit);
}

/// A seeded test stream (mulberry32).
export function trng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
