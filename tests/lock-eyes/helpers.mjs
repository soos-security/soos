// Shared helpers of the lock-screen eyes Node contract suite (GitHub #840, spec
// AI/architect_spec_lock_eyes.md section 9.2). Not a test file (no `.test.mjs` suffix).
//
// API contract of `packaging/quickshell/SoosLockEyes/core/index.mjs` used by the suite (the
// spec names the modules and the main entry points; the tester fixes the rest here):
//
//   createController({ seed, reduced, density, W, H, surfaceW, surfaceH }) -> ctrl
//       W x H is the band (module) size in px; surfaceW x surfaceH the lock surface (the band
//       sits at its top centre). `seed` seeds the only randomness (mulberry32).
//   tick(ctrl, nowMs, input)
//       Advances the simulation to `nowMs` (the controller's accumulated time, never the wall
//       clock). dt = (nowMs - previous nowMs) / 1000 clamped to [0, 0.05] s; a non-finite
//       nowMs changes nothing. `input` (every field optional):
//         feed:  { state, remoteView, alarm, eyes } (the parsed feed; a change is an input)
//         pointer: { x, y } in surface px (non-finite ignored, clamped to the surface)
//         pokes: taps on the module since the last tick
//         keystrokes: locker keystroke() calls since the last tick (no key value)
//         passwordRejected: locker passwordRejected() calls since the last tick
//         unlocking: true when the locker called unlocking()
//         wall: { month (1-12), day, hour, minute } local wall time (clock eggs only)
//   frame(ctrl, nowMs, { fx } = {}) -> pure snapshot (never changes ctrl):
//         { W, H, density, step, rows, dotR, count, xs, ys (Float32Array),
//           cls (Uint8Array of CLASS), glow (Float32Array, 0..1, 0 on every eye-class dot),
//           eyes: [left, right] shapes { cx, cy, rx, ry, pr, ... } (self-contained: what
//           classifyDot needs), mood, alarm (lit colour is the alarm red), reduced }
//       `{ fx: false }` classifies the same simulation state with the effect layer off.
//   inspect(ctrl) -> { mood, expr, roll, badStreak, pokes, fallRequested, faulted, degraded,
//         stretch, shake, hop, blink, lid, pupil, gx, gy, tgx, tgy, body: [{x, y}, {x, y}],
//         ripples, sparks (spark count of the last tick), z, dt (last clamped dt, s),
//         pointer, remoteGlance, night, deepSleep }
//       mood is one of idle, scan, intent, miss, bad, ok, alarm, sleep; expr one of null,
//       jelly, dizzy, squeeze, cross, derp, orbit, yawn.
//   frameInterval(ctrl, nowMs) -> 33 | 50 | 100 | 0 (0: no frame timer)
//   clockTimerActive(ctrl, nowMs) -> whether the 1 s wall-clock timer runs
//   reportFrameCost(ctrl, costMs) -> feeds the watchdog (step + paint time of one frame)
//   classifyDot(x, y, eyes) -> CLASS value for a band point and `frame(...).eyes`
//   moduleShape(W, H), insideModule(x, y, shape), dotGrid(W, H, density)
//       -> { step, rows, dotR, count, xs, ys }
//   parseFeedLine(text) -> { state, remoteView, alarm, eyes }
//   createRng(seed) -> { next(), range(a, b), pick([[name, weight], ...], history) }
//   paintBand(ctx, frame) draws one frame on a Context2D (whitelisted members only)
//   CLASS = { OFF, ON, HEART, EYE_DARK, HALO_DIM }

import * as Core from "../../packaging/quickshell/SoosLockEyes/core/index.mjs";

export { Core };

/// The band of a 1727 x 972 surface: 0.44 x 1727 = 760 px wide, 760 / 7.6 = 100 px tall.
export const W = 760;
export const H = 100;
export const SURFACE_W = 1727;
export const SURFACE_H = 972;

/// Wall times of the clock eggs (month is 1-based).
export const DAY = Object.freeze({ month: 6, day: 10, hour: 14, minute: 30 });
export const NIGHT = Object.freeze({ month: 6, day: 10, hour: 2, minute: 30 });
export const PI_TIME = Object.freeze({ month: 6, day: 10, hour: 3, minute: 14 });
export const VALENTINE = Object.freeze({ month: 2, day: 14, hour: 14, minute: 0 });

/// The default feed (eyes on, nothing happening).
export function feed(state = "idle", extra = {}) {
  return { state, remoteView: false, alarm: false, eyes: 124, ...extra };
}

export function makeCtrl(opts = {}) {
  return Core.createController({
    seed: 1,
    reduced: false,
    density: 124,
    W,
    H,
    surfaceW: SURFACE_W,
    surfaceH: SURFACE_H,
    ...opts,
  });
}

/// Ticks `ctrl` from `fromMs` (inclusive) to `toMs` (exclusive) every `stepMs`; `inputAt(t)`
/// returns the input of the tick at `t` (the feed and the wall time default to an idle feed
/// and DAY). `onTick(t)` runs after each tick. Returns the next time.
export function drive(ctrl, fromMs, toMs, stepMs, inputAt = () => ({}), onTick = () => {}) {
  let t = fromMs;
  for (; t < toMs; t += stepMs) {
    const input = { feed: feed(), wall: DAY, ...inputAt(t) };
    Core.tick(ctrl, t, input);
    onTick(t);
  }
  return t;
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

/// FNV-1a over a frame: classes, quantised glow, mood and rounded eye geometry.
export function hashFrame(fr) {
  let h = 0x811c9dc5;
  const mix = (byte) => {
    h ^= byte & 0xff;
    h = Math.imul(h, 0x01000193) >>> 0;
  };
  for (let i = 0; i < fr.cls.length; i++) mix(fr.cls[i]);
  for (let i = 0; i < fr.glow.length; i++) mix(Math.round(fr.glow[i] * 255));
  for (const c of String(fr.mood)) mix(c.charCodeAt(0));
  for (const e of fr.eyes) {
    for (const k of ["cx", "cy", "rx", "ry", "pr"]) {
      const v = Math.round((e[k] ?? 0) * 100);
      mix(v);
      mix(v >> 8);
      mix(v >> 16);
    }
  }
  return h >>> 0;
}

/// Eye classes (lit or dark parts of an eye).
export function isEyeClass(c) {
  return c === Core.CLASS.ON || c === Core.CLASS.HEART || c === Core.CLASS.EYE_DARK;
}

/// Counts of each class in a frame.
export function classCounts(fr) {
  const counts = new Map();
  for (let i = 0; i < fr.cls.length; i++) counts.set(fr.cls[i], (counts.get(fr.cls[i]) ?? 0) + 1);
  return counts;
}

/// Replaces Math.random, Date.now and performance.now with throwing stand-ins while `fn`
/// runs, so the core can only use the injected time and its seeded rng.
export function withoutAmbientTimeOrRandom(fn) {
  const saved = { random: Math.random, now: Date.now, perf: globalThis.performance };
  Math.random = () => {
    throw new Error("the core called Math.random");
  };
  Date.now = () => {
    throw new Error("the core called Date.now");
  };
  Object.defineProperty(globalThis, "performance", {
    configurable: true,
    get() {
      throw new Error("the core read performance");
    },
  });
  try {
    return fn();
  } finally {
    Math.random = saved.random;
    Date.now = saved.now;
    Object.defineProperty(globalThis, "performance", {
      configurable: true,
      writable: true,
      value: saved.perf,
    });
  }
}

/// Context2D members the painter may use (spec section 9.2 T-PAINT).
export const CTX_METHODS = Object.freeze([
  "beginPath",
  "closePath",
  "moveTo",
  "lineTo",
  "arc",
  "arcTo",
  "fill",
  "stroke",
  "fillRect",
  "clearRect",
  "save",
  "restore",
  "setTransform",
]);
export const CTX_PROPS = Object.freeze(["fillStyle", "strokeStyle", "lineWidth", "globalAlpha"]);

/// A recording fake Context2D that throws on any member outside the whitelist. `sink`
/// receives every call as [name, args] and every property set as ["set:" + name, value].
export function recordingContext(sink = []) {
  const state = { fillStyle: "#000000", strokeStyle: "#000000", lineWidth: 1, globalAlpha: 1 };
  const target = {};
  return new Proxy(target, {
    get(_, key) {
      if (typeof key === "symbol") return undefined;
      if (CTX_METHODS.includes(key)) {
        return (...args) => {
          sink.push([key, args]);
        };
      }
      if (CTX_PROPS.includes(key)) return state[key];
      throw new Error(`the painter used Context2D.${String(key)} (not whitelisted)`);
    },
    set(_, key, value) {
      if (typeof key === "string" && CTX_PROPS.includes(key)) {
        state[key] = value;
        sink.push(["set:" + key, value]);
        return true;
      }
      throw new Error(`the painter set Context2D.${String(key)} (not whitelisted)`);
    },
    has(_, key) {
      return CTX_METHODS.includes(key) || CTX_PROPS.includes(key);
    },
  });
}
