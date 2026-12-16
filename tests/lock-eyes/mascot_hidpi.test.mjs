// Regression (host, 2026-12-15): on a 1.6 scale screen Qt's Context2D.getImageData reads the
// Canvas image in device pixels, so a sprite captured with a logical box held only the top-left
// 1/1.6 of the padlock and every blit of it showed a cut companion. The stage painter must read
// each sprite over the box scaled to device pixels and draw it back 1:1 in device pixels
// (a logical destination box made Qt shrink and re-enlarge the data: every dot became a ring).
import test from "node:test";
import assert from "node:assert/strict";
import { Core, makeWorld, fallen, stepWorld, SW, EPOCH } from "./mascot_helpers.mjs";
import { stageRecordingContext } from "./mascot_paint_helpers.mjs";

for (const dpr of [1, 1.25, 1.6, 2]) {
  test(`LEY30 T-HIDPI: sprites are read in device pixels and drawn back whole at scale ${dpr}`, () => {
    const pixel = 1 / dpr;
    const w = makeWorld();
    let t = fallen(w);
    const sink = [];
    const ctx = stageRecordingContext(sink);
    let reads = 0;
    let blits = 0;
    let gridKnown = false;
    for (let i = 0; i < 600; i++) {
      t += 33;
      stepWorld(w, t);
      const ws = w.stage.walker;
      if (ws === null) continue;
      if (ws.state === "impact" || ws.state === "stunned") ws.state = "ground";
      if (ws.state === "ground" && (ws.beh === null || ws.beh.type !== "walk")) {
        ws.beh = { type: "walk", t0: w.stage.simT, dur: 1e12, target: ws.x < SW / 2 ? SW * 0.85 : SW * 0.15, fast: false, stomps: 0, doze: false, nextLook: w.stage.simT, gx: 0, gy: 0 };
      }
      const fr = Core.stageFrame(w.stage, t);
      const r = Core.stageCanvasRect(w.stage);
      const plan = Core.planStage(w.stage, fr, t, pixel);
      if (!plan) continue;
      sink.length = 0;
      if (plan.full) Core.paintStage(ctx, fr, r.x, r.y);
      else Core.paintStagePartial(ctx, fr, plan, r.x, r.y);
      Core.stageDone(w.stage, fr, t);
      const v = fr.walker;
      // Canvas origin, side and walker pose on the device grid (a mid-pixel edge leaves
      // antialiased slivers of old frames on the host at 1.6).
      const whole = (n) => Math.abs(n * dpr - Math.round(n * dpr)) < 1e-6;
      // The scale reaches the stage with the first plan: checked from the second painted frame.
      if (gridKnown) {
        assert.ok(whole(r.x) && whole(r.y) && whole(r.w) && whole(r.h), `Canvas ${JSON.stringify(r)} on the device grid at scale ${dpr}`);
        assert.ok(whole(v.ox) && whole(v.oy), `pose ${v.ox},${v.oy} on the device grid at scale ${dpr}`);
      }
      gridKnown = true;
      let last = null;
      for (const [name, args] of sink) {
        if (name === "getImageData") {
          reads++;
          const [x, y, gw, gh] = args;
          for (const n of [x, y, gw, gh]) assert.ok(Number.isInteger(n), `whole device pixels: ${args}`);
          // The read covers the walker's drawn box, in device pixels of this Canvas.
          assert.ok(x <= (v.bbox.x - r.x) * dpr + 1 && y <= (v.bbox.y - r.y) * dpr + 1, `read origin ${args} at scale ${dpr}`);
          assert.ok(x + gw >= (v.bbox.x + v.bbox.w - r.x) * dpr - 1, `read right edge ${args} at scale ${dpr}`);
          assert.ok(y + gh >= (v.bbox.y + v.bbox.h - r.y) * dpr - 1, `read bottom edge ${args} at scale ${dpr}`);
        }
        if (name === "setTransform") last = args;
        if (name === "drawImage") {
          blits++;
          const [img, , , dw, dh] = args;
          // Drawn 1:1 in device pixels: the data at its natural size under a pose scaled by
          // 1 / ratio (a logical destination box makes Qt shrink the data and blur every dot).
          assert.equal(dw, img.width, "natural width");
          assert.equal(dh, img.height, "natural height");
          assert.ok(last !== null && Math.abs(Math.hypot(last[0], last[1]) * dpr - 1) < 1e-9, `pose scale ${last} at scale ${dpr}`);
        }
      }
    }
    assert.ok(reads > 0, "a sprite was captured");
    assert.ok(blits > 10, `sprites were blitted (${blits})`);
  });
}

// Regression (host, 2026-12-16): after the Canvas followed the walker its old pixels moved with
// it, and the "capture the sprite still on the canvas" shortcut cached a shifted mix (four eyes,
// a cut shackle) that every later blit showed. A paint after a Canvas move never reads the canvas
// before it has cleared and drawn the walker again. A throw loop moves the Canvas often.
test("LEY30 T-HIDPI: no sprite is read from a Canvas that just moved", () => {
  const w = makeWorld({ seed: 5 });
  let t = fallen(w);
  const sink = [];
  const ctx = stageRecordingContext(sink);
  let movedPaints = 0;
  let painted = null;
  let step = 0;
  for (let i = 0; i < 1800; i++) {
    t += 33;
    const ws = w.stage.walker;
    const events = [];
    if (ws !== null) {
      if (ws.state === "ground" && step === 0) {
        step = 1;
        events.push({ type: "press", x: ws.x, y: ws.y, t: EPOCH + t }, { type: "move", x: ws.x + 40, y: ws.y - 120, t: EPOCH + t + 1 });
      } else if (step === 1) {
        step = 0;
        const dir = ws.x < SW / 2 ? 1 : -1;
        events.push({ type: "move", x: ws.x + dir * 120, y: ws.y - 260, t: EPOCH + t }, { type: "release", x: ws.x + dir * 160, y: ws.y - 300, t: EPOCH + t + 1 });
      }
    }
    stepWorld(w, t, { events });
    if (Core.stageMode(w.stage) !== "companion") {
      painted = null;
      continue;
    }
    const fr = Core.stageFrame(w.stage, t);
    const r = Core.stageCanvasRect(w.stage);
    const plan = Core.planStage(w.stage, fr, t, 1 / 1.6);
    if (!plan) continue;
    sink.length = 0;
    if (plan.full) Core.paintStage(ctx, fr, r.x, r.y);
    else Core.paintStagePartial(ctx, fr, plan, r.x, r.y);
    Core.stageDone(w.stage, fr, t);
    const moved = painted !== null && (painted.x !== r.x || painted.y !== r.y) && painted.w === r.w && painted.h === r.h;
    painted = { x: r.x, y: r.y, w: r.w, h: r.h };
    if (!moved || plan.full) continue;
    movedPaints++;
    const firstClear = sink.findIndex(([n]) => n === "clearRect");
    const firstRead = sink.findIndex(([n]) => n === "getImageData");
    assert.ok(firstRead < 0 || (firstClear >= 0 && firstRead > firstClear), `a moved Canvas was read before it was repainted (${sink.slice(0, 4).map(([n]) => n)})`);
  }
  assert.ok(movedPaints > 20, `the Canvas moved (${movedPaints})`);
});
