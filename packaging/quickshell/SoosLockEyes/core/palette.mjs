// Colours of the bar (GitHub #1045). A palette holds one ink per look: `calm`, `scan`, `miss`
// (refused: a face or a password), `ok` (unlocked) and `alarm`. Without a palette the
// painter uses CLASSIC, the colours of the reference render. BRAND is the soos design (the
// values of crates/gui/src/theme.rs); systemPalette() builds one from the desktop's colours.

import { COLOURS } from "./constants.mjs";

const PALE = "#EDF1FF";
const BLUE = "#0047BB";
const WINE = "#93243F";
/// A refusal: the first one that is readable on the bar.
const REDS = ["#FF4D5E", "#FF8A8F", "#C4122F"];
const MINT = "#7FE0A8";
const PINK = "#E59BDC";
/// Least WCAG contrast of the eyes against the bar.
export const MIN_CONTRAST = 3;

const GLOW = [0.16, 0.25, 0.34, 0.43, 0.52];

function hexByte(text, at) {
  return parseInt(text.slice(at, at + 2), 16);
}

/// [r, g, b] of "#rrggbb" or of QML's "#aarrggbb" (the alpha is dropped), else null.
export function parseHex(text) {
  if (typeof text !== "string" || !/^#([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(text)) return null;
  const at = text.length === 9 ? 3 : 1;
  return [hexByte(text, at), hexByte(text, at + 2), hexByte(text, at + 4)];
}

function luminance(rgb) {
  const v = rgb.map((c) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
}

/// WCAG contrast ratio of two hex colours; 0 when one is not a colour.
export function contrast(a, b) {
  const p = parseHex(a);
  const q = parseHex(b);
  if (p === null || q === null) return 0;
  const x = luminance(p);
  const y = luminance(q);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

function veil(hex, alpha) {
  const c = parseHex(hex);
  return `rgba(${c[0]},${c[1]},${c[2]},${alpha})`;
}

/// An ink: the bar in `module`, everything lit in `lit`; `id` tells two looks apart.
function ink(id, module, lit, heart, halo) {
  return Object.freeze({
    id,
    module,
    outline: veil(lit, 0.16),
    dim: veil(lit, 0.13),
    glow: Object.freeze(GLOW.map((a) => veil(lit, a))),
    lit,
    halo: veil(lit, halo),
    heart,
  });
}

function classicInk(id, lit, halo) {
  return Object.freeze({
    id,
    module: COLOURS.module,
    outline: COLOURS.outline,
    dim: COLOURS.dim,
    glow: Object.freeze(GLOW.map((a) => `rgba(255,255,255,${a})`)),
    lit,
    halo,
    heart: COLOURS.heart,
  });
}

const CLASSIC_CALM = classicInk("n", COLOURS.lit, COLOURS.halo);
export const CLASSIC = Object.freeze({
  calm: CLASSIC_CALM,
  scan: classicInk("s", COLOURS.lit, COLOURS.haloScan),
  miss: CLASSIC_CALM,
  ok: CLASSIC_CALM,
  alarm: classicInk("a", COLOURS.alarm, COLOURS.haloAlarm),
});

/// A palette of one bar colour and one eye colour; red, mint and pink only where they are
/// readable on the bar. The alarm always looks the same.
function build(name, module, lit) {
  const readable = (hex) => (contrast(hex, module) >= MIN_CONTRAST ? hex : lit);
  let red = lit;
  for (let i = REDS.length - 1; i >= 0; i--) {
    // bound: three candidates, the first one wins
    if (contrast(REDS[i], module) >= MIN_CONTRAST) red = REDS[i];
  }
  const heart = readable(PINK);
  return Object.freeze({
    calm: ink(`${name}-n`, module, lit, heart, 0.16),
    scan: ink(`${name}-s`, module, lit, heart, 0.22),
    miss: ink(`${name}-m`, module, red, heart, 0.16),
    ok: ink(`${name}-o`, module, readable(MINT), heart, 0.16),
    alarm: ink(`${name}-a`, WINE, PALE, PINK, 0.2),
  });
}

export const BRAND = build("soos", BLUE, PALE);

/// The palette of a desktop: the bar in its window colour, the eyes in its accent colour, or in
/// its text colour (then white or black) when that one is not readable. BRAND when the window
/// colour is not a colour.
export function systemPalette(colours) {
  const c = colours !== null && typeof colours === "object" ? colours : {};
  const rgb = parseHex(c.surface);
  if (rgb === null) return BRAND;
  const opaque = (text) => {
    const v = parseHex(text);
    return v === null ? "" : `#${v.map((b) => (b < 16 ? "0" : "") + b.toString(16)).join("")}`;
  };
  const module = opaque(c.surface);
  const wanted = [opaque(c.accent), opaque(c.text), "#ffffff", "#000000"];
  for (let i = 0; i < wanted.length; i++) {
    // bound: four candidates; black or white always passes
    if (contrast(wanted[i], module) >= MIN_CONTRAST) return build(`${module}${wanted[i]}`, module, wanted[i]);
  }
  return BRAND;
}

/// The ink of a frame.
export function inkOf(fr) {
  const p = fr.palette !== null && typeof fr.palette === "object" ? fr.palette : CLASSIC;
  if (fr.alarm) return p.alarm;
  if (fr.mood === "scan") return p.scan;
  if (fr.mood === "miss" || fr.mood === "bad") return p.miss;
  return fr.mood === "ok" ? p.ok : p.calm;
}
