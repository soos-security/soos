// Module outline and LED dot grid. TDD red stubs.

export function moduleShape(W, H) { return { W, H }; }

export function insideModule(x, y, shape) { void x; void y; void shape; return true; }

export function dotGrid(W, H, density) {
  void W; void H; void density;
  return { step: 0, rows: 0, dotR: 0, count: 0, xs: new Float32Array(0), ys: new Float32Array(0) };
}
