// Shared helpers of the LEY58 paint-discipline tests of the lock-screen mascot (GitHub #840,
// spec AI/architect_spec_lock_eyes_mascot.md revision 4, section 9.5; auditor constraints
// 23 and 27-31). Not a test file (no `.test.mjs` suffix).
//
// API contract added by the paint discipline (`core/stagepaint.mjs`, re-exported by index.mjs):
//
//   planStage(stage, frame, nowMs, pixel) -> null | { full: true } | { full: false, boxes }
//       null: nothing visible changed since the last stageDone (no paint, no requestPaint).
//       full: paint with paintStage (first plan after a geometry switch, after
//           invalidateStagePaint, or after a look change such as the alarm colour).
//       boxes: [{ x0, y0, x1, y1 }] in surface px, at most 8, on the `pixel` grid (`pixel` is
//           one device pixel in surface units, 1 / device pixel ratio), not overlapping.
//   paintStagePartial(ctx, frame, plan) repaints only plan.boxes; it may use PR A's Context2D
//       whitelist plus drawImage, getImageData and createImageData (sprites, R4); it ends with
//       a clearRect of every keep-out rectangle part that a box touches.
//   stageDone(stage, frame, nowMs) records that `frame` is now on the canvas.
//   invalidateStagePaint(stage): the canvas lost its content (QML repaintAll); next plan full.
//   createStagePaintState() -> a fresh canvas state (internal to the stage).
//
// `rgbaRaster` emulates the stage Canvas (Canvas.Image) at one device pixel per surface pixel
// with an alpha channel (premultiplied floats), so sprites captured with getImageData and
// blitted with drawImage composite like on the real canvas. `stageRecordingContext` records
// calls and throws on any member outside the stage painter subset.

import { parseColor } from "./flash_metric.mjs";
import { CTX_METHODS, CTX_PROPS } from "./helpers.mjs";

export const SPRITE_METHODS = Object.freeze(["drawImage", "getImageData", "createImageData"]);

function imageData(w, h) {
  const width = Math.max(1, Math.min(4096, Math.floor(w)));
  const height = Math.max(1, Math.min(4096, Math.floor(h)));
  return { width, height, data: new Uint8ClampedArray(width * height * 4) };
}

/// A recording Context2D for the stage painters: PR A's whitelist plus the sprite methods.
/// `sink` receives [name, args] and ["set:" + prop, value].
export function stageRecordingContext(sink = []) {
  const state = { fillStyle: "#000000", strokeStyle: "#000000", lineWidth: 1, globalAlpha: 1 };
  const allowed = CTX_METHODS.concat(SPRITE_METHODS);
  return new Proxy(
    {},
    {
      get(_, key) {
        if (typeof key === "symbol") return undefined;
        if (allowed.includes(key)) {
          return (...args) => {
            sink.push([key, args]);
            if (key === "getImageData") return imageData(args[2], args[3]);
            if (key === "createImageData") {
              const a = args[0];
              return a !== null && typeof a === "object" ? imageData(a.width, a.height) : imageData(args[0], args[1]);
            }
            return undefined;
          };
        }
        if (CTX_PROPS.includes(key)) return state[key];
        throw new Error(`the stage painter used Context2D.${String(key)} (not whitelisted)`);
      },
      set(_, key, value) {
        if (typeof key === "string" && CTX_PROPS.includes(key)) {
          state[key] = value;
          sink.push(["set:" + key, value]);
          return true;
        }
        throw new Error(`the stage painter set Context2D.${String(key)} (not whitelisted)`);
      },
      has(_, key) {
        return allowed.includes(key) || CTX_PROPS.includes(key);
      },
    },
  );
}

/// A W x H RGBA canvas (premultiplied floats, transparent at start). Full-circle arcs are
/// discs, other paths even-odd polygons (partial arcs sampled, arcTo through its corner), all
/// sampled at pixel centres; drawImage maps every destination pixel centre back through the
/// inverse transform (nearest source pixel). getImageData ignores the transform (device
/// pixels), as the HTML and Qt canvases do.
export function rgbaRaster(W, H) {
  const px = new Float32Array(W * H * 4);
  let state = { fill: [0, 0, 0, 1], alpha: 1, t: [1, 0, 0, 1, 0, 0] };
  const stack = [];
  let polys = [];
  let cur = null;
  let discs = [];
  const pt = (x, y) => {
    const [a, b, c, d, e, f] = state.t;
    return [a * x + c * y + e, b * x + d * y + f];
  };
  const over = (i, r, g, b, a) => {
    const k = i * 4;
    const keep = 1 - a;
    px[k] = r * a + px[k] * keep;
    px[k + 1] = g * a + px[k + 1] * keep;
    px[k + 2] = b * a + px[k + 2] * keep;
    px[k + 3] = a + px[k + 3] * keep;
  };
  const box = (x, y, w, h) => {
    const ps = [pt(x, y), pt(x + w, y), pt(x, y + h), pt(x + w, y + h)];
    const xs = ps.map((p) => p[0]);
    const ys = ps.map((p) => p[1]);
    return [
      Math.max(0, Math.round(Math.min(...xs))),
      Math.min(W, Math.round(Math.max(...xs))),
      Math.max(0, Math.round(Math.min(...ys))),
      Math.min(H, Math.round(Math.max(...ys))),
    ];
  };
  const ctx = {
    W,
    H,
    px,
    reset() {
      px.fill(0);
    },
    beginPath() {
      polys = [];
      cur = null;
      discs = [];
    },
    closePath() {
      cur = null;
    },
    moveTo(x, y) {
      cur = [pt(x, y)];
      polys.push(cur);
    },
    lineTo(x, y) {
      if (cur === null) {
        cur = [];
        polys.push(cur);
      }
      cur.push(pt(x, y));
    },
    arcTo(x1, y1) {
      ctx.lineTo(x1, y1);
    },
    arc(x, y, r, a0, a1, ccw) {
      if (Math.abs(a1 - a0) >= Math.PI * 2 - 1e-6) {
        const [a, b, c, d] = state.t;
        const [cx, cy] = pt(x, y);
        discs.push([cx, cy, Math.abs(r) * Math.sqrt(Math.abs(a * d - b * c))]);
        cur = null;
        return;
      }
      let span = a1 - a0;
      if (ccw && span > 0) span -= Math.PI * 2;
      if (!ccw && span < 0) span += Math.PI * 2;
      for (let i = 0; i <= 8; i++) {
        const a = a0 + (span * i) / 8;
        ctx.lineTo(x + r * Math.cos(a), y + r * Math.sin(a));
      }
    },
    fill() {
      const [r, g, b, ca] = state.fill;
      const a = ca * state.alpha;
      if (a <= 0) return;
      const edges = [];
      let y0 = H;
      let y1 = 0;
      for (const p of polys) {
        if (p.length < 3) continue;
        for (let i = 0; i < p.length; i++) {
          const u = p[i];
          const v = p[(i + 1) % p.length];
          if (u[1] === v[1]) continue;
          edges.push([u[0], u[1], v[0], v[1]]);
          y0 = Math.min(y0, u[1], v[1]);
          y1 = Math.max(y1, u[1], v[1]);
        }
      }
      if (edges.length > 0) {
        for (let y = Math.max(0, Math.floor(y0)); y <= Math.min(H - 1, Math.ceil(y1)); y++) {
          const sy = y + 0.5;
          const xs = [];
          for (const [ax, ay, bx, by] of edges) {
            if ((ay <= sy && by > sy) || (by <= sy && ay > sy)) xs.push(ax + ((sy - ay) * (bx - ax)) / (by - ay));
          }
          xs.sort((p, q) => p - q);
          for (let i = 0; i + 1 < xs.length; i += 2) {
            for (let x = Math.max(0, Math.ceil(xs[i] - 0.5)); x <= Math.min(W - 1, Math.floor(xs[i + 1] - 0.5)); x++) over(y * W + x, r, g, b, a);
          }
        }
      }
      for (const [cx, cy, rad] of discs) {
        if (!(Number.isFinite(cx) && Number.isFinite(cy) && Number.isFinite(rad))) continue;
        const r2 = rad * rad;
        for (let y = Math.max(0, Math.floor(cy - rad)); y <= Math.min(H - 1, Math.ceil(cy + rad)); y++) {
          const dy = y + 0.5 - cy;
          for (let x = Math.max(0, Math.floor(cx - rad)); x <= Math.min(W - 1, Math.ceil(cx + rad)); x++) {
            const dx = x + 0.5 - cx;
            if (dx * dx + dy * dy <= r2) over(y * W + x, r, g, b, a);
          }
        }
      }
    },
    stroke() {},
    fillRect(x, y, w, h) {
      const [r, g, b, ca] = state.fill;
      const a = ca * state.alpha;
      const [xa, xb, ya, yb] = box(x, y, w, h);
      for (let yy = ya; yy < yb; yy++) for (let xx = xa; xx < xb; xx++) over(yy * W + xx, r, g, b, a);
    },
    clearRect(x, y, w, h) {
      const [xa, xb, ya, yb] = box(x, y, w, h);
      for (let yy = ya; yy < yb; yy++) px.fill(0, (yy * W + xa) * 4, (yy * W + xb) * 4);
    },
    save() {
      stack.push({ fill: state.fill, alpha: state.alpha, t: state.t.slice() });
    },
    restore() {
      if (stack.length > 0) state = stack.pop();
    },
    setTransform(a, b, c, d, e, f) {
      state.t = [a, b, c, d, e, f];
    },
    createImageData(w, h) {
      if (w !== null && typeof w === "object") return imageData(w.width, w.height);
      return imageData(w, h);
    },
    getImageData(x, y, w, h) {
      const img = imageData(w, h);
      const x0 = Math.round(x);
      const y0 = Math.round(y);
      for (let j = 0; j < img.height; j++) {
        for (let i = 0; i < img.width; i++) {
          const sx = x0 + i;
          const sy = y0 + j;
          if (sx < 0 || sy < 0 || sx >= W || sy >= H) continue;
          const k = (sy * W + sx) * 4;
          const a = px[k + 3];
          const o = (j * img.width + i) * 4;
          if (a > 0) {
            img.data[o] = (px[k] / a) * 255;
            img.data[o + 1] = (px[k + 1] / a) * 255;
            img.data[o + 2] = (px[k + 2] / a) * 255;
          }
          img.data[o + 3] = a * 255;
        }
      }
      return img;
    },
    drawImage(img, dx, dy, dw, dh) {
      if (img === null || typeof img !== "object" || !(img.data instanceof Uint8ClampedArray)) {
        throw new Error("drawImage of something that is not image data");
      }
      const w = typeof dw === "number" ? dw : img.width;
      const h = typeof dh === "number" ? dh : img.height;
      const [a, b, c, d, e, f] = state.t;
      const det = a * d - b * c;
      if (!(Math.abs(det) > 1e-12) || !(w > 0) || !(h > 0)) return;
      const ps = [pt(dx, dy), pt(dx + w, dy), pt(dx, dy + h), pt(dx + w, dy + h)];
      const xa = Math.max(0, Math.floor(Math.min(...ps.map((p) => p[0]))));
      const xb = Math.min(W - 1, Math.ceil(Math.max(...ps.map((p) => p[0]))));
      const ya = Math.max(0, Math.floor(Math.min(...ps.map((p) => p[1]))));
      const yb = Math.min(H - 1, Math.ceil(Math.max(...ps.map((p) => p[1]))));
      for (let y = ya; y <= yb; y++) {
        for (let x = xa; x <= xb; x++) {
          const X = x + 0.5 - e;
          const Y = y + 0.5 - f;
          const u = (d * X - c * Y) / det;
          const v = (-b * X + a * Y) / det;
          const si = Math.floor(((u - dx) * img.width) / w);
          const sj = Math.floor(((v - dy) * img.height) / h);
          if (si < 0 || sj < 0 || si >= img.width || sj >= img.height) continue;
          const o = (sj * img.width + si) * 4;
          const sa = (img.data[o + 3] / 255) * state.alpha;
          if (sa <= 0) continue;
          over(y * W + x, img.data[o] / 255, img.data[o + 1] / 255, img.data[o + 2] / 255, sa);
        }
      }
    },
    set fillStyle(v) {
      state.fill = parseColor(v);
    },
    get fillStyle() {
      return "";
    },
    set strokeStyle(v) {
      parseColor(v);
    },
    get strokeStyle() {
      return "";
    },
    lineWidth: 1,
    set globalAlpha(v) {
      state.alpha = Math.min(1, Math.max(0, Number(v)));
    },
    get globalAlpha() {
      return state.alpha;
    },
  };
  return ctx;
}

/// Pixel comparison of two rasters of the same size. Returns the number of pixels whose
/// premultiplied RGBA differs by more than `tol` (0..1) inside and outside `region`
/// ({ x0, y0, x1, y1 } or null), and the region's pixel count.
export function compareRasters(A, B, region, tol = 2 / 255) {
  let inside = 0;
  let outside = 0;
  let area = 0;
  const W = A.W;
  for (let y = 0; y < A.H; y++) {
    for (let x = 0; x < W; x++) {
      const k = (y * W + x) * 4;
      const inR = region !== null && x >= region.x0 && x < region.x1 && y >= region.y0 && y < region.y1;
      if (inR) area++;
      let bad = false;
      for (let c = 0; c < 4; c++) if (Math.abs(A.px[k + c] - B.px[k + c]) > tol) bad = true;
      if (!bad) continue;
      if (inR) inside++;
      else outside++;
    }
  }
  return { inside, outside, area };
}
