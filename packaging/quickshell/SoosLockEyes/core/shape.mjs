// Parametric outlines of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md section 4.1, owner ruling M5): one parameter set
// { cx, y0, wt, wb, h, rt, rb } (centre x, top y, top width, bottom width, height, top and
// bottom corner radii). Morphs interpolate the parameters, never points; the inside test is
// analytic (no polygon).

const KEYS = ["cx", "y0", "wt", "wb", "h", "rt", "rb"];

function num(v, fallback) {
  return typeof v === "number" && Number.isFinite(v) ? v : fallback;
}

/// `P` with every bound of section 4.1 applied: finite values, sizes of at least 1 px, corner
/// radii within [0, 0.48 x the shortest adjacent edge]. Writes into `out` (a new object when
/// omitted).
export function clampShape(P, out) {
  const o = out !== null && typeof out === "object" ? out : {};
  const p = P !== null && typeof P === "object" ? P : {};
  o.cx = num(p.cx, 0);
  o.y0 = num(p.y0, 0);
  o.wt = Math.max(1, num(p.wt, 1));
  o.wb = Math.max(1, num(p.wb, 1));
  o.h = Math.max(1, num(p.h, 1));
  const side = Math.hypot(o.h, (o.wb - o.wt) / 2);
  o.rt = Math.min(Math.max(0, num(p.rt, 0)), 0.48 * Math.min(o.wt, side));
  o.rb = Math.min(Math.max(0, num(p.rb, 0)), 0.48 * Math.min(o.wb, side));
  return o;
}

/// The parameter set between `P` (t = 0) and `Q` (t = 1), clamped to the bounds for any `t`
/// (a back-out overshoot may push `t` outside [0, 1]). A non-finite `t` gives `P`.
export function lerpShape(P, Q, t) {
  const p = P !== null && typeof P === "object" ? P : {};
  const q = Q !== null && typeof Q === "object" ? Q : p;
  const k = typeof t === "number" && Number.isFinite(t) ? t : 0;
  const raw = {};
  for (let i = 0; i < KEYS.length; i++) {
    // bound: 7 keys
    const a = num(p[KEYS[i]], 0);
    const b = num(q[KEYS[i]], a);
    raw[KEYS[i]] = a * (1 - k) + b * k;
  }
  return clampShape(raw, {});
}

/// The corner test of a rounded vertex V with unit edge directions (e1, e2): inside the kite
/// where the arc replaces the corner, the point must be within `r` of the arc centre.
function cornerOut(px, py, vx, vy, e1x, e1y, e2x, e2y, r) {
  if (!(r > 0)) return false;
  const cosT = Math.max(-1, Math.min(1, e1x * e2x + e1y * e2y));
  const theta = Math.acos(cosT);
  if (!(theta > 1e-6) || !(theta < Math.PI - 1e-6)) return false;
  const tangent = r / Math.tan(theta / 2);
  const dx = px - vx;
  const dy = py - vy;
  if (dx * e1x + dy * e1y >= tangent || dx * e2x + dy * e2y >= tangent) return false;
  const bx = e1x + e2x;
  const by = e1y + e2y;
  const bl = Math.hypot(bx, by);
  if (!(bl > 0)) return false;
  const c = r / Math.sin(theta / 2);
  const cx = vx + (bx / bl) * c;
  const cy = vy + (by / bl) * c;
  return (px - cx) * (px - cx) + (py - cy) * (py - cy) > r * r;
}

/// Whether (x, y) is inside the outline `P` (analytic: the trapezoid, then the four rounded
/// corners; symmetric about cx).
export function insideShape(x, y, P) {
  if (!Number.isFinite(x) || !Number.isFinite(y) || P === null || typeof P !== "object") return false;
  const S = clampShape(P, {});
  const ly = y - S.y0;
  if (ly < 0 || ly > S.h) return false;
  const xm = Math.abs(x - S.cx);
  const half = S.wt / 2 + ((S.wb - S.wt) / 2) * (ly / S.h);
  if (xm > half) return false;
  const sx = (S.wb - S.wt) / 2;
  const sl = Math.hypot(sx, S.h);
  // Top right vertex (wt / 2, 0): edges towards the top left and down the side.
  if (cornerOut(xm, ly, S.wt / 2, 0, -1, 0, sx / sl, S.h / sl, S.rt)) return false;
  // Bottom right vertex (wb / 2, h): edges towards the bottom left and up the side.
  if (cornerOut(xm, ly, S.wb / 2, S.h, -1, 0, -sx / sl, -S.h / sl, S.rb)) return false;
  return true;
}
