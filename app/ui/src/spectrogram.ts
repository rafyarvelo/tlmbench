// The Spectrogram pane view's picture: a reply from the core (amplitudes over time and frequency) read from its bytes, its
// amplitudes as colours, and where a pointer is in it. app.ts asks for it and draws it on the charts' canvas, on their time
// axis; nothing here touches the page.

/** The reply to `spectrogram` (crates/expr/src/spectrogram.rs, `encode`). */
export interface Spectrogram {
  /** Equal parts of `t0..t1` and of `lo..hi` Hz; no columns when the view holds too few samples. */
  cols: number;
  rows: number;
  /** Samples in each window, and how many a second they are read at. */
  window: number;
  rate: number;
  t0: bigint;
  t1: bigint;
  lo: number;
  hi: number;
  /** How much of the view was read: 1 is every sample. */
  read: number;
  /** How much of the view is blank because its samples come at another rate than the rest, or at none. */
  uneven: number;
  /** Whether some is blank because its samples aren't held (an export without the raw ones). */
  absent: boolean;
  /** The strongest cell above 0 Hz. */
  peak: { t: bigint; hz: number; amp: number } | null;
  /** Column after column, lowest frequency first; NaN where there is nothing to show. */
  amp: Float32Array;
}

const HEADER = 104;

export function decodeSpectrogram(buf: ArrayBuffer): Spectrogram {
  const v = new DataView(buf);
  if (buf.byteLength < HEADER || String.fromCharCode(...new Uint8Array(buf, 0, 4)) !== 'TLMG') throw new Error('not a spectrogram reply');
  const [cols, rows] = [v.getUint32(4, true), v.getUint32(8, true)];
  return {
    cols,
    rows,
    window: v.getUint32(12, true),
    peak: v.getUint32(16, true) ? { t: v.getBigInt64(72, true), hz: v.getFloat64(80, true), amp: v.getFloat64(88, true) } : null,
    t0: v.getBigInt64(24, true),
    t1: v.getBigInt64(32, true),
    rate: v.getFloat64(40, true),
    lo: v.getFloat64(48, true),
    hi: v.getFloat64(56, true),
    read: v.getFloat64(64, true),
    uneven: v.getFloat64(96, true),
    absent: v.getUint32(20, true) === 1,
    amp: new Float32Array(buf, HEADER, cols * rows),
  };
}

export type Rgb = [number, number, number];

/** A theme colour's parts, from #rrggbb or the #rgb that the build shortens it to. */
export function rgbOf(hex: string): Rgb {
  const h = hex.trim().slice(1);
  const n = parseInt(h.length === 3 ? [...h].map((c) => c + c).join('') : h, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/** The colours from weakest to strongest: the plot's background, the accent, then the theme's text colour. One hue, and in
 *  both themes each step stands out more from the background than the one before. */
export function ramp(stops: Rgb[], n = 256): Rgb[] {
  return Array.from({ length: n }, (_, k) => {
    const at = (k / (n - 1)) * (stops.length - 1);
    const a = Math.min(stops.length - 2, Math.floor(at));
    return stops[a].map((c, q) => Math.round(c + (stops[a + 1][q] - c) * (at - a))) as Rgb;
  });
}

/** The colour scale's default span in decibels: 60 is from the strongest amplitude down to a thousandth of it. */
export const SPAN_DB = 60;
/** The amplitudes the colours run between: the strongest shown, down `db` decibels (20 is a tenth). Null: nothing but zeros. */
export function scaleOf(s: Spectrogram, db = SPAN_DB): { lo: number; hi: number } | null {
  const hi = s.peak?.amp ?? 0;
  return hi > 0 ? { lo: hi / 10 ** (db / 20), hi } : null;
}

/** The picture's pixels, a cell each, the highest frequency on top: RGBA, see-through where there is nothing to show. */
export function pixels(s: Spectrogram, db: number, colours: Rgb[]): Uint8ClampedArray<ArrayBuffer> {
  const out = new Uint8ClampedArray(4 * s.cols * s.rows);
  const top = scaleOf(s, db)?.hi;
  const last = colours.length - 1;
  for (let c = 0; c < s.cols; c++)
    for (let r = 0; r < s.rows; r++) {
      const a = s.amp[c * s.rows + r];
      if (Number.isNaN(a)) continue;
      const f = top && a > 0 ? 1 + (20 * Math.log10(a / top)) / db : 0;
      const [R, G, B] = colours[Math.round(Math.max(0, Math.min(1, f)) * last)];
      const at = 4 * ((s.rows - 1 - r) * s.cols + c);
      out[at] = R;
      out[at + 1] = G;
      out[at + 2] = B;
      out[at + 3] = 255;
    }
  return out;
}

/** Whether any cell has something to show. */
export const shows = (s: Spectrogram): boolean => s.amp.some((a) => !Number.isNaN(a));

/** The amplitude at a time and frequency; null outside the picture or where there is nothing to show. */
export function ampAt(s: Spectrogram, t: bigint, hz: number): number | null {
  const c = Math.floor((Number(t - s.t0) / Number(s.t1 - s.t0)) * s.cols);
  const r = Math.floor(((hz - s.lo) / (s.hi - s.lo)) * s.rows);
  if (!(c >= 0 && c < s.cols && r >= 0 && r < s.rows)) return null;
  const a = s.amp[c * s.rows + r];
  return Number.isNaN(a) ? null : a;
}

/** A frequency with the decimals that tell `step` apart, or three digits that count: `12.5 Hz`, `1.24 kHz`. */
export function hzText(hz: number, step = 0): string {
  const k = Math.abs(hz) >= 1000 ? 1000 : 1;
  const v = hz / k;
  const digits = step > 0 ? Math.ceil(-Math.log10(step / k)) : v === 0 ? 0 : 2 - Math.floor(Math.log10(Math.abs(v)));
  return `${+v.toFixed(Math.max(0, Math.min(9, digits)))} ${k === 1000 ? 'kHz' : 'Hz'}`;
}

/** The frequencies an axis shows after a zoom or an edit: inside 0 to the highest there is, and at least a
 *  thousandth of that apart. Undefined when that is all of them. */
export function bandOf(lo: number, hi: number, top: number): [number, number] | undefined {
  const least = top / 1000;
  const a = Math.max(0, Math.min(lo, top - least));
  const b = Math.min(top, Math.max(hi, a + least));
  if (!(b > a) || (a <= 0 && b >= top)) return undefined;
  return [+a.toPrecision(6), +b.toPrecision(6)];
}

/** A spectrogram that follows a moving view is asked for no more often than this (ms). */
const EVERY_MS = 120;
/** When the next one may be asked for, from when the last was and when its answer came. In a browser the core works on the
 *  page's own thread (`onPage`): as long as it took is left to the page. */
export const nextAsk = (asked: number, answered: number, onPage: boolean): number => Math.max(asked + EVERY_MS, onPage ? 2 * answered - asked : 0);

/** The window sizes to pick from. */
export const WINDOWS = [64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384];
/** The colour spans to pick from, in decibels. */
export const SPANS_DB = [20, 40, 60, 80, 100, 120];
