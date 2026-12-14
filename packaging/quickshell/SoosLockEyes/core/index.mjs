// Public surface of the lock-screen eyes core (GitHub #840, spec section 5.1). TDD red stubs:
// the developer implements every function; the Node contract suite in tests/lock-eyes fixes
// their behaviour.

export * from "./constants.mjs";
export { createRng } from "./rng.mjs";
export { clamp, ease, lerp, approach, wrapAngle, segDist } from "./math.mjs";
export { moduleShape, insideModule, dotGrid } from "./geometry.mjs";
export { classifyDot } from "./eyes.mjs";
export { parseFeedLine } from "./feed.mjs";
export { paintBand } from "./painter.mjs";

export function createController(opts) { void opts; return {}; }
export function tick(ctrl, nowMs, input) { void ctrl; void nowMs; void input; }
export function frame(ctrl, nowMs, opts) {
  void ctrl; void nowMs; void opts;
  return {
    W: 0, H: 0, density: 0, step: 0, rows: 0, dotR: 0, count: 0,
    xs: new Float32Array(0), ys: new Float32Array(0),
    cls: new Uint8Array(0), glow: new Float32Array(0),
    eyes: [], mood: "idle", alarm: false, reduced: false,
  };
}
export function inspect(ctrl) {
  void ctrl;
  return {
    mood: "idle", expr: null, roll: false, badStreak: 0, pokes: 0, fallRequested: false,
    faulted: false, degraded: false, stretch: 0, shake: 0, hop: 0, blink: 0, lid: 0,
    pupil: 1, gx: 0, gy: 0, tgx: 0, tgy: 0, body: [{ x: 0, y: 0 }, { x: 0, y: 0 }],
    ripples: 0, sparks: 0, z: 0, dt: 0, pointer: null, remoteGlance: false,
    night: false, deepSleep: false,
  };
}
export function frameInterval(ctrl, nowMs) { void ctrl; void nowMs; return 16; }
export function clockTimerActive(ctrl, nowMs) { void ctrl; void nowMs; return true; }
export function reportFrameCost(ctrl, costMs) { void ctrl; void costMs; }
