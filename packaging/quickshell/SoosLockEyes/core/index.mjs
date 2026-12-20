// Public surface of the lock-screen eyes core (GitHub #840, spec AI/architect_spec_lock_eyes.md
// section 5.1). Dependency-free ES modules shared by quickshell's QML engine and the Node
// contract suite (tests/lock-eyes). Time is only the injected `nowMs`, randomness only the
// controller's seeded rng; nothing here reads the wall clock, the environment or a file.

import { CLASS, DEFAULT_DENSITY, DENSITIES, MAX_DT, MAX_STEP_MS, T } from "./constants.mjs";
import { createRng } from "./rng.mjs";
import { dotGrid } from "./geometry.mjs";
import { createEyes, eyeShapes, stepEyes, classifyDot } from "./eyes.mjs";
import { applyInputs, updateMood } from "./moods.mjs";
import { stepFx } from "./fx.mjs";
import { clockActive, deepSleep, frameIntervalMs, reportCost } from "./pacing.mjs";
import { createPaintState, paintDone, paintPlan } from "./painter.mjs";

export * from "./constants.mjs";
export { createRng } from "./rng.mjs";
export { clamp, ease, lerp, approach, wrapAngle, segDist } from "./math.mjs";
export { moduleShape, insideModule, dotGrid } from "./geometry.mjs";
export { classifyDot } from "./eyes.mjs";
export { parseFeedFace, parseFeedLine, validFeedLine } from "./feed.mjs";
export { paintBand, paintPartial } from "./painter.mjs";
// The lock-screen mascot (spec AI/architect_spec_lock_eyes_mascot.md section 2): stage,
// gestures, shapes, padlock and stage painter.
export {
  createStage,
  stageTick,
  stageFrame,
  stageMode,
  stageCanvasRect,
  stageHitRect,
  stageAccepts,
  stageInterval,
  reportStageCost,
  bandVisible,
  inspectStage,
  takeFallRequest,
  stageWall,
  wallShown,
  pawShown,
  wallSmooth,
  stageFaulted,
  inspectGiant,
  stageGiant,
  giantAllowed,
} from "./stage.mjs";
// Giant mode and the paw (PR C): the pinned wall renderer's pools and textures.
export { WALL_POOLS, WALL_POOL_TOTAL } from "./wall.mjs";
export { GIANT_REENTRY_MS, GIANT_FAST_MS, wallPitch } from "./giant.mjs";
export { createPointerQueue, pushPointerEvent, takePointerEvents } from "./gesture.mjs";
export { lerpShape, insideShape } from "./shape.mjs";
export { PAD, PAD_W, COMPANION_SCALE, createShackle, stepShackle } from "./padlock.mjs";
export {
  paintStage,
  createStagePaintState,
  planStage,
  paintStagePartial,
  stageDone,
  invalidateStagePaint,
} from "./stagepaint.mjs";

// The padlock companion ported from the reference mockup and its GPU dot renderer (GitHub #840,
// Docs/LOCKSCREEN_WIDGET.md section 14.7): LockEyesEyes.qml runs it instead of the stage's own
// walker once the band falls off.
export {
  createMascot,
  mascotStart,
  mascotTick,
  mascotFrame,
  mascotActive,
  mascotFaulted,
  mascotAccepts,
  mascotHitRect,
  mascotInterval,
  mascotSmooth,
  reportMascotCost,
  mascotHome,
  inspectMascot,
  mascotWalker,
} from "./mascot.mjs";
export { POOLS, POOL_TOTAL, REC, M_X, M_Y, M_SIZE, M_OPACITY, M_SHOW, M_HIDE } from "./mascot_plan.mjs";
export { dotTextures, fogTexture } from "./mascot_texture.mjs";

/// The band's soos state for the companion: its mood and the wrong-password streak.
export function bandState(ctrl) {
  if (ctrl === null || typeof ctrl !== "object" || ctrl.sim === null || typeof ctrl.sim !== "object") return null;
  return { mood: ctrl.sim.mood, badStreak: ctrl.sim.badStreak };
}

function positive(v, fallback) {
  return typeof v === "number" && Number.isFinite(v) && v > 0 ? v : fallback;
}

/// A controller for a W x H band at the top centre of a surfaceW x surfaceH lock surface.
export function createController(opts) {
  const o = opts !== null && typeof opts === "object" ? opts : {};
  const density = DENSITIES.indexOf(o.density) >= 0 ? o.density : DEFAULT_DENSITY;
  const W = positive(o.W, 760);
  const H = positive(o.H, W / 7.6);
  const rng = createRng(typeof o.seed === "number" && Number.isFinite(o.seed) ? o.seed : 1);
  const grid = dotGrid(W, H, density);
  const sim = createEyes({
    W,
    H,
    surfaceW: positive(o.surfaceW, W),
    surfaceH: positive(o.surfaceH, H),
    reduced: o.reduced === true,
    density,
    grid,
    rng,
  });
  // The per-frame arrays, allocated once per controller (the grid is fixed for its life) and
  // reused by every frame (auditor constraint 28): one set with the effect layer, one without
  // (the scan contract compares both), and the painter's bucket array.
  const n = grid.count;
  const buffers = {
    on: { cls: new Uint8Array(n), glow: new Float32Array(n) },
    off: { cls: new Uint8Array(n), glow: new Float32Array(n) },
    bucket: new Uint8Array(n),
  };
  // What the band canvas shows (incremental painting, E-LEY3).
  return { sim, buffers, paint: createPaintState() };
}

/// Advances the simulation to `nowMs`; a non-finite or non-number time changes nothing.
export function tick(ctrl, nowMs, input) {
  if (ctrl === null || typeof ctrl !== "object" || !ctrl.sim) return;
  if (typeof nowMs !== "number" || !Number.isFinite(nowMs)) return;
  const sim = ctrl.sim;
  if (sim.faulted) return;
  let stepMs = 0;
  if (sim.lastNow !== null) {
    const d = nowMs - sim.lastNow;
    stepMs = d > 0 ? Math.min(d, MAX_STEP_MS) : 0;
  }
  sim.lastNow = nowMs;
  sim.simT += stepMs;
  const dt = Math.min(MAX_DT, stepMs / 1000);
  sim.dt = dt;
  const inp = input !== null && typeof input === "object" ? input : {};
  applyInputs(sim, inp);
  const look = updateMood(sim);
  stepEyes(sim, look, dt);
  stepFx(sim, dt);
}

/// A pure snapshot of the current state; `{ fx: false }` classifies with the effect layer off.
export function frame(ctrl, nowMs, opts) {
  void nowMs;
  const sim = ctrl.sim;
  const fxOn = !(opts !== null && typeof opts === "object" && opts.fx === false);
  const g = sim.grid;
  const n = g.count;
  const eyes = eyeShapes(sim);
  const set = fxOn ? ctrl.buffers.on : ctrl.buffers.off;
  const cls = set.cls;
  const glow = set.glow;
  const src = sim.fx.glow;
  // A dot farther than sqrt(1.9) max(rx, ry) from both eye centres is OFF (classifyEye: OFF
  // outside the normalised radius 1.9, 1.7 when squeezed; the squeeze strokes end within
  // 1.03 max(rx, ry) plus their width): skip the full test for it, with two dot radii to spare.
  const near = [];
  for (let k = 0; k < eyes.length && k < 2; k++) {
    const e = eyes[k];
    const m = e !== null && typeof e === "object" ? Math.max(e.rx, e.ry) : NaN;
    if (!(m > 0) || !Number.isFinite(m) || !Number.isFinite(e.cx) || !Number.isFinite(e.cy)) {
      near.length = 0;
      near.push(null);
      break;
    }
    const reach = Math.sqrt(1.9) * m + Math.max(2 * g.dotR, 0.2 * m);
    near.push({ cx: e.cx, cy: e.cy, r2: reach * reach });
  }
  const bounded = near.length > 0 && near[0] !== null;
  for (let i = 0; i < n; i++) {
    const x = g.xs[i];
    const y = g.ys[i];
    let c = CLASS.OFF;
    let test = !bounded;
    for (let k = 0; bounded && k < near.length; k++) {
      const dx = x - near[k].cx;
      const dy = y - near[k].cy;
      if (dx * dx + dy * dy < near[k].r2) test = true;
    }
    if (test) c = classifyDot(x, y, eyes);
    cls[i] = c;
    let v = 0;
    if (fxOn && c === CLASS.OFF) {
      v = src[i];
      v = v > 0 ? (v < 1 ? v : 1) : 0;
    }
    glow[i] = v;
  }
  const zs = [];
  for (let k = 0; k < sim.zz.length && k < 6; k++) zs.push((sim.simT - sim.zz[k]) / T.zLife);
  return {
    W: sim.W,
    H: sim.H,
    density: sim.density,
    step: g.step,
    rows: g.rows,
    dotR: g.dotR,
    count: n,
    xs: g.xs,
    ys: g.ys,
    cls,
    glow,
    bucket: ctrl.buffers.bucket,
    eyes,
    mood: sim.mood,
    alarm: sim.mood === "alarm",
    reduced: sim.reduced,
    zs,
  };
}

export function inspect(ctrl) {
  const sim = ctrl.sim;
  return {
    mood: sim.mood,
    expr: sim.expr,
    roll: sim.mood === "bad" && sim.badRoll,
    badStreak: sim.badStreak,
    pokes: sim.pokes.length,
    fallRequested: sim.fallRequested,
    faulted: sim.faulted,
    degraded: sim.degraded,
    stretch: sim.stretch,
    shake: sim.shake,
    hop: sim.hop,
    blink: sim.blink,
    lid: sim.s.lid,
    pupil: sim.s.pupil,
    gx: sim.gx,
    gy: sim.gy,
    tgx: sim.tgx,
    tgy: sim.tgy,
    body: [
      { x: sim.body[0].x, y: sim.body[0].y },
      { x: sim.body[1].x, y: sim.body[1].y },
    ],
    ripples: sim.fx.ripples.length,
    sparks: sim.fx.sparks,
    z: sim.zz.length,
    dt: sim.dt,
    pointer: sim.pointer === null ? null : { x: sim.pointer.x, y: sim.pointer.y },
    remoteGlance: sim.remoteGlance,
    night: sim.night,
    deepSleep: deepSleep(sim),
  };
}

export function frameInterval(ctrl, nowMs) {
  void nowMs;
  return frameIntervalMs(ctrl.sim);
}

export function clockTimerActive(ctrl, nowMs) {
  void nowMs;
  return clockActive(ctrl.sim);
}

export function reportFrameCost(ctrl, costMs) {
  reportCost(ctrl.sim, costMs);
}

/// Whether the watchdog faulted this controller (5 slow frames at 10 fps after the first 5):
/// the QML then removes the band for the rest of the lock.
export function faulted(ctrl) {
  return ctrl !== null && typeof ctrl === "object" && !!ctrl.sim && ctrl.sim.faulted === true;
}

/// What to paint for `fr` (a frame of this controller) at `nowMs`: null when nothing visible
/// changed, `{ full: true }` for a whole-band paint (`paintBand`), else the strips for
/// `paintPartial`. Quantises the sleeping "z" of `fr`. `pixel`: the size of one device pixel
/// in band units (1 / device pixel ratio); strip edges are put on that grid.
export function planPaint(ctrl, fr, nowMs, pixel) {
  return paintPlan(ctrl.paint, ctrl.sim, fr, nowMs, frameIntervalMs(ctrl.sim) === 0, pixel);
}

/// Records that `fr` is now on the canvas (call after a successful paint).
export function paintedFrame(ctrl, fr, nowMs) {
  paintDone(ctrl.paint, fr, nowMs);
}

/// The canvas lost its content (resized, hidden, a new context): the next plan is full.
export function invalidatePaint(ctrl) {
  if (ctrl !== null && typeof ctrl === "object") ctrl.paint = createPaintState();
}
