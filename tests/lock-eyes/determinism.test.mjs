// LEY7 T-RNG (spec sections 4.2, 5.1, C4): the core is deterministic. Its only randomness is
// the seeded rng and its only time is the injected `nowMs`: the same seed and the same scripted
// inputs give the identical 60 s frame-hash sequence at 60 Hz, another seed gives another
// sequence, and the core never touches Math.random, Date or performance.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, NIGHT, feed, makeCtrl, hashFrame, withoutAmbientTimeOrRandom } from "./helpers.mjs";

/// The scripted inputs of the tick at `t` after the tick at `prev` (one-shot events fire on the
/// first tick at or after their time).
function script(prev, t) {
  const at = (when) => prev < when && when <= t;
  let state = "idle";
  if (t >= 5000 && t < 9000) state = "scanning";
  else if (t >= 10_000 && t < 12_000) state = "not_recognized";
  else if (t >= 14_000 && t < 17_000) state = "awaiting_intent";
  const input = {
    feed: feed(state, { alarm: t >= 20_000 && t < 26_000, remoteView: t >= 27_000 && t < 34_000 }),
    wall: t < 52_000 ? DAY : NIGHT,
  };
  if (t >= 30_000 && t < 33_000) input.pointer = { x: 200 + ((t / 5) % 1300), y: 50 + ((t / 7) % 400) };
  if (at(35_000) || at(35_500) || at(36_000)) input.pokes = 1;
  for (let k = 40_000; k < 40_800; k += 100) if (at(k)) input.keystrokes = 1;
  if (at(45_000)) input.passwordRejected = 1;
  if (at(50_000)) input.unlocking = true;
  return input;
}

function hashes(seed, density = 124) {
  return withoutAmbientTimeOrRandom(() => {
    const ctrl = makeCtrl({ seed, density });
    const out = [];
    let prev = -1;
    for (let i = 0; i < 3600; i++) {
      const t = Math.round((i * 1000) / 60);
      Core.tick(ctrl, t, script(prev, t));
      prev = t;
      out.push(hashFrame(Core.frame(ctrl, t)));
    }
    return out;
  });
}

test("LEY7 T-RNG: same seed, same 60 s frame-hash sequence; another seed differs", () => {
  const a = hashes(1);
  const b = hashes(1);
  assert.equal(a.length, 3600);
  assert.deepEqual(a, b);
  assert.ok(new Set(a).size > 100, "the frames change over the run");
  const c = hashes(2);
  assert.notDeepEqual(a, c, "another seed gives another run");
});

test("LEY7 T-RNG: determinism holds at every density", () => {
  for (const density of [160, 200]) {
    const a = hashes(3, density);
    assert.ok(new Set(a).size > 100, "the frames change over the run");
    assert.deepEqual(a, hashes(3, density), `density ${density}`);
  }
});

test("LEY7 T-RNG: the core reads neither Math.random, Date nor performance", () => {
  // withoutAmbientTimeOrRandom makes every such call throw: a full run must not throw.
  assert.doesNotThrow(() =>
    withoutAmbientTimeOrRandom(() => {
      const ctrl = makeCtrl({ seed: 99 });
      for (let t = 0; t < 30_000; t += 16) {
        Core.tick(ctrl, t, script(t - 16, t));
        if (t % 160 === 0) {
          const fr = Core.frame(ctrl, t);
          Core.paintBand(
            new Proxy(
              {},
              {
                get: (_, k) => (typeof k === "string" && k.endsWith("Style") ? "" : () => {}),
                set: () => true,
              },
            ),
            fr,
          );
          Core.frameInterval(ctrl, t);
          Core.clockTimerActive(ctrl, t);
        }
      }
    }),
  );
  // And the run did something.
  const ctrl = makeCtrl();
  for (let t = 0; t < 6000; t += 16) Core.tick(ctrl, t, script(t - 16, t));
  assert.ok(Core.frame(ctrl, 6000).count > 0);
});

test("LEY7 T-RNG: two controllers never share state", () => {
  const a = makeCtrl({ seed: 1 });
  const b = makeCtrl({ seed: 1 });
  for (let t = 0; t < 5000; t += 16) {
    Core.tick(a, t, script(t - 16, t));
    Core.tick(b, t, { feed: feed("scanning"), wall: DAY });
  }
  const solo = makeCtrl({ seed: 1 });
  for (let t = 0; t < 5000; t += 16) Core.tick(solo, t, script(t - 16, t));
  assert.equal(hashFrame(Core.frame(a, 5000)), hashFrame(Core.frame(solo, 5000)));
  assert.notEqual(hashFrame(Core.frame(a, 5000)), hashFrame(Core.frame(b, 5000)));
});
