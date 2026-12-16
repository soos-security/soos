// Owner ruling of 2026-12-16 (GitHub #840): the host reports `scanning` for the whole lock, so
// the scan look (band mood "scan" with its ripples and sparkles, the companion's look up, the
// giant's scan look) lasts T.scanLook (5.5 s) after each transition into `scanning`; then
// the mood is computed as if idle until the state leaves scanning and enters it again.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, feed } from "./helpers.mjs";

function band(seed = 1) {
  return Core.createController({ seed, density: 124, W: 760, H: 100, surfaceW: 1727, surfaceH: 972 });
}

test("scan window: scanning held 10 minutes is a scan look only for its first ~5.5 s", () => {
  const c = band();
  for (let t = 0; t <= 2000; t += 50) Core.tick(c, t, { feed: feed("idle"), wall: DAY });
  const start = 2050;
  let lastScan = -1;
  const moods = new Set();
  for (let t = start; t <= start + 600_000; t += 50) {
    Core.tick(c, t, { feed: feed("scanning"), wall: DAY });
    const m = Core.inspect(c).mood;
    if (m === "scan") lastScan = t;
    if (t - start > 6500) moods.add(m);
  }
  assert.ok(Core.T.scanLook >= 5000 && Core.T.scanLook <= 6000, `one constant of about 5.5 s (${Core.T.scanLook})`);
  assert.ok(lastScan >= start && lastScan - start < Core.T.scanLook + 100, `scan until ${lastScan - start} ms after the transition`);
  for (const m of moods) assert.ok(m === "idle" || m === "sleep", `then idle or asleep (${m})`);
  assert.ok(moods.has("sleep"), "and it falls asleep as when idle");
});

test("scan window: leaving scanning and entering it again starts a new scan look", () => {
  const c = band(2);
  let t = 0;
  const run = (state, ms) => {
    const end = t + ms;
    const seen = [];
    for (; t < end; t += 50) {
      Core.tick(c, t, { feed: feed(state), wall: DAY });
      seen.push(Core.inspect(c).mood);
    }
    return seen;
  };
  run("idle", 1000);
  assert.ok(run("scanning", 8000).slice(0, 40).includes("scan"));
  assert.ok(!run("scanning", 6000).slice(-40).includes("scan"), "a held scan is over");
  run("idle", 500);
  assert.ok(run("scanning", 1000).includes("scan"), "a new transition looks again");
  // Other states are unchanged: awaiting_intent keeps its look for as long as it lasts.
  run("idle", 500);
  const intent = run("awaiting_intent", 10_000);
  assert.ok(intent.slice(-20).every((m) => m === "intent"), "intent is not bounded");
});
