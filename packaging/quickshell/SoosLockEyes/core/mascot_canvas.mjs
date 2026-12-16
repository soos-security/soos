// A recording 2D context for the padlock companion (GitHub #840): the mockup's drawing code
// (mascot_walker.mjs) runs unchanged against it, and every call is recorded instead of
// rasterised on the CPU. Each `fill` of arcs becomes a group of dot records (centre, radius,
// colour, alpha, the transform of the moment), a `fill` or `stroke` of a polygon becomes a
// polygon record, and `glyph` (the mockup's `fillText`) a text record. The GPU dot renderer
// (mascot_plan.mjs and LockEyesEyes.qml) draws the records with one QtQuick Image per dot.
//
// Supported, as the mockup uses them: save/restore, translate, rotate, scale, setTransform,
// beginPath, moveTo, lineTo, arc (full circles only; a partial arc records its full circle),
// closePath, fill (the current path or a recorded path), stroke, clearRect (starts a new frame),
// fillStyle, strokeStyle, lineWidth, globalAlpha, font. Bounded: a frame keeps at most
// MAX_DOTS dot records, MAX_GROUPS groups, MAX_POLYS polygons and MAX_TEXTS texts; the rest is
// dropped (and counted).

export const MAX_DOTS = 16000;
export const MAX_GROUPS = 512;
export const MAX_POLYS = 8;
export const MAX_POLY_POINTS = 256;
export const MAX_TEXTS = 16;
const MAX_PATH_ITEMS = 16000;

/// A recorded path (the mockup's `new Path2D()`): circles and polyline points in the
/// coordinates of the moment they are added.
export function newPath() {
  return {
    circles: [],
    points: [],
    moveTo(x, y) {
      if (this.points.length > 0 && this.points.length < MAX_POLY_POINTS) this.points.push(NaN, NaN);
      void x;
      void y;
      this.pending = [x, y];
    },
    lineTo(x, y) {
      if (this.pending) {
        if (this.points.length < MAX_POLY_POINTS * 2) this.points.push(this.pending[0], this.pending[1]);
        this.pending = null;
      }
      if (this.points.length < MAX_POLY_POINTS * 2) this.points.push(x, y);
    },
    arc(x, y, r) {
      if (this.circles.length < MAX_PATH_ITEMS * 3) this.circles.push(x, y, r);
      this.pending = null;
    },
    closePath() {},
    pending: null,
  };
}

/// A path of precomputed circles (a Float64Array of x, y, r triples) that a fill records as
/// is, without a copy; `key` names its content (the same key, the same circles), so the
/// renderer can keep the dots of an unchanged group untouched.
export function frozenPath(xy, n, key) {
  return { circles: null, points: [], xy, n, key: String(key), box: circleBox(xy, n) };
}

/// The box of n circles (x, y, r triples): [x0, y0, x1, y1].
export function circleBox(xy, n) {
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (let i = 0; i < n; i++) {
    const x = xy[i * 3];
    const y = xy[i * 3 + 1];
    const r = xy[i * 3 + 2];
    if (x - r < x0) x0 = x - r;
    if (x + r > x1) x1 = x + r;
    if (y - r < y0) y0 = y - r;
    if (y + r > y1) y1 = y + r;
  }
  return [x0, y0, x1, y1];
}

const COLOURS = new Map();

/// Parses "#rrggbb" or "rgba(r,g,b,a)" / "rgb(r,g,b)" into [r, g, b, a] (cached); anything
/// else is opaque white.
export function parseColour(s) {
  const key = String(s);
  const hit = COLOURS.get(key);
  if (hit !== undefined) return hit;
  let out = [255, 255, 255, 1];
  const t = key.trim();
  if (/^#[0-9a-fA-F]{6}$/.test(t)) {
    out = [parseInt(t.slice(1, 3), 16), parseInt(t.slice(3, 5), 16), parseInt(t.slice(5, 7), 16), 1];
  } else {
    const m = /^rgba?\(([^)]*)\)$/.exec(t);
    if (m !== null) {
      const p = m[1].split(",").map((v) => Number(v));
      if (p.length >= 3 && p.slice(0, 3).every((v) => Number.isFinite(v))) {
        const a = p.length >= 4 && Number.isFinite(p[3]) ? Math.max(0, Math.min(1, p[3])) : 1;
        out = [p[0], p[1], p[2], a];
      }
    }
  }
  if (COLOURS.size < 256) COLOURS.set(key, out);
  return out;
}

function fontSize(font) {
  const m = /([0-9.]+)px/.exec(String(font));
  const v = m !== null ? Number(m[1]) : 10;
  return Number.isFinite(v) && v > 0 ? v : 10;
}

/// A new recording context. `frame()` returns what the last `clearRect` started.
export function createRecorder() {
  const st = { m: [1, 0, 0, 1, 0, 0], alpha: 1, fill: "#000000", stroke: "#000000", lineWidth: 1, font: "10px sans-serif" };
  const stack = [];
  let path = newPath();
  const rec = {
    frame: null,
    dropped: 0,
    anchorX: 0,
    anchorY: 0,
  };
  const startFrame = () => {
    rec.frame = { groups: [], polys: [], texts: [], dots: 0, anchorX: 0, anchorY: 0, anchored: false };
  };
  startFrame();
  const ctx = {
    get fillStyle() {
      return st.fill;
    },
    set fillStyle(v) {
      st.fill = v;
    },
    get strokeStyle() {
      return st.stroke;
    },
    set strokeStyle(v) {
      st.stroke = v;
    },
    get lineWidth() {
      return st.lineWidth;
    },
    set lineWidth(v) {
      st.lineWidth = v;
    },
    get globalAlpha() {
      return st.alpha;
    },
    set globalAlpha(v) {
      if (typeof v === "number" && Number.isFinite(v) && v >= 0 && v <= 1) st.alpha = v;
    },
    get font() {
      return st.font;
    },
    set font(v) {
      st.font = v;
    },
    save() {
      if (stack.length < 32) stack.push({ m: st.m.slice(), alpha: st.alpha, fill: st.fill, stroke: st.stroke, lineWidth: st.lineWidth, font: st.font });
    },
    restore() {
      const s = stack.pop();
      if (s === undefined) return;
      st.m = s.m;
      st.alpha = s.alpha;
      st.fill = s.fill;
      st.stroke = s.stroke;
      st.lineWidth = s.lineWidth;
      st.font = s.font;
    },
    setTransform(a, b, c, d, e, f) {
      st.m = [a, b, c, d, e, f];
    },
    resetTransform() {
      st.m = [1, 0, 0, 1, 0, 0];
    },
    translate(x, y) {
      const m = st.m;
      m[4] += m[0] * x + m[2] * y;
      m[5] += m[1] * x + m[3] * y;
    },
    rotate(r) {
      const m = st.m;
      const c = Math.cos(r);
      const s = Math.sin(r);
      const a = m[0];
      const b = m[1];
      const cc = m[2];
      const d = m[3];
      m[0] = a * c + cc * s;
      m[1] = b * c + d * s;
      m[2] = -a * s + cc * c;
      m[3] = -b * s + d * c;
    },
    scale(x, y) {
      const m = st.m;
      m[0] *= x;
      m[1] *= x;
      m[2] *= y;
      m[3] *= y;
    },
    clearRect() {
      startFrame();
    },
    beginPath() {
      path = newPath();
    },
    moveTo(x, y) {
      path.moveTo(x, y);
    },
    lineTo(x, y) {
      path.lineTo(x, y);
    },
    arc(x, y, r) {
      path.arc(x, y, r);
    },
    closePath() {},
    fill(p) {
      record(p !== undefined && p !== null && typeof p === "object" ? p : path, false);
    },
    stroke(p) {
      record(p !== undefined && p !== null && typeof p === "object" ? p : path, true);
    },
    /// The mockup's fillText: a text record at (x, y) (alphabetic baseline, left aligned).
    glyph(text, x, y) {
      const fr = rec.frame;
      if (fr.texts.length >= MAX_TEXTS) {
        rec.dropped++;
        return;
      }
      const m = st.m;
      const c = parseColour(st.fill);
      fr.texts.push({
        text: String(text),
        x: m[0] * x + m[2] * y + m[4],
        y: m[1] * x + m[3] * y + m[5],
        size: fontSize(st.font) * Math.hypot(m[0], m[1]),
        rgb: [c[0], c[1], c[2]],
        alpha: c[3] * st.alpha,
      });
    },
    /// Not a canvas call: the origin of the walker's dot grid this frame (mascot_plan.mjs keeps
    /// the untransformed dots relative to it, so a walker that only moves moves one item).
    anchor(x, y) {
      const fr = rec.frame;
      if (fr.anchored || !Number.isFinite(x) || !Number.isFinite(y)) return;
      fr.anchored = true;
      fr.anchorX = x;
      fr.anchorY = y;
    },
  };
  function record(p, stroke) {
    const fr = rec.frame;
    const m = st.m;
    const c = parseColour(stroke ? st.stroke : st.fill);
    const alpha = c[3] * st.alpha;
    if (p.points !== undefined && p.points.length >= 4) {
      if (fr.polys.length >= MAX_POLYS) {
        rec.dropped++;
      } else {
        const pts = [];
        for (let i = 0; i + 1 < p.points.length; i += 2) {
          const x = p.points[i];
          const y = p.points[i + 1];
          if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
          pts.push(x, y);
        }
        fr.polys.push({ pts, m: m.slice(), rgb: [c[0], c[1], c[2]], alpha, stroke, width: st.lineWidth, seq: fr.groups.length });
      }
    }
    if (stroke) return;
    if (p.circles === null) {
      if (!(p.n > 0)) return;
      if (fr.groups.length >= MAX_GROUPS || fr.dots + p.n > MAX_DOTS) {
        rec.dropped += p.n;
        return;
      }
      fr.dots += p.n;
      fr.groups.push({ xy: p.xy, n: p.n, m: m.slice(), rgb: [c[0], c[1], c[2]], alpha, seq: fr.groups.length, key: p.key, box: p.box, pre: !fr.anchored });
      return;
    }
    const n = p.circles.length / 3;
    if (n === 0) return;
    if (fr.groups.length >= MAX_GROUPS) {
      rec.dropped += n;
      return;
    }
    const room = Math.max(0, MAX_DOTS - fr.dots);
    const take = Math.min(n, room);
    if (take < n) rec.dropped += n - take;
    if (take === 0) return;
    const xy = new Float64Array(take * 3);
    const src = p.circles;
    let x0 = Infinity;
    let y0 = Infinity;
    let x1 = -Infinity;
    let y1 = -Infinity;
    for (let i = 0; i < take * 3; i += 3) {
      const x = src[i];
      const y = src[i + 1];
      const r = src[i + 2];
      xy[i] = x;
      xy[i + 1] = y;
      xy[i + 2] = r;
      if (x - r < x0) x0 = x - r;
      if (x + r > x1) x1 = x + r;
      if (y - r < y0) y0 = y - r;
      if (y + r > y1) y1 = y + r;
    }
    fr.dots += take;
    fr.groups.push({ xy, n: take, m: m.slice(), rgb: [c[0], c[1], c[2]], alpha, seq: fr.groups.length, key: null, box: [x0, y0, x1, y1], pre: !fr.anchored });
  }
  rec.ctx = ctx;
  return rec;
}
