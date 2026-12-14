// LEY12 T-FLASH (spec section 5.9, C2, WCAG 2.3.1; plan-evaluator report finding 1): nothing
// the band draws flashes. Every mood (idle, scan, intent, miss, bad, ok, alarm, sleep) and a
// scripted blink burst run 20 s at 60 Hz with both motion settings; the painted frames are
// rasterised and composited at their screen position (top centre) and checked with the WCAG
// general and red flash rules and with the band-local rule (the band's mean relative luminance
// flashes at most 3 times in any 1 s).
//
// The surface is 1024 x 576 px: the WCAG window is then exactly 341 x 256 px, and the band
// (0.44 x 1024 = 450 px wide, 450 / 7.6 = 59 px tall) keeps the same proportions as on any other
// surface, so the result is the one of a 1920 x 1080 surface.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, feed } from "./helpers.mjs";
import { createFlashMeter, rasterContext, parseColor, luminance } from "./flash_metric.mjs";

const SURFACE_W = 1024;
const SURFACE_H = 576;
const BW = 450;
const BH = 59;
const X0 = Math.round((SURFACE_W - BW) / 2);
const FPS = 60;
const SECONDS = 20;

function meter(W = BW, H = BH, x0 = X0, y0 = 0, surfaceW = SURFACE_W, surfaceH = SURFACE_H) {
  return createFlashMeter({ surfaceW, surfaceH, x0, y0, W, H, fps: FPS });
}

function solid(W, H, color) {
  const [r, g, b] = parseColor(color);
  const rgb = new Float32Array(W * H * 3);
  for (let i = 0; i < W * H; i++) {
    rgb[i * 3] = r;
    rgb[i * 3 + 1] = g;
    rgb[i * 3 + 2] = b;
  }
  return rgb;
}

// ---------------------------------------------------------------------------------------------
// The oracle itself.
// ---------------------------------------------------------------------------------------------

test("LEY12 T-FLASH oracle: luminance and colours", () => {
  assert.ok(Math.abs(luminance(1, 1, 1) - 1) < 1e-3);
  assert.equal(luminance(0, 0, 0), 0);
  assert.ok(Math.abs(luminance(1, 0, 0) - 0.2126) < 1e-3);
  assert.deepEqual(parseColor("#ff5c5c").map((v) => Math.round(v * 255)), [255, 92, 92, 255]);
  assert.deepEqual(parseColor("rgba(255, 255, 255, 0.09)"), [1, 1, 1, 0.09]);
  assert.throws(() => parseColor("hsl(0, 0%, 0%)"));
});

test("LEY12 T-FLASH oracle: a band strobing at 10 Hz fails the band rule; 2 Hz passes; steady passes", () => {
  const black = solid(BW, BH, "#000000");
  const white = solid(BW, BH, "#ffffff");
  const run = (hz) => {
    const m = meter();
    const half = FPS / (2 * hz);
    for (let f = 0; f < FPS * 3; f++) m.push(hz === 0 ? black : Math.floor(f / half) % 2 ? white : black);
    return m.result();
  };
  assert.ok(run(10).bandFlashes > 3, "10 Hz strobe");
  assert.ok(run(4).bandFlashes > 3, "4 Hz strobe");
  assert.ok(run(2).bandFlashes <= 3, "2 Hz");
  assert.equal(run(0).bandFlashes, 0, "steady");
  // The band alone covers less than 25 % of any window: the window rule cannot fail for it
  // (evaluator finding 1), which is why the band rule binds in PR A.
  assert.equal(run(10).windowFlashes, 0);
});

test("LEY12 T-FLASH oracle: a full-surface strobe fails the WCAG window rule and a red one the red rule", () => {
  const W = 128;
  const H = 72;
  const black = solid(W, H, "#000000");
  const white = solid(W, H, "#ffffff");
  const red = solid(W, H, "#ff0000");
  const m = createFlashMeter({ surfaceW: W, surfaceH: H, x0: 0, y0: 0, W, H, fps: FPS });
  for (let f = 0; f < FPS * 2; f++) m.push(Math.floor(f / 6) % 2 ? white : black);
  assert.ok(m.result().windows > 0);
  assert.ok(m.result().windowFlashes > 3, "5 Hz full-surface strobe");
  const r = createFlashMeter({ surfaceW: W, surfaceH: H, x0: 0, y0: 0, W, H, fps: FPS });
  for (let f = 0; f < FPS; f++) r.push(f >= 20 && f < 40 ? red : black);
  assert.ok(r.result().redFlashes >= 1, "one saturated red flash");
  const slow = createFlashMeter({ surfaceW: W, surfaceH: H, x0: 0, y0: 0, W, H, fps: FPS });
  for (let f = 0; f < FPS * 3; f++) slow.push(Math.floor(f / 30) % 2 ? white : black);
  assert.ok(slow.result().windowFlashes <= 3, "1 Hz passes the window rule");
});

// ---------------------------------------------------------------------------------------------
// The core.
// ---------------------------------------------------------------------------------------------

const SCENARIOS = {
  idle: (t) => ({ keystrokes: t % 5008 === 0 ? 1 : 0 }),
  scan: () => ({ feed: feed("scanning") }),
  intent: () => ({ feed: feed("awaiting_intent") }),
  miss: (t) => ({ feed: feed(Math.floor(t / 2000) % 2 ? "not_recognized" : "idle") }),
  bad: (t) => ({ passwordRejected: t % 2000 === 0 ? 1 : 0 }),
  ok: (t) => ({ unlocking: t % 3008 === 0 }),
  alarm: (t) => ({ feed: feed("idle", { alarm: true, remoteView: Math.floor(t / 5000) % 2 === 1 }) }),
  sleep: () => ({}),
  // Pokes every 704 ms (each one a blink, then dizzy and squeeze) plus fast typing.
  burst: (t) => ({ pokes: t % 704 === 0 ? 1 : 0, keystrokes: t % 96 === 0 ? 1 : 0 }),
};

/// Runs `scenario` and measures its last 20 s (the sleep scenario first falls asleep).
function measure(name, reduced) {
  const ctrl = Core.createController({
    seed: 4,
    reduced,
    density: 124,
    W: BW,
    H: BH,
    surfaceW: SURFACE_W,
    surfaceH: SURFACE_H,
  });
  const shape = Core.moduleShape(BW, BH);
  const ctx = rasterContext(BW, BH, (x, y) => Core.insideModule(x, y, shape));
  const m = meter();
  const lead = name === "sleep" ? 21_000 : 0;
  const frameMs = 1000 / FPS;
  for (let t = 0; t < lead; t += 16) Core.tick(ctrl, t, { feed: feed(), wall: DAY });
  let lastMood = "";
  for (let f = 0; f < FPS * SECONDS; f++) {
    const t = lead + Math.round(f * frameMs);
    const tq = t - (t % 16);
    Core.tick(ctrl, t, { feed: feed(), wall: DAY, ...SCENARIOS[name](tq) });
    ctx.reset();
    Core.paintBand(ctx, Core.frame(ctrl, t));
    m.push(ctx.rgb);
    lastMood = Core.inspect(ctrl).mood;
  }
  return { ...m.result(), lastMood };
}

for (const reduced of [false, true]) {
  for (const name of Object.keys(SCENARIOS)) {
    test(`LEY12 T-FLASH: ${name} never flashes (${reduced ? "reduced" : "full"} motion)`, () => {
      const r = measure(name, reduced);
      assert.equal(r.frames, FPS * SECONDS);
      assert.ok(r.bandMaxMean > 0.003, `the band was drawn (max mean luminance ${r.bandMaxMean})`);
      assert.ok(r.bandFlashes <= 3, `band-local rule: ${r.bandFlashes} flashes in 1 s`);
      assert.ok(r.windowFlashes <= 3, `WCAG general flash: ${r.windowFlashes} flashes in 1 s`);
      assert.equal(r.redFlashes, 0, "WCAG red flash");
      if (name === "sleep") assert.equal(r.lastMood, "sleep");
      if (name === "alarm") assert.equal(r.lastMood, "alarm");
    });
  }
}
