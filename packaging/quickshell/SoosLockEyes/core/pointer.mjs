// Pointer velocity estimator of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 3.3a and 6, plan-evaluator finding 20): a
// bounded history of pointer samples stamped with the events' own clock, so speeds stay right
// when the GUI thread lags. B3 adds the pointer games on top of it.

export const HISTORY_CAP = 32;
export const HISTORY_MS = 1500;

export function createPointerHistory() {
  return { xs: new Float64Array(HISTORY_CAP), ys: new Float64Array(HISTORY_CAP), ts: new Float64Array(HISTORY_CAP), n: 0 };
}

export function clearHistory(h) {
  h.n = 0;
}

/// Appends a sample; drops the oldest beyond 32 samples or 1.5 s before the newest.
export function pushSample(h, x, y, t) {
  if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(t)) return;
  if (h.n === HISTORY_CAP) {
    for (let i = 1; i < HISTORY_CAP; i++) {
      // bound: 32 samples
      h.xs[i - 1] = h.xs[i];
      h.ys[i - 1] = h.ys[i];
      h.ts[i - 1] = h.ts[i];
    }
    h.n = HISTORY_CAP - 1;
  }
  h.xs[h.n] = x;
  h.ys[h.n] = y;
  h.ts[h.n] = t;
  h.n += 1;
  let drop = 0;
  while (drop < h.n - 1 && t - h.ts[drop] > HISTORY_MS) drop++; // bound: h.n <= 32
  if (drop > 0) {
    for (let i = drop; i < h.n; i++) {
      // bound: 32 samples
      h.xs[i - drop] = h.xs[i];
      h.ys[i - drop] = h.ys[i];
      h.ts[i - drop] = h.ts[i];
    }
    h.n -= drop;
  }
}

/// The velocity (px/s) between the oldest sample of the last `windowMs` and the newest one;
/// zero with fewer than two samples.
export function velocity(h, windowMs, out) {
  const o = out !== null && typeof out === "object" ? out : { vx: 0, vy: 0 };
  o.vx = 0;
  o.vy = 0;
  if (h.n < 2) return o;
  const last = h.n - 1;
  let first = last;
  while (first > 0 && h.ts[last] - h.ts[first - 1] <= windowMs) first--; // bound: h.n <= 32
  if (first === last) first = last - 1;
  const dt = (h.ts[last] - h.ts[first]) / 1000;
  if (!(dt > 0)) return o;
  o.vx = (h.xs[last] - h.xs[first]) / dt;
  o.vy = (h.ys[last] - h.ys[first]) / dt;
  return o;
}
