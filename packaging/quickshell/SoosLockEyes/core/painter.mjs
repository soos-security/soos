// The only drawing code of the band (spec sections 5.3, 5.10, 9.2 T-PAINT). It uses only the
// whitelisted Context2D subset (beginPath, closePath, moveTo, lineTo, arc, arcTo, fill, stroke,
// fillRect, clearRect, save, restore, setTransform, fillStyle, strokeStyle, lineWidth,
// globalAlpha): no Path2D, no text, no image. One path per class, so at most 16 fills: module,
// dim, five glow levels, halo, lit, heart, and at most six dotted "z" glyphs while asleep.
// Every dot is drawn once (one arc) and each lit dot gets one halo arc.

import { CLASS, COLOURS, T } from "./constants.mjs";
import { insideModule, moduleShape } from "./geometry.mjs";

const TAU = Math.PI * 2;
const GLOW_STYLES = [
  "",
  "rgba(255,255,255,0.16)",
  "rgba(255,255,255,0.25)",
  "rgba(255,255,255,0.34)",
  "rgba(255,255,255,0.43)",
  "rgba(255,255,255,0.52)",
];
// The 3 x 5 dot glyph of the sleeping "z" (reference GLYPHS.Z), row by row.
const GLYPH_Z = "111001010100111";
const BUCKET_LIT = 6;
const BUCKET_HEART = 7;

function modulePath(ctx, W, H) {
  const r = 0.42 * H;
  ctx.beginPath();
  ctx.moveTo(0, 0);
  ctx.lineTo(W, 0);
  ctx.arcTo(0.835 * W, H, W / 2, H, r);
  ctx.arcTo(0.165 * W, H, 0, 0, r);
  ctx.lineTo(0, 0);
  ctx.closePath();
}

function fillBucket(ctx, fr, bucket, which, radius, style) {
  const xs = fr.xs;
  const ys = fr.ys;
  ctx.beginPath();
  for (let i = 0; i < fr.count; i++) {
    if (bucket[i] !== which && !(which < 0 && bucket[i] >= BUCKET_LIT)) continue;
    const x = xs[i];
    const y = ys[i];
    ctx.moveTo(x + radius, y);
    ctx.arc(x, y, radius, 0, TAU);
  }
  ctx.fillStyle = style;
  ctx.fill();
}

/// One dotted "z" centred at (cx, cy), `size` tall, with dots of radius `r`.
function glyphZ(ctx, cx, cy, size, r, alpha, style) {
  const pitch = size / 5;
  ctx.beginPath();
  for (let k = 0; k < GLYPH_Z.length; k++) {
    if (GLYPH_Z.charAt(k) !== "1") continue;
    const col = k % 3;
    const row = Math.floor(k / 3);
    const x = cx + (col - 1) * pitch;
    const y = cy + (row - 2) * pitch;
    ctx.moveTo(x + r, y);
    ctx.arc(x, y, r, 0, TAU);
  }
  ctx.globalAlpha = alpha;
  ctx.fillStyle = style;
  ctx.fill();
  ctx.globalAlpha = 1;
}

export function paintBand(ctx, fr) {
  if (fr === null || typeof fr !== "object" || !(fr.count >= 0)) return;
  const W = fr.W;
  const H = fr.H;
  const n = fr.count;
  const r = fr.dotR;
  ctx.globalAlpha = 1;
  ctx.clearRect(0, 0, W, H);
  modulePath(ctx, W, H);
  ctx.fillStyle = COLOURS.module;
  ctx.fill();
  ctx.strokeStyle = COLOURS.outline;
  ctx.lineWidth = 1;
  ctx.stroke();

  // Bucket of each dot: 0 dim (off, halo-dim, dark eye parts), 1-5 glow levels, lit, heart.
  // The controller's reused array (auditor constraint 28); a foreign frame gets its own.
  const bucket =
    fr.bucket instanceof Uint8Array && fr.bucket.length >= n ? fr.bucket : new Uint8Array(n);
  for (let i = 0; i < n; i++) {
    const c = fr.cls[i];
    if (c === CLASS.ON) bucket[i] = BUCKET_LIT;
    else if (c === CLASS.HEART) bucket[i] = BUCKET_HEART;
    else if (c === CLASS.OFF && fr.glow[i] > 0.05) bucket[i] = Math.min(5, Math.ceil(fr.glow[i] * 5));
    else bucket[i] = 0;
  }
  fillBucket(ctx, fr, bucket, 0, r, COLOURS.dim);
  for (let l = 1; l <= 5; l++) fillBucket(ctx, fr, bucket, l, r, GLOW_STYLES[l]);
  const halo = fr.alarm ? COLOURS.haloAlarm : fr.mood === "scan" ? COLOURS.haloScan : COLOURS.halo;
  fillBucket(ctx, fr, bucket, -1, r * 1.9, halo);
  fillBucket(ctx, fr, bucket, BUCKET_LIT, r, fr.alarm ? COLOURS.alarm : COLOURS.lit);
  fillBucket(ctx, fr, bucket, BUCKET_HEART, r, COLOURS.heart);

  if (fr.mood === "sleep" && !fr.alarm) {
    if (fr.reduced) {
      // Reduced motion: two static glyphs.
      const size = H * 0.18;
      glyphZ(ctx, W * 0.78, H * 0.4, size, Math.min(2 * r, 0.42 * (size / 5)), 0.7, COLOURS.lit);
      glyphZ(ctx, W * 0.78 + size, H * 0.4, size, Math.min(2 * r, 0.42 * (size / 5)), 0.7, COLOURS.lit);
    } else {
      const zs = Array.isArray(fr.zs) ? fr.zs : [];
      for (let k = 0; k < zs.length && k < 6; k++) {
        const a = zs[k];
        if (!(a >= 0 && a < 1)) continue;
        const size = H * 0.18 * (0.7 + a * 0.7);
        const alpha = Math.min(1, a * 6) * (1 - a) * 0.9;
        glyphZ(ctx, W * (0.78 + a * 0.08), H * (0.66 - a * 0.45), size, Math.min(2 * r, 0.42 * (size / 5)), alpha, COLOURS.lit);
      }
    }
  }
}

// ---------------------------------------------------------------------------------------------
// Incremental painting (E-LEY3, the cost gate of PR A). A paint of the whole band costs far more
// than a step (every dim dot is rasterised again), and every paint makes the locker's window
// render a frame. `paintPlan` compares a frame with what is already on the canvas and returns
// null when nothing visible changed (no paint at all), a full plan when the look changed (size,
// mood colours, any effect glow), or the strips to repaint: the columns around the changed eye
// dots and the fixed rectangle of the sleeping "z". `paintPartial` repaints only those strips,
// with the same whitelisted Context2D subset and the same drawing order as `paintBand`, so the
// canvas ends up exactly as a full paint would leave it.

/// The sleeping "z" moves in steps of this many ms (dot-glyph hops, at most 2 paints/s asleep).
export const Z_STEP_MS = 500;
/// In the calm moods (idle, sleep) a change of at most COALESCE_DOTS dots (breathing at a dot
/// boundary, the end of a spring) waits up to COALESCE_MS, and a larger one (a saccade) at
/// least CALM_PAINT_MS after the last paint (10 paints/s at most). Reactions, scan, alarm and
/// pokes paint every changed frame.
export const COALESCE_DOTS = 8;
export const COALESCE_MS = 500;
export const CALM_PAINT_MS = 100;

function bucketOf(fr, i) {
  const c = fr.cls[i];
  if (c === CLASS.ON) return BUCKET_LIT;
  if (c === CLASS.HEART) return BUCKET_HEART;
  if (c === CLASS.OFF && fr.glow[i] > 0.05) return Math.min(5, Math.ceil(fr.glow[i] * 5));
  return 0;
}

/// The look of a frame that is not per dot: any change needs a full paint.
function lookKey(fr) {
  const halo = fr.alarm ? "a" : fr.mood === "scan" ? "s" : "n";
  const z = fr.mood === "sleep" && !fr.alarm ? (fr.reduced ? "r" : "z") : "-";
  return `${fr.W}|${fr.H}|${fr.count}|${halo}|${fr.alarm ? 1 : 0}|${z}`;
}

/// The "z" ages shown at `simT` (quantised to Z_STEP_MS); also written into the frame.
function quantisedZs(sim) {
  const out = [];
  const tq = Math.floor(sim.simT / Z_STEP_MS) * Z_STEP_MS;
  const life = T.zLife;
  for (let k = 0; k < sim.zz.length && k < 6; k++) out.push((tq - sim.zz[k]) / life);
  return out;
}

/// The bounds of one "z" glyph of age `a` (as drawn by paintBand), with an antialiasing pixel.
function zBounds(W, H, dotR, a) {
  const size = H * 0.18 * (0.7 + a * 0.7);
  const pitch = size / 5;
  const r = Math.min(2 * dotR, 0.42 * pitch);
  const cx = W * (0.78 + a * 0.08);
  const cy = H * (0.66 - a * 0.45);
  const hw = pitch + r + 1;
  const hh = 2 * pitch + r + 1;
  return { x0: cx - hw, x1: cx + hw, y0: cy - hh, y1: cy + hh };
}

/// The rectangle of one "z" glyph of age `a`, snapped outwards to cell and row lines, so no dot
/// crosses its edges.
function zRect(fr, a) {
  const q = zBounds(fr.W, fr.H, fr.dotR, a);
  const step = fr.step;
  const dy = fr.H / fr.rows;
  return {
    x0: Math.floor(q.x0 / step) * step,
    x1: Math.ceil(q.x1 / step) * step,
    y0: Math.max(0, Math.floor(q.y0 / dy) * dy),
    y1: Math.min(fr.H, Math.ceil(q.y1 / dy) * dy),
  };
}

/// A cell line `v` (multiple of `unit`) moved onto the pixel grid inside the gap between two
/// dot rows or columns, trying up to 4 lines outwards (`dir`); NaN when none fits.
function snapEdge(v, unit, gapHalf, dir, px) {
  for (let k = 0; k < 4; k++) {
    const line = v + dir * k * unit;
    const b = Math.round(line / px) * px;
    if (Math.abs(b - line) <= gapHalf) return b;
  }
  return NaN;
}

/// `q` with every inner edge on the pixel grid; the top edge stays 0 and a bottom edge at H is
/// cleared to the next pixel line (`cy1`) and filled to H, as the module path fills it.
function snapRect(q, fr, px) {
  const step = fr.step;
  const dy = fr.H / fr.rows;
  // Antialiasing is per-pixel coverage: a dot whose disk ends before the edge leaves the
  // pixels beyond it untouched.
  const gx = 0.5 * step - fr.dotR;
  const gy = 0.5 * dy - fr.dotR;
  if (!(gx > 0) || !(gy > 0)) return null;
  const x0 = snapEdge(q.x0, step, gx, -1, px);
  const x1 = snapEdge(q.x1, step, gx, 1, px);
  const y0 = q.y0 <= 0 ? 0 : snapEdge(q.y0, dy, gy, -1, px);
  let y1 = fr.H;
  let cy1 = Math.ceil(fr.H / px) * px;
  if (q.y1 < fr.H) {
    y1 = snapEdge(q.y1, dy, gy, 1, px);
    cy1 = y1;
  }
  if (!(x0 < x1) || !(y0 < y1) || !Number.isFinite(x0 + x1 + y0 + y1)) return null;
  if (y1 > fr.H) {
    y1 = fr.H;
    cy1 = Math.ceil(fr.H / px) * px;
  }
  return { x0, x1, y0, y1, cy1 };
}

function rectInside(rect, W, H) {
  // The module is convex: a rectangle is inside when its four corners are.
  const shape = moduleShape(W, H);
  return (
    insideModule(rect.x0, rect.y0, shape) &&
    insideModule(rect.x1, rect.y0, shape) &&
    insideModule(rect.x0, rect.y1, shape) &&
    insideModule(rect.x1, rect.y1, shape)
  );
}

/// What to paint for `fr` given the canvas state `st` (null: a full paint is needed). Writes
/// the quantised "z" ages into `fr.zs`. Returns null when nothing visible changed. `settle`:
/// the last frame before the timers stop (deep sleep), never held back.
export function paintPlan(st, sim, fr, nowMs, settle, pixel) {
  fr.zs = fr.mood === "sleep" && !fr.alarm && !fr.reduced ? quantisedZs(sim) : [];
  const n = fr.count;
  const key = lookKey(fr);
  const zKey = fr.zs.map((a) => (a >= 0 && a < 1 ? a.toFixed(4) : "-")).join(",");
  if (st.buckets === null || st.buckets.length !== n || st.key !== key) return { full: true, rects: [] };
  let changed = 0;
  let minX = Infinity;
  let maxX = -Infinity;
  let minY = Infinity;
  let maxY = -Infinity;
  const prev = st.buckets;
  for (let i = 0; i < n; i++) {
    const b = bucketOf(fr, i);
    if ((b >= 1 && b <= 5) || (prev[i] >= 1 && prev[i] <= 5)) return { full: true, rects: [] };
    if (b !== prev[i]) {
      changed++;
      if (fr.xs[i] < minX) minX = fr.xs[i];
      if (fr.xs[i] > maxX) maxX = fr.xs[i];
      if (fr.ys[i] < minY) minY = fr.ys[i];
      if (fr.ys[i] > maxY) maxY = fr.ys[i];
    }
  }
  const zChanged = zKey !== st.zKey;
  if (changed === 0 && !zChanged) return null;
  const calm = fr.mood === "idle" || fr.mood === "sleep";
  if (calm && !zChanged && settle !== true) {
    const since = nowMs - st.paintedAt;
    if (changed <= COALESCE_DOTS && since < COALESCE_MS) return null;
    if (since < CALM_PAINT_MS) return null;
  }
  const rects = [];
  const step = fr.step;
  const halo = 1.9 * fr.dotR;
  if (changed > 0) {
    // A box around the changed dots, grown until no lit or heart dot (now or on the canvas)
    // has its halo crossing an edge; bounded by 8 passes, else a full paint.
    const dy = fr.H / fr.rows;
    let x0 = Math.floor((minX - halo) / step) * step;
    let x1 = Math.ceil((maxX + halo) / step) * step;
    let y0 = Math.max(0, Math.floor((minY - halo) / dy) * dy);
    let y1 = Math.min(fr.H, Math.ceil((maxY + halo) / dy) * dy);
    for (let pass = 0; pass < 8; pass++) {
      let grown = false;
      for (let i = 0; i < n; i++) {
        const lit = prev[i] >= BUCKET_LIT || fr.cls[i] === CLASS.ON || fr.cls[i] === CLASS.HEART;
        if (!lit) continue;
        const x = fr.xs[i];
        const y = fr.ys[i];
        const meets = x + halo > x0 && x - halo < x1 && y + halo > y0 && y - halo < y1;
        // The canvas edges (top 0, bottom H) cut halos for a full paint too: no growth there.
        const out = x - halo < x0 || x + halo > x1 || (y0 > 0 && y - halo < y0) || (y1 < fr.H && y + halo > y1);
        if (meets && out) {
          x0 = Math.min(x0, Math.floor((x - halo) / step) * step);
          x1 = Math.max(x1, Math.ceil((x + halo) / step) * step);
          y0 = Math.max(0, Math.min(y0, Math.floor((y - halo) / dy) * dy));
          y1 = Math.min(fr.H, Math.max(y1, Math.ceil((y + halo) / dy) * dy));
          grown = true;
        }
      }
      if (!grown) break;
      if (pass === 7) return { full: true, rects: [] };
    }
    rects.push({ x0, x1, y0, y1 });
  }
  if (zChanged) {
    // One rectangle per glyph on the canvas (erased) and per glyph to draw.
    const ages = st.zs.concat(fr.zs);
    for (let k = 0; k < ages.length && k < 12; k++) {
      if (ages[k] >= 0 && ages[k] < 1) rects.push(zRect(fr, ages[k]));
    }
  }
  // Edges on the device pixel grid (a fractional edge would leave a seam) and inside the gap
  // between two dot columns or rows (no dot is cut).
  const px = typeof pixel === "number" && Number.isFinite(pixel) && pixel > 0 && pixel <= 1 ? pixel : 1;
  for (let k = 0; k < rects.length; k++) {
    const q = snapRect(rects[k], fr, px);
    if (q === null) return { full: true, rects: [] };
    rects[k] = q;
  }
  if (changed > 0) {
    const q = rects[0];
    for (let i = 0; i < n; i++) {
      const lit = prev[i] >= BUCKET_LIT || fr.cls[i] === CLASS.ON || fr.cls[i] === CLASS.HEART;
      if (!lit) continue;
      const x = fr.xs[i];
      const y = fr.ys[i];
      const meets = x + halo > q.x0 && x - halo < q.x1 && y + halo > q.y0 && y - halo < q.y1;
      const out = x - halo < q.x0 || x + halo > q.x1 || (q.y0 > 0 && y - halo < q.y0) || (q.y1 < fr.H && y + halo > q.y1);
      if (meets && out) {
        return { full: true, rects: [] };
      }
    }
  }
  // The static reduced-motion glyphs sit right of 0.78 W: a strip reaching them repaints all.
  if (fr.reduced && fr.mood === "sleep" && rects.length > 0 && rects[0].x1 > 0.7 * fr.W) return { full: true, rects: [] };
  for (let k = 0; k < rects.length; k++) {
    if (!rectInside(rects[k], fr.W, fr.H)) return { full: true, rects: [] };
  }
  if (changed > 0) {
    // The eye strip and a "z" rectangle never meet (the glyphs would be drawn twice).
    const a = rects[0];
    for (let k = 1; k < rects.length; k++) {
      const b = rects[k];
      if (a.x0 < b.x1 + halo + step && b.x0 < a.x1 + halo + step) return { full: true, rects: [] };
    }
  }
  return { full: false, rects, z: zChanged };
}

/// Records what is now on the canvas after a paint of `fr` at `nowMs`.
export function paintDone(st, fr, nowMs) {
  const n = fr.count;
  if (st.buckets === null || st.buckets.length !== n) st.buckets = new Uint8Array(n);
  for (let i = 0; i < n; i++) st.buckets[i] = bucketOf(fr, i);
  st.key = lookKey(fr);
  st.zs = (Array.isArray(fr.zs) ? fr.zs : []).slice(0, 6);
  st.zKey = st.zs.map((a) => (a >= 0 && a < 1 ? a.toFixed(4) : "-")).join(",");
  st.paintedAt = nowMs;
}

/// A fresh canvas state (the next plan is a full paint).
export function createPaintState() {
  return { buckets: null, key: "", zKey: "", zs: [], paintedAt: -Infinity };
}

function inRects(x, y, rects) {
  for (let k = 0; k < rects.length; k++) {
    const q = rects[k];
    if (x > q.x0 && x < q.x1 && y > q.y0 && y < q.y1) return true;
  }
  return false;
}

/// Repaints only `plan.rects` of the band (see `paintPlan`); same subset and order as paintBand.
export function paintPartial(ctx, fr, plan) {
  if (fr === null || typeof fr !== "object" || plan === null || typeof plan !== "object") return;
  const rects = Array.isArray(plan.rects) ? plan.rects : [];
  const n = fr.count;
  const r = fr.dotR;
  ctx.globalAlpha = 1;
  for (let k = 0; k < rects.length; k++) {
    const q = rects[k];
    const cy1 = typeof q.cy1 === "number" ? q.cy1 : q.y1;
    ctx.clearRect(q.x0, q.y0, q.x1 - q.x0, cy1 - q.y0);
    ctx.fillStyle = COLOURS.module;
    ctx.fillRect(q.x0, q.y0, q.x1 - q.x0, q.y1 - q.y0);
    if (q.y0 <= 0) {
      // The top edge of the module outline, as paintBand strokes it.
      ctx.beginPath();
      ctx.moveTo(q.x0, 0);
      ctx.lineTo(q.x1, 0);
      ctx.strokeStyle = COLOURS.outline;
      ctx.lineWidth = 1;
      ctx.stroke();
    }
  }
  const bucket =
    fr.bucket instanceof Uint8Array && fr.bucket.length >= n ? fr.bucket : new Uint8Array(n);
  for (let i = 0; i < n; i++) {
    // 255: outside every strip (never drawn).
    bucket[i] = inRects(fr.xs[i], fr.ys[i], rects) ? bucketOf(fr, i) : 255;
  }
  fillBucket(ctx, fr, bucket, 0, r, COLOURS.dim);
  const halo = fr.alarm ? COLOURS.haloAlarm : fr.mood === "scan" ? COLOURS.haloScan : COLOURS.halo;
  fillHalo(ctx, fr, bucket, r * 1.9, halo);
  fillBucket(ctx, fr, bucket, BUCKET_LIT, r, fr.alarm ? COLOURS.alarm : COLOURS.lit);
  fillBucket(ctx, fr, bucket, BUCKET_HEART, r, COLOURS.heart);
  // The "z" glyphs only when their rectangle was cleared (never drawn twice over the canvas).
  if (plan.z === true && fr.mood === "sleep" && !fr.alarm && !fr.reduced) {
    const W = fr.W;
    const H = fr.H;
    const zs = Array.isArray(fr.zs) ? fr.zs : [];
    for (let k = 0; k < zs.length && k < 6; k++) {
      const a = zs[k];
      if (!(a >= 0 && a < 1)) continue;
      const size = H * 0.18 * (0.7 + a * 0.7);
      const alpha = Math.min(1, a * 6) * (1 - a) * 0.9;
      glyphZ(ctx, W * (0.78 + a * 0.08), H * (0.66 - a * 0.45), size, Math.min(2 * r, 0.42 * (size / 5)), alpha, COLOURS.lit);
    }
  }
}

function fillHalo(ctx, fr, bucket, radius, style) {
  const xs = fr.xs;
  const ys = fr.ys;
  ctx.beginPath();
  for (let i = 0; i < fr.count; i++) {
    if (bucket[i] !== BUCKET_LIT && bucket[i] !== BUCKET_HEART) continue;
    ctx.moveTo(xs[i] + radius, ys[i]);
    ctx.arc(xs[i], ys[i], radius, 0, TAU);
  }
  ctx.fillStyle = style;
  ctx.fill();
}
