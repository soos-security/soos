// Painter of the stage modes of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 2.3, 3.4 and 9.5): the full arc painter
// `paintStage`, and the paint discipline of revision 4 (R1-R7, LEY58) learnt from PR A's failed
// E-LEY3: `planStage` returns null when nothing visible changed, else pixel-aligned dirty boxes
// (a full paint only after a geometry switch, a lost canvas or a look change);
// `paintStagePartial` repaints only those boxes, blitting cached sprites of the rigid walker
// with drawImage, and clears every keep-out rectangle part a box touches last.
//
// Context2D subset: PR A's whitelist (beginPath, closePath, moveTo, lineTo, arc, arcTo, fill,
// stroke, fillRect, clearRect, save, restore, setTransform, fillStyle, strokeStyle, lineWidth,
// globalAlpha) plus drawImage, getImageData and createImageData in the partial path only. No
// text and no path objects.
//
// Exactness (R7): the walker is drawn at whole surface pixels and quarter turns
// (setTransform with entries 0 and +-1), so a sprite captured from the canvas and blitted at
// another whole-pixel pose under a quarter turn lands on the same pixel centres as the arcs.

import { COLOURS } from "./constants.mjs";
import { insideShape } from "./shape.mjs";
import { walkerColours } from "./walker.mjs";

const TAU = Math.PI * 2;
const SHACKLE_HALO = "rgba(255,255,255,0.12)";
// cos and sin of the quarter turns 0-3.
const QC = [1, 0, -1, 0];
const QS = [0, 1, 0, -1];
const MAX_SPRITES = 6;
const MAX_DOTS = 8192;
/// Calm states hold changes of at most COALESCE_DOTS dots for up to COALESCE_MS, and paint at
/// least CALM_PAINT_MS apart (R3, as PR A's band).
export const COALESCE_DOTS = 8;
export const COALESCE_MS = 500;
export const CALM_PAINT_MS = 100;
/// A morphing silhouette repaints at most every MORPH_PAINT_MS (R6, 15 fps), and a walker on
/// the floor outside the calm states (walking, landing, reactions) at most every
/// ACTIVE_PAINT_MS: owner ruling of 2026-12-16, a smooth walk over the 5 % budget: the floor
/// states paint at the 30 fps step rate like the airborne ones (the gate only absorbs timer
/// jitter); the calm states stay coalesced.
export const MORPH_PAINT_MS = 66;
export const ACTIVE_PAINT_MS = 30;

// The Canvas origin in surface px (spec section 2.3: the QML translates by -rect.x, -rect.y).
// Set at the start of each paint call; 0 when the caller passes none (the Node tests paint a
// whole-surface raster).
let OX = 0;
let OY = 0;

function setOrigin(ox, oy) {
  OX = typeof ox === "number" && Number.isFinite(ox) ? ox : 0;
  OY = typeof oy === "number" && Number.isFinite(oy) ? oy : 0;
}

/// The identity of surface coordinates on this Canvas.
function setBase(ctx) {
  ctx.setTransform(1, 0, 0, 1, -OX, -OY);
}

function setPose(ctx, v) {
  ctx.setTransform(QC[v.rq], QS[v.rq], -QS[v.rq], QC[v.rq], v.ox - OX, v.oy - OY);
}

/// getImageData ignores the transform and reads the Canvas image in device pixels (Qt scales
/// the image by the screen's device pixel ratio: at 1.6 a logical box read as is returns only
/// its top-left 1/1.6, and every blit of that sprite showed a cut padlock). `px` is one device
/// pixel in surface px; the read covers the box grown to whole device pixels, and the returned
/// `cap` is that grown box in surface px, which blit draws the data into.
function capture(ctx, c, px) {
  const d = 1 / validPixel(px);
  const x0 = Math.floor((c.x0 - OX) * d + 1e-6);
  const y0 = Math.floor((c.y0 - OY) * d + 1e-6);
  const x1 = Math.ceil((c.x0 - OX + c.w) * d - 1e-6);
  const y1 = Math.ceil((c.y0 - OY + c.h) * d - 1e-6);
  const w = Math.max(1, x1 - x0);
  const h = Math.max(1, y1 - y0);
  return { img: ctx.getImageData(x0, y0, w, h), cap: { x0: OX + x0 / d, y0: OY + y0 / d, w: w / d, h: h / d, d } };
}

function bodyPath(ctx, S) {
  const top = S.y0;
  const bot = S.y0 + S.h;
  ctx.beginPath();
  ctx.moveTo(0, top);
  ctx.arcTo(S.wt / 2, top, S.wb / 2, bot, S.rt);
  ctx.arcTo(S.wb / 2, bot, -S.wb / 2, bot, S.rb);
  ctx.arcTo(-S.wb / 2, bot, -S.wt / 2, top, S.rb);
  ctx.arcTo(-S.wt / 2, top, 0, top, S.rt);
  ctx.closePath();
}

/// The dots of `v` whose class is `want` (0 dim, 1 lit) and, when `box` is given, whose centre
/// is inside it (local px), as one path of discs of radius `r`.
function dotPath(ctx, v, want, r, box) {
  ctx.beginPath();
  for (let i = 0; i < v.n; i++) {
    // bound: v.n <= 8192
    if (v.cls[i] !== want) continue;
    const x = v.xs[i];
    const y = v.ys[i];
    if (box !== null && (x < box.x0 || x > box.x1 || y < box.y0 || y > box.y1)) continue;
    ctx.moveTo(x + r, y);
    ctx.arc(x, y, r, 0, TAU);
  }
}

/// The shackle as a solid tube (a morphing silhouette: no dots).
function shacklePath(ctx, v) {
  const sh = v.sh;
  const top = v.shape.y0;
  const ro = sh.Rr + sh.th / 2;
  const ri = Math.max(0.5, sh.Rr - sh.th / 2);
  ctx.beginPath();
  ctx.moveTo(-ro, top);
  ctx.lineTo(-ro, sh.archY);
  for (let k = 1; k <= 12; k++) {
    // bound: 12 segments
    const a = Math.PI - (Math.PI * k) / 12;
    ctx.lineTo(Math.cos(a) * ro, sh.archY - Math.sin(a) * ro);
  }
  ctx.lineTo(ro, top);
  ctx.lineTo(ri, top);
  ctx.lineTo(ri, sh.archY);
  for (let k = 1; k <= 12; k++) {
    // bound: 12 segments
    const a = (Math.PI * k) / 12;
    ctx.lineTo(Math.cos(a) * ri, sh.archY - Math.sin(a) * ri);
  }
  ctx.lineTo(-ri, top);
  ctx.closePath();
}

/// Draws the walker `v` with arcs (both the full and the partial path use this).
function drawWalker(ctx, v, alarm) {
  const col = walkerColours(alarm);
  setPose(ctx, v);
  bodyPath(ctx, v.shape);
  ctx.fillStyle = col.body;
  ctx.fill();
  ctx.strokeStyle = col.outline;
  ctx.lineWidth = 1;
  ctx.stroke();
  const r = v.dr;
  if (v.dotted) {
    dotPath(ctx, v, 0, r, null);
    ctx.fillStyle = col.dim;
    ctx.fill();
    dotPath(ctx, v, 1, r * 1.9, null);
    ctx.fillStyle = col.halo;
    ctx.fill();
    dotPath(ctx, v, 1, r, null);
    ctx.fillStyle = col.lit;
    ctx.fill();
    if (v.sn > 0) {
      ctx.beginPath();
      for (let i = 0; i < v.sn; i++) {
        // bound: v.sn <= 2048
        ctx.moveTo(v.sxs[i] + r * 1.9, v.sys[i]);
        ctx.arc(v.sxs[i], v.sys[i], r * 1.9, 0, TAU);
      }
      ctx.fillStyle = SHACKLE_HALO;
      ctx.fill();
      ctx.beginPath();
      for (let i = 0; i < v.sn; i++) {
        // bound: v.sn <= 2048
        ctx.moveTo(v.sxs[i] + r, v.sys[i]);
        ctx.arc(v.sxs[i], v.sys[i], r, 0, TAU);
      }
      ctx.fillStyle = COLOURS.lit;
      ctx.fill();
    }
  } else {
    // A morphing silhouette: the lit eyes without halos and the solid shackle.
    dotPath(ctx, v, 1, r, null);
    ctx.fillStyle = col.lit;
    ctx.fill();
    if (v.sh.visible) {
      shacklePath(ctx, v);
      ctx.fillStyle = COLOURS.lit;
      ctx.fill();
    }
  }
  setBase(ctx);
}

/// Paints a whole stage frame on the whole-surface Canvas: clears it, draws the walker with
/// arcs, then clears every keep-out rectangle (section 3.4). Never blits. `ox`, `oy`: the
/// Canvas origin in surface px (optional, 0).
export function paintStage(ctx, fr, ox, oy) {
  if (fr === null || typeof fr !== "object") return;
  setOrigin(ox, oy);
  setBase(ctx);
  ctx.globalAlpha = 1;
  ctx.clearRect(0, 0, fr.W, fr.H);
  if (fr.walker !== null && typeof fr.walker === "object") drawWalker(ctx, fr.walker, fr.alarm === true);
  const ko = Array.isArray(fr.keepOut) ? fr.keepOut : [];
  for (let k = 0; k < ko.length && k < 4; k++) ctx.clearRect(ko[k].x, ko[k].y, ko[k].w, ko[k].h); // bound: 4
}

// ---------------------------------------------------------------------------------------------
// Paint discipline (section 9.5).
// ---------------------------------------------------------------------------------------------

/// A fresh canvas state: the next plan is a full paint.
export function createStagePaintState() {
  return {
    painted: false,
    moved: false,
    lookKey: "",
    keepOutKey: "",
    ox: 0,
    oy: 0,
    rq: 0,
    formKey: "",
    eyeKey: "",
    spriteKey: "",
    dotted: false,
    box: null,
    cap: null,
    clean: false,
    cls: new Uint8Array(MAX_DOTS),
    n: 0,
    at: -Infinity,
    px: 1,
    sprites: [],
    uses: 0,
  };
}

function validPixel(p) {
  return typeof p === "number" && Number.isFinite(p) && p > 0 && p <= 1 ? p : 1;
}

/// `b` ({x, y, w, h}) grown outwards to the `px` grid and clamped to the surface.
function alignBox(b, px, W, H) {
  const maxX = Math.floor(W / px + 1e-9) * px;
  const maxY = Math.floor(H / px + 1e-9) * px;
  const x0 = Math.max(0, Math.floor(b.x / px) * px);
  const y0 = Math.max(0, Math.floor(b.y / px) * px);
  const x1 = Math.min(maxX, Math.ceil((b.x + b.w) / px) * px);
  const y1 = Math.min(maxY, Math.ceil((b.y + b.h) / px) * px);
  return { x0, y0, x1: Math.max(x0 + px, x1), y1: Math.max(y0 + px, y1) };
}

function meets(a, b) {
  return a.x0 < b.x1 && a.x1 > b.x0 && a.y0 < b.y1 && a.y1 > b.y0;
}

function touchesKeepOut(b, keepOut) {
  for (let k = 0; k < keepOut.length && k < 4; k++) {
    // bound: 4 rectangles
    const r = keepOut[k];
    if (b.x0 < r.x + r.w && b.x1 > r.x && b.y0 < r.y + r.h && b.y1 > r.y) return true;
  }
  return false;
}

/// The drawn box of a walker grown by the halo of its lit dots (1.9 dot radii around a dot
/// centre) plus one pixel of antialiasing: a clear or capture that stopped at the exact box left
/// faint lines of old halos and edges on the host.
function edgeBox(v) {
  const e = 1 + (typeof v.dr === "number" && Number.isFinite(v.dr) && v.dr > 0 ? 1.9 * v.dr : 0);
  return { x: v.bbox.x - e, y: v.bbox.y - e, w: v.bbox.w + 2 * e, h: v.bbox.h + 2 * e };
}

/// The whole-pixel capture box of a walker (its drawn box and edge, clamped to the surface).
function captureBox(v, W, H) {
  const b = edgeBox(v);
  const x0 = Math.max(0, Math.floor(b.x));
  const y0 = Math.max(0, Math.floor(b.y));
  const x1 = Math.min(Math.floor(W), Math.ceil(b.x + b.w));
  const y1 = Math.min(Math.floor(H), Math.ceil(b.y + b.h));
  return { x0, y0, w: Math.max(1, x1 - x0), h: Math.max(1, y1 - y0) };
}

function changedDots(st, v) {
  if (st.n !== v.n) return -1;
  let n = 0;
  for (let i = 0; i < v.n; i++) if (st.cls[i] !== v.cls[i]) n++; // bound: v.n <= 8192
  return n;
}

/// Dirty boxes around the changed eye dots of a static, upright, dotted walker (world px on
/// the `px` grid), grown until no drawn dot crosses an edge and kept inside the body; null when
/// none fits (the caller repaints the walker).
function eyeBoxes(st, v, px) {
  const out = [];
  const ext = 1.9 * v.dr;
  for (let side = 0; side < 2; side++) {
    // bound: two eyes
    let x0 = Infinity;
    let x1 = -Infinity;
    let y0 = Infinity;
    let y1 = -Infinity;
    for (let i = 0; i < v.n; i++) {
      // bound: v.n <= 8192
      if (st.cls[i] === v.cls[i] || (v.xs[i] < 0) !== (side === 0)) continue;
      x0 = Math.min(x0, v.xs[i] - ext);
      x1 = Math.max(x1, v.xs[i] + ext);
      y0 = Math.min(y0, v.ys[i] - ext);
      y1 = Math.max(y1, v.ys[i] + ext);
    }
    if (!(x1 > x0)) continue;
    let done = false;
    for (let pass = 0; pass < 8 && !done; pass++) {
      // bound: 8 growth passes
      x0 = Math.floor((x0 + v.ox) / px) * px - v.ox;
      y0 = Math.floor((y0 + v.oy) / px) * px - v.oy;
      x1 = Math.ceil((x1 + v.ox) / px) * px - v.ox;
      y1 = Math.ceil((y1 + v.oy) / px) * px - v.oy;
      done = true;
      for (let i = 0; i < v.n; i++) {
        // bound: v.n <= 8192
        const e = st.cls[i] === 1 || v.cls[i] === 1 ? ext : v.dr;
        const x = v.xs[i];
        const y = v.ys[i];
        if (x + e <= x0 || x - e >= x1 || y + e <= y0 || y - e >= y1) continue;
        if (x - e >= x0 && x + e <= x1 && y - e >= y0 && y + e <= y1) continue;
        x0 = Math.min(x0, x - e);
        x1 = Math.max(x1, x + e);
        y0 = Math.min(y0, y - e);
        y1 = Math.max(y1, y + e);
        done = false;
      }
    }
    if (!done) return null;
    for (let i = 0; i < v.sn; i++) {
      // bound: v.sn <= 2048
      const x = v.sxs[i];
      const y = v.sys[i];
      if (!(x + ext <= x0 || x - ext >= x1 || y + ext <= y0 || y - ext >= y1)) return null;
    }
    // Inside the body, one pixel clear of its outline.
    if (
      !insideShape(x0 - 1, y0 - 1, v.shape) ||
      !insideShape(x1 + 1, y0 - 1, v.shape) ||
      !insideShape(x0 - 1, y1 + 1, v.shape) ||
      !insideShape(x1 + 1, y1 + 1, v.shape)
    ) {
      return null;
    }
    out.push({ x0: x0 + v.ox, y0: y0 + v.oy, x1: x1 + v.ox, y1: y1 + v.oy });
  }
  if (out.length === 2 && meets(out[0], out[1])) {
    const a = out[0];
    const b = out[1];
    out.length = 1;
    out[0] = { x0: Math.min(a.x0, b.x0), y0: Math.min(a.y0, b.y0), x1: Math.max(a.x1, b.x1), y1: Math.max(a.y1, b.y1) };
  }
  return out.length > 0 ? out : null;
}

/// What to paint for `fr` at `nowMs` (section 9.5): null when nothing visible changed (R1, and
/// R3/R6 hold-backs), `{ full: true }` for paintStage, else `{ full: false, boxes }` for
/// paintStagePartial. `pixel`: one device pixel in surface px; box edges sit on that grid.
export function planStage(stage, fr, nowMs, pixel) {
  if (stage === null || typeof stage !== "object" || stage.paint === null || typeof stage.paint !== "object") return { full: true };
  if (fr === null || typeof fr !== "object") return null;
  const st = stage.paint;
  const px = validPixel(pixel);
  st.px = px;
  if (!st.painted || st.lookKey !== fr.lookKey) return { full: true };
  const v = fr.walker;
  // The Canvas followed the companion: its old pixels moved with it. Repaint the whole new Canvas
  // rectangle (and the last walker box, for a whole-surface raster), never held back.
  const cr = fr.canvas;
  if (st.moved && cr !== null && typeof cr === "object" && v !== null && typeof v === "object") {
    const nb = alignBox({ x: cr.x, y: cr.y, w: cr.w, h: cr.h }, px, fr.W, fr.H);
    const boxes = st.box !== null && !meets(st.box, nb) ? [st.box, nb] : [st.box === null ? nb : { x0: Math.min(st.box.x0, nb.x0), y0: Math.min(st.box.y0, nb.y0), x1: Math.max(st.box.x1, nb.x1), y1: Math.max(st.box.y1, nb.y1) }];
    return { full: false, boxes, kind: "walker", st, moved: true };
  }
  if (v === null || typeof v !== "object") {
    if (st.box === null) return null;
    return { full: false, boxes: [st.box], kind: "clear", st };
  }
  const pos = v.ox !== st.ox || v.oy !== st.oy || v.rq !== st.rq;
  const form = v.formKey !== st.formKey;
  const eyes = v.eyeKey !== st.eyeKey;
  const ko = fr.keepOutKey !== st.keepOutKey;
  if (!pos && !form && !eyes && !ko) return null;
  const now = typeof nowMs === "number" && Number.isFinite(nowMs) ? nowMs : st.at;
  const since = now - st.at;
  if (!v.dotted && since < MORPH_PAINT_MS) return null;
  if (fr.pace === "active" && since < ACTIVE_PAINT_MS) return null;
  const eyesOnly = eyes && !pos && !form && !ko && v.dotted && st.dotted;
  const changed = eyesOnly ? changedDots(st, v) : -1;
  if (eyesOnly && changed === 0) {
    // The canvas already shows these eyes.
    st.eyeKey = v.eyeKey;
    st.spriteKey = v.spriteKey;
    return null;
  }
  if (fr.calm === true) {
    if (since < CALM_PAINT_MS) return null;
    if (eyesOnly && changed >= 0 && changed <= COALESCE_DOTS && since < COALESCE_MS) return null;
  }
  if (eyesOnly && changed > 0 && v.rq === 0 && st.rq === 0) {
    const boxes = eyeBoxes(st, v, px);
    if (boxes !== null) return { full: false, boxes, kind: "eyes", st };
  }
  const nb = alignBox(edgeBox(v), px, fr.W, fr.H);
  let boxes;
  if (st.box === null) boxes = [nb];
  else if (meets(st.box, nb)) {
    boxes = [{ x0: Math.min(st.box.x0, nb.x0), y0: Math.min(st.box.y0, nb.y0), x1: Math.max(st.box.x1, nb.x1), y1: Math.max(st.box.y1, nb.y1) }];
  } else boxes = [st.box, nb];
  return { full: false, boxes, kind: "walker", st };
}

function findSprite(st, key) {
  for (let i = 0; i < st.sprites.length; i++) {
    // bound: MAX_SPRITES
    if (st.sprites[i].key === key) {
      st.uses = Math.min(st.uses + 1, Number.MAX_SAFE_INTEGER);
      st.sprites[i].used = st.uses;
      return st.sprites[i];
    }
  }
  return null;
}

function putSprite(st, key, got, ox, oy, rq) {
  if (got === null || typeof got !== "object" || got.img === null || typeof got.img !== "object") return null;
  const img = got.img;
  const cap = got.cap;
  st.uses = Math.min(st.uses + 1, Number.MAX_SAFE_INTEGER);
  const entry = { key, img, cap, ox, oy, rq, used: st.uses };
  if (st.sprites.length < MAX_SPRITES) st.sprites.push(entry);
  else {
    let old = 0;
    for (let i = 1; i < st.sprites.length; i++) if (st.sprites[i].used < st.sprites[old].used) old = i; // bound: MAX_SPRITES
    st.sprites[old] = entry;
  }
  return entry;
}

/// Blits sprite `e` at the pose of `v`: the quarter turn from the capture pose and the
/// whole-pixel translation keep every pixel centre on a sprite pixel centre.
function blit(ctx, e, v) {
  const d = (((v.rq - e.rq) % 4) + 4) % 4;
  const c = QC[d];
  const s = QS[d];
  const tx = v.ox - (c * e.ox - s * e.oy) - OX;
  const ty = v.oy - (s * e.ox + c * e.oy) - OY;
  // The data is in device pixels: scale the pose by 1 / ratio and draw it at its natural size,
  // so each sprite pixel lands on one device pixel (a logical destination box made Qt shrink the
  // data and blow it up again, which blurred every dot into a ring).
  const k = 1 / (typeof e.cap.d === "number" && e.cap.d > 0 ? e.cap.d : 1);
  ctx.setTransform(c * k, s * k, -s * k, c * k, tx + c * e.cap.x0 - s * e.cap.y0, ty + s * e.cap.x0 + c * e.cap.y0);
  ctx.drawImage(e.img, 0, 0, e.img.width, e.img.height);
  setBase(ctx);
}

/// Repaints the eye boxes of a static walker: body colour, then its dots inside the boxes.
function paintEyes(ctx, v, boxes, alarm) {
  const col = walkerColours(alarm);
  for (let k = 0; k < boxes.length; k++) {
    // bound: at most 2 boxes
    const b = boxes[k];
    ctx.clearRect(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0);
    ctx.fillStyle = col.body;
    ctx.fillRect(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0);
  }
  const r = v.dr;
  setPose(ctx, v);
  for (let k = 0; k < boxes.length; k++) {
    // bound: at most 2 boxes
    const b = boxes[k];
    const lb = { x0: b.x0 - v.ox, y0: b.y0 - v.oy, x1: b.x1 - v.ox, y1: b.y1 - v.oy };
    dotPath(ctx, v, 0, r, lb);
    ctx.fillStyle = col.dim;
    ctx.fill();
    dotPath(ctx, v, 1, r * 1.9, lb);
    ctx.fillStyle = col.halo;
    ctx.fill();
    dotPath(ctx, v, 1, r, lb);
    ctx.fillStyle = col.lit;
    ctx.fill();
  }
  setBase(ctx);
}

/// Repaints only `plan.boxes` (see planStage): sprites of the rigid walker are blitted with
/// drawImage (R4) and captured with getImageData; every keep-out rectangle part a box touches is
/// cleared last.
export function paintStagePartial(ctx, fr, plan, ox, oy) {
  if (fr === null || typeof fr !== "object" || plan === null || typeof plan !== "object" || plan.full === true) return;
  const boxes = Array.isArray(plan.boxes) ? plan.boxes : [];
  const st = plan.st !== null && typeof plan.st === "object" ? plan.st : null;
  const v = fr.walker;
  const alarm = fr.alarm === true;
  setOrigin(ox, oy);
  setBase(ctx);
  ctx.globalAlpha = 1;
  if (plan.kind === "eyes" && v !== null && typeof v === "object") {
    paintEyes(ctx, v, boxes, alarm);
    if (st !== null && v.dotted && findSprite(st, v.spriteKey) === null) {
      const cap = captureBox(v, fr.W, fr.H);
      const b = { x0: cap.x0, y0: cap.y0, x1: cap.x0 + cap.w, y1: cap.y0 + cap.h };
      if (!touchesKeepOut(b, fr.keepOut)) putSprite(st, v.spriteKey, capture(ctx, cap, st.px), v.ox, v.oy, v.rq);
    }
  } else {
    let entry = null;
    if (st !== null && v !== null && typeof v === "object" && v.dotted) {
      entry = findSprite(st, v.spriteKey);
      // The canvas still shows this very sprite at the last pose: capture it before clearing.
      // Never after the Canvas moved: its old pixels moved with it, so that box now holds a
      // shifted mix (the owner saw four eyes and a cut shackle cached as a sprite).
      if (entry === null && plan.moved !== true && st.dotted && st.clean && st.cap !== null && st.spriteKey === v.spriteKey) {
        const c = st.cap;
        entry = putSprite(st, v.spriteKey, capture(ctx, c, st.px), st.ox, st.oy, st.rq);
      }
    }
    for (let k = 0; k < boxes.length; k++) {
      // bound: at most 2 boxes
      const b = boxes[k];
      ctx.clearRect(b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0);
    }
    if (v !== null && typeof v === "object") {
      if (entry !== null) blit(ctx, entry, v);
      else {
        drawWalker(ctx, v, alarm);
        if (st !== null && v.dotted) {
          const cap = captureBox(v, fr.W, fr.H);
          putSprite(st, v.spriteKey, capture(ctx, cap, st.px), v.ox, v.oy, v.rq);
        }
      }
    }
  }
  // Keep-out: the parts of the rectangles a box touches are cleared after every draw.
  const ko = Array.isArray(fr.keepOut) ? fr.keepOut : [];
  for (let k = 0; k < boxes.length; k++) {
    // bound: at most 2 boxes
    const b = boxes[k];
    for (let j = 0; j < ko.length && j < 4; j++) {
      // bound: 4 rectangles
      const r = ko[j];
      const x0 = Math.max(b.x0, r.x);
      const y0 = Math.max(b.y0, r.y);
      const x1 = Math.min(b.x1, r.x + r.w);
      const y1 = Math.min(b.y1, r.y + r.h);
      if (x1 > x0 && y1 > y0) ctx.clearRect(x0, y0, x1 - x0, y1 - y0);
    }
  }
}

/// Records that `fr` is now on the canvas (call after a successful paint at `nowMs`).
export function stageDone(stage, fr, nowMs) {
  if (stage === null || typeof stage !== "object" || stage.paint === null || typeof stage.paint !== "object") return;
  if (fr === null || typeof fr !== "object") return;
  const st = stage.paint;
  st.painted = true;
  st.moved = false;
  st.lookKey = fr.lookKey;
  st.keepOutKey = fr.keepOutKey;
  st.at = typeof nowMs === "number" && Number.isFinite(nowMs) ? nowMs : st.at;
  const v = fr.walker;
  if (v === null || typeof v !== "object") {
    st.box = null;
    st.cap = null;
    st.clean = false;
    return;
  }
  st.ox = v.ox;
  st.oy = v.oy;
  st.rq = v.rq;
  st.formKey = v.formKey;
  st.eyeKey = v.eyeKey;
  st.spriteKey = v.spriteKey;
  st.dotted = v.dotted;
  st.box = alignBox(edgeBox(v), st.px, fr.W, fr.H);
  st.cap = captureBox(v, fr.W, fr.H);
  st.clean = !touchesKeepOut({ x0: st.cap.x0, y0: st.cap.y0, x1: st.cap.x0 + st.cap.w, y1: st.cap.y0 + st.cap.h }, Array.isArray(fr.keepOut) ? fr.keepOut : []);
  const n = Math.min(v.n, MAX_DOTS);
  for (let i = 0; i < n; i++) st.cls[i] = v.cls[i]; // bound: 8192
  st.n = n;
}

/// The canvas lost its content (QML repaintAll: resized, hidden, a new context): the next plan
/// is a full paint. Cached sprites stay valid (they are not canvas content).
export function invalidateStagePaint(stage) {
  if (stage === null || typeof stage !== "object" || stage.paint === null || typeof stage.paint !== "object") return;
  stage.paint.painted = false;
}
