// The photosensitivity oracle of T-FLASH (spec section 5.9, WCAG 2.3.1, plan-evaluator report
// finding 1). Owned by the tests, not by the core: the core is checked against it.
//
// - A rasterising fake Context2D renders what `paintBand` draws (full-circle arcs as discs, any
//   other filled path as the module shape, fillRect, clearRect, globalAlpha, save/restore,
//   scale + translate transforms) into an sRGB buffer over the locker's black background.
// - Relative luminance per pixel: sRGB -> linear, L = 0.2126 R + 0.7152 G + 0.0722 B.
// - A transition is a change of at least 0.10 from the running extreme in the current direction
//   where the darker state is below 0.80; a flash is a pair of opposing transitions.
// - WCAG general flash: the 10 degree window (341 x 256 px at a 1024 px wide surface, scaled
//   with the surface width), slid in half-window steps; a window transition needs more than 25 %
//   of the window area transitioning the same way within 100 ms; fail when more than 3 flashes
//   fall in any 1 s.
// - Red flash: the same with only transitions from or to a saturated red (R / (R + G + B) >=
//   0.8); any red flash fails.
// - Band-local rule (evaluator finding 1, binding for PR A because the band covers less than
//   25 % of any window): the band's mean relative luminance shows at most 3 flashes (pairs of
//   opposing transitions of at least 0.10) in any 1 s.

const LIN = new Float32Array(4096);
for (let i = 0; i < 4096; i++) {
  const c = i / 4095;
  LIN[i] = c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function lin(c) {
  const i = Math.round(Math.min(1, Math.max(0, c)) * 4095);
  return LIN[i];
}

export function luminance(r, g, b) {
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

/// Parses `#rrggbb`, `rgb(r, g, b)` and `rgba(r, g, b, a)`; throws on anything else.
export function parseColor(text) {
  const s = String(text).trim().toLowerCase();
  let m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/.exec(s);
  if (m) return [parseInt(m[1], 16) / 255, parseInt(m[2], 16) / 255, parseInt(m[3], 16) / 255, 1];
  m = /^rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*(?:,\s*([\d.]+)\s*)?\)$/.exec(s);
  if (m) return [+m[1] / 255, +m[2] / 255, +m[3] / 255, m[4] === undefined ? 1 : +m[4]];
  throw new Error(`unsupported colour ${text}`);
}

/// A rasterising Context2D for a W x H band. `moduleMask(x, y)` tells which pixels a non-disc
/// filled path covers (the module outline).
export function rasterContext(W, H, moduleMask) {
  const rgb = new Float32Array(W * H * 3);
  const mask = new Uint8Array(W * H);
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) mask[y * W + x] = moduleMask(x + 0.5, y + 0.5) ? 1 : 0;
  let state = { fill: [0, 0, 0, 1], alpha: 1, t: [1, 0, 0, 1, 0, 0] };
  const stack = [];
  let discs = [];
  let polygon = false;
  const blend = (i, c, a) => {
    const k = i * 3;
    rgb[k] = rgb[k] * (1 - a) + c[0] * a;
    rgb[k + 1] = rgb[k + 1] * (1 - a) + c[1] * a;
    rgb[k + 2] = rgb[k + 2] * (1 - a) + c[2] * a;
  };
  const ctx = {
    rgb,
    reset() {
      rgb.fill(0);
    },
    beginPath() {
      discs = [];
      polygon = false;
    },
    closePath() {},
    moveTo() {},
    lineTo() {
      polygon = true;
    },
    arcTo() {
      polygon = true;
    },
    arc(x, y, r, a0, a1) {
      if (Math.abs(a1 - a0) >= Math.PI * 2 - 1e-6) {
        const [a, , , d, e, f] = state.t;
        discs.push([x * a + e, y * d + f, r * Math.abs(a)]);
      } else polygon = true;
    },
    fill() {
      const c = state.fill;
      const a = c[3] * state.alpha;
      if (a <= 0) return;
      if (polygon) for (let i = 0; i < W * H; i++) if (mask[i]) blend(i, c, a);
      for (const [cx, cy, r] of discs) {
        const x0 = Math.max(0, Math.floor(cx - r));
        const x1 = Math.min(W - 1, Math.ceil(cx + r));
        const y0 = Math.max(0, Math.floor(cy - r));
        const y1 = Math.min(H - 1, Math.ceil(cy + r));
        const r2 = r * r;
        for (let y = y0; y <= y1; y++) {
          const dy = y + 0.5 - cy;
          for (let x = x0; x <= x1; x++) {
            const dx = x + 0.5 - cx;
            if (dx * dx + dy * dy <= r2) blend(y * W + x, c, a);
          }
        }
      }
    },
    stroke() {},
    fillRect(x, y, w, h) {
      const c = state.fill;
      const a = c[3] * state.alpha;
      for (let py = Math.max(0, Math.floor(y)); py < Math.min(H, Math.ceil(y + h)); py++)
        for (let px = Math.max(0, Math.floor(x)); px < Math.min(W, Math.ceil(x + w)); px++) blend(py * W + px, c, a);
    },
    clearRect(x, y, w, h) {
      for (let py = Math.max(0, Math.floor(y)); py < Math.min(H, Math.ceil(y + h)); py++)
        for (let px = Math.max(0, Math.floor(x)); px < Math.min(W, Math.ceil(x + w)); px++) {
          const k = (py * W + px) * 3;
          rgb[k] = rgb[k + 1] = rgb[k + 2] = 0;
        }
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

/// Largest number of flashes (pairs of opposing transitions) in any window of `span` frames,
/// given the frame indices of the alternating transitions.
function maxFlashes(events, span) {
  let best = 0;
  let lo = 0;
  for (let hi = 0; hi < events.length; hi++) {
    while (events[hi] - events[lo] >= span) lo++;
    best = Math.max(best, Math.floor((hi - lo + 1) / 2));
  }
  return best;
}

/// The flash meter of one band placed at (x0, y0) on a surfaceW x surfaceH surface, sampled at
/// `fps` frames per second. Pixels outside the band are constant (the locker background).
export function createFlashMeter({ surfaceW, surfaceH, x0, y0, W, H, fps = 60 }) {
  const scale = surfaceW / 1024;
  const ww = Math.round(341 * scale);
  const wh = Math.round(256 * scale);
  const xs = [];
  for (let x = 0; x + ww <= surfaceW; x += Math.max(1, Math.floor(ww / 2))) xs.push(x);
  if (xs[xs.length - 1] !== surfaceW - ww) xs.push(Math.max(0, surfaceW - ww));
  const ys = [];
  for (let y = 0; y + wh <= surfaceH; y += Math.max(1, Math.floor(wh / 2))) ys.push(y);
  if (ys[ys.length - 1] !== surfaceH - wh) ys.push(Math.max(0, surfaceH - wh));
  // Windows that overlap the band, with the band pixels they contain.
  const windows = [];
  for (const wx of xs) {
    for (const wy of ys) {
      const ax = Math.max(wx, x0);
      const bx = Math.min(wx + ww, x0 + W);
      const ay = Math.max(wy, y0);
      const by = Math.min(wy + wh, y0 + H);
      if (ax >= bx || ay >= by) continue;
      windows.push({
        rect: [ax - x0, ay - y0, bx - x0, by - y0],
        lists: [[], [], [], []],
        events: [],
        redEvents: [],
        last: 0,
        redLast: 0,
      });
    }
  }
  const area = ww * wh;
  const threshold = 0.25 * area;
  const n = W * H;
  // Per-pixel hysteresis trackers (running extreme and direction).
  const ref = new Float32Array(n).fill(NaN);
  const dir = new Int8Array(n);
  const prevRed = new Uint8Array(n);
  // Per-pixel events of this frame: bit 0 up, bit 1 down, bit 2 red up, bit 3 red down.
  const ev = new Uint8Array(n);
  const band = { ref: NaN, dir: 0 };
  const bandEvents = [];
  let frame = 0;
  let bandMax = 0;
  const bin = Math.max(1, Math.round(fps / 10));
  const totals = [[], [], [], []];
  const push = (list, v) => {
    list.push(v);
    if (list.length > bin) list.shift();
  };
  const sumOf = (l) => {
    let a = 0;
    for (const v of l) a += v;
    return a;
  };
  const track = (t, v) => {
    // Shared rule of the pixel and band trackers; returns +1, -1 or 0 and updates t.
    if (Number.isNaN(t.ref)) {
      t.ref = v;
      return 0;
    }
    if ((t.dir > 0 && v > t.ref) || (t.dir < 0 && v < t.ref)) {
      t.ref = v;
      return 0;
    }
    const d = v - t.ref;
    const want = t.dir === 0 ? Math.sign(d) : -t.dir;
    if (want !== 0 && d * want >= 0.1 && Math.min(v, t.ref) < 0.8) {
      t.dir = want;
      t.ref = v;
      return want;
    }
    return 0;
  };
  const cell = { ref: 0, dir: 0 };
  return {
    push(rgb) {
      let sum = 0;
      const tot = [0, 0, 0, 0];
      for (let i = 0; i < n; i++) {
        const k = i * 3;
        const r = rgb[k];
        const g = rgb[k + 1];
        const b = rgb[k + 2];
        const L = luminance(r, g, b);
        sum += L;
        const red = r + g + b > 0 && r / (r + g + b) >= 0.8 ? 1 : 0;
        cell.ref = ref[i];
        cell.dir = dir[i];
        const e = track(cell, L);
        ref[i] = cell.ref;
        dir[i] = cell.dir;
        let bits = 0;
        if (e > 0) bits |= 1;
        if (e < 0) bits |= 2;
        if (e !== 0 && (red || prevRed[i])) bits |= e > 0 ? 4 : 8;
        ev[i] = bits;
        if (bits & 1) tot[0]++;
        if (bits & 2) tot[1]++;
        if (bits & 4) tot[2]++;
        if (bits & 8) tot[3]++;
        prevRed[i] = red;
      }
      const mean = sum / n;
      bandMax = Math.max(bandMax, mean);
      if (track(band, mean) !== 0) bandEvents.push(frame);
      for (let k = 0; k < 4; k++) push(totals[k], tot[k]);
      // No window can reach its threshold when the whole band does not.
      const possible = totals.some((l) => sumOf(l) > threshold);
      for (const w of windows) {
        const counts = [0, 0, 0, 0];
        if (possible) {
          const [ax, ay, bx, by] = w.rect;
          for (let y = ay; y < by; y++) {
            for (let x = ax; x < bx; x++) {
              const bits = ev[y * W + x];
              if (bits === 0) continue;
              if (bits & 1) counts[0]++;
              if (bits & 2) counts[1]++;
              if (bits & 4) counts[2]++;
              if (bits & 8) counts[3]++;
            }
          }
        }
        for (let k = 0; k < 4; k++) push(w.lists[k], counts[k]);
        if (sumOf(w.lists[0]) > threshold && w.last !== 1) {
          w.events.push(frame);
          w.last = 1;
        } else if (sumOf(w.lists[1]) > threshold && w.last !== -1) {
          w.events.push(frame);
          w.last = -1;
        }
        if (sumOf(w.lists[2]) > threshold && w.redLast !== 1) {
          w.redEvents.push(frame);
          w.redLast = 1;
        } else if (sumOf(w.lists[3]) > threshold && w.redLast !== -1) {
          w.redEvents.push(frame);
          w.redLast = -1;
        }
      }
      frame++;
    },
    result() {
      let windowFlashes = 0;
      let redFlashes = 0;
      for (const w of windows) {
        windowFlashes = Math.max(windowFlashes, maxFlashes(w.events, fps));
        redFlashes = Math.max(redFlashes, Math.floor(w.redEvents.length / 2));
      }
      return {
        frames: frame,
        windows: windows.length,
        bandFlashes: maxFlashes(bandEvents, fps),
        windowFlashes,
        redFlashes,
        bandMaxMean: bandMax,
      };
    },
  };
}
