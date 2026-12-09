// soos-remote start-up brand reveal (GitHub #709 PR 3; ADR 2026-12-07 "Start-Up Brand Reveal
// (V17 "Pinwheel Exit") in soos-gui and the soos-remote Web App"; Docs/UI_MOTION.md section 12;
// architect spec AI/architect_spec_brand_reveal.md section 3).
//
// A copy of prototype V17 "Pinwheel exit" (Docs/prototypes/brand_reveal_prototype.html) drawn on
// one aria-hidden canvas over the app: the wordmark contours unroll from the centre with neon
// trails, fill and take a pink sheen; the star is traced, filled and takes a white sheen; the
// wordmark switches off like a CRT, the star winds back, unfolds its two missing blades and spins
// and zooms through as one four-blade window onto the app with a thin pink rim; the cards settle
// forward in light 3D, then a glint runs round the status tile and a sweep crosses the state
// line. The timeline, the contours and the constants are the ones of crates/brand-reveal (the
// Rust port used by soos-gui), copied verbatim.
//
// Truth first: the app is built and its state written underneath from the first frame; the
// overlay never draws text and never reads the app state. Reduced motion, a hidden page or a
// missing canvas feature create nothing. A press, a tap, a key or the wheel skips; the skip
// gesture never reaches the app. Every frame runs in try/catch, a 12 s timer ends everything,
// and the teardown removes every listener, timer, inline style and the canvas. The script runs
// once per load: a page restored from the back-forward cache replays nothing.
(() => {
  "use strict";

  // ---------- timeline constants (crates/brand-reveal/src/timeline.rs) ----------
  const REVEAL_TOTAL_S = 9.5;
  const INTRO_SPEED = 1.25;
  const EXIT_START_S = 6.4;
  const LOGO_SIDE_FRACTION = 0.6;
  const WORDMARK_WIDTH_FRACTION = 1752.0 / 2000.0;
  const INTRO_ZOOM_FROM = 0.9;
  const BLOCK_DEPTH_PX = 90.0;
  const PERSPECTIVE_PX = 1500.0;
  const ZOOM_MAX = 40.0;
  const TRAIL_SAMPLES = 34;
  const MAX_STEP_S = 0.05;
  const CENTRE_GLOW_RADIUS_PX = 26.0;
  const BLOCK_DISTANCE_SCALE = 680.0 / 1120.0;
  // Prototype local time at which the exit starts, local length of the intro zoom, and the gap
  // the four-blade window keeps behind the pink star (private constants of timeline.rs).
  const LOCAL_EXIT = 8.0;
  const LOCAL_INTRO_ZOOM = 7.4;
  const WINDOW_MARGIN = 0.05;

  // ---------- geometry constants (crates/brand-reveal/src/geometry.rs) ----------
  const WORDMARK_SIZE = [1752.0, 219.0];
  const WORDMARK_CENTRE = [876.0, 109.5];
  const STAR_SIDE = 296.0;
  // The V17 wordmark union contours "S + O" and "O + S" (outer contour and counter each), every
  // outer contour starting at the centre of the wordmark.
  const WORDMARK_CONTOURS = [
    "M876 109.5H821.25C851.488 109.5 876 134.012 876 164.25C876 194.488 851.488 219 821.25 219H492.75C462.512 219 438 194.488 438 164.25V191.625C438 206.744 425.744 219 410.625 219H0V109.5H54.75V164.25H238.97C251.223 164.25 254.228 147.195 242.713 143.008L0 54.75V27.375C0 12.2562 12.2562 0 27.375 0H438V54.75C438 24.5124 462.512 0 492.75 0H821.25C851.488 0 876 24.5124 876 54.75Z",
    "M821.25 164.25V82.125C821.25 67.0062 808.994 54.75 793.875 54.75H520.125C505.006 54.75 492.75 67.0062 492.75 82.125V109.5H383.25V54.75H199.03C186.778 54.7502 183.773 71.805 195.287 75.9924L438 164.25Z",
    "M876 109.5H930.75C900.512 109.5 876 84.988 876 54.75C876 24.512 900.512 0 930.75 0H1259.25C1289.488 0 1314 24.512 1314 54.75V27.375C1314 12.256 1326.256 0 1341.375 0H1752V109.5H1697.25V54.75H1513.03C1500.777 54.75 1497.772 71.805 1509.287 75.992L1752 164.25V191.625C1752 206.7438 1739.7438 219 1724.625 219H1314V164.25C1314 194.4876 1289.488 219 1259.25 219H930.75C900.512 219 876 194.4876 876 164.25Z",
    "M930.75 54.75V136.875C930.75 151.9938 943.006 164.25 958.125 164.25H1231.875C1246.994 164.25 1259.25 151.9938 1259.25 136.875V109.5H1368.75V164.25H1552.97C1565.222 164.2498 1568.227 147.195 1556.713 143.0076L1314 54.75Z"
  ];
  // The two star blades, each starting at the centre (148, 148); the second is the half-turn of
  // the first.
  const STAR_CONTOURS = [
    "M148 148V0C148 81.7381 214.262 148 296 148Z",
    "M148 148V296C148 214.262 81.7381 148 0 148Z"
  ];
  // Only the two curved edges of the window carry the pink rim (prototype starCurves).
  const STAR_CURVED_EDGES = "M148 0C148 81.7381 214.262 148 296 148M148 296C148 214.262 81.7381 148 0 148";
  // Where the two unroll fronts of each wordmark contour meet (every contour unrolls from its
  // path start).
  const WORDMARK_UNROLL_END_POINTS = [[0.0, 164.25], [199.03, 54.75], [1752.0, 54.75], [1552.97, 164.25]];
  // The wordmark contours that carry laser trails (the two outer contours).
  const LASER_CONTOURS = [0, 2];
  const WORD_TRAIL_STEP = 5.5;
  const STAR_TRAIL_STEP = 0.8;

  // ---------- soos-gui and web-only values ----------
  // Hard cap of the overlay in wall-clock seconds (crates/gui/src/reveal.rs).
  const REVEAL_HARD_CAP_S = 12.0;
  // Step 12 tilt maxima of V17 (prototype flowGuiIn), degrees.
  const TILT_MAX_Y_DEG = 11;
  const TILT_MAX_X_DEG = 9;
  // A skipped gesture is swallowed until its click, or this long after its release.
  const GESTURE_END_MS = 600;
  // Backing store bounds of the canvas.
  const MAX_DPR = 2;
  const MAX_BACKING_PIXELS = 2048 * 2048;
  // Segments per cubic when the contours are flattened (crates/gui/src/reveal.rs).
  const SEGMENTS_PER_CUBIC = 16;
  // Step 13 glint (prototype drawGuiFx): sample step, glow and core widths, corner segments.
  const GLINT_STEP_PX = 2.4;
  const GLINT_GLOW_W = 7;
  const GLINT_CORE_W = 2.2;
  const GLINT_CORNER_SEGMENTS = 8;
  const GLINT_POINTS = 4 * (GLINT_CORNER_SEGMENTS + 1) + 2;
  // Step 13 state-line sweep (prototype g-sweep): band width and its peak colour.
  const SWEEP_BAND_PX = 160;
  // Laser widths (Docs/UI_MOTION.md 12.3).
  const LASER_GLOW_W = 7;
  const LINE_W = 1.6;
  // Skew of the sheen strips: skewX(-20deg).
  const SHEEN_SKEW = Math.tan((-20 * Math.PI) / 180);

  const SPLASH_LIGHT = "#0047BB";
  const SPLASH_DARK = "#101820";
  const WHITE_MARK = "#EDF1FF";
  const PINK = "#E59BDC";
  const LASER_TINT = [190, 215, 255];
  const STAR_LASER_TINT = [244, 184, 236];

  const BLOCK_SELECTORS =
    "section.status > .stat-tile, section.status > .card, main.page > .card:not([hidden]), .tour:not([hidden])";
  const TILE_SELECTOR = ".stat-tile";
  const STATE_SELECTOR = ".stat-tile .state";
  const SWALLOWED = ["pointerdown", "pointerup", "pointercancel", "click", "touchstart", "touchend", "keydown", "keyup", "wheel"];
  const MODIFIER_KEYS = ["Shift", "Control", "Alt", "Meta"];
  const LISTEN = { capture: true, passive: false };

  // ---------- early returns: nothing is created ----------
  if (typeof matchMedia !== "function") {
    return;
  }
  const reduceQuery = matchMedia("(prefers-reduced-motion: reduce)");
  if (reduceQuery.matches) {
    return;
  }
  if (document.visibilityState === "hidden" || !document.body) {
    return;
  }
  if (typeof requestAnimationFrame !== "function" || typeof cancelAnimationFrame !== "function") {
    return;
  }
  if (typeof Path2D !== "function") {
    return;
  }
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    return;
  }
  const darkQuery = matchMedia("(prefers-color-scheme: dark)");

  // ---------- state ----------
  let done = false;
  let skipped = false;
  let raf = 0;
  let capTimer = 0;
  let gestureTimer = 0;
  let skipKey = "";
  let elapsed = 0;
  let last = 0;
  let viewW = 0;
  let viewH = 0;
  let ratio = 1;
  let blocksTaken = false;
  const blocks = [];
  let reduceListening = false;

  // ---------- easing and timeline (port of timeline.rs) ----------
  const unit = (x) => (x > 0 ? (x < 1 ? x : 1) : 0);
  const lerp = (a, b, k) => a + (b - a) * k;
  const seg = (t, a, b) => unit((t - a) / (b - a));
  const ease = (x) => {
    const v = unit(x);
    return v < 0.5 ? 4 * v * v * v : 1 - Math.pow(2 - 2 * v, 3) / 2;
  };
  const cubic = (x) => {
    const v = unit(x);
    return 1 - Math.pow(1 - v, 3);
  };
  const wrap = (a, n) => {
    const r = ((a % n) + n) % n;
    return Number.isFinite(r) ? r : 0;
  };
  const localTime = (t) => (t < EXIT_START_S ? t * INTRO_SPEED : t - EXIT_START_S + LOCAL_EXIT);

  // Every animated value of one instant (RevealFrame of timeline.rs), written in place.
  const F = {
    t: 0, logoZoom: 1, wordTrace: 0, wordFill: 0, wordLines: 0, wordSheen: 0, starTrace: 0,
    starLines: 0, starFill: 0, starSheen: 0, wordmarkScaleX: 1, wordmarkScaleY: 1,
    wordmarkVisible: true, starWindDeg: 0, starAngleDeg: 0, starScale: 1, unfoldScale: 0,
    windowScale: 0, rimAlpha: 1, centreGlow: 0, cover: true, glint: 0, sweep: 0, exit: -1
  };

  function frameAt(time) {
    const t = time > 0 ? (time < REVEAL_TOTAL_S ? time : REVEAL_TOTAL_S) : 0;
    const l = localTime(t);
    const u = t - EXIT_START_S;
    F.t = t;
    F.exit = u;
    F.wordmarkScaleY = u < 0 ? 1 : lerp(1, 0.012, ease(seg(u, 0, 0.28)));
    F.wordmarkScaleX = u < 0 ? 1 : Math.max(0, 1 - Math.pow(seg(u, 0.24, 0.46), 2.2));
    const wind = -10 * cubic(seg(u, 0.18, 0.45));
    const p = seg(u, 0.45, 1.6);
    const spinning = u >= 0.45;
    const k1 = spinning ? Math.pow(ZOOM_MAX, Math.pow(p, 2.1)) : 1;
    F.starWindDeg = wind;
    F.starAngleDeg = wind + 135 * ease(p);
    F.starScale = k1;
    F.unfoldScale = spinning ? k1 * cubic(seg(u, 0.45, 0.8)) : 0;
    F.windowScale = spinning ? Math.max(0, Math.min(k1 * cubic(seg(u, 0.5, 0.95)), k1 - WINDOW_MARGIN)) : 0;
    F.centreGlow = u > 0.36 && u < 0.68 ? Math.max(0, Math.sin(Math.PI * seg(u, 0.36, 0.68))) : 0;
    F.logoZoom = lerp(INTRO_ZOOM_FROM, 1, cubic(seg(l, 0, LOCAL_INTRO_ZOOM)));
    F.wordTrace = ease(seg(l, 1.1, 3.4));
    F.wordFill = ease(seg(l, 3.0, 4.0));
    F.wordLines = 1 - seg(l, 3.4, 4.2);
    F.wordSheen = ease(seg(l, 3.9, 5.0));
    F.starTrace = ease(seg(l, 4.4, 5.9));
    F.starLines = l < 4.4 ? 0 : 1 - seg(l, 6.0, 6.7);
    F.starFill = ease(seg(l, 5.6, 6.5));
    F.starSheen = ease(seg(l, 6.3, 7.2));
    F.wordmarkVisible = u < 0.46;
    F.rimAlpha = 1 - seg(u, 0.85, 1.3);
    F.cover = p < 1;
    F.glint = ease(seg(u, 1.75, 2.9));
    F.sweep = seg(u, 1.85, 2.55);
    return F;
  }

  // Step 12 settle of a block: 0 = deep, 1 = flat (block_settle of timeline.rs).
  function blockSettle(t, distanceNorm) {
    const d = distanceNorm > 0 ? Math.min(distanceNorm, 1.0e6) : 0;
    return unit(cubic(seg(t - EXIT_START_S, 0.45, 1.55 + 0.55 * d)));
  }

  // ---------- contours (port of geometry.rs: flatten, lengths, unroll, trails) ----------
  // Flattens absolute path data (M, L, H, V, C, Z) into one closed polyline of [x, y] pairs.
  function flatten(path) {
    const out = [];
    const args = [];
    let cmd = "";
    let token = "";
    let curX = 0;
    let curY = 0;
    let firstX = 0;
    let firstY = 0;
    let started = false;
    const push = (x, y) => {
      out.push(x, y);
      curX = x;
      curY = y;
    };
    const apply = () => {
      if (cmd === "M" || cmd === "L") {
        for (let i = 0; i + 1 < args.length; i += 2) {
          if (cmd === "M" && i === 0 && !started) {
            firstX = args[i];
            firstY = args[i + 1];
            started = true;
          }
          push(args[i], args[i + 1]);
        }
      } else if (cmd === "H") {
        for (const x of args) {
          push(x, curY);
        }
      } else if (cmd === "V") {
        for (const y of args) {
          push(curX, y);
        }
      } else if (cmd === "C") {
        for (let i = 0; i + 5 < args.length; i += 6) {
          const x0 = curX;
          const y0 = curY;
          for (let k = 1; k <= SEGMENTS_PER_CUBIC; k += 1) {
            const s = k / SEGMENTS_PER_CUBIC;
            const m = 1 - s;
            const a = m * m * m;
            const b = 3 * m * m * s;
            const c = 3 * m * s * s;
            const d = s * s * s;
            out.push(
              a * x0 + b * args[i] + c * args[i + 2] + d * args[i + 4],
              a * y0 + b * args[i + 1] + c * args[i + 3] + d * args[i + 5]
            );
          }
          curX = args[i + 4];
          curY = args[i + 5];
        }
      } else if (cmd === "Z") {
        push(firstX, firstY);
      }
      args.length = 0;
    };
    const flush = () => {
      if (token !== "") {
        args.push(Number(token));
        token = "";
      }
    };
    for (let i = 0; i < path.length; i += 1) {
      const ch = path.charAt(i);
      if ("MLHVCZ".indexOf(ch) >= 0) {
        flush();
        apply();
        cmd = ch;
      } else if (ch === " " || ch === ",") {
        flush();
      } else if (ch === "-" && token !== "" && token.charAt(token.length - 1) !== "e") {
        flush();
        token = ch;
      } else {
        token += ch;
      }
    }
    flush();
    apply();
    const n = out.length;
    if (n < 2 || out[n - 2] !== firstX || out[n - 1] !== firstY) {
      out.push(firstX, firstY);
    }
    return Float64Array.from(out);
  }

  // One flattened contour with the cumulative arc length at each vertex.
  function contour(path) {
    const pts = flatten(path);
    const count = pts.length / 2;
    const cum = new Float64Array(count);
    for (let i = 1; i < count; i += 1) {
      cum[i] = cum[i - 1] + Math.hypot(pts[2 * i] - pts[2 * i - 2], pts[2 * i + 1] - pts[2 * i - 1]);
    }
    return { pts, cum, count, len: count > 0 ? cum[count - 1] : 0 };
  }

  // Point at arc length s (clamped to [0, L]) of contour c, written into out[o], out[o + 1].
  function pointAt(c, s, out, o) {
    const len = c.len;
    if (!(len > 0)) {
      out[o] = c.count > 0 ? c.pts[0] : 0;
      out[o + 1] = c.count > 0 ? c.pts[1] : 0;
      return;
    }
    const at = s > 0 ? (s < len ? s : len) : 0;
    let lo = 0;
    let hi = c.count - 1;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (c.cum[mid] < at) {
        lo = mid;
      } else {
        hi = mid;
      }
    }
    const span = c.cum[hi] - c.cum[lo];
    const k = span > 0 ? (at - c.cum[lo]) / span : 0;
    out[o] = c.pts[2 * lo] + (c.pts[2 * hi] - c.pts[2 * lo]) * k;
    out[o + 1] = c.pts[2 * lo + 1] + (c.pts[2 * hi + 1] - c.pts[2 * lo + 1]) * k;
  }

  // Arc length of the contour point nearest (x, y) (length_at_point of geometry.rs).
  function lengthAtPoint(c, x, y) {
    let best = 0;
    let bestD = Infinity;
    for (let i = 1; i < c.count; i += 1) {
      const ax = c.pts[2 * i - 2];
      const ay = c.pts[2 * i - 1];
      const dx = c.pts[2 * i] - ax;
      const dy = c.pts[2 * i + 1] - ay;
      const len2 = dx * dx + dy * dy;
      const k = len2 > 0 ? unit(((x - ax) * dx + (y - ay) * dy) / len2) : 0;
      const qx = ax + dx * k;
      const qy = ay + dy * k;
      const d = (qx - x) * (qx - x) + (qy - y) * (qy - y);
      if (d < bestD) {
        bestD = d;
        best = c.cum[i - 1] + Math.sqrt(len2) * k;
      }
    }
    return Number.isFinite(best) ? best : 0;
  }

  // The two fronts of a contour unrolling both ways from `start` until they meet at `end`
  // (unroll of geometry.rs): [at, back, travelled] of the forward then the backward front.
  function unroll(len, start, end, q, out) {
    const d1 = wrap(end - start, len) > 0 ? wrap(end - start, len) : len;
    const d2 = len - d1;
    const k = unit(q);
    out[0] = wrap(start + k * d1, len);
    out[1] = -1;
    out[2] = k * d1;
    out[3] = wrap(start - k * d2, len);
    out[4] = 1;
    out[5] = k * d2;
  }

  // ---------- the overlay ----------
  // Current affine map from contour units to CSS pixels: X = a x + c y + e, Y = b x + d y + f.
  const M = new Float64Array(6);
  const P = new Float64Array(2);
  const fronts = new Float64Array(6);
  const trailPts = new Float64Array((TRAIL_SAMPLES + 1) * 2);
  const glintPath = { pts: new Float64Array(GLINT_POINTS * 2), cum: new Float64Array(GLINT_POINTS), count: GLINT_POINTS, len: 0 };
  let wordmark = null;
  let wordmarkEnds = null;
  let star = null;
  let wordmarkPath = null;
  let starPath = null;
  let starCurves = null;

  const mapX = (x, y) => M[0] * x + M[2] * y + M[4];
  const mapY = (x, y) => M[1] * x + M[3] * y + M[5];

  function setMap(a, b, c, d, e, f) {
    M[0] = a;
    M[1] = b;
    M[2] = c;
    M[3] = d;
    M[4] = e;
    M[5] = f;
  }

  // The canvas transform equal to the current map (contour units to backing pixels).
  function applyMap() {
    ctx.setTransform(ratio * M[0], ratio * M[1], ratio * M[2], ratio * M[3], ratio * M[4], ratio * M[5]);
  }

  // CSS pixels to backing pixels.
  function applyPixels() {
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  }

  // Traces the part of contour c from arc length `from`, `len` long, through the current map.
  function traceArc(c, from, len) {
    if (!(c.len > 0 && len > 0)) {
      return;
    }
    const start = wrap(from, c.len);
    const end = start + Math.min(len, c.len);
    pointAt(c, start, P, 0);
    ctx.moveTo(mapX(P[0], P[1]), mapY(P[0], P[1]));
    for (let lap = 0; lap < 2; lap += 1) {
      for (let i = 1; i < c.count; i += 1) {
        const walked = lap * c.len + c.cum[i];
        if (walked > start && walked < end) {
          const x = c.pts[2 * i];
          const y = c.pts[2 * i + 1];
          ctx.lineTo(mapX(x, y), mapY(x, y));
        }
      }
    }
    pointAt(c, end >= c.len ? end - c.len : end, P, 0);
    ctx.lineTo(mapX(P[0], P[1]), mapY(P[0], P[1]));
  }

  // A neon trail behind a front (prototype drawLaser): TRAIL_SAMPLES segments fading out, a
  // glow under a white core, mapped through the current map; drawn with "lighter".
  function drawTrail(c, at, back, travelled, step, tint, glowW, coreW, glowA, coreA, glowRgb, coreRgb) {
    for (let j = 0; j <= TRAIL_SAMPLES; j += 1) {
      pointAt(c, wrap(at + back * Math.min(j * step, travelled), c.len), P, 0);
      trailPts[2 * j] = mapX(P[0], P[1]);
      trailPts[2 * j + 1] = mapY(P[0], P[1]);
    }
    const g = glowRgb || tint;
    for (let j = 0; j < TRAIL_SAMPLES; j += 1) {
      const fade = 1 - j / TRAIL_SAMPLES;
      ctx.beginPath();
      ctx.moveTo(trailPts[2 * j], trailPts[2 * j + 1]);
      ctx.lineTo(trailPts[2 * j + 2], trailPts[2 * j + 3]);
      ctx.strokeStyle = `rgba(${g[0]},${g[1]},${g[2]},${glowA * fade})`;
      ctx.lineWidth = glowW;
      ctx.stroke();
      ctx.strokeStyle = `rgba(${coreRgb[0]},${coreRgb[1]},${coreRgb[2]},${coreA * Math.pow(fade, 1.5)})`;
      ctx.lineWidth = coreW;
      ctx.stroke();
    }
  }

  // A sheen strip (prototype sheen and sheenW): a skewed band with a 0 - peak - 0 gradient,
  // clipped to `clipPath` in the current map.
  function drawSheen(clipPath, fillRule, x, y, width, height, rgb, peak) {
    ctx.save();
    applyMap();
    ctx.clip(clipPath, fillRule);
    ctx.transform(1, 0, SHEEN_SKEW, 1, 0, 0);
    const gradient = ctx.createLinearGradient(x, 0, x + width, 0);
    gradient.addColorStop(0, `rgba(${rgb},0)`);
    gradient.addColorStop(0.5, `rgba(${rgb},${peak})`);
    gradient.addColorStop(1, `rgba(${rgb},0)`);
    ctx.fillStyle = gradient;
    ctx.fillRect(x, y, width, height);
    ctx.restore();
  }

  // Steps 5 and 6: the logo star (fill, white sheen, traced contours), wound back in step 9.
  function drawLogoStar(cx, cy, logo) {
    const s = logo / STAR_SIDE;
    const angle = (F.starWindDeg * Math.PI) / 180;
    const cos = Math.cos(angle) * s;
    const sin = Math.sin(angle) * s;
    const h = STAR_SIDE / 2;
    setMap(cos, sin, -sin, cos, cx - h * cos + h * sin, cy - h * sin - h * cos);
    if (F.starFill > 0) {
      applyMap();
      ctx.globalAlpha = F.starFill;
      ctx.fillStyle = PINK;
      ctx.fill(starPath);
      ctx.globalAlpha = 1;
    }
    if (F.starSheen > 0 && F.starSheen < 1) {
      drawSheen(starPath, "nonzero", -120 + 540 * F.starSheen, -20, 80, 336, "255,255,255", 0.75);
    }
    if (F.starLines > 0 && F.starTrace > 0) {
      applyPixels();
      ctx.globalAlpha = F.starLines;
      ctx.strokeStyle = PINK;
      ctx.lineWidth = LINE_W;
      ctx.beginPath();
      for (const c of star) {
        traceArc(c, 0, c.len * F.starTrace);
      }
      ctx.stroke();
      ctx.globalAlpha = 1;
    }
  }

  // Steps 2 to 4 and 8: the wordmark (fill, unrolled contours, pink sheen), CRT switch-off.
  function setWordmarkMap(cx, cy, logo, sx, sy) {
    const k = (logo * WORDMARK_WIDTH_FRACTION) / WORDMARK_SIZE[0];
    const a = k * sx;
    const d = k * sy;
    setMap(a, 0, 0, d, cx - WORDMARK_CENTRE[0] * a, cy - WORDMARK_CENTRE[1] * d);
  }

  function drawWordmark(cx, cy, logo) {
    setWordmarkMap(cx, cy, logo, F.wordmarkScaleX, F.wordmarkScaleY);
    if (F.wordFill > 0) {
      applyMap();
      ctx.globalAlpha = F.wordFill;
      ctx.fillStyle = WHITE_MARK;
      ctx.fill(wordmarkPath, "evenodd");
      ctx.globalAlpha = 1;
    }
    if (F.wordLines > 0 && F.wordTrace > 0) {
      applyPixels();
      ctx.globalAlpha = F.wordLines;
      ctx.strokeStyle = WHITE_MARK;
      ctx.lineWidth = LINE_W;
      ctx.beginPath();
      for (let i = 0; i < wordmark.length; i += 1) {
        const c = wordmark[i];
        unroll(c.len, 0, wordmarkEnds[i], F.wordTrace, fronts);
        traceArc(c, fronts[3], fronts[2] + fronts[5]);
      }
      ctx.stroke();
      ctx.globalAlpha = 1;
    }
    if (F.wordSheen > 0 && F.wordSheen < 1) {
      drawSheen(wordmarkPath, "evenodd", -300 + 2400 * F.wordSheen, -40, 360, 300, "229,155,220", 0.85);
    }
  }

  // Steps 2 and 5: the laser trails behind every tracing front.
  function drawLasers(cx, cy, logo) {
    applyPixels();
    ctx.globalCompositeOperation = "lighter";
    ctx.lineCap = "round";
    if (F.wordTrace > 0 && F.wordTrace < 1 && F.wordmarkVisible) {
      setWordmarkMap(cx, cy, logo, 1, 1);
      for (const index of LASER_CONTOURS) {
        const c = wordmark[index];
        unroll(c.len, 0, wordmarkEnds[index], F.wordTrace, fronts);
        for (let f = 0; f < 2; f += 1) {
          drawTrail(c, fronts[3 * f], fronts[3 * f + 1], fronts[3 * f + 2], WORD_TRAIL_STEP, LASER_TINT,
            LASER_GLOW_W, LINE_W, 0.16, 0.9, null, [255, 255, 255]);
        }
      }
    }
    if (F.starTrace > 0 && F.starTrace < 1 && F.exit < 0.45) {
      const s = logo / STAR_SIDE;
      const h = STAR_SIDE / 2;
      setMap(s, 0, 0, s, cx - h * s, cy - h * s);
      for (const c of star) {
        const at = c.len * F.starTrace;
        drawTrail(c, at, -1, at, STAR_TRAIL_STEP, STAR_LASER_TINT, LASER_GLOW_W, LINE_W, 0.16, 0.9, null, [255, 255, 255]);
      }
    }
    ctx.globalCompositeOperation = "source-over";
    ctx.lineCap = "butt";
  }

  // Steps 9 to 11 (prototype renderPinwheel): the pink star and its two unfolded blades, the
  // four-blade window cut through them onto the app, and the pink rim on its curved edges.
  function drawPinwheel(cx, cy, logo) {
    const unitPx = logo / STAR_SIDE;
    const place = (k, extra) => {
      applyPixels();
      ctx.translate(cx, cy);
      ctx.rotate(((F.starAngleDeg + extra) * Math.PI) / 180);
      ctx.scale(unitPx * k, unitPx * k);
      ctx.translate(-STAR_SIDE / 2, -STAR_SIDE / 2);
    };
    ctx.fillStyle = PINK;
    ctx.strokeStyle = PINK;
    const pinks = [F.starScale, F.unfoldScale];
    for (let i = 0; i < 2; i += 1) {
      const k = pinks[i];
      if (k > 0) {
        place(k, 90 * i);
        ctx.fill(starPath);
        ctx.lineWidth = 1.5 / (unitPx * k);
        ctx.stroke(starPath);
      }
    }
    const kw = F.windowScale;
    if (kw > 0) {
      ctx.globalCompositeOperation = "destination-out";
      for (let i = 0; i < 2; i += 1) {
        place(kw, 90 * i);
        ctx.fill(starPath);
        ctx.lineWidth = 3 / (unitPx * kw);
        ctx.stroke(starPath);
      }
      ctx.globalCompositeOperation = "source-over";
      if (F.rimAlpha > 0) {
        ctx.strokeStyle = `rgba(229,155,220,${0.9 * F.rimAlpha})`;
        for (let i = 0; i < 2; i += 1) {
          place(kw, 90 * i);
          ctx.lineWidth = 2 / (unitPx * kw);
          ctx.stroke(starCurves);
        }
      }
    }
  }

  // The centre glow of the spin start (prototype drawPinDot).
  function drawCentreGlow(cx, cy) {
    const dot = F.centreGlow;
    if (!(dot > 0)) {
      return;
    }
    applyPixels();
    ctx.globalCompositeOperation = "lighter";
    const r = CENTRE_GLOW_RADIUS_PX * dot;
    const gradient = ctx.createRadialGradient(cx, cy, 0, cx, cy, r);
    gradient.addColorStop(0, `rgba(255,255,255,${dot})`);
    gradient.addColorStop(0.3, `rgba(190,215,255,${0.5 * dot})`);
    gradient.addColorStop(1, "rgba(190,215,255,0)");
    ctx.fillStyle = gradient;
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, 7);
    ctx.fill();
    ctx.globalCompositeOperation = "source-over";
  }

  // The rounded rectangle of the glint target from its top centre, clockwise (prototype rr).
  function buildGlintPath(rect, radius) {
    const r = Math.max(0, Math.min(radius, rect.width / 2, rect.height / 2));
    const pts = glintPath.pts;
    let n = 0;
    const put = (x, y) => {
      pts[2 * n] = x;
      pts[2 * n + 1] = y;
      n += 1;
    };
    const corner = (ox, oy, from) => {
      for (let k = 0; k <= GLINT_CORNER_SEGMENTS; k += 1) {
        const a = from + (k / GLINT_CORNER_SEGMENTS) * (Math.PI / 2);
        put(ox + r * Math.cos(a), oy + r * Math.sin(a));
      }
    };
    const left = rect.left;
    const top = rect.top;
    const right = rect.left + rect.width;
    const bottom = rect.top + rect.height;
    put(left + rect.width / 2, top);
    corner(right - r, top + r, -Math.PI / 2);
    corner(right - r, bottom - r, 0);
    corner(left + r, bottom - r, Math.PI / 2);
    corner(left + r, top + r, Math.PI);
    put(left + rect.width / 2, top);
    glintPath.cum[0] = 0;
    for (let i = 1; i < GLINT_POINTS; i += 1) {
      glintPath.cum[i] = glintPath.cum[i - 1] + Math.hypot(pts[2 * i] - pts[2 * i - 2], pts[2 * i + 1] - pts[2 * i - 1]);
    }
    glintPath.len = glintPath.cum[GLINT_POINTS - 1];
  }

  // Step 13 (owner answer Q2): a laser glint round the status tile from its top centre, both
  // ways, and a light sweep across the state line. Both follow the live rectangles; neither
  // reads the state nor draws any text.
  function drawStartUp() {
    const q = F.glint;
    const tile = q > 0 && q < 1 ? document.querySelector(TILE_SELECTOR) : null;
    if (tile) {
      const rect = tile.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        buildGlintPath(rect, parseFloat(getComputedStyle(tile).borderTopLeftRadius) || 0);
        const len = glintPath.len;
        const half = (q * len) / 2;
        const dark = darkQuery.matches;
        applyPixels();
        setMap(1, 0, 0, 1, 0, 0);
        ctx.globalCompositeOperation = dark ? "lighter" : "source-over";
        ctx.lineCap = "round";
        const glow = dark ? LASER_TINT : [0, 71, 187];
        const core = dark ? [255, 255, 255] : [70, 140, 255];
        const glowA = dark ? 0.16 : 0.12;
        const coreA = dark ? 0.9 : 0.95;
        drawTrail(glintPath, half, -1, half, GLINT_STEP_PX, glow, GLINT_GLOW_W, GLINT_CORE_W, glowA, coreA, glow, core);
        drawTrail(glintPath, wrap(-half, len), 1, half, GLINT_STEP_PX, glow, GLINT_GLOW_W, GLINT_CORE_W, glowA, coreA, glow, core);
        ctx.globalCompositeOperation = "source-over";
        ctx.lineCap = "butt";
      }
    }
    const sw = F.sweep;
    const line = sw > 0 && sw < 1 ? document.querySelector(STATE_SELECTOR) : null;
    if (line) {
      const rect = line.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        const x = rect.left - SWEEP_BAND_PX + ease(sw) * (rect.width + SWEEP_BAND_PX);
        applyPixels();
        ctx.save();
        ctx.beginPath();
        ctx.rect(rect.left, rect.top, rect.width, rect.height);
        ctx.clip();
        const gradient = ctx.createLinearGradient(x, 0, x + SWEEP_BAND_PX, 0);
        gradient.addColorStop(0, "rgba(110,155,234,0)");
        gradient.addColorStop(0.5, "rgba(110,155,234,0.25)");
        gradient.addColorStop(1, "rgba(110,155,234,0)");
        ctx.fillStyle = gradient;
        ctx.fillRect(x, rect.top, SWEEP_BAND_PX, rect.height);
        ctx.restore();
      }
    }
  }

  // One frame of the overlay at wall-clock t (prototype render, draw order of V17).
  function draw(t) {
    frameAt(t);
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalCompositeOperation = "source-over";
    ctx.globalAlpha = 1;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    if (!(viewW > 0 && viewH > 0)) {
      return;
    }
    const cx = viewW / 2;
    const cy = viewH / 2;
    const logo = Math.min(viewW, viewH) * LOGO_SIDE_FRACTION * F.logoZoom;
    if (F.cover) {
      ctx.fillStyle = darkQuery.matches ? SPLASH_DARK : SPLASH_LIGHT;
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      if (F.exit >= 0.45) {
        drawPinwheel(cx, cy, logo);
      } else {
        drawLogoStar(cx, cy, logo);
      }
      if (F.wordmarkVisible) {
        drawWordmark(cx, cy, logo);
      }
      drawLasers(cx, cy, logo);
    }
    drawCentreGlow(cx, cy);
    drawStartUp();
  }

  // ---------- step 12: the card blocks settle forward (prototype flowGuiIn, note N1) ----------
  // Snapshot of the visible blocks, once, at 6.85 s: each rotates about its own centre and is
  // projected about the shared vanishing point at the viewport centre.
  function takeBlocks() {
    blocksTaken = true;
    const nodes = document.querySelectorAll(BLOCK_SELECTORS);
    for (const el of nodes) {
      const rect = el.getBoundingClientRect();
      if (!(rect.width > 0 && rect.height > 0)) {
        continue;
      }
      if (rect.bottom <= 0 || rect.top >= viewH || rect.right <= 0 || rect.left >= viewW) {
        continue;
      }
      const ox = rect.left + rect.width / 2 - viewW / 2;
      const oy = rect.top + rect.height / 2 - viewH / 2;
      blocks.push({
        el,
        ox,
        oy,
        nx: Math.max(-1, Math.min(1, ox / (viewW / 2))),
        ny: Math.max(-1, Math.min(1, oy / (viewH / 2))),
        d: Math.hypot(ox, oy) / (BLOCK_DISTANCE_SCALE * viewW)
      });
      el.style.transition = "none";
      el.style.transformOrigin = `${viewW / 2 - rect.left}px ${viewH / 2 - rect.top}px`;
    }
  }

  function tiltBlocks(t) {
    for (const b of blocks) {
      const k = 1 - blockSettle(t, b.d);
      if (k > 0) {
        const rx = b.ny * TILT_MAX_X_DEG * k;
        const ry = -b.nx * TILT_MAX_Y_DEG * k;
        b.el.style.transform = `perspective(${PERSPECTIVE_PX}px) translate(${b.ox}px, ${b.oy}px) translateZ(${-BLOCK_DEPTH_PX * k}px) rotateX(${rx}deg) rotateY(${ry}deg) translate(${-b.ox}px, ${-b.oy}px)`;
      } else {
        b.el.style.transform = "";
      }
    }
  }

  // Clears every inline style step 12 wrote: transform and pivot, a reflow, then the
  // transition, so the cards' own transitions never animate the restore.
  function restoreBlocks() {
    if (blocks.length === 0) {
      return;
    }
    for (const b of blocks) {
      b.el.style.transform = "";
      b.el.style.transformOrigin = "";
    }
    // Forces a style and layout flush between the two writes.
    void blocks[0].el.offsetWidth;
    for (const b of blocks) {
      b.el.style.transition = "";
    }
    blocks.length = 0;
  }

  // ---------- frames ----------
  function frame() {
    raf = 0;
    if (done || skipped) {
      return;
    }
    try {
      const now = performance.now();
      const dt = (now - last) / 1000;
      last = now;
      elapsed += Math.min(dt > 0 ? dt : 0, MAX_STEP_S);
      if (elapsed >= REVEAL_TOTAL_S) {
        teardown();
        return;
      }
      if (elapsed - EXIT_START_S >= 0.45) {
        if (!blocksTaken) {
          takeBlocks();
        }
        tiltBlocks(elapsed);
      }
      draw(elapsed);
      raf = requestAnimationFrame(frame);
    } catch (error) {
      teardown();
    }
  }

  // Backing store: the viewport at the device pixel ratio, at most MAX_DPR and MAX_BACKING_PIXELS.
  function layout() {
    viewW = canvas.clientWidth || innerWidth || 0;
    viewH = canvas.clientHeight || innerHeight || 0;
    const area = Math.max(1, viewW * viewH);
    ratio = Math.min(MAX_DPR, devicePixelRatio || 1);
    if (area * ratio * ratio > MAX_BACKING_PIXELS) {
      ratio = Math.sqrt(MAX_BACKING_PIXELS / area);
    }
    canvas.width = Math.max(1, Math.floor(viewW * ratio));
    canvas.height = Math.max(1, Math.floor(viewH * ratio));
  }

  // ---------- skip, gesture end and teardown ----------
  // A skip shows the settled app at once: no more frames, the blocks restored, the canvas
  // cleared but kept (transparent) to swallow the rest of the gesture.
  function skip() {
    if (skipped || done) {
      return;
    }
    skipped = true;
    try {
      if (raf) {
        cancelAnimationFrame(raf);
        raf = 0;
      }
      restoreBlocks();
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, canvas.width, canvas.height);
    } catch (error) {
      teardown();
    }
  }

  function endGestureSoon() {
    clearTimeout(gestureTimer);
    gestureTimer = setTimeout(teardown, GESTURE_END_MS);
  }

  function onInput(event) {
    if (done) {
      return;
    }
    event.stopImmediatePropagation();
    // A shortcut (Ctrl, Meta or Alt held) keeps its default action; it never reaches the app.
    const combo = event.ctrlKey || event.metaKey || event.altKey;
    if (!(event.type === "keydown" && combo)) {
      event.preventDefault();
    }
    switch (event.type) {
      case "pointerdown":
      case "touchstart":
        skip();
        clearTimeout(gestureTimer);
        break;
      case "pointerup":
      case "pointercancel":
      case "touchend":
        if (skipped && skipKey === "") {
          endGestureSoon();
        }
        break;
      case "keydown":
        if (!skipped && MODIFIER_KEYS.indexOf(event.key) < 0) {
          skipKey = event.code || event.key || "key";
          skip();
          clearTimeout(gestureTimer);
        }
        break;
      case "keyup":
        if (skipped && skipKey !== "" && (event.code || event.key || "key") === skipKey) {
          endGestureSoon();
        }
        break;
      case "wheel":
        if (!skipped) {
          teardown();
        }
        break;
      case "click":
        // The click that ends a skipped press, or a lone click (assistive technologies).
        teardown();
        break;
      default:
        break;
    }
  }

  function onVisibility() {
    if (document.visibilityState === "hidden") {
      teardown();
    }
  }

  function onReduce() {
    if (reduceQuery.matches) {
      teardown();
    }
  }

  function onResize() {
    if (done) {
      return;
    }
    try {
      layout();
      if (!skipped) {
        draw(elapsed);
      }
    } catch (error) {
      teardown();
    }
  }

  // Removes everything; idempotent, each step on its own so an earlier failure skips nothing.
  function teardown() {
    if (done) {
      return;
    }
    done = true;
    try {
      if (raf) {
        cancelAnimationFrame(raf);
      }
    } catch (error) {
      raf = 0;
    }
    raf = 0;
    clearTimeout(capTimer);
    clearTimeout(gestureTimer);
    for (const type of SWALLOWED) {
      try {
        window.removeEventListener(type, onInput, LISTEN);
      } catch (error) {
        skipKey = "";
      }
    }
    try {
      window.removeEventListener("pagehide", teardown);
      window.removeEventListener("resize", onResize);
      document.removeEventListener("visibilitychange", onVisibility);
    } catch (error) {
      skipKey = "";
    }
    try {
      if (reduceListening) {
        if (typeof reduceQuery.removeEventListener === "function") {
          reduceQuery.removeEventListener("change", onReduce);
        } else {
          reduceQuery.removeListener(onReduce);
        }
      }
    } catch (error) {
      reduceListening = false;
    }
    try {
      restoreBlocks();
    } catch (error) {
      blocks.length = 0;
    }
    try {
      canvas.remove();
    } catch (error) {
      skipKey = "";
    }
  }

  // ---------- setup ----------
  try {
    capTimer = setTimeout(teardown, REVEAL_HARD_CAP_S * 1000);
    wordmark = WORDMARK_CONTOURS.map(contour);
    wordmarkEnds = wordmark.map((c, i) => lengthAtPoint(c, WORDMARK_UNROLL_END_POINTS[i][0], WORDMARK_UNROLL_END_POINTS[i][1]));
    star = STAR_CONTOURS.map(contour);
    wordmarkPath = new Path2D(WORDMARK_CONTOURS.join(""));
    starPath = new Path2D(STAR_CONTOURS.join(""));
    starCurves = new Path2D(STAR_CURVED_EDGES);

    canvas.className = "brand-reveal";
    canvas.setAttribute("aria-hidden", "true");
    canvas.style.position = "fixed";
    canvas.style.inset = "0";
    canvas.style.top = "0";
    canvas.style.left = "0";
    canvas.style.width = "100%";
    canvas.style.height = "100%";
    canvas.style.display = "block";
    canvas.style.zIndex = "1000";
    canvas.style.touchAction = "none";
    document.body.appendChild(canvas);

    for (const type of SWALLOWED) {
      window.addEventListener(type, onInput, LISTEN);
    }
    window.addEventListener("pagehide", teardown);
    window.addEventListener("resize", onResize);
    document.addEventListener("visibilitychange", onVisibility);
    if (typeof reduceQuery.addEventListener === "function") {
      reduceQuery.addEventListener("change", onReduce);
    } else {
      reduceQuery.addListener(onReduce);
    }
    reduceListening = true;

    layout();
    draw(0);
    last = performance.now();
    raf = requestAnimationFrame(frame);
  } catch (error) {
    teardown();
  }
})();
