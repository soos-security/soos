// Seeded randomness of the core (mulberry32), the only randomness of the eyes (spec section
// 5.1, C4). The reference history penalty multiplies the weight of a recent pick by 0.08.

export function createRng(seed) {
  let a = Number.isFinite(seed) ? seed >>> 0 : 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  return {
    next,
    range(lo, hi) {
      return lo + next() * (hi - lo);
    },
    pick(options, history) {
      const recent = Array.isArray(history) ? history : [];
      let total = 0;
      for (let i = 0; i < options.length; i++) total += weightOf(options[i], recent);
      if (!(total > 0)) return options.length > 0 ? options[0][0] : undefined;
      let r = next() * total;
      let last;
      for (let i = 0; i < options.length; i++) {
        const w = weightOf(options[i], recent);
        if (w <= 0) continue;
        last = options[i][0];
        r -= w;
        if (r < 0) return last;
      }
      return last;
    },
  };
}

function weightOf(option, recent) {
  const w = Number(option[1]);
  if (!(w > 0) || !Number.isFinite(w)) return 0;
  return recent.indexOf(option[0]) >= 0 ? w * 0.08 : w;
}
