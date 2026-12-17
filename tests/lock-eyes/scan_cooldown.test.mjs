// Owner ruling of 2026-12-17 (GitHub #840): the host restarts its face scan in cycles, so each
// restart was a new transition into `scanning` and replayed the 5.5 s scan look in a loop. A
// scan look now waits for a cooldown (T.scanCooldown from the start of the previous look),
// doubled at each look granted while cycling up to T.scanCooldownMax, and reset once the feed
// stays out of scanning for T.scanCooldownReset.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, feed } from "./helpers.mjs";

function band(seed = 1) {
  return Core.createController({ seed, density: 124, W: 760, H: 100, surfaceW: 1727, surfaceH: 972 });
}

// Runs `ms` of a state, returns the number of scan looks started (mood switching into "scan").
function runner(c) {
  let t = 0;
  let prev = "idle";
  return {
    run(state, ms) {
      let looks = 0;
      const end = t + ms;
      for (; t < end; t += 50) {
        Core.tick(c, t, { feed: feed(state), wall: DAY });
        const m = Core.inspect(c).mood;
        if (m === "scan" && prev !== "scan") looks += 1;
        prev = m;
      }
      return looks;
    },
  };
}

test("scan cooldown: constants are bounded and ordered", () => {
  const T = Core.T;
  assert.ok(T.scanCooldown > T.scanLook && T.scanCooldown <= 14000, `first cooldown ${T.scanCooldown}`);
  assert.ok(T.scanCooldownMax >= 60000 && T.scanCooldownMax <= 600000, `max ${T.scanCooldownMax}`);
  assert.ok(T.scanCooldownReset >= 30000, `reset ${T.scanCooldownReset}`);
});

test("scan cooldown: a scan restarting every 6 s for 10 minutes looks only a handful of times", () => {
  const c = band();
  const r = runner(c);
  r.run("idle", 1000);
  let looks = 0;
  for (let k = 0; k < 100; k += 1) {
    looks += r.run("scanning", 5000);
    looks += r.run("idle", 1000);
  }
  // 12 s, 24 s, 48 s, 96 s, 192 s, then every 300 s: about 7 looks in 600 s, never 100.
  assert.ok(looks >= 2 && looks <= 9, `${looks} scan looks in 10 minutes of cycling`);
});

test("scan cooldown: the first scan after a quiet minute always looks, and the cooldown starts over", () => {
  const c = band(3);
  const r = runner(c);
  r.run("idle", 1000);
  for (let k = 0; k < 40; k += 1) {
    r.run("scanning", 3000);
    r.run("idle", 500);
  }
  r.run("idle", Core.T.scanCooldownReset + 1000);
  assert.equal(r.run("scanning", 2000), 1, "a scan after a long idle looks at once");
  r.run("idle", 500);
  assert.equal(r.run("scanning", 2000), 0, "a restart inside the first cooldown does not");
  r.run("idle", Core.T.scanCooldown);
  assert.equal(r.run("scanning", 2000), 1, "after the first cooldown it looks again");
});

test("scan cooldown: a quiet minute clears even a long pending cooldown", () => {
  const c = band(5);
  const r = runner(c);
  r.run("idle", 1000);
  // Cycle long enough for the cooldown to reach its 5 minute cap.
  for (let k = 0; k < 120; k += 1) {
    r.run("scanning", 5000);
    r.run("idle", 1000);
  }
  r.run("idle", Core.T.scanCooldownReset + 10_000);
  assert.equal(r.run("scanning", 2000), 1, "the first scan after a quiet minute looks at once");
});
