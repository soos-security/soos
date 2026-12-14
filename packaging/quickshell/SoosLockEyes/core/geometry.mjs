// Module outline and LED dot grid (spec sections 5.3, D3): an inverted trapezoid flush with the
// top edge, flat top from 0 to W, straight slanted sides down to x = 0.165 W and 0.835 W at
// y = H, the bottom corners rounded with radius 0.42 H. Analytic replacement of the reference
// `isPointInPath` (no Path2D in QML).

const SIDE = 0.165;
const RADIUS = 0.42;

export function moduleShape(W, H) {
  const w = Number.isFinite(W) && W > 0 ? W : 1;
  const h = Number.isFinite(H) && H > 0 ? H : 1;
  const r = RADIUS * h;
  const bx0 = SIDE * w;
  // Left bottom corner P = (bx0, h): unit vectors along the side (towards the top-left corner)
  // and along the bottom (towards the right).
  const len = Math.hypot(bx0, h);
  const u1x = -bx0 / len;
  const u1y = -h / len;
  const cosTheta = u1x; // dot(u1, (1, 0))
  const theta = Math.acos(Math.max(-1, Math.min(1, cosTheta)));
  const tangent = r / Math.tan(theta / 2);
  const bisLen = Math.hypot(u1x + 1, u1y);
  const cdist = r / Math.sin(theta / 2);
  const cx = bx0 + ((u1x + 1) / bisLen) * cdist;
  const cy = h + (u1y / bisLen) * cdist;
  return { W: w, H: h, r, bx0, u1x, u1y, tangent, cx, cy };
}

/// Whether the point (x, y) is inside the module outline (symmetric by construction).
export function insideModule(x, y, shape) {
  if (!Number.isFinite(x) || !Number.isFinite(y) || shape === null || typeof shape !== "object") return false;
  const W = shape.W;
  const H = shape.H;
  if (y < 0 || y > H) return false;
  const xm = x <= W / 2 ? x : W - x;
  if (xm < 0) return false;
  // Left slanted side through (0, 0) and (bx0, H).
  if (xm < (shape.bx0 * y) / H) return false;
  // Rounded bottom-left corner: inside the kite P, T1, C, T2 the point must be in the circle.
  const px = xm - shape.bx0;
  const py = y - H;
  const along1 = px * shape.u1x + py * shape.u1y;
  const along2 = px;
  if (along1 < shape.tangent && along2 < shape.tangent) {
    const dx = xm - shape.cx;
    const dy = y - shape.cy;
    if (dx * dx + dy * dy > shape.r * shape.r) return false;
  }
  return true;
}

/// The LED dot grid of a W x H module at `density` dots across: step = W / density, rows =
/// clamp(round(H / step), 3, 32), dotR = 0.4 min(step, H / rows); a dot is kept when its centre
/// and its two horizontal inset points (+/- 0.6 dotR) are inside. At most 200 x 32 positions.
export function dotGrid(W, H, density) {
  const cols = Math.max(1, Math.min(200, Math.floor(Number(density)) || 124));
  const w = Number.isFinite(W) && W > 0 ? W : 1;
  const h = Number.isFinite(H) && H > 0 ? H : 1;
  const shape = moduleShape(w, h);
  const step = w / cols;
  const rows = Math.max(3, Math.min(32, Math.round(h / step)));
  const dy = h / rows;
  const dotR = 0.4 * Math.min(step, dy);
  const inset = 0.6 * dotR;
  const tmpX = new Float32Array(cols * rows);
  const tmpY = new Float32Array(cols * rows);
  let count = 0;
  for (let j = 0; j < rows; j++) {
    const y = (j + 0.5) * dy;
    for (let i = 0; i < cols; i++) {
      const x = (i + 0.5) * step;
      if (insideModule(x, y, shape) && insideModule(x - inset, y, shape) && insideModule(x + inset, y, shape)) {
        tmpX[count] = x;
        tmpY[count] = y;
        count++;
      }
    }
  }
  return { step, rows, dotR, count, xs: tmpX.slice(0, count), ys: tmpY.slice(0, count) };
}
