// The dot textures of the GPU dot renderer (GitHub #840): an antialiased disc per colour,
// generated once as a PNG `data:` URL (no file to install, no Canvas). Every dot of the
// companion is one QtQuick Image of such a disc; Images sharing a texture are batched.
//
// The PNG is RGBA, 8 bit, non-interlaced, with stored (uncompressed) deflate blocks; the disc
// fills DISC_FILL of the square (mascot_plan.mjs), its edge antialiased by 4 x 4 supersampling.

export const TEXTURE_SIZE = 32;

let crcTable = null;
function crc32(bytes, start, end) {
  if (crcTable === null) {
    crcTable = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      crcTable[n] = c >>> 0;
    }
  }
  let c = 0xffffffff;
  for (let i = start; i < end; i++) c = crcTable[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function adler32(bytes) {
  let a = 1;
  let b = 0;
  for (let i = 0; i < bytes.length; i++) {
    a = (a + bytes[i]) % 65521;
    b = (b + a) % 65521;
  }
  return ((b << 16) | a) >>> 0;
}

const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
function base64(bytes) {
  let out = "";
  let i = 0;
  for (; i + 2 < bytes.length; i += 3) {
    const n = (bytes[i] << 16) | (bytes[i + 1] << 8) | bytes[i + 2];
    out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63] + B64[(n >> 6) & 63] + B64[n & 63];
  }
  const rest = bytes.length - i;
  if (rest === 1) {
    const n = bytes[i] << 16;
    out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63] + "==";
  } else if (rest === 2) {
    const n = (bytes[i] << 16) | (bytes[i + 1] << 8);
    out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63] + B64[(n >> 6) & 63] + "=";
  }
  return out;
}

function u32(out, at, v) {
  out[at] = (v >>> 24) & 255;
  out[at + 1] = (v >>> 16) & 255;
  out[at + 2] = (v >>> 8) & 255;
  out[at + 3] = v & 255;
}

/// The raw scanlines (filter byte 0 + RGBA) of a disc of colour (r, g, b).
export function discPixels(r, g, b, size) {
  const n = size;
  const rowLen = n * 4 + 1;
  const raw = new Uint8Array(rowLen * n);
  const c = n / 2;
  const R = (n / 2) * (15 / 16);
  for (let y = 0; y < n; y++) {
    raw[y * rowLen] = 0;
    for (let x = 0; x < n; x++) {
      let hit = 0;
      for (let sy = 0; sy < 4; sy++) {
        for (let sx = 0; sx < 4; sx++) {
          const px = x + (sx + 0.5) / 4 - c;
          const py = y + (sy + 0.5) / 4 - c;
          if (px * px + py * py <= R * R) hit++;
        }
      }
      const o = y * rowLen + 1 + x * 4;
      raw[o] = r;
      raw[o + 1] = g;
      raw[o + 2] = b;
      raw[o + 3] = Math.round((hit / 16) * 255);
    }
  }
  return raw;
}

/// The raw scanlines of a white radial ramp: alpha 255 at the centre to 0 at the edge (the
/// knocking fist's fog of giant mode, a canvas radial gradient).
export function fogPixels(size) {
  const n = size;
  const rowLen = n * 4 + 1;
  const raw = new Uint8Array(rowLen * n);
  const c = n / 2;
  for (let y = 0; y < n; y++) {
    raw[y * rowLen] = 0;
    for (let x = 0; x < n; x++) {
      const d = Math.hypot(x + 0.5 - c, y + 0.5 - c) / c;
      const o = y * rowLen + 1 + x * 4;
      raw[o] = 255;
      raw[o + 1] = 255;
      raw[o + 2] = 255;
      raw[o + 3] = Math.round(Math.max(0, 1 - d) * 255);
    }
  }
  return raw;
}

/// A PNG file (bytes) of a size x size disc of colour (r, g, b) (or of `pixels`, its raw
/// scanlines).
export function discPng(r, g, b, size, pixels) {
  const n = size;
  const raw = pixels !== undefined ? pixels : discPixels(r, g, b, n);
  // zlib stream: header, stored blocks of at most 65535 bytes, Adler-32.
  const blocks = Math.max(1, Math.ceil(raw.length / 65535));
  const zlen = 2 + raw.length + blocks * 5 + 4;
  const z = new Uint8Array(zlen);
  z[0] = 0x78;
  z[1] = 0x01;
  let zo = 2;
  for (let k = 0; k < blocks; k++) {
    const start = k * 65535;
    const len = Math.min(65535, raw.length - start);
    z[zo] = k === blocks - 1 ? 1 : 0;
    z[zo + 1] = len & 255;
    z[zo + 2] = (len >>> 8) & 255;
    z[zo + 3] = ~len & 255;
    z[zo + 4] = (~len >>> 8) & 255;
    zo += 5;
    z.set(raw.subarray(start, start + len), zo);
    zo += len;
  }
  u32(z, zo, adler32(raw));
  const sig = [137, 80, 78, 71, 13, 10, 26, 10];
  const total = 8 + (12 + 13) + (12 + zlen) + 12;
  const out = new Uint8Array(total);
  out.set(sig, 0);
  let o = 8;
  const chunk = (type, data) => {
    u32(out, o, data.length);
    for (let i = 0; i < 4; i++) out[o + 4 + i] = type.charCodeAt(i);
    out.set(data, o + 8);
    u32(out, o + 8 + data.length, crc32(out, o + 4, o + 8 + data.length));
    o += 12 + data.length;
  };
  const ihdr = new Uint8Array(13);
  u32(ihdr, 0, n);
  u32(ihdr, 4, n);
  ihdr[8] = 8;
  ihdr[9] = 6;
  chunk("IHDR", ihdr);
  chunk("IDAT", z);
  chunk("IEND", new Uint8Array(0));
  return out;
}

const URLS = new Map();

/// The `data:` URL of a disc texture of colour (r, g, b) (cached).
export function discUrl(r, g, b) {
  const key = r + "," + g + "," + b;
  const hit = URLS.get(key);
  if (hit !== undefined) return hit;
  const url = "data:image/png;base64," + base64(discPng(r, g, b, TEXTURE_SIZE));
  if (URLS.size < 16) URLS.set(key, url);
  return url;
}

/// The textures of the renderer: lit white, alarm red, valentine pink, the red glow.
export function dotTextures() {
  return {
    white: discUrl(255, 255, 255),
    red: discUrl(255, 92, 92),
    pink: discUrl(255, 91, 136),
    glowRed: discUrl(255, 80, 80),
  };
}

let FOG = null;

/// The `data:` URL of the fog texture (cached).
export function fogTexture() {
  if (FOG === null) FOG = "data:image/png;base64," + base64(discPng(255, 255, 255, 64, fogPixels(64)));
  return FOG;
}
