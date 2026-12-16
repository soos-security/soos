// The GPU dot renderer's planner (GitHub #840): turns the frame recorded by mascot_canvas.mjs
// into property changes of a fixed set of pooled QtQuick items (LockEyesEyes.qml), one Image
// per dot sharing a pre-rendered disc texture (mascot_texture.mjs).
//
// Layout (z order): the "back" frame (dots drawn before the body: the ground shadow and the limbs
// behind it), the "body" frame (the body plate, its dots and the shackle, in the body's rotated
// frame), the "front" frame (limbs and props in front, particles, extras, the sleepy "z").
// The back and front frames sit at the walker's grid anchor and the body frame at the body's
// centre, so a walker that only moves moves three items; the dots inside keep their places.
//
// A canvas fills a whole path at once: overlapping circles of one translucent fill (the glows
// around the lit dots) are lit once, not once per circle. Such a fill goes to a layer pool, an
// item rendered offscreen at full opacity and composited with the fill's alpha, which keeps
// that look exactly; every other fill goes to a direct pool, one opacity per item.
//
// Keep-out (lock-screen safety, Docs/LOCKSCREEN_WIDGET.md section 14.7): a dot whose disc meets
// a keep-out rectangle is not drawn, and the body plate is cut around the rectangles, so the
// field, the clock and the status line always stay clear.
//
// Each pool keeps its dots on stable slots (a dot that stays where it is keeps its item), and
// only the properties that changed are written; a frame identical to the last writes nothing. A
// fixed pool takes a frozen group (mascot_canvas.mjs `frozenPath`): while its key is the same
// and it is clear of the keep-out rectangles, it is not even looked at.

export const POOLS = [
  // In z order inside each frame (the QML creates the containers in this order). A canvas
  // fills a glow, then the lit dots over it: the glows of a frame come first.
  { name: "backShadow", frame: "back", layer: false, cap: 800, fixed: false },
  { name: "backGlow", frame: "back", layer: true, cap: 2000, fixed: false },
  { name: "backWhite", frame: "back", layer: false, cap: 2400, fixed: false },
  { name: "bodyDim", frame: "body", layer: false, cap: 4800, fixed: true },
  { name: "bodyGlowA", frame: "body", layer: true, cap: 1000, fixed: false },
  { name: "bodyWhite", frame: "body", layer: false, cap: 1000, fixed: false },
  { name: "bodyRed", frame: "body", layer: false, cap: 1000, fixed: false },
  { name: "bodyPink", frame: "body", layer: false, cap: 400, fixed: false },
  { name: "shackleGlow", frame: "body", layer: true, cap: 1400, fixed: true },
  { name: "shackleCore", frame: "body", layer: false, cap: 1400, fixed: true },
  { name: "bodyGlowB", frame: "body", layer: true, cap: 1000, fixed: false },
  { name: "frontGlowA", frame: "front", layer: true, cap: 2000, fixed: false },
  { name: "frontWhite", frame: "front", layer: false, cap: 2400, fixed: false },
  { name: "frontRed", frame: "front", layer: false, cap: 300, fixed: false },
  { name: "frontGlowB", frame: "front", layer: true, cap: 600, fixed: false },
  { name: "frontGlowC", frame: "front", layer: true, cap: 600, fixed: false },
];
export const POOL_TOTAL = POOLS.reduce((a, p) => a + p.cap, 0);
export const MAX_TEXTS = 8;
// Every texture disc fills DISC_FILL of its square (a transparent rim, mascot_texture.mjs).
export const DISC_FILL = 15 / 16;
// Change records: slot, x, y, size, opacity, mask.
export const REC = 6;
export const M_X = 1;
export const M_Y = 2;
export const M_SIZE = 4;
export const M_OPACITY = 8;
export const M_SHOW = 16;
export const M_HIDE = 32;
// The layer pools' rectangles snap to this step (a resize reallocates the offscreen texture).
const LAYER_STEP = 64;
const MAX_PLATE_PIECES = 16;

function colourKey(rgb) {
  const r = rgb[0];
  const g = rgb[1];
  const b = rgb[2];
  if (r === 255 && g === 255 && b === 255) return "white";
  if (r === 255 && g === 92 && b === 92) return "red";
  if (r === 255 && g === 91 && b === 136) return "pink";
  if (r === 255 && g === 80 && b === 80) return "glowRed";
  // Any other colour: the nearest of the four.
  const all = [
    ["white", 255, 255, 255],
    ["red", 255, 92, 92],
    ["pink", 255, 91, 136],
    ["glowRed", 255, 80, 80],
  ];
  let best = "white";
  let bd = Infinity;
  for (const c of all) {
    const d = (c[1] - r) ** 2 + (c[2] - g) ** 2 + (c[3] - b) ** 2;
    if (d < bd) {
      bd = d;
      best = c[0];
    }
  }
  return best;
}

function pow2(n) {
  let v = 1;
  while (v < n) v *= 2;
  return v;
}

// A slot table: quantised positions to slots, open addressing, cleared by a generation stamp.
function newTable(cap) {
  const size = pow2(cap * 2 + 16);
  return { size, qx: new Int32Array(size), qy: new Int32Array(size), slot: new Int32Array(size), gen: new Uint32Array(size), cur: 1 };
}

function hashOf(qx, qy, mask) {
  return (Math.imul(qx, 73856093) ^ Math.imul(qy, 19349663)) & mask;
}

function tablePut(t, qx, qy, slot) {
  const mask = t.size - 1;
  let h = hashOf(qx, qy, mask);
  for (let k = 0; k < t.size; k++) {
    if (t.gen[h] !== t.cur) {
      t.gen[h] = t.cur;
      t.qx[h] = qx;
      t.qy[h] = qy;
      t.slot[h] = slot;
      return;
    }
    if (t.qx[h] === qx && t.qy[h] === qy) return;
    h = (h + 1) & mask;
  }
}

function tableClear(t) {
  t.cur = (t.cur + 1) >>> 0;
  if (t.cur === 0) {
    t.gen.fill(0);
    t.cur = 1;
  }
}

function newPool(def) {
  return {
    def,
    // Per slot: x, y, size, opacity (item properties as written) and whether it is shown.
    x: new Float64Array(def.cap),
    y: new Float64Array(def.cap),
    size: new Float64Array(def.cap),
    op: new Float64Array(def.cap),
    shown: new Uint8Array(def.cap),
    used: new Uint8Array(def.cap),
    slotOf: new Int32Array(def.cap),
    prev: newTable(def.cap),
    next: newTable(def.cap),
    // Slots ever used.
    high: 0,
    changes: new Float64Array(def.cap * REC * 2),
    nChanges: 0,
    // The pool's origin in its frame (its container's place): the offset of its first group of
    // the frame (a body group drawn relative to the body's top edge sits at that edge).
    ox: 0,
    oy: 0,
    // The box of the pool's dots relative to its origin (empty: Infinity).
    bx0: Infinity,
    by0: Infinity,
    bx1: -Infinity,
    by1: -Infinity,
    // Layer pools: offscreen rectangle (relative to the origin), opacity and tint.
    rx: 0,
    ry: 0,
    rw: 0,
    rh: 0,
    opacity: 1,
    tint: "white",
    count: 0,
    dropped: 0,
    // Fixed pools: the key of the frozen group shown, and whether this frame skips the pool.
    key: null,
    alpha: 1,
    skip: false,
    taken: false,
    // Incoming dots of this frame.
    n: 0,
    ix: new Float64Array(def.cap),
    iy: new Float64Array(def.cap),
    ir: new Float64Array(def.cap),
    ia: new Float64Array(def.cap),
    // The dots of the last planned frame (a frame with the very same dots changes nothing).
    pn: -1,
    px: new Float64Array(def.cap),
    py: new Float64Array(def.cap),
    pr: new Float64Array(def.cap),
    pa: new Float64Array(def.cap),
  };
}

export function createPlanState() {
  return {
    pools: POOLS.map(newPool),
    // The body's dots are rendered offscreen once and moved as one picture (LockEyesEyes.qml):
    // its rectangle in the body frame (x, y, w, h), relative to the pools' common origin (rx,
    // ry), so a squash that moves that origin moves the picture, not the dots.
    bodyLayer: { x: 0, y: 0, w: 0, h: 0, rx: 0, ry: 0, rw: 0, rh: 0, show: false },
    back: { x: 0, y: 0 },
    body: { x: 0, y: 0, rot: 0 },
    plateKey: "",
    plate: { pieces: [], stroke: false, fill: [17, 17, 19], fillAlpha: 1, strokeRgb: [255, 255, 255], strokeAlpha: 0.1, strokeWidth: 1, show: false, version: 0 },
    texts: [],
    dropped: 0,
    dots: 0,
  };
}

function rigid(m) {
  const sc = Math.hypot(m[0], m[1]);
  return Math.abs(sc - 1) < 1e-6 && Math.abs(m[0] - m[3]) < 1e-9 && Math.abs(m[1] + m[2]) < 1e-9;
}

function identity(m) {
  return m[0] === 1 && m[1] === 0 && m[2] === 0 && m[3] === 1 && m[4] === 0 && m[5] === 0;
}

/// Whether circles of the group overlap: neighbours in drawing order first (the grids draw row
/// by row), then the first 16 circles against each other.
export function overlaps(g) {
  const n = g.n;
  const xy = g.xy;
  for (let i = 1; i < n; i++) {
    const dx = xy[i * 3] - xy[i * 3 - 3];
    const dy = xy[i * 3 + 1] - xy[i * 3 - 2];
    const rr = xy[i * 3 + 2] + xy[i * 3 - 1];
    if (dx * dx + dy * dy < rr * rr * 0.98) return true;
  }
  const m = Math.min(n, 16);
  for (let i = 0; i < m; i++) {
    for (let j = i + 1; j < m; j++) {
      const dx = xy[i * 3] - xy[j * 3];
      const dy = xy[i * 3 + 1] - xy[j * 3 + 1];
      const rr = xy[i * 3 + 2] + xy[j * 3 + 2];
      if (dx * dx + dy * dy < rr * rr * 0.98) return true;
    }
  }
  return false;
}

/// Whether a disc (screen coordinates) meets a keep-out rectangle.
function inKeepOut(keepOut, x, y, r) {
  for (let k = 0; k < keepOut.length; k++) {
    const q = keepOut[k];
    if (x + r > q.x && x - r < q.x + q.w && y + r > q.y && y - r < q.y + q.h) return true;
  }
  return false;
}

// Convex polygon (flat [x0, y0, ...]) clipped to the half-plane a x + b y + c >= 0.
function clipHalf(poly, a, b, c) {
  const out = [];
  const n = poly.length / 2;
  for (let i = 0; i < n; i++) {
    const x0 = poly[i * 2];
    const y0 = poly[i * 2 + 1];
    const j = (i + 1) % n;
    const x1 = poly[j * 2];
    const y1 = poly[j * 2 + 1];
    const d0 = a * x0 + b * y0 + c;
    const d1 = a * x1 + b * y1 + c;
    if (d0 >= 0) out.push(x0, y0);
    if (d0 >= 0 !== d1 >= 0) {
      const t = d0 / (d0 - d1);
      out.push(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
    }
  }
  return out.length >= 6 ? out : null;
}

/// The plate pieces left once the keep-out rectangles (as quads in the body frame) are cut
/// out: for each quad meeting a piece, the parts of the piece outside each of its four edges.
export function cutPlate(poly, quads) {
  let pieces = [poly];
  for (const q of quads) {
    const cx = (q[0] + q[2] + q[4] + q[6]) / 4;
    const cy = (q[1] + q[3] + q[5] + q[7]) / 4;
    const edges = [];
    for (let e = 0; e < 4; e++) {
      const ax = q[e * 2];
      const ay = q[e * 2 + 1];
      const bx = q[((e + 1) % 4) * 2];
      const by = q[((e + 1) % 4) * 2 + 1];
      let nx = by - ay;
      let ny = -(bx - ax);
      // The outward normal (away from the quad's centre).
      if (nx * (cx - ax) + ny * (cy - ay) > 0) {
        nx = -nx;
        ny = -ny;
      }
      edges.push([nx, ny, -(nx * ax + ny * ay)]);
    }
    const next = [];
    for (const piece of pieces) {
      // A piece entirely outside one edge does not meet the quad.
      let apart = false;
      for (const [a, b, c] of edges) {
        let out = true;
        for (let i = 0; i < piece.length; i += 2) if (a * piece[i] + b * piece[i + 1] + c < 0) out = false;
        if (out) apart = true;
      }
      if (apart) {
        if (next.length < MAX_PLATE_PIECES) next.push(piece);
        continue;
      }
      for (const [a, b, c] of edges) {
        const part = clipHalf(piece, a, b, c);
        if (part !== null && next.length < MAX_PLATE_PIECES) next.push(part);
      }
    }
    pieces = next;
  }
  return pieces;
}

function poolNamed(pools, name) {
  for (let p = 0; p < pools.length; p++) if (pools[p].def.name === name) return pools[p];
  return null;
}

/// The pool of a group: a fixed pool for a frozen group, the next free layer for a translucent
/// overlapping fill, else the direct pool of its colour (a translucent overlapping fill with no
/// layer left goes direct, one opacity per dot: its overlaps then add up).
function poolFor(pools, frame, frozen, layered, key) {
  for (let p = 0; p < pools.length; p++) {
    const c = pools[p];
    if (c.def.frame !== frame || c.taken || c.def.layer !== layered || c.def.fixed !== frozen) continue;
    if (c.def.fixed || c.def.layer) return c;
  }
  const want = frame + (key === "red" || key === "glowRed" ? "Red" : key === "pink" ? "Pink" : "White");
  return poolNamed(pools, want) || poolNamed(pools, frame + "White");
}

/// Plans one recorded frame `fr` (mascot_canvas.mjs) against the keep-out rectangles (screen
/// coordinates). Returns the plan state with each pool's change list filled.
export function planFrame(st, fr, keepOut) {
  const ko = Array.isArray(keepOut) ? keepOut : [];
  const pools = st.pools;
  for (let p = 0; p < pools.length; p++) {
    pools[p].n = 0;
    pools[p].diff = false;
    pools[p].cx0 = Infinity;
    pools[p].cy0 = Infinity;
    pools[p].cx1 = -Infinity;
    pools[p].cy1 = -Infinity;
    pools[p].skip = false;
    pools[p].taken = false;
    pools[p].placed = false;
  }
  st.dots = 0;
  const ax = fr.anchored ? fr.anchorX : 0;
  const ay = fr.anchored ? fr.anchorY : 0;
  // The body frame: the transform of the body plate, else the first rigid, non-identity one.
  let bodyM = null;
  for (const p of fr.polys) {
    if (!identity(p.m) && rigid(p.m)) {
      bodyM = p.m;
      break;
    }
  }
  if (bodyM === null) {
    for (const g of fr.groups) {
      if (!identity(g.m) && rigid(g.m)) {
        bodyM = g.m;
        break;
      }
    }
  }
  const bx = bodyM !== null ? bodyM[4] : ax;
  const by = bodyM !== null ? bodyM[5] : ay;
  const brot = bodyM !== null ? Math.atan2(bodyM[1], bodyM[0]) : 0;
  const bc = Math.cos(brot);
  const bs = Math.sin(brot);
  let segment = "back";
  for (const g of fr.groups) {
    const m = g.m;
    const isId = identity(m);
    // A body group: the body's rotation, maybe moved inside the body frame (by dx, dy).
    const inBody = !isId && bodyM !== null && rigid(m) && Math.abs(m[0] - bodyM[0]) < 1e-9 && Math.abs(m[1] - bodyM[1]) < 1e-9;
    const gdx = inBody ? bc * (m[4] - bx) + bs * (m[5] - by) : 0;
    const gdy = inBody ? -bs * (m[4] - bx) + bc * (m[5] - by) : 0;
    if (inBody) segment = "body";
    else if (segment === "body") segment = "front";
    const frame = inBody ? "body" : segment;
    const key = colourKey(g.rgb);
    const frozen = g.key !== null && g.key !== undefined;
    const layered = g.alpha < 0.999 && overlaps(g);
    // Dots drawn before the walker's grid anchor (the ground shadow) sit on the floor: their
    // pool keeps the anchor's x and the surface's y, so the body's bobbing leaves them alone.
    const shadow = frame === "back" && g.pre === true && fr.anchored && !layered && isId;
    let P = shadow ? poolNamed(pools, "backShadow") : poolFor(pools, frame, frozen, layered, key);
    if (P === null && frozen) P = poolFor(pools, frame, false, layered, key);
    if (P === null) continue;
    let alpha = g.alpha;
    if (P.n === 0 && !P.skip && !P.placed) {
      P.ox = gdx;
      P.oy = shadow ? -ay : gdy;
      P.placed = true;
    }
    if (P.def.layer) {
      P.taken = true;
      P.opacity = g.alpha;
      P.tint = key;
      alpha = 1;
    } else if (P.def.fixed) {
      P.taken = true;
    }
    const xy = g.xy;
    const sc = Math.hypot(m[0], m[1]);
    if (P.def.fixed) {
      // A frozen group: untouched while its key is the same and it is clear of the keep-out
      // rectangles (a disc around the frame's origin holding all its dots).
      let clear = true;
      if (ko.length > 0) {
        const bb = g.box;
        const rad = Math.max(Math.abs(bb[0] + gdx), Math.abs(bb[2] + gdx)) + Math.max(Math.abs(bb[1] + gdy), Math.abs(bb[3] + gdy));
        clear = !inKeepOut(ko, frame === "body" ? bx : ax, frame === "body" ? by : ay, rad * sc);
      }
      if (clear && P.key === g.key && P.alpha === alpha && P.n === 0) {
        P.skip = true;
        st.dots += P.count;
        continue;
      }
      P.key = clear ? g.key : null;
      P.alpha = alpha;
    }
    // The group's box in screen coordinates: the keep-out test per dot only when it meets one.
    let koHit = false;
    if (ko.length > 0) {
      const bb = g.box;
      const ext = Math.max(Math.abs(bb[0]), Math.abs(bb[2])) + Math.max(Math.abs(bb[1]), Math.abs(bb[3]));
      if (frame === "body") koHit = inKeepOut(ko, bx, by, (ext + Math.abs(gdx) + Math.abs(gdy)) * sc);
      else if (isId) koHit = inKeepOut(ko, (bb[0] + bb[2]) / 2, (bb[1] + bb[3]) / 2, Math.max(bb[2] - bb[0], bb[3] - bb[1]));
      else koHit = true;
    }
    const cap = P.def.cap;
    const IX = P.ix;
    const IY = P.iy;
    const IR = P.ir;
    const IA = P.ia;
    // The last frame's dots, compared on the way (a frame with the same dots changes nothing).
    const PX = P.px;
    const PY = P.py;
    const PR = P.pr;
    const PA = P.pa;
    const pn = P.pn;
    let diff = P.diff;
    let cx0 = P.cx0;
    let cy0 = P.cy0;
    let cx1 = P.cx1;
    let cy1 = P.cy1;
    let n = P.n;
    for (let i = 0; i < g.n; i++) {
      const lx = xy[i * 3];
      const ly = xy[i * 3 + 1];
      const r = xy[i * 3 + 2];
      if (!(r > 0) || !(r < Infinity) || !(lx > -Infinity && lx < Infinity) || !(ly > -Infinity && ly < Infinity)) continue;
      let fx;
      let fy;
      let sx = 0;
      let sy = 0;
      if (frame === "body") {
        const bxl = lx + gdx;
        const byl = ly + gdy;
        fx = bxl - P.ox;
        fy = byl - P.oy;
        if (koHit) {
          sx = bx + bc * bxl - bs * byl;
          sy = by + bs * bxl + bc * byl;
        }
      } else {
        sx = isId ? lx : m[0] * lx + m[2] * ly + m[4];
        sy = isId ? ly : m[1] * lx + m[3] * ly + m[5];
        fx = sx - ax - P.ox;
        fy = sy - ay - P.oy;
      }
      const rr = r * sc;
      if (koHit && inKeepOut(ko, sx, sy, rr)) continue;
      if (n >= cap) {
        P.dropped++;
        st.dropped++;
        continue;
      }
      IX[n] = fx;
      IY[n] = fy;
      IR[n] = rr;
      IA[n] = alpha;
      if (!diff && (n >= pn || PX[n] !== fx || PY[n] !== fy || PR[n] !== rr || PA[n] !== alpha)) diff = true;
      if (fx - rr < cx0) cx0 = fx - rr;
      if (fx + rr > cx1) cx1 = fx + rr;
      if (fy - rr < cy0) cy0 = fy - rr;
      if (fy + rr > cy1) cy1 = fy + rr;
      n++;
    }
    st.dots += n - P.n;
    P.n = n;
    P.diff = diff;
    P.cx0 = cx0;
    P.cy0 = cy0;
    P.cx1 = cx1;
    P.cy1 = cy1;
  }
  st.back.x = ax;
  st.back.y = ay;
  st.body.x = bx;
  st.body.y = by;
  st.body.rot = (brot * 180) / Math.PI;
  for (let p = 0; p < pools.length; p++) {
    const P = pools[p];
    if (P.def.fixed && !P.taken) P.key = null;
    commitPool(P);
  }
  placeBodyLayer(st);
  planPlate(st, fr, bodyM, ko);
  planTexts(st, fr, ko);
  return st;
}

/// The body layer's rectangle: the box of every body pool's dots relative to their common
/// origin, grown to the layer step and kept while it holds them and is not four times too big.
function placeBodyLayer(st) {
  const L = st.bodyLayer;
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  let ox = 0;
  let oy = 0;
  let first = true;
  for (const P of st.pools) {
    if (P.def.frame !== "body" || P.count === 0) continue;
    if (first) {
      ox = P.ox;
      oy = P.oy;
      first = false;
    }
    x0 = Math.min(x0, P.ox - ox + P.bx0);
    y0 = Math.min(y0, P.oy - oy + P.by0);
    x1 = Math.max(x1, P.ox - ox + P.bx1);
    y1 = Math.max(y1, P.oy - oy + P.by1);
  }
  L.show = !first && Number.isFinite(x0);
  if (!L.show) return;
  const holds = L.rw > 0 && x0 >= L.rx && y0 >= L.ry && x1 <= L.rx + L.rw && y1 <= L.ry + L.rh;
  const area = (x1 - x0 + 2) * (y1 - y0 + 2);
  if (!holds || L.rw * L.rh > 4 * Math.max(area, LAYER_STEP * LAYER_STEP)) {
    const pad = LAYER_STEP / 2;
    L.rx = Math.floor((x0 - pad) / LAYER_STEP) * LAYER_STEP;
    L.ry = Math.floor((y0 - pad) / LAYER_STEP) * LAYER_STEP;
    L.rw = Math.ceil((x1 + pad) / LAYER_STEP) * LAYER_STEP - L.rx;
    L.rh = Math.ceil((y1 + pad) / LAYER_STEP) * LAYER_STEP - L.ry;
  }
  L.x = ox + L.rx;
  L.y = oy + L.ry;
  L.w = L.rw;
  L.h = L.rh;
}

/// Stable slot assignment and the change list of one pool.
function commitPool(P) {
  P.nChanges = 0;
  if (P.skip) return;
  const def = P.def;
  const n = P.n;
  if (n === P.pn && !P.diff) return;
  // This frame's dots become the last ones (the buffers swap).
  const sx = P.px;
  const sy = P.py;
  const sr = P.pr;
  const sa = P.pa;
  P.px = P.ix;
  P.py = P.iy;
  P.pr = P.ir;
  P.pa = P.ia;
  P.ix = sx;
  P.iy = sy;
  P.ir = sr;
  P.ia = sa;
  P.pn = n;
  commitDots(P, P.px, P.py, P.pr, P.pa, n);
}

function commitDots(P, IX, IY, IR, IA, n) {
  const def = P.def;
  let ox = 0;
  let oy = 0;
  const x0 = P.cx0;
  const y0 = P.cy0;
  const x1 = P.cx1;
  const y1 = P.cy1;
  P.bx0 = x0;
  P.by0 = y0;
  P.bx1 = x1;
  P.by1 = y1;
  if (def.layer) {
    // The offscreen rectangle: the dots' box grown to the layer step, kept while it still
    // holds them and is not four times too big.
    if (n > 0) {
      const holds = P.rw > 0 && x0 >= P.rx && y0 >= P.ry && x1 <= P.rx + P.rw && y1 <= P.ry + P.rh;
      const area = (x1 - x0 + 2) * (y1 - y0 + 2);
      if (!holds || P.rw * P.rh > 4 * Math.max(area, LAYER_STEP * LAYER_STEP)) {
        const pad = LAYER_STEP / 2;
        P.rx = Math.floor((x0 - pad) / LAYER_STEP) * LAYER_STEP;
        P.ry = Math.floor((y0 - pad) / LAYER_STEP) * LAYER_STEP;
        P.rw = Math.ceil((x1 + pad) / LAYER_STEP) * LAYER_STEP - P.rx;
        P.rh = Math.ceil((y1 + pad) / LAYER_STEP) * LAYER_STEP - P.ry;
      }
    }
    ox = P.rx;
    oy = P.ry;
  }
  const prev = P.prev;
  const next = P.next;
  tableClear(next);
  const used = P.used;
  used.fill(0, 0, Math.min(def.cap, Math.max(P.high, n)));
  const slotOf = P.slotOf;
  // Pass 1: dots drawn at the same place as last frame keep their slot (a hash of their
  // positions on an eighth of a pixel, open addressing, cleared by a generation stamp).
  const mask = prev.size - 1;
  const pq = prev.qx;
  const pqy = prev.qy;
  const ps = prev.slot;
  const pg = prev.gen;
  const pc = prev.cur;
  const nq = next.qx;
  const nqy = next.qy;
  const ns = next.slot;
  const ng = next.gen;
  const nc0 = next.cur;
  for (let i = 0; i < n; i++) {
    const qx = Math.round(IX[i] * 8);
    const qy = Math.round(IY[i] * 8);
    let h = (Math.imul(qx, 73856093) ^ Math.imul(qy, 19349663)) & mask;
    let s = -1;
    for (let k = 0; k <= mask; k++) {
      if (pg[h] !== pc) break;
      if (pq[h] === qx && pqy[h] === qy) {
        s = ps[h];
        break;
      }
      h = (h + 1) & mask;
    }
    if (s >= 0 && used[s] === 0) {
      used[s] = 1;
      slotOf[i] = s;
      let e = (Math.imul(qx, 73856093) ^ Math.imul(qy, 19349663)) & mask;
      for (let k = 0; k <= mask; k++) {
        if (ng[e] !== nc0) {
          ng[e] = nc0;
          nq[e] = qx;
          nqy[e] = qy;
          ns[e] = s;
          break;
        }
        if (nq[e] === qx && nqy[e] === qy) break;
        e = (e + 1) & mask;
      }
    } else {
      slotOf[i] = -1;
    }
  }
  // Pass 2: the other dots take the lowest free slots.
  let free = 0;
  for (let i = 0; i < n; i++) {
    if (slotOf[i] >= 0) continue;
    while (free < def.cap && used[free] === 1) free++;
    if (free >= def.cap) break;
    used[free] = 1;
    slotOf[i] = free;
    tablePut(next, Math.round(IX[i] * 8), Math.round(IY[i] * 8), free);
  }
  P.prev = next;
  P.next = prev;
  let nc = 0;
  const c = P.changes;
  const scale = 1 / DISC_FILL;
  let high = P.high;
  for (let i = 0; i < n; i++) {
    const s = slotOf[i];
    if (s < 0) continue;
    if (s + 1 > high) high = s + 1;
    const size = 2 * IR[i] * scale;
    const x = IX[i] - ox - size / 2;
    const y = IY[i] - oy - size / 2;
    const op = IA[i];
    let mask = 0;
    if (P.shown[s] === 0) {
      mask = M_SHOW | M_X | M_Y | M_SIZE | M_OPACITY;
    } else {
      if (Math.abs(P.x[s] - x) > 1e-3) mask |= M_X;
      if (Math.abs(P.y[s] - y) > 1e-3) mask |= M_Y;
      if (Math.abs(P.size[s] - size) > 1e-3) mask |= M_SIZE;
      // An opacity step under 1/512 never changes a displayed pixel.
      if (Math.abs(P.op[s] - op) >= 1 / 512) mask |= M_OPACITY;
    }
    if (mask === 0) continue;
    P.x[s] = x;
    P.y[s] = y;
    P.size[s] = size;
    if (mask & M_OPACITY) P.op[s] = op;
    P.shown[s] = 1;
    const o = nc * REC;
    c[o] = s;
    c[o + 1] = x;
    c[o + 2] = y;
    c[o + 3] = size;
    c[o + 4] = P.op[s];
    c[o + 5] = mask;
    nc++;
  }
  // Slots shown last frame and unused now are hidden.
  for (let s = 0; s < P.high; s++) {
    if (P.shown[s] === 1 && used[s] === 0) {
      P.shown[s] = 0;
      const o = nc * REC;
      c[o] = s;
      c[o + 1] = 0;
      c[o + 2] = 0;
      c[o + 3] = 0;
      c[o + 4] = 0;
      c[o + 5] = M_HIDE;
      nc++;
    }
  }
  P.high = high;
  P.count = n;
  P.nChanges = nc;
}

function planPlate(st, fr, bodyM, ko) {
  const pl = st.plate;
  let fill = null;
  let stroke = null;
  for (const p of fr.polys) {
    if (!p.stroke && fill === null) fill = p;
    else if (p.stroke && stroke === null) stroke = p;
  }
  if (fill === null || bodyM === null) {
    if (pl.show) {
      pl.show = false;
      st.plateKey = "";
    }
    return;
  }
  // Keep-out rectangles, as quads in the body frame.
  const c = Math.cos(-((st.body.rot * Math.PI) / 180));
  const s = Math.sin(-((st.body.rot * Math.PI) / 180));
  const toLocal = (x, y) => [c * (x - st.body.x) - s * (y - st.body.y), s * (x - st.body.x) + c * (y - st.body.y)];
  const quads = [];
  for (const q of ko) {
    const a = toLocal(q.x, q.y);
    const b = toLocal(q.x + q.w, q.y);
    const d = toLocal(q.x + q.w, q.y + q.h);
    const e = toLocal(q.x, q.y + q.h);
    quads.push([a[0], a[1], b[0], b[1], d[0], d[1], e[0], e[1]]);
  }
  const pieces = cutPlate(fill.pts, quads);
  const cut = pieces.length !== 1 || pieces[0] !== fill.pts;
  let key = fill.rgb.join(",") + "|" + fill.alpha + "|" + (cut ? "c" : "w") + "|" + (stroke !== null ? stroke.alpha + "," + stroke.width : "-");
  for (const piece of pieces) {
    for (let i = 0; i < piece.length; i++) key += "," + Math.round(piece[i] * 16);
    key += ";";
  }
  if (key === st.plateKey && pl.show) return;
  st.plateKey = key;
  pl.show = true;
  pl.pieces = pieces;
  pl.fill = fill.rgb;
  pl.fillAlpha = fill.alpha;
  pl.stroke = stroke !== null && !cut;
  pl.strokeRgb = stroke !== null ? stroke.rgb : [255, 255, 255];
  pl.strokeAlpha = stroke !== null ? stroke.alpha : 0;
  pl.strokeWidth = stroke !== null ? stroke.width : 1;
  pl.version = (pl.version + 1) % 1000000000;
}

function planTexts(st, fr, ko) {
  const out = [];
  for (const t of fr.texts) {
    if (out.length >= MAX_TEXTS) break;
    if (!Number.isFinite(t.x) || !Number.isFinite(t.y) || !(t.size > 0)) continue;
    // A glyph box (about 0.6 em wide, 1 em tall above the baseline) meeting a keep-out
    // rectangle is not drawn.
    if (inKeepOut(ko, t.x + t.size * 0.3, t.y - t.size * 0.4, t.size * 0.6)) continue;
    out.push({ text: t.text, x: t.x - st.back.x, y: t.y - st.back.y, size: t.size, opacity: t.alpha, rgb: t.rgb });
  }
  st.texts = out;
}
