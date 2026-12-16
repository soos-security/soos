// PR B1a of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// revision 3, sections 8 and 11.1, plan-evaluator finding 9): LEY31 T-FLASH-STAGE.
//
// PR A's WCAG 2.3.1 oracle (`flash_metric.mjs`, read-only) runs on every stage frame of scripted
// runs, rasterised by the fast whole-surface rasteriser of `mascot_helpers.mjs` on a 1920 x 1080
// surface downscaled to 480 x 270 (the 10 degree windows scale with it). The Canvas is emulated
// as the QML uses it: the band rectangle in "notch" mode (`paintBand`), the whole surface in
// "companion" mode (`paintStage`), its pixels kept between paints (Canvas.Image) and cleared on
// a geometry switch. Frames are taken every 33 ms (at least as often as the stage paints).

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, makeWorld, stepWorld, fallTaps, stageRaster, EPOCH } from "./mascot_helpers.mjs";
import { createFlashMeter } from "./flash_metric.mjs";

const SURF_W = 1920;
const SURF_H = 1080;
const SCALE = 0.25;
const RW = SURF_W * SCALE;
const RH = SURF_H * SCALE;
const STEP = 33;
const FPS = Math.round(1000 / STEP);

/// Runs `script(w, t)` (returns the extra input of the step at t) for `ms`, rasterising and
/// metering every frame. Returns the meter result and the modes and states seen.
function measure(script, ms, opts = {}) {
  const w = makeWorld(Object.assign({ surfaceW: SURF_W, surfaceH: SURF_H, seed: 21 }, opts));
  const ctx = stageRaster(RW, RH, SCALE);
  const m = createFlashMeter({ surfaceW: RW, surfaceH: RH, x0: 0, y0: 0, W: RW, H: RH, fps: FPS });
  const modes = new Set();
  const states = new Set();
  let mode = null;
  let maxMean = 0;
  for (let t = 0; t < ms; t += STEP) {
    stepWorld(w, t, script(w, t) || {});
    const now = Core.stageMode(w.stage);
    modes.add(now);
    const s = Core.inspectStage(w.stage);
    if (s.walker) states.add(s.walker.state);
    if (now !== mode) ctx.reset();
    mode = now;
    if (now === "notch") {
      ctx.setTransform(1, 0, 0, 1, w.bandX, 0);
      Core.paintBand(ctx, Core.frame(w.band, t));
      ctx.setTransform(1, 0, 0, 1, 0, 0);
    } else {
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      Core.paintStage(ctx, Core.stageFrame(w.stage, t));
    }
    let sum = 0;
    for (let i = 0; i < ctx.rgb.length; i++) sum += ctx.rgb[i];
    maxMean = Math.max(maxMean, sum / ctx.rgb.length);
    m.push(ctx.rgb);
  }
  return Object.assign(m.result(), { modes, states, maxMean });
}

/// Events of the script at simulation time `t` (one step of 33 ms).
function at(list, t) {
  return list.filter((e) => e.t > t - STEP && e.t <= t).map((e) => ({ type: e.type, x: e.x, y: e.y, t: EPOCH + e.t }));
}

test("LEY31 T-FLASH-STAGE: the rasteriser sees a full-surface strobe painted through it", () => {
  const ctx = stageRaster(RW, RH, SCALE);
  const m = createFlashMeter({ surfaceW: RW, surfaceH: RH, x0: 0, y0: 0, W: RW, H: RH, fps: FPS });
  for (let f = 0; f < FPS * 2; f++) {
    ctx.reset();
    ctx.fillStyle = f % 4 < 2 ? "#ffffff" : "#000000";
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(SURF_W, 0);
    ctx.lineTo(SURF_W, SURF_H);
    ctx.lineTo(0, SURF_H);
    ctx.closePath();
    ctx.fill();
    m.push(ctx.rgb);
  }
  assert.ok(m.result().windowFlashes > 3, "a 7.5 Hz strobe is caught");
});

test("LEY31 T-FLASH-STAGE: peel off, fall, land, stand, a throw and the flight home never flash", () => {
  const w0 = makeWorld({ surfaceW: SURF_W, surfaceH: SURF_H });
  const taps = fallTaps(w0);
  // Phases: the first ground frame after 8 s starts a throw; the first ground frame 4 s after
  // the throw carries it to the top and releases it there (home).
  let phase = 0;
  let mark = 0;
  let threw = false;
  let flew = false;
  const script = (w, t) => {
    const events = at(taps, t);
    const s = Core.inspectStage(w.stage);
    const onGround = s.walker && s.walker.state === "ground";
    const ev = (type, x, y, dt) => ({ type, x, y, t: EPOCH + t + dt });
    if (phase === 0 && onGround && t >= 8000) {
      events.push(ev("press", s.walker.x, s.walker.y, 0), ev("move", s.walker.x + 60, s.walker.y - 100, 15), ev("move", s.walker.x + 160, s.walker.y - 260, 30));
      phase = 1;
      mark = t;
    } else if (phase === 1) {
      events.push(ev("release", s.walker.x, s.walker.y, 0));
      threw = true;
      phase = 2;
      mark = t;
    } else if (phase === 2 && onGround && t - mark >= 4000) {
      events.push(ev("press", s.walker.x, s.walker.y, 0), ev("move", SURF_W / 2, SURF_H * 0.1, 20));
      phase = 3;
      mark = t;
    } else if (phase === 3 && t - mark >= 400) {
      events.push(ev("release", SURF_W / 2, SURF_H * 0.1, 0));
      flew = true;
      phase = 4;
    }
    return { events };
  };
  const r = measure(script, 34_000);
  assert.ok(r.modes.has("companion"), "the companion ran");
  assert.ok(r.states.has("fall"));
  assert.ok(threw && flew, `the script threw (${threw}) and flew it home (${flew})`);
  assert.ok(r.states.has("fly"), "it flew home");
  assert.ok(r.maxMean > 0.0005, `something was drawn (mean ${r.maxMean})`);
  assert.ok(r.windowFlashes <= 3, `WCAG general flash: ${r.windowFlashes} in 1 s`);
  assert.equal(r.redFlashes, 0, "WCAG red flash");
  assert.ok(r.bandFlashes <= 3, `whole-surface mean: ${r.bandFlashes} in 1 s`);
});

test("LEY31 T-FLASH-STAGE: the companion during the band's joy, alarm and wrong-password reactions never flashes", () => {
  const w0 = makeWorld({ surfaceW: SURF_W, surfaceH: SURF_H });
  const taps = fallTaps(w0);
  const script = (w, t) => {
    const out = { events: at(taps, t) };
    if (t > 12_000 && t % 3003 < STEP) out.unlocking = true;
    if (t > 12_000 && t % 2002 < STEP) out.passwordRejected = 1;
    if (t > 18_000) out.feed = { state: "idle", remoteView: false, alarm: true, eyes: 124 };
    return out;
  };
  const r = measure(script, 26_000);
  assert.ok(r.modes.has("companion"));
  assert.ok(r.windowFlashes <= 3, `WCAG general flash: ${r.windowFlashes}`);
  assert.equal(r.redFlashes, 0, "the alarm red never flashes");
});
