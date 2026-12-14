// Scan effects (spec section 5.5, D6): a per-dot afterglow fed by a sweeping laser, sonar
// ripples from both eyes and data sparkles while scanning, and the burst ring of an unlock.
// Background only: the glow is applied to dots classified OFF at frame time, never to an eye
// dot. Reduced motion has none of them. Loops are bounded by the dot count (<= 6,400), the
// ripples (<= 8) and the sparks (<= 39).

import { T } from "./constants.mjs";

const MAX_SPARKS = 39;

export function createFx(count) {
  return { glow: new Float32Array(count), ripples: [], nextRipple: 0, sparks: 0 };
}

export function stepFx(sim, dt) {
  const fx = sim.fx;
  const glow = fx.glow;
  const xs = sim.grid.xs;
  const ys = sim.grid.ys;
  const n = glow.length;
  const now = sim.simT;
  const W = sim.W;
  const H = sim.H;
  const step = sim.grid.step;
  fx.sparks = 0;
  if (sim.reduced) {
    fx.ripples = [];
    glow.fill(0);
    return;
  }
  if (dt > 0) {
    const decay = Math.exp(-dt * 4.2);
    for (let i = 0; i < n; i++) glow[i] *= decay;
  }
  if (sim.mood === "scan") {
    const t = now - sim.moodStart;
    const bx = W * (0.5 - 0.5 * Math.cos((t / 950) * Math.PI));
    const bw = step * 1.8;
    for (let i = 0; i < n; i++) {
      const d = Math.abs(xs[i] - bx);
      if (d < bw) {
        const v = 1 - d / bw;
        if (v > glow[i]) glow[i] = v;
      }
    }
    if (now >= fx.nextRipple) {
      fx.ripples.push({ born: now, dur: T.ripple, burst: false });
      if (fx.ripples.length > 8) fx.ripples = fx.ripples.slice(fx.ripples.length - 8);
      fx.nextRipple = now + T.rippleEvery;
    }
    const sparks = Math.min(MAX_SPARKS, Math.round(n * 0.006));
    for (let k = 0; k < sparks; k++) {
      const i = Math.floor(sim.rng.next() * n);
      if (glow[i] < 0.4) glow[i] = 0.4;
    }
    fx.sparks = sparks;
  }
  const kept = [];
  for (let r = 0; r < fx.ripples.length && r < 8; r++) {
    const rp = fx.ripples[r];
    if (now - rp.born < rp.dur && now >= rp.born) kept.push(rp);
  }
  fx.ripples = kept;
  for (let r = 0; r < kept.length; r++) {
    const rp = kept[r];
    const a = (now - rp.born) / rp.dur;
    const rad = a * W * (rp.burst ? 0.75 : 0.55);
    const band = step * (rp.burst ? 2.2 : 1.3);
    const strength = (1 - a) * (rp.burst ? 1 : 0.7);
    const origins = rp.burst ? 1 : 2;
    for (let o = 0; o < origins; o++) {
      const ox = rp.burst ? W / 2 : W / 2 + (o === 0 ? -1 : 1) * H * 0.62;
      const oy = H / 2;
      for (let i = 0; i < n; i++) {
        const d = Math.abs(Math.hypot(xs[i] - ox, ys[i] - oy) - rad);
        if (d < band) {
          const v = strength * (1 - d / band);
          if (v > glow[i]) glow[i] = v;
        }
      }
    }
  }
}
