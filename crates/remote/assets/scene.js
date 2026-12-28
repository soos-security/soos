/* Drawings and movements of the soos phone page (GitHub #921, spec
 * AI/architect_spec_phone_interface.md, measures of Docs/UI_MOTION.md section 14).
 *
 * The only file of the page that writes a style, always by script and never in the markup, so
 * the policy header needs no exception. It asks the network for nothing, stores nothing, writes
 * no text and never decides or shows a state of its own: it draws the state that app.js already
 * wrote. Two marked parts: the curtain (start-up) reads nothing of the app; the drawings read
 * the data attributes of their own elements. At rest no frame is asked for.
 */
"use strict";

(() => {
  const root = document.documentElement;
  const reduceQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
  const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
  const MAX_DPR = 2;
  const MAX_BACKING_PIXELS = 4 * 1024 * 1024;
  const EASE = "cubic-bezier(0.22, 1, 0.36, 1)";

  function clamp(x) {
    return x < 0 ? 0 : x > 1 ? 1 : x;
  }

  function easeOut(x) {
    return 1 - Math.pow(1 - x, 3);
  }

  function easeInOut(x) {
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  }

  // The backing store follows the box of the canvas; false while the canvas is not shown, or
  // when the phone has no memory left for it.
  function fit(canvas) {
    const size = canvas.clientWidth * canvas.clientHeight;
    if (size === 0) {
      return false;
    }
    const dpr = Math.min(MAX_DPR, window.devicePixelRatio || 1, Math.sqrt(MAX_BACKING_PIXELS / size));
    const w = Math.max(1, Math.round(canvas.clientWidth * dpr));
    const h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return canvas.getContext("2d") !== null;
  }

  // --- the curtain ---

  // Seconds, spec section 6.
  const REVEAL_HARD_CAP_S = 12.0;
  const MAX_STEP_S = 0.12;
  const LOGO_IN = [0.15, 0.45];
  const LOGO_FLIGHT = [1.1, 1.15];
  const LINE_DRAWN = [2.4, 0.6];
  const LIGHT_UP = [0.2, 0.95];
  const LIGHT_STEP_S = 0.06;
  const BANDS_FALL = [1.05, 1.55];
  const TILES_FROM_S = 1.85;
  const TILE_STEP_S = 0.15;
  const TEXT_LATER_S = 0.22;
  const FADE_S = 1.05;
  const LOGO_HEIGHT = 0.42;
  const LOGO_SCALE = 1.58;
  const GESTURE_END_MS = 600;
  const FADE_EASE = "cubic-bezier(0.4, 0, 0.4, 1)";
  const FLIGHT_EASE = "cubic-bezier(0.65, 0, 0.15, 1)";
  const SWALLOWED = ["pointerdown", "pointerup", "pointercancel", "click", "touchstart", "touchend", "keydown", "keyup", "wheel"];
  const MODIFIER_KEYS = ["Shift", "Control", "Alt", "Meta"];
  const LISTEN = { capture: true, passive: false };

  // The cascade: six strips a side of the desktop window (2559 x 1449), cut to 1199 wide.
  const VIEW_W = 1199;
  const VIEW_H = 1449;
  const STRIPS = 6;
  const STEPS = 24;
  const CENTRE_H = 2050;
  const DAY = ["#0047BB", "#E59BDC", "#EDF1FF", "rgba(255, 255, 255, 0.16)"];
  const NIGHT = ["#00317F", "#4D3563", "#1B2430", "rgba(255, 255, 255, 0.09)"];

  // The outer edge of each strip at rest, x from the left of the view box.
  const EDGES = [0, 1, 2, 3, 4, 5].map((i) => {
    const h = VIEW_H + 100 * i;
    const h1 = 0.39797 * h;
    const points = [];
    for (let j = 0; j <= STEPS; j += 1) {
      const q = j / STEPS;
      const a = 1 - q;
      const dx = -2700 * q * q;
      const dy = 3 * a * a * h1 + 6 * a * q * (h - h1);
      const n = Math.hypot(dx, dy) || 1;
      points.push([
        100 + 100 * i - 900 * q * q * q - (dy / n) * 100,
        3 * a * a * q * h1 + 3 * a * q * q * h + q * q * q * h + (dx / n) * 100,
      ]);
    }
    return points;
  });

  // `open`: 0 the bands stand straight, 1 they fall into their curves. `lit(n)`: how far the
  // light has climbed in the strip number n from the centre.
  function drawCascade(canvas, open, lit) {
    const ctx = canvas.getContext("2d");
    const w = canvas.width;
    const h = canvas.height;
    const sx = w / VIEW_W;
    const sy = h / VIEW_H;
    const colours = darkQuery.matches ? NIGHT : DAY;
    const sky = ctx.createLinearGradient(0, 0, 0, h);
    sky.addColorStop(0, colours[1]);
    sky.addColorStop(1, colours[0]);
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, w, h);
    ctx.lineWidth = w / Math.max(1, canvas.clientWidth);
    ctx.strokeStyle = colours[3];

    function strip(height, n) {
      const top = 1500 * (1 - lit(n));
      const fill = ctx.createLinearGradient(0, top * sy, 0, (top + height) * sy);
      fill.addColorStop(0, colours[0]);
      fill.addColorStop(0.67, colours[1]);
      fill.addColorStop(1, colours[2]);
      return fill;
    }

    [1, -1].forEach((side) => {
      for (let i = 0; i < STRIPS; i += 1) {
        const straight = 100 * i;
        ctx.fillStyle = strip(VIEW_H + 100 * i, STRIPS - i);
        ctx.beginPath();
        let edge = 0;
        EDGES[i].forEach(([x, y]) => {
          const px = (straight + (x - straight) * open) * sx;
          edge = side > 0 ? px : w - px;
          ctx.lineTo(edge, (y + ((y / (1349 + 100 * i)) * 1500 - y) * (1 - open)) * sy);
        });
        const middle = side > 0 ? 610 * sx : w - 610 * sx;
        ctx.lineTo(edge, 2200 * sy);
        ctx.lineTo(middle, 2200 * sy);
        ctx.lineTo(middle, 0);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();
      }
    });
    ctx.fillStyle = strip(CENTRE_H, 0);
    ctx.fillRect(500 * sx, 0, 199 * sx, h);
  }

  function drawBackground() {
    const canvas = document.querySelector(".cascade");
    try {
      if (canvas !== null && fit(canvas)) {
        drawCascade(canvas, 1, () => 1);
      }
    } catch (error) {
      // The page keeps its plain colour.
    }
  }

  // Playing: the curtain is on screen. After a skip it is gone, and only the rest of the
  // gesture that skipped it is still kept away from the page.
  let playing = false;
  let done = true;
  let clock = 0;
  let last = 0;
  let raf = 0;
  let capTimer = 0;
  let gestureTimer = 0;
  let skipKey = "";
  let parts = null;
  let risen = false;
  const animations = [];
  const waiting = [];

  function play(target, frames, at, easing, pseudo) {
    const animation = target.animate(frames, {
      delay: at[0] * 1000,
      duration: at[1] * 1000,
      easing: easing,
      fill: "both",
      pseudoElement: pseudo || null,
    });
    animation.pause();
    animations.push(animation);
  }

  // The logo is the one of the header: it only starts bigger and lower.
  function takeHeader() {
    const canvas = document.querySelector(".cascade");
    const logo = document.querySelector(".brand");
    const line = document.querySelector(".link-line");
    if (canvas === null || logo === null || line === null) {
      return null;
    }
    const box = logo.getBoundingClientRect();
    const drop = Math.round(window.innerHeight * LOGO_HEIGHT - box.top - box.height / 2);
    play(logo, [{ opacity: 0 }, { opacity: 1 }], LOGO_IN, "ease-out");
    play(logo, [{ transform: "translateY(" + drop + "px) scale(" + LOGO_SCALE + ")" }, { transform: "none" }], LOGO_FLIGHT, FLIGHT_EASE);
    play(line, [{ transform: "scaleX(0)" }, { transform: "scaleX(1)" }], LINE_DRAWN, EASE);
    root.setAttribute("data-curtain", "up");
    return canvas;
  }

  // The tiles of the screen shown at that moment: the glass first, then what it carries.
  function raiseTiles() {
    risen = true;
    const fade = [{ opacity: 0 }, { opacity: 1 }];
    const tiles = Array.from(document.querySelectorAll(".panel.is-open > .card")).filter((tile) => tile.offsetHeight > 0);
    tiles.forEach((tile, i) => {
      const at = TILES_FROM_S + i * TILE_STEP_S;
      play(tile, fade, [at, FADE_S], FADE_EASE, "::before");
      Array.from(tile.children).forEach((child) => {
        play(child, fade, [at + TEXT_LATER_S, FADE_S], FADE_EASE);
      });
    });
    const bar = document.querySelector(".tabs");
    const at = TILES_FROM_S + tiles.length * TILE_STEP_S;
    if (bar !== null) {
      play(bar, fade, [at, FADE_S], FADE_EASE);
    }
    root.setAttribute("data-curtain", "rise");
    return at + FADE_S + TILE_STEP_S;
  }

  let endsAt = 0;

  function frame(now) {
    raf = 0;
    try {
      if (parts === null) {
        parts = takeHeader();
      }
      if (parts !== null) {
        clock += last === 0 ? 0 : Math.min((now - last) / 1000, MAX_STEP_S);
        last = now;
        if (!risen && clock >= TILES_FROM_S) {
          if (document.readyState === "loading") {
            clock = TILES_FROM_S;
          } else {
            endsAt = raiseTiles();
          }
        }
        if (risen && clock >= endsAt) {
          teardown();
          return;
        }
        animations.forEach((animation) => {
          animation.currentTime = clock * 1000;
        });
        if (fit(parts)) {
          drawCascade(parts, easeInOut(clamp((clock - BANDS_FALL[0]) / BANDS_FALL[1])), (n) =>
            easeOut(clamp((clock - LIGHT_UP[0] - LIGHT_STEP_S * n) / LIGHT_UP[1])),
          );
        }
      }
      raf = requestAnimationFrame(frame);
    } catch (error) {
      teardown();
    }
  }

  // The page is there at once, whole; the listeners stay until the gesture is over.
  function skip() {
    if (!playing) {
      return;
    }
    playing = false;
    cancelAnimationFrame(raf);
    raf = 0;
    animations.splice(0).forEach((animation) => {
      animation.cancel();
    });
    root.setAttribute("data-curtain", "over");
    drawBackground();
  }

  function endGestureSoon() {
    clearTimeout(gestureTimer);
    gestureTimer = setTimeout(teardown, GESTURE_END_MS);
  }

  function onInput(event) {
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
        if (!playing && skipKey === "") {
          endGestureSoon();
        }
        break;
      case "keydown":
        if (playing && MODIFIER_KEYS.indexOf(event.key) < 0) {
          skipKey = event.code || event.key || "key";
          skip();
          clearTimeout(gestureTimer);
        }
        break;
      case "keyup":
        if (!playing && skipKey !== "" && (event.code || event.key || "key") === skipKey) {
          endGestureSoon();
        }
        break;
      case "wheel":
        if (playing) {
          teardown();
        }
        break;
      default:
        // The click that ends a skipped press, or a lone click (assistive technologies).
        teardown();
        break;
    }
  }

  function onVisibility() {
    if (document.visibilityState === "hidden") {
      teardown();
    }
  }

  // Removes everything; idempotent.
  function teardown() {
    if (done) {
      return;
    }
    done = true;
    skip();
    clearTimeout(capTimer);
    clearTimeout(gestureTimer);
    SWALLOWED.forEach((type) => {
      window.removeEventListener(type, onInput, LISTEN);
    });
    window.removeEventListener("pagehide", teardown);
    document.removeEventListener("visibilitychange", onVisibility);
    reduceQuery.removeEventListener("change", teardown);
    root.removeAttribute("data-curtain");
    waiting.splice(0).forEach((next) => {
      next();
    });
  }

  // Nothing at all with reduced motion, on a hidden page, or in a browser that lacks a part.
  function startCurtain() {
    if (
      reduceQuery.matches ||
      document.visibilityState === "hidden" ||
      typeof requestAnimationFrame !== "function" ||
      typeof root.animate !== "function" ||
      document.createElement("canvas").getContext("2d") === null
    ) {
      return;
    }
    done = false;
    playing = true;
    try {
      capTimer = setTimeout(teardown, REVEAL_HARD_CAP_S * 1000);
      SWALLOWED.forEach((type) => {
        window.addEventListener(type, onInput, LISTEN);
      });
      window.addEventListener("pagehide", teardown);
      document.addEventListener("visibilitychange", onVisibility);
      reduceQuery.addEventListener("change", teardown);
      root.setAttribute("data-curtain", "shut");
      raf = requestAnimationFrame(frame);
    } catch (error) {
      teardown();
    }
  }

  // --- end of the curtain ---

  // --- the drawings ---

  // One loop for every drawing; it sleeps as soon as nothing moves.
  const moving = new Set();
  let drawRaf = 0;
  let drawLast = 0;

  function drawFrame(now) {
    drawRaf = 0;
    const dt = drawLast === 0 ? 0.016 : Math.min(0.05, (now - drawLast) / 1000);
    drawLast = now;
    moving.forEach((step) => {
      if (!step(dt)) {
        moving.delete(step);
      }
    });
    if (moving.size > 0) {
      drawRaf = requestAnimationFrame(drawFrame);
    }
  }

  function wake(step) {
    moving.add(step);
    if (drawRaf === 0) {
      drawLast = 0;
      drawRaf = requestAnimationFrame(drawFrame);
    }
  }

  // One number on its way to `to`.
  function glide(value) {
    return { at: value, from: value, to: value, clock: 0, time: 0, ease: easeInOut };
  }

  function send(g, to, seconds, ease, delay) {
    if (g.to === to) {
      return;
    }
    g.from = g.at;
    g.to = to;
    g.clock = -(delay || 0);
    g.time = seconds;
    g.ease = ease;
    if (seconds === 0) {
      g.at = to;
    }
  }

  function advance(g, dt) {
    if (g.at === g.to && g.clock >= g.time) {
      return false;
    }
    g.clock += dt;
    g.at = g.clock >= g.time ? g.to : g.from + (g.to - g.from) * g.ease(clamp(g.clock / g.time));
    return g.at !== g.to;
  }

  // The bands of the PC: shut and straight, or open in their curves; the same in both themes.
  const BAND_BLUE = "#0047BB";
  const BAND_PINK = "#E59BDC";
  const BAND_PALE = "#EDF1FF";
  const BAND_LINE = "rgba(255, 255, 255, 0.2)";
  const MONITOR_W = 2559;
  const MONITOR_H = 1449;
  const PLACES = 12;

  function drawBands(s) {
    const canvas = s.canvas;
    if (!fit(canvas)) {
      return;
    }
    const ctx = canvas.getContext("2d");
    const w = canvas.width;
    const h = canvas.height;
    const sx = w / MONITOR_W;
    const sy = h / MONITOR_H;
    const t = s.open.at;
    const part = s.part.at * (w / 2 + 2);
    const m = (a, b) => a + (b - a) * t;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.globalAlpha = s.lit.at;
    if (s.lit.at === 0 || s.part.at === 1) {
      return;
    }
    if (s.part.at === 0) {
      const sky = ctx.createLinearGradient(0, 0, 0, h);
      sky.addColorStop(0, BAND_PINK);
      sky.addColorStop(1, BAND_BLUE);
      ctx.fillStyle = sky;
      ctx.fillRect(0, 0, w, h);
    }
    ctx.strokeStyle = BAND_LINE;
    ctx.lineWidth = w / Math.max(1, canvas.clientWidth);
    [1, -1].forEach((side) => {
      ctx.save();
      ctx.beginPath();
      ctx.rect(side > 0 ? -part : w / 2 + part, 0, w / 2 + 1, h);
      ctx.clip();
      ctx.translate(-side * part, 0);
      const px = (x) => (side > 0 ? x * sx : w - x * sx);
      for (let i = 0; i < STRIPS; i += 1) {
        const x = (1280 * i) / 6;
        const far = 680 + 100 * i;
        const low = 1349 + 100 * i;
        const fill = ctx.createLinearGradient(0, 0, 0, 2318 * sy);
        fill.addColorStop(0, BAND_BLUE);
        fill.addColorStop((0.62 + 0.066 * i) / 1.6, BAND_PINK);
        fill.addColorStop((0.9 + 0.12 * i) / 1.6, BAND_PALE);
        ctx.fillStyle = fill;
        ctx.beginPath();
        ctx.moveTo(px(m(x, far)), -5 * sy);
        ctx.bezierCurveTo(
          px(m(x, far)), m(500, 700 + 40 * i) * sy,
          px(m(x, far - 190)), m(1000, low - 20) * sy,
          px(m(x, far - 800)), m(1460, low) * sy,
        );
        ctx.lineTo(px(m(x, far - 800)), 2100 * sy);
        ctx.lineTo(px(1420), 2100 * sy);
        ctx.lineTo(px(1420), -5 * sy);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();
      }
      ctx.restore();
    });
    // One wine band per attempt, over the bands.
    s.attempts.forEach((rise, i) => {
      if (rise.at > 0) {
        const top = h * (1 - rise.at);
        const wine = ctx.createLinearGradient(0, top, 0, top + h * 0.55);
        wine.addColorStop(0, "rgba(155, 41, 71, 0)");
        wine.addColorStop(1, "#9B2947");
        ctx.fillStyle = wine;
        ctx.fillRect((w * i) / PLACES, top, w / PLACES + 1, h);
      }
    });
  }

  const screens = new Map();

  function screenOf(canvas) {
    let s = screens.get(canvas);
    if (s === undefined) {
      const attempts = [];
      for (let i = 0; i < PLACES; i += 1) {
        attempts.push(glide(0));
      }
      s = { canvas: canvas, holder: canvas.closest("[data-state]"), open: glide(0), lit: glide(0), part: glide(0), attempts: attempts };
      s.step = (dt) => {
        let more = advance(s.open, dt);
        more = advance(s.lit, dt) || more;
        more = advance(s.part, dt) || more;
        s.attempts.forEach((rise) => {
          more = advance(rise, dt) || more;
        });
        drawBands(s);
        return more;
      };
      screens.set(canvas, s);
    }
    return s;
  }

  // The state is the one app.js wrote on the monitor; any other word than these is a dark screen.
  function refreshScreen(canvas, shown) {
    const s = screenOf(canvas);
    const state = s.holder.getAttribute("data-state");
    const calm = reduceQuery.matches || !shown;
    const lit = state === "locked" || state === "unlocked" || state === "live" ? 1 : 0;
    const open = state === "unlocked" ? 1 : 0;
    if (lit === 1) {
      // A screen that was dark takes its shape at once, then lights up.
      send(s.open, open, calm || s.lit.at === 0 ? 0 : 0.9, easeInOut);
    }
    send(s.lit, lit, calm ? 0 : 0.4, clamp);
    send(s.part, state === "live" ? 1 : 0, calm || state !== "live" ? 0 : 0.8, easeInOut);
    const count = Math.min(PLACES, Number(s.holder.getAttribute("data-attempts")) || 0);
    const first = 6 - Math.floor(count / 2);
    s.attempts.forEach((rise, i) => {
      send(rise, i >= first && i < first + count ? 1 : 0, calm ? 0 : 0.7, easeOut);
    });
    if (shown) {
      wake(s.step);
    }
  }

  // The reach of the ring: thirteen arcs, lit up to the volume; when the PC rings they follow
  // the cycle of the real tone (crates/ring/src/tone.rs).
  const ARCS = 13;
  const TONE_CYCLE_S = 0.46;
  const reach = { level: null, ringing: false, amp: 0, clock: 0 };

  function beat(at) {
    const u = ((at % TONE_CYCLE_S) + TONE_CYCLE_S) % TONE_CYCLE_S;
    if (u < 0.07) {
      return 0.5 * Math.sin((Math.PI * u) / 0.07);
    }
    return u < 0.095 || u > 0.415 ? 0 : Math.sin(Math.PI * Math.pow((u - 0.095) / 0.32, 0.55));
  }

  function drawReach(canvas) {
    if (!fit(canvas)) {
      return;
    }
    const ctx = canvas.getContext("2d");
    const width = canvas.clientWidth;
    const night = darkQuery.matches;
    const near = night ? [111, 155, 255] : [0, 71, 187];
    const step = (width - 70) / (ARCS - 1);
    ctx.setTransform(canvas.width / width, 0, 0, canvas.width / width, 0, 0);
    ctx.clearRect(0, 0, width, canvas.clientHeight);
    ctx.lineCap = "round";
    for (let i = 0; i < ARCS; i += 1) {
      const l = clamp((ARCS - 1) * reach.level + 1 - i);
      const p = reach.amp * l * beat(reach.clock - 0.046 * i);
      const r = 39 + i * step + 2.5 * p;
      const half = Math.min(0.72, Math.asin(Math.min(1, (37 + 5 * p) / r)));
      const k = i / (ARCS - 1);
      const mix = [229, 155, 220].map((c, j) => Math.round(near[j] + (c - near[j]) * k));
      const alpha = (0.16 + 0.84 * l) * (1 - 0.42 * reach.amp * (1 - p));
      ctx.lineWidth = 0.46 * step * (1 - 0.3 * reach.amp * l + 0.62 * p);
      if (l > 0.02) {
        ctx.strokeStyle = "rgba(" + mix.join(", ") + ", " + alpha.toFixed(3) + ")";
      } else {
        ctx.strokeStyle = night ? "rgba(169, 196, 255, 0.17)" : "rgba(0, 71, 187, 0.17)";
      }
      ctx.beginPath();
      ctx.arc(22, 48, r, -half, half);
      ctx.stroke();
    }
  }

  function stepReach(dt) {
    const field = document.querySelector(".reach");
    const canvas = document.querySelector(".reach-arcs");
    const to = (Number(field.getAttribute("data-volume")) - 1) / 99;
    const ringing = field.getAttribute("data-ringing") === "true";
    if (reduceQuery.matches || canvas.clientWidth === 0 || reach.level === null) {
      reach.level = to;
      reach.amp = 0;
      drawReach(canvas);
      return false;
    }
    if (ringing && reach.amp === 0) {
      reach.clock = 0;
    }
    reach.level += (to - reach.level) * (1 - Math.exp(-26 * dt));
    reach.amp = clamp(reach.amp + (ringing ? dt : -3.2 * dt));
    reach.clock += dt;
    if (Math.abs(to - reach.level) < 0.0008) {
      reach.level = to;
    }
    drawReach(canvas);
    return ringing || reach.amp > 0 || reach.level !== to;
  }

  // The level of the battery drawing.
  const battery = glide(0);

  function stepBattery(dt) {
    const more = advance(battery, dt);
    document.querySelector(".battery-cell").style.setProperty("--level", battery.at.toFixed(3));
    return more;
  }

  function refresh() {
    document.querySelectorAll(".bands").forEach((canvas) => {
      refreshScreen(canvas, canvas.clientWidth > 0);
    });
    wake(stepReach);
    const cell = document.querySelector(".battery-cell");
    send(battery, Number(cell.getAttribute("data-level")) / 100, reduceQuery.matches ? 0 : 0.6, easeOut);
    wake(stepBattery);
    // A line of the thread is a little taller when it lasted: 0.2 px per minute, 44 px at most.
    document.querySelectorAll(".line[data-minutes]").forEach((line) => {
      line.style.setProperty("--grow", Math.min(44, 0.2 * Number(line.getAttribute("data-minutes"))).toFixed(1) + "px");
    });
  }

  // A drawing that appears or changes size is drawn again; the bands of the attempts rise when
  // their page opens.
  function onResized(entries) {
    entries.forEach(({ target }) => {
      if (target.classList.contains("cascade")) {
        if (!playing) {
          drawBackground();
        }
      } else if (target.classList.contains("reach-arcs")) {
        wake(stepReach);
      } else if (target.clientWidth > 0) {
        const s = screenOf(target);
        refreshScreen(target, false);
        if (!reduceQuery.matches) {
          s.attempts.forEach((rise) => {
            if (rise.to === 1) {
              rise.at = 0;
              rise.to = 0;
              send(rise, 1, 0.8, easeOut, 0.25);
            }
          });
        }
        drawBands(s);
        wake(s.step);
      }
    });
  }

  // --- movements: the change of page, a row that opens, a sheet

  // Each one ends at once when the next starts, when the page is hidden and with reduced
  // motion. What app.js asks for is applied in every case.
  const pending = new Set();

  function still() {
    return reduceQuery.matches || document.visibilityState === "hidden" || typeof root.animate !== "function";
  }

  function settle() {
    Array.from(pending).forEach((finish) => {
      finish();
    });
  }

  // Runs `finish` once, after `ms` or at the next `settle`.
  function later(ms, finish) {
    const once = () => {
      if (pending.delete(once)) {
        clearTimeout(timer);
        finish();
      }
    };
    const timer = setTimeout(once, ms);
    pending.add(once);
  }

  function boxes(panel) {
    return Array.from(panel.children)
      .filter((tile) => tile.offsetHeight > 0)
      .map((tile) => ({ tile: tile, box: tile.getBoundingClientRect() }));
  }

  function markOf(bar) {
    const mark = window.getComputedStyle(bar, "::before");
    return { left: mark.left, width: mark.width };
  }

  // An animation that the browser refuses is one that does not move: nothing else changes.
  function move(node, frames, time) {
    try {
      return node.animate(frames, time);
    } catch (error) {
      return { cancel() {} };
    }
  }

  // Fondu: the text leaves in 100 ms, the glass glides to its new size, the text comes back.
  function change(apply) {
    settle();
    const from = document.querySelector(".panel.is-open");
    const bar = document.querySelector(".tabs");
    if (playing && !risen) {
      apply();
      return;
    }
    teardown();
    if (still() || from === null) {
      apply();
      refresh();
      return;
    }
    const before = boxes(from);
    const mark = markOf(bar);
    const leaving = [];
    before.forEach(({ tile }) => {
      Array.from(tile.children).forEach((child) => {
        leaving.push(move(child, [{ opacity: 1 }, { opacity: 0 }], { duration: 100, fill: "forwards" }));
      });
    });
    later(100, () => {
      apply();
      leaving.forEach((animation) => {
        animation.cancel();
      });
      const now = document.querySelector(".panel.is-open");
      boxes(now).forEach(({ tile, box }, i) => {
        const old = before[Math.min(i, before.length - 1)];
        if (old !== undefined) {
          const start = "" + (old.box.top - box.top) + "px 0px " + (box.bottom - old.box.bottom) + "px";
          const glass = { duration: 340, easing: EASE, pseudoElement: "::before" };
          move(tile, [{ inset: start, opacity: i < before.length ? 1 : 0 }, { inset: "0px 0px 0px", opacity: 1 }], glass);
        }
        Array.from(tile.children).forEach((child) => {
          move(child, [{ opacity: 0 }, { opacity: 1 }], { duration: 170 });
        });
      });
      move(bar, [mark, markOf(bar)], { duration: 360, easing: EASE, pseudoElement: "::before" });
      refresh();
    });
  }

  // A row opens under its title and closes the same way.
  function fold(body, opens, apply) {
    settle();
    if (still()) {
      apply();
      refresh();
      return;
    }
    const time = { duration: 340, easing: EASE };
    if (opens) {
      apply();
      const height = body.offsetHeight + "px";
      move(body, [{ height: "0px", opacity: 0 }, { height: height, opacity: 1 }], time);
      later(340, () => {
        body.parentElement.scrollIntoView({ block: "nearest", behavior: "smooth" });
      });
      refresh();
      return;
    }
    time.fill = "forwards";
    const closing = move(body, [{ height: body.offsetHeight + "px", opacity: 1 }, { height: "0px", opacity: 0 }], time);
    later(330, () => {
      apply();
      closing.cancel();
    });
  }

  function veil(sheet, frames, time) {
    move(sheet, frames, Object.assign({ pseudoElement: "::backdrop" }, time));
  }

  // The sheet is already open, and its button already guarded by app.js.
  function sheetIn(sheet) {
    settle();
    refresh();
    if (!still()) {
      move(sheet, [{ transform: "translateY(calc(100% + 40px))" }, { transform: "none" }], { duration: 400, easing: EASE });
      veil(sheet, [{ opacity: 0 }, { opacity: 1 }], { duration: 300 });
    }
  }

  function sheetOut(sheet, close) {
    if (still()) {
      close();
      return;
    }
    const time = { duration: 260, easing: "ease-in", fill: "forwards" };
    const leaving = move(sheet, [{ transform: "none" }, { transform: "translateY(calc(100% + 40px))" }], time);
    veil(sheet, [{ opacity: 1 }, { opacity: 0 }], time);
    later(260, () => {
      close();
      leaving.cancel();
      sheet.getAnimations({ subtree: true }).forEach((animation) => {
        animation.cancel();
      });
    });
  }

  // A corner given by the soos app for Android: a whole number checked by app.js.
  function corner(radius) {
    root.style.setProperty("--screen-radius", radius + "px");
  }

  // Not before the end of the gesture that skipped the curtain: it must not reach the tour.
  function afterCurtain(next) {
    if (done) {
      next();
    } else {
      waiting.push(next);
    }
  }

  function watch() {
    drawBackground();
    if (typeof ResizeObserver === "function") {
      const observer = new ResizeObserver(onResized);
      document.querySelectorAll("canvas.cascade, canvas.bands, canvas.reach-arcs").forEach((canvas) => {
        observer.observe(canvas);
      });
    }
    darkQuery.addEventListener("change", () => {
      drawBackground();
      refresh();
    });
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") {
        settle();
      }
    });
  }

  document.addEventListener("DOMContentLoaded", watch);
  window.soosScene = Object.freeze({
    refresh: refresh,
    change: change,
    fold: fold,
    sheetIn: sheetIn,
    sheetOut: sheetOut,
    corner: corner,
    endCurtain: teardown,
    afterCurtain: afterCurtain,
  });
  // --- end of the drawings ---

  startCurtain();
})();
