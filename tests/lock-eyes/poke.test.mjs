// LEY10 T-POKE (spec section 5.6, D7, owner ruling R3): taps on the module counted within
// 4 s, at most 5 kept: 1-2 jelly wobble, 3 dizzy, 4 squeeze, 5 squeeze again with
// `fallRequested` set (ignored until PR B). No sunglasses expression exists.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, makeCtrl, drive } from "./helpers.mjs";

/// Pokes at `times` (multiples of 16 ms); returns the inspect() right after each poke.
function pokeAt(ctrl, times, until) {
  const after = new Map();
  drive(
    ctrl,
    0,
    until,
    16,
    (t) => ({ pokes: times.includes(t) ? 1 : 0, pointer: { x: 900, y: 40 } }),
    (t) => {
      if (times.includes(t)) after.set(t, Core.inspect(ctrl));
    },
  );
  return times.map((t) => after.get(t));
}

test("LEY10 T-POKE: 1-2 jelly, 3 dizzy, 4 squeeze, 5 squeeze and fallRequested", () => {
  const ctrl = makeCtrl();
  const times = [1008, 1504, 2000, 2496, 2992];
  const states = pokeAt(ctrl, times, 3500);
  assert.deepEqual(
    states.map((s) => s.expr),
    ["jelly", "jelly", "dizzy", "squeeze", "squeeze"],
  );
  assert.deepEqual(
    states.map((s) => s.fallRequested),
    [false, false, false, false, true],
  );
  for (const s of states) assert.ok(s.pokes >= 0 && s.pokes <= 5);
  assert.equal(states[3].pokes, 4);
});

test("LEY10 T-POKE: pokes are counted within 4 s only", () => {
  const ctrl = makeCtrl();
  const times = [1008, 5104, 9200, 13_296, 17_392, 21_488];
  const states = pokeAt(ctrl, times, 22_000);
  for (const s of states) {
    assert.equal(s.expr, "jelly", "every poke more than 4 s after the previous one is the first");
    assert.equal(s.pokes, 1);
    assert.equal(s.fallRequested, false);
  }
  // Three pokes within 4 s, then a pause: the next is the first again.
  const again = makeCtrl();
  const t2 = [1008, 1504, 2000, 7008];
  const s2 = pokeAt(again, t2, 7500);
  assert.deepEqual(
    s2.map((s) => s.expr),
    ["jelly", "jelly", "dizzy", "jelly"],
  );
});

test("LEY10 T-POKE: at most 5 pokes are kept under a storm, and no sunglasses expression exists", () => {
  const ctrl = makeCtrl();
  const seen = new Set();
  let most = 0;
  drive(
    ctrl,
    0,
    20_000,
    16,
    (t) => ({ pokes: t % 1600 === 0 ? 1e9 : t % 32 === 0 ? 1 : 0 }),
    () => {
      const info = Core.inspect(ctrl);
      seen.add(info.expr);
      most = Math.max(most, info.pokes);
      assert.ok(info.pokes >= 0 && info.pokes <= 5, `pokes kept ${info.pokes}`);
    },
  );
  for (const expr of seen) {
    assert.ok([null, "jelly", "dizzy", "squeeze", "cross", "derp", "orbit", "yawn"].includes(expr), `unexpected expression ${expr}`);
  }
  assert.ok(!seen.has("shades"));
  assert.ok(most >= 4, `the storm escalated (at most ${most} pokes kept)`);
  assert.ok(seen.has("squeeze") && seen.has("dizzy"), "the storm reached the squeeze");
});

test("LEY10 T-POKE: a poke wakes the sleeping eyes and the squeeze draws closed eyes", () => {
  const ctrl = makeCtrl();
  const states = pokeAt(ctrl, [21_008], 21_200);
  assert.equal(states[0].mood, "idle", "a poke wakes");
  const sq = makeCtrl();
  drive(sq, 0, 2700, 16, (t) => ({ pokes: [1008, 1504, 2000, 2496].includes(t) ? 1 : 0 }));
  assert.equal(Core.inspect(sq).expr, "squeeze");
  const fr = Core.frame(sq, 2700);
  let dark = 0;
  let on = 0;
  for (let i = 0; i < fr.count; i++) {
    if (fr.cls[i] === Core.CLASS.EYE_DARK) dark++;
    if (fr.cls[i] === Core.CLASS.ON) on++;
  }
  assert.equal(dark, 0, "a squeezed eye has no pupil or lid");
  assert.ok(on > 0, "the > < strokes are lit");
});
