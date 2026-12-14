// T-BENCH (spec sections 5.10, 9.2; informative, never failing on time): the median step +
// frame + paint time at density 200 on V8. Not a QV4 figure; the merge gate of PR A is the
// host CPU check E-LEY3 on quickshell.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, feed, makeCtrl } from "./helpers.mjs";

test("T-BENCH (informative): median step + paint time at density 200", () => {
  const ctrl = makeCtrl({ density: 200, W: 845, H: 111, surfaceW: 1920, surfaceH: 1080 });
  const noop = () => {};
  const ctx = {
    beginPath: noop,
    closePath: noop,
    moveTo: noop,
    lineTo: noop,
    arc: noop,
    arcTo: noop,
    fill: noop,
    stroke: noop,
    fillRect: noop,
    clearRect: noop,
    save: noop,
    restore: noop,
    setTransform: noop,
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    globalAlpha: 1,
  };
  const times = [];
  for (let t = 0; t < 10_000; t += 33) {
    const start = process.hrtime.bigint();
    Core.tick(ctrl, t, { feed: feed(t < 5000 ? "idle" : "scanning"), wall: DAY });
    Core.paintBand(ctx, Core.frame(ctrl, t));
    times.push(Number(process.hrtime.bigint() - start) / 1e6);
  }
  times.sort((a, b) => a - b);
  const median = times[Math.floor(times.length / 2)];
  console.log(`T-BENCH: median step + frame + paint ${median.toFixed(3)} ms at density 200 (V8, informative)`);
  assert.ok(Number.isFinite(median));
});
