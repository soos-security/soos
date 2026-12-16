// Stage controller of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 2.2, 2.3, 3.2-3.4, 4.7, 9.1-9.3): owns the
// mode (notch or companion in PR B1a; giant arrives with PR C), the single Canvas geometry,
// the pointer gestures, the keep-out rectangles, the walker and the stage watchdog.
//
// Pure: time is the injected `nowMs` and the events' own `t`, randomness the stage's own
// `createRng(seed ^ 0x9e3779b9)` stream (PR A's band frame hashes are unchanged). The band
// controller is never ticked here: `stageTick` returns the band's input of the same step.

import { DEFAULT_DENSITY, DENSITIES, MAX_KEEP_OUT } from "./constants.mjs";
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
  const api = {
    notchHit: (x, y) => stage.mode === "notch" && insideModule(x - stage.bandX, y, stage.notchShape),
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
  return walkerHit(stage, stage.walker, x, y);
}

/// The stage frame interval (section 9.2): 0 in "notch" mode (the band paces itself); in
/// "companion" mode 50 ms for the resting behaviours, else 33 ms; at least 66 ms once the
/// stage watchdog capped it.
export function stageInterval(stage, nowMs) {
  void nowMs;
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
  return !isStage(stage) || stage.mode === "notch";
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
