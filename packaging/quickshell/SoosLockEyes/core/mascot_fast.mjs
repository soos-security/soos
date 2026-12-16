// Faster twins of the mockup's two dot rasterisers (GitHub #840), for the QML JavaScript engine,
// which runs the mockup's per-dot loops about twenty times slower than a browser. Same dots, less
// work; the drawing backend only, the mockup's logic untouched (the Node suite compares both
// rasterisers on recorded frames, tests/lock-eyes/mascot_port.test.mjs):
//
//   - `fastRaster` (the mockup's `raster`): each shape marks the grid cells of its own box
//     instead of every cell testing every shape; the cells and their order are the same.
//   - `fastDrawBody` (the mockup's `drawBody`): the body's grid cells inside its outline are kept
//     while the outline does not change, only the cells near the two eyes are classified, and
//     the shackle's cells are marked on a grid instead of a Map (the same set). One difference
//     that changes no pixel: the dim dot of every cell is drawn, lit cells included, under the
//     opaque lit dot (the renderer then keeps the whole dim grid on unchanged items).

import { PILL, DIM, LIT, RED, PINK, ON, HEART, clamp, segDist } from "./mascot_eyes.mjs";
import { rounded, inPoly, PAD } from "./mascot_walker.mjs";
import { newPath, frozenPath } from "./mascot_canvas.mjs";

const TAU = Math.PI * 2;
const MAX_CELLS = 1 << 18;

let marks = new Uint8Array(4096);
function markGrid(n) {
  if (n > MAX_CELLS) return null;
  if (marks.length < n) marks = new Uint8Array(Math.max(n, marks.length * 2));
  marks.fill(0, 0, n);
  return marks;
}

/// The mockup's `raster(ctx, L, ox, oy, sp, dr, ground, shadow)` for `shadow === null`, with the
/// same cells in the same order. `slow` runs the mockup's own when it does not apply.
export function fastRaster(ctx, L, ox, oy, sp, dr, ground, shadow, slow, cache) {
  if (shadow || !(sp > 0)) return slow();
  // The same shapes on the same grid (to a twentieth of a pixel, a fraction of a dot pitch: no
  // cell changes below that) light the same cells: drawn again from the last ones.
  const q = (v) => Math.round(v * 20);
  let key = q(sp) + "|" + q(dr) + "|" + q(ground - oy);
  for (const c of L.caps) key += "|" + q(c[0] - ox) + "," + q(c[1] - oy) + "," + q(c[2] - ox) + "," + q(c[3] - oy) + "," + q(c[4]);
  key += "/";
  for (const c of L.circles) key += "|" + q(c[0] - ox) + "," + q(c[1] - oy) + "," + q(c[2]);
  key += "/";
  for (const c of L.ells) key += "|" + q(c[0] - ox) + "," + q(c[1] - oy) + "," + q(c[2]) + "," + q(c[3]) + "," + Math.round(c[4] * 1000) + "," + c[5];
  key += "/";
  for (const c of L.rings) key += "|" + q(c[0] - ox) + "," + q(c[1] - oy) + "," + q(c[2]) + "," + q(c[3]);
  key += "/";
  for (const c of L.holes) key += "|" + q(c[0] - ox) + "," + q(c[1] - oy) + "," + q(c[2]);
  const hit = cache !== undefined && cache !== null ? cache.get(key) : undefined;
  let cells;
  if (hit !== undefined) {
    cells = hit;
  } else {
    cells = rasterCells(L, ox, oy, sp, ground);
    if (cells === null) return slow();
    if (cache !== undefined && cache !== null) {
      if (cache.size >= 8) cache.clear();
      cache.set(key, cells);
    }
  }
  const lit = newPath(), halo = newPath();
  for (let c = 0; c < cells.length; c += 2) {
    const x = ox + cells[c] * sp, y = oy + cells[c + 1] * sp;
    lit.moveTo(x + dr, y); lit.arc(x, y, dr, 0, Math.PI * 2); halo.moveTo(x + dr * 1.9, y); halo.arc(x, y, dr * 1.9, 0, Math.PI * 2);
  }
  ctx.fillStyle = "rgba(255,255,255,0.18)"; ctx.fill(halo);
  ctx.fillStyle = LIT; ctx.fill(lit);
  return undefined;
}

/// The lit cells (i, j pairs on the grid at ox + i sp, oy + j sp, in the mockup's order) of the
/// shapes of L, or null when the grid would be too large.
function rasterCells(L, ox, oy, sp, ground) {
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  const grow = (x, y, r) => { minX = Math.min(minX, x - r); maxX = Math.max(maxX, x + r); minY = Math.min(minY, y - r); maxY = Math.max(maxY, y + r); };
  for (const [ax, ay, bx, by, r] of L.caps) { grow(ax, ay, r); grow(bx, by, r); }
  for (const [x, y, r] of L.circles) grow(x, y, r);
  for (const [x, y, rx, ry] of L.ells) grow(x, y, Math.max(rx, ry));
  for (const [x, y, r] of L.rings) grow(x, y, r);
  if (!Number.isFinite(minX)) return [];
  const i0 = Math.floor((minX - ox) / sp), i1 = Math.ceil((maxX - ox) / sp), j0 = Math.floor((minY - oy) / sp), j1 = Math.ceil((maxY - oy) / sp);
  const W = i1 - i0 + 1, H = j1 - j0 + 1;
  const g = markGrid(W * H);
  if (g === null) return null;
  // Each shape marks the cells of its own box (one cell of margin, inside the raster's box).
  const box = (x0, x1, y0, y1) => [Math.max(i0, Math.floor((x0 - ox) / sp) - 1), Math.min(i1, Math.ceil((x1 - ox) / sp) + 1), Math.max(j0, Math.floor((y0 - oy) / sp) - 1), Math.min(j1, Math.ceil((y1 - oy) / sp) + 1)];
  // Capsules, discs and ellipses are convex: in each row, the first and the last cell inside
  // bound a run of cells that are all inside.
  const run = (a0, a1, j, inside) => {
    let lo = a1 + 1, hi = a0 - 1;
    for (let i = a0; i <= a1; i++) if (inside(ox + i * sp)) { lo = i; break; }
    if (lo > a1) return;
    for (let i = a1; i >= lo; i--) if (inside(ox + i * sp)) { hi = i; break; }
    for (let i = lo, k = (j - j0) * W + (lo - i0); i <= hi; i++, k++) if (g[k] === 0) g[k] = 1;
  };
  for (const [ax, ay, bx, by, r] of L.caps) {
    const [a0, a1, b0, b1] = box(Math.min(ax, bx) - r, Math.max(ax, bx) + r, Math.min(ay, by) - r, Math.max(ay, by) + r);
    for (let j = b0; j <= b1; j++) { const y = oy + j * sp; run(a0, a1, j, (x) => segDist(x, y, ax, ay, bx, by) <= r); }
  }
  for (const [qx, qy, r] of L.circles) {
    const [a0, a1, b0, b1] = box(qx - r, qx + r, qy - r, qy + r);
    for (let j = b0; j <= b1; j++) { const y = oy + j * sp; run(a0, a1, j, (x) => (x - qx) ** 2 + (y - qy) ** 2 <= r * r); }
  }
  for (const [qx, qy, rx, ry, a, fl] of L.ells) {
    const mr = Math.max(rx, ry);
    const [a0, a1, b0, b1] = box(qx - mr, qx + mr, qy - mr, qy + mr);
    for (let j = b0; j <= b1; j++) {
      const y = oy + j * sp;
      if ((fl & 1) && !(y <= ground + sp * 0.2)) continue;
      run(a0, a1, j, (x) => {
        const dx = x - qx, dy = y - qy, u = dx * Math.cos(a) + dy * Math.sin(a), v = -dx * Math.sin(a) + dy * Math.cos(a);
        return (u / rx) ** 2 + (v / ry) ** 2 <= 1 && (!(fl & 2) || v <= 0);
      });
    }
  }
  for (const [qx, qy, r, w] of L.rings) {
    const [a0, a1, b0, b1] = box(qx - r, qx + r, qy - r, qy + r);
    for (let j = b0; j <= b1; j++) for (let i = a0, k = (j - j0) * W + (a0 - i0); i <= a1; i++, k++) {
      if (g[k] !== 0) continue;
      const d = Math.hypot(ox + i * sp - qx, oy + j * sp - qy);
      if (d <= r && d >= r - w) g[k] = 1;
    }
  }
  for (const [qx, qy, r] of L.holes) {
    const [a0, a1, b0, b1] = box(qx - r, qx + r, qy - r, qy + r);
    for (let j = b0; j <= b1; j++) for (let i = a0, k = (j - j0) * W + (a0 - i0); i <= a1; i++, k++) {
      const x = ox + i * sp, y = oy + j * sp;
      if (g[k] === 1 && (x - qx) ** 2 + (y - qy) ** 2 <= r * r) g[k] = 2;
    }
  }
  const cells = [];
  for (let j = j0; j <= j1; j++) {
    for (let i = i0; i <= i1; i++) if (g[(j - j0) * W + (i - i0)] === 1) cells.push(i, j);
  }
  return cells;
}

let bodySerial = 0;

function sameArray(a, b, n) {
  if (a === null || b === null || a.length < n || b.length < n) return false;
  for (let i = 0; i < n; i++) if (a[i] !== b[i]) return false;
  return true;
}

/// The x crossings of the outline's edges with row y (the mockup's inPoly formula), sorted.
function crossings(poly, y, out) {
  out.length = 0;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const xi = poly[i][0], yi = poly[i][1], xj = poly[j][0], yj = poly[j][1];
    if ((yi > y) !== (yj > y)) out.push(((xj - xi) * (y - yi)) / (yj - yi) + xi);
  }
  out.sort((a, b) => a - b);
  return out;
}

/// inPoly(x, y, poly) from the row's crossings: inside when an odd number of them lie right of x.
function insideRow(xc, x) {
  let c = false;
  for (let k = 0; k < xc.length; k++) if (x < xc[k]) c = !c;
  return c;
}

/// The mockup's `drawBody(ctx, now, o)` of walker `w` (see the header). Its grid dots are
/// recorded relative to the body's top edge (a squash moves them as one), at the mockup's
/// positions.
export function fastDrawBody(w, ctx, now, o) {
  const s = w.s, { cx, cy, R, bR, bodyW, bodyH, BD, sp, dr } = o;
  const kx = bodyW / BD.w, top = bR / 2 - bodyH, wt = BD.wt * kx, wb = BD.wb * kx, rs = Math.min(kx, bodyH / BD.h);
  const poly = rounded([[-wt / 2, top], [wt / 2, top], [wb / 2, bR / 2], [-wb / 2, bR / 2]], [BD.rt * rs, BD.rt * rs, BD.rb * rs, BD.rb * rs]);
  ctx.save(); ctx.translate(cx, cy); ctx.rotate(R);
  ctx.beginPath(); poly.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y))); ctx.closePath();
  ctx.fillStyle = PILL; ctx.fill(); ctx.strokeStyle = "rgba(255,255,255,0.1)"; ctx.lineWidth = 1; ctx.stroke();
  const eyes = s.eyes(now), M = w.eyeMap(bodyW, bodyH, top, sp), alarm = s.mood === "alarm";
  // The cells inside the outline, row by row (the mockup's loops; inPoly from each row's edge
  // crossings). Kept as one frozen group while they are the same cells.
  let G = w.fastBody;
  if (!G) {
    G = { n: 0, rel: null, rows: [], dim: null, xc: [] };
    w.fastBody = G;
  }
  const nx = Math.ceil(Math.max(wt, wb) / 2 / sp) + 1;
  const rel = [], rows = [];
  let k = 0;
  for (let y = top + sp / 2; y <= bR / 2; y += sp, k++) {
    const xc = crossings(poly, y, G.xc);
    let row = null;
    for (let i = -nx; i < nx; i++) {
      const x = (i + 0.5) * sp;
      if (!insideRow(xc, x)) continue;
      if (row === null) { row = { k, at: rel.length / 2, i0: i, n: 0 }; rows.push(row); }
      row.n = i - row.i0 + 1;
      rel.push(x, (k + 0.5) * sp);
    }
  }
  const n = rel.length / 2;
  if (!(G.n === n && sameArray(G.rel, rel, n * 2) && G.dr === dr)) {
    const xy = new Float64Array(n * 3);
    for (let q = 0; q < n; q++) { xy[q * 3] = rel[q * 2]; xy[q * 3 + 1] = rel[q * 2 + 1]; xy[q * 3 + 2] = dr; }
    bodySerial = (bodySerial + 1) % 1000000000;
    G.n = n; G.rel = rel; G.dr = dr; G.dim = frozenPath(xy, n, "body" + bodySerial);
    G.runs = rows.every((r, j) => (j + 1 < rows.length ? rows[j + 1].at : n) - r.at === r.n);
  }
  G.rows = rows;
  // Only the cells that can be lit: near an eye, as classifyMapped maps it (its box in body
  // coordinates, grown by the squeeze stroke and two pitches), in the mockup's order.
  const boxes = [];
  for (let i = 0; i < eyes.length; i++) {
    const e = eyes[i], rxm = s.W / 2 + e.side * s.H * 0.62, rym = s.H * 0.46;
    const ecx = M.rest[i][0] + (e.cx - rxm) * M.mx, ecy = M.rest[i][1] + (e.cy - rym) * M.my;
    // classifyEye lights nothing farther than max(rx, ry) from the eye's centre (its capsule),
    // or than the squeeze strokes' reach plus their width.
    const reach = Math.max(e.rx, e.ry) * 1.04 + Math.max(s.dotR * 1.5, e.rx * 0.2);
    boxes.push([ecx - reach * Math.abs(M.kx) - sp, ecx + reach * Math.abs(M.kx) + sp, ecy - reach * Math.abs(M.ky) - sp, ecy + reach * Math.abs(M.ky) + sp]);
  }
  // The same eyes on the same cells (to a twentieth of a pixel, a thousandth of their other
  // parameters) light the same dots: kept from the last frame.
  const qe = (v) => Math.round(v * 20), qf = (v) => Math.round(v * 1000);
  let ekey = G.dim.key + "|" + qe(top) + "|" + (s.walkEye || s.expr) + "|" + s.G.time + "|" + qf(M.kx) + "|" + qf(M.ky) + "|" + qf(M.mx) + "|" + qf(M.my) + "|" + qe(M.rest[0][0]) + "|" + qe(M.rest[0][1]) + "|" + qe(M.rest[1][0]) + "|" + qe(M.rest[1][1]);
  for (const e of eyes) ekey += "|" + qe(e.cx) + "," + qe(e.cy) + "," + qe(e.rx) + "," + qe(e.ry) + "," + qf(e.rot) + "," + qe(e.pr) + "," + qe(e.ppx) + "," + qe(e.ppy) + "," + qf(e.u) + "," + qf(e.slant) + "," + qf(e.happy);
  let E = w.fastEyes;
  if (!E || E.key !== ekey || E.dr !== dr) {
  const todo = [];
  if (G.runs) {
    for (const r of rows) {
      const y = top + (r.k + 0.5) * sp;
      const spans = [];
      for (const b of boxes) {
        if (y < b[2] || y > b[3]) continue;
        const a0 = Math.max(r.i0, Math.ceil(b[0] / sp - 0.5) - 1), a1 = Math.min(r.i0 + r.n - 1, Math.floor(b[1] / sp - 0.5) + 1);
        if (a1 >= a0) spans.push([a0, a1]);
      }
      if (spans.length === 2 && spans[1][0] < spans[0][0]) spans.reverse();
      let done = -Infinity;
      for (const [a0, a1] of spans) {
        for (let i = Math.max(a0, done + 1); i <= a1; i++) todo.push(r.at + i - r.i0);
        done = Math.max(done, a1);
      }
    }
  } else {
    for (let q = 0; q < n; q++) todo.push(q);
  }
  const lit = newPath(), halo = newPath(), pink = newPath();
  for (let t = 0; t < todo.length; t++) {
    const q = todo[t], x = G.rel[q * 2], yr = G.rel[q * 2 + 1];
    const c = s.classifyMapped(x, top + yr, eyes, M);
    if (c !== ON && c !== HEART) continue;
    const path = c === ON ? lit : pink;
    path.moveTo(x + dr, yr); path.arc(x, yr, dr, 0, TAU);
    halo.moveTo(x + dr * 1.9, yr); halo.arc(x, yr, dr * 1.9, 0, TAU);
  }
  E = { key: ekey, dr, lit, halo, pink };
  w.fastEyes = E;
  }
  const lit = E.lit, halo = E.halo, pink = E.pink;
  ctx.save(); ctx.translate(0, top);
  ctx.fillStyle = DIM; ctx.fill(G.dim);
  ctx.fillStyle = alarm ? "rgba(255,80,80,0.22)" : "rgba(255,255,255,0.2)"; ctx.fill(halo);
  ctx.fillStyle = alarm ? RED : LIT; ctx.fill(lit); ctx.fillStyle = PINK; ctx.fill(pink);
  ctx.restore();
  // Shackle: the mockup's springs, then its cells (all cells within reach of its centre line).
  const gS = clamp(w.shk, 0, 1);
  if (gS > 0.01) {
    const wS = BD.PW * kx, th = Math.max(sp * 1.5, wS * PAD.th), Rr = wS * PAD.sw / 2 - th / 2, legL = wS * PAD.leg;
    const sh = w.sh, dts = w.dt;
    if (w.rattle > 0) { sh.vrat -= wS * 0.9 * w.rattle; w.rattle = 0; }
    const liftMax = legL * 0.45 + wS * 0.12;
    for (let k2 = 0; k2 < 4; k2++) {
      const d = dts / 4, liftT = o.unlocked || sh.rot > 0.12 ? liftMax : 0, rotT = o.unlocked && sh.lift > liftMax * 0.85 ? Math.PI : 0;
      sh.vl += ((liftT - sh.lift) * 190 - sh.vl * 14) * d; sh.lift += sh.vl * d;
      sh.vr += ((rotT - sh.rot) * 55 - sh.vr * 15) * d; sh.rot += sh.vr * d;
      sh.vrat += (-sh.rat * 520 - sh.vrat * 10) * d; sh.rat += sh.vrat * d;
    }
    // Relative to the top edge, the shackle's cells depend on the springs and its size only (the
    // key rounds the springs to a thousandth of a pixel, a ten-thousandth of a radian, below
    // which no cell changes); the body then hides those of its own cells.
    const qk = (v) => Math.round(v * 1000);
    const skey = qk(gS) + "|" + qk(sh.lift) + "|" + Math.round(sh.rot * 10000) + "|" + qk(sh.rat) + "|" + qk(wS) + "|" + qk(sp) + "|" + qk(th) + "|" + qk(legL);
    let S = w.fastShackle;
    if (!S || S.key !== skey) {
      // The mockup's line with the top edge at 0.
      const lift = Math.max(0, sh.lift), baseY = sp * 0.5 + (1 - gS) * (legL + Rr * 2 + th + lift), archY = baseY - legL - lift - sh.rat, lx = -Rr;
      const cr = Math.cos(sh.rot), sr = Math.sin(sh.rot), line = [], step = sp / 3;
      for (let y = baseY; y >= archY; y -= step) line.push([lx, y]);
      for (let a = 0; a <= Math.PI; a += step / Rr) line.push([-Math.cos(a) * Rr, archY - Math.sin(a) * Rr]);
      for (let y = archY; y <= baseY - lift; y += step) line.push([Rr, y]);
      void sr;
      const hh = th / 2 - sp * 0.15, hh2 = hh * hh;
      let gxa = Infinity, gxb = -Infinity, gya = Infinity, gyb = -Infinity;
      const pts = [];
      for (const [X, Y] of line) {
        const x = lx + (X - lx) * cr;
        const gx0 = Math.ceil((x - hh) / sp - 0.5), gx1 = Math.floor((x + hh) / sp - 0.5), gy0 = Math.ceil((Y - hh) / sp - 0.5), gy1 = Math.floor((Y + hh) / sp - 0.5);
        pts.push(x, Y, gx0, gx1, gy0, gy1);
        gxa = Math.min(gxa, gx0); gxb = Math.max(gxb, gx1); gya = Math.min(gya, gy0); gyb = Math.max(gyb, gy1);
      }
      const cells = [];
      if (pts.length > 0 && gxb >= gxa && gyb >= gya) {
        const GW = gxb - gxa + 1, GH = gyb - gya + 1, g = markGrid(GW * GH);
        if (g !== null) {
          // Each line point lights the cells within hh of it (the mockup's hypot test): per row
          // a run of cells; only its two ends are measured.
          const within = (gx, gy, x, Y) => {
            const ddx = (gx + 0.5) * sp - x, ddy = (gy + 0.5) * sp - Y, d2 = ddx * ddx + ddy * ddy;
            return !(d2 > hh2 * (1 + 1e-12) || (d2 >= hh2 * (1 - 1e-12) && Math.hypot(ddx, ddy) > hh));
          };
          for (let p = 0; p < pts.length; p += 6) {
            const x = pts[p], Y = pts[p + 1], gx0 = pts[p + 2], gx1 = pts[p + 3];
            for (let gy = pts[p + 4]; gy <= pts[p + 5]; gy++) {
              let lo = gx0;
              while (lo <= gx1 && !within(lo, gy, x, Y)) lo++;
              if (lo > gx1) continue;
              let hi = gx1;
              while (hi > lo && !within(hi, gy, x, Y)) hi--;
              for (let gx = lo, kk = (gy - gya) * GW + (lo - gxa); gx <= hi; gx++, kk++) g[kk] = 1;
            }
          }
          for (let gy = gya; gy <= gyb; gy++) for (let gx = gxa; gx <= gxb; gx++) if (g[(gy - gya) * GW + (gx - gxa)] === 1) cells.push(gx, gy);
        }
      }
      S = { key: skey, cells, shown: null, core: null, glow: null, dr: -1 };
      w.fastShackle = S;
    }
    // The cells the body hides: its own grid cells (the body's row runs), else inPoly.
    const byRow = [];
    if (G.runs) for (const r of rows) byRow[r.k] = r;
    const shown = [];
    for (let c = 0; c < S.cells.length; c += 2) {
      const gx = S.cells[c], gy = S.cells[c + 1], px = (gx + 0.5) * sp, pyr = (gy + 0.5) * sp;
      if (pyr > sp * 0.2) {
        if (G.runs) {
          const r = gy >= 0 ? byRow[gy] : undefined;
          if (r !== undefined && gx >= r.i0 && gx < r.i0 + r.n) continue; // the body hides what is inside it
        } else if (inPoly(px, top + pyr, poly)) continue;
      }
      shown.push(px, pyr);
    }
    if (!(S.shown !== null && S.dr === dr && S.shown.length === shown.length && sameArray(S.shown, shown, shown.length))) {
      const nc = shown.length / 2, core = new Float64Array(nc * 3), glow = new Float64Array(nc * 3);
      for (let q = 0; q < nc; q++) {
        core[q * 3] = shown[q * 2]; core[q * 3 + 1] = shown[q * 2 + 1]; core[q * 3 + 2] = dr;
        glow[q * 3] = shown[q * 2]; glow[q * 3 + 1] = shown[q * 2 + 1]; glow[q * 3 + 2] = dr * 1.9;
      }
      bodySerial = (bodySerial + 1) % 1000000000;
      S.shown = shown; S.dr = dr;
      S.core = frozenPath(core, nc, "shc" + bodySerial); S.glow = frozenPath(glow, nc, "shg" + bodySerial);
    }
    ctx.save(); ctx.translate(0, top);
    ctx.fillStyle = "rgba(255,255,255,0.12)"; ctx.fill(S.glow); ctx.fillStyle = LIT; ctx.fill(S.core);
    ctx.restore();
  }
  ctx.restore();
}
