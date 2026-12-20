// Stage controller of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 2.2, 2.3, 3.2-3.4, 4.7, 9.1-9.3): owns the
// mode (notch, companion, giant), the single Canvas geometry, the pointer gestures, the
// keep-out rectangles, the walker and the stage watchdog. PR C adds the pull from the notch,
// the giant wall (giant.mjs, wall.mjs) with every exit of owner ruling M10, and the notch paw
// swipe (swipe.mjs).
//
// Pure: time is the injected `nowMs` and the events' own `t`, randomness the stage's own
// `createRng(seed ^ 0x9e3779b9)` stream (PR A's band frame hashes are unchanged). The band
// controller is never ticked here: `stageTick` returns the band's input of the same step.

import { DEFAULT_DENSITY, DENSITIES, MAX_KEEP_OUT, T } from "./constants.mjs";
import { createRng } from "./rng.mjs";
import { insideModule, moduleShape } from "./geometry.mjs";
import { cancelGesture, consumeEvents, createGestures } from "./gesture.mjs";
import { createPointerHistory } from "./pointer.mjs";
import { createMood, homeWeight, CALM } from "./brain.mjs";
import {
  createVisual,
  createWalker,
  drag,
  drop,
  grab,
  release,
  stepAirMood,
  stepWalker,
  walkerFloorMs,
  walkerHit,
  walkerHitRect,
  walkerVisual,
} from "./walker.mjs";
import { createStagePaintState } from "./stagepaint.mjs";
import { PULL_TAP_PX, PULL_GO, PULL_FLICK, PULL_FLICK_MIN, DOUBLE_TAP_MS, DOUBLE_TAP_PX } from "./constants.mjs";
import { eyeShapes, classifyDot, kick } from "./eyes.mjs";
import { setRandom } from "./mascot_eyes.mjs";
import { clamp } from "./math.mjs";
import { mockupMood, wallTime } from "./mascot.mjs";
import { feedFace, scanLookAlive, scanLookDue } from "./moods.mjs";
import { MAX_STEP_MS } from "./constants.mjs";
import { GiantSim, GIANT_REENTRY_MS, GIANT_FAST_MS, pullAmount, pullViewOf, wallPitch, eyeBox } from "./giant.mjs";
import { createWall, planWall, planPaw } from "./wall.mjs";
import { createSwipe, updateSwipe, pawDots } from "./swipe.mjs";

const SLOW_STAGE_MS = 50;
const SLOW_STAGE_FRAMES = 5;
const MAX_STAGE_STEP_MS = 100;
const MAX_PHYSICS_DT = 0.05;
// The companion Canvas (owner ruling of 2026-12-15 on Q6): a square around the walker's drawn
// box plus this margin on each side, its side on a 32 px step; it moves only when the box leaves
// it (4 px inside) and shrinks only below 3/4 of its side. Revision 6: the margin went from 48 to
// 24 px (host walking gate); a rectangle was tried and resized on every throw and spin.
const CANVAS_MARGIN = 24;
const CANVAS_STEP = 32;

function positive(v, fallback) {
  return typeof v === "number" && Number.isFinite(v) && v > 0 ? v : fallback;
}

function isStage(stage) {
  return stage !== null && typeof stage === "object" && stage.isStage === true;
}

export function createStage(opts) {
  const o = opts !== null && typeof opts === "object" ? opts : {};
  const surfaceW = positive(o.surfaceW, 1280);
  const surfaceH = positive(o.surfaceH, 720);
  const bandW = positive(o.bandW, Math.max(280, Math.min(960, surfaceW * 0.44)));
  const bandH = positive(o.bandH, bandW / 7.6);
  const density = DENSITIES.indexOf(o.density) >= 0 ? o.density : DEFAULT_DENSITY;
  const seed = typeof o.seed === "number" && Number.isFinite(o.seed) ? o.seed : 1;
  const stage = {
    isStage: true,
    reduced: o.reduced === true,
    density,
    bandW,
    bandH,
    surfaceW,
    surfaceH,
    bandX: Math.round((surfaceW - bandW) / 2),
    bandStep: bandW / density,
    U: 0.3 * bandW,
    floor: surfaceH * 0.975,
    notchShape: moduleShape(bandW, bandH),
    rng: createRng((seed ^ 0x9e3779b9) >>> 0),
    mode: "notch",
    walker: null,
    lastNow: null,
    simT: 0,
    gestures: createGestures(),
    history: createPointerHistory(),
    keepOut: [],
    keepOutKey: "",
    spans: [],
    mood: createMood(),
    pitch: bandW / density,
    alarm: false,
    pointer: null,
    pointerAt: -Infinity,
    slowCount: 0,
    capped: false,
    paint: createStagePaintState(),
    visual: createVisual(),
    frame: null,
    hit: { x: 0, y: 0, w: 0, h: 0 },
    canvas: { x: 0, y: 0, w: 0, h: 0 },
    // PR C: the pull, the giant wall and the paw swipe (their own seeded stream, so the stage's
    // walker stream is unchanged).
    giantRng: createRng((seed ^ 0x2c1b3c6d) >>> 0),
    lockerHooks: false,
    feedState: "idle",
    feedSince: 0,
    face: null,
    remoteView: false,
    bandMood: "idle",
    bandMoodSince: 0,
    pull: null,
    pullBack: null,
    giant: null,
    wall: null,
    wallOn: false,
    lastExit: -Infinity,
    lastTap: null,
    ptr: null,
    ptrHist: [],
    ptrOut: null,
    swipe: createSwipe(),
    pawOn: false,
    pitchScale: 1,
    giantSlow: 0,
    giantLevel: 0,
    faulted: false,
    entries: 0,
  };
  setKeepOut(stage, []);
  stage.frame = {
    mode: "notch",
    W: surfaceW,
    H: surfaceH,
    alarm: false,
    calm: false,
    pace: "",
    state: "",
    keepOut: stage.keepOut,
    keepOutKey: stage.keepOutKey,
    lookKey: "",
    walker: null,
    canvas: null,
  };
  return stage;
}

/// Returns the band's pending fall request (the 5th poke) and clears it (section 2.2).
export function takeFallRequest(ctrl) {
  if (ctrl === null || typeof ctrl !== "object" || ctrl.sim === null || typeof ctrl.sim !== "object") return false;
  const req = ctrl.sim.fallRequested === true;
  ctrl.sim.fallRequested = false;
  return req;
}

function finite(v) {
  return typeof v === "number" && Number.isFinite(v);
}

/// Validates the locker's keep-out rectangles (section 3.4): at most the first 4 entries,
/// copied, invalid ones dropped, `kind` "field" or "clock" only when exactly that string; the
/// central 50 % x 50 % rectangle when none is valid.
function setKeepOut(stage, list) {
  const out = [];
  const src = Array.isArray(list) ? list : [];
  for (let i = 0; i < src.length && i < MAX_KEEP_OUT; i++) {
    // bound: MAX_KEEP_OUT entries
    try {
      const r = src[i];
      if (r === null || typeof r !== "object") continue;
      const x = r.x;
      const y = r.y;
      const w = r.w;
      const h = r.h;
      if (!finite(x) || !finite(y) || !finite(w) || !finite(h) || !(w > 0) || !(h > 0)) continue;
      const kind = r.kind === "field" || r.kind === "clock" ? r.kind : "";
      out.push({ x, y, w, h, kind });
    } catch (e) {
      // A throwing locker object drops that entry.
    }
  }
  if (out.length === 0) {
    out.push({ x: 0.25 * stage.surfaceW, y: 0.25 * stage.surfaceH, w: 0.5 * stage.surfaceW, h: 0.5 * stage.surfaceH, kind: "" });
  }
  let key = "";
  for (let i = 0; i < out.length; i++) key += out[i].x + "," + out[i].y + "," + out[i].w + "," + out[i].h + ";"; // bound: 4
  if (key !== stage.keepOutKey) {
    stage.keepOut = out;
    stage.keepOutKey = key;
  }
}

function enterCompanion(stage) {
  stage.mode = "companion";
  stage.walker = createWalker(stage, stage.simT);
  stage.paint = createStagePaintState();
  stage.canvas.w = 0;
  stage.canvas.h = 0;
  followCanvas(stage);
}

/// Device pixels per surface px, from the last paint plan's pixel (1 before the first plan).
export function devicePerSurfacePx(stage) {
  const p = stage !== null && typeof stage === "object" && stage.paint !== null && typeof stage.paint === "object" ? stage.paint.px : 1;
  return typeof p === "number" && Number.isFinite(p) && p > 0 && p <= 1 ? 1 / p : 1;
}

/// Keeps the companion Canvas around the walker: the smallest square (on a 32 px step, see
/// below) around its drawn box with a margin, clamped to the surface, moved only when the box
/// leaves it. A change marks the canvas content as moved (the next plan repaints it whole).
function followCanvas(stage) {
  const w = stage.walker;
  if (w === null) return;
  const b = walkerVisual(stage, w, stage.visual).bbox;
  const c = stage.canvas;
  // One square for every state: a spinning walker (quarter turns swap its width and height)
  // never resizes it, and a resize reallocates the Canvas image (host airborne gate, section
  // 9.4); the tight margin keeps the area each paint uploads small (host walking gate).
  // On a fractional screen scale (1.6) the Canvas must sit and end on whole device pixels, or
  // every clear and blit lands mid-pixel and leaves antialiased slivers of old frames: the side
  // step is the smallest multiple of 32 px that is whole in device pixels (160 at 1.6, 32 at
  // 1, 1.25, 1.5 and 2), and the origin is snapped to the device grid.
  const d = devicePerSurfacePx(stage);
  let stepPx = CANVAS_STEP;
  let stepWhole = false;
  for (let k = 1; k <= 5; k++) {
    // bound: 5 multiples
    const dev = CANVAS_STEP * k * d;
    if (Math.abs(dev - Math.round(dev)) < 1e-6) {
      stepPx = CANVAS_STEP * k;
      stepWhole = true;
      break;
    }
  }
  const need = Math.ceil((Math.max(b.w, b.h) + 2 * CANVAS_MARGIN) / stepPx) * stepPx;
  // A Canvas placed before the scale was known (the first plan brings it) is placed again.
  const whole = (n) => Math.abs(n * d - Math.round(n * d)) < 1e-6;
  // At a scale where no step is whole in device pixels (16/15, say) only the origin is checked,
  // or the Canvas would count as off the grid and move on every step.
  const onGrid = whole(c.x) && whole(c.y) && (!stepWhole || (whole(c.w) && whole(c.h)));
  let side = c.w;
  if (!onGrid || !(side >= need) || need < side * 0.75) side = need;
  const sw = side;
  const sh = side;
  const cw = Math.min(stage.surfaceW, sw);
  const ch = Math.min(stage.surfaceH, sh);
  const inside = b.x >= c.x + 4 && b.y >= c.y + 4 && b.x + b.w <= c.x + c.w - 4 && b.y + b.h <= c.y + c.h - 4;
  if (onGrid && cw === c.w && ch === c.h && inside) return;
  const snap = (val, max) => Math.max(0, Math.min(Math.round(val * d), Math.floor(max * d + 1e-9)) / d);
  const x = snap(Math.min(Math.max(0, b.x + b.w / 2 - cw / 2), stage.surfaceW - cw), stage.surfaceW - cw);
  const y = snap(Math.min(Math.max(0, b.y + b.h / 2 - ch / 2), stage.surfaceH - ch), stage.surfaceH - ch);
  if (x === c.x && y === c.y && cw === c.w && ch === c.h) return;
  c.x = x;
  c.y = y;
  c.w = cw;
  c.h = ch;
  stage.paint.moved = true;
  stage.paint.clean = false;
}

/// Back to the notch: the band shows again, the Canvas shrinks to it, sprites are dropped.
function goNotch(stage) {
  const g = stage.gestures;
  g.active = null;
  stage.mode = "notch";
  stage.walker = null;
  stage.paint = createStagePaintState();
}

/// One step (section 2.2): takes the band's fall request, consumes the pointer events in
/// arrival order, advances the stage to `nowMs`, and returns the band's input of this step
/// (PR A's fields passed through, `pokes` = the taps on the notch completed in this step).
export function stageTick(stage, band, nowMs, input) {
  const inp = input !== null && typeof input === "object" ? input : {};
  const out = {
    feed: inp.feed,
    wall: inp.wall,
    pointer: inp.pointer,
    keystrokes: inp.keystrokes,
    passwordRejected: inp.passwordRejected,
    unlocking: inp.unlocking,
    pokes: 0,
  };
  if (!isStage(stage)) return out;
  const request = takeFallRequest(band);
  let stepMs = 0;
  if (finite(nowMs)) {
    if (stage.lastNow !== null) {
      const d = nowMs - stage.lastNow;
      stepMs = d > 0 ? Math.min(d, MAX_STAGE_STEP_MS) : 0;
    }
    stage.lastNow = nowMs;
  }
  stage.simT += stepMs;
  const now = stage.simT;
  setKeepOut(stage, inp.keepOut);
  const f = inp.feed;
  stage.alarm = f !== null && typeof f === "object" && f.alarm === true;
  const p = inp.pointer;
  if (inp.pointerInside === true && p !== null && typeof p === "object" && finite(p.x) && finite(p.y)) {
    stage.pointer = { x: p.x, y: p.y };
    stage.pointerAt = now;
  }
  // PR C: the locker's hooks, the feed and the pointer for the pull, the giant and the paw.
  let giantFault = false;
  try {
    giantInputs(stage, band, inp, now);
  } catch (e) {
    giantFault = true;
  }
  const api = {
    notchHit: (x, y) => stage.mode === "notch" && insideModule(x - stage.bandX, y, stage.notchShape),
    wallHit: (x, y) => wallAccepts(stage, x, y),
    pullStart: (y, t, dir) => pullStart(stage, band, y, t, dir, now),
    pullMove: (y, t) => pullMove(stage, y, t),
    pullRelease: (y, t) => pullRelease(stage, y, t),
    pullCancel: () => springBack(stage, now),
    enterGiant: (k) => enterGiant(stage, band, k, now, inp),
    wallTap: (x, y, t) => wallTap(stage, x, y, t, now),
    walkerHit: (x, y) => stage.mode === "companion" && walkerHit(stage, stage.walker, x, y),
    grab: (x, y, t) => grab(stage, stage.walker, x, y, t, now),
    drag: (x, y, t) => drag(stage, stage.walker, x, y, t),
    release: (x, y, t, tap) => release(stage, stage.walker, x, y, t, tap, now),
    drop: () => {
      if (stage.walker !== null) drop(stage.walker, now);
    },
  };
  out.pokes = consumeEvents(stage.gestures, inp.events, api);
  // Reduced motion: the stage is never entered (section 4.7); the request is discarded.
  if (request && stage.mode === "notch" && !stage.reduced) {
    cancelGesture(stage.gestures, api);
    enterCompanion(stage);
  }
  if (stage.mode === "companion" && stage.walker !== null) {
    const w = stage.walker;
    let left = Math.min(stepMs, MAX_STAGE_STEP_MS) / 1000;
    let home = null;
    for (let k = 0; k < 4 && left > 0; k++) {
      // bound: at most 4 sub-steps of 25 ms
      const dt = Math.min(left, MAX_PHYSICS_DT / 2);
      left -= dt;
      stepAirMood(stage, w, dt);
      home = stepWalker(stage, w, now - left * 1000, dt);
      if (home === "home") break;
    }
    if (stepMs === 0) home = stepWalker(stage, w, now, 0);
    if (home === "home") goNotch(stage);
    else followCanvas(stage);
  }
  if (!giantFault) {
    try {
      giantStep(stage, band, inp, now, stepMs);
    } catch (e) {
      giantFault = true;
    }
  }
  // Safeguard (d): an exception removes the wall at once and faults the module for this lock.
  if (giantFault) {
    stage.faulted = true;
    removeGiant(stage, band, now);
  }
  return out;
}

/// The painter's snapshot of the stage (reused objects; valid until the next call).
export function stageFrame(stage, nowMs) {
  void nowMs;
  if (!isStage(stage)) return null;
  const fr = stage.frame;
  fr.mode = stage.mode;
  fr.alarm = stage.alarm;
  fr.keepOut = stage.keepOut;
  fr.keepOutKey = stage.keepOutKey;
  fr.lookKey = stage.surfaceW + "|" + stage.surfaceH + "|" + (stage.alarm ? "a" : "n");
  const w = stage.walker;
  if (stage.mode !== "companion" || w === null) {
    fr.walker = null;
    fr.calm = false;
    fr.pace = "";
    fr.state = "";
    return fr;
  }
  fr.walker = walkerVisual(stage, w, stage.visual);
  fr.canvas = stage.canvas;
  fr.state = w.state;
  fr.calm = w.state === "ground" && w.beh !== null && CALM.indexOf(w.beh.type) >= 0;
  // Paint pacing (section 9.5 R6): airborne transients and a drag at the step rate, the rest of
  // the floor states at most 15 fps, the calm states coalesced.
  const fast = w.state === "wobble" || w.state === "fall" || w.state === "fly" || w.state === "held";
  fr.pace = fr.calm ? "calm" : fast ? "airborne" : "active";
  return fr;
}

export function stageMode(stage) {
  return isStage(stage) ? stage.mode : "notch";
}

function bandRect(stage) {
  return { x: stage.bandX, y: 0, w: stage.bandW, h: stage.bandH };
}

/// The Canvas rectangle: the band in "notch" mode; in "companion" mode a square around the walker
/// that follows it (owner ruling of 2026-12-15 on Q6), clamped to the surface.
export function stageCanvasRect(stage) {
  if (!isStage(stage)) return { x: 0, y: 0, w: 0, h: 0 };
  if (stage.mode === "notch" || stage.walker === null) return bandRect(stage);
  return { x: stage.canvas.x, y: stage.canvas.y, w: stage.canvas.w, h: stage.canvas.h };
}

/// The MouseArea rectangle (section 3.2): the band in "notch" mode; the band's box and the
/// walker's hit box, clamped to the surface, in "companion" mode.
export function stageHitRect(stage) {
  if (!isStage(stage)) return { x: 0, y: 0, w: 0, h: 0 };
  // PR C: the whole surface while the wall is up or a pull is held.
  if (stage.mode === "giant" || stage.pull !== null) return { x: 0, y: 0, w: stage.surfaceW, h: stage.surfaceH };
  if (stage.mode === "notch" || stage.walker === null) return bandRect(stage);
  const h = walkerHitRect(stage.walker, stage.hit);
  const x0 = Math.max(0, Math.min(stage.bandX, h.x));
  const y0 = Math.max(0, Math.min(0, h.y));
  const x1 = Math.min(stage.surfaceW, Math.max(stage.bandX + stage.bandW, h.x + h.w));
  const y1 = Math.min(stage.surfaceH, Math.max(stage.bandH, h.y + h.h));
  return { x: x0, y: y0, w: Math.max(0, x1 - x0), h: Math.max(0, y1 - y0) };
}

/// Whether a press at (x, y) belongs to the mascot: the notch outline in "notch" mode, the
/// walker's hit box in "companion" mode. Any other press reaches the locker unchanged.
export function stageAccepts(stage, x, y) {
  if (!isStage(stage) || !finite(x) || !finite(y)) return false;
  if (stage.mode === "notch") return insideModule(x - stage.bandX, y, stage.notchShape);
  if (stage.mode === "giant") return wallAccepts(stage, x, y);
  return walkerHit(stage, stage.walker, x, y);
}

/// The stage frame interval (section 9.2): 0 in "notch" mode (the band paces itself); in
/// "companion" mode 50 ms for the resting behaviours, else 33 ms; at least 66 ms once the
/// stage watchdog capped it.
export function stageInterval(stage, nowMs) {
  void nowMs;
  if (isStage(stage) && (stage.mode === "giant" || stage.wallOn || stage.pawOn || stage.pull !== null || stage.pullBack !== null)) return giantInterval(stage);
  if (!isStage(stage) || stage.mode !== "companion" || stage.walker === null) return 0;
  const w = stage.walker;
  const calm = w.state === "ground" && w.beh !== null && CALM.indexOf(w.beh.type) >= 0;
  const iv = calm ? 50 : 33;
  return stage.capped ? Math.max(iv, 66) : iv;
}

/// The stage watchdog (section 9.3): 5 consecutive stage frames over 50 ms cap it at 15 fps;
/// 5 more send the walker home at once. Non-numbers, non-finite and negative costs are ignored.
export function reportStageCost(stage, costMs) {
  if (!isStage(stage) || stage.mode === "notch") return;
  if (typeof costMs !== "number" || !Number.isFinite(costMs) || costMs < 0) return;
  if (stage.mode === "giant") {
    giantWatchdog(stage, costMs);
    return;
  }
  if (costMs <= SLOW_STAGE_MS) {
    stage.slowCount = 0;
    return;
  }
  stage.slowCount = Math.min(stage.slowCount + 1, 1000000);
  if (stage.slowCount < SLOW_STAGE_FRAMES) return;
  stage.slowCount = 0;
  if (!stage.capped) stage.capped = true;
  else goNotch(stage);
}

export function bandVisible(stage) {
  return !isStage(stage) || (stage.mode === "notch" && !stage.wallOn);
}

/// The stage interval of the pull, the paw and giant mode (spec section 9.2): 50 ms while the
/// wall grows or shrinks, 33 ms with a live pointer, an activity, ripples, a pull or the paw,
/// 66 ms at rest, 100 ms in a doze, 0 once asleep (deep sleep; a key or the pointer wakes it).
function giantInterval(stage) {
  const G = stage.giant;
  let iv = 33;
  if (G !== null && G.giant !== null && stage.pull === null && G.pull === null && G.pullBack === null) {
    const Gs = G.giant;
    const now = stage.simT;
    if (Gs.phase !== "live") iv = 50;
    else if (Gs.deep && now - Gs.deepAt > 3000) return 0;
    else {
      const p = G.pointerScreen;
      const live = p !== null && p !== undefined && !G.pointerOut && now - p.t < 4000;
      const busy = live || Gs.waves.length > 0 || Gs.ripples.length > 0 || (Gs.glance && now - Gs.glance.t < 900) || G.blink > 0;
      const act = Gs.act ? Gs.act.name : "rest";
      if (busy || (act !== "rest" && act !== "doze")) iv = 33;
      else iv = act === "doze" ? 100 : 66;
    }
  }
  return stage.capped ? Math.max(iv, 66) : iv;
}

/// The giant's watchdog (spec section 9.3): 5 frames over 50 ms raise the pitch 1.5 times, 5
/// more cap it at 15 fps, 5 more, or one frame over 250 ms, remove the wall at once.
function giantWatchdog(stage, costMs) {
  if (costMs > 250) {
    removeGiant(stage, null, stage.simT);
    return;
  }
  if (costMs <= SLOW_STAGE_MS) {
    stage.giantSlow = 0;
    return;
  }
  stage.giantSlow = Math.min(stage.giantSlow + 1, 1000000);
  if (stage.giantSlow < SLOW_STAGE_FRAMES) return;
  stage.giantSlow = 0;
  stage.giantLevel++;
  if (stage.giantLevel === 1) stage.pitchScale = 1.5;
  else if (stage.giantLevel === 2) stage.capped = true;
  else removeGiant(stage, null, stage.simT);
}

export function inspectStage(stage) {
  if (!isStage(stage)) {
    return { mode: "notch", bandVisible: true, walker: null, shape: null, shackle: null, brain: null, homeWeight: 0, floorMs: 0, keepOut: [], pitch: 0 };
  }
  const w = stage.walker;
  const keepOut = [];
  for (let i = 0; i < stage.keepOut.length; i++) {
    // bound: 4 rectangles
    const r = stage.keepOut[i];
    keepOut.push({ x: r.x, y: r.y, w: r.w, h: r.h, kind: r.kind });
  }
  if (stage.mode !== "companion" || w === null) {
    return { mode: stage.mode, bandVisible: true, walker: null, shape: null, shackle: null, brain: null, homeWeight: 0, floorMs: 0, keepOut, pitch: stage.pitch };
  }
  const v = walkerVisual(stage, w, stage.visual);
  const s = w.dims.shape;
  const floorMs = w.state === "held" || w.state === "fall" || w.state === "fly" || w.state === "wobble" ? 0 : walkerFloorMs(stage, w);
  return {
    mode: stage.mode,
    bandVisible: false,
    walker: {
      state: w.state,
      behaviour: w.state === "ground" && w.beh !== null ? w.beh.type : null,
      x: w.x,
      y: w.y,
      rot: w.rot,
      vx: w.vx,
      vy: w.vy,
      vrot: w.vrot,
      scale: w.scale,
      pk: w.pk,
      shk: w.shk,
      bbox: { x: v.bbox.x, y: v.bbox.y, w: v.bbox.w, h: v.bbox.h },
    },
    shape: { cx: w.x, y0: w.y - s.h / 2, wt: s.wt, wb: s.wb, h: s.h, rt: s.rt, rb: s.rb },
    shackle: { lift: 0, rot: 0, liftMax: 0.45 * 0.22 * w.dims.PW + 0.12 * w.dims.PW },
    brain: { energy: stage.mood.energy, annoy: stage.mood.annoy, dizzy: stage.mood.dizzy },
    homeWeight: w.state === "ground" ? homeWeight(floorMs) : 0,
    floorMs,
    keepOut,
    pitch: stage.pitch,
  };
}

// ---------------------------------------------------------------------------------------------
// PR C: the pull from the notch, giant mode and the paw swipe (spec sections 6 and 7).
// ---------------------------------------------------------------------------------------------

// A scan reaction of the giant lasts this long: the host reports `scanning` for as long as the
// camera looks, so a persistent scan neither keeps the giant staring nor blocks the pull. The
// same window as the band's scan look (T.scanLook), so the giant and the band agree.
export const GIANT_SCAN_REACT_MS = T.scanLook;

function bandSim(band) {
  return band !== null && typeof band === "object" && band.sim !== null && typeof band.sim === "object" ? band.sim : null;
}

/// The band's mood as the giant sees it: a scan only for its first GIANT_SCAN_REACT_MS.
function giantMood(stage, now) {
  const m = mockupMood(stage.bandMood);
  if (m === "scan" && now - stage.bandMoodSince > GIANT_SCAN_REACT_MS) return "idle";
  return m;
}

/// Whether the pull may enter giant mode now (spec section 7.1; every gate must hold).
export function giantAllowed(stage, now) {
  if (!isStage(stage) || stage.faulted || stage.reduced || stage.mode !== "notch" || stage.lockerHooks !== true) return false;
  const m = stage.bandMood;
  const staleScan = m === "scan" && now - stage.bandMoodSince > GIANT_SCAN_REACT_MS;
  if (m !== "idle" && m !== "sleep" && !staleScan) return false;
  if (stage.alarm || stage.remoteView) return false;
  if (stage.feedState !== "idle" && !(stage.feedState === "scanning" && now - stage.feedSince > GIANT_SCAN_REACT_MS)) return false;
  return now - stage.lastExit >= GIANT_REENTRY_MS;
}

function giantInputs(stage, band, inp, now) {
  const sim = bandSim(band);
  const prevHooks = stage.lockerHooks;
  stage.lockerHooks = inp.lockerHooks === true;
  const f = inp.feed !== null && typeof inp.feed === "object" ? inp.feed : null;
  const state = f !== null && typeof f.state === "string" ? f.state : "idle";
  const remote = f !== null && f.remoteView === true;
  // Safeguard (f): a change of the feed into a state other than idle, or the remote view
  // turning on, shrinks the giant (a state that persists does not, see GIANT_SCAN_REACT_MS).
  // A scan restart in cooldown (the band grants no new scan look, T.scanCooldown) is not an
  // edge. Decided with the band's own rule in the band's clock (sim.simT; the stage clock drifts
  // from it). The band ticks after the stage, up to MAX_STEP_MS later, so the check looks that
  // far ahead: it never misses a look the band grants (at worst it shrinks 50 ms early).
  // GitHub #840: with the face-in-view signal, a transition into scanning without a face is no
  // edge (the band grants no look), and a face appearing while scanning is one when the band
  // grants it a new look.
  const face = feedFace(f);
  const bandClock = sim !== null && Number.isFinite(sim.simT);
  const quietScan = state === "scanning" && bandClock && (!scanLookDue(sim, sim.simT + MAX_STEP_MS) || face === false);
  const faceEdge =
    face === true && stage.face !== true && state === "scanning" && stage.feedState === "scanning" &&
    bandClock && !scanLookAlive(sim, sim.simT) && scanLookDue(sim, sim.simT + MAX_STEP_MS);
  stage.face = face;
  const feedEdge = (state !== stage.feedState && state !== "idle" && !quietScan) || faceEdge || (remote && !stage.remoteView);
  if (state !== stage.feedState) {
    stage.feedState = state;
    stage.feedSince = now;
  }
  stage.remoteView = remote;
  const mood = sim !== null && typeof sim.mood === "string" ? sim.mood : "idle";
  if (mood !== stage.bandMood) {
    stage.bandMood = mood;
    stage.bandMoodSince = now;
  }
  // The hover pointer: its time is when it last moved.
  const p = inp.pointer;
  if (inp.pointerInside === true && p !== null && typeof p === "object" && finite(p.x) && finite(p.y)) {
    if (stage.ptr === null || stage.ptr.x !== p.x || stage.ptr.y !== p.y) {
      stage.ptr = { x: p.x, y: p.y, t: now };
      stage.ptrHist.push({ x: p.x, y: p.y, t: now });
      if (stage.ptrOut !== null) stage.ptrOut = null;
    }
  } else if (stage.ptr !== null && stage.ptrOut === null) {
    stage.ptrOut = now;
  }
  for (let k = 0; k < 64 && (stage.ptrHist.length > 32 || (stage.ptrHist.length > 0 && now - stage.ptrHist[0].t > 1500)); k++) stage.ptrHist.shift();
  const keys = finite(inp.keystrokes) && inp.keystrokes > 0;
  const rejected = finite(inp.passwordRejected) && inp.passwordRejected > 0;
  // A key or a wrong password during a pull: it springs back and its release is refused.
  if ((keys || rejected || inp.unlocking === true) && stage.pull !== null && stage.pull.dir > 0) {
    stage.gestures.active = stage.gestures.active !== null ? { kind: "refused", x0: 0, y0: 0, t0: 0, travel: 0 } : null;
    if (inp.unlocking === true) {
      stage.pull = null;
      stage.pullBack = null;
    } else springBack(stage, now);
  }
  if (inp.unlocking === true) stage.pullBack = null;
  const G = stage.giant;
  if (G === null) return;
  // Unlocking removes the wall in this very step (safeguard (c)).
  if (inp.unlocking === true) {
    removeGiant(stage, band, now);
    return;
  }
  const fast = keys || rejected || feedEdge || (prevHooks && !stage.lockerHooks) || !stage.lockerHooks;
  if (fast) {
    if (stage.gestures.active !== null && (stage.gestures.active.kind === "push" || stage.gestures.active.kind === "wall")) {
      stage.gestures.active = { kind: "refused", x0: 0, y0: 0, t0: 0, travel: 0 };
    }
    G.pull = null;
    G.exitGiant(now, 0, GIANT_FAST_MS);
  }
}

function wallAccepts(stage, x, y) {
  const G = stage.giant;
  if (stage.mode !== "giant" || G === null || G.giant === null) return false;
  return G.giant.phase === "live" && x >= 0 && y >= 0 && x <= stage.surfaceW && y <= stage.surfaceH;
}

function pullStart(stage, band, y, t, dir, now) {
  if (dir > 0) {
    if (!giantAllowed(stage, now)) return false;
    stage.pull = { dir: 1, y0: y, d: 0, moved: false, hist: [[t, y]] };
    stage.pullBack = null;
    return true;
  }
  const G = stage.giant;
  if (G === null || G.giant === null || G.giant.phase !== "live") return false;
  G.pull = { dir: -1, y0: y, d: 0, moved: false, hist: [[t, y]] };
  G.pullBack = null;
  return true;
}

function activePull(stage) {
  if (stage.pull !== null) return stage.pull;
  return stage.giant !== null ? stage.giant.pull : null;
}

function pullMove(stage, y, t) {
  const P = activePull(stage);
  if (P === null) return;
  P.d = Math.max(0, (y - P.y0) * P.dir);
  P.hist.push([t, y]);
  for (let k = 0; k < 64 && P.hist.length > 2 && t - P.hist[0][0] > 120; k++) P.hist.shift();
  if (P.hist.length > 64) P.hist.splice(0, P.hist.length - 64);
  if (P.d > PULL_TAP_PX) P.moved = true;
}

/// The release of a pull (the mockup's `releasePull`): { go, k, dir }.
function pullRelease(stage, y, t) {
  const P = activePull(stage);
  if (P === null) return { go: false, k: 0, dir: 0 };
  pullMove(stage, y, t);
  const sH = stage.surfaceH;
  const a = P.hist[0], b = P.hist[P.hist.length - 1], v = ((b[1] - a[1]) * P.dir) / Math.max(16, b[0] - a[0]) * 1000; // px/s in the pull direction
  const go = P.d > sH * PULL_GO || (v > sH * PULL_FLICK && P.d >= sH * PULL_FLICK_MIN);
  const k = clamp(pullAmount(sH, P.d) / sH, 0, 1);
  const now = stage.simT;
  if (P.dir > 0) {
    if (!go) springBack(stage, now);
    else stage.pullK = k;
    return { go, k, dir: 1 };
  }
  const G = stage.giant;
  G.pull = null;
  if (go) G.exitGiant(now, k);
  else G.pullBack = { t0: now, s0: pullAmount(sH, P.d), dir: -1 };
  return { go: false, k, dir: -1 };
}

/// A pull that is let go short of the threshold, cancelled or refused springs back (750 ms).
function springBack(stage, now) {
  const P = stage.pull;
  stage.pull = null;
  if (P !== null && P.dir > 0 && P.moved) stage.pullBack = { t0: now, s0: pullAmount(stage.surfaceH, P.d), dir: 1 };
  const G = stage.giant;
  if (G !== null && G.pull !== null) {
    const Q = G.pull;
    G.pull = null;
    if (Q.moved) G.pullBack = { t0: now, s0: pullAmount(stage.surfaceH, Q.d), dir: -1 };
  }
}

/// The only entry into giant mode (spec section 7.1, safeguard (e)): called by the gesture core
/// on a completed pull from the notch. Every gate is checked again here.
function enterGiant(stage, band, k, now, inp) {
  const P = stage.pull;
  stage.pull = null;
  if (!giantAllowed(stage, now) || P === null || P.dir <= 0) {
    if (P !== null && P.moved) stage.pullBack = { t0: now, s0: pullAmount(stage.surfaceH, P.d), dir: 1 };
    return false;
  }
  const sim = bandSim(band);
  setRandom(stage.giantRng.next);
  try {
    const G = new GiantSim({ W: stage.bandW, H: stage.bandH, sW: stage.surfaceW, sH: stage.surfaceH, cols: stage.density, now });
    G.bandTop = 0;
    if (sim !== null) {
      for (const key of ["gx", "gy", "tgx", "tgy", "pgx", "pgy"]) if (finite(sim[key])) G[key] = sim[key];
      if (sim.s !== null && typeof sim.s === "object") for (const key of Object.keys(G.s)) if (finite(sim.s[key])) G.s[key] = sim.s[key];
      if (Array.isArray(sim.body)) {
        for (let i = 0; i < 2 && i < sim.body.length; i++) {
          for (const key of ["x", "y", "vx", "vy"]) if (finite(sim.body[i][key])) G.body[i][key] = sim.body[i][key];
        }
      }
      G.G.badStreak = finite(sim.badStreak) ? sim.badStreak : 0;
    }
    G.G.time = wallTime(inp.wall);
    G.wallPitch = wallPitch(stage.surfaceW, stage.surfaceH) * stage.pitchScale;
    G.mood = giantMood(stage, now);
    G.moodStart = now;
    G.lastMood = G.mood;
    applyGiantRects(stage, G);
    G.startGiant(now, k);
    if (stage.wall === null) stage.wall = newWall(stage);
    stage.giant = G;
    stage.mode = "giant";
    stage.pullBack = null;
    stage.lastTap = null;
    stage.giantSlow = 0;
    stage.entries = Math.min(stage.entries + 1, 1000000);
    cancelPaw(stage);
    return true;
  } finally {
    setRandom(null);
  }
}

function applyGiantRects(stage, G) {
  G.clockEl = null;
  for (const r of stage.keepOut) {
    if (r.kind === "clock") {
      const box = { left: r.x, top: r.y, width: r.w, height: r.h };
      G.clockEl = { getBoundingClientRect: () => box };
      break;
    }
  }
}

/// A tap on the live wall: a ripple and a glance; a second tap within 400 ms and 12 px shrinks
/// it (the mockup's click and double-click; taps are never delayed).
function wallTap(stage, x, y, t, now) {
  const G = stage.giant;
  if (G === null || G.giant === null) return;
  G.giantClick(x, y, now);
  const L = stage.lastTap;
  if (L !== null && t - L.t <= DOUBLE_TAP_MS && Math.hypot(x - L.x, y - L.y) <= DOUBLE_TAP_PX) {
    stage.lastTap = null;
    G.exitGiant(now);
    return;
  }
  stage.lastTap = { x, y, t };
}

/// The wall goes at once (unlocking, a fault, the watchdog): no animation, the notch is back.
function removeGiant(stage, band, now) {
  const G = stage.giant;
  stage.giant = null;
  stage.pull = null;
  stage.pullBack = null;
  if (stage.mode === "giant") stage.mode = "notch";
  if (G !== null) stage.lastExit = now;
  if (stage.wall !== null) planWall(stage.wall, null);
  stage.wallOn = false;
  void band;
}

/// The shrink ended: the notch shows again with the giant's gaze, and a little kick.
function finishGiant(stage, band, now) {
  const G = stage.giant;
  const sim = bandSim(band);
  if (G !== null && sim !== null) {
    for (const key of ["gx", "gy", "tgx", "tgy", "pgx", "pgy"]) if (finite(G[key])) sim[key] = G[key];
    for (let i = 0; i < 2; i++) for (const key of ["x", "y", "vx", "vy"]) if (finite(G.body[i][key])) sim.body[i][key] = G.body[i][key];
    kick(sim, 0, -0.1);
  }
  removeGiant(stage, band, now);
}

function newWall(stage) {
  return createWall(stage.surfaceW, stage.surfaceH, wallPitch(stage.surfaceW, stage.surfaceH), stage.bandW, stage.bandH, stage.bandW / stage.density);
}

function cancelPaw(stage) {
  stage.swipe.swipe = null;
}

function giantStep(stage, band, inp, now, stepMs) {
  const sim = bandSim(band);
  const G = stage.giant;
  if (G !== null) {
    setRandom(stage.giantRng.next);
    try {
      const mood = giantMood(stage, now);
      if (mood !== G.lastMood) {
        G.lastMood = mood;
        G.setMood(mood, now);
        if (G.giant !== null) G.giant.lastInput = now;
      }
      if (sim !== null && finite(sim.badStreak)) G.G.badStreak = sim.badStreak;
      G.G.time = wallTime(inp.wall);
      G.pointerScreen = stage.ptr;
      G.ptrHist = stage.ptrHist;
      G.pointerOut = stage.ptrOut;
      applyGiantRects(stage, G);
      G.wallPitch = wallPitch(stage.surfaceW, stage.surfaceH) * stage.pitchScale;
      let left = stepMs / 1000;
      let t = now - stepMs;
      for (let k = 0; k < 3 && left > 1e-9 && G.giant !== null; k++) {
        const dt = Math.min(left, 0.05);
        left -= dt;
        t += dt * 1000;
        G.now = t;
        G.update(t, dt);
      }
      G.now = now;
      if (G.giant === null || G.ended) {
        finishGiant(stage, band, now);
      } else {
        if (stepMs === 0 && G.gNow === null) G.update(now, 0);
        for (const key of ["gx", "gy"]) if (!finite(G[key])) throw new Error("giant state");
      }
    } finally {
      setRandom(null);
    }
  }
  // The view of this step: the giant, a pull or its spring back, or nothing.
  let view = null;
  if (stage.giant !== null && stage.giant.gNow !== null) {
    view = stage.giant.wallView(now);
  } else if (stage.mode === "notch" && sim !== null) {
    let s = null;
    if (stage.pull !== null && stage.pull.moved && !stage.reduced) s = pullAmount(stage.surfaceH, stage.pull.d);
    else if (stage.pullBack !== null && stage.pullBack.dir > 0) {
      const t = now - stage.pullBack.t0;
      if (t > 750) {
        stage.pullBack = null;
        kick(sim, 0, -0.04);
      } else s = stage.pullBack.s0 * Math.exp(-t / 140) * Math.cos(t / 75);
    }
    if (s !== null) view = bandWallView(stage, sim, s, now);
  }
  if (view !== null && stage.wall === null) stage.wall = newWall(stage);
  if (stage.wall !== null) planWall(stage.wall, view);
  stage.wallOn = view !== null;
  // The paw swipe: the notch only, nothing else on screen.
  const blocked = stage.reduced || stage.mode !== "notch" || view !== null || inp.companion === true || stage.pull !== null;
  const g = {
    sW: stage.surfaceW,
    W: stage.bandW,
    H: stage.bandH,
    bandTop: 0,
    now,
    pointer: stage.ptr,
    pointerOut: stage.ptrOut !== null,
    idle: sim !== null && sim.mood === "idle" && !sim.expr,
    blocked,
    step: sim !== null && sim.grid ? sim.grid.step : stage.bandW / stage.density,
    dotR: sim !== null && sim.grid ? sim.grid.dotR : stage.bandW / stage.density * 0.4,
  };
  if (blocked) cancelPaw(stage);
  setRandom(stage.giantRng.next);
  let look = null;
  try {
    look = updateSwipe(stage.swipe, g);
  } finally {
    setRandom(null);
  }
  if (look !== null && sim !== null) {
    if (look === "start") kick(sim, 0, 0.03);
    const L = look === "start" ? updateSwipe(stage.swipe, g) : look;
    if (L !== null && typeof L === "object") {
      sim.pointerGx = L.gx;
      sim.pointerGy = L.gy;
      sim.followUntil = sim.simT + 200;
    }
  }
  const dots = pawDots(stage.swipe, g);
  if (dots !== null || stage.pawOn) {
    if (stage.wall === null) stage.wall = newWall(stage);
    planPaw(stage.wall, dots);
  } else if (stage.wall !== null) planPaw(stage.wall, null);
  stage.pawOn = dots !== null;
}

/// The pull view of the band (the mockup's `pullView` drawn by `renderGiant`): the band's own
/// eyes (PR A's controller), scaled with the pull.
function bandWallView(stage, sim, s, now) {
  const geo = { sW: stage.surfaceW, sH: stage.surfaceH, W: stage.bandW, H: stage.bandH, bandTop: 0, step: sim.grid ? sim.grid.step : stage.bandW / stage.density };
  const o = pullViewOf(geo, s);
  const Z = o.z, W = stage.bandW, H = stage.bandH;
  const shx = o.cx - (W / 2) * Z, shy = o.cy - (H / 2) * Z;
  const eyes = eyeShapes(sim);
  const dotR = sim.grid ? sim.grid.dotR : 1;
  const classify = (X, Y) => {
    const c = classifyDot((X - shx) / Z, (Y - shy) / Z, eyes);
    return c === 1 ? 1 : c === 2 ? 2 : 0;
  };
  return {
    dim: o.dim, q4: o.q4, rad: o.rad, radT: o.radT, pitch: o.pitch, r: o.pitch * 0.32,
    gx0: shx + o.pitch / 2, gy0: shy + o.pitch / 2,
    classify, boxes: [eyeBox(eyes[0], dotR, Z, shx, shy), eyeBox(eyes[1], dotR, Z, shx, shy)],
    waves: [], waveR: 0, now, breath: 0, alarm: sim.mood === "alarm", hand: null, ripples: [], handSide: 1,
  };
}

/// The wall renderer's state (wall.mjs) when something of it is shown or must be hidden, else
/// null. LockEyesEyes.qml applies its pools' changes.
export function stageWall(stage) {
  return isStage(stage) ? stage.wall : null;
}

/// Whether the wall (giant, a pull or its spring back) is on screen: the band hides.
export function wallShown(stage) {
  return isStage(stage) && stage.wallOn === true;
}

/// Whether the wall animates (the pull, its spring back, the grow and the shrink, a live pointer,
/// ripples, an activity, the paw): the QML then steps it on every display frame (vsync, as the
/// moving companion); resting, dozing, asleep or capped it keeps the frame timer's pacing.
export function wallSmooth(stage) {
  if (!isStage(stage) || stage.capped) return false;
  if (!(stage.mode === "giant" || stage.wallOn || stage.pawOn || stage.pull !== null || stage.pullBack !== null)) return false;
  const iv = giantInterval(stage);
  return iv > 0 && iv <= 50;
}

/// Whether the paw swipe is on screen.
export function pawShown(stage) {
  return isStage(stage) && stage.pawOn === true;
}

/// Whether an exception of the giant faulted the stage (the QML then removes the module).
export function stageFaulted(stage) {
  return isStage(stage) && stage.faulted === true;
}

/// A snapshot of the pull and the giant for tests and the bench.
export function inspectGiant(stage) {
  if (!isStage(stage)) return { mode: "notch", phase: null, pulling: false, springing: false, wallOn: false };
  const G = stage.giant;
  const Gs = G !== null ? G.giant : null;
  return {
    mode: stage.mode,
    phase: Gs !== null ? Gs.phase : null,
    outMs: Gs !== null ? Gs.outMs : 0,
    act: Gs !== null && Gs.act ? Gs.act.name : null,
    deep: Gs !== null && Gs.deep === true,
    pulling: stage.pull !== null || (G !== null && G.pull !== null),
    springing: stage.pullBack !== null || (G !== null && G.pullBack !== null),
    wallOn: stage.wallOn === true,
    pawOn: stage.pawOn === true,
    dots: stage.wall !== null ? stage.wall.shownDots : 0,
    mood: G !== null ? G.mood : null,
    alarm: G !== null && G.mood === "alarm",
    waves: Gs !== null ? Gs.waves.length : 0,
    pitchScale: stage.pitchScale,
    level: stage.giantLevel,
    entries: stage.entries,
    lastExit: stage.lastExit,
    faulted: stage.faulted,
  };
}

/// Test and bench seam: the live giant simulation (never used by the renderer or the QML).
export function stageGiant(stage) {
  return isStage(stage) ? stage.giant : null;
}
