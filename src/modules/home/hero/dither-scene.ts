// Procedural pixel-art landscape (sky, clouds, headland with lighthouse, sea),
// rendered at low resolution and quantised with an 8×8 Bayer ordered dither.
// Pure function of (width, height, time, phase) so it is cheap to test and
// can redraw a few times per second without assets.

export type Phase = "night" | "dawn" | "day" | "dusk";
type Rgb = [number, number, number];

const BAYER8 = [
  0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28,
  52, 20, 62, 30, 54, 22, 3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39,
  13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
].map((v) => v / 64 - 0.5);

const SKY: Record<Phase, { top: Rgb; horizon: Rgb; land: Rgb; cloudLit: Rgb; cloudShade: Rgb }> = {
  night: {
    top: [10, 16, 36],
    horizon: [48, 66, 102],
    land: [14, 20, 26],
    cloudLit: [120, 140, 178],
    cloudShade: [36, 48, 78],
  },
  dawn: {
    top: [38, 48, 96],
    horizon: [238, 158, 124],
    land: [36, 30, 44],
    cloudLit: [255, 196, 170],
    cloudShade: [110, 92, 128],
  },
  day: {
    top: [62, 122, 196],
    horizon: [178, 208, 232],
    land: [44, 70, 58],
    cloudLit: [250, 252, 255],
    cloudShade: [168, 186, 210],
  },
  dusk: {
    top: [32, 30, 78],
    horizon: [232, 124, 92],
    land: [30, 22, 36],
    cloudLit: [255, 170, 130],
    cloudShade: [96, 64, 102],
  },
};

export function phaseFor(date = new Date()): Phase {
  const h = date.getHours() + date.getMinutes() / 60;
  if (h >= 5.5 && h < 8) return "dawn";
  if (h >= 8 && h < 17.5) return "day";
  if (h >= 17.5 && h < 20) return "dusk";
  return "night";
}

function hash(x: number, y: number): number {
  let h = (x * 374761393 + y * 668265263) | 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967295;
}

function noise(x: number, y: number): number {
  const xi = Math.floor(x);
  const yi = Math.floor(y);
  const xf = x - xi;
  const yf = y - yi;
  const u = xf * xf * (3 - 2 * xf);
  const v = yf * yf * (3 - 2 * yf);
  const a = hash(xi, yi);
  const b = hash(xi + 1, yi);
  const c = hash(xi, yi + 1);
  const d = hash(xi + 1, yi + 1);
  return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v;
}

function fbm(x: number, y: number, octaves = 4): number {
  let sum = 0;
  let amp = 0.5;
  let f = 1;
  for (let i = 0; i < octaves; i++) {
    sum += amp * noise(x * f, y * f);
    f *= 2.03;
    amp *= 0.5;
  }
  return sum;
}

const mix = (a: Rgb, b: Rgb, t: number): Rgb => [
  a[0] + (b[0] - a[0]) * t,
  a[1] + (b[1] - a[1]) * t,
  a[2] + (b[2] - a[2]) * t,
];
const clamp01 = (v: number) => (v < 0 ? 0 : v > 1 ? 1 : v);
const smooth = (e0: number, e1: number, x: number) => {
  const t = clamp01((x - e0) / (e1 - e0));
  return t * t * (3 - 2 * t);
};

/** Height (in px above the horizon) of the headland on the left. */
function headland(x: number, w: number): number {
  const edge = w * 0.34;
  if (x > edge) return 0;
  const k = 1 - x / edge;
  return 20 * Math.pow(k, 0.55) + 3 * fbm(x * 0.15, 3.1, 2) + (k > 0.15 ? 2 : 0);
}

/** Far ridge along the horizon, lighter for atmospheric depth. */
function ridge(x: number): number {
  return 3 + 7 * fbm(x * 0.02 + 11, 7.7, 3);
}

/**
 * Paint one frame into `out` (RGBA, w×h). `t` is seconds; `levels` is the
 * number of quantisation steps per channel (lower = chunkier).
 */
export function paintScene(
  out: Uint8ClampedArray,
  w: number,
  h: number,
  t: number,
  phase: Phase,
  levels = 6,
): void {
  const pal = SKY[phase];
  const horizon = Math.round(h * 0.7);
  const lighthouseX = Math.round(w * 0.11);
  const lhBase = horizon - Math.round(headland(lighthouseX, w));
  const lhTop = lhBase - 15;
  const beamAngle = Math.sin(t * 0.35) * 0.9; // sweeps left/right
  const moonX = w * 0.8;
  const moonY = h * 0.2;
  const isNight = phase === "night";
  const step = 255 / (levels - 1);

  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      let c: Rgb;
      if (y < horizon) {
        // sky
        const sy = y / horizon;
        c = mix(pal.top, pal.horizon, Math.pow(sy, 1.6));

        // moon / sun glow
        const dx = x - moonX;
        const dy = (y - moonY) * 1.15;
        const dist = Math.sqrt(dx * dx + dy * dy);
        const glow = Math.exp(-dist / (isNight ? 16 : 26)) * (isNight ? 0.35 : 0.25);
        c = mix(c, isNight ? [210, 220, 240] : [255, 236, 200], glow);
        if (dist < 5.2) c = isNight ? [232, 236, 244] : [255, 244, 214];

        // stars
        if (isNight && sy < 0.75) {
          const s = hash(x, y);
          if (s > 0.993) {
            const tw = 0.6 + 0.4 * Math.sin(t * 2 + s * 100);
            c = mix(c, [235, 240, 255], tw * (1 - sy));
          }
        }

        // clouds: two drifting layers
        const drift = t * 1.6;
        const n1 = fbm((x + drift) * 0.016, y * 0.05);
        const band = 1 - Math.abs(sy - 0.38) * 1.6;
        const d1 = smooth(0.48, 0.7, n1 * (0.65 + 0.55 * band));
        if (d1 > 0) {
          const below = fbm((x + drift) * 0.016, (y + 3) * 0.05);
          const lit = clamp01(0.55 + (n1 - below) * 6);
          const cc = mix(pal.cloudShade, pal.cloudLit, lit * (1 - sy * 0.4));
          c = mix(c, cc, d1);
        }
        const n2 = fbm((x + drift * 0.5) * 0.03 + 40, y * 0.09 + 9, 3);
        const d2 = smooth(0.58, 0.74, n2 * (sy > 0.45 ? 1 : 0.7));
        if (d2 > 0) c = mix(c, mix(pal.cloudShade, pal.horizon, 0.4), d2 * 0.8);

        // far ridge
        if (horizon - y < ridge(x)) c = mix(pal.land, pal.horizon, 0.55);

        // headland + trees
        const hl = headland(x, w);
        const tree = hl > 4 && hash(x, 99) > 0.7 ? 2 + hash(x, 7) * 3 : 0;
        if (horizon - y < hl + tree) c = pal.land;

        // lighthouse tower, lamp, beam
        if (x >= lighthouseX - 1 && x <= lighthouseX + 1 && y >= lhTop && y < lhBase) {
          const band2 = Math.floor((y - lhTop) / 3) % 2 === 1;
          c = band2 ? [190, 70, 64] : [226, 226, 222];
        }
        if (x >= lighthouseX - 1 && x <= lighthouseX + 1 && y >= lhTop - 3 && y < lhTop) {
          c = [255, 226, 140];
        }
        if (phase !== "day") {
          const bx = x - lighthouseX;
          const by = y - (lhTop - 2);
          if (bx > 2) {
            const ang = Math.atan2(by, bx);
            const spread = Math.abs(ang - beamAngle * 0.15);
            if (spread < 0.07 && bx < w * 0.6) {
              c = mix(c, [255, 236, 170], 0.35 * (1 - bx / (w * 0.6)));
            }
          }
        }
      } else {
        // sea
        const sd = (y - horizon) / (h - horizon);
        c = mix(mix(pal.horizon, pal.top, 0.55), pal.top, sd * 0.8);
        c = mix(c, [0, 0, 0], 0.25 + sd * 0.2);
        const wave = noise(x * 0.07 + t * 0.4, y * 0.9);
        if (wave > 0.72) c = mix(c, pal.horizon, 0.25);
        // moon/sun reflection column
        const col = Math.exp(-Math.abs(x - moonX) / (3 + sd * 10));
        const shimmer = noise(x * 0.3, y * 1.4 + t * 1.2);
        if (shimmer > 0.5) c = mix(c, isNight ? [200, 210, 235] : [255, 230, 190], col * 0.6);
        // headland reflection
        if (headland(x, w) > 0 && y - horizon < headland(x, w) * 0.5) {
          c = mix(c, pal.land, 0.5);
        }
      }

      // ordered dither + quantise
      const thr = BAYER8[(y & 7) * 8 + (x & 7)] * step;
      const i = (y * w + x) * 4;
      out[i] = Math.round((c[0] + thr) / step) * step;
      out[i + 1] = Math.round((c[1] + thr) / step) * step;
      out[i + 2] = Math.round((c[2] + thr) / step) * step;
      out[i + 3] = 255;
    }
  }
}
