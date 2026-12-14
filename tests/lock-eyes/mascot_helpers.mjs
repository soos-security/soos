// Shared helpers of the lock-screen mascot Node contract suite, PR B1a (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md revision 3, section 11.1). Not a test file (no
// `.test.mjs` suffix). PR A's helpers.mjs and flash_metric.mjs are reused read-only.
//
// API contract of `packaging/quickshell/SoosLockEyes/core/index.mjs` added by B1a (the spec
// names the stage functions in section 2.2; the tester fixes the rest here):
//
//   createStage({ seed, reduced, density, bandW, bandH, surfaceW, surfaceH }) -> stage
//       Starts in "notch" mode. The band is the PR A band at the top centre of the surface,
//       at x = Math.round((surfaceW - bandW) / 2), y = 0 (as LockEyesEyes.qml places it).
//   stageTick(stage, band, nowMs, input) -> bandInput
//       One step. In this order: takes the band's fall request (`takeFallRequest(band)`, set
//       by the band's previous tick), consumes `input.events` in arrival order, advances the
//       stage to `nowMs`, and returns the input of the band's tick of the same step: every PR A
//       field of `input` (feed, wall, pointer, keystrokes, passwordRejected, unlocking) passed
//       through, and `pokes` = the taps on the notch completed in this step. It never ticks
//       the band: the caller runs `tick(band, nowMs, bandInput)` right after (so the QML step
//       keeps PR A's `Core.tick(` then `Core.faulted(` order).
//       `input` adds to PR A's tick input:
//         events: [{ type: "press" | "move" | "release" | "cancel", x, y, t }] in surface px;
//                 `t` is the QML Date.now() at arrival (only deltas between events count; a
//                 non-increasing t becomes previous + 1 ms, deltas clamp to [1, 1000] ms;
//                 non-finite coordinates drop the event)
//         pointerInside: HoverHandler.hovered
//         keepOut: [{ x, y, w, h, kind }] at most 4 used (section 3.4)
//         lockerHooks: bool (section 3.5)
//   stageFrame(stage, nowMs) -> pure snapshot for paintStage
//   paintStage(ctx, stageFrame) draws a stage frame on the whole-surface Canvas (whitelisted
//       Context2D members only, PR A's T-PAINT list), the band included while it is visible,
//       and ends with a clearRect of every keep-out rectangle in "companion" mode
//   stageMode(stage) -> "notch" | "companion" | "giant"
//   stageCanvasRect(stage), stageHitRect(stage) -> { x, y, w, h } in surface px
//   stageAccepts(stage, x, y) -> whether a press there belongs to the mascot (section 3.2)
//   stageInterval(stage, nowMs) -> 33 | 50 | 66 | 100 | 0 (section 9.2)
//   reportStageCost(stage, costMs) -> the stage watchdog (section 9.3)
//   bandVisible(stage) -> false while the notch is the walker
//   inspectStage(stage) -> {
//       mode, bandVisible,
//       walker: null in "notch" mode, else { state, behaviour, x, y, rot, vx, vy, vrot, scale,
//               pk, shk, bbox: { x, y, w, h } }
//           state: the physical state (wobble, fall, impact, stunned, grow, ground, held, fly,
//               landFeet, landSit, crash); behaviour: the brain's current behaviour in
//               "ground" (stand, walk, sit, look, home, poked, ... ; null otherwise)
//           x, y: the body centre (surface px); vx, vy (px/s), vrot (rad/s); scale against the
//               band; pk: notch (0) to padlock (1); shk: shackle growth (0..1)
//           bbox: everything drawn for the walker (body, shackle, limbs, props, particles)
//       shape: null in "notch" mode, else the walker outline { cx, y0, wt, wb, h, rt, rb } (px)
//       shackle: null in "notch" mode, else { lift, rot, liftMax }
//       brain: null in "notch" mode, else { energy, annoy, dizzy }
//       homeWeight: the current weight of the brain's `home` behaviour (0 in "notch" mode)
//       floorMs: ms since the walker last landed on the floor (0 while airborne or held)
//       keepOut: the validated rectangles in use [{ x, y, w, h, kind }] (the default central
//           rectangle when none is valid)
//       pitch: the walker's dot pitch (px)
//     }
//   takeFallRequest(band) -> the band's fallRequested, cleared
//   createPointerQueue() -> { events: [], dropped: 0 }
//   pushPointerEvent(queue, ev) -> true when the QML must run step(0) at once (press, release,
//       cancel; never a move). A move replaces a move that is last in the queue (coalescing,
//       finding N4). At most POINTER_QUEUE_CAP (32) events: overflow drops the oldest move
//       first and never leaves a lone press or release; `dropped` counts lost events
//       (saturating).
//   takePointerEvents(queue) -> the queued events in arrival order; the queue is emptied
//   lerpShape(P, Q, t), insideShape(x, y, P) (section 4.1)
//   PAD, PAD_W, COMPANION_SCALE (section 4.1)
//   createShackle({ bodyW, reduced }) -> { lift, rot, liftMax }
//   stepShackle(sh, dtSeconds, open) advances the three shackle springs (section 4.2)
//   Constants (core/constants.mjs, re-exported): PULL_TAP_PX, PULL_GO, PULL_FLICK, PULL_RUBBER,
//       PULL_FLICK_MIN, DOUBLE_TAP_MS, DOUBLE_TAP_PX, HOLD_TAP_MS, POINTER_QUEUE_CAP,
//       MAX_KEEP_OUT

import { Core, DAY, feed } from "./helpers.mjs";
import { parseColor } from "./flash_metric.mjs";

export { Core, DAY, feed };

/// The surface of PR A's helpers: the band is 760 x 100 px (U = 0.3 x 760 = 228 px).
export const SW = 1727;
export const SH = 972;

/// Offset of the event clock (the QML Date.now()); the core only uses deltas.
export const EPOCH = 1_765_000_000_000;

export function bandSize(surfaceW) {
  const bandW = Math.max(280, Math.min(960, surfaceW * 0.44));
  return { bandW, bandH: bandW / 7.6 };
}

/// A band controller and a stage over the same surface, as LockEyesEyes.qml builds them.
export function makeWorld(opts = {}) {
  const o = Object.assign({ seed: 7, reduced: false, density: 124, surfaceW: SW, surfaceH: SH }, opts);
  const { bandW, bandH } = bandSize(o.surfaceW);
  const band = Core.createController({
    seed: o.seed,
    reduced: o.reduced,
    density: o.density,
    W: bandW,
    H: bandH,
    surfaceW: o.surfaceW,
    surfaceH: o.surfaceH,
  });
  const stage = Core.createStage({
    seed: o.seed,
    reduced: o.reduced,
    density: o.density,
    bandW,
    bandH,
    surfaceW: o.surfaceW,
    surfaceH: o.surfaceH,
  });
  return {
    band,
    stage,
    bandW,
    bandH,
    surfaceW: o.surfaceW,
    surfaceH: o.surfaceH,
    bandX: Math.round((o.surfaceW - bandW) / 2),
    U: 0.3 * bandW,
    t: 0,
    pokes: 0,
    lastBandInput: null,
  };
}

/// One QML step: the stage step, then the band's tick with the returned input.
export function stepWorld(w, t, input = {}) {
  const full = Object.assign(
    { feed: feed(), wall: DAY, pointer: null, pointerInside: false, events: [], keepOut: [], lockerHooks: false },
    input,
  );
  const bin = Core.stageTick(w.stage, w.band, t, full);
  const pokes = bin !== null && typeof bin === "object" && typeof bin.pokes === "number" ? bin.pokes : 0;
  w.pokes += pokes;
  w.t = t;
  w.lastBandInput = bin;
  Core.tick(w.band, t, bin);
  return pokes;
}

/// Steps `w` from `from` (inclusive) to `to` (exclusive) every `stepMs`. `events` is a list of
/// pointer events whose `t` is on the simulation clock (ms); each step delivers the events with
/// previous step < t <= this step, shifted by EPOCH. `inputFn(t)` adds input fields;
/// `onStep(t, pokes)` runs after each step. Returns the next time.
export function run(w, from, to, stepMs, events = [], inputFn = () => ({}), onStep = () => {}) {
  const queue = events.slice().sort((a, b) => a.t - b.t);
  let k = 0;
  let t = from;
  for (; t < to; t += stepMs) {
    const batch = [];
    while (k < queue.length && queue[k].t <= t) {
      batch.push(shift(queue[k]));
      k++;
    }
    const extra = inputFn(t) || {};
    const evs = Array.isArray(extra.events) ? batch.concat(extra.events) : batch;
    const pokes = stepWorld(w, t, Object.assign({}, extra, { events: evs }));
    onStep(t, pokes);
  }
  return t;
}

function shift(ev) {
  return { type: ev.type, x: ev.x, y: ev.y, t: ev.t + EPOCH };
}

export const press = (x, y, t) => ({ type: "press", x, y, t });
export const moveTo = (x, y, t) => ({ type: "move", x, y, t });
export const releaseAt = (x, y, t) => ({ type: "release", x, y, t });
export const cancelAt = (x, y, t) => ({ type: "cancel", x, y, t });

/// A tap: press at (x, y) at `t`, release `holdMs` later moved by (dx, dy).
export function tapEvents(x, y, t, holdMs = 60, dx = 0, dy = 0) {
  return [press(x, y, t), releaseAt(x + dx, y + dy, t + holdMs)];
}

/// A point inside the notch outline (surface px), checked against PR A's moduleShape.
export function notchPoint(w) {
  const x = w.surfaceW / 2;
  const y = w.bandH * 0.35;
  const shape = Core.moduleShape(w.bandW, w.bandH);
  if (!Core.insideModule(x - w.bandX, y, shape)) throw new Error("the notch point is not inside the module");
  return { x, y };
}

/// Five taps on the notch (1000, 1500, ... 3000 ms): the band's fifth poke requests the fall.
export function fallTaps(w, from = 1000) {
  const p = notchPoint(w);
  const out = [];
  for (let i = 0; i < 5; i++) out.push(...tapEvents(p.x, p.y, from + i * 500, 60));
  return out;
}

/// Pokes the notch five times and runs until the walker stands on the floor (state "ground");
/// returns the time reached, or throws after `limitMs`.
export function fallen(w, stepMs = 33, limitMs = 30_000, inputFn = () => ({})) {
  let t = run(w, 0, 3200, stepMs, fallTaps(w), inputFn);
  for (; t < limitMs; t += stepMs) {
    stepWorld(w, t, inputFn(t) || {});
    const s = Core.inspectStage(w.stage);
    if (s.walker && s.walker.state === "ground") return t + stepMs;
  }
  throw new Error("the walker never reached the ground");
}

export function inside(r, x, y) {
  return x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
}

export function intersects(a, b) {
  return a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;
}

export function grow(r, d) {
  return { x: r.x - d, y: r.y - d, w: r.w + 2 * d, h: r.h + 2 * d };
}

/// A local deterministic PRNG for the tests' own random inputs (never the core's).
export function testRng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/// Every number reachable in a plain object or array is finite.
export function allFinite(v, path = "v", seen = new Set()) {
  if (typeof v === "number") {
    if (!Number.isFinite(v)) throw new Error(`${path} is ${v}`);
    return true;
  }
  if (v === null || typeof v !== "object" || seen.has(v)) return true;
  seen.add(v);
  for (const k of Object.keys(v)) allFinite(v[k], `${path}.${k}`, seen);
  return true;
}

/// Source without comments; string contents blanked (quotes kept).
export function codeOnly(src) {
  let out = "";
  let i = 0;
  const n = src.length;
  while (i < n) {
    const c = src[i];
    const d = src[i + 1];
    if (c === "/" && d === "/") {
      while (i < n && src[i] !== "\n") i++;
      continue;
    }
    if (c === "/" && d === "*") {
      i += 2;
      while (i < n && !(src[i] === "*" && src[i + 1] === "/")) i++;
      i += 2;
      continue;
    }
    if (c === '"' || c === "'" || c === "`") {
      out += c;
      i++;
      while (i < n && src[i] !== c) {
        if (src[i] === "\\") i++;
        i++;
      }
      out += c;
      i++;
      continue;
    }
    out += c;
    i++;
  }
  return out;
}

/// A rasterising Context2D for the whole surface, downscaled by `scale` into a W x H sRGB
/// buffer over the locker's black background (the fast rasteriser of T-FLASH-STAGE, spec
/// section 11.1 and plan-evaluator finding 9). Full-circle arcs are discs (a disc under
/// 0.75 px is splatted on its pixel with its area as coverage); any other path is a polygon
/// (partial arcs sampled, arcTo through its corner) filled even-odd at pixel centres;
/// fillRect and clearRect fill the bounding box of the transformed rectangle. The painter's
/// transform composes with the downscale. The buffer persists between frames like a
/// Canvas.Image; `reset()` clears it (a Canvas resize).
export function stageRaster(W, H, scale) {
  const rgb = new Float32Array(W * H * 3);
  let state = { fill: [0, 0, 0, 1], alpha: 1, t: [1, 0, 0, 1, 0, 0] };
  const stack = [];
  let polys = [];
  let cur = null;
  let discs = [];
  const pt = (x, y) => {
    const [a, b, c, d, e, f] = state.t;
    return [(a * x + c * y + e) * scale, (b * x + d * y + f) * scale];
  };
  const blend = (i, col, al) => {
    const k = i * 3;
    rgb[k] = rgb[k] * (1 - al) + col[0] * al;
    rgb[k + 1] = rgb[k + 1] * (1 - al) + col[1] * al;
    rgb[k + 2] = rgb[k + 2] * (1 - al) + col[2] * al;
  };
  const rectBox = (x, y, w, h) => {
    const ps = [pt(x, y), pt(x + w, y), pt(x, y + h), pt(x + w, y + h)];
    const xs = ps.map((p) => p[0]);
    const ys = ps.map((p) => p[1]);
    return [
      Math.max(0, Math.floor(Math.min(...xs))),
      Math.min(W, Math.ceil(Math.max(...xs))),
      Math.max(0, Math.floor(Math.min(...ys))),
      Math.min(H, Math.ceil(Math.max(...ys))),
    ];
  };
  const ctx = {
    rgb,
    width: W,
    height: H,
    reset() {
      rgb.fill(0);
    },
    beginPath() {
      polys = [];
      cur = null;
      discs = [];
    },
    closePath() {
      cur = null;
    },
    moveTo(x, y) {
      cur = [pt(x, y)];
      polys.push(cur);
    },
    lineTo(x, y) {
      if (cur === null) {
        cur = [];
        polys.push(cur);
      }
      cur.push(pt(x, y));
    },
    arcTo(x1, y1) {
      ctx.lineTo(x1, y1);
    },
    arc(x, y, r, a0, a1, ccw) {
      if (Math.abs(a1 - a0) >= Math.PI * 2 - 1e-6) {
        const [a, b, c, d] = state.t;
        const k = Math.sqrt(Math.abs(a * d - b * c));
        const [cx, cy] = pt(x, y);
        discs.push([cx, cy, Math.abs(r) * k * scale]);
        cur = null;
        return;
      }
      let span = a1 - a0;
      if (ccw && span > 0) span -= Math.PI * 2;
      if (!ccw && span < 0) span += Math.PI * 2;
      for (let i = 0; i <= 8; i++) {
        const a = a0 + (span * i) / 8;
        ctx.lineTo(x + r * Math.cos(a), y + r * Math.sin(a));
      }
    },
    fill() {
      const col = state.fill;
      const al = col[3] * state.alpha;
      if (al <= 0) return;
      const edges = [];
      let y0 = H;
      let y1 = 0;
      for (const p of polys) {
        if (p.length < 3) continue;
        for (let i = 0; i < p.length; i++) {
          const a = p[i];
          const b = p[(i + 1) % p.length];
          if (a[1] === b[1]) continue;
          edges.push([a[0], a[1], b[0], b[1]]);
          y0 = Math.min(y0, a[1], b[1]);
          y1 = Math.max(y1, a[1], b[1]);
        }
      }
      if (edges.length > 0) {
        const ya = Math.max(0, Math.floor(y0));
        const yb = Math.min(H - 1, Math.ceil(y1));
        for (let y = ya; y <= yb; y++) {
          const sy = y + 0.5;
          const xs = [];
          for (const [ax, ay, bx, by] of edges) {
            if ((ay <= sy && by > sy) || (by <= sy && ay > sy)) xs.push(ax + ((sy - ay) * (bx - ax)) / (by - ay));
          }
          xs.sort((p, q) => p - q);
          for (let i = 0; i + 1 < xs.length; i += 2) {
            const xa = Math.max(0, Math.ceil(xs[i] - 0.5));
            const xb = Math.min(W - 1, Math.floor(xs[i + 1] - 0.5));
            for (let x = xa; x <= xb; x++) blend(y * W + x, col, al);
          }
        }
      }
      for (const [cx, cy, r] of discs) {
        if (!(Number.isFinite(cx) && Number.isFinite(cy) && Number.isFinite(r))) continue;
        if (r < 0.75) {
          const x = Math.floor(cx);
          const y = Math.floor(cy);
          if (x >= 0 && x < W && y >= 0 && y < H) blend(y * W + x, col, al * Math.min(1, Math.PI * r * r));
          continue;
        }
        const xa = Math.max(0, Math.floor(cx - r));
        const xb = Math.min(W - 1, Math.ceil(cx + r));
        const ya = Math.max(0, Math.floor(cy - r));
        const yb = Math.min(H - 1, Math.ceil(cy + r));
        const r2 = r * r;
        for (let y = ya; y <= yb; y++) {
          const dy = y + 0.5 - cy;
          for (let x = xa; x <= xb; x++) {
            const dx = x + 0.5 - cx;
            if (dx * dx + dy * dy <= r2) blend(y * W + x, col, al);
          }
        }
      }
    },
    stroke() {},
    fillRect(x, y, w, h) {
      const col = state.fill;
      const al = col[3] * state.alpha;
      const [xa, xb, ya, yb] = rectBox(x, y, w, h);
      for (let py = ya; py < yb; py++) for (let px = xa; px < xb; px++) blend(py * W + px, col, al);
    },
    clearRect(x, y, w, h) {
      const [xa, xb, ya, yb] = rectBox(x, y, w, h);
      for (let py = ya; py < yb; py++)
        for (let px = xa; px < xb; px++) {
          const k = (py * W + px) * 3;
          rgb[k] = rgb[k + 1] = rgb[k + 2] = 0;
        }
    },
    save() {
      stack.push({ fill: state.fill, alpha: state.alpha, t: state.t.slice() });
    },
    restore() {
      if (stack.length > 0) state = stack.pop();
    },
    setTransform(a, b, c, d, e, f) {
      state.t = [a, b, c, d, e, f];
    },
    set fillStyle(v) {
      state.fill = parseColor(v);
    },
    get fillStyle() {
      return "";
    },
    set strokeStyle(v) {
      parseColor(v);
    },
    get strokeStyle() {
      return "";
    },
    lineWidth: 1,
    set globalAlpha(v) {
      state.alpha = Math.min(1, Math.max(0, Number(v)));
    },
    get globalAlpha() {
      return state.alpha;
    },
  };
  return ctx;
}
