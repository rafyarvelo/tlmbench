// Axes, grid and labels on a 2D canvas over the WebGL one (text in WebGL isn't worth it), and the time and value
// formats readouts share.

import type { Rect } from './gl';

const NS = 1_000_000_000;
/** Times before 2000 are offsets from the start of a relative recording, not dates. */
const RELATIVE_BEFORE = 946_684_800 * NS;

/** Nice time steps in nanoseconds: 1-2-5 below a second, then clock-friendly steps. */
const TIME_STEPS = (() => {
  const steps: number[] = [];
  for (let e = 0; e < 9; e++) for (const m of [1, 2, 5]) steps.push(m * 10 ** e);
  for (const s of [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 10800, 21600, 43200, 86400])
    steps.push(s * NS);
  for (const d of [2, 7, 14, 30, 60, 91, 182, 365]) steps.push(d * 86400 * NS);
  return steps;
})();

function niceStep(span: number, maxTicks: number): number {
  const raw = span / Math.max(1, maxTicks);
  const p = 10 ** Math.floor(Math.log10(raw));
  for (const m of [1, 2, 5, 10]) if (m * p >= raw) return m * p;
  return 10 * p;
}

const pad = (n: number, w = 2) => String(n).padStart(w, '0');

export type TimeFormat = 'auto' | 'clock' | 's' | 'ms' | 'minsec' | 'h' | 'd' | 'wk' | 'yr' | 'wall';
/** How a file's times read: sample numbers (it has no time), dates and times (an absolute start), or offsets. */
export type FileTime = 'samples' | 'absolute' | 'relative';
/** The formats Settings and the range menu offer: the key, its name and an example. */
export const TIME_FORMATS: [TimeFormat, string, string][] = [
  ['auto', 'Automatic', 'clock, dates or seconds, from the file'],
  ['clock', 'Clock, from start', '00:41:12.380'],
  ['s', 'Seconds', '2472.380 s'],
  ['ms', 'Milliseconds', '2472380 ms'],
  ['minsec', 'Minutes and seconds', '41:12.380'],
  ['h', 'Hours', '0.69 h'],
  ['d', 'Days', '0.03 d'],
  ['wk', 'Weeks', '2.5 wk'],
  ['yr', 'Years', '1.25 yr'],
  ['wall', 'Wall clock', '14:03:27.380, dates past two days'],
];

const timeFmt = { mode: 'auto' as TimeFormat, decimals: null as number | null, origin: () => 0n, file: (): FileTime => 'relative', dur: () => 0 };
/** Sets the time format every label uses: its decimals (null: from the step), where "from start" counts from, and
 *  the open file's kind of time and length (a file with no time reads in sample numbers whatever the format). */
export function setTimeFormat(mode: TimeFormat, decimals: number | null, origin: () => bigint, file: () => FileTime = () => 'relative', dur: () => number = () => 0): void {
  Object.assign(timeFmt, { mode, decimals, origin, file, dur });
}

/** A file's kind of time: from its time source (an index is no time) and its first time. */
export function fileTime(index: boolean, first: bigint): FileTime {
  return index ? 'samples' : first >= BigInt(RELATIVE_BEFORE) ? 'absolute' : 'relative';
}

/** A whole number with thousands separators, as sample numbers read. */
const int = (v: number) => (Math.round(v) || 0).toLocaleString('en-US');

/** A time on the wall clock (local time): the time of day, or the date for a recording two days long or more. */
function wall(tNs: bigint, stepNs: number): string {
  const d = new Date(Number(tNs / 1_000_000n));
  const dur = timeFmt.dur();
  if (dur >= 2 * 86400 * NS || stepNs >= 86400 * NS) {
    if (dur > 2 * 31557600 * NS) return `${d.getFullYear()}-${pad(d.getMonth() + 1)}`;
    const hm = d.getHours() || d.getMinutes() ? ` ${pad(d.getHours())}:${pad(d.getMinutes())}` : '';
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}${stepNs < 86400 * NS ? hm : ''}`;
  }
  const auto = Math.max(0, Math.min(3, Math.ceil(-Math.log10(stepNs / NS))));
  const dec = Math.min(3, timeFmt.decimals ?? auto);
  const ms = dec > 0 ? '.' + String(d.getMilliseconds()).padStart(3, '0').slice(0, dec) : '';
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}${ms}`;
}

/** A time `rel` ns from the start of the file, in the chosen format. */
function fromStart(rel: bigint, stepNs: number): string {
  const neg = rel < 0n ? '−' : '';
  const a = Number(rel < 0n ? -rel : rel);
  const auto = Math.max(0, Math.min(9, Math.ceil(-Math.log10(stepNs / NS))));
  const d = timeFmt.decimals ?? auto;
  switch (timeFmt.mode) {
    case 's':
      return `${neg}${(a / NS).toFixed(d)} s`;
    case 'ms':
      return `${neg}${(a / 1e6).toFixed(Math.max(0, d - 3))} ms`;
    case 'h':
      return `${neg}${(a / 3.6e12).toFixed(Math.max(1, d - 1))} h`;
    case 'd':
      return `${neg}${(a / 86.4e12).toFixed(Math.max(1, d - 1))} d`;
    case 'wk':
      return `${neg}${(a / 604.8e12).toFixed(Math.max(1, d - 1))} wk`;
    case 'yr':
      return `${neg}${(a / 31557.6e12).toFixed(Math.max(1, d - 1))} yr`;
    default: {
      // clock and minutes-and-seconds: round first, so 59.97 s at one decimal is 1:00.0, not 0:60.0
      const q = 10 ** d;
      const t = d > 0 ? Math.round((a / NS) * q) / q : Math.floor(a / NS);
      const [h, m, s] = [Math.floor(t / 3600), Math.floor((t % 3600) / 60), t % 60];
      const ss = d > 0 ? s.toFixed(d).padStart(d + 3, '0') : pad(Math.floor(s));
      return timeFmt.mode === 'minsec' ? `${neg}${h * 60 + m}:${ss}` : `${neg}${pad(h)}:${pad(m)}:${ss}`;
    }
  }
}

/** A time at the resolution `stepNs` calls for: a clock time for dates, seconds for relative recordings. */
export function timeLabel(tNs: bigint, stepNs: number): string {
  const file = timeFmt.file();
  // a file with no time: its times are sample numbers (a sample a second)
  if (file === 'samples') return int(Number(tNs) / NS);
  if (timeFmt.mode === 'wall' && file === 'absolute') return wall(tNs, stepNs);
  if (timeFmt.mode !== 'auto' && timeFmt.mode !== 'wall') return fromStart(tNs - timeFmt.origin(), stepNs);
  if (tNs < BigInt(RELATIVE_BEFORE) && tNs > -BigInt(RELATIVE_BEFORE)) {
    const s = Number(tNs) / NS;
    const digits = Math.max(0, Math.min(9, Math.ceil(-Math.log10(stepNs / NS))));
    return `${s.toFixed(digits)} s`;
  }
  const d = new Date(Number(tNs / 1_000_000n));
  const hms = `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:${pad(d.getUTCSeconds())}`;
  if (stepNs >= 86400 * NS) return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;
  if (stepNs >= NS) return hms;
  const subNs = Number(((tNs % BigInt(NS)) + BigInt(NS)) % BigInt(NS));
  const digits = Math.max(1, Math.min(9, Math.ceil(-Math.log10(stepNs / NS))));
  return `${hms}.${String(subNs).padStart(9, '0').slice(0, digits)}`;
}

/** A time for a readout, at a thousandth of the visible span. */
export function readoutTime(tNs: bigint, spanNs: number): string {
  const step = Math.max(1, spanNs / 1000);
  const s = timeLabel(tNs, step);
  // a view of more than a day: the time of day alone repeats every day (a daily file read 00:00:00 → 00:00:00, owner
  // Nov 26), so an absolute time in Automatic says its date first
  const clock = timeFmt.file() === 'absolute' && timeFmt.mode === 'auto' && (tNs >= BigInt(RELATIVE_BEFORE) || tNs <= -BigInt(RELATIVE_BEFORE));
  if (clock && spanNs >= 86400 * NS && step < 86400 * NS) {
    const d = new Date(Number(tNs / 1_000_000n));
    return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${s}`;
  }
  return s;
}

/** A duration: `250 µs`, `1.25 s`, `00:03:20.5`. */
export function duration(ns: number): string {
  const a = Math.abs(ns);
  const sign = ns < 0 ? '−' : '';
  if (timeFmt.file() === 'samples') return `${sign}${int(a / NS)} samples`;
  if (a < 1e3) return `${sign}${a.toFixed(0)} ns`;
  if (a < 1e6) return `${sign}${(a / 1e3).toPrecision(4)} µs`;
  if (a < 1e9) return `${sign}${(a / 1e6).toPrecision(4)} ms`;
  if (a < 60e9) return `${sign}${(a / 1e9).toPrecision(5)} s`;
  // rounded to tenths first, so 4:59.97 reads 00:05:00.0, not 00:04:60.0
  const d = Math.round(a / 1e8);
  const tail = ((d % 600) / 10).toFixed(1).padStart(4, '0');
  return `${sign}${pad(Math.floor(d / 36000))}:${pad(Math.floor(d / 600) % 60)}:${tail}`;
}

/** How much time the view spans, in the unit that suits it: `2.00 h`, `3.33 min`, `10.00 s`, `250 ms`. */
export function spanText(ns: number): string {
  const s = ns / NS;
  if (timeFmt.file() === 'samples') return `${int(s)} samples`;
  if (s >= 3600) return `${(s / 3600).toFixed(2)} h`;
  if (s >= 60) return `${(s / 60).toFixed(2)} min`;
  if (s >= 1) return `${s.toFixed(2)} s`;
  if (ns >= 1e6) return `${(ns / 1e6).toPrecision(3)} ms`;
  if (ns >= 1e3) return `${(ns / 1e3).toPrecision(3)} µs`;
  return `${Math.round(ns)} ns`;
}

/** A value with about six significant digits, as readouts show it. */
export function value(v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v)) return '—';
  const a = Math.abs(v);
  if (a !== 0 && (a >= 1e7 || a < 1e-4)) return v.toExponential(4);
  return String(Number(v.toPrecision(6)));
}

/** A frequency: `12.5 Hz`, `1.2 kHz`. */
/** A frequency as the prototype's Measure shows 1 / Δt: hertz to three decimals, millihertz under 1 Hz. */
export function frequency(hz: number): string {
  if (!Number.isFinite(hz)) return '—';
  return hz >= 1 ? `${hz.toFixed(3)} Hz` : `${(hz * 1000).toFixed(2)} mHz`;
}

/** A tick's value at `digits` decimals. A tick at zero can come a rounding error below it, which read -0.0. */
const fixed = (v: number, digits: number) => v.toFixed(digits).replace(/^-(?=[0.]*$)/, '');

function numberLabel(v: number, step: number): string {
  return fixed(v, Math.max(0, Math.min(8, Math.ceil(-Math.log10(step)))));
}

/** A value axis as drawn: its range (in log10 units for a log axis), decimals and label. */
export interface YAxis {
  min: number;
  max: number;
  log?: boolean;
  dec?: number;
  label?: string;
  /** A text channel's texts: a tick at each code, showing its text (D-ingest-12). */
  labels?: string[];
}

export interface AxesView {
  t0: bigint;
  t1: bigint;
  left: YAxis;
  /** A second unit's axis, labelled on the right. */
  right?: YAxis;
}

/** A value axis's ticks: positions in the axis's units (log10 for a log axis) and their labels. */
function yTicks(ax: YAxis, h: number): [number, string][] {
  if (!(Number.isFinite(ax.min) && Number.isFinite(ax.max) && ax.max > ax.min)) return [];
  if (ax.labels?.length && !ax.log) {
    // a tick per text, every k-th when there are more than fit
    const lo = Math.max(0, Math.ceil(ax.min));
    const hi = Math.min(ax.labels.length - 1, Math.floor(ax.max));
    const k = Math.max(1, Math.ceil((hi - lo + 1) / Math.max(2, h / 18)));
    const out: [number, string][] = [];
    for (let v = lo; v <= hi; v += k) out.push([v, ax.labels[v]]);
    return out;
  }
  const label = (v: number, step: number) => (ax.dec != null ? fixed(v, ax.dec) : numberLabel(v, step));
  if (ax.log && ax.max - ax.min >= 1) {
    // whole decades, every k-th when there are many
    const k = Math.ceil((ax.max - ax.min) / Math.max(2, h / 28));
    const out: [number, string][] = [];
    for (let e = Math.ceil(ax.min / k) * k; e <= ax.max; e += k) out.push([e, ax.dec != null ? (10 ** e).toFixed(ax.dec) : value(10 ** e)]);
    return out;
  }
  if (ax.log) {
    // under a decade: linear steps between the ends
    const [lo, hi] = [10 ** ax.min, 10 ** ax.max];
    const step = niceStep(hi - lo, Math.max(2, h / 28));
    const out: [number, string][] = [];
    for (let v = Math.ceil(lo / step) * step; v <= hi; v += step) if (v > 0) out.push([Math.log10(v), label(v, step)]);
    return out;
  }
  const step = niceStep(ax.max - ax.min, Math.max(2, h / 28));
  const out: [number, string][] = [];
  for (let v = Math.ceil(ax.min / step) * step; v <= ax.max; v += step) out.push([v, label(v, step)]);
  return out;
}

export interface AxesStyle {
  grid: string;
  muted: string;
  mono: string;
  /** Draw the time labels under the plot (the last pane only). */
  timeLabels: boolean;
}

/** The left gutter's narrowest: room for about seven characters of value labels. */
export const GUTTER_MIN = 52;

/** Margins around each pane's plot for the value labels on the left and the time labels under the last one. `left`
 *  widens to the widest value label the tab has shown (one for every pane, so plots stay lined up; owner, Dec 12: a
 *  label like 0.0000152 ran past the pane's edge, through the selected pane's bar), and is back to `GUTTER_MIN` for
 *  the next tab. */
export const PAD = { left: GUTTER_MIN, right: 14, timeLabels: 22 };

/** The gutter axis `ax`'s value labels need, in CSS pixels: the widest label, its gap to the plot, and a margin. */
export function gutterFor(ctx: CanvasRenderingContext2D, ax: YAxis | undefined, h: number, mono: string): number {
  if (!ax) return 0;
  ctx.save();
  ctx.font = `11px ${mono}`;
  const widest = Math.max(0, ...yTicks(ax, h).map(([, text]) => ctx.measureText(text).width));
  ctx.restore();
  return Math.ceil(widest) + 8 + 4;
}

/** Grid lines and labels for the plot in `r` (CSS pixels on the overlay). */
export function drawAxes(ctx: CanvasRenderingContext2D, r: Rect, view: AxesView, s: AxesStyle): void {
  if (r.w <= 0 || r.h <= 0) return;
  ctx.save();
  ctx.font = `11px ${s.mono}`;
  ctx.fillStyle = s.muted;
  ctx.strokeStyle = s.grid;
  ctx.lineWidth = 1;

  const span = Number(view.t1 - view.t0);
  const ticks = Math.max(2, r.w / 110);
  // sample numbers step by whole 1-2-5s: a clock's steps repeated each sample when zoomed in (and wrote -0 left of the
  // first of an array of one sample), and read 21,600, 43,200 over many
  const step = timeFmt.file() === 'samples' ? Math.max(1, niceStep(span / NS, ticks)) * NS : (TIME_STEPS.find((x) => x >= span / ticks) ?? TIME_STEPS[TIME_STEPS.length - 1]);
  const stepBig = BigInt(Math.round(step));
  let t = (view.t0 / stepBig + (view.t0 % stepBig > 0n ? 1n : 0n)) * stepBig;
  ctx.textAlign = 'center';
  ctx.textBaseline = 'top';
  for (; t < view.t1; t += stepBig) {
    const x = Math.round(r.x + (Number(t - view.t0) / span) * r.w) + 0.5;
    ctx.beginPath();
    ctx.moveTo(x, r.y);
    ctx.lineTo(x, r.y + r.h);
    ctx.stroke();
    if (s.timeLabels) ctx.fillText(timeLabel(t, step), x, r.y + r.h + 6);
  }

  const yAt = (ax: YAxis, v: number) => Math.round(r.y + r.h - ((v - ax.min) / (ax.max - ax.min)) * r.h) + 0.5;
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'right';
  for (const [v, text] of yTicks(view.left, r.h)) {
    const y = yAt(view.left, v);
    ctx.beginPath();
    ctx.moveTo(r.x, y);
    ctx.lineTo(r.x + r.w, y);
    ctx.stroke();
    ctx.fillText(text, r.x - 8, y);
  }
  if (view.right) {
    ctx.textAlign = 'left';
    for (const [v, text] of yTicks(view.right, r.h)) ctx.fillText(text, r.x + r.w + 8, yAt(view.right, v));
  }
  // axis labels sit inside the plot's top corners, so plot areas stay aligned across panes
  ctx.textBaseline = 'top';
  if (view.left.label) {
    ctx.textAlign = 'left';
    ctx.fillText(view.left.label, r.x + 6, r.y + 4);
  }
  if (view.right?.label) {
    ctx.textAlign = 'right';
    ctx.fillText(view.right.label, r.x + r.w - 6, r.y + 4);
  }
  ctx.restore();
}
