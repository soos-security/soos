// LEY16 (spec sections 3.1, 4.1, 5.1): the constants shared with Rust (densities, default,
// feed bound) and the class names; LEY7 T-RNG basics (mulberry32, the history penalty).

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core } from "./helpers.mjs";

test("LEY16: DENSITIES, DEFAULT_DENSITY and MAX_FEED_LINE match soos-lock-eyes and soos-lockstatus", () => {
  assert.deepEqual([...Core.DENSITIES], [124, 160, 200]);
  assert.equal(Core.DEFAULT_DENSITY, 124);
  assert.equal(Core.MAX_FEED_LINE, 160);
  assert.ok(Object.isFrozen(Core.DENSITIES));
});

test("LEY8: the five dot classes are distinct", () => {
  const { OFF, ON, HEART, EYE_DARK, HALO_DIM } = Core.CLASS;
  const values = [OFF, ON, HEART, EYE_DARK, HALO_DIM];
  assert.equal(new Set(values).size, 5);
  for (const v of values) assert.ok(Number.isInteger(v) && v >= 0 && v < 256);
});

test("LEY7 T-RNG: createRng is mulberry32 (pinned first values of seed 1 and seed 0xdeadbeef)", () => {
  // Reference mulberry32: a += 0x6D2B79F5; t = imul(a ^ a >>> 15, 1 | a);
  // t = t + imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 2 ** 32.
  const ref = (seed) => {
    let a = seed >>> 0;
    return () => {
      a = (a + 0x6d2b79f5) >>> 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  };
  for (const seed of [1, 0xdeadbeef, 42]) {
    const r = Core.createRng(seed);
    const expected = ref(seed);
    for (let i = 0; i < 100; i++) assert.equal(r.next(), expected(), `seed ${seed}, draw ${i}`);
  }
  assert.equal(Core.createRng(1).next(), 0.6270739405881613);
});

test("LEY7 T-RNG: next and range stay in bounds; same seed, same sequence; another seed differs", () => {
  const a = Core.createRng(7);
  const b = Core.createRng(7);
  const c = Core.createRng(8);
  let differs = false;
  for (let i = 0; i < 1000; i++) {
    const x = a.next();
    assert.equal(x, b.next());
    assert.ok(x >= 0 && x < 1, `next() = ${x}`);
    if (c.next() !== x) differs = true;
    const r = a.range(-3, 5);
    b.range(-3, 5);
    c.range(-3, 5);
    assert.ok(r >= -3 && r < 5, `range = ${r}`);
  }
  assert.ok(differs);
});

test("LEY7 T-RNG: pick follows the weights and penalises history items x0.08", () => {
  const rng = Core.createRng(3);
  const n = 20000;
  let a = 0;
  let zero = 0;
  for (let i = 0; i < n; i++) {
    const name = rng.pick(
      [
        ["a", 1],
        ["b", 1],
        ["z", 0],
      ],
      ["a"],
    );
    if (name === "a") a++;
    if (name === "z") zero++;
    assert.ok(["a", "b"].includes(name), `picked ${name}`);
  }
  assert.equal(zero, 0, "a zero weight is never picked");
  const share = a / n;
  // Expected 0.08 / 1.08 = 0.0741.
  assert.ok(share > 0.06 && share < 0.09, `history item share ${share}`);
  let b = 0;
  for (let i = 0; i < n; i++) if (rng.pick([["a", 3], ["b", 1]], []) === "b") b++;
  assert.ok(b / n > 0.22 && b / n < 0.28, `weighted share ${b / n}`);
});

test("LEY13: math helpers clamp, lerp, approach and wrapAngle", () => {
  assert.equal(Core.clamp(5, 0, 1), 1);
  assert.equal(Core.clamp(-5, 0, 1), 0);
  assert.equal(Core.clamp(0.5, 0, 1), 0.5);
  assert.equal(Core.lerp(2, 4, 0.5), 3);
  const v = Core.approach(0, 1, 10, 0.1);
  assert.ok(Math.abs(v - (1 - Math.exp(-1))) < 1e-12, `approach ${v}`);
  assert.equal(Core.approach(0.3, 0.3, 10, 0.1), 0.3);
  for (const a of [0, 1, -1, 7, -7, 100]) {
    const w = Core.wrapAngle(a);
    assert.ok(w > -Math.PI - 1e-12 && w <= Math.PI + 1e-12, `wrapAngle(${a}) = ${w}`);
    assert.ok(Math.abs(Math.sin(w) - Math.sin(a)) < 1e-9 && Math.abs(Math.cos(w) - Math.cos(a)) < 1e-9);
  }
  assert.ok(Math.abs(Core.segDist(0, 1, -1, 0, 1, 0) - 1) < 1e-12);
  assert.equal(Core.ease(0), 0);
  assert.equal(Core.ease(1), 1);
  assert.equal(Core.ease(2), 1);
});
