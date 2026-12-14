// Pure helpers of the core (spec section 5.1). No loop here runs more than 8 times.

export function clamp(v, a, b) {
  return v < a ? a : v > b ? b : v;
}

export function ease(t) {
  const u = clamp(t, 0, 1);
  return u * u * (3 - 2 * u);
}

export function lerp(a, b, t) {
  return a + (b - a) * t;
}

/// Exponential approach of `cur` to `target` with rate `k` over `dt` seconds.
export function approach(cur, target, k, dt) {
  if (cur === target) return cur;
  return cur + (target - cur) * (1 - Math.exp(-k * dt));
}

/// One damped spring step of `body` ({x, y, vx, vy}) towards (tx, ty), stiffness `k`, damping
/// `c`, over `dt` seconds (already clamped to [0, 0.05]); sub-steps of at most 8 ms, at most 8.
export function springStep(body, tx, ty, k, c, dt) {
  const d = Number.isFinite(dt) ? clamp(dt, 0, 0.05) : 0;
  if (d <= 0) return body;
  const n = Math.min(8, Math.max(1, Math.ceil(d / 0.008)));
  const h = d / n;
  for (let i = 0; i < n; i++) {
    body.vx += (k * (tx - body.x) - c * body.vx) * h;
    body.vy += (k * (ty - body.y) - c * body.vy) * h;
    body.x += body.vx * h;
    body.y += body.vy * h;
  }
  return body;
}

/// Smooth pseudo-noise for organic micro-motion.
export function noise(t, s) {
  const o = Number.isFinite(s) ? s : 0;
  return (Math.sin(t * 1.31 + o) + Math.sin(t * 2.17 + o * 1.7) * 0.5 + Math.sin(t * 3.73 + o * 2.3) * 0.25) / 1.75;
}

/// Distance from (px, py) to the segment (ax, ay)-(bx, by).
export function segDist(px, py, ax, ay, bx, by) {
  const vx = bx - ax;
  const vy = by - ay;
  const len = vx * vx + vy * vy;
  const t = clamp(((px - ax) * vx + (py - ay) * vy) / (len > 0 ? len : 1), 0, 1);
  return Math.hypot(px - ax - vx * t, py - ay - vy * t);
}

/// Whether (dx, dy) relative to a heart centre of size `s` is inside the heart.
export function inHeart(dx, dy, s) {
  const u = dx / (s * 1.05);
  const v = -dy / (s * 1.05) + 0.15;
  const a = u * u + v * v - 1;
  return a * a * a - u * u * v * v * v <= 0;
}

export function backOut(t) {
  const u = clamp(t, 0, 1) - 1;
  const c = 1.9;
  return 1 + (c + 1) * u * u * u + c * u * u;
}

/// The angle `a` wrapped to (-PI, PI].
export function wrapAngle(a) {
  const tau = Math.PI * 2;
  let w = ((a + Math.PI) % tau + tau) % tau - Math.PI;
  if (w <= -Math.PI) w += tau;
  return w;
}
