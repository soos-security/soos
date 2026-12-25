// Makes ../assets/head.bin, the stylised head that src/avatar.rs draws.
//
//   node tools/head.mjs            writes the file (about 10 s; the same bytes every time, seen with node 26)
//   node tools/head.mjs out.bin    writes it somewhere else, to compare
//
// The shape is a set of signed distance functions (x to the right, y up, z towards the viewer; the head
// is about 1.6 wide and 2 high). Each part is meshed finely, cut along the exact line where two surfaces
// meet, then reduced edge by edge where the loss shows least. Every part is a closed surface: the drawing
// finds its outline between a face turned to the viewer and one turned away.
//
// File, little endian: u16 points, corners, triangles, marks
//   point     3 x i16, 1/16384 of a unit
//   corner    u16 point, 3 x i8 normal (1/127), u8 occlusion (255 = open), u8 material, u8 layer
//   triangle  3 x u16 corners, counter-clockwise from outside
//   mark      3 x i16 place, 3 x i8 normal, u8 1 when a line comes from the mark before
// Materials: 0 skin, 1 hair and brows, 2 eyes, 3 mouth, 4 glasses.
// Layers: 0 the head, 1 what lies on it, 2 what is inside and only shows while the head is being built.
// A point has two corners where skin and hair meet, one elsewhere. The marks draw horizontal lines round
// the head, 18 to one unit of height: what shows of the part that is not built yet.
import { writeFileSync } from 'node:fs';

const { abs, ceil, cos, exp, floor, max, min, round, sin, sqrt, PI } = Math;
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const along = (a, d, k) => [a[0] + d[0] * k, a[1] + d[1] * k, a[2] + d[2] * k];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const size = (x, y, z = 0) => sqrt(x * x + y * y + z * z);
const unit = a => { const l = size(...a) || 1; return [a[0] / l, a[1] / l, a[2] / l]; };

// the shape: the distance functions of the approved prototype
const ball = (p, c, r) => {
  const x = p[0] - c[0], y = p[1] - c[1], z = p[2] - c[2];
  const a = size(x / r[0], y / r[1], z / r[2]), b = size(x / (r[0] * r[0]), y / (r[1] * r[1]), z / (r[2] * r[2]));
  return b < 1e-6 ? -min(...r) : a * (a - 1) / b;
};
const rod = (p, a, b, r1, r2 = r1) => {
  const d = sub(b, a), q = sub(p, a), h = max(0, min(1, dot(q, d) / dot(d, d)));
  return size(q[0] - d[0] * h, q[1] - d[1] * h, q[2] - d[2] * h) - (r1 + (r2 - r1) * h);
};
const join = (a, b, k) => { const h = max(k - abs(a - b), 0) / k; return min(a, b) - h * h * k * .25; };
const carve = (a, b, k) => -join(-a, b, k);
const chain = (p, pts, r) => pts.slice(1).reduce((d, q, i) => min(d, rod(p, pts[i], q, r[i], r[i + 1])), 9);
const half = p => [sqrt(p[0] * p[0] + .0009), p[1], p[2]]; // both sides at once, round on the middle line
const right = p => [abs(p[0]), p[1], p[2]];

const face = P => {
  const p = half(P);
  let d = ball(p, [0, .26, -.06], [.70, .66, .74]);
  d = join(d, ball(p, [0, -.18, .10], [.610, .60, .60]), .30);
  d = join(d, ball(p, [0, -.53, .29], [.36, .235, .29]), .34);
  return join(d, ball(p, [.30, -.24, .44], [.20, .18, .18]), .30);
};
const skin = P => {
  const p = half(P);
  const d = join(face(P), rod(p, [0, -.02, .70], [0, -.150, .775], .034, .066), .10);
  const ear = carve(ball(p, [.690, -.03, -.06], [.075, .165, .115]), ball(p, [.775, -.02, -.02], [.050, .095, .062]), .05);
  return join(d, ear, .05);
};
const neck = p => rod(p, [0, -.45, -.16], [0, -1.40, -.26], .250, .265); // only shades the jaw, never drawn
const LOCKS = [
  [[.26, .84, .40], [-.24, .80, .62], [-.66, .42, .44], .17, .215, .085],
  [[.20, .93, .20], [-.36, .92, .28], [-.76, .52, .16], .18, .22, .10],
  [[.22, .96, -.05], [-.34, .96, -.12], [-.72, .60, -.22], .18, .20, .12],
  [[.24, .86, .36], [.50, .74, .42], [.665, .40, .32], .15, .165, .07],
  [[.24, .92, .12], [.54, .80, .10], [.73, .42, .08], .17, .18, .09]];
const hair = P => {
  const p = half(P);
  let d = ball(p, [0, .37, -.13], [.775, .665, .80]);
  d = join(d, ball(p, [0, -.02, -.42], [.66, .62, .46]), .2);
  d = carve(d, ball(p, [0, -.12, .80], [.60, .62, .82]), .05);
  d = carve(d, ball(p, [.86, -.36, .10], [.32, .42, .40]), .06);
  d = max(d, -.62 - P[1]);
  let l = 9;
  for (const [a, b, c, r, s, t] of LOCKS) l = join(l, join(rod(P, a, b, r, s), rod(P, b, c, s, t), .10), .055);
  return join(d, l, .12);
};
const onFace = (x, y) => { let z = 2; for (let i = 0; i < 90; i++) { const d = face([x, y, z]); if (d < 1e-4) break; z -= d * .7; } return z; };
const EYE = [.255, .03], EYE_Z = onFace(...EYE);
const eye = P => ball(half(right(P)), [EYE[0], EYE[1], EYE_Z - .004], [.066, .098, .052]);
const BROW = [[.135, .232], [.20, .262], [.28, .268], [.37, .232]].map(([x, y]) => [x, y, onFace(x, y) + .012]);
const brow = P => chain(right(P), BROW, [.026, .031, .029, .018]);
const LIPS = [-1, -.66, -.33, 0, .33, .66, 1].map(t => { const x = t * .155, y = -.415 + .050 * t * t; return [x, y, onFace(x, y) + .002]; });
const mouth = P => chain(P, LIPS, [.013, .017, .019, .020, .019, .017, .013]);
const head = p => min(skin(p), hair(p));
const around = p => min(head(p), neck(p));

const slope = (f, p) => { const e = .004; return unit([0, 1, 2].map(i => { const a = [...p], b = [...p]; a[i] += e; b[i] -= e; return f(a) - f(b); })); };
const occlusion = (f, p, n) => {
  let o = 0;
  for (const [s, w] of [[.05, .4], [.11, .6], [.2, .5], [.34, .35]]) { const q = along(p, n, s); o += w * max(0, s - min(f(q), around(q))) / s; }
  return max(.1, 1 - o * .6);
};

// fine mesh: one point for each grid cell the surface crosses, then moved onto the surface
const net = (f, lo, hi, h) => {
  const [nx, ny, nz] = lo.map((l, i) => ceil((hi[i] - l) / h) + 1), at = (i, j, k) => (k * ny + j) * nx + i;
  const place = (i, j, k) => [lo[0] + i * h, lo[1] + j * h, lo[2] + k * h];
  const v = new Float64Array(nx * ny * nz), cell = new Int32Array(v.length).fill(-1), P = [], F = [];
  for (let k = 0; k < nz; k++) for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) v[at(i, j, k)] = f(place(i, j, k));
  for (let k = 0; k < nz - 1; k++) for (let j = 0; j < ny - 1; j++) for (let i = 0; i < nx - 1; i++) {
    let s = [0, 0, 0], n = 0;
    for (let e = 0; e < 12; e++) { // the 12 edges of the cell: 4 along each axis
      const x = e >> 2, y = (x + 1) % 3, z = (x + 2) % 3, a = [0, 0, 0]; a[y] = e & 1; a[z] = e >> 1 & 1;
      const b = [...a]; b[x] = 1;
      const p = v[at(i + a[0], j + a[1], k + a[2])], q = v[at(i + b[0], j + b[1], k + b[2])];
      if (p < 0 !== q < 0) { a[x] = p / (p - q); s = along(s, a, 1); n++; }
    }
    if (!n) continue;
    let p = along(place(i, j, k), s, h / n);
    for (let r = 0; r < 3; r++) p = along(p, slope(f, p), -max(-h * .4, min(h * .4, f(p))));
    cell[at(i, j, k)] = P.push(p) - 1;
  }
  for (let k = 1; k < nz - 1; k++) for (let j = 1; j < ny - 1; j++) for (let i = 1; i < nx - 1; i++) {
    const o = [i, j, k], inside = v[at(i, j, k)] < 0;
    for (let x = 0; x < 3; x++) {
      const e = [...o]; e[x]++;
      if (inside === v[at(...e)] < 0) continue;
      const y = (x + 1) % 3, z = (x + 2) % 3;
      const [a, b, c, d] = [[1, 1], [0, 1], [0, 0], [1, 0]].map(([dy, dz]) => { const q = [...o]; q[y] -= dy; q[z] -= dz; return cell[at(...q)]; });
      F.push(...inside ? [[a, b, c], [a, c, d]] : [[a, c, b], [a, d, c]]);
    }
  }
  return { P, F };
};

// the line where the surfaces `a` and `b` meet becomes a chain of edges; `side` < 0 on `a`
const crease = ({ P, F }, a, b, side, h) => {
  const meet = p => {
    for (let i = 0; i < 12; i++) {
      const u = slope(a, p), v = slope(b, p), c = dot(u, v), x = a(p), y = b(p), k = 1 / max(1 - c * c, .02);
      const step = along(along([0, 0, 0], u, -(x - c * y) * k), v, -(y - c * x) * k), l = size(...step);
      p = along(p, step, min(1, h / (l + 1e-12)));
    }
    return p;
  };
  const S = P.map(side), key = (u, v) => u < v ? u * 1e6 + v : v * 1e6 + u, near = new Set(), made = new Map(), G = [];
  for (const f of F) for (let i = 0; i < 3; i++) { // a point close to the line moves onto it, so no sliver is born
    const u = f[i], v = f[(i + 1) % 3];
    if (S[u] * S[v] < 0) { const t = S[u] / (S[u] - S[v]); if (t < .3) near.add(u); if (t > .7) near.add(v); }
  }
  for (const u of [...near].sort((x, y) => x - y)) { P[u] = meet(P[u]); S[u] = 0; }
  const between = (u, v) => {
    const k = key(u, v);
    if (!made.has(k)) { made.set(k, P.push(meet(along(P[u], sub(P[v], P[u]), S[u] / (S[u] - S[v])))) - 1); S.push(0); }
    return made.get(k);
  };
  for (let [u, v, w] of F) {
    for (let r = 0; r < 2 && !(S[u] * S[v] < 0 && S[u] * S[w] <= 0); r++) [u, v, w] = [v, w, u];
    if (S[u] * S[v] < 0 && S[u] * S[w] < 0) { const x = between(u, v), y = between(u, w); G.push([u, x, y], [x, v, w], [x, w, y]); }
    else if (S[u] * S[v] < 0) { const x = between(u, v); G.push([u, x, w], [x, v, w]); }
    else if (S[u] * S[w] < 0) { const x = between(u, w); G.push([u, v, x], [x, v, w]); }
    else G.push([u, v, w]);
  }
  const middle = f => along([0, 0, 0], along(along(P[f[0]], P[f[1]], 1), P[f[2]], 1), 1 / 3);
  return { P, F: G, side: G.map(f => +((f.map(i => S[i]).find(s => s) ?? side(middle(f))) > 0)), meet };
};

// reduction: the edge whose loss shows least goes first (Garland and Heckbert, with the tint as extra axes)
const DIM = 6, AXES = [[0, 1, 2, 3, 4], [0, 1, 2, 5]]; // place, then the tint of side 0 (occlusion, cheek) and of side 1 (occlusion)
const pair = (i, j) => i < j ? j * (j + 1) / 2 + i : i * (i + 1) / 2 + j, CELLS = DIM * (DIM + 1) / 2 + DIM + 1;
const reduce = ({ P, F, side, meet }, goal, tint, weight) => {
  const X = P.map((p, i) => [...p, ...tint(p)]), Q = X.map(() => new Float64Array(CELLS)), W = new Float64Array(X.length);
  const faces = X.map(() => new Set()), line = X.map(() => new Set()), stamp = new Int32Array(X.length), dead = new Uint8Array(F.length);
  const normal = (a, b, c) => cross(sub(b, a), sub(c, a));
  // squared distance to the flat of directions `e` through `x`, times `w`
  const add = (q, x, axes, e, w) => {
    let c = 0;
    for (const i of axes) {
      let r = 0;
      for (const j of axes) { let a = +(i === j); for (const d of e) a -= d[i] * d[j]; r += a * x[j]; if (j <= i) q[pair(i, j)] += w * a; }
      q[21 + i] -= w * r; c += r * x[i];
    }
    q[27] += w * c;
  };
  const toward = (x, y, axes, e) => {
    const d = Array(DIM).fill(0); for (const i of axes) d[i] = y[i] - x[i];
    for (const g of e) { let k = 0; for (const i of axes) k += d[i] * g[i]; for (const i of axes) d[i] -= k * g[i]; }
    const l = sqrt(d.reduce((s, v) => s + v * v, 0)) || 1; return d.map(v => v / l);
  };
  const shared = new Map();
  F.forEach((f, t) => {
    const [x, y, z] = f.map(i => X[i]), axes = AXES[side[t]], n = normal(x, y, z), area = size(...n) / 2, w = area * weight(f.map(i => P[i]), unit(n), side[t]);
    const e = [toward(x, y, axes, [])]; e.push(toward(x, z, axes, e));
    for (const i of f) { faces[i].add(t); add(Q[i], x, axes, e, w); W[i] += w; }
    for (let i = 0; i < 3; i++) { const a = f[i], b = f[(i + 1) % 3], k = min(a, b) * 1e6 + max(a, b); if (!shared.has(k)) shared.set(k, []); shared.get(k).push([t, a, b, unit(n), w]); }
  });
  for (const s of shared.values()) if (side[s[0][0]] !== side[s[1][0]]) for (const [, a, b, n, w] of s) { // hold the line where two sides meet
    const m = unit(cross(n, sub(X[b], X[a]))), u = unit(sub(X[b], X[a])), v = cross(m, u), wide = d => [...d, 0, 0, 0];
    line[a].add(b); line[b].add(a);
    for (const i of [a, b]) add(Q[i], X[a], [0, 1, 2], [wide(u), wide(v)], w * 4);
  }
  // a heap of [cost, order of entry, a, b, stamps, target]
  const heap = [], less = (p, q) => p[0] - q[0] || p[1] - q[1]; let entries = 0;
  const push = e => { let i = heap.push(e) - 1; while (i) { const p = i - 1 >> 1; if (less(heap[p], e) <= 0) break; heap[i] = heap[p]; i = p; } heap[i] = e; };
  const pop = () => {
    const top = heap[0], e = heap.pop(); if (!heap.length) return top;
    let i = 0;
    for (;;) { let c = 2 * i + 1; if (c >= heap.length) break; if (c + 1 < heap.length && less(heap[c + 1], heap[c]) < 0) c++; if (less(heap[c], e) >= 0) break; heap[i] = heap[c]; i = c; }
    heap[i] = e; return top;
  };
  const best = (q, mid, w) => { // lowest point of the summed quadric, pulled a little towards the middle of the edge
    const L = new Float64Array(21), y = [], x = [], k = w * 1e-3 + 1e-12;
    for (let i = 0; i < DIM; i++) for (let j = 0; j <= i; j++) {
      let s = q[pair(i, j)] + (i === j ? k : 0); for (let r = 0; r < j; r++) s -= L[pair(i, r)] * L[pair(j, r)];
      L[pair(i, j)] = i === j ? sqrt(max(s, 1e-30)) : s / L[pair(j, j)];
    }
    for (let i = 0; i < DIM; i++) { let s = k * mid[i] - q[21 + i]; for (let r = 0; r < i; r++) s -= L[pair(i, r)] * y[r]; y[i] = s / L[pair(i, i)]; }
    for (let i = DIM - 1; i >= 0; i--) { let s = y[i]; for (let r = i + 1; r < DIM; r++) s -= L[pair(r, i)] * x[r]; x[i] = s / L[pair(i, i)]; }
    return x;
  };
  const loss = (q, x) => { let s = q[27]; for (let i = 0; i < DIM; i++) { s += 2 * q[21 + i] * x[i]; for (let j = 0; j <= i; j++) s += (i === j ? 1 : 2) * q[pair(i, j)] * x[i] * x[j]; } return s; };
  const offer = (a, b) => {
    if (line[a].size && line[b].size && !line[a].has(b)) return;
    const q = Q[a].map((v, i) => v + Q[b][i]), w = W[a] + W[b], one = !line[a].size !== !line[b].size;
    const x = one ? X[line[a].size ? a : b] : best(q, X[a].map((v, i) => (v + X[b][i]) / 2), w);
    push([max(0, loss(q, x)) + w * 1e-5 * dot(sub(X[a], X[b]), sub(X[a], X[b])), entries++, a, b, stamp[a], stamp[b], x]);
  };
  const ring = a => { const r = new Set(); for (const t of faces[a]) for (const i of F[t]) r.add(i); r.delete(a); return r; };
  const holds = (a, b, x) => { // no face may turn over or become a splinter
    for (const [u, v] of [[a, b], [b, a]]) for (const t of faces[u]) {
      if (F[t].includes(v)) continue;
      const old = F[t].map(i => X[i]), now = F[t].map(i => i === u ? x : X[i]), n = normal(...old), m = normal(...now), l = size(...m);
      if (dot(n, m) < .5 * size(...n) * l) return false;
      const e = [0, 1, 2].reduce((s, i) => { const d = sub(now[i], now[(i + 1) % 3]); return s + dot(d, d); }, 0);
      if (l * 3.46 < .12 * e) return false;
    }
    return true;
  };
  for (const [k] of shared) offer(floor(k / 1e6), k % 1e6);
  let left = F.length;
  while (left > goal && heap.length) {
    const [, , a, b, sa, sb, x] = pop();
    if (stamp[a] !== sa || stamp[b] !== sb) continue;
    const ra = ring(a), rb = ring(b); let common = 0; for (const i of ra) if (rb.has(i)) common++;
    if (common !== 2 || line[a].has(b) && line[a].size + line[b].size === 4 && [...line[a]].some(i => line[b].has(i)) || !holds(a, b, x)) continue;
    for (const t of [...faces[b]]) {
      if (F[t].includes(a)) { dead[t] = 1; left--; for (const i of F[t]) faces[i].delete(t); }
      else { F[t] = F[t].map(i => i === b ? a : i); faces[a].add(t); faces[b].delete(t); }
    }
    for (const i of line[b]) { line[i].delete(b); if (i !== a) { line[i].add(a); line[a].add(i); } }
    line[b].clear(); X[a] = x; W[a] += W[b]; Q[a].forEach((v, i) => { Q[a][i] = v + Q[b][i]; }); stamp[a]++; stamp[b] = -1;
    for (const i of ring(a)) offer(a, i);
  }
  const keep = F.map((f, t) => t).filter(t => !dead[t]);
  return { P: X.map((x, i) => line[i].size ? meet(x.slice(0, 3)) : x.slice(0, 3)), F: keep.map(t => F[t]), side: keep.map(t => side[t]), line: line.map(l => l.size > 0) };
};

const VIEWS = [-60, -30, 0, 30, 60].flatMap(y => [-45, -20, 0, 20, 45].map(p => {
  const a = y * PI / 180, b = p * PI / 180;
  return [[-cos(b) * sin(a), sin(b), cos(b) * cos(a)], abs(y) > 30 || abs(p) > 20 ? .3 : 1];
}));
const seen = n => max(.01, ...VIEWS.map(([v, k]) => dot(v, n) > -.1 ? k : 0)); // how much a face shows over the allowed poses
const cheek = p => p[2] < .2 ? 0 : exp(-(((abs(p[0]) - .36) / .15) ** 2 + ((p[1] + .215) / .105) ** 2));

// the lines where horizontal planes cut the surface of `f`: closed loops, without the points a straight line replaces
const contours = ({ P, F }, f) => {
  const lines = [];
  for (let n = -14; n < 22; n++) {
    const y = (n + .085) / 18, next = new Map(), key = (a, b) => min(a, b) * 1e6 + max(a, b);
    for (const t of F) {
      const cut = t.map((a, i) => [a, t[(i + 1) % 3]]).filter(([a, b]) => P[a][1] < y !== P[b][1] < y);
      if (cut.length) { const up = P[cut[0][0]][1] < y ? 0 : 1; next.set(key(...cut[up]), cut[1 - up]); }
    }
    while (next.size) {
      let [k] = next.keys(), loop = [];
      while (next.has(k)) { const [a, b] = next.get(k); next.delete(k); loop.push(along(P[a], sub(P[b], P[a]), (y - P[a][1]) / (P[b][1] - P[a][1]))); k = key(a, b); }
      loop.push(loop[0]);
      const far = (p, a, b) => { const d = sub(b, a), t = max(0, min(1, dot(sub(p, a), d) / (dot(d, d) || 1))); return size(...sub(p, along(a, d, t))); };
      const line = [loop[0]];
      for (let a = 0, b; a < loop.length - 1; a = b) {
        for (b = a + 1; b + 1 < loop.length; b++) { const to = loop[b + 1]; if (size(...sub(to, loop[a])) > .16 || loop.slice(a + 1, b + 1).some(p => far(p, loop[a], to) > .003)) break; }
        line.push(loop[b]);
      }
      if (line.length > 4) lines.push(...line.map((p, i) => [p, slope(f, p), +(i > 0)]));
    }
  }
  return lines;
};
const twoSided = (f, side, layer, lo, h, goal) => {
  const fine = crease(net(f, lo, [1.05, 1.3, 1.05], h), skin, hair, side, h), lines = contours(fine, f); // `reduce` works in place
  const shade = (f, p) => f(p) < h ? .13 * occlusion(f, p, slope(f, p)) : 0;
  const m = reduce(fine, goal, p => [shade(skin, p), .026 * cheek(p), shade(hair, p)], (f, n) => seen(n));
  return { ...m, sides: [[skin, 0], [hair, 1]], layer, lines };
};
// what stands out of the skin of a part laid on it: the hidden bottom costs nothing, so it ends up with few faces
const laid = (f, material, lo, hi, h, goal) => {
  const out = p => -skin(p), fine = crease(net(p => max(f(p), out(p)), lo, hi, h), f, out, p => out(p) - f(p), h);
  const m = reduce(fine, goal, () => [0, 0, 0], (_, n, side) => side ? 1e-4 : seen(n));
  return { ...m, sides: [[f, material]], layer: 1, lines: contours(m, f) };
};
const flipped = ({ P, F, lines, ...part }) => {
  const other = ([x, ...rest]) => [-x, ...rest];
  return { ...part, P: P.map(other), F: F.map(([a, b, c]) => [a, c, b]), lines: lines.map(([p, n, joined]) => [other(p), other(n), joined]) };
};
// a round bar along a path, its two ends rounded; a closed path has none
const bar = (f, path, r, n, frame) => {
  const P = [], F = [], R = r * PI / n / sin(PI / n); // the n-sided bar is as wide as the round one on average
  const ring = ([c, u, v], k) => { const o = P.length; for (let i = 0; i < n; i++) P.push(along(along(c, u, R * k * cos(2 * PI * i / n)), v, R * k * sin(2 * PI * i / n))); return o; };
  const wall = (a, b) => { for (let i = 0; i < n; i++) { const j = (i + 1) % n; F.push([a + i, a + j, b + j], [a + i, b + j, b + i]); } };
  if (!frame) {
    const way = path.map((p, i) => unit(sub(path[i + 1] ?? p, path[i - 1] ?? p)));
    const at = (i, k) => { const u = unit(cross([0, 1, 0], way[i])); return [along(path[i], way[i], r * k), u, cross(way[i], u)]; }, last = path.length - 1;
    const rings = [ring(at(0, -.707), .707), ...path.map((_, i) => ring(at(i, 0), 1)), ring(at(last, .707), .707)];
    rings.slice(1).forEach((b, i) => wall(rings[i], b));
    for (const [k, i, o] of [[-1, 0, rings[0]], [1, last, rings.at(-1)]]) { const tip = P.push(at(i, k)[0]) - 1; for (let j = 0; j < n; j++) F.push(k < 0 ? [tip, o + (j + 1) % n, o + j] : [tip, o + j, o + (j + 1) % n]); }
  } else { const rings = path.map(t => ring(frame(t), 1)); rings.forEach((a, i) => wall(a, rings[(i + 1) % rings.length])); }
  return { P, F, sides: [[f, 4, glasses]], layer: 1, lines: contours({ P, F }, f) };
};
// a bar that sinks into the skin: what is under it is laid on it, turned away from the viewer
const sunk = ({ P, F, ...part }) => {
  const cut = crease({ P, F }, part.sides[0][0], skin, p => -skin(p), .01);
  const up = p => { for (let i = 0; i < 4 && skin(p) < 0; i++) p = along(p, slope(skin, p), -skin(p)); return p; };
  return { ...part, P: cut.P.map(up), F: cut.F };
};

// round glasses: two rims leaning back towards the temples, a bridge, two arms
const RIM = [EYE[0] + .012, EYE[1] - .004, EYE_Z + .085, .178, .0165], THIN = .0155, LEAN = .30;
const lean = x => (x - EYE[0]) * LEAN;
const rim = P => { const p = right(P); return size(size(p[0] - RIM[0], p[1] - RIM[1]) - RIM[3], p[2] - RIM[2] + lean(p[0])) - RIM[4]; };
const BRIDGE = [[0, .082, .045], [.05, .078, .044], [.104, .062, .03]].map(([x, y, z]) => [x, y, RIM[2] + z]);
const ARM = [[.438, .06, RIM[2] - .055], [.560, .075, RIM[2] - .17], [.690, .065, .10]];
const [FORE, BACK] = [ARM[0], ARM[2]].map(p => along(ARM[1], unit(sub(p, ARM[1])), .012)); // each side of the bend keeps its light
const BENT = [ARM[0], FORE, ...[0, .25, .5, .75, 1].map(k => along(BACK, sub(ARM[2], BACK), k))]; // short pieces: each has its own depth
const bridge = P => chain(right(P), BRIDGE, [THIN, THIN, THIN]);
const arm = P => chain(right(P), ARM, [THIN, THIN, THIN]);
const glasses = p => min(rim(p), bridge(p), arm(p));
const rimAt = t => [[RIM[0] + RIM[3] * cos(t), RIM[1] + RIM[3] * sin(t), RIM[2] - lean(RIM[0] + RIM[3] * cos(t))], [cos(t), sin(t), -LEAN * cos(t)], [0, 0, 1]];

const pairOf = part => [part, flipped(part)];
const parts = [
  twoSided(head, p => skin(p) - hair(p), 0, [-1.045, -.995, -1.095], .02, 6260),
  // what skin and hair share: the skull under the hair and the hollow of the hair, seen from above while the head is built
  twoSided(p => max(skin(p), hair(p)), p => hair(p) - skin(p), 2, [-1.055, -1.005, -1.105], .028, 240),
  ...pairOf(laid(eye, 2, [.17, -.085, .60], [.34, .145, .78], .005, 220)),
  ...pairOf(laid(brow, 1, [.095, .185, .54], [.405, .315, .80], .007, 130)),
  laid(mouth, 3, [-.185, -.45, .55], [.185, -.335, .85], .0055, 200),
  bar(bridge, [...BRIDGE.slice(1).reverse().map(([x, y, z]) => [-x, y, z]), ...BRIDGE], THIN, 8),
  ...pairOf(sunk(bar(arm, BENT, THIN, 8))),
  ...pairOf(bar(rim, Array.from({ length: 36 }, (_, i) => -i * PI / 18), RIM[4], 8, rimAt)),
];

for (const { P, F } of parts) { // on some grids two sheets of the fine mesh touch along an edge: move the grid then
  const next = new Set(F.flatMap(f => f.map((a, i) => a * P.length + f[(i + 1) % 3])));
  if (next.size !== F.length * 3 || [...next].some(e => !next.has(e % P.length * P.length + floor(e / P.length)))) throw Error('a part is not closed');
}

const byte = x => round(max(-127, min(127, x * 127))), short = x => round(x * 16384);
const points = [], corners = [], triangles = [];
// neighbours in space are neighbours in the file: a frame reads them in one go
const spread = p => { let k = 0; for (let b = 7; b >= 0; b--) for (const x of p) k = k * 2 + (floor((x + 1.4) / 2.8 * 256) >> b & 1); return k; };
const all = parts.flatMap(({ P, F, side, sides, layer }) => {
  const at = P.map(() => ({ point: -1, corners: [-1, -1] }));
  return F.map((f, t) => ({ P, at, f, s: sides[1] ? side[t] : 0, sides, layer, key: spread(along([0, 0, 0], along(along(P[f[0]], P[f[1]], 1), P[f[2]], 1), 1 / 3)) }));
});
for (const { P, at, f, s, sides: { [s]: [shape, material, whole = shape] }, layer } of all.sort((a, b) => a.key - b.key)) triangles.push(f.map(v => {
  const seat = at[v], p = P[v];
  if (seat.point < 0) seat.point = points.push(p.map(short)) - 1;
  if (seat.corners[s] < 0) {
    const n = slope(shape, p);
    seat.corners[s] = corners.push([seat.point, n.map(byte), round(occlusion(whole, p, n) * 255), material, layer]) - 1;
  }
  return seat.corners[s];
}));
const marks = parts.flatMap(part => part.lines);
const out = Buffer.alloc(8 + points.length * 6 + corners.length * 8 + triangles.length * 6 + marks.length * 10);
let o = 0;
const i16 = x => { o = out.writeInt16LE(x, o); }, u16 = x => { o = out.writeUInt16LE(x, o); }, i8 = x => { o = out.writeInt8(x, o); }, u8 = x => { o = out.writeUInt8(x, o); };
[points, corners, triangles, marks].forEach(list => u16(list.length));
points.forEach(p => p.forEach(i16));
corners.forEach(([p, n, ...rest]) => { u16(p); n.forEach(i8); rest.forEach(u8); });
triangles.forEach(t => t.forEach(u16));
marks.forEach(([p, n, joined]) => { p.map(short).forEach(i16); n.map(byte).forEach(i8); u8(joined); });
writeFileSync(process.argv[2] ?? new URL('../assets/head.bin', import.meta.url), out);
console.log(`${points.length} points, ${corners.length} corners, ${triangles.length} triangles, ${marks.length} marks, ${out.length} bytes`);
