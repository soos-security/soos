// LEY8 T-GEOM (spec sections 5.3, 3.1 D3): the inverted-trapezoid module flush with the top
// edge (flat top, straight slanted sides to 0.165 W / 0.835 W at the bottom, bottom corners
// rounded with radius 0.42 H) and the LED dot grid (step = W / density, rows = clamp(round(H /
// step), 3, 32), dotR = 0.4 min(step, H / rows), a dot kept when its centre and its two
// horizontal inset points at +/- 0.6 dotR are inside).

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, W, H } from "./helpers.mjs";

const SIZES = [
  [760, 100],
  [280, 280 / 7.6],
  [960, 960 / 7.6],
  [845, 111],
];

test("LEY8 T-GEOM: insideModule follows the flat top and the straight slanted sides", () => {
  for (const [w, h] of SIZES) {
    const shape = Core.moduleShape(w, h);
    const ok = (x, y) => Core.insideModule(x, y, shape);
    assert.ok(ok(w / 2, h / 2), "centre");
    assert.ok(ok(w / 2, 1), "top middle");
    assert.ok(ok(3, 0.5), "top left, flush with the edge");
    assert.ok(ok(w - 3, 0.5), "top right");
    assert.ok(!ok(w / 2, -1), "above the top");
    assert.ok(!ok(w / 2, h + 1), "below the bottom");
    assert.ok(!ok(-1, h / 2) && !ok(w + 1, h / 2), "outside the sides");
    for (const f of [0.1, 0.3, 0.5, 0.8]) {
      const y = f * h;
      const left = 0.165 * w * f;
      const right = w - left;
      assert.ok(ok(left + 2, y), `just inside the left side at ${f} H`);
      assert.ok(!ok(left - 2, y), `just outside the left side at ${f} H`);
      assert.ok(ok(right - 2, y), `just inside the right side at ${f} H`);
      assert.ok(!ok(right + 2, y), `just outside the right side at ${f} H`);
    }
    assert.ok(ok(w / 2, h - 2), "the flat bottom");
    assert.ok(ok(0.165 * w + 0.42 * h, h - 2), "the flat bottom starts after the corner");
    for (const bad of [NaN, Infinity, -Infinity]) {
      assert.ok(!ok(bad, h / 2) && !ok(w / 2, bad), "non-finite points are outside");
    }
  }
});

test("LEY8 T-GEOM: the bottom corners are rounded with radius 0.42 H", () => {
  // At 7600 x 1000 the arc cuts about 25 px off each corner along its bisector
  // (r / sin(70.7 deg) - r for r = 420): 10 px from the corner is cut, 40 px is kept.
  const w = 7600;
  const h = 1000;
  const shape = Core.moduleShape(w, h);
  const bis = [Math.cos((70.7 * Math.PI) / 180), Math.sin((70.7 * Math.PI) / 180)];
  const left = (d) => [0.165 * w + bis[0] * d, h - bis[1] * d];
  const right = (d) => [0.835 * w - bis[0] * d, h - bis[1] * d];
  for (const corner of [left, right]) {
    const [cx, cy] = corner(10);
    assert.ok(!Core.insideModule(cx, cy, shape), `rounded off at ${cx},${cy}`);
    const [kx, ky] = corner(40);
    assert.ok(Core.insideModule(kx, ky, shape), `kept at ${kx},${ky}`);
  }
  // A sharp corner would keep the 10 px point: it is inside the straight trapezoid.
  const [px, py] = left(10);
  assert.ok(px > 0.165 * w * (py / h) && py < h);
});

test("LEY8 T-GEOM: dotGrid step, rows and dot radius", () => {
  const cases = [
    // W, H, density, step, rows
    [760, 100, 124, 760 / 124, 16],
    [760, 100, 160, 760 / 160, 21],
    [760, 100, 200, 760 / 200, 26],
    [280, 200, 124, 280 / 124, 32],
    [960, 10, 124, 960 / 124, 3],
  ];
  for (const [w, h, density, step, rows] of cases) {
    const g = Core.dotGrid(w, h, density);
    assert.ok(Math.abs(g.step - step) < 1e-9, `step ${w}x${h}@${density}: ${g.step}`);
    assert.equal(g.rows, rows, `rows ${w}x${h}@${density}`);
    const dotR = 0.4 * Math.min(step, h / rows);
    assert.ok(Math.abs(g.dotR - dotR) < 1e-9, `dotR ${g.dotR} != ${dotR}`);
    assert.equal(g.count, g.xs.length);
    assert.equal(g.count, g.ys.length);
    assert.ok(g.xs instanceof Float32Array && g.ys instanceof Float32Array);
    assert.ok(g.count > 0);
  }
});

test("LEY8 T-GEOM: rows always within [3, 32]", () => {
  for (const w of [280, 400, 760, 960]) {
    for (const h of [5, 20, 37, 100, 126, 300, 1000]) {
      for (const density of [124, 160, 200]) {
        const g = Core.dotGrid(w, h, density);
        assert.ok(g.rows >= 3 && g.rows <= 32, `${w}x${h}@${density}: ${g.rows}`);
      }
    }
  }
});

test("LEY8 T-GEOM: every dot is inside the trapezoid with its inset, on the grid", () => {
  for (const [w, h] of SIZES) {
    const shape = Core.moduleShape(w, h);
    for (const density of [124, 160, 200]) {
      const g = Core.dotGrid(w, h, density);
      assert.ok(g.count > 0 && g.rows >= 3, "a non-empty grid");
      const rowH = h / g.rows;
      const inset = 0.6 * g.dotR;
      for (let i = 0; i < g.count; i++) {
        const x = g.xs[i];
        const y = g.ys[i];
        assert.ok(Core.insideModule(x, y, shape), `dot ${i} centre`);
        assert.ok(Core.insideModule(x - inset, y, shape), `dot ${i} left inset`);
        assert.ok(Core.insideModule(x + inset, y, shape), `dot ${i} right inset`);
        const col = x / g.step - 0.5;
        const row = y / rowH - 0.5;
        assert.ok(Math.abs(col - Math.round(col)) < 1e-3, `dot ${i} x on the grid`);
        assert.ok(Math.abs(row - Math.round(row)) < 1e-3, `dot ${i} y on the grid`);
      }
      // Completeness: every grid point whose three points are inside is a dot.
      const kept = new Set();
      for (let i = 0; i < g.count; i++) kept.add(`${Math.round(g.xs[i] / g.step - 0.5)},${Math.round(g.ys[i] / rowH - 0.5)}`);
      for (let j = 0; j < g.rows; j++) {
        for (let c = 0; c < density; c++) {
          const x = (c + 0.5) * g.step;
          const y = (j + 0.5) * rowH;
          const inside =
            Core.insideModule(x, y, shape) &&
            Core.insideModule(x - inset, y, shape) &&
            Core.insideModule(x + inset, y, shape);
          assert.equal(kept.has(`${c},${j}`), inside, `grid point ${c},${j} at ${w}x${h}@${density}`);
        }
      }
    }
  }
});

test("LEY8 T-GEOM: the top row is at the top edge and spans the flat top; the bottom row stays between the slanted sides", () => {
  for (const density of [124, 160, 200]) {
    const g = Core.dotGrid(W, H, density);
    let minY = Infinity;
    let maxY = -Infinity;
    for (let i = 0; i < g.count; i++) {
      minY = Math.min(minY, g.ys[i]);
      maxY = Math.max(maxY, g.ys[i]);
    }
    assert.ok(Math.abs(minY - H / g.rows / 2) < 1e-3, "the first row is the top row of the grid");
    let topMin = Infinity;
    let topMax = -Infinity;
    let bottomMin = Infinity;
    let bottomMax = -Infinity;
    for (let i = 0; i < g.count; i++) {
      if (Math.abs(g.ys[i] - minY) < 1e-3) {
        topMin = Math.min(topMin, g.xs[i]);
        topMax = Math.max(topMax, g.xs[i]);
      }
      if (Math.abs(g.ys[i] - maxY) < 1e-3) {
        bottomMin = Math.min(bottomMin, g.xs[i]);
        bottomMax = Math.max(bottomMax, g.xs[i]);
      }
    }
    assert.ok(topMin < 2 * g.step && topMax > W - 2 * g.step, `top row ${topMin}..${topMax}`);
    assert.ok(bottomMin >= 0.165 * W * (maxY / H), `bottom row starts at ${bottomMin}`);
    assert.ok(bottomMax <= W - 0.165 * W * (maxY / H), `bottom row ends at ${bottomMax}`);
    assert.ok(bottomMin > 0.165 * W && bottomMax < 0.835 * W, "bottom row inside 0.165 W .. 0.835 W");
  }
});

test("LEY8 T-GEOM: the dot count grows with the density and the grid is symmetric", () => {
  const counts = [124, 160, 200].map((d) => Core.dotGrid(W, H, d).count);
  assert.ok(counts[0] < counts[1] && counts[1] < counts[2], `counts ${counts}`);
  assert.ok(counts[2] <= 200 * 32, "at most 6,400 positions");
  for (const d of [124, 160, 200]) {
    const g = Core.dotGrid(W, H, d);
    let sx = 0;
    for (let i = 0; i < g.count; i++) sx += g.xs[i] - W / 2;
    assert.ok(Math.abs(sx / g.count) < 1e-2, "left-right symmetric");
  }
});
