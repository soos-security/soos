// Owner ruling of 2026-12-17 (GitHub #840) with safeguard (f) of spec section 0.2: a host scan
// restart inside the scan-look cooldown does not shrink the giant, but a scan the band grants a
// look to does, in that same step, even when the cooldown ends between the stage's check and
// the band's tick.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, feed, makeGiantWorld, gstep, grun, enterLive } from "./giant_helpers.mjs";

function live() {
  const w = makeGiantWorld();
  grun(w, 400);
  assert.equal(enterLive(w).phase, "live");
  return w;
}

test("scan cooldown and giant: a restart on the step the cooldown ends shrinks the wall in that step", () => {
  for (const lead of [1, 10, 25, 49]) {
    const w = live();
    const sim = w.band.sim;
    sim.scanLeft = sim.simT - 1000;
    sim.scanQuietUntil = sim.simT + lead;
    w.feed = feed("scanning");
    gstep(w, w.t + 33);
    assert.equal(Core.inspectGiant(w.stage).phase, "out", `cooldown ending ${lead} ms ahead`);
  }
});

test("scan cooldown and giant: a restart well inside the cooldown leaves the wall up", () => {
  const w = live();
  const sim = w.band.sim;
  sim.scanLeft = sim.simT - 1000;
  sim.scanQuietUntil = sim.simT + 20_000;
  w.feed = feed("scanning");
  gstep(w, w.t + 33);
  assert.equal(Core.inspectGiant(w.stage).phase, "live");
  assert.notEqual(Core.inspect(w.band).mood, "scan", "and the band shows no scan look");
});
