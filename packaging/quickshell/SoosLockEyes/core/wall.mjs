// The pinned LED wall renderer of giant mode (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 7.2 and 7.5, Docs/LOCKSCREEN_WIDGET.md section
// 14.11): turns a wall view (giant.mjs `wallView`, the pull view, the notch paw swipe) into
// property changes of pooled QtQuick Image items (LockEyesEyes.qml), as the companion's renderer
// (mascot_plan.mjs) does, with the same change records (slot, x, y, size, opacity, mask).
//
// The wall is a lattice of dots (pitch p, origin gx0, gy0). Every lattice dot has its own item at
// a fixed place in a container (the "lattice" frame) whose position and scale follow the lattice:
// the grow, the shrink and the pull move and scale one item, never the dots. Per frame only what
// changed is written:
//   - membership: the dots inside the outline, row by row as ranges; only the row ends that move
//     show or hide a dot (a pinned live wall: nothing);
//   - lit dots: only the dots in the eyes' boxes (and the overlays') are classified (the mockup's
//     `classifyMapped` and `giantOverlay`), and only class changes are written;
//   - ripples: only the dots of each ring band;
//   - the knocking fist, its rings and the paw: small free pools.
// Every dim dot of the lattice stays drawn under the lit ones (an opaque lit dot of the same
// size hides it), so a dot changing class writes the lit pool only; the doze breathing is the
// dim container's opacity. Bounded: at most WALL_MAX_DOTS lattice dots shown, fixed pool caps.

import { DISC_FILL, REC, M_X, M_Y, M_SIZE, M_OPACITY, M_SHOW, M_HIDE } from "./mascot_plan.mjs";
import { WALL_MAX_DOTS, latticeBounds } from "./giant.mjs";

// Lattice indices may go below 0 by up to OFF (the pull's spring-back wobble).
const OFF = 16;
const DIM_ALPHA = 0.09;
// Dim items are drawn at this opacity; the container's opacity (1 + 0.5 breath) / 1.5 gives the
// mockup's 0.09 x (1 + 0.5 breath).
const DIM_ITEM = DIM_ALPHA * 1.5;
// The halo layer's rectangle snaps to this step (a resize reallocates its offscreen texture).
const LAYER_STEP = 64;

export const WALL_POOLS = [
  { name: "dim", frame: "lattice", layer: false, cap: WALL_MAX_DOTS },
  { name: "wave", frame: "lattice", layer: false, cap: 6000 },
  // The halo is one item per lit dot at the fill's opacity (an offscreen layer inside the scaled
  // lattice item was misplaced by the scene graph): where two halos overlap, between two lit
  // dots, the glow is a little brighter than a canvas fill of the mockup.
  { name: "halo", frame: "lattice", layer: false, cap: 4000 },
  { name: "lit", frame: "lattice", layer: false, cap: 4000 },
  { name: "pink", frame: "lattice", layer: false, cap: 2000 },
  { name: "fist", frame: "hand", layer: false, cap: 1200 },
  { name: "ring", frame: "screen", layer: false, cap: 1500 },
  { name: "pawGlow", frame: "screen", layer: true, cap: 800 },
  { name: "paw", frame: "screen", layer: false, cap: 800 },
];
export const WALL_POOL_TOTAL = WALL_POOLS.reduce((a, p) => a + p.cap, 0);
const P_DIM = 0, P_WAVE = 1, P_HALO = 2, P_LIT = 3, P_PINK = 4, P_FIST = 5, P_RING = 6, P_PAWGLOW = 7, P_PAW = 8;
const MAX_ARC_POINTS = 10;

function newPool(def) {
  return {
    def,
    free: [],
    high: 0,
    shown: 0,
    changes: new Float64Array(def.cap * REC * 2),
    nChanges: 0,
    opacity: 1,
    tint: "white",
    rx: 0, ry: 0, rw: 0, rh: 0,
    dropped: 0,
  };
}

/// A wall renderer for a sW x sH surface with a W x H band of dot pitch `step`; `ref` is the
/// lattice pitch of the local frame (the live wall's pitch: its items are then at scale 1).
export function createWall(sW, sH, ref, W, H, step) {
  const b = latticeBounds(sW, sH, W, H, step, ref);
  const nc = b.nc + 2 * OFF;
  const nr = b.nr + 2 * OFF;
  const n = nc * nr;
  const slots = () => new Int32Array(n).fill(-1);
  return {
    sW, sH, ref, nc, nr,
    pools: WALL_POOLS.map(newPool),
    dimSlot: slots(), litSlot: slots(), haloSlot: slots(), waveSlot: slots(),
    cls: new Uint8Array(n), waveLv: new Uint8Array(n), waveB: new Float32Array(n), stamp: new Uint32Array(n),
    litMark: new Uint32Array(n), waveMark: new Uint32Array(n),
    frameNo: 1,
    lo: new Int32Array(nr).fill(0), hi: new Int32Array(nr).fill(-1),
    lit: [], litNext: [], wave: [], waveNext: [],
    lattice: { x: 0, y: 0, scale: 1 },
    hand: { x: 0, y: 0, show: false },
    fog: { x: 0, y: 0, size: 0, show: false },
    plate: { pieces: [], version: 0, key: "", show: false },
    dimRect: 0,
    show: false,
    shownDots: 0,
    dropped: 0,
    paw: new Map(),
    pawSeen: 0,
  };
}

function alloc(P) {
  if (P.free.length > 0) return P.free.pop();
  if (P.high >= P.def.cap) { P.dropped++; return -1; }
  return P.high++;
}

function rec(P, slot, x, y, size, opacity, mask) {
  const o = P.nChanges * REC;
  if (o + REC > P.changes.length) return;
  P.changes[o] = slot; P.changes[o + 1] = x; P.changes[o + 2] = y; P.changes[o + 3] = size; P.changes[o + 4] = opacity; P.changes[o + 5] = mask;
  P.nChanges++;
}

function show(wall, p, slots, cell, opacity) {
  const P = wall.pools[p];
  const slot = alloc(P);
  if (slot < 0) return;
  slots[cell] = slot;
  const li = cell % wall.nc, lj = (cell - li) / wall.nc;
  const ref = wall.ref;
  const r = (p === P_HALO ? 1.8 : 1) * 0.32 * ref;
  const size = (2 * r) / DISC_FILL;
  // A layer pool's items sit in its rectangle (its holder is placed at rx, ry).
  rec(P, slot, ref * (li + 0.5) - size / 2 - P.rx, ref * (lj + 0.5) - size / 2 - P.ry, size, opacity, M_X | M_Y | M_SIZE | M_OPACITY | M_SHOW);
  P.shown++;
}

function hide(wall, p, slots, cell) {
  const slot = slots[cell];
  if (slot < 0) return;
  const P = wall.pools[p];
  slots[cell] = -1;
  P.free.push(slot);
  rec(P, slot, 0, 0, 0, 0, M_HIDE);
  P.shown--;
}

function setOpacity(wall, p, slots, cell, opacity) {
  const slot = slots[cell];
  if (slot >= 0) rec(wall.pools[p], slot, 0, 0, 0, opacity, M_OPACITY);
}

/// The x range [a, b] (a > b: empty) of the convex quad q4 on the row y (the mockup's `inside`).
export function quadRow(q4, y) {
  let a = -Infinity;
  let b = Infinity;
  for (let i = 0; i < 4; i++) {
    const p = q4[i];
    const q = q4[(i + 1) % 4];
    // inside: (qx - px) (y - py) - (qy - py) (x - px) >= 0
    const ex = q[0] - p[0];
    const ey = q[1] - p[1];
    const c = ex * (y - p[1]) + ey * p[0];
    if (ey === 0) {
      if (c < 0) return [1, 0];
    } else if (ey > 0) b = Math.min(b, c / ey);
    else a = Math.max(a, c / ey);
  }
  return [a, b];
}

function insideQuad(q4, x, y) {
  for (let i = 0; i < 4; i++) {
    const a = q4[i];
    const b = q4[(i + 1) % 4];
    if ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]) < 0) return false;
  }
  return true;
}

/// The outline as polygon points: the mockup's path (moveTo the top middle, four arcTo with
/// radT, rad, rad, radT), each corner arc sampled.
export function outlinePoints(q4, radT, rad) {
  const pts = [(q4[0][0] + q4[1][0]) / 2, q4[0][1]];
  const corner = (prev, P, next, r) => {
    const ax = prev[0] - P[0], ay = prev[1] - P[1], bx = next[0] - P[0], by = next[1] - P[1];
    const la = Math.hypot(ax, ay), lb = Math.hypot(bx, by);
    const cosT = la > 0 && lb > 0 ? (ax * bx + ay * by) / (la * lb) : 1;
    const th = Math.acos(Math.max(-1, Math.min(1, cosT)));
    if (!(r > 0.5) || !(th > 1e-3) || th > Math.PI - 1e-3) { pts.push(P[0], P[1]); return; }
    let t = r / Math.tan(th / 2);
    t = Math.min(t, la / 2, lb / 2);
    const rr = t * Math.tan(th / 2);
    const ux = ax / la, uy = ay / la, vx = bx / lb, vy = by / lb;
    const p0x = P[0] + ux * t, p0y = P[1] + uy * t, p1x = P[0] + vx * t, p1y = P[1] + vy * t;
    const mx = ux + vx, my = uy + vy, ml = Math.hypot(mx, my) || 1;
    const d = rr / Math.sin(th / 2);
    const cx = P[0] + (mx / ml) * d, cy = P[1] + (my / ml) * d;
    let a0 = Math.atan2(p0y - cy, p0x - cx);
    let a1 = Math.atan2(p1y - cy, p1x - cx);
    let da = a1 - a0;
    while (da > Math.PI) da -= 2 * Math.PI;
    while (da < -Math.PI) da += 2 * Math.PI;
    for (let k = 0; k <= MAX_ARC_POINTS; k++) {
      const a = a0 + (da * k) / MAX_ARC_POINTS;
      pts.push(cx + Math.cos(a) * rr, cy + Math.sin(a) * rr);
    }
  };
  corner(q4[0], q4[1], q4[2], radT);
  corner(q4[1], q4[2], q4[3], rad);
  corner(q4[2], q4[3], q4[0], rad);
  corner(q4[3], q4[0], q4[1], radT);
  return pts;
}

function beginFrame(wall) {
  for (const P of wall.pools) P.nChanges = 0;
  wall.frameNo = (wall.frameNo + 1) >>> 0;
  if (wall.frameNo === 0) {
    wall.stamp.fill(0);
    wall.litMark.fill(0);
    wall.waveMark.fill(0);
    wall.frameNo = 1;
  }
}

/// Hides every lattice dot and the extras (the wall is gone; the items stay for the next time).
export function clearWall(wall) {
  beginFrame(wall);
  for (let j = 0; j < wall.nr; j++) {
    for (let li = wall.lo[j]; li <= wall.hi[j]; li++) {
      const cell = j * wall.nc + li;
      hide(wall, P_DIM, wall.dimSlot, cell);
    }
    wall.lo[j] = 0;
    wall.hi[j] = -1;
  }
  for (const c of wall.lit) { hideLit(wall, c); }
  wall.lit = [];
  for (const c of wall.wave) hide(wall, P_WAVE, wall.waveSlot, c);
  wall.wave = [];
  freeList(wall, P_FIST, 0);
  freeList(wall, P_RING, 0);
  wall.hand.show = false;
  wall.fog.show = false;
  wall.plate.show = false;
  wall.dimRect = 0;
  wall.show = false;
  wall.shownDots = 0;
}

function hideLit(wall, cell) {
  const c = wall.cls[cell];
  if (c === 1 || c === 2) {
    hide(wall, c === 1 ? P_LIT : P_PINK, wall.litSlot, cell);
    hide(wall, P_HALO, wall.haloSlot, cell);
  }
  wall.cls[cell] = 0;
}

// List pools (fist, ring): slots 0..n-1 used in order each frame; the rest hidden.
function freeList(wall, p, n) {
  const P = wall.pools[p];
  for (let s = n; s < P.shown; s++) rec(P, s, 0, 0, 0, 0, M_HIDE);
  P.shown = n;
}

function listDot(wall, p, k, x, y, r, opacity) {
  const P = wall.pools[p];
  if (k >= P.def.cap) { P.dropped++; return false; }
  if (k >= P.high) P.high = k + 1;
  const size = (2 * r) / DISC_FILL;
  rec(P, k, x - size / 2, y - size / 2, size, opacity, M_X | M_Y | M_SIZE | M_OPACITY | M_SHOW);
  return true;
}

/// Plans the wall for `view` (giant.mjs `wallView`); null hides it. Fills each pool's change
/// records and the frame items (lattice container, plate, dim, fist, fog).
export function planWall(wall, view) {
  if (view === null || typeof view !== "object") {
    if (wall.show) clearWall(wall);
    else beginFrame(wall);
    return wall;
  }
  beginFrame(wall);
  wall.show = true;
  const p = view.pitch;
  const nc = wall.nc;
  const nr = wall.nr;
  wall.dimRect = Math.max(0, Math.min(1, view.dim));
  // The plate (the outline filled with the module colour), rebuilt only when it moved.
  const q4 = view.q4;
  const key = q4.map((v) => v[0].toFixed(2) + "," + v[1].toFixed(2)).join(";") + "|" + view.rad.toFixed(2) + "|" + view.radT.toFixed(2);
  if (key !== wall.plate.key) {
    wall.plate.key = key;
    wall.plate.pieces = [outlinePoints(q4, view.radT, view.rad)];
    wall.plate.version++;
  }
  wall.plate.show = true;
  // The lattice container: local cell (li, lj) sits at ref (li + 0.5, lj + 0.5).
  const s = p / wall.ref;
  wall.lattice.scale = s;
  wall.lattice.x = view.gx0 - (OFF + 0.5) * p;
  wall.lattice.y = view.gy0 - (OFF + 0.5) * p;
  const P = wall.pools;
  P[P_DIM].opacity = (1 + 0.5 * view.breath) / 1.5;
  P[P_HALO].tint = view.alarm ? "glowRed" : "white";
  P[P_HALO].opacity = view.alarm ? 0.2 : 0.16 * (1 + 0.4 * view.breath);
  P[P_LIT].tint = view.alarm ? "red" : "white";
  P[P_PINK].tint = "pink";
  // Membership, row by row (the mockup's bounds and `inside` test).
  let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
  for (const v of q4) {
    minX = Math.min(minX, v[0]); maxX = Math.max(maxX, v[0]); minY = Math.min(minY, v[1]); maxY = Math.max(maxY, v[1]);
  }
  minX = Math.max(0, minX); maxX = Math.min(wall.sW, maxX); minY = Math.max(0, minY); maxY = Math.min(wall.sH, maxY);
  const gx0 = view.gx0, gy0 = view.gy0;
  const i0 = Math.ceil((minX - gx0) / p), i1 = Math.floor((maxX - gx0) / p);
  const j0 = Math.ceil((minY - gy0) / p), j1 = Math.floor((maxY - gy0) / p);
  let count = 0;
  for (let lj = 0; lj < nr; lj++) {
    const j = lj - OFF;
    let a = 0, b = -1;
    if (j >= j0 && j <= j1) {
      const Y = gy0 + j * p;
      const r = quadRow(q4, Y);
      let ia = Math.max(i0, Math.ceil((r[0] - gx0) / p) - 1), ib = Math.min(i1, Math.floor((r[1] - gx0) / p) + 1);
      // The exact test on the two ends (floating point at the edges).
      for (let g = 0; g < 3 && ia <= ib && !insideQuad(q4, gx0 + ia * p, Y); g++) ia++;
      for (let g = 0; g < 3 && ib >= ia && !insideQuad(q4, gx0 + ib * p, Y); g++) ib--;
      a = Math.max(0, ia + OFF);
      b = Math.min(nc - 1, ib + OFF);
      if (ia + OFF < 0 || ib + OFF > nc - 1) wall.dropped++;
    } else if (j >= j0 && j <= j1) wall.dropped++;
    if (b - a + 1 + count > WALL_MAX_DOTS) b = a + (WALL_MAX_DOTS - count) - 1;
    const pa = wall.lo[lj], pb = wall.hi[lj];
    if (pa !== a || pb !== b) {
      const base = lj * nc;
      for (let li = pa; li <= pb; li++) if (li < a || li > b) hide(wall, P_DIM, wall.dimSlot, base + li);
      for (let li = a; li <= b; li++) if (li < pa || li > pb) show(wall, P_DIM, wall.dimSlot, base + li, DIM_ITEM);
      wall.lo[lj] = a;
      wall.hi[lj] = b;
    }
    if (b >= a) count += b - a + 1;
  }
  wall.shownDots = count;
  // Lit and pink dots: only the dots of the eyes' and overlays' boxes are classified.
  const stamp = wall.stamp;
  const fn = wall.frameNo;
  const next = wall.litNext;
  next.length = 0;
  for (const box of view.boxes) {
    const bj0 = Math.max(Math.ceil((box[1] - gy0) / p), j0) + OFF;
    const bj1 = Math.min(Math.floor((box[3] - gy0) / p), j1) + OFF;
    const bi0 = Math.ceil((box[0] - gx0) / p) + OFF;
    const bi1 = Math.floor((box[2] - gx0) / p) + OFF;
    for (let lj = Math.max(0, bj0); lj <= Math.min(nr - 1, bj1); lj++) {
      const lo = Math.max(bi0, wall.lo[lj]);
      const hi = Math.min(bi1, wall.hi[lj]);
      const Y = gy0 + (lj - OFF) * p;
      for (let li = lo; li <= hi; li++) {
        const cell = lj * nc + li;
        if (stamp[cell] === fn) continue;
        stamp[cell] = fn;
        const c = view.classify(gx0 + (li - OFF) * p, Y);
        if (c === 0) continue;
        next.push(cell);
        wall.litMark[cell] = fn;
        const old = wall.cls[cell];
        if (old === c) continue;
        if (old !== 0) hide(wall, old === 1 ? P_LIT : P_PINK, wall.litSlot, cell);
        show(wall, c === 1 ? P_LIT : P_PINK, wall.litSlot, cell, 1);
        if (old === 0) show(wall, P_HALO, wall.haloSlot, cell, 1);
        wall.cls[cell] = c;
      }
    }
  }
  // Lit last frame and not now (dim, outside every box, or out of the outline): hidden.
  for (const cell of wall.lit) if (wall.litMark[cell] !== fn) hideLit(wall, cell);
  wall.litNext = wall.lit;
  wall.lit = next;
  planHalo(wall);
  planWaves(wall, view, j0, j1, i0, i1);
  planHand(wall, view);
  return wall;
}

// A layered halo's rectangle (unused while the halo is direct): around the lit dots (local frame), grown in LAYER_STEP steps.
function planHalo(wall) {
  const H = wall.pools[P_HALO];
  if (!H.def.layer || wall.lit.length === 0) return;
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const cell of wall.lit) {
    const li = cell % wall.nc, lj = (cell - li) / wall.nc;
    x0 = Math.min(x0, li); x1 = Math.max(x1, li); y0 = Math.min(y0, lj); y1 = Math.max(y1, lj);
  }
  const ref = wall.ref;
  const m = ref;
  const bx0 = ref * (x0 + 0.5) - m, by0 = ref * (y0 + 0.5) - m, bx1 = ref * (x1 + 0.5) + m, by1 = ref * (y1 + 0.5) + m;
  if (bx0 >= H.rx && by0 >= H.ry && bx1 <= H.rx + H.rw && by1 <= H.ry + H.rh && (bx1 - bx0) * (by1 - by0) > 0.25 * H.rw * H.rh) return;
  H.rx = Math.floor(bx0 / LAYER_STEP) * LAYER_STEP;
  H.ry = Math.floor(by0 / LAYER_STEP) * LAYER_STEP;
  H.rw = Math.ceil(bx1 / LAYER_STEP) * LAYER_STEP - H.rx;
  H.rh = Math.ceil(by1 / LAYER_STEP) * LAYER_STEP - H.ry;
  // The rectangle moved: every halo item is placed again inside it.
  const size = (2 * 1.8 * 0.32 * ref) / DISC_FILL;
  for (const cell of wall.lit) {
    const slot = wall.haloSlot[cell];
    if (slot < 0) continue;
    const li = cell % wall.nc, lj = (cell - li) / wall.nc;
    rec(H, slot, ref * (li + 0.5) - size / 2 - H.rx, ref * (lj + 0.5) - size / 2 - H.ry, 0, 0, M_X | M_Y);
  }
}

// The click ripples: dim dots of each ring band brighten (three levels, the mockup's `wl`).
function planWaves(wall, view, j0, j1, i0, i1) {
  const nc = wall.nc;
  const p = view.pitch;
  const gx0 = view.gx0, gy0 = view.gy0;
  const band = p * 2.6;
  const fn = wall.frameNo;
  const next = wall.waveNext;
  next.length = 0;
  const B = wall.waveB;
  for (const wv of view.waves) {
    const a = (view.now - wv.born) / 1600;
    if (!(a >= 0 && a < 1)) continue;
    const R = a * view.waveR;
    const inner = Math.max(0, R - band), outer = R + band;
    const lj0 = Math.max(Math.ceil((wv.y - outer - gy0) / p), j0) + OFF;
    const lj1 = Math.min(Math.floor((wv.y + outer - gy0) / p), j1) + OFF;
    for (let lj = Math.max(0, lj0); lj <= Math.min(wall.nr - 1, lj1); lj++) {
      const Y = gy0 + (lj - OFF) * p;
      const dy = Y - wv.y;
      const o2 = outer * outer - dy * dy;
      if (o2 < 0) continue;
      const xo = Math.sqrt(o2);
      const i2 = inner * inner - dy * dy;
      const xi = i2 > 0 ? Math.sqrt(i2) : -1;
      const ranges = xi > 0 ? [[wv.x - xo, wv.x - xi], [wv.x + xi, wv.x + xo]] : [[wv.x - xo, wv.x + xo]];
      for (const rg of ranges) {
        const lo = Math.max(Math.ceil((rg[0] - gx0) / p) + OFF - 1, wall.lo[lj], i0 + OFF);
        const hi = Math.min(Math.floor((rg[1] - gx0) / p) + OFF + 1, wall.hi[lj], i1 + OFF);
        for (let li = lo; li <= hi; li++) {
          const cell = lj * nc + li;
          if (wall.cls[cell] !== 0) continue;
          const X = gx0 + (li - OFF) * p;
          const d = Math.abs(Math.hypot(X - wv.x, Y - wv.y) - R);
          if (d >= band) continue;
          const bst = (1 - a) * (1 - d / band);
          if (wall.waveMark[cell] !== fn) {
            wall.waveMark[cell] = fn;
            B[cell] = 0;
            next.push(cell);
          }
          if (bst > B[cell]) B[cell] = bst;
        }
      }
    }
  }
  // Levels and the diff against the last frame.
  for (const cell of next) {
    const bst = B[cell];
    const lv = bst > 0.05 ? Math.min(3, Math.ceil(bst * 3)) : 0;
    const old = wall.waveLv[cell];
    if (lv === old) continue;
    const alpha = (0.09 + lv * 0.08 - DIM_ALPHA) / (1 - DIM_ALPHA);
    if (lv === 0) hide(wall, P_WAVE, wall.waveSlot, cell);
    else if (old === 0) show(wall, P_WAVE, wall.waveSlot, cell, alpha);
    else setOpacity(wall, P_WAVE, wall.waveSlot, cell, alpha);
    wall.waveLv[cell] = lv;
  }
  const keep = [];
  for (const cell of next) if (wall.waveLv[cell] > 0) keep.push(cell);
  for (const cell of wall.wave) {
    if (wall.waveMark[cell] === fn) continue;
    if (wall.waveLv[cell] > 0) {
      hide(wall, P_WAVE, wall.waveSlot, cell);
      wall.waveLv[cell] = 0;
    }
  }
  wall.wave = keep;
}

// The knocking fist (dots around the hand item's origin), its fog and its rings (the mockup's
// `renderGiant` hand block).
function planHand(wall, view) {
  const h = view.hand;
  if (!h) {
    if (wall.hand.show) {
      freeList(wall, P_FIST, 0);
      freeList(wall, P_RING, 0);
    }
    wall.hand.show = false;
    wall.fog.show = false;
    return;
  }
  const hx = h.x, hy = h.y, hr = h.r, sp = view.pitch, r = view.r;
  wall.hand.show = true;
  wall.hand.x = hx;
  wall.hand.y = hy;
  wall.fog.show = true;
  wall.fog.x = hx - hr * 1.6;
  wall.fog.y = hy - hr * 1.6;
  wall.fog.size = hr * 3.2;
  let k = 0;
  for (let yy = -hr; yy <= hr && k < 4000; yy += sp) for (let xx = -hr * 1.1; xx <= hr * 1.1 && k < 4000; xx += sp) {
    const inFist = (xx / (hr * 1.05)) ** 2 + (yy / hr) ** 2 <= 1 || ((xx - view.handSide * hr * 0.9) / (hr * 0.4)) ** 2 + ((yy - hr * 0.1) / (hr * 0.55)) ** 2 <= 1;
    const knuckle = Math.abs(yy + hr * 0.35) < sp * 0.6 && Math.abs(xx) < hr * 0.7 && Math.round(xx / sp) % 3 === 0;
    if (inFist && !knuckle) { if (listDot(wall, P_FIST, k, xx, yy, r * 0.9, 0.92)) k++; }
  }
  freeList(wall, P_FIST, k);
  let n = 0;
  const TAU = Math.PI * 2;
  for (const rp of view.ripples) {
    const a = (view.now - rp.born) / 900, R = hr * (1.1 + a * 2.2), m = Math.max(12, Math.round((TAU * R) / sp));
    for (let q = 0; q < m && q < 600; q++) {
      const an = (q / m) * TAU;
      if (listDot(wall, P_RING, n, hx + Math.cos(an) * R, hy + Math.sin(an) * R, r * 0.7, 0.45 * (1 - a))) n++;
    }
  }
  freeList(wall, P_RING, n);
}

/// Plans the notch paw swipe (swipe.mjs `pawDots`): its dots and their glow on the band's dot
/// grid, keyed by grid cell (a dot that stays keeps its item). `dots` null hides it.
export function planPaw(wall, dots) {
  const G = wall.pools[P_PAWGLOW];
  const D = wall.pools[P_PAW];
  G.nChanges = 0;
  D.nChanges = 0;
  G.opacity = 0.14;
  wall.pawSeen = (wall.pawSeen + 1) >>> 0;
  const seen = wall.pawSeen;
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  if (dots !== null && typeof dots === "object" && wall.paw.size === 0 && dots.xy.length > 1) {
    // The glow layer's rectangle: the paw's whole reach (it grows and swats inside it).
    const ext = dots.reach;
    G.rx = Math.floor((dots.ax - ext) / LAYER_STEP) * LAYER_STEP;
    G.ry = Math.floor((dots.ay - ext) / LAYER_STEP) * LAYER_STEP;
    G.rw = Math.ceil((dots.ax + ext) / LAYER_STEP) * LAYER_STEP - G.rx;
    G.rh = Math.ceil((dots.ay + ext) / LAYER_STEP) * LAYER_STEP - G.ry;
  }
  if (dots !== null && typeof dots === "object") {
    const dr = dots.dr;
    for (let i = 0; i + 1 < dots.xy.length; i += 2) {
      const x = dots.xy[i], y = dots.xy[i + 1];
      const key = Math.round(x * 8) * 65536 + Math.round(y * 8);
      let e = wall.paw.get(key);
      if (e === undefined) {
        const sg = alloc(G), sd = alloc(D);
        if (sg < 0 || sd < 0) {
          if (sg >= 0) G.free.push(sg);
          if (sd >= 0) D.free.push(sd);
          continue;
        }
        e = { g: sg, d: sd, seen };
        wall.paw.set(key, e);
        const sz = (2 * dr * 1.9) / DISC_FILL;
        rec(G, sg, x - sz / 2 - G.rx, y - sz / 2 - G.ry, sz, 1, M_X | M_Y | M_SIZE | M_OPACITY | M_SHOW);
        const sz2 = (2 * dr) / DISC_FILL;
        rec(D, sd, x - sz2 / 2, y - sz2 / 2, sz2, 1, M_X | M_Y | M_SIZE | M_OPACITY | M_SHOW);
      }
      e.seen = seen;
      x0 = Math.min(x0, x - dr * 2); y0 = Math.min(y0, y - dr * 2); x1 = Math.max(x1, x + dr * 2); y1 = Math.max(y1, y + dr * 2);
    }
  }
  for (const [key, e] of wall.paw) {
    if (e.seen === seen) continue;
    rec(G, e.g, 0, 0, 0, 0, M_HIDE);
    rec(D, e.d, 0, 0, 0, 0, M_HIDE);
    G.free.push(e.g);
    D.free.push(e.d);
    wall.paw.delete(key);
  }
  G.shown = D.shown = wall.paw.size;
  void x0;
  void y0;
  void x1;
  void y1;
  return wall;
}

/// Lattice dots shown (tests and the bench).
export function wallDots(wall) {
  return wall.shownDots;
}
