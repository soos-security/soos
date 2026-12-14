// The only drawing code of the band (spec sections 5.3, 5.10, 9.2 T-PAINT). It uses only the
// whitelisted Context2D subset (beginPath, closePath, moveTo, lineTo, arc, arcTo, fill, stroke,
// fillRect, clearRect, save, restore, setTransform, fillStyle, strokeStyle, lineWidth,
// globalAlpha): no Path2D, no text, no image. One path per class, so at most 16 fills: module,
// dim, five glow levels, halo, lit, heart, and at most six dotted "z" glyphs while asleep.
// Every dot is drawn once (one arc) and each lit dot gets one halo arc.

import { CLASS, COLOURS } from "./constants.mjs";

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
