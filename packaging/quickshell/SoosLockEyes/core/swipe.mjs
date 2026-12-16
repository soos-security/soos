// The notch paw swipe of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md section 6, Docs/LOCKSCREEN_WIDGET.md section 14.12): the
// reference mockup's `updateSwipe` and `renderSwipe` (AI/reference/lock_eyes_mascot_v27.html),
// ported line by line. Rarely, a pointer resting right below the notch gets a little dotted paw
// reaching down at it: one roll per resting pointer and a 12 s cooldown, so it stays a surprise.
// Never with reduced motion, never while the companion is out or the wall is shown.
//
// Edits against the mockup (LOCK SCREEN): `Math.random()` is `RND()`, the time is the stage's;
// the band's eyes are PR A's controller, so the look at the paw is handed to it as a pointer
// target (`gaze`) and the kick is PR A's `kick`; the drawing returns the dot centres on the
// band's dot grid (wall.mjs `planPaw` shows them) instead of filling canvas paths.

import { clamp, ease, segDist, RND } from "./mascot_eyes.mjs";

export function createSwipe() {
  return { swipe: null, nextSwipe: 0, swipeRoll: null, dots: null };
}

/// One step of the mockup's `updateSwipe`. `g`: { sW, W, H, bandTop, now, pointer ({x, y, t} or
/// null), pointerOut, idle (band mood idle and no expression), blocked (reduced motion, the
/// companion or the wall) }. Returns the gaze target { gx, gy } while the paw is out, "start"
/// once when it starts, else null.
export function updateSwipe(S, g) {
  const now = g.now, p = g.pointer;
  if (S.swipe) {
    if (now - S.swipe.t0 > 1000) { S.swipe = null; return null; }
    return { gx: clamp((S.swipe.x - g.sW / 2) / (g.sW * 0.3), -1, 1), gy: 1 };
  }
  if (!p || g.blocked || g.pointerOut || !g.idle || now < (S.nextSwipe || 0)) return null;
  const bottom = g.bandTop + g.H, still = now - p.t;
  if (still < 700 || still > 6000 || p.y < bottom + g.H * 0.2 || p.y > bottom + g.H * 2.6 || Math.abs(p.x - g.sW / 2) > g.W * 0.3) return null;
  if (S.swipeRoll === p.t) return null;
  S.swipeRoll = p.t;
  if (RND() < 0.55) { S.swipe = { t0: now, x: p.x, y: p.y }; S.nextSwipe = now + 12000; return "start"; }
  return null;
}

/// The mockup's `renderSwipe` as dot centres: { xy: [x, y, ...], dr } or null.
export function pawDots(S, g) {
  if (!S.swipe) return null;
  const sw = S.swipe, t = g.now - sw.t0, H = g.H, sp = g.step, dr = g.dotR;
  const ax = clamp(sw.x, g.sW / 2 - g.W * 0.26, g.sW / 2 + g.W * 0.26), ay = g.bandTop + H * 0.8;
  const reach = Math.max(0, Math.min(Math.hypot(sw.x - ax, sw.y - ay) - H * 0.12, H * 2.4));
  const out = t < 320 ? 1 - Math.pow(1 - t / 320, 3) : t < 640 ? 1 : 1 - ease((t - 640) / 360);
  const swat = t > 300 && t < 640 ? Math.sin(((t - 300) / 340) * Math.PI * 2) * 0.3 : 0;
  const a0 = Math.atan2(sw.y - ay, sw.x - ax) + swat, len = reach * out;
  const ex = ax + Math.cos(a0) * len, ey = ay + Math.sin(a0) * len, th = H * 0.12, pr = H * 0.24;
  const xy = [];
  const x0 = Math.min(ax, ex) - pr - sp, x1 = Math.max(ax, ex) + pr + sp, y1 = Math.max(ay, ey) + pr + sp;
  const beans = [-1, 0, 1].map((k) => [ex + Math.cos(a0) * pr * 0.5 + Math.cos(a0 + Math.PI / 2) * k * pr * 0.5, ey + Math.sin(a0) * pr * 0.5 + Math.sin(a0 + Math.PI / 2) * k * pr * 0.5]);
  for (let y = Math.floor(ay / sp) * sp + sp / 2; y <= y1 && xy.length < 1600; y += sp) for (let x = Math.floor(x0 / sp) * sp + sp / 2; x <= x1 && xy.length < 1600; x += sp) {
    let on = segDist(x, y, ax, ay, ex, ey) <= th || (len > pr * 0.5 && (x - ex) ** 2 + (y - ey) ** 2 <= pr * pr);
    if (on && len > pr) for (const [bx, by] of beans) if ((x - bx) ** 2 + (y - by) ** 2 < (pr * 0.24) ** 2) on = false; // toe beans
    if (on) xy.push(x, y);
  }
  // ax, ay, reach: the paw's anchor and how far its glow can go (the glow layer's rectangle).
  return { xy, dr, ax, ay, reach: H * 2.4 + pr + sp * 2 + dr * 2 };
}
