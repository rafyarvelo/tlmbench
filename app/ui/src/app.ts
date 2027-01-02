// Phase 2 UI: a stack of panes on one time axis, an overview of the whole recording, hover readouts and cursors
// with Measure. Pan and zoom re-project the last reply at once (two uniforms per trace) while the core computes
// the sharper one; replies carry a generation and older ones are dropped. At most one query is in flight, and
// the latest view is asked for as soon as it returns. One query asks for every pane (each at its own width) and,
// when it needs redrawing, the overview, so the stack redraws together.
//
// On a cold file the first reply is coarse (from whole summaries, labelled), and the exact one follows. While the
// pyramid is built, panes fill in left to right and the part not read yet is hatched.

import { gNum } from './gauges';
import { Channel } from '@tauri-apps/api/core';
import { invoke } from './busy.svelte';
import { listen } from '@tauri-apps/api/event';
import { mount, tick, unmount } from 'svelte';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { ask, open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';

import { type AxesStyle, drawAxes, duration, fileTime, frequency, GUTTER_MIN, gutterFor, PAD, readoutTime, setTimeFormat, spanText, timeLabel, type YAxis } from './axes';
import { type LiveHealth, runGate, runGate2, runGate3, runGate4, runGatePerf } from './gate';
import { type Axis, createRenderer, type GlTrace, LINE_WIDTH, type Rect, type Rgba } from './gl';

/** How opaque the min/max band under a reduced line is. */
const ENVELOPE_ALPHA = 0.16;
import { groupChannels, overrideKey } from './groups';
import Menu, { type MenuItem } from './shell/Menu.svelte';
import { bindTips, flash } from './tips';
import { COMMANDS, matches, menuLabel } from './commands';
import { toggleAllPanels, applyTheme, DEFAULT_DETAIL, type AlignRule, type ChannelDisplay, type ChannelShared, type ConnectForm, type Pin, type TriggerForm, type StarterPanes, shownTheme, type Mode, onSetting, onUnsaved, REMEMBERED, resetAllSettings, saveSettings, type Session, setSetting, settings, WINDOW, type WindowSaved } from './settings.svelte';
import { type ConnectArgs, type Health, live, liveActions, type SourceCard, type TriggerStatus } from './live.svelte';
import { play, playActions, SPEEDS, stopCats } from './play.svelte';
import { catColor, catName, events, marked, newId, noteStart, onFiltersChange, onMarksChange, setAuto, setFileEvents, setMine, type TlmEvent } from './events.svelte';
import { fileStatsEnv, fileStatsLibrary, fileStatsStale, recordingsIn, statsFiles, statsKey, statsName, type StatsSpec, stopFileStats } from './filestats.svelte';
import { type Check, type CheckSet, checks, folderRun, EVENT_RULES, isFor, keyText, places, newCheck, newSet, outcomeOf, reportKey, reportSets, type SetResult, setsFor } from './checks.svelte';
import { adjustList, chBase, chColor, chDisp, chUnit, editor, chLevel, chLimits, folderWins, hasLimits, labelsOf, lineOf, type Limits, limitsOf, openChannelEditor, twinIn } from './display.svelte';
import {
  addChannels,
  addPaneBelowSelected,
  clearChannels,
  clearPanes,
  colorIdx,
  duplicate,
  fmtCh,
  fmtMeasure,
  removeChannelsFrom,
  learnDecimals,
  decimalsKnown,
  relearnDecimals,
  decs,
  type AxisKey,
  axisKey,
  axisOf,
  type AxisSettings,
  hasChart,
  isSpec,
  setSpec,
  specChannelOf,
  labelled,
  normalize,
  note,
  paneEvents,
  paneTitle,
  swapChannel,
  addChannelsTo,
  newPaneBelowSelected,
  onStackChange,
  type Pane,
  redoLayout,
  rightPad,
  setAxis,
  stack,
  undoable,
  undoLayout,
  units,
  rows as paneRows,
  type StatOver,
  type StatRow,
} from './stack.svelte';
import { blankFor, checkSize, dsc, editing, fieldsEnd, type Frames, type Known, namePattern, normalizeDescriptor, type Preview } from './descriptors.svelte';
import { filterExpr } from './filterrule';
import { fileIn, relIn, sep } from './folderpath';
import { applyProfile, type Profile, fmtRate, imp, prefixFor, profileOf, type Inspected, makeJob, type Job, toProfile } from './imports.svelte';
import { type ExportContext, exp, FORMATS, html, img } from './exports.svelte';
import { derive, type DerivedInfo, manager, type SavedProfile, exprNames, oneFileExpr, quoteName, type Recipe, recipes, TEMPLATES, TEMPLATES2 } from './derive.svelte';
import { ampAt, bandOf, decodeSpectrogram, hzText, nextAsk, pixels, ramp, type Rgb, scaleOf, shows, SPAN_DB, type Spectrogram } from './spectrogram';
import { SvgContext, svg } from './svgctx';
import { CanvasPainter, paintDom, preloadSvg, SvgPainter } from './snapshot';
import { type CustomWidget, sanitizeSvg } from './widgets';
import { cfg, choices, defaultPick, type Problem, rowKey, share as shareDlg, type ShareRow } from './share.svelte';
import { choicesChanged, pluginSettingsToShare, pluginsState, readPlugins, useFolders } from './plugins.svelte';
import { tabs, type TabInfo } from './tabs.svelte';
import { actions, type AlignMethod, type AlignView, type FolderEntry, type SlotRow, isLocked, revOf, ruleFrom, sameRule, setLocked, type SpecInfo, ui, viewLocked } from './ui.svelte';
import { showLine } from './ask.svelte';
import { type Batch, decodeBatch, type Reply, type Trace } from './wire';
import { LAYOUT_FILE, layoutOf, readLayouts, replaceQuestion } from './layoutfile';
import { namesUsed, paneColors, slotsUsed, fromWorkspace, isWorkspace, toWorkspace, viewFile, type Workspace } from './workspaces';

interface ChannelInfo {
  name: string;
  unit: string | null;
  dtype: string;
  /** A group from an import profile. */
  category?: string | null;
  /** A text channel's texts: value k shows as labels[k] (a CSV text column, D-ingest-12). */
  labels?: string[];
}

export interface RecordingInfo {
  path: string;
  format: string;
  /** The packet type this recording holds, in a packet file with several (`flight.bin · gps`). */
  part?: string | null;
  samples: number;
  /** Where sample times come from: a column has gaps; a fixed rate or row numbers don't. */
  time: { kind: 'column'; name: string } | { kind: 'rate'; hz: number } | { kind: 'index' };
  channels: ChannelInfo[];
  skipped: string[];
  /** What to tell the person about how the file was read (time that goes backwards). */
  notes?: string[];
}

type Status = { state: 'missing' } | { state: 'building'; done: number; total: number } | { state: 'built' };

interface Opened {
  id: number;
  info: RecordingInfo;
  /** First and last sample times as decimal strings (exact i64 nanoseconds). */
  range: [string, string] | null;
  status: Status;
  /** The derived channels among `info.channels` (they come after the recording's own), and recipes that didn't apply. */
  derived?: DerivedInfo[];
  skipped?: { name: string; why: string }[];
  missing?: MissingInfo[];
  event_channels?: string[];
  /** The import profile the file was read with, for what it carries besides the decode. */
  profile?: Profile;
}

interface Progress {
  done: number;
  total: number;
  builtUntil: string | null;
  error: string | null;
}

interface Nearest {
  channel: number;
  index: number;
  t: string;
  value: number | null;
}

interface ChannelStats {
  channel: number;
  count: number;
  min: number | null;
  minT: string | null;
  max: number | null;
  maxT: string | null;
  mean: number | null;
  std: number | null;
}

export interface QueryStats {
  /** Round trip, as the page's clock sees it (1 ms resolution in WebKit). */
  ms: number;
  /** The core's time for the request, measured in Rust. */
  reduceUs: number;
  points: number;
  bytes: number;
  samplesInView: number;
  coarse: boolean;
  traces: number;
  /** The page's own time on the reply: joining live tails to what the panes hold, and uploading to the GPU (ms). */
  joinMs?: number;
  uploadMs?: number;
}

/** A reply's traces on the GPU, with what's needed to place them. */
interface Layer {
  originNs: bigint;
  xScaleNs: number;
  /** Samples after this time weren't summarized when it was drawn (null: all were). */
  builtUntil: bigint | null;
  /** Each channel's trace; `y` holds log10 values when it was uploaded for a log axis (`log`). */
  traces: Map<number, { gl: GlTrace; x: Float32Array; y: Float32Array; log: boolean; yMin: number; yMax: number; coarse: boolean; points: number; raw: boolean }>;
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const center = $<HTMLDivElement>('center');
const stackEl = $<HTMLDivElement>('stack');
const overlay = $<HTMLCanvasElement>('overlay');
const renderer = await createRenderer($<HTMLCanvasElement>('gl'));

// ---------- state ----------

/** An open file: its id in the core, what it holds, and its first and last sample times. */
type MissingInfo = { channel: number; count: number; ns: number };
type OpenFile = { id: number; info: RecordingInfo; first: bigint; last: bigint; derived: DerivedInfo[]; missing: MissingInfo[]; adjustKey: string; /** Channels whose changes are events from the file (D-ui-12). */ eventChannels?: string[]; /** The files of a tab that holds several, in slot order (the first is the primary); `id` is then the group's. */ members?: Member[] };
/** One file of a tab with several. `first`/`count` are its channels' numbers in the tab; `knots` its time map. */
type Member = { id: number; path: string; /** The packet type it holds, for one of a packet file's types (S4.3-08). */ part?: string; /** What the sidebar calls it when not its file name (a live source's name, `flight.bin · gps`). */ name?: string; info: RecordingInfo; first: number; count: number; knots: [string, string][]; derived: DerivedInfo[]; missing: MissingInfo[]; align: AlignView; own: [bigint, bigint]; /** Its columns or fields marked as events (D-ui-12). */ eventChannels?: string[] };

/** Explorer's rows for a file's channels: the recording's, then its derived ones (marked ƒ). */
const chanRows = (f: OpenFile) => f.info.channels.map((c, i) => ({ name: c.name, unit: c.unit, category: c.category, labels: c.labels, missing: f.missing.find((m) => m.channel === i)?.count, derived: f.derived.find((d) => d.channel === i) && { expr: f.derived.find((d) => d.channel === i)!.expr, automatic: f.derived.find((d) => d.channel === i)!.automatic } }));

const state = {
  file: null as null | OpenFile,
  t0: 0n,
  t1: 1n,
  history: [] as [bigint, bigint][],
  future: [] as [bigint, bigint][],
  /** Each pane's last reply. */
  layers: [] as (Layer | null)[],
  ov: null as Layer | null,
  /** The overview needs asking for again (layout, selection, size or build progress changed, or it's coarse). */
  ovStale: true,
  generation: 0,
  drawnGeneration: 0,
  inflight: false,
  pending: false,
  /** The last exact reply's round trip: a slow one means a cold file, so new views ask for coarse first. */
  exactMs: Infinity,
  /** Build progress; null when built. */
  building: null as null | { done: number; total: number; until: bigint | null },
  /** Where the hatching starts on screen: it glides toward what the panes have drawn rather than jumping. */
  hatchFrom: null as bigint | null,
  /** When each pane's view became coarse: the label shows only if it stays coarse a moment. */
  coarseSince: [] as (number | null)[],
  hoverT: null as bigint | null,
  hover: new Map<number, { t: bigint; v: number | null }>(),
  A: null as bigint | null,
  B: null as bigint | null,
  box: null as null | { pane: number; x0: number; x1: number },
  /** A box being dragged on the overview (x from the left of the centre area). */
  ovBox: null as null | { x0: number; x1: number },
  drawScheduled: false,
  onQuery: null as null | ((q: QueryStats) => void),
  onPaint: null as null | ((p: { coarse: boolean; complete: boolean }) => void),
};

// ---------- colours ----------

let tokenCache: Record<string, string> | null = null;
function tokens(): Record<string, string> {
  if (tokenCache) return tokenCache;
  const css = getComputedStyle(document.documentElement);
  const names = ['--plot-bg', '--grid', '--fg', '--fg-muted', '--accent', '--cursor', '--border', '--font-data', '--font-ui', '--warn', '--danger'];
  for (let i = 1; i <= 8; i++) names.push(`--trace-${i}`);
  tokenCache = Object.fromEntries(names.map((n) => [n, css.getPropertyValue(n).trim()]));
  return tokenCache;
}
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
  tokenCache = null;
  ui.themeTick++;
  renderPanes();
});
const colorOf = (ch: number) => {
  const c = chColor(ch);
  if (c == null) return tokens()[`--trace-${colorIdx(ch) + 1}`];
  const m = /^var\((--trace-\d)\)$/.exec(c);
  return m ? tokens()[m[1]] : c;
};
function rgba(hex: string, a = 1): Rgba {
  const h = hex.replace('#', '');
  const n = parseInt(h.length === 3 ? [...h].map((c) => c + c).join('') : h, 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255, a];
}
const css = (hex: string, a: number) => {
  const [r, g, b] = rgba(hex);
  return `rgba(${Math.round(r * 255)},${Math.round(g * 255)},${Math.round(b * 255)},${a})`;
};

// ---------- geometry ----------

function rectIn(el: Element, inset: { l: number; r: number; t: number; b: number }): Rect {
  const c = center.getBoundingClientRect();
  const r = el.getBoundingClientRect();
  return { x: r.left - c.left + inset.l, y: r.top - c.top + inset.t, w: r.width - inset.l - inset.r, h: r.height - inset.t - inset.b };
}

/** The plot rectangle of pane `i`, in CSS pixels on the canvases. */
function plotRect(i: number): Rect {
  const el = stackEl.querySelector(`[data-pane="${i}"] .plot`);
  if (!el) return { x: 0, y: 0, w: 0, h: 0 };
  return rectIn(el, { l: PAD.left, r: rightPad(), t: 4, b: labelled(i) ? PAD.timeLabels : 4 });
}

function ovRect(): Rect | null {
  const el = document.querySelector('.ovplot');
  return el ? rectIn(el, { l: 1, r: 1, t: 1, b: 1 }) : null;
}

/** Pixel columns the core reduces pane `i` for: its plot width in device pixels. */
function widthPx(i = 0): number {
  return Math.max(1, Math.round(plotRect(i).w * (window.devicePixelRatio || 1)));
}

/** The overview's entry id in a view batch (panes are 0, 1, …). */
const OVERVIEW = 0xffffffff;

/** The default gap factor, and the smallest a channel can have (as in the core). */
const GAP_DEFAULT = 4;
const GAP_MIN = 2;

/** The gap factor of channel `ch`: a time jump over this many median intervals breaks its line. */
const gapFactor = (ch: number): number => (state.file && settings.gapFactors[state.file.info.path]?.[ch]) || GAP_DEFAULT;

/** Each pane's channels. */
const panes = (): number[][] => stack.panes.map((p) => p.channels);
const plotted = () => [...new Set(panes().flat())];
const hasPlot = hasChart;
/** Panes whose plot draws traces, which the core reduces for it (a spectrogram's picture is asked for as it is drawn). */
const hasTraces = (i: number): boolean => hasPlot(i) && !isSpec(i);

function samplesInView(): number {
  const f = state.file;
  if (!f || f.last <= f.first) return f?.info.samples ?? 0;
  const lo = state.t0 > f.first ? state.t0 : f.first;
  const hi = state.t1 < f.last ? state.t1 : f.last;
  return hi <= lo ? 0 : Math.round((f.info.samples * Number(hi - lo)) / Number(f.last - f.first));
}

const tAt = (r: Rect, x: number) => state.t0 + BigInt(Math.round(((x - r.x) / r.w) * Number(state.t1 - state.t0)));
const xAt = (r: Rect, t: bigint) => r.x + (Number(t - state.t0) / Number(state.t1 - state.t0)) * r.w;

// ---------- queries ----------

/** Puts a reply's traces on the GPU; channels `logOf` names are uploaded as log10 values (non-positive ones as gaps). */
function upload(layer: Layer | null, reply: Reply, logOf: (ch: number) => boolean = () => false): Layer {
  const next: Layer = { originNs: reply.originNs, xScaleNs: reply.xScaleNs, builtUntil: reply.builtUntil, traces: new Map() };
  for (const t of reply.traces) {
    const old = layer?.traces.get(t.channel);
    layer?.traces.delete(t.channel);
    const log = logOf(t.channel);
    let [y, yMin, yMax] = [t.y, t.yMin, t.yMax];
    if (log) {
      y = t.y.map((v) => (v > 0 ? Math.log10(v) : NaN));
      yMax = t.yMax > 0 ? Math.log10(t.yMax) : NaN;
      yMin = t.yMin > 0 ? Math.log10(t.yMin) : y.reduce((a, v) => (v < a ? v : a), Infinity);
    }
    // steps (flags, modes): each sample holds until the next, so a raw trace is uploaded with a corner after every point
    let [ux, uy, ud] = [t.x, y, t.dashed];
    if (t.kind === 'raw' && chDisp(t.channel).step && t.x.length > 1) {
      const n = t.x.length;
      ux = new Float32Array(2 * n - 1) as typeof t.x;
      uy = new Float32Array(2 * n - 1) as typeof y;
      for (let k = 0; k < n; k++) {
        ux[2 * k] = t.x[k];
        uy[2 * k] = y[k];
        if (k + 1 < n) {
          ux[2 * k + 1] = t.x[k + 1];
          uy[2 * k + 1] = y[k];
        }
      }
      ud = t.dashed && (Uint32Array.from(t.dashed, (k) => 2 * k) as typeof t.dashed);
    }
    const gl = renderer.upload(ux, uy, old?.gl, ud);
    if (t.kind === 'm4') renderer.envelope(gl, t.x, y);
    else renderer.dropEnvelope(gl);
    next.traces.set(t.channel, {
      gl,
      x: t.x,
      y,
      log,
      yMin,
      yMax,
      coarse: t.coarse,
      points: t.x.length,
      raw: t.kind === 'raw',
    });
  }
  layer?.traces.forEach((t) => renderer.free(t.gl));
  return next;
}

/** A pane's or the overview's request: its channels with their gap factors, over its own width. */
/** One pane's (or the overview's) part of a view request; `rawMax`: Draw every sample up to this many in view. */
function entry(id: number, channels: number[], t0: bigint, t1: bigint, width: number, rawMax = 0) {
  return { id, channels, gapFactors: channels.map(gapFactor), t0: t0.toString(), t1: t1.toString(), widthPx: width, rawMax, connectGaps: settings.gapLines === 'connect' };
}

const LIVE_VIEW_EVERY_MS = 16;
let lastViewAt = 0;
let viewTimer = 0;

// ---------- following live: only what changed (D-live-09) ----------
// While a live view follows at a fixed zoom, a pane asks with `since` (its newest real point) and the core sends only
// the points from the start of that point's bucket on (buckets sit on a global time grid, and live data only grows
// forward in time); the pane keeps its own points before that and appends the new ones. A zoom, a pan, other channels
// or a reply that can't be joined (a trace turned from raw samples into buckets as the window filled) asks for the
// whole view again.

/** Each pane's last reply (whole, or joined with the tails since), the shape of the view it answered and that view's end. */
const held = new Map<number, { shape: string; reply: Reply; t1: bigint }>();
const shapeOf = (e: ReturnType<typeof entry>) => `${BigInt(e.t1) - BigInt(e.t0)}|${e.widthPx}|${e.channels.join(',')}|${e.rawMax}|${e.connectGaps}|${e.gapFactors.join(',')}`;
const floorDiv = (a: bigint, b: bigint) => (a >= 0n ? a / b : -((-a + b - 1n) / b));

/** The time of the newest real (not gap) point every trace of a reply has, or null when one has none. */
function newestReal(r: Reply): bigint | null {
  let newest: number | null = null;
  for (const t of r.traces) {
    let k = t.x.length - 1;
    while (k >= 0 && Number.isNaN(t.y[k])) k--;
    if (k < 0) return null;
    newest = newest == null ? t.x[k] : Math.min(newest, t.x[k]);
  }
  return newest == null ? null : r.originNs + BigInt(Math.floor(newest * r.xScaleNs));
}

/** `old` (what a pane holds) joined with `tail` (the core's points from since's bucket on, `m4::tail_from`), over the
 *  view starting at `t0`; null when they can't be joined. Old points are placed against the cut in their own
 *  coordinates (times come as float32 offsets): one that rounds onto the cut is left to the tail, which resends it. */
function joinTail(old: Reply, tail: Reply, since: bigint, t0: bigint): Reply | null {
  if (old.xScaleNs !== tail.xScaleNs || tail.xScaleNs <= 0) return null;
  const scale = tail.xScaleNs;
  const bw = BigInt(Math.round(scale)) || 1n;
  const shift = Number(old.originNs - tail.originNs) / scale;
  // the joined reply keeps the old points' origin and brings the tail's few points onto it; only when that origin has
  // drifted far behind the view (float32 times lose precision past ~2^16 buckets) are all its points moved to the tail's
  const rebase = Math.abs(shift) > 65536;
  const traces: Trace[] = [];
  for (const t of tail.traces) {
    const o = old.traces.find((q) => q.channel === t.channel);
    if (!o || o.kind !== t.kind || o.coarse || t.coarse) return null;
    const m4 = t.kind === 'm4';
    const cut = m4 ? floorDiv(since, bw) * bw : since;
    const from = m4 ? floorDiv(t0, bw) * bw : t0;
    const cutX = Math.fround(Number(cut - old.originNs) / scale);
    const fromX = Math.fround(Number(from - old.originNs) / scale);
    // a trace's times only grow: the first point at or after a place, by halving (this runs ~30 times a second for every
    // trace of a following pane: written for speed, no allocation per point; Gate 3, Nov 30: the first version took 22 ms
    // for 32 traces and halved the frame rate)
    const firstAt = (v: number, lo: number) => {
      let hi = o.x.length;
      while (lo < hi) {
        const mid = (lo + hi) >>> 1;
        if (o.x[mid] < v) lo = mid + 1;
        else hi = mid;
      }
      return lo;
    };
    const a = Math.max(0, firstAt(fromX, 0) - 1); // the point before the view, so the line runs to its edge
    const b = firstAt(cutX, a);
    const kept = b - a;
    const n = kept + t.x.length;
    const x = new Float32Array(n);
    const y = new Float32Array(n);
    x.set(o.x.subarray(a, b));
    y.set(o.y.subarray(a, b));
    y.set(t.y, kept);
    if (rebase) {
      for (let k = 0; k < kept; k++) x[k] += shift;
      x.set(t.x, kept);
    } else for (let k = 0; k < t.x.length; k++) x[kept + k] = t.x[k] - shift;
    let nd = 0;
    for (let k = 0; k < o.dashed.length; k++) if (o.dashed[k] > a && o.dashed[k] < b) nd++;
    const dashed = new Uint32Array(nd + t.dashed.length);
    nd = 0;
    for (let k = 0; k < o.dashed.length; k++) if (o.dashed[k] > a && o.dashed[k] < b) dashed[nd++] = o.dashed[k] - a;
    for (let k = 0; k < t.dashed.length; k++) dashed[nd + k] = t.dashed[k] + kept;
    let yMin = Infinity;
    let yMax = -Infinity;
    for (let k = 0; k < n; k++) {
      const v = y[k];
      if (v < yMin) yMin = v;
      if (v > yMax) yMax = v;
    }
    traces.push({ ...t, x, y, dashed, yMin: yMin === Infinity ? NaN : yMin, yMax: yMax === -Infinity ? NaN : yMax });
  }
  if (old.traces.length !== tail.traces.length) return null;
  return { ...tail, originNs: rebase ? tail.originNs : old.originNs, traces };
}

/** Asks for every pane and, when stale, the overview, in one query under one generation. */
async function requestView(precision?: 'coarse' | 'exact'): Promise<void> {
  const f = state.file;
  if (!f || !stack.panes.length) return;
  // following a live source, each frame asks for the view (followLive): once a frame, and a frame that finds one on its
  // way leaves it (the next frame asks again) rather than queueing one more mid-frame. Other asks while following wait
  // at least 16 ms after the last (the design's display rate, 30 to 60 Hz); frames in between re-project the last reply
  const onFrame = live.on && live.following && liveDriving;
  if (state.inflight) {
    if (!onFrame) state.pending = true;
    return;
  }
  const wait = live.on && live.following && !onFrame ? LIVE_VIEW_EVERY_MS - (performance.now() - lastViewAt) : 0;
  if (wait > 0) {
    if (!viewTimer) viewTimer = window.setTimeout(() => ((viewTimer = 0), void requestView(precision)), wait);
    return;
  }
  // this frame's ask covers one a timer was holding
  if (viewTimer) viewTimer = (clearTimeout(viewTimer), 0);
  lastViewAt = performance.now();
  state.inflight = true;
  state.pending = false;
  const generation = ++state.generation;
  const want = precision ?? (state.exactMs > 150 ? 'coarse' : 'exact');
  const inView = samplesInView();
  // values and table panes have no plot to ask for
  const rawMax = Number(settings.drawRaw) || 0;
  // only the panes on screen or about a screen away: one pane each of 773 channels asked the core for 773 views at once
  // (owner, Dec 3: ~5 s, where the same channels in one pane drew at once); the others are asked for as they come near
  const near = nearPanes();
  const entries: (ReturnType<typeof entry> & { since?: string })[] = panes().flatMap((chans, i) => (hasTraces(i) && near(i) ? [entry(i, chans, state.t0, state.t1, widthPx(i), rawMax)] : []));
  for (const e of entries) askedKey.set(e.id, viewKey(e));
  // following live at the zoom a pane already holds: ask only for what changed since its newest point
  const following = live.on && live.following && want === 'exact';
  const sinceOf = new Map<number, bigint>();
  for (const e of entries) {
    const h = held.get(e.id);
    // its newest real point, and no later than the end of the view it holds: a trace's last point can be the sample past
    // the edge, beyond buckets that view never reduced
    const newest = following && h && h.shape === `${f.id}|${shapeOf(e)}` ? newestReal(h.reply) : null;
    const since = newest != null && h ? (newest < h.t1 - 1n ? newest : h.t1 - 1n) : null;
    if (since != null) {
      e.since = since.toString();
      sinceOf.set(e.id, since);
    } else held.delete(e.id);
  }
  const r = ovRect();
  const withOv = state.ovStale && !!r;
  if (withOv && r) {
    const w = Math.max(1, Math.round(r.w * (window.devicePixelRatio || 1)));
    entries.push(entry(OVERVIEW, ovChans(), f.first, f.last + 1n, w));
    state.ovStale = false;
  }
  const started = performance.now();
  let followUp = false;
  try {
    const batch: Batch = decodeBatch(await invoke<ArrayBuffer>('view', { file: f.id, tab: tabs.active, generation, precision: want, entries }));
    const ms = performance.now() - started;
    const panes = [...batch.entries].filter(([id]) => id !== OVERVIEW).map(([, reply]) => reply);
    const traces = panes.flatMap((reply) => reply.traces);
    const coarse = traces.some((t) => t.coarse);
    if (!coarse) state.exactMs = ms;
    const ov = batch.entries.get(OVERVIEW);
    if (ov) {
      state.ov = upload(state.ov, ov);
      if (ov.traces.some((t) => t.coarse)) state.ovStale = true;
    }
    if (generation > state.drawnGeneration) {
      state.drawnGeneration = generation;
      // join each tail to what its pane holds; one that can't be joined leaves the pane as it was, and the whole view
      // is asked for next
      const joinAt = performance.now();
      const whole = new Map<number, Reply>();
      for (const e of entries) {
        let reply = batch.entries.get(e.id);
        if (!reply || e.id === OVERVIEW) continue;
        const since = sinceOf.get(e.id);
        if (since != null) {
          const joined = joinTail(held.get(e.id)!.reply, reply, since, BigInt(e.t0));
          liveTail.push({ pane: e.id, sent: reply.traces.reduce((a, t) => a + t.x.length, 0), joined: !!joined });
          if (liveTail.length > 200) liveTail.shift();
          if (!joined) {
            held.delete(e.id);
            state.pending = true;
            continue;
          }
          reply = joined;
        }
        if (!reply.traces.some((t) => t.coarse)) held.set(e.id, { shape: `${f.id}|${shapeOf(e)}`, reply, t1: BigInt(e.t1) });
        else held.delete(e.id);
        whole.set(e.id, reply);
      }
      const uploadAt = performance.now();
      state.layers = stack.panes.map((_, i) => {
        const reply = whole.get(i);
        return reply ? upload(state.layers[i] ?? null, reply, (ch) => !!axisOf(i, axisKey(i, ch)).log) : (state.layers[i] ?? null);
      });
      const [joinMs, uploadMs] = [uploadAt - joinAt, performance.now() - uploadAt];
      const points = traces.reduce((a, t) => a + t.x.length, 0);
      const kind = traces.some((t) => t.kind === 'm4') ? 'M4' : 'raw';
      ui.perf = `${points.toLocaleString()} points · ${kind}${coarse ? ' · coarse' : ''} · ${ms.toFixed(0)} ms`;
      state.onQuery?.({ ms, reduceUs: traces[0]?.reduceUs ?? 0, points, bytes: batch.bytes, samplesInView: inView, coarse, traces: traces.length, joinMs, uploadMs });
      followUp = coarse && !state.pending;
    }
    if (ov && state.ovStale && !state.pending) followUp = true;
    scheduleDraw();
  } catch (e) {
    if (withOv) state.ovStale = true;
    note(`Couldn't draw the view: ${e}`);
  } finally {
    state.inflight = false;
    if (state.pending) void requestView();
    else if (followUp) void requestView('exact');
  }
}

/** What each pane was last asked for (its span and shape): a pane scrolled near that wasn't asked for this view is. */
const askedKey = new Map<number, string>();
const viewKey = (e: ReturnType<typeof entry>) => `${state.file?.id}|${e.t0}|${shapeOf(e)}`;
/** Which panes are on screen or within a screen of it, from one read of the layout. */
function nearPanes(): (i: number) => boolean {
  const s = stackEl.getBoundingClientRect();
  if (s.height <= 0) return () => true;
  const tops = new Map<number, [number, number]>();
  for (const el of stackEl.querySelectorAll<HTMLElement>('section.pane[data-pane]')) {
    const r = el.getBoundingClientRect();
    tops.set(Number(el.dataset.pane), [r.top, r.bottom]);
  }
  return (i) => {
    const r = tops.get(i);
    return !r || (r[1] >= s.top - s.height && r[0] <= s.bottom + s.height);
  };
}
let nearRaf = 0;
/** The stack scrolled: panes that came near and weren't asked for the view in front are asked for now. */
stackEl.addEventListener(
  'scroll',
  () => {
    if (nearRaf) return;
    nearRaf = requestAnimationFrame(() => {
      nearRaf = 0;
      if (!state.file) return;
      const near = nearPanes();
      const rawMax = Number(settings.drawRaw) || 0;
      const stale = panes().some((chans, i) => hasTraces(i) && near(i) && askedKey.get(i) !== viewKey(entry(i, chans, state.t0, state.t1, widthPx(i), rawMax)));
      if (stale) void requestView('exact');
    });
  },
  { passive: true },
);

/** For the tests: each tail a pane joined while following live (points sent, joined or not). */
const liveTail: { pane: number; sent: number; joined: boolean }[] = [];

/** Asks for the overview again with the panes. */
function overviewChanged(): void {
  state.ovStale = true;
  void requestView();
}

// hover: each channel's real sample nearest the pointer
let hoverInflight = false;
let hoverWanted: bigint | null = null;
async function requestHover(t: bigint | null): Promise<void> {
  hoverWanted = t;
  if (hoverInflight || !state.file) return;
  if (t == null) {
    state.hover.clear();
    updateChips();
    scheduleDraw();
    void requestResting();
    return;
  }
  hoverInflight = true;
  try {
    const got = await invoke<Nearest[]>('values_at', { file: state.file.id, tab: tabs.active, channels: plotted(), t: t.toString() });
    if (hoverWanted != null) {
      state.hover = new Map(got.map((n) => [n.channel, { t: BigInt(n.t), v: n.value }]));
      updateChips();
      scheduleDraw();
    }
  } finally {
    hoverInflight = false;
    if (hoverWanted !== t) void requestHover(hoverWanted);
  }
}

// value tiles off the charts: cursor A, else the end of the view
let restingWanted = 0;
async function requestResting(): Promise<void> {
  const f = state.file;
  const chans = [...new Set(stack.panes.filter((p) => p.mode === 'values' || p.mode === 'cv').flatMap((p) => p.channels))];
  const mine = ++restingWanted;
  setValuesAt();
  if (!f || !chans.length) {
    if (Object.keys(stack.resting).length) stack.resting = {};
    return;
  }
  const t = state.A ?? (state.t1 > f.last ? f.last : state.t1);
  const got = await invoke<Nearest[]>('values_at', { file: f.id, tab: tabs.active, channels: chans, t: t.toString() });
  if (mine !== restingWanted) return;
  stack.resting = Object.fromEntries(got.map((n) => [n.channel, fmtMeasure(f.id, n.channel, n.value)]));
  stack.restingLevels = Object.fromEntries(got.map((n) => [n.channel, chLevel(n.channel, n.value)]));
}

// ---------- view ----------

/** True (with a note and Unlock) when the view is locked: gestures call this before changing it. */
function locked(): boolean {
  if (!isLocked()) return false;
  note('The view is locked.', () => setLocked(false), 'Unlock');
  return true;
}

/** Link time view: tells the other windows that link too where this one's view and cursors are. */
let linkApplying = false;
function linkSend(): void {
  const f = state.file;
  if (!settings.linkView || linkApplying || !f) return;
  const cursors = settings.linkCursors ? { A: state.A == null ? null : String(state.A), B: state.B == null ? null : String(state.B) } : null;
  void invoke('link_send', { view: { t0: String(state.t0), t1: String(state.t1), cursors } }).catch(() => {});
}

/** `--detail` from the dialog's three fields (Light's raw windows); 0 turns them off. Fields left at the defaults send
 *  nothing, so each rule-and-check set's own default applies (D-cli-06). */
function htmlDetail(o: typeof settings.exportHtml): string | null {
  const d = { ...DEFAULT_DETAIL, ...o.detail };
  if (d.factor === DEFAULT_DETAIL.factor && d.min === DEFAULT_DETAIL.min && Math.max(d.cap, d.min) === DEFAULT_DETAIL.cap) return null;
  return d.factor <= 0 && d.min <= 0 ? '0' : `${d.factor}x,${d.min}s,${Math.max(d.cap, d.min)}s`;
}

function setView(t0: bigint, t1: bigint, remember = false): void {
  const f = state.file;
  if (!f) return;
  scheduleSessionSave();
  if (remember) {
    state.history.push([state.t0, state.t1]);
    state.future = [];
  }
  // the view stays inside the recording, as in the prototype: at most all of it, and a pan stops at either end. Following
  // live, it may end past the last poll's end (followLive moves it on by the time since): the core answers with every
  // sample it holds by then, so the poll's period isn't part of a sample's time to the screen (D-live-10)
  const ahead = live.on && live.following && liveDriving && t1 > f.last + 1n;
  const [lo, hi] = [f.first, ahead ? t1 : f.last + 1n];
  let span = t1 - t0;
  const minSpan = 1000n; // 1 µs
  const maxSpan = hi - lo;
  if (span < minSpan || span > maxSpan) {
    if (span < minSpan && lastPointer) flash('Maximum zoom', lastPointer.clientX, lastPointer.clientY);
    const mid = t0 + span / 2n;
    span = span < minSpan ? minSpan : maxSpan;
    t0 = mid - span / 2n;
  }
  if (t0 < lo) t0 = lo;
  if (t0 + span > hi) t0 = hi - span;
  state.t0 = t0;
  state.t1 = t0 + span;
  linkSend();
  // any view you choose stops following the playhead (it keeps going); Follow brings it back
  if (play.open && play.follow && !playDriving) play.follow = false;
  // and in a live tab, stops following now; Jump to live comes back
  if (live.on && live.following && !liveDriving) live.following = false;
  if (live.on) live.back = Math.max(0, Number(f.last - state.t1) / 1e9);
  updateRange();
  scheduleDraw();
  void requestView();
  if (state.hoverT == null) void requestResting();
  if (state.A == null || state.B == null) scheduleMeasure();
  if (stack.stats.view || stack.panes.some((p) => p.mode === 'stats')) schedulePaneStats();
}

// ---------- Play: a playhead moves through the file and the view follows it ----------

let playDriving = false;
let playRaf = 0;
let playLast = 0;
/** The playhead as a time, and a time as seconds from the file's first sample. */
const playNs = () => (state.file ? state.file.first + BigInt(Math.round(play.t * 1e9)) : 0n);
const secsOf = (t: bigint) => (state.file ? Number(t - state.file.first) / 1e9 : 0);

/** Opens the transport: the playhead at cursor A, or near the end of the view, at a speed that plays the file in
 * about 3 minutes, with the window the view has (or a 20th of the file). */
function openPlay(): void {
  const f = state.file;
  if (!f || play.open) return;
  const end = Number(f.last - f.first) / 1e9;
  const span = Number(state.t1 - state.t0) / 1e9;
  Object.assign(play, {
    open: true,
    running: false,
    end,
    t: Math.max(0, Math.min(end, state.A != null ? secsOf(state.A) : secsOf(state.t0) + span * 0.85)),
    speed: Math.max(1, SPEEDS.find((s) => end / s <= 180) ?? SPEEDS[SPEEDS.length - 1]),
    win: Math.max(4e-6, span < end * 0.9 ? span : end / 20),
    follow: true,
    loop: false,
    canLoop: state.A != null && state.B != null,
  });
  followPlayhead();
}

function closePlay(): void {
  Object.assign(play, { open: false, running: false });
  cancelAnimationFrame(playRaf);
  playRaf = 0;
  scheduleDraw();
}

/** The A–B span when looping, in seconds. */
function loopSpan(): [number, number] | null {
  if (!play.loop || state.A == null || state.B == null || state.A === state.B) return null;
  const [a, b] = [secsOf(state.A), secsOf(state.B)];
  return [Math.min(a, b), Math.max(a, b)];
}

function togglePlay(): void {
  if (!play.open) openPlay();
  if (!play.open) return;
  play.running = !play.running;
  const lp = loopSpan();
  if (play.running && lp && (play.t < lp[0] || play.t >= lp[1])) play.t = lp[0];
  if (play.running && play.t >= play.end - 1e-9) play.t = 0;
  if (play.running) {
    play.follow = true;
    playLast = performance.now();
    if (!playRaf) playRaf = requestAnimationFrame(playFrame);
    followPlayhead();
  }
}

/** The view, following: the playhead at 85% of the window, so a little of what comes shows. */
function followPlayhead(): void {
  const f = state.file;
  if (!f || !play.open || !play.follow) return;
  let t1 = play.t + play.win * 0.15;
  let t0 = t1 - play.win;
  if (t0 < 0) [t0, t1] = [0, t1 - t0];
  if (t1 > play.end) [t0, t1] = [Math.max(0, t0 - (t1 - play.end)), play.end];
  playDriving = true;
  setView(f.first + BigInt(Math.round(t0 * 1e9)), f.first + BigInt(Math.round(t1 * 1e9)) + 1n);
  playDriving = false;
}

function playFrame(now: number): void {
  playRaf = 0;
  if (!play.open || !play.running) return;
  // never back: a frame's time is when it began, which can come before the press that started play (playLast); a step
  // back from an event Stop at paused on passed it again on the next step and paused there once more (Linux CI, Dec 13)
  const dt = Math.max(0, Math.min(0.25, (now - playLast) / 1000));
  playLast = now;
  const before = play.t;
  let t = play.t + dt * play.speed;
  const lp = loopSpan();
  // while looping, a playhead outside A–B goes to A: the loop may be turned on while playing past B, or before A, and
  // it then looped only after a pause and play (owner, rc.1 test plan 3.4)
  if (lp && (t >= lp[1] || t < lp[0])) t = lp[0];
  else if (t >= play.end) [t, play.running] = [play.end, false];
  // Stop at: pause with the next matching event at the playhead (the next play goes on past it)
  const stop = settings.stopAt !== 'off' && play.running && state.file ? nextStop(before, t, state.file.first) : null;
  if (stop != null) [t, play.running] = [stop, false];
  play.t = t;
  followPlayhead();
  // readouts follow the playhead: while playing it wins over the pointer (owner's 1.0.0 pass, 7.5: gauges froze with
  // the pointer resting on a chart); paused, the pointer reads
  void requestHover(readoutT());
  scheduleDraw();
  if (play.running) playRaf = requestAnimationFrame(playFrame);
}

/** The start (seconds from the file's start) of the first event the playhead passes in (from, to], if Stop at wants it. */
function nextStop(from: number, to: number, first: bigint): number | null {
  const want = stopCats(settings.stopAt);
  let best: number | null = null;
  for (const e of marked()) {
    if (want === 'off' || (want !== 'any' && !want.includes(e.category))) continue;
    const s = Number(BigInt(e.start) - first) / 1e9;
    if (s > from && s <= to && (best == null || s < best)) best = s;
  }
  return best;
}

/** Playback is running: the playhead, not the pointer, is what readouts and widgets read. */
const playing = (): boolean => play.open && play.running && !!state.file;
/** The time the readouts read: the playhead while playing, else the pointer (null: none). */
const readoutT = (): bigint | null => (playing() ? playNs() : state.hoverT);

function seekPlay(t: number): void {
  play.t = Math.max(0, Math.min(play.end, t));
  play.follow = true;
  followPlayhead();
  if (state.hoverT == null || playing()) void requestHover(playNs());
  scheduleDraw();
}

Object.assign(playActions, {
  open: openPlay,
  toggle: togglePlay,
  seek: seekPlay,
  setWindow: (w: number) => {
    play.win = Math.min(w, play.end || w);
    play.follow = true;
    followPlayhead();
  },
  follow: () => {
    play.follow = true;
    followPlayhead();
  },
  close: closePlay,
});

/** The playhead across a plot. */
function drawPlayhead(ctx: CanvasRenderingContext2D, r: Rect, tk: Record<string, string>, t0 = state.t0, t1 = state.t1): void {
  if (!play.open || !state.file) return;
  const t = playNs();
  if (t < t0 || t > t1) return;
  const x = Math.round(r.x + (Number(t - t0) / Number(t1 - t0)) * r.w) + 0.5;
  ctx.save();
  ctx.strokeStyle = tk['--accent'];
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.moveTo(x, r.y);
  ctx.lineTo(x, r.y + r.h);
  ctx.stroke();
  ctx.restore();
}

/** Glides to a view over about 0.3 s on its centre and log(span), so a 2× and a 200× zoom look even. */
let glide = 0;
/** Glides the view to `t0`..`t1`; refused while locked unless `force` (a link opening the page, not a gesture). */
function glideTo(t0: bigint, t1: bigint, force = false): void {
  if (!force && locked()) return;
  state.history.push([state.t0, state.t1]);
  state.future = [];
  const id = ++glide;
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) return setView(t0, t1);
  const [c0, s0] = [Number(state.t0 + state.t1) / 2, Math.log(Number(state.t1 - state.t0))];
  const [c1, s1] = [Number(t0 + t1) / 2, Math.log(Number(t1 - t0))];
  const start = performance.now();
  const step = (now: number) => {
    if (id !== glide) return;
    const p = Math.min(1, (now - start) / 300);
    const e = 1 - (1 + 8 * p) * Math.exp(-8 * p); // critically damped
    const c = c0 + (c1 - c0) * e;
    const s = Math.exp(s0 + (s1 - s0) * e);
    if (p >= 1) setView(t0, t1);
    else {
      setView(BigInt(Math.round(c - s / 2)), BigInt(Math.round(c + s / 2)));
      requestAnimationFrame(step);
    }
  };
  requestAnimationFrame(step);
}
const stopGlide = () => void glide++;

function fit(): void {
  const f = state.file;
  if (f) glideTo(f.first, f.last + 1n);
}

function back(): void {
  if (state.history.length && locked()) return;
  const v = state.history.pop();
  if (!v) return;
  state.future.push([state.t0, state.t1]);
  stopGlide();
  setView(v[0], v[1]);
}

function forward(): void {
  if (state.future.length && locked()) return;
  const v = state.future.pop();
  if (!v) return;
  state.history.push([state.t0, state.t1]);
  stopGlide();
  setView(v[0], v[1]);
}

function updateRange(): void {
  const span = Number(state.t1 - state.t0);
  ui.range = state.file ? `${ui.time === 'samples' ? 'Sample ' : ''}${readoutTime(state.t0, span)} → ${readoutTime(state.t1, span)}` : '';
  ui.span = state.file ? `${spanText(span)} visible` : '';
  ui.canBack = state.history.length > 0;
}

/** What table panes read: the file, the time view and the cursors (only written when they change). */
function syncView(): void {
  const v = ui.view;
  const file = state.file?.id ?? null;
  const [t0, t1] = [state.t0.toString(), state.t1.toString()];
  const [A, B] = [state.A?.toString() ?? null, state.B?.toString() ?? null];
  const [first, end] = [state.file?.first.toString() ?? '0', state.file ? (state.file.last + 1n).toString() : '1'];
  if (v.file !== file || v.t0 !== t0 || v.t1 !== t1 || v.first !== first || v.end !== end || v.A !== A || v.B !== B) ui.view = { file, t0, t1, first, end, A, B };
}

// ---------- drawing ----------

/** For Gate 3: how long each frame's draw took (ms), the last 4000. */
export const drawMs: number[] = [];

function draw(): void {
  const drawAt = performance.now();
  try {
    drawFrame();
  } finally {
    drawMs.push(performance.now() - drawAt);
    if (drawMs.length > 4000) drawMs.shift();
  }
  gateOnDraw?.();
}

/** For the gates: called after every frame's draw (the live latency measurement). */
let gateOnDraw: (() => void) | null = null;

/** The time (ns) of the newest real point the panes hold, which is what the last draw put on screen; null before any. */
function drawnEdge(): bigint | null {
  let edge: bigint | null = null;
  for (const h of held.values()) {
    const n = newestReal(h.reply);
    if (n != null && (edge == null || n < edge)) edge = n;
  }
  return edge;
}

function drawFrame(): void {
  state.drawScheduled = false;
  syncView();
  renderer.begin();
  const dpr = window.devicePixelRatio || 1;
  const w = overlay.clientWidth;
  const h = overlay.clientHeight;
  if (overlay.width !== Math.round(w * dpr) || overlay.height !== Math.round(h * dpr)) {
    overlay.width = Math.round(w * dpr);
    overlay.height = Math.round(h * dpr);
  }
  const ctx = overlay.getContext('2d')!;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  const f = state.file;
  if (!f) return;
  const tk = tokens();
  const span = Number(state.t1 - state.t0);
  const style: AxesStyle = { grid: tk['--grid'], muted: tk['--fg-muted'], mono: tk['--font-data'], timeLabels: false };
  let coarse = false;
  let complete = stack.panes.length > 0;

  // panes scroll inside the stack: nothing is drawn outside its visible part
  const clip = rectIn(stackEl, { l: 0, r: 0, t: 0, b: 0 });
  let gutter = PAD.left;
  panes().forEach((chans, i) => {
    if (!hasPlot(i)) return;
    const r = plotRect(i);
    drawnTop[i] = Math.round(r.y);
    if (r.y + r.h + PAD.timeLabels < clip.y || r.y - 4 > clip.y + clip.h) return;
    ctx.save();
    ctx.beginPath();
    ctx.rect(clip.x, clip.y, clip.w, clip.h);
    ctx.clip();
    if (isSpec(i)) {
      gutter = Math.max(gutter, drawSpectrogram(ctx, r, i, tk, style));
      drawBox(ctx, r, i, tk);
      ctx.restore();
      return;
    }
    const main = state.layers[i];
    // each axis's range: what its traces hold in view, or what its settings say
    const keys: AxisKey[] = units(i).length > 1 ? ['u0', 'u1'] : ['u0'];
    const keyOf = new Map(chans.map((ch) => [ch, keys.length > 1 ? axisKey(i, ch) : 'u0']));
    const ranges = {} as Record<AxisKey, YAxis>;
    for (const key of keys) {
      const ax = axisOf(i, key);
      const ts = [];
      for (const ch of chans) {
        if (keyOf.get(ch) !== key) continue;
        const t = main?.traces.get(ch);
        // a trace uploaded before its axis turned log (or back) waits for the next reply
        if (!t || t.log !== !!ax.log) {
          complete = false;
          continue;
        }
        coarse ||= t.coarse;
        ts.push(t);
      }
      // an axis whose channels are one text channel shows its texts (D-ingest-12)
      const onAxis = chans.filter((ch) => keyOf.get(ch) === key);
      const texts = onAxis.length === 1 ? ui.channels[onAxis[0]]?.labels : undefined;
      // an axis is labelled with its channels' unit unless the pane's settings name it (owner, Dec 1: speed in m/s and
      // in km/h on two axes read as a wrong fit with nothing saying which axis was which)
      const unitLabel = settings.axisUnits ? [...new Set(onAxis.map(chUnit).filter(Boolean))].join(', ') : '';
      ranges[key] = { ...axisRange(ax, ts), log: ax.log, dec: ax.dec, label: ax.label ?? (unitLabel || undefined), labels: texts?.length ? texts : undefined };
    }
    paneY[i] = ranges;
    gutter = Math.max(gutter, gutterFor(ctx, ranges.u0, r.h, style.mono), gutterFor(ctx, ranges.u1, r.h, style.mono));
    if (state.file)
      for (const ch of chans) {
        const y = ranges[keyOf.get(ch) ?? 'u0'];
        if (y && !y.log) learnDecimals(state.file.id, ch, y.min, y.max);
      }
    drawAxes(ctx, r, { t0: state.t0, t1: state.t1, left: ranges.u0, right: ranges.u1 }, { ...style, timeLabels: labelled(i) });
    evDrawn[i] = paneEvents(i) ? drawEvents(ctx, r, marked(true), tk) : 0;
    for (const ch of chans) drawLimits(ctx, r, chLimits(ch), ranges[keyOf.get(ch) ?? 'u0'], tk);
    if (main && span > 0) {
      const x: Axis = { a: (2 * main.xScaleNs) / span, b: (2 * Number(main.originNs - state.t0)) / span - 1 };
      for (const ch of chans) {
        const t = main.traces.get(ch);
        const yr = ranges[keyOf.get(ch)!];
        if (!t || t.log !== !!yr.log) continue;
        const y: Axis = { a: 2 / (yr.max - yr.min), b: (-2 * yr.min) / (yr.max - yr.min) - 1 };
        renderer.draw(t.gl, x, y, rgba(colorOf(ch)), r, LINE_WIDTH * lineOf(ch).width, clip, lineOf(ch).dash, settings.envelope ? ENVELOPE_ALPHA : 0);
      }
      markers[i] = chans.length === 1 ? drawMarkers(ctx, r, main, chans[0], ranges[keyOf.get(chans[0])!], tk) : 0;
      for (const key of keys) if (axisOf(i, key).range === 'robust') drawClipped(ctx, r, main, chans.filter((ch) => keyOf.get(ch) === key), ranges[key], tk);
    }
    drawMarks(ctx, r, tk);
    drawBuilding(ctx, r, i === 0);
    drawCursors(ctx, r, tk);
    drawPlayhead(ctx, r, tk);
    drawHover(ctx, r, i, chans, tk);
    drawBox(ctx, r, i, tk);
    ctx.restore();
  });
  // "coarse" shows only when a coarse view stays up (a cold first paint), not when the exact one follows at once
  const now = performance.now();
  const coarsePanes = panes().map((chans, i) => {
    // a pane with no plot (Values, Stats, a table) is never coarse: a coarse view its index once held stayed with it and
    // labelled it, since no exact view is asked for it (owner's macOS pass, Dec 21: an export's Stats and Values panes)
    const coarse = hasTraces(i) && chans.some((ch) => state.layers[i]?.traces.get(ch)?.coarse);
    state.coarseSince[i] = coarse ? (state.coarseSince[i] ?? now) : null;
    const since = state.coarseSince[i];
    if (since != null && now - since < COARSE_LABEL_AFTER_MS) setTimeout(scheduleDraw, COARSE_LABEL_AFTER_MS - (now - since) + 5);
    return since != null && now - since >= COARSE_LABEL_AFTER_MS;
  });
  if (coarsePanes.join() !== stack.coarse.join()) stack.coarse = coarsePanes;
  // a value label wider than the gutter: the gutter widens for every pane, and the plots are drawn again in less width
  if (gutter > PAD.left) setGutter(gutter);
  glideHatch();
  drawOverview(ctx, tk);
  state.onPaint?.({ coarse, complete });
}

/** The box being dragged on pane `i`. */
function drawBox(ctx: CanvasRenderingContext2D, r: Rect, i: number, tk: Record<string, string>): void {
  if (state.box?.pane !== i) return;
  const [a, b] = [Math.min(state.box.x0, state.box.x1), Math.max(state.box.x0, state.box.x1)];
  ctx.fillStyle = css(tk['--accent'], b - a >= 4 ? 0.16 : 0.07);
  ctx.fillRect(a, r.y, b - a, r.h);
  ctx.strokeStyle = css(tk['--accent'], b - a >= 4 ? 0.8 : 0.35);
  ctx.strokeRect(Math.round(a) + 0.5, r.y + 0.5, Math.round(b - a), r.h - 1);
}

// ---------- spectrograms ----------

/** What a Spectrogram pane holds: the reply it draws, what it is of, and what was last asked for. */
interface SpecHeld {
  /** What the pane last asked for, and when it may ask again; `busy` until it is answered. */
  asked: string;
  next: number;
  busy: boolean;
  /** The last ask went wrong (the note says how). */
  failed: boolean;
  /** The reply, the file and channel (with its values' count) it is of, and its picture for these colours and span. */
  reply: Spectrogram | null;
  of: string;
  img: HTMLCanvasElement | null;
  look: string;
}
const specHeld: SpecHeld[] = [];
let specTimer = 0;
/** Counts changes of what the charts leave out (a table's Apply to charts): the same view is asked for again. */
let specMasks = 0;

const specOf = (i: number): SpecHeld => (specHeld[i] ??= { asked: '', next: 0, busy: false, failed: false, reply: null, of: '', img: null, look: '' });

/** Asks for pane `i`'s spectrogram when what it holds isn't of this view: one ask at a time, then the newest view. Whether
 *  it holds this view's already. */
function askSpectrogram(h: SpecHeld, i: number, ch: number, r: Rect): boolean {
  const f = state.file!;
  const s = stack.panes[i].spec ?? {};
  // (a table's Apply to charts is its tab's: two tabs on one file have a picture each)
  const of = `${f.id}|${ui.revs[f.id] ?? 0}|${ch}|${tabs.active}`;
  if (h.of !== of) Object.assign(h, { reply: null, img: null, failed: false, of });
  const ask = { cols: Math.max(1, Math.round(r.w)), rows: Math.max(1, Math.round(r.h)), window: s.window ?? null, hz: s.hz ?? null };
  // a view that reaches the end of a file that grows, or one still being read, can have a fuller answer later
  const key = `${of}|${state.t0}|${state.t1}|${JSON.stringify(ask)}|${specMasks}|${state.t1 >= f.last ? f.last : ''}|${!state.building}`;
  if (h.asked === key || h.busy) return !h.busy;
  const wait = h.next - performance.now();
  if (wait > 0) {
    specTimer ||= window.setTimeout(() => ((specTimer = 0), scheduleDraw()), wait);
    return false;
  }
  const from = performance.now();
  Object.assign(h, { asked: key, busy: true });
  invoke<ArrayBuffer>('spectrogram', { file: f.id, tab: tabs.active, channel: ch, t0: String(state.t0), t1: String(state.t1), ask })
    .then(
      (b) => decodeSpectrogram(b),
      (e) => void (state.file === f && note(`Couldn't draw the spectrogram: ${e}`)),
    )
    .then((reply) => {
      h.busy = false;
      h.next = nextAsk(from, performance.now(), ui.viewer || ui.browserOnly);
      // (a late answer says nothing of the channel that the pane shows by now)
      if (h.of === of) Object.assign(h, reply ? { reply, img: null, failed: false } : { failed: true });
      scheduleDraw();
    });
  return false;
}

/** Waits until each spectrogram among `list` is of this view, those scrolled out of sight too (an image shows them all); ten
 *  seconds at most. What to add to the image's note when that wasn't enough. */
async function spectrogramsReady(list: number[]): Promise<string> {
  const ready = (i: number) => {
    const ch = isSpec(i) && state.file ? specChannelOf(i) : undefined;
    return ch == null || askSpectrogram(specOf(i), i, ch, plotRect(i));
  };
  for (const end = performance.now() + 10_000; !list.map(ready).every(Boolean); await new Promise((ok) => setTimeout(ok, 40)))
    if (performance.now() > end) return ' A spectrogram took too long, so the image has what its pane showed.';
  return '';
}

/** A spectrogram's axis: the frequencies picked, else all there are. */
function specAxis(i: number): YAxis {
  const reply = specOf(i).reply;
  const [min, max] = stack.panes[i].spec?.hz ?? [0, reply?.cols ? reply.rate / 2 : 1];
  return { min, max, label: reply?.cols ? 'Hz' : undefined };
}

/** The colours of a spectrogram in this theme (weakest to strongest). */
const specColours = (tk: Record<string, string>): Rgb[] => ramp(['--plot-bg', '--accent', '--fg'].map((t) => rgba(tk[t]).slice(0, 3).map((c) => Math.round(c * 255)) as Rgb));

/** The picture of `h`'s reply, painted once for each look. */
function specImage(h: SpecHeld, db: number, tk: Record<string, string>): HTMLCanvasElement | null {
  const s = h.reply;
  if (!s?.cols) return null;
  const look = `${db}|${tk['--plot-bg']}|${tk['--accent']}|${tk['--fg']}`;
  if (!h.img || h.look !== look) {
    const cv = document.createElement('canvas');
    [cv.width, cv.height] = [s.cols, s.rows];
    cv.getContext('2d')!.putImageData(new ImageData(pixels(s, db, specColours(tk)), s.cols, s.rows), 0, 0);
    Object.assign(h, { img: cv, look });
  }
  return h.img;
}

/** Where a spectrogram's picture goes in the plot `r`, whose axis shows `lo` to `hi` Hz. */
function specPlace(s: Spectrogram, r: Rect, lo: number, hi: number): Rect {
  const [x0, x1] = [xAt(r, s.t0), xAt(r, s.t1)];
  const y = (hz: number) => r.y + r.h * (1 - (hz - lo) / (hi - lo));
  return { x: x0, y: y(s.hi), w: x1 - x0, h: y(s.lo) - y(s.hi) };
}

/** Draws pane `i`'s spectrogram under the same events, cursors and pointer line as the charts; the left gutter it needs. */
function drawSpectrogram(ctx: CanvasRenderingContext2D, r: Rect, i: number, tk: Record<string, string>, style: AxesStyle): number {
  const h = specOf(i);
  const ch = specChannelOf(i);
  const s = stack.panes[i].spec;
  if (ch == null) Object.assign(h, { reply: null, img: null, of: '', asked: '' });
  else askSpectrogram(h, i, ch, r);
  const reply = h.reply;
  const axis = specAxis(i);
  const [lo, hi] = [axis.min, axis.max];
  paneY[i] = { u0: axis } as Record<AxisKey, YAxis>;
  drawAxes(ctx, r, { t0: state.t0, t1: state.t1, left: axis }, { ...style, timeLabels: labelled(i) });
  ctx.save();
  ctx.beginPath();
  ctx.rect(r.x, r.y, r.w, r.h);
  ctx.clip();
  const img = specImage(h, s?.span ?? SPAN_DB, tk);
  if (img && reply) {
    const at = specPlace(reply, r, lo, hi);
    // each cell as it is: smoothing would draw amplitudes between them that nothing measured
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(img, at.x, at.y, at.w, at.h);
  }
  ctx.restore();
  evDrawn[i] = paneEvents(i) ? drawEvents(ctx, r, marked(true), tk) : 0;
  drawMarks(ctx, r, tk);
  // the cursors' and the pointer's lines are the theme's text colour, as the strongest cells: a dark edge keeps them apart
  for (const t of [state.A, state.B, state.hoverT]) {
    if (t == null || t < state.t0 || t > state.t1) continue;
    ctx.fillStyle = css(tk['--plot-bg'], 0.6);
    ctx.fillRect(Math.round(xAt(r, t)) - 1, r.y, 3, r.h);
  }
  drawCursors(ctx, r, tk);
  drawPlayhead(ctx, r, tk);
  drawHover(ctx, r, i, [], tk);
  drawSpecReadout(ctx, r, i, ch, reply, lo, hi, tk);
  showSpecInfo(i, ch, reply, s?.span ?? SPAN_DB, h.failed);
  return gutterFor(ctx, axis, r.h, style.mono);
}

/** The frequency and amplitude under the pointer, beside it, with a line across at that frequency. */
function drawSpecReadout(ctx: CanvasRenderingContext2D, r: Rect, i: number, ch: number | undefined, s: Spectrogram | null, lo: number, hi: number, tk: Record<string, string>): void {
  const over = lastPointer && !drag ? paneAt(lastPointer) : null;
  if (!over || over.i !== i || state.hoverT == null || !s?.cols || ch == null) return;
  const y = lastPointer!.clientY - center.getBoundingClientRect().top;
  if (y < r.y || y > r.y + r.h) return;
  const hz = hi - ((y - r.y) / r.h) * (hi - lo);
  const a = ampAt(s, state.hoverT, hz);
  const unit = chUnit(ch);
  const text = `${hzText(hz, (hi - lo) / r.h)}${a == null ? '' : ` · ${+a.toPrecision(3)}${unit ? ` ${unit}` : ''}`}`;
  ctx.save();
  ctx.strokeStyle = css(tk['--fg-muted'], 0.5);
  ctx.beginPath();
  ctx.moveTo(r.x, Math.round(y) + 0.5);
  ctx.lineTo(r.x + r.w, Math.round(y) + 0.5);
  ctx.stroke();
  ctx.font = `11px ${tk['--font-data']}`;
  const w = Math.ceil(ctx.measureText(text).width) + 10;
  // above and right of the pointer, on the other side where there is no room
  const x = over.x + 10 + w > r.x + r.w ? over.x - 10 - w : over.x + 10;
  const ty = y - 22 < r.y ? y + 6 : y - 22;
  ctx.fillStyle = css(tk['--plot-bg'], 0.85);
  ctx.fillRect(x, ty, w, 16);
  ctx.fillStyle = tk['--fg'];
  ctx.textAlign = 'left';
  ctx.textBaseline = 'middle';
  ctx.fillText(text, x + 5, ty + 8.5);
  ctx.restore();
}

/** What the line under a spectrogram says (SpectrogramInfo.svelte): written only when it changes. */
function showSpecInfo(i: number, ch: number | undefined, s: Spectrogram | null, db: number, failed: boolean): void {
  const scale = s?.cols ? scaleOf(s, db) : null;
  const info: SpecInfo =
    ch == null
      ? { state: 'empty' }
      : !s
        ? { state: failed ? 'failed' : 'asking' }
        : !s.cols
          ? { state: 'short' }
          : { state: shows(s) ? 'shown' : s.absent ? 'absent' : s.uneven > 0 ? 'uneven' : 'none', uneven: s.uneven, window: s.window, secs: s.window / s.rate, step: s.rate / s.window, top: s.rate / 2, read: s.read, scale, peak: s.peak && { hz: s.peak.hz, amp: s.peak.amp, at: readoutTime(s.peak.t, Number(state.t1 - state.t0)), t: String(s.peak.t) } };
  if (JSON.stringify(info) !== JSON.stringify(ui.specs[i])) ui.specs[i] = info;
}

/** Where each pane's plot was when it was last drawn (tests: the canvases are over the panes, not in them). */
const drawnTop: number[] = [];
/** Each pane's axes as last drawn. */
const paneY: Record<AxisKey, YAxis>[] = [];

type DrawnTrace = { y: Float32Array; yMin: number; yMax: number };

/** An axis's range in drawn units (log10 for a log axis): its fixed range, or its traces' with some room. */
function axisRange(ax: AxisSettings, ts: DrawnTrace[]): { min: number; max: number } {
  const t = (v: number) => (ax.log ? Math.log10(v) : v);
  if (ax.range === 'fixed' && ax.min != null && ax.max != null && ax.max > ax.min && (!ax.log || ax.min > 0)) return { min: t(ax.min), max: t(ax.max) };
  let lo = Infinity;
  let hi = -Infinity;
  for (const tr of ts) {
    if (Number.isFinite(tr.yMin)) lo = Math.min(lo, tr.yMin);
    if (Number.isFinite(tr.yMax)) hi = Math.max(hi, tr.yMax);
  }
  if (ax.range === 'robust') [lo, hi] = robust(ts) ?? [lo, hi];
  if (!(hi >= lo)) return ax.log ? { min: 0, max: 1 } : { min: -1, max: 1 };
  const zero = ax.range === 'zero' && !ax.log;
  if (zero) [lo, hi] = [Math.min(0, lo), Math.max(0, hi)];
  const pad = (hi - lo) * 0.06 || Math.abs(hi) * 0.06 || (ax.log ? 0.1 : 1);
  return { min: zero && lo === 0 ? 0 : lo - pad, max: zero && hi === 0 ? 0 : hi + pad };
}

/** The 0.1st and 99.9th percentiles of what the traces hold (null when there are too few points). */
function robust(ts: DrawnTrace[]): [number, number] | null {
  const n = ts.reduce((a, t) => a + t.y.length, 0);
  // a sample of at most 100k points is plenty for the percentiles
  const stride = Math.max(1, Math.floor(n / 100_000));
  const vals: number[] = [];
  for (const t of ts) for (let k = 0; k < t.y.length; k += stride) if (Number.isFinite(t.y[k])) vals.push(t.y[k]);
  if (vals.length < 20) return null;
  const sorted = Float64Array.from(vals).sort();
  return [sorted[Math.floor((sorted.length - 1) * 0.001)], sorted[Math.ceil((sorted.length - 1) * 0.999)]];
}

/** Ignore outliers: what's beyond the axis's range is clipped, marked with a small triangle at the edge. */
/** How many events each pane drew last (tests read it). */
const evDrawn: number[] = [];

/** Events on a chart, quietly: a range is a wash fading from a thin bar at the top to nothing; an instant a fading hairline
 *  under a small notch. No labels: the pointer readout and the Events panel name them. */
function drawEvents(ctx: CanvasRenderingContext2D, r: Rect, list: TlmEvent[], _tk: Record<string, string>): number {
  const span = Number(state.t1 - state.t0);
  if (!list.length || span <= 0) return 0;
  let drawn = 0;
  const px = (t: bigint) => r.x + (Number(t - state.t0) / span) * r.w;
  ctx.save();
  ctx.beginPath();
  ctx.rect(r.x, r.y, r.w, r.h);
  ctx.clip();
  for (const e of list) {
    const [a, d] = [BigInt(e.start), BigInt(e.duration)];
    if (a + d < state.t0 || a > state.t1) continue;
    drawn++;
    const color = catColor(e.category);
    if (d > 0n) {
      const [x0, x1] = [px(a), Math.max(px(a + d), px(a) + 2)];
      const g = ctx.createLinearGradient(0, r.y, 0, r.y + r.h * 0.9);
      g.addColorStop(0, css(color, 0.26));
      g.addColorStop(1, css(color, 0));
      ctx.fillStyle = g;
      ctx.fillRect(x0, r.y, x1 - x0, r.h * 0.9);
      ctx.fillStyle = css(color, 0.9);
      ctx.fillRect(x0, r.y, x1 - x0, 2);
    } else {
      const x = Math.round(px(a)) + 0.5;
      const g = ctx.createLinearGradient(0, r.y, 0, r.y + r.h * 0.9);
      g.addColorStop(0, css(color, 0.6));
      g.addColorStop(1, css(color, 0));
      ctx.fillStyle = g;
      ctx.fillRect(x - 0.5, r.y, 1, r.h * 0.9);
      ctx.fillStyle = css(color, 0.95);
      ctx.beginPath();
      ctx.moveTo(x - 4, r.y);
      ctx.lineTo(x + 4, r.y);
      ctx.lineTo(x, r.y + 6);
      ctx.fill();
    }
  }
  ctx.restore();
  return drawn;
}

/** A channel's limits on its axis, under the traces: shading beyond each (yellow past warn, red past alarm) and a dashed line at each. */
function drawLimits(ctx: CanvasRenderingContext2D, r: Rect, lim: Limits, ax: YAxis | undefined, tk: Record<string, string>): void {
  if (!ax || ax.log || !hasLimits(lim) || !(ax.max > ax.min)) return;
  const Y = (v: number) => r.y + r.h * (1 - (v - ax.min) / (ax.max - ax.min));
  const clampY = (v: number) => Math.max(r.y, Math.min(r.y + r.h, Y(v)));
  const band = (a: number, b: number, col: string) => {
    const ya = clampY(a);
    const yb = clampY(b);
    if (Math.abs(yb - ya) < 0.5) return;
    ctx.fillStyle = css(col, col === tk['--warn'] ? 0.1 : 0.12);
    ctx.fillRect(r.x, Math.min(ya, yb), r.w, Math.abs(yb - ya));
  };
  const span = ax.max - ax.min;
  const top = ax.max + span * 10;
  const bot = ax.min - span * 10;
  if (lim.wh != null) band(lim.wh, lim.ah ?? top, tk['--warn']);
  if (lim.ah != null) band(lim.ah, top, tk['--danger']);
  if (lim.wl != null) band(lim.wl, lim.al ?? bot, tk['--warn']);
  if (lim.al != null) band(lim.al, bot, tk['--danger']);
  ctx.save();
  ctx.lineWidth = 1;
  ctx.setLineDash([5, 4]);
  for (const [k, col] of [['wl', '--warn'], ['wh', '--warn'], ['al', '--danger'], ['ah', '--danger']] as const) {
    const v = lim[k];
    if (v == null || v < ax.min || v > ax.max) continue;
    ctx.strokeStyle = css(tk[col], 0.85);
    ctx.beginPath();
    const y = Math.round(Y(v)) + 0.5;
    ctx.moveTo(r.x, y);
    ctx.lineTo(r.x + r.w, y);
    ctx.stroke();
  }
  ctx.restore();
}

function drawClipped(ctx: CanvasRenderingContext2D, r: Rect, layer: Layer, chans: number[], ax: YAxis, tk: Record<string, string>): void {
  const span = Number(state.t1 - state.t0);
  const origin = Number(layer.originNs - state.t0);
  ctx.fillStyle = css(tk['--warn'], 0.9);
  let lastX = -Infinity;
  for (const ch of chans) {
    const t = layer.traces.get(ch);
    if (!t) continue;
    for (let k = 0; k < t.y.length; k++) {
      const v = t.y[k];
      if (!(v > ax.max || v < ax.min)) continue;
      const x = r.x + ((origin + t.x[k] * layer.xScaleNs) / span) * r.w;
      if (x < r.x || x > r.x + r.w || x - lastX < 5) continue;
      lastX = x;
      const up = v > ax.max;
      const y = up ? r.y + 1 : r.y + r.h - 1;
      ctx.beginPath();
      ctx.moveTo(x - 3.5, up ? y + 6 : y - 6);
      ctx.lineTo(x + 3.5, up ? y + 6 : y - 6);
      ctx.lineTo(x, y);
      ctx.fill();
    }
  }
}

/** A chart of one channel marks each sample once they are more than this many pixels apart (raw samples only). */
const MARKER_PX = 6;
/** How many markers each pane drew last (for the tests). */
const markers: number[] = [];

/** Each sample as a small ring, as the prototype's, when a one-channel chart is zoomed in that far. */
function drawMarkers(ctx: CanvasRenderingContext2D, r: Rect, layer: Layer, ch: number, ax: YAxis | undefined, tk: Record<string, string>): number {
  const t = layer.traces.get(ch);
  if (!t?.raw || !ax || !(ax.max > ax.min)) return 0;
  const span = Number(state.t1 - state.t0);
  const origin = Number(layer.originNs - state.t0);
  const xs: number[] = [];
  const ys: number[] = [];
  for (let k = 0; k < t.x.length; k++) {
    const x = r.x + ((origin + t.x[k] * layer.xScaleNs) / span) * r.w;
    if (x < r.x - 3 || x > r.x + r.w + 3 || !Number.isFinite(t.y[k])) continue;
    xs.push(x);
    ys.push(r.y + r.h - ((t.y[k] - ax.min) / (ax.max - ax.min)) * r.h);
  }
  if (!xs.length || r.w / xs.length <= MARKER_PX) return 0;
  ctx.lineWidth = 1.5;
  ctx.strokeStyle = colorOf(ch);
  ctx.fillStyle = tk['--plot-bg'];
  for (let k = 0; k < xs.length; k++) {
    ctx.beginPath();
    ctx.arc(xs[k], ys[k], 2.5, 0, 2 * Math.PI);
    ctx.fill();
    ctx.stroke();
  }
  ctx.lineWidth = 1;
  return xs.length;
}

/** A coarse view replaced sooner than this isn't labelled. */
const COARSE_LABEL_AFTER_MS = 300;

/** Moves the hatching's start a step toward what the panes have drawn (their replies' built-until), each frame. */
function glideHatch(): void {
  if (!state.building) {
    state.hatchFrom = null;
    return;
  }
  const drawn = state.layers.map((l) => l?.builtUntil).filter((t): t is bigint => t != null);
  const target = drawn.length ? drawn.reduce((a, b) => (b < a ? b : a)) : null;
  if (target == null) return;
  const from = state.hatchFrom ?? target;
  if (from >= target) {
    state.hatchFrom = target;
    return;
  }
  const step = (target - from) / 5n;
  state.hatchFrom = step > 0n ? from + step : target;
  scheduleDraw();
}

/** The table pane whose rows the charts' band shows: one band, from one table: the selected table pane's, else the one
 *  last scrolled (owner, Dec 3: two tables drew two unlabelled bands). */
function bandOwner(): number | null {
  if (ui.bands[stack.sel]) return stack.sel;
  if (ui.bandLast != null && ui.bands[ui.bandLast]) return ui.bandLast;
  const first = Object.keys(ui.bands)[0];
  return first == null ? null : Number(first);
}

/** A table filter's matches (a light shade and a tick along the top) and the rows Apply to charts leaves out (a veil
 * and hatching along the bottom). */
function drawMarks(ctx: CanvasRenderingContext2D, r: Rect, tk: Record<string, string>): void {
  const m = ui.marks;
  const own = bandOwner();
  const bands = own != null ? [ui.bands[own]] : [];
  if (!m && !bands.length) return;
  const span = Number(state.t1 - state.t0);
  if (span <= 0) return;
  const px = (t: bigint) => r.x + (Number(t - state.t0) / span) * r.w;
  // a run under two pixels wide still shows
  const wide = (a: bigint, b: bigint): [number, number] => {
    const [x0, x1] = [px(a), px(b)];
    return x1 - x0 < 2 ? [(x0 + x1) / 2 - 1, (x0 + x1) / 2 + 1] : [x0, x1];
  };
  ctx.save();
  ctx.beginPath();
  ctx.rect(r.x, r.y, r.w, r.h);
  ctx.clip();
  // the rows a table shows: a band with an edge line each side
  for (const [a, b] of bands) {
    if (b < state.t0 || a > state.t1) continue;
    const [x0, x1] = wide(a, b);
    ctx.fillStyle = css(tk['--accent'], 0.12);
    ctx.fillRect(x0, r.y, x1 - x0, r.h);
    ctx.fillStyle = css(tk['--accent'], 0.6);
    ctx.fillRect(x0, r.y, 1, r.h);
    ctx.fillRect(x1 - 1, r.y, 1, r.h);
  }
  if (!m) {
    ctx.restore();
    return;
  }
  for (const [a, b] of m.hits) {
    if (b < state.t0 || a > state.t1) continue;
    const [x0, x1] = wide(a, b);
    ctx.fillStyle = css(tk['--fg'], 0.07);
    ctx.fillRect(x0, r.y, x1 - x0, r.h);
    ctx.fillStyle = css(tk['--fg'], 0.6);
    ctx.fillRect(x0, r.y, x1 - x0, 3);
  }
  if (m.excluded.length) {
    if (!hatch) {
      const pc = document.createElement('canvas');
      pc.width = pc.height = 8;
      const g = pc.getContext('2d')!;
      g.strokeStyle = 'rgba(128,128,128,.7)';
      g.lineWidth = 1.5;
      g.beginPath();
      g.moveTo(0, 8);
      g.lineTo(8, 0);
      g.stroke();
      hatch = ctx.createPattern(pc, 'repeat');
    }
    for (const [a, b] of m.excluded) {
      if (b < state.t0 || a > state.t1) continue;
      const [x0, x1] = wide(a, b);
      ctx.fillStyle = css(tk['--fg-muted'], 0.06);
      ctx.fillRect(x0, r.y, x1 - x0, r.h);
      if (hatch) {
        ctx.fillStyle = hatch;
        ctx.fillRect(x0, r.y + r.h - 7, x1 - x0, 7);
      }
    }
  }
  ctx.restore();
}
let hatch: CanvasPattern | null = null;

/** Hatches the part of the view not summarized yet. */
function drawBuilding(ctx: CanvasRenderingContext2D, r: Rect, label: boolean, t0 = state.t0, t1 = state.t1): void {
  const b = state.building;
  if (!b) return;
  const until = state.hatchFrom ?? b.until ?? t0;
  if (until >= t1) return;
  const x0 = Math.max(r.x, r.x + (Number(until - t0) / Number(t1 - t0)) * r.w);
  const tk = tokens();
  ctx.save();
  ctx.beginPath();
  ctx.rect(x0, r.y, r.x + r.w - x0, r.h);
  ctx.clip();
  ctx.strokeStyle = css(tk['--fg-muted'], 0.14);
  for (let x = x0 - r.h; x < r.x + r.w; x += 8) {
    ctx.beginPath();
    ctx.moveTo(x, r.y + r.h);
    ctx.lineTo(x + r.h, r.y);
    ctx.stroke();
  }
  if (label && r.x + r.w - x0 > 120) {
    ctx.fillStyle = tk['--fg-muted'];
    ctx.font = `12px ${getComputedStyle(document.body).fontFamily}`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(`Reading ${Math.floor((100 * b.done) / Math.max(1, b.total))}%`, (x0 + r.x + r.w) / 2, r.y + r.h / 2);
  }
  ctx.restore();
}

function drawCursors(ctx: CanvasRenderingContext2D, r: Rect, tk: Record<string, string>): void {
  ctx.save();
  ctx.font = `500 11px ${tk['--font-data']}`;
  for (const [name, t] of [
    ['A', state.A],
    ['B', state.B],
  ] as const) {
    if (t == null || t < state.t0 || t > state.t1) continue;
    const x = Math.round(xAt(r, t)) + 0.5;
    ctx.strokeStyle = tk['--cursor'];
    ctx.setLineDash([4, 4]);
    ctx.beginPath();
    ctx.moveTo(x, r.y);
    ctx.lineTo(x, r.y + r.h);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = tk['--cursor'];
    ctx.fillRect(x - 7, r.y, 14, 15);
    ctx.fillStyle = tk['--plot-bg'];
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(name, x, r.y + 7.5);
  }
  ctx.restore();
}

/** The pointer's time across the pane, and a dot on each channel's nearest real sample. */
function drawHover(ctx: CanvasRenderingContext2D, r: Rect, i: number, chans: number[], tk: Record<string, string>): void {
  if (state.hoverT == null || state.hoverT < state.t0 || state.hoverT > state.t1) return;
  const x = Math.round(xAt(r, state.hoverT)) + 0.5;
  ctx.strokeStyle = css(tk['--fg-muted'], 0.5);
  ctx.beginPath();
  ctx.moveTo(x, r.y);
  ctx.lineTo(x, r.y + r.h);
  ctx.stroke();
  for (const ch of chans) {
    const s = state.hover.get(ch);
    if (!s || s.v == null || s.t < state.t0 || s.t > state.t1) continue;
    const px = xAt(r, s.t);
    const y = paneY[i]?.[axisKey(i, ch)];
    const v = y?.log ? Math.log10(s.v) : s.v;
    if (!y || !Number.isFinite(v)) continue;
    const py = r.y + r.h - ((v - y.min) / (y.max - y.min)) * r.h;
    if (py < r.y || py > r.y + r.h) continue;
    ctx.fillStyle = tk['--plot-bg'];
    ctx.strokeStyle = colorOf(ch);
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(px, py, 3.5, 0, 2 * Math.PI);
    ctx.fill();
    ctx.stroke();
    ctx.lineWidth = 1;
  }
}

/** What the overview drew last, per channel: columns with values, and those whose band has a height (for the tests). */
const ovDrawn: { ch: number; cols: number; band: number }[] = [];

/** The overview as the prototype draws it: per pixel column each channel's min/max band, filled, with its middle as
 *  a solid line on top (a smooth channel's band is a hairline, so the line keeps it visible); each channel scaled to
 *  its own range. */
function drawOverviewBands(ctx: CanvasRenderingContext2D, r: Rect, ov: Layer, t0: bigint, span: number): void {
  const n = ov.traces.size;
  ovDrawn.length = 0;
  const origin = Number(ov.originNs - t0);
  const cols = Math.max(1, Math.round(r.w));
  ctx.save();
  ctx.beginPath();
  ctx.rect(r.x, r.y, r.w, r.h);
  ctx.clip();
  for (const [ch, t] of ov.traces) {
    if (!(t.yMax >= t.yMin)) continue;
    // each column's lowest and highest value (NaN: nothing there)
    const lo = new Float64Array(cols).fill(NaN);
    const hi = new Float64Array(cols).fill(NaN);
    for (let k = 0; k < t.x.length; k++) {
      const v = t.y[k];
      if (!Number.isFinite(v)) continue;
      const c = Math.floor(((origin + t.x[k] * ov.xScaleNs) / span) * cols);
      if (c < 0 || c >= cols) continue;
      if (!(lo[c] <= v)) lo[c] = v;
      if (!(hi[c] >= v)) hi[c] = v;
    }
    const range = t.yMax - t.yMin || 1;
    const Y = (v: number) => r.y + r.h * (0.94 - (0.88 * (v - t.yMin)) / range);
    ovDrawn.push({ ch, cols: lo.filter((v) => !Number.isNaN(v)).length, band: lo.filter((v, c) => hi[c] > v).length });
    const X = (c: number) => r.x + ((c + 0.5) / cols) * r.w;
    const color = colorOf(ch);
    // the band: one closed shape per run of columns with values
    ctx.fillStyle = css(color, n > 1 ? 0.32 : 0.45);
    ctx.beginPath();
    for (let c = 0; c < cols; ) {
      if (Number.isNaN(lo[c])) {
        c++;
        continue;
      }
      const start = c;
      ctx.moveTo(X(c), Y(hi[c]));
      while (c + 1 < cols && !Number.isNaN(lo[c + 1])) ctx.lineTo(X(++c), Y(hi[c]));
      for (let k = c; k >= start; k--) ctx.lineTo(X(k), Y(lo[k]));
      ctx.closePath();
      c++;
    }
    ctx.fill();
    // the middle
    ctx.strokeStyle = css(color, n > 1 ? 0.85 : 0.95);
    ctx.lineWidth = 1.25;
    ctx.lineJoin = 'round';
    ctx.beginPath();
    let pen = false;
    for (let c = 0; c < cols; c++) {
      if (Number.isNaN(lo[c])) {
        pen = false;
        continue;
      }
      const [x, y] = [X(c), Y((lo[c] + hi[c]) / 2)];
      if (pen) ctx.lineTo(x, y);
      else ctx.moveTo(x, y);
      pen = true;
    }
    ctx.stroke();
  }
  ctx.restore();
  ctx.lineWidth = 1;
}

/** The one channel the overview draws (design: the full timeline for one channel, following the selected pane or
 *  pinned; owner, Dec 2): the one it is pinned to, else the selected pane's first. */
function ovChans(): number[] {
  const n = state.file?.info.channels.length ?? 0;
  const pin = settings.overviewCh;
  return pin != null && pin < n ? [pin] : (panes()[stack.sel] ?? []).slice(0, 1);
}

function drawOverview(ctx: CanvasRenderingContext2D, tk: Record<string, string>): void {
  const f = state.file;
  const r = ovRect();
  if (!f || !r) return;
  const [t0, t1] = [f.first, f.last + 1n];
  const span = Number(t1 - t0);
  const ov = state.ov;
  if (ov && span > 0) drawOverviewBands(ctx, r, ov, t0, span);
  // a Whole-file filter's matches over the file: a tick along the top for each
  for (const [a, b] of ui.marks?.overview ?? []) {
    const x0 = r.x + (Number(a - t0) / span) * r.w;
    const x1 = Math.max(x0 + 2, r.x + (Number(b - t0) / span) * r.w);
    ctx.fillStyle = css(tk['--fg'], 0.6);
    ctx.fillRect(x0, r.y, x1 - x0, 3);
  }
  // a tick along the bottom for each event, in its category's colour
  for (const e of marked()) {
    const [a, d] = [BigInt(e.start), BigInt(e.duration)];
    const x0 = r.x + (Number(a - t0) / span) * r.w;
    const x1 = Math.max(x0 + 2, r.x + (Number(a + d - t0) / span) * r.w);
    ctx.fillStyle = css(catColor(e.category), 0.9);
    ctx.fillRect(x0, r.y + r.h - 4, x1 - x0, 4);
  }
  drawBuilding(ctx, r, false, t0, t1);
  drawPlayhead(ctx, r, tk, t0, t1);
  // the window on the current view
  const xa = Math.max(r.x, r.x + (Number(state.t0 - t0) / span) * r.w);
  const xb = Math.min(r.x + r.w, r.x + (Number(state.t1 - t0) / span) * r.w);
  ctx.fillStyle = css(tk['--plot-bg'], 0.55);
  ctx.fillRect(r.x, r.y, Math.max(0, xa - r.x), r.h);
  ctx.fillRect(xb, r.y, Math.max(0, r.x + r.w - xb), r.h);
  ctx.strokeStyle = tk['--accent'];
  ctx.strokeRect(Math.round(xa) + 0.5, r.y + 0.5, Math.max(2, Math.round(xb - xa) - 1), r.h - 1);
  if (state.ovBox) {
    ctx.fillStyle = css(tk['--accent'], 0.25);
    ctx.fillRect(Math.min(state.ovBox.x0, state.ovBox.x1), r.y, Math.abs(state.ovBox.x1 - state.ovBox.x0), r.h);
  }
  for (const t of [state.A, state.B]) {
    if (t == null) continue;
    const x = Math.round(r.x + (Number(t - t0) / span) * r.w) + 0.5;
    ctx.strokeStyle = tk['--cursor'];
    ctx.beginPath();
    ctx.moveTo(x, r.y);
    ctx.lineTo(x, r.y + r.h);
    ctx.stroke();
  }
}

function scheduleDraw(): void {
  if (state.drawScheduled) return;
  state.drawScheduled = true;
  requestAnimationFrame(draw);
}

// ---------- panes, chips and the channel list ----------

function esc(s: string): string {
  return s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!);
}

/** What changes with the panes: the channel list, the overview's title, the plots. */
function renderPanes(): void {
  renderChannels();
  renderOverviewHead();
  scheduleDraw();
}

function renderChannels(): void {
}

function renderOverviewHead(): void {
  const slot = settings.overviewTop ? $('ovTop') : $('ovBottom');
  $('ovTop').replaceChildren();
  $('ovBottom').replaceChildren();
  // a live tab has no overview: the live strip's scrubber spans the session
  if (!state.file || live.on) return;
  const wrap = document.createElement('div');
  wrap.className = 'overview';
  const f = state.file;
  const chs = f.info.channels;
  const pin = settings.overviewCh != null && settings.overviewCh < chs.length ? settings.overviewCh : null;
  const first = panes()[stack.sel]?.[0];
  const follows = first != null && first < chs.length ? ` · ${esc(chs[first].name)}` : '';
  const rangeTxt = `${timeLabel(f.first, Number(f.last - f.first) / 4)} – ${timeLabel(f.last, Number(f.last - f.first) / 4)}`;
  wrap.innerHTML =
    `<div class="ovhead"><span>Overview of</span><select class="sel ovsel" data-ovch aria-label="What the overview shows"><option value=""${pin == null ? ' selected' : ''}>${esc(paneTitle(stack.sel))}${follows}</option>` +
    chs.map((c, k) => `<option value="${k}"${pin === k ? ' selected' : ''}>${esc(c.name)}</option>`).join('') +
    `</select><span class="spacer"></span><span class="num ovrange" data-ovrange>${esc(rangeTxt)}</span><button class="ovsw" role="switch" aria-checked="${settings.overviewTop}" data-ovtop><span class="knob"></span>Show on top</button></div><div class="ovplot"></div>`;
  slot.append(wrap);
}

/** The time widgets and tiles read at: under the pointer, the playhead, cursor A, or the end of the view. */
function setValuesAt(): void {
  const f = state.file;
  // widgets follow the playhead while it plays, else the pointer first (owner's 1.0.0 pass, 7.5)
  const at = f ? ((playing() ? playNs() : null) ?? state.hoverT ?? (play.open ? playNs() : null) ?? state.A ?? (state.t1 > f.last ? f.last : state.t1)) : null;
  const s = at == null ? null : at.toString();
  if (ui.readAt !== s) ui.readAt = s;
  const h = state.hoverT == null ? null : state.hoverT.toString();
  if (ui.hover !== h) ui.hover = h;
}

function updateChips(): void {
  setValuesAt();
  const values: Record<number, string> = {};
  const levels: Record<number, string> = {};
  state.hover.forEach((s, ch) => {
    // a readout keeps three significant digits beyond the channel's decimals, as Measure does (owner, Dec 3)
    values[ch] = fmtMeasure(state.file?.id ?? null, ch, s.v);
    levels[ch] = chLevel(ch, s.v);
  });
  if (JSON.stringify(values) !== JSON.stringify(stack.values)) stack.values = values;
  if (JSON.stringify(levels) !== JSON.stringify(stack.levels)) stack.levels = levels;
  const hit = state.hoverT != null ? eventAt(state.hoverT) : null;
  showEventTip(hit);
  // over another file's channel that sits off its own clock, the readout gives both: `file 2 … (own clock …)`
  let own = '';
  const ms = state.file?.members;
  if (ms && ms.length > 1 && state.hoverT != null) {
    for (const ch of state.hover.keys()) {
      const m = ms.find((m) => ch >= m.first && ch < m.first + m.count);
      if (!m || m === ms[0] || !m.knots.length) continue;
      const o = mapAt(m.knots, state.hoverT, true);
      if (o !== state.hoverT) own = ` · ${m.name || shortOf(m.path)} own clock ${readoutTime(o, Number(state.t1 - state.t0))}`;
      break;
    }
  }
  ui.pointer = state.hoverT != null ? `pointer ${readoutTime(state.hoverT, Number(state.t1 - state.t0))}${own}${hit ? ` · ${hit.name}` : ''}` : '';
}

/** The tab's panes, kept as the layout of `key`: channel numbers, the automatic colours they have (assigned as channels
 *  are added, so in another order than a reopened file's), and the names of those that aren't the file's own (a
 *  derived channel's, another file's), whose numbers are only good while the same recipes and files are there. */
function keepLayout(key: string, f: OpenFile): void {
  const first = f.members?.[0] ?? { count: f.info.channels.length, derived: f.derived };
  const own = first.count - first.derived.length;
  const names: Record<number, string> = {};
  for (const p of stack.panes) for (const ch of [...p.channels, ...(p.hideCols ?? []), ...(p.x != null ? [p.x] : [])]) if (ch >= own && f.info.channels[ch]) names[ch] = f.info.channels[ch].name;
  settings.layouts[key] = copyPanes(stack.panes).map((p) => (p.channels.length ? { ...p, colors: paneColors(p, stack.colors) } : p));
  if (Object.keys(names).length) settings.layoutNames[key] = names;
  else delete settings.layoutNames[key];
}

/** The panes `key` was left with, over a tab whose channels are `names` (derived ones and every file's); null when there
 *  are none to remember or they plot a file that isn't in the tab. A derived channel that is gone leaves its pane. */
function keptPanes(key: string, names: string[]): Pane[] | null {
  const saved = settings.layouts[key];
  if (settings.fileOpen !== 'remember' || !saved?.every((p) => p.channels)) return null;
  const was = settings.layoutNames[key] ?? {};
  const to = (ch: number): number | undefined => {
    const k = was[ch] != null ? names.indexOf(was[ch]) : ch;
    return k >= 0 && k < names.length ? k : undefined;
  };
  if (saved.some((p) => p.channels.some((ch) => to(ch) == null && (was[ch] == null || /·\d+$/.test(was[ch]))))) return null;
  const panes = JSON.parse(JSON.stringify(saved)) as Pane[];
  panes.forEach((p) => remapPane(p, to));
  return panes;
}

function saveLayout(): void {
  // a workspace tab's edits are its unsaved changes, not the file's layout; files opening together have no panes yet,
  // which mustn't replace the first file's own layout
  if (!state.file || frontTab()?.ws || ui.assembling) return;
  keepLayout(layoutKey(state.file.info.path, state.file.info.part), state.file);
  keepLiveLayout(live.health?.files, false);
  saveSettings();
}

/** A live tab's panes kept as its recording's own layout, so Start page › Live recordings reopens it with the same
 *  charts (owner's 8.7, Dec 14: it opened as a new file, with starter charts). One source's tab only: a tab of several
 *  opens them together, with that spread. */
function keepLiveLayout(files: string[] | undefined, save = true): void {
  const f = state.file;
  if (!f || !frontTab()?.live || f.members || !files?.length) return;
  for (const p of files) keepLayout(layoutKey(p), f);
  if (save) saveSettings();
}

/** After an edit of the panes, once they are on the page (their plots are measured). */
async function layoutChanged(): Promise<void> {
  saveLayout();
  markDirty();
  await tick();
  renderPanes();
  overviewChanged();
  if (state.A != null && state.B != null) void refreshMeasure();
  else schedulePaneStats();
  void requestResting();
}

function selectPane(i: number): void {
  if (i === stack.sel) return;
  stack.sel = i;
  renderChannels();
  renderOverviewHead();
  overviewChanged();
}

/** The height of a file's opening table: twice a table pane's usual height (owner, Dec 1); its grip still resizes it. */
const OPENING_TABLE_H = 2 * 246;

/** The panes a file opens with, by the starter chosen in Settings (`path` and `chans` for its groups and units; `time`,
 *  the file's time column, which starter charts leave out). */
function startPanes(chans: { name: string; unit?: string | null; category?: string | null }[], kind: StarterPanes, path = '', time?: string): Pane[] {
  const all = chans.map((_, i) => i);
  if (kind === 'none') return [];
  if (kind === 'table') return [{ channels: all, mode: 'table', tableH: OPENING_TABLE_H }];
  if (kind === 'values') return [{ channels: all, mode: 'values' }];
  const ps = starterCharts(chans, path, time);
  return kind === 'starterboth' ? ps.map((p) => ({ ...p, mode: 'both' as const })) : ps;
}

/** Starter charts stay light (design, the primary file; owner, Dec 2): one pane per group for its first three groups
 *  (Explorer's categories, in the file's order by each group's first channel), up to two channels of one unit each (the
 *  unit of the group's first channel); a file whose channels share no prefix gets a pane for each of its first three
 *  channels. At most six channels are charted, so a file of hundreds of channels opens as fast as its table. The time
 *  column, a channel too since rc.6, is left out (it would chart time against time), unless it is all there is. */
function starterCharts(chans: { name: string; unit?: string | null; category?: string | null }[], path: string, time?: string): Pane[] {
  const all = groupChannels(path, chans);
  const rest = all.map((g) => ({ ...g, chs: g.chs.filter((ch) => chans[ch].name !== time) })).filter((g) => g.chs.length);
  const groups = rest.length ? rest : all;
  if (groups.length === 1 && groups[0].name === 'other') return groups[0].chs.slice(0, 3).map((ch) => ({ channels: [ch] }));
  return groups
    .sort((a, b) => a.chs[0] - b.chs[0])
    .slice(0, 3)
    .map((g) => {
      const unit = chans[g.chs[0]].unit ?? '';
      return { channels: g.chs.filter((ch) => (chans[ch].unit ?? '') === unit).slice(0, 2) };
    });
}

/** The name of a file's time column, when its time is one. */
const timeName = (i: { time: { kind: string; name?: string } }): string | undefined => (i.time.kind === 'column' ? i.time.name : undefined);

/** A file's panes: those it was left with (when remembering and it has some that fit), else a starter of its own channels
 *  (`all`: the file's channels, the last `derived` being derived ones, which a starter leaves out). */
function panesFor(path: string, all: { name: string; unit?: string | null; category?: string | null }[], derived: number, time?: string): Pane[] {
  const kept = keptPanes(path, all.map((c) => c.name));
  if (kept) return kept;
  const chans = all.slice(0, all.length - derived);
  const names = chans.map((c) => c.name);
  // an import profile's own starter layout comes before Settings' choice (D-derive-01)
  const ws = profileOf[path]?.layout ? settings.workspaces.find((w) => w.name === profileOf[path]!.layout) : undefined;
  if (ws) return fromWorkspace(ws, names).panes;
  // and the panes it chose (D-ui-57)
  const chosen = profileOf[path]?.panes;
  if (chosen) return startPanes(chans, chosen as StarterPanes, path, time);
  return startPanes(chans, settings.fileOpen === 'remember' ? settings.fileOpenNew : settings.fileOpen, path, time);
}

/** Open together's and a live tab's spread: a pane per channel up to four, else the first eight channels two to a pane (a
 *  wide file never puts hundreds of channels in a pane). */
function defaultPanes(count: number): Pane[] {
  if (count <= 4) return Array.from({ length: count }, (_, i) => ({ channels: [i] }));
  const n = Math.min(count, 8);
  const per = Math.ceil(n / 4);
  return Array.from({ length: Math.ceil(n / per) }, (_, p) => ({
    channels: Array.from({ length: Math.min(per, n - p * per) }, (_, k) => p * per + k),
  }));
}

// ---------- Measure ----------

let measureSeq = 0;
// ---------- the Stats pane (D-ui-89) and stat tiles (D-ui-90): exact stats from the core's stats query, as Measure ----------

let paneStatsSeq = 0;
/** A moment after the view, the cursors or the panes change. */
/** Runs `fn` once the calls stop for `quiet` ms, and at least every `most` ms while they keep coming: playback moves the
 *  view every frame, and a plain wait for quiet never ran (owner's 1.0.0 pass: Stats "in view" froze while playing). */
function settled(fn: () => void, quiet: number, most = 250): () => void {
  let timer = 0;
  let since = 0;
  return () => {
    const now = performance.now();
    if (!timer) since = now;
    else if (now - since >= most) return;
    clearTimeout(timer);
    timer = window.setTimeout(() => ((timer = 0), fn()), Math.min(quiet, Math.max(0, most - (now - since))));
  };
}
const paneStatsSoon = settled(() => void refreshPaneStats(), 120);
function schedulePaneStats(): void {
  paneStatsSoon();
}

/** The span a statistic is taken over (A–B needs both cursors), end exclusive. */
function overSpan(over: StatOver, f: OpenFile): [bigint, bigint] | null {
  if (over === 'file') return [f.first, f.last + 1n];
  if (over === 'view') return [state.t0, state.t1];
  if (state.A == null || state.B == null) return null;
  const [a, b] = state.A <= state.B ? [state.A, state.B] : [state.B, state.A];
  return [a, b + 1n];
}

/** The `file:channel`s whose whole-file range has been asked for. */
const decAsked = new Set<string>();
/** Learns the decimals of the channels in the panes from the whole file's range, once per channel: the same file shows
 * the same decimals whatever view is drawn first (owner's macOS pass, Dec 21). Asked again while the file is still being
 * read (no exact stats until it is). */
async function wholeFileDecimals(f: OpenFile): Promise<void> {
  const chs = [...new Set(stack.panes.flatMap((p) => p.channels))].filter((ch) => !decimalsKnown(f.id, ch) && !decAsked.has(`${f.id}:${ch}`));
  if (!chs.length) return;
  for (const ch of chs) decAsked.add(`${f.id}:${ch}`);
  const rev = revOf(f.id);
  const st = await invoke<ChannelStats[] | null>('stats', { file: f.id, tab: tabs.active, channels: chs, span: { t0: f.first.toString(), t1: (f.last + 1n).toString() } }).catch(() => null);
  // the values changed meanwhile: they are asked for again
  if (rev !== revOf(f.id)) return;
  if (!st) {
    for (const ch of chs) decAsked.delete(`${f.id}:${ch}`);
    return;
  }
  let changed = false;
  for (const s of st) if (s.min != null && s.max != null && learnDecimals(f.id, s.channel, s.min, s.max, true)) changed = true;
  scheduleDraw();
  // what was written before the answer came is written again: the Cursors panel read 22.38 and a Values tile 22.378 for
  // the same sample (1.0.0's pass)
  if (!changed || state.file !== f) return;
  updateChips();
  void requestResting();
  void refreshMeasure();
}

async function refreshPaneStats(): Promise<void> {
  const f = state.file;
  const seq = ++paneStatsSeq;
  if (!f) {
    stack.stats = {};
    return;
  }
  void wholeFileDecimals(f);
  // what the panes ask for: each span's channels, and the channels whose tiles show a value at A or B
  const want: Partial<Record<StatOver, Set<number>>> = {};
  const at = new Set<number>();
  for (const p of stack.panes) {
    if (p.mode === 'stats') for (const ch of p.channels) (want[p.over ?? 'view'] ??= new Set()).add(ch);
    if (p.mode !== 'values' && p.mode !== 'cv' && p.mode !== 'gauges') continue;
    for (const [k, cfg] of Object.entries(p.tileStat ?? {})) {
      const ch = Number(k);
      if (!p.channels.includes(ch)) continue;
      if (cfg.show === 'atA' || cfg.show === 'atB' || cfg.show === 'delta') at.add(ch);
      else (want[cfg.over ?? 'view'] ??= new Set()).add(ch);
    }
  }
  const spanNs = Number(state.t1 - state.t0);
  const fm = (ch: number, v: number | null | undefined) => (v == null ? '–' : fmtMeasure(f.id, ch, v));
  const where = (t: string | null) => (t == null ? '' : readoutTime(BigInt(t), spanNs));
  const one = async (over: StatOver, chs: number[]) => {
    const sp = overSpan(over, f);
    if (!sp) return [over, { span: 'Place cursors A and B', rows: {} }] as const;
    const [t0, t1] = sp;
    const withMissing = chs.filter((ch) => f.missing.some((m) => m.channel === ch));
    const [st, mi] = await Promise.all([
      invoke<ChannelStats[] | null>('stats', { file: f.id, tab: tabs.active, channels: chs, span: { t0: t0.toString(), t1: t1.toString() } }).catch(() => null),
      withMissing.length ? invoke<MissingInfo[]>('missing_between', { file: f.id, channels: withMissing, t0: t0.toString(), t1: (t1 - 1n).toString() }).catch(() => [] as MissingInfo[]) : Promise.resolve([] as MissingInfo[]),
    ]);
    const rows: Record<number, StatRow> = {};
    for (const s of st ?? []) {
      const missing = mi.find((m) => m.channel === s.channel)?.count ?? 0;
      rows[s.channel] = {
        count: s.count.toLocaleString('en-US'),
        min: fm(s.channel, s.min),
        max: fm(s.channel, s.max),
        mean: fm(s.channel, s.mean),
        std: fm(s.channel, s.std),
        missing: missing.toLocaleString('en-US'),
        n: { count: s.count, missing, ...(s.min != null ? { min: s.min } : {}), ...(s.max != null ? { max: s.max } : {}), ...(s.mean != null ? { mean: s.mean } : {}), ...(s.std != null ? { std: s.std } : {}) },
        minT: s.minT,
        maxT: s.maxT,
        minAt: where(s.minT),
        maxAt: where(s.maxT),
      };
    }
    const words = { file: 'Whole file', view: 'In view', ab: 'A–B' }[over];
    return [over, { span: `${words} · ${duration(Number(t1 - t0))}${st == null ? ' · reading…' : ''}`, rows }] as const;
  };
  const values = (t: bigint | null) => (t != null && at.size ? invoke<Nearest[]>('values_at', { file: f.id, tab: tabs.active, channels: [...at], t: t.toString() }).catch(() => [] as Nearest[]) : Promise.resolve([] as Nearest[]));
  const [got, va, vb] = await Promise.all([Promise.all((Object.entries(want) as [StatOver, Set<number>][]).map(([o, chs]) => one(o, [...chs]))), values(state.A), values(state.B)]);
  if (seq !== paneStatsSeq) return;
  stack.stats = Object.fromEntries(got);
  const A: Record<number, string> = {};
  const B: Record<number, string> = {};
  const delta: Record<number, string> = {};
  const n: Record<string, number> = {};
  for (const ch of at) {
    const a = va.find((x) => x.channel === ch)?.value ?? null;
    const b = vb.find((x) => x.channel === ch)?.value ?? null;
    A[ch] = fm(ch, a);
    B[ch] = fm(ch, b);
    delta[ch] = a != null && b != null ? fm(ch, b - a) : '–';
    if (a != null) n[`atA:${ch}`] = a;
    if (b != null) n[`atB:${ch}`] = b;
    if (a != null && b != null) n[`delta:${ch}`] = b - a;
  }
  stack.statsAt = { A, B, delta, n };
}

/** Cursor A at a time the core gave (a statistic's min or max). */
function cursorAAt(t: string): void {
  placeCursor('A', BigInt(t));
}

/** The channel the Stats panel is about, and which Measure panels are open (kept across redraws). */
let measureCh: number | null = null;
/** With no cursors, Measure's stats follow the view: refresh a moment after it stops moving. */
const measureSoon = settled(() => void refreshMeasure(), 150);
function scheduleMeasure(): void {
  if (!measureOpen()) return;
  measureSoon();
}

async function refreshMeasure(): Promise<void> {
  const f = state.file;
  const seq = ++measureSeq;
  schedulePaneStats();
  scheduleSessionSave();
  ui.anyCursor = state.A != null || state.B != null;
  ui.cursors = state.A != null && state.B != null;
  play.canLoop = ui.cursors;
  if (!ui.cursors) play.loop = false;
  if (!f) {
    fillMeasure(`<p class="mnote">Open a recording to measure it.</p>`, '');
    return;
  }
  const chans = plotted();
  if (measureCh == null || !chans.includes(measureCh)) measureCh = chans[0] ?? null;
  const both = ui.cursors;
  const [a, b] = both ? (state.A! <= state.B! ? [state.A!, state.B!] : [state.B!, state.A!]) : [state.t0, state.t1 - 1n];
  const at = (t: bigint | null) => (t != null && chans.length ? invoke<Nearest[]>('values_at', { file: f.id, tab: tabs.active, channels: chans, t: t.toString() }) : Promise.resolve([] as Nearest[]));
  const t0 = performance.now();
  const [va, vb, st, mi] = await Promise.all([
    at(state.A),
    at(state.B),
    measureCh != null ? invoke<ChannelStats[] | null>('stats', { file: f.id, tab: tabs.active, channels: [measureCh], span: { t0: a.toString(), t1: (b + 1n).toString() } }) : Promise.resolve(null),
    measureCh != null && f.missing.some((m) => m.channel === measureCh) ? invoke<MissingInfo[]>('missing_between', { file: f.id, channels: [measureCh], t0: a.toString(), t1: b.toString() }) : Promise.resolve([] as MissingInfo[]),
  ]);
  const ms = performance.now() - t0;
  if (seq !== measureSeq) return;
  const span = Number(state.t1 - state.t0);
  const dt = state.A != null && state.B != null ? Number(state.B - state.A) : null;
  const val = (list: Nearest[], ch: number) => list.find((n) => n.channel === ch)?.value ?? null;
  // a labelled channel's value is text from the file: escaped, since these panels are HTML strings (R6)
  const fv = (ch: number, v: number | null | undefined) => esc(fmtMeasure(f.id, ch, v));
  // Δ and the stats keep three significant digits beyond the channel's decimals (a std dev at the 6th decimal read 0.000)
  const fm = (ch: number, v: number | null | undefined) => esc(fmtMeasure(f.id, ch, v));
  const tile = (k: string, v: string, hi = false) => `<div class="mt${hi ? ' hi' : ''}"><span class="k">${k}</span><span class="v num">${v}</span></div>`;
  const rowsHtml = chans.length
    ? chans
        .map((ch) => {
          const [ya, yb] = [val(va, ch), val(vb, ch)];
          const info = f.info.channels[ch];
          const full = esc(info.name + (info.unit ? ` (${info.unit})` : ''));
          return `<tr data-mrow="${ch}"><td data-tip="${full}" data-tip-keep><span class="sw8" style="background:${esc(colorOf(ch))}"></span>${esc(info.name)}</td><td>${fv(ch, ya)}</td><td>${fv(ch, yb)}</td><td>${ya != null && yb != null ? fm(ch, yb - ya) : '—'}</td></tr>`;
        })
        .join('')
    : `<tr><td colspan="4" class="mnote">Plot a channel to read values here.</td></tr>`;
  const c = measureCh != null ? f.info.channels[measureCh] : null;
  const s = st?.[0];
  const u = c?.unit ? ` ${esc(c.unit)}` : '';
  const sd = s?.std ?? null;
  const rms = s?.mean != null && sd != null ? Math.sqrt(s.mean * s.mean + sd * sd) : null;
  const building = Math.floor((100 * (state.building?.done ?? 0)) / Math.max(1, state.building?.total ?? 1));
  const stat = (k: string, v: string) => `<div class="mrow"><span class="k">${k}</span><span class="v num">${v}</span></div>`;
  const statsBody =
    c == null
      ? `<p class="mnote">Plot a channel to see its stats.</p>`
      : st == null
        ? `<p class="mnote">Reading ${esc(nameOf(f.info.path))}… exact stats once it's read (${building}%).</p>`
        : stat('Samples', s ? s.count.toLocaleString() : '—') +
          stat('Min', s?.min != null ? fm(measureCh!, s.min) + u : '—') +
          stat('Max', s?.max != null ? fm(measureCh!, s.max) + u : '—') +
          stat('Mean', s?.mean != null ? fm(measureCh!, s.mean) : '—') +
          stat('RMS', rms != null ? fm(measureCh!, rms) : '—') +
          stat('Std dev', sd != null ? fm(measureCh!, sd) : '—') +
          (mi[0] ? stat('Missing', mi[0].count.toLocaleString()) + stat('Missing for', duration(mi[0].ns)) : '') +
          stat('Computed in', `${ms.toFixed(ms < 10 ? 1 : 0)} ms`);
  const pick = `<select class="sel" data-mch aria-label="Channel for the stats">${chans.map((ch) => `<option value="${ch}"${ch === measureCh ? ' selected' : ''}>${esc(f.info.channels[ch].name)}</option>`).join('')}</select>`;
  ui.statsTitle = `Stats · ${both ? 'between cursors' : 'visible range'}`;
  fillMeasure(
    (state.A == null && state.B == null ? `<p class="mnote howto">Place cursors A and B: press C, then click a chart twice, or press A and B with the pointer over a chart.</p>` : '') +
      `<div class="mtiles">${tile('A', state.A != null ? readoutTime(state.A, span) : '—')}${tile('B', state.B != null ? readoutTime(state.B, span) : '—')}${tile('Δt', dt != null ? duration(dt) : '—', true)}${tile('1 / Δt', dt ? frequency(1e9 / Math.abs(dt)) : '—')}</div>` +
      measureTable(rowsHtml),
    (chans.length ? `<div class="mpick">${pick}</div>` : '') + statsBody,
  );
}

/** Measure's Cursors table: its columns at the widths dragged to (Settings keeps them; none dragged, they fit the panel),
 * each with a grip on its right edge, and its rows scrolling under a fixed header in a box whose bottom grip sets its
 * height, so the stats below stay in view with many channels (owner, Dec 3). */
function measureTable(rows: string): string {
  const w = settings.measureCols.length === 4 ? settings.measureCols : null;
  const cols = w ? `<colgroup>${w.map((px) => `<col style="width:${px}px">`).join('')}</colgroup>` : '';
  const grip = (k: number) => `<span class="mcolgrip" data-mcol="${k}" role="separator" aria-orientation="vertical" aria-label="Column width" data-tip="Drag to set this column's width; double-click to fit the columns again"></span>`;
  const head = ['Channel', 'A', 'B', 'Δ'].map((h, k) => `<th>${h}${grip(k)}</th>`).join('');
  const h = settings.measureRowsH ? ` style="max-height:${settings.measureRowsH}px"` : '';
  return (
    `<div class="mtwrap" data-mtwrap${h}><table class="mtab${w ? ' fixed' : ''}">${cols}<thead><tr>${head}</tr></thead><tbody>${rows}</tbody></table></div>` +
    `<div class="mhgrip" data-mhgrip role="separator" aria-orientation="horizontal" aria-label="Height of the channel rows" data-tip="Drag to set how tall the channel rows are; double-click for the default"></div>`
  );
}

/** Measure's panels' bodies, in whichever sidebar they sit (absent while their sidebar is closed). The rows keep their
 * scroll as the cursors move (the body is drawn again each time). */
function fillMeasure(cur: string, stats: string): void {
  const [c, s] = [document.getElementById('mpCur'), document.getElementById('mpStats')];
  if (c) {
    const top = c.querySelector<HTMLElement>('[data-mtwrap]')?.scrollTop ?? 0;
    c.innerHTML = cur;
    const wrap = c.querySelector<HTMLElement>('[data-mtwrap]');
    if (wrap) wrap.scrollTop = top;
  }
  if (s) s.innerHTML = stats;
}

// Measure's table: drag a column's right edge to set its width, the bottom grip to set how tall the rows are; a
// double-click puts either back. Widths and height are settings, so the table comes back as it was.
document.addEventListener('pointerdown', (e) => {
  const t = e.target as HTMLElement;
  const col = t.closest<HTMLElement>('#mpCur [data-mcol]');
  const hg = t.closest<HTMLElement>('#mpCur [data-mhgrip]');
  if (!col && !hg) return;
  e.preventDefault();
  const x0 = e.clientX, y0 = e.clientY;
  const table = document.querySelector<HTMLTableElement>('#mpCur .mtab');
  const wrap = document.querySelector<HTMLElement>('#mpCur [data-mtwrap]');
  if (!table || !wrap) return;
  const k = col ? Number(col.dataset.mcol) : -1;
  const widths = [...table.querySelectorAll('thead th')].map((th) => Math.round(th.getBoundingClientRect().width));
  const h0 = wrap.getBoundingClientRect().height;
  // the drag sizes the table on the page; the setting is written once, on release
  if (col && !table.querySelector('colgroup')) {
    table.insertAdjacentHTML('afterbegin', `<colgroup>${widths.map((px) => `<col style="width:${px}px">`).join('')}</colgroup>`);
    table.classList.add('fixed');
  }
  const w = [...widths];
  let h = h0;
  const move = (ev: PointerEvent) => {
    if (col) {
      w[k] = Math.max(32, Math.round(widths[k] + ev.clientX - x0));
      (table.querySelectorAll<HTMLElement>('col')[k] as HTMLElement).style.width = `${w[k]}px`;
    } else {
      h = Math.max(48, Math.round(h0 + ev.clientY - y0));
      wrap.style.maxHeight = `${h}px`;
    }
  };
  const up = () => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', up);
    if (col) setSetting('measureCols', w);
    else setSetting('measureRowsH', h);
  };
  addEventListener('pointermove', move);
  addEventListener('pointerup', up);
});
document.addEventListener('dblclick', (e) => {
  const t = e.target as HTMLElement;
  if (t.closest('#mpCur [data-mcol]')) setSetting('measureCols', []);
  else if (t.closest('#mpCur [data-mhgrip]')) setSetting('measureRowsH', 0);
  else return;
  void refreshMeasure();
});
/** Measure shows somewhere: one of its panels is open in a sidebar that's shown. */
const measureOpen = () => [...document.querySelectorAll<HTMLElement>('#mpCur, #mpStats')].some((e) => !e.hidden && !!e.offsetParent);

let resizeScheduled = false;
/** The left gutter for every pane (see `PAD`), and the CSS that lines up with it (the overview, Add pane). */
function setGutter(px: number): void {
  if (px === PAD.left) return;
  PAD.left = px;
  document.documentElement.style.setProperty('--gutter', `${px}px`);
  scheduleResize();
}

function scheduleResize(): void {
  if (resizeScheduled) return;
  resizeScheduled = true;
  requestAnimationFrame(() => {
    resizeScheduled = false;
    scheduleDraw();
    overviewChanged();
  });
}

// ---------- opening ----------

// ---------- tabs: one per open file, and workspace tabs on them ----------

/** A tab's state while another tab is in front (the one in front lives in `state` and `stack`). */
interface TabData {
  file: NonNullable<typeof state.file>;
  building: typeof state.building;
  panes: Pane[];
  sel: number;
  /** Its automatic colours (`stack.colors`); none yet in a tab not shown so far. */
  colors?: Record<number, number>;
  t0: bigint;
  t1: bigint;
  A: bigint | null;
  B: bigint | null;
  history: [bigint, bigint][];
  future: [bigint, bigint][];
  exactMs: number;
  /** Its transport when it was left (restored paused), or null in Analyze. */
  play: null | { t: number; speed: number; win: number; follow: boolean; loop: boolean };
  /** A live tab: whether it followed now, its window, and its source's last health. */
  live: null | { following: boolean; win: number; health: Health | null };
  /** The Events panel's filters for this tab: categories hidden, and whether charts follow them (S5.2-16). */
  evFilter?: { hidden: string[]; follow: boolean; files?: string[] };
}
const tabData = new Map<number, TabData>();
let nextTab = 1;
const copyPanes = (ps: Pane[]): Pane[] => ps.map((p) => ({ ...p, channels: [...p.channels] }));
const nameOf = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** Keeps the tab in front's state, to come back to. */
function stashTab(): void {
  const f = state.file;
  if (tabs.active < 0 || !f) return;
  tabData.set(tabs.active, {
    file: f,
    building: state.building,
    panes: copyPanes(stack.panes),
    sel: stack.sel,
    colors: { ...stack.colors },
    t0: state.t0,
    t1: state.t1,
    A: state.A,
    B: state.B,
    history: state.history,
    future: state.future,
    exactMs: state.exactMs,
    play: play.open ? { t: play.t, speed: play.speed, win: play.win, follow: play.follow, loop: play.loop } : null,
    live: live.on ? { following: live.following, win: live.win, health: live.health } : null,
    evFilter: { hidden: [...events.hidden], follow: events.follow, files: [...events.hiddenFiles] },
  });
}

function freeLayers(): void {
  state.layers.forEach((l) => l?.traces.forEach((t) => renderer.free(t.gl)));
  state.ov?.traces.forEach((t) => renderer.free(t.gl));
  Object.assign(state, { layers: [], ov: null, ovStale: true, coarseSince: [], hatchFrom: null, hoverT: null });
  state.hover.clear();
  stack.values = {};
}

/** Brings tab `key` to the front, as it was left. */
async function showTab(key: number): Promise<void> {
  const rt = tabs.list.find((t) => t.key === key);
  if (rt?.report) return showReport(rt);
  if (rt?.stats) return showFileStats(rt);
  const d = tabData.get(key);
  if (!d || (key === tabs.active && state.file)) return;
  stashTab();
  ui.report = null;
  ui.fileStats = false;
  tabs.active = key;
  freeLayers();
  setGutter(GUTTER_MIN);
  Object.assign(state, {
    file: d.file,
    building: d.building,
    A: d.A,
    B: d.B,
    history: d.history,
    future: d.future,
    exactMs: d.exactMs,
  });
  stack.panes = copyPanes(d.panes);
  stack.sel = d.sel;
  stack.colors = { ...d.colors };
  // the Events panel's filters are the tab's own; a tab that has none yet starts with every category shown and Settings' follow choice
  events.hidden = d.evFilter ? [...d.evFilter.hidden] : [];
  events.hiddenFiles = [...(d.evFilter?.files ?? [])];
  events.follow = d.evFilter?.follow ?? settings.evChartsFollow;
  normalize();
  closePlay();
  Object.assign(live, { on: !!d.live, following: d.live?.following ?? true, win: d.live?.win ?? 30, sources: false, health: d.live?.health ?? null, trigger: null, trace: '', stopped: false, name: '' });
  ui.file = nameOf(d.file.info.path);
  ui.path = d.file.info.path;
  ui.time = fileTime(d.file.info.time.kind === 'index', d.file.first);
  ui.measureDismissed = false;
  ui.channels = chanRows(d.file);
  publishSlots(d.file);
  void loadEvents();
  void offerRenames();
  scheduleChecks(0);
  $('empty').hidden = true;
  saveSession();
  await tick();
  renderPanes();
  liveDriving = true;
  setView(d.t0, d.t1);
  liveDriving = false;
  if (live.on && live.following) liveActions.jump();
  if (live.on) void pollLive();
  if (d.play) {
    const end = Number(d.file.last - d.file.first) / 1e9;
    Object.assign(play, { ...d.play, open: true, running: false, end, canLoop: d.A != null && d.B != null });
  }
  void refreshMeasure();
}

/** The data rate shown on an imported file: a fixed rate, or the mean rate of a time column (≈). Other formats: none. */
function rateText(file: OpenFile): string | undefined {
  const i = file.info;
  if (i.format.toLowerCase() !== 'csv') return undefined;
  if (i.time.kind === 'rate') return fmtRate(i.time.hz);
  if (i.time.kind === 'index' || i.samples < 2 || file.last <= file.first) return i.time.kind === 'index' ? 'samples' : undefined;
  return '≈' + fmtRate(((i.samples - 1) * 1e9) / Number(file.last - file.first));
}

/** A file's name for a tab: `flight.bin · gps` for one of its packet types. */
const tabName = (path: string, part?: string | null) => (part ? `${nameOf(path)} · ${part}` : nameOf(path));
/** What a file's saved pane layout is kept under: its path, and the packet type if it has them. */
const layoutKey = (path: string, part?: string | null) => (part ? `${path}\u0000${part}` : path);

/** Opens `path` in a tab of its own (or brings its tab to the front); a packet file's types share one tab (S4.3-08). */
/** Opens in flight, by file and part: a second request for the same file (a double click, two drops) joins the first. */
const opening = new Map<string, { done: Promise<void>; job: OpenJob }>();
/** A file being opened: `off` says that it isn't wanted any more (a session's file, with another folder opened since); `unplace`
 *  takes its placeholder off the tabs. */
type OpenJob = { off?: () => boolean; unplace?: () => void };

function openPath(path: string, part?: string, off?: () => boolean): Promise<void> {
  const open = tabs.list.find((t) => t.path === path && !t.ws && (part == null || t.part === part));
  if (open) return showTab(open.key);
  const id = `${path}\u0000${part ?? ''}`;
  const going = opening.get(id);
  if (going && !going.job.off?.()) return going.done;
  const job: OpenJob = { off };
  const done = openPathNow(path, part, job).finally(() => opening.get(id)?.job === job && opening.delete(id));
  opening.set(id, { done, job });
  return done;
}

/** A file opening straight into a shared view's tab: its tab has the view's name from the start. */
let openingAs: { path: string; name: string } | null = null;

async function openPathNow(path: string, part?: string, job: OpenJob = {}): Promise<void> {
  // a file a workspace tab shows is open already: its file tab shares it
  const shown = tabs.list.find((t) => t.path === path && !t.live && (t.part ?? null) === (part ?? null));
  const again = shown ? fileOf(shown.key) : null;
  // a placeholder where its tab will be, once opening takes a moment (a quick one would flash)
  const label = openingAs?.path === path && part == null ? openingAs.name : tabName(path, part);
  const placeholder = again ? 0 : setTimeout(() => ui.opening.push(label), 150);
  let placed = true;
  const unplace = () => {
    if (!placed) return;
    placed = false;
    clearTimeout(placeholder);
    const k = ui.opening.indexOf(label);
    if (k >= 0) ui.opening.splice(k, 1);
  };
  job.unplace = unplace;
  try {
    const key = nextTab++;
    let file: OpenFile;
    let building: TabData['building'];
    /** What to tell the person about how the file was read (time that goes backwards), once the tab is up. */
    let notes: string[] = [];
    if (again && shown) {
      file = again;
      building = shown.key === tabs.active ? state.building : (tabData.get(shown.key)?.building ?? null);
    } else {
      const progress = new Channel<Progress>();
      // progress is the file's, for every tab on it; any that comes before the reply waits for its id
      let id: number | null = null;
      let early: Progress | null = null;
      progress.onmessage = (p) => (id == null ? (early = p) : onProgress(id, p));
      await syncExprEnv();
      const o = await invoke<Opened>('open', { path, part: part ?? null, recipes: settings.fileRecipes[path] ?? [], exclude: settings.fileRecipesOff[path] ?? [], adjust: adjustList(), progress });
      if (job.off?.()) return (unplace(), void invoke('close', { file: o.id }));
      id = o.id;
      if (o.profile) profileOf[path] = o.profile;
      else delete profileOf[path];
      if (early) onProgress(id, early);
      if (!o.range) {
        void invoke('close', { file: o.id });
        throw new Error('it has no samples');
      }
      file = { id: o.id, info: o.info, first: BigInt(o.range[0]), last: BigInt(o.range[1]), derived: o.derived ?? [], missing: o.missing ?? [], adjustKey: JSON.stringify(adjustList()), eventChannels: o.event_channels ?? [] };
      for (const k of o.skipped ?? []) if (!readsOtherFiles(k.name)) note(`Recipe ${k.name} doesn't apply to ${nameOf(path)}: ${k.why}`);
      notes = (o.info.notes ?? []).map((n) => `${nameOf(path)}: ${n}`);
      building = o.status.state === 'built' ? null : { done: 0, total: o.info.samples, until: null };
      // progress that came before a reply still building (a small file is read by then) is where the build stands; a reply
      // that says built is the last word (browser-only mode says "0 of n" before reading a file whole, and nothing after)
      const came = early as Progress | null; // set by the channel's handler, which TypeScript doesn't follow
      if (came && !came.error && o.status.state !== 'built') building = buildingOf(came);
    }
    tabData.set(key, {
      file,
      building,
      // opening together: no panes until every file is in (openTogether lays them out)
      panes: ui.assembling ? [] : panesFor(layoutKey(file.info.path, file.info.part), file.info.channels, file.derived.length, timeName(file.info)),
      sel: 0,
      t0: file.first,
      t1: file.last + 1n,
      A: null,
      B: null,
      history: [],
      future: [],
      exactMs: Infinity,
      play: null,
      live: null,
    });
    unplace();
    tabs.list.push({ key, path: file.info.path, name: label === tabName(path, part) ? tabName(file.info.path, file.info.part) : label, ...(file.info.part ? { part: file.info.part } : {}), rate: rateText(file) });
    ui.start = false;
    const recent = [file.info.path, ...settings.recent.filter((r) => r !== file.info.path)].slice(0, 8);
    setSetting('recent', recent);
    setSetting('recentInfo', Object.fromEntries([...recent.map((r) => [r, r === file.info.path ? { channels: file.info.channels.length, seconds: Number(file.last - file.first) / 1e9 } : settings.recentInfo[r]] as const).filter(([, v]) => v)]));
    ui.note = '';
    ui.undo = null;
    await showTab(key);
    if (notes.length && !job.off?.()) note(notes.join(' '));
  } catch (e) {
    unplace();
    if (job.off?.()) return;
    // a file with several packet types opens them in one tab, a slot each on the file's clock (design; S4.3-08)
    if (part == null) {
      const parts = await invoke<string[]>('packet_parts', { path }).catch(() => [] as string[]);
      if (job.off?.()) return;
      if (parts.length > 1) return void (await openPacketTypes(path, parts, job));
    }
    // a binary file nothing claims: the descriptor form, not an error; a format the app reads (a MAT file that failed
    // with its import settings) says why instead (owner, rc.7 14.17)
    const form = !READ_FORMATS.test(path) && (await invoke<boolean>('needs_descriptor', { path }).catch(() => false));
    if (job.off?.()) return;
    if (form) return void dscOpenForm(path);
    note(`Couldn't open ${tabName(path, part)}: ${e}`);
  }
}

/** Files the app reads by their format: never offered the descriptor form when they fail to open. */
const READ_FORMATS = /\.(csv|tsv|txt|tlm|parquet|h5|hdf5|hdf|he5|mat)$/i;

// ---------- Live: a tab whose file grows, its view following now ----------

let liveDriving = false;
/** When the source was last asked how far it has recorded. */
let livePolledAt = 0;
let liveRaf = 0;

const isReplay = (endpoint: string) => endpoint.startsWith('replay://');
const baseName = (p: string) => p.replace(/\?.*$/, '').split(/[\\/]/).pop() || p;

/** Connects a live source and opens it in a tab of its own, following now (from a live tab, it joins that session). */
/** A tab for a live source (its id and span as the core has them), not yet in front. */
function addLiveTab(id: number, info: RecordingInfo, range: [string, string], name: string, endpoint: string): number {
  const key = nextTab++;
  const file: OpenFile = { id, info, first: BigInt(range[0]), last: BigInt(range[1]), derived: [], missing: [], adjustKey: '' };
  tabData.set(key, {
    file,
    building: null,
    // a live stream following now reads as charts: a pane per channel up to four, else eight channels two to a pane, unless
    // Settings' choice is values or nothing (one table is for a file's first look)
    panes: ['values', 'none'].includes(settings.fileOpenNew) ? startPanes(info.channels, settings.fileOpenNew, endpoint) : defaultPanes(info.channels.length).map((p) => (settings.fileOpenNew === 'starterboth' ? { ...p, mode: 'both' as const } : p)),
    sel: 0,
    t0: file.last - 30_000_000_000n,
    t1: file.last + 1n,
    A: null,
    B: null,
    history: [],
    future: [],
    exactMs: 0,
    play: null,
    live: { following: true, win: 30, health: null },
  });
  tabs.list.push({ key, path: endpoint, name, live: true });
  return key;
}

/** Shows a live source another window has open (the core holds it once; this window follows it too). */
async function adoptLive(src: { id: number; name: string; endpoint: string }): Promise<void> {
  const st = await invoke<LiveState>('live_state', { file: src.id });
  if (!st.range) return;
  const key = addLiveTab(src.id, st.info, st.range, src.name, src.endpoint);
  await showTab(key);
  void pollLive();
}

async function openLive(a: ConnectArgs, save: boolean, form: ConnectForm): Promise<void> {
  live.connecting = true;
  live.error = '';
  // the core tries for about 3 s before it gives up: at the first try that fails it says so
  const stop = await listen<{ endpoint: string }>('live-waiting', (e) => {
    if (e.payload.endpoint === a.endpoint) live.waiting = `Nothing is listening at ${a.endpoint.replace(/^\w+:\/\//, '')} yet. Still trying…`;
  });
  try {
    const target = live.addTo != null ? fileOf(live.addTo) : null;
    const addTo = target ? liveId(target) : null;
    const o = await invoke<Opened & { name?: string; siblings?: (Opened & { name: string })[] }>('live_connect', {
      args: { endpoint: a.endpoint, descriptor: a.descriptor || null, name: a.name || null, record: a.record, dir: a.recordTo || settings.recordTo || null, addTo, reconnect: !!a.reconnect, ext: a.ext || null, plugin: a.plugin || null },
    });
    // a source still connecting (Reconnect on, nothing listening yet) opens with no sample: its span starts now and
    // grows from its first one (owner, Dec 3: connect first, power the rig second)
    const now = String(BigInt(Date.now()) * 1_000_000n);
    o.range ??= [now, now];
    // a packet stream's other packet types, from the same connection: a live tab each (owner, Nov 16; D-ingest-11)
    const end = o.range[1];
    const siblingTabs = () => (o.siblings ?? []).map((s) => addLiveTab(s.id, s.info, s.range ?? [end, end], s.name, a.endpoint));
    // a source added to a live tab joins it as the next slot, on the session's clock
    if (target && target === state.file) {
      const have = membersOf(target);
      have[0].name ||= tabs.list.find((t) => t.key === tabs.active)?.name;
      const m: Member = { id: o.id, path: o.info.path, name: a.name || baseName(a.endpoint), info: o.info, first: 0, count: o.info.channels.length, knots: [], derived: [], missing: [], align: { ...freshAlign(), method: 'clock' }, own: [BigInt(o.range[0]), BigInt(o.range[1])] };
      await groupApply(target, [...have, m]);
      siblingTabs();
      live.connect = false;
      setSetting('liveForm', form);
      void pollLive();
      return;
    }
    // a packet stream's tab names its packet type
    const name = (o.siblings?.length ? o.name : '') || a.name || baseName(a.endpoint);
    const key = addLiveTab(o.id, o.info, o.range, name, a.endpoint);
    siblingTabs();
    live.connect = false;
    if (save) setSetting('savedConnections', [...settings.savedConnections, { ...form, id: 's' + Date.now().toString(36) }]);
    setSetting('liveForm', form);
    await showTab(key);
    void pollLive();
  } catch (e) {
    live.error = `Couldn't connect: ${e}`;
  } finally {
    stop();
    live.waiting = '';
    live.connecting = false;
  }
}

interface LiveState {
  range: [string, string] | null;
  samples: number;
  info: RecordingInfo;
  health: Health;
  session: string;
  name: string;
  recording: boolean;
  stopped: boolean;
  trigger: TriggerStatus;
}

/** Crossings whose window the view has been set to, by file: a new one freezes the view on its window once the
 *  recording reaches its post time. */
const trigHandled = new Map<number, string | null>();
let trigCount = 0;
let lastLiveChecks = 0;
/** Files whose checks ran once more after their source ended. */
const liveChecked = new Set<number>();
let traceAt = 0;

/** A live tab's first source: the id the live commands (state, pause, stop, trigger) take. */
const liveId = (f: OpenFile) => f.members?.[0].id ?? f.id;

/** Clock resets seen per live file: each new one says so once (owner, Dec 1); how many notes that made (tests). */
const clockResets = new Map<number, number>();
let clockNotes = 0;

/** Asks the source in front how far it has recorded (the view follows that). */
async function pollLive(): Promise<void> {
  const f = state.file;
  if (!live.on || !f) return;
  try {
    const st = await invoke<LiveState>('live_state', { file: liveId(f) });
    if (state.file !== f) return;
    // no sample yet: only the source's state (Reconnecting) until the first comes
    if (!st.range) {
      live.health = st.health;
      return;
    }
    let info = st.info;
    let range = st.range;
    // a tab of several sources: the channels and span are the group's
    if (f.members) {
      const g = await invoke<GroupOpened>('group_state', { group: f.id });
      if (state.file !== f || !g.range) return;
      info = g.info;
      range = g.range;
      g.slots.forEach((s, i) => {
        const m = f.members![i];
        if (m) [m.first, m.count] = [s.first, s.count];
      });
    }
    if (info.channels.length !== f.info.channels.length) {
      f.info = info;
      ui.channels = chanRows(f);
    }
    f.info = info;
    f.first = BigInt(range[0]);
    f.last = BigInt(range[1]);
    livePolledAt = performance.now();
    live.recorded = Number(f.last - f.first) / 1e9;
    live.health = st.health;
    if (st.health.files.some((p) => !settings.layouts[p])) keepLiveLayout(st.health.files);
    // the device's clock went back: following jumps to its new time (the core's next part), said once per jump
    const resets = st.health.clock_resets ?? 0;
    if (resets > (clockResets.get(f.id) ?? 0)) {
      note("The device's clock went back");
      clockNotes++;
    }
    clockResets.set(f.id, resets);
    live.session = st.session;
    live.name = st.name;
    // Explorer names the source as the session does, not by its file
    if (st.name && ui.file !== st.name) ui.file = st.name;
    const lt = tabs.list.find((t) => t.key === tabs.active);
    if (lt?.live && st.name && lt.name !== st.name) lt.name = st.name;
    live.recording = st.recording;
    live.stopped = st.stopped;
    live.replay = isReplay(st.health.endpoint);
    live.trigger = st.trigger;
    handleTrigger(f, st.trigger);
    if (!live.following) live.back = Math.max(0, Number(f.last - state.t1) / 1e9);
    if (live.following && !liveRaf) liveRaf = requestAnimationFrame(followLive);
    // rules and checks run again every couple of seconds on what has been recorded, and once more when it ends
    const now = performance.now();
    const last = st.health.ended && !liveChecked.has(f.id);
    if ((now - lastLiveChecks > LIVE_CHECKS_MS || last) && !checks.running) {
      lastLiveChecks = now;
      if (last) liveChecked.add(f.id);
      scheduleChecks(0);
    }
    void liveTrace(f);
  } catch {
    /* the tab closed meanwhile */
  }
}
// every 100 ms, and every frame or so while following: the view reaches only as far as the last poll saw, so the
// poll's period is part of the time from a sample's arrival to its draw (D-live-10, under 50 ms; measured at 115 ms
// with 100 ms polls on Nov 30)
const LIVE_POLL_FOLLOWING_MS = 16;
let polling = false;
async function pollTick(): Promise<void> {
  if (!polling) {
    polling = true;
    try {
      await pollLive();
    } finally {
      polling = false;
    }
  }
  setTimeout(() => void pollTick(), live.on && live.following ? LIVE_POLL_FOLLOWING_MS : 100);
}
void pollTick();

/** How often a live file's checks and rules run again. */
const LIVE_CHECKS_MS = 2000;

/** A trigger fired: its event joins the list, and once the recording reaches its post time the view holds the window
 *  around it (Follow goes back to live). */
function handleTrigger(f: NonNullable<typeof state.file>, T: TriggerStatus): void {
  if (!trigHandled.has(f.id)) trigHandled.set(f.id, T.last);
  if (T.count !== trigCount) {
    trigCount = T.count;
    void loadEvents();
  }
  if (!T.last || T.last === trigHandled.get(f.id) || !T.spec) return;
  const at = BigInt(T.last);
  const post = BigInt(Math.round(T.spec.post * 1e9));
  if (f.last < at + post && !live.health?.ended) return;
  trigHandled.set(f.id, T.last);
  live.following = false;
  liveDriving = true;
  setView(at - BigInt(Math.round(T.spec.pre * 1e9)), at + post + 1n);
  liveDriving = false;
  live.back = Math.max(0, Number(f.last - state.t1) / 1e9);
}

/** The session drawn small behind the strip's scrubber: the first plotted channel, reduced to about 300 columns. */
async function liveTrace(f: NonNullable<typeof state.file>): Promise<void> {
  if (performance.now() - traceAt < 1500 || f.last <= f.first) return;
  traceAt = performance.now();
  try {
    const ch = stack.panes[0]?.channels[0] ?? 0;
    const batch = decodeBatch(await invoke<ArrayBuffer>('view', { file: f.id, tab: tabs.active, generation: 0, precision: 'coarse', entries: [entry(OVERVIEW, [ch], f.first, f.last + 1n, 300)] }));
    const t = batch.entries.get(OVERVIEW)?.traces[0];
    if (!t || state.file !== f || !t.x.length) return;
    const x0 = t.x[0];
    const dx = t.x[t.x.length - 1] - x0 || 1;
    const dy = t.yMax - t.yMin || 1;
    let d = '';
    for (let i = 0; i < t.x.length; i++) d += `${i ? 'L' : 'M'}${((t.x[i] - x0) / dx).toFixed(4)} ${(1 - (t.y[i] - t.yMin) / dy).toFixed(4)}`;
    live.trace = d;
  } catch {
    /* the view will draw it next time */
  }
}

/** Every live tab's source, for the Sources panel's cards. */
async function pollCards(): Promise<void> {
  const liveTabs = tabs.list.filter((t) => t.live);
  if (!liveTabs.length) {
    if (live.cards.length) live.cards = [];
    return;
  }
  // a card for each source: a tab of several has one apiece
  const sources = liveTabs.flatMap((t) => {
    const f = fileOf(t.key);
    return f ? membersOf(f).map((m, i) => ({ t, id: m.id, primary: i === 0, name: m.name })) : [];
  });
  const cards = await Promise.all(
    sources.map(async ({ t, id, primary, name }): Promise<SourceCard | null> => {
      try {
        const st = await invoke<LiveState>('live_state', { file: id });
        return { key: t.key, file: id, primary, name: name || st.name || t.name, endpoint: st.health.endpoint, health: st.health, stopped: st.stopped, replay: isReplay(st.health.endpoint), session: st.session, recording: st.recording };
      } catch {
        return null;
      }
    }),
  );
  live.cards = cards.filter((c): c is SourceCard => !!c);
}
setInterval(() => void pollCards(), 500);

/** Each frame while following: the view's end at now (the last recorded time, moved on by the time since it was
 * asked, at most 0.15 s, and a lead), over the window. */
// the core answers a view with the samples up to its end, and the last poll's end is already a few ms old when it is
// read: the view ends this much later still, so no sample the core holds is left out (D-live-10: samples drawn were
// 30 ms old at the median with the end at the poll's, where a frame and the round trip are about 20). A strip this
// wide stays empty at the right edge (25 ms of a 10 s window is 3 px in 1,000)
const LIVE_LEAD_MS = 25;
function followLive(now: number): void {
  liveRaf = 0;
  const f = state.file;
  if (!live.on || !live.following || !f) return;
  if (live.health?.ended || live.health?.paused) return followTo(f.last + 1n);
  const ahead = BigInt(Math.round((Math.min(150, Math.max(0, now - livePolledAt)) + LIVE_LEAD_MS) * 1e6));
  followTo(f.last + 1n + ahead);
  liveRaf = requestAnimationFrame(followLive);
}

function followTo(end: bigint): void {
  liveDriving = true;
  setView(end - BigInt(Math.round(live.win * 1e9)), end);
  liveDriving = false;
  live.back = 0;
}

Object.assign(liveActions, {
  connect: (a: ConnectArgs, save: boolean, form: ConnectForm) => void openLive(a, save, form),
  setWindow: (w: number) => {
    live.win = w;
    const f = state.file;
    if (!f) return;
    if (live.following) return followTo(f.last + 1n);
    liveDriving = true;
    setView(state.t1 - BigInt(Math.round(w * 1e9)), state.t1);
    liveDriving = false;
  },
  jump: () => {
    live.following = true;
    if (!liveRaf) liveRaf = requestAnimationFrame(followLive);
  },
  scrub: (fraction: number) => {
    const f = state.file;
    if (!f) return;
    if (fraction >= 0.999) return liveActions.jump();
    live.following = false;
    const end = f.first + BigInt(Math.round(Number(f.last - f.first) * fraction));
    liveDriving = true;
    setView(end - BigInt(Math.round(live.win * 1e9)), end);
    liveDriving = false;
    live.back = Math.max(0, Number(f.last - end) / 1e9);
  },
  stop: async (key?: number, file?: number) => {
    const f = key == null ? state.file : fileOf(key);
    if (!f) return;
    // a source other windows show stops there too: ask first
    const others = await invoke<string[]>('holders', { file: file ?? liveId(f) }).catch(() => []);
    if (others.length && !(await ask(`This source is also shown in ${others.length === 1 ? 'another window' : `${others.length} other windows`}. Stopping it stops it there too.`, { title: 'Stop the source?', okLabel: 'Stop', cancelLabel: 'Keep it running' }))) return;
    const h = await invoke<Health>('live_stop', { file: file ?? liveId(f) });
    if (f === state.file && (file == null || file === liveId(f))) {
      live.health = h;
      live.stopped = true;
      keepLiveLayout(h.files);
    }
    void pollCards();
  },
  pause: async (key?: number, file?: number) => {
    const k = key ?? tabs.active;
    const f = fileOf(k);
    const card = live.cards.find((c) => c.key === k && (file == null ? c.primary : c.file === file));
    if (!f) return;
    const paused = card ? card.health.paused : !!live.health?.paused;
    await invoke('live_pause', { file: file ?? liveId(f), paused: !paused });
    void pollLive();
    void pollCards();
  },
  saveConnection: (id: string, form: ConnectForm) => {
    setSetting('savedConnections', settings.savedConnections.map((c) => (c.id === id ? { ...form, id } : c)));
    live.connect = false;
    note(`Saved the changes to ${form.name}.`);
  },
  makeRule: () => {
    const T = live.trigger;
    if (!T?.spec || !T.rule) return;
    const phrase = { rise: 'rises through', fall: 'falls through', above: 'goes above', below: 'goes below' }[T.spec.kind];
    const row = newCheck(true, 'Triggers');
    row.name = `Trigger: ${T.spec.channel} ${phrase} ${T.spec.level}`;
    row.expect = T.rule;
    row.category = 'trigger';
    const set = structuredClone(plain(checks.sets.find((s) => s.name === EVENT_RULES) ?? { ...newSet(EVENT_RULES), runs_on_any_file: true }));
    set.runs_on_any_file = true;
    set.check.push(row);
    checks.editor = { set, was: checks.sets.some((s) => s.name === EVENT_RULES) ? EVENT_RULES : null, focus: set.check.length - 1, cats: false };
  },
  remove: (key: number, file?: number) => {
    const f = fileOf(key);
    const slot = f?.members && file != null ? f.members.findIndex((m) => m.id === file) : -1;
    // one source of a tab of several leaves it; the last one closes the tab
    if (slot > 0 && key === tabs.active) void closeSlot(slot + 1);
    else void closeTab(key);
  },
  show: (key: number) => void showTab(key),
  trigger: async (spec: TriggerForm | null): Promise<string | null> => {
    const f = state.file;
    if (!f) return null;
    try {
      const T = await invoke<TriggerStatus>('live_trigger', { file: liveId(f), spec });
      live.trigger = T;
      trigHandled.set(f.id, T.last);
      if (spec) liveActions.jump();
      return null;
    } catch (e) {
      return String(e);
    }
  },
  preview: async (endpoint: string, descriptor: string, read = false, plugin = '') => {
    try {
      return await invoke<import('./live.svelte').Preview>('live_preview', { endpoint, descriptor: descriptor || null, read, plugin: plugin || null });
    } catch (e) {
      return String(e);
    }
  },
});

/** Closes tab `key` and its file; the next tab comes to the front, or the window empties. */
async function closeTab(key: number): Promise<void> {
  const i = tabs.list.findIndex((t) => t.key === key);
  if (i < 0) return;
  const front = key === tabs.active;
  const file = fileOf(key);
  const shared = tabs.list.some((t) => t.key !== key && fileOf(t.key)?.id === file?.id);
  // the tab's masks (Apply to charts) go with it
  if (file && shared) void invoke('table_unmask', { file: file.id, tab: key }).catch(() => {});
  if (file && !shared) closeMembers(file);
  tabs.list.splice(i, 1);
  tabData.delete(key);
  wsBase.delete(key);
  if (front) {
    tabs.active = -1;
    live.on = false;
    const next = tabs.list[Math.min(i, tabs.list.length - 1)];
    if (next) await showTab(next.key);
    else emptyWindow();
  }
  saveSession();
}

/** While a session is being put away or restored, tabs come and go without saving it. */
let sessionBusy = false;
let sessionTimer = 0;
/** The view and cursors move often: save the session a moment after they stop. */
function scheduleSessionSave(): void {
  clearTimeout(sessionTimer);
  sessionTimer = window.setTimeout(saveSession, 400);
}

/** A tab with no file of its own: a folder report's or a File stats table's (its `path` is a folder). */
const noFile = (t: TabInfo): boolean => !!(t.report || t.stats);

/** The session of these tabs (their files, each file's view and cursors, workspaces and aligned groups); `front` is the
 *  one in front. */
function sessionOf(kept: TabInfo[], front: TabInfo | undefined): Session {
  const active = front && !noFile(front) ? front.path : null;
  // the files with a tab of their own, in tab order, then those only layout tabs show
  const own = new Set(kept.filter((t) => !noFile(t) && !t.ws).map((t) => t.path));
  const behind = [...new Set(kept.filter((t) => t.ws && !own.has(t.path)).map((t) => t.path))];
  const files = [...own, ...behind];
  const session: Session = { files, active: active && files.includes(active) ? active : null };
  if (behind.length) session.behind = behind;
  const reports = kept.flatMap((t, at) => (t.report ? [{ set: t.report, at }] : []));
  if (reports.length) session.reports = reports;
  if (front?.report) session.activeReport = front.report;
  const fstats = kept.flatMap((t, at) => (t.stats ? [{ spec: plain(t.stats), at }] : []));
  if (fstats.length) session.stats = fstats;
  if (front?.stats) session.activeStats = statsKey(front.stats);
  const ws = kept.flatMap((t, at) => (t.ws ? [{ path: t.path, name: t.ws, at, ...(t.shared ? { shared: t.shared } : {}) }] : []));
  if (ws.length) session.ws = ws;
  if (front?.ws) session.activeWs = front.ws;
  // each file tab's time range and cursors
  const views: NonNullable<Session['views']> = {};
  for (const t of kept) {
    if (t.ws || noFile(t)) continue;
    const d = t.key === tabs.active ? state : tabData.get(t.key);
    if (!d || !d.t1) continue;
    views[t.path] = { t0: String(d.t0), t1: String(d.t1), ...(d.A != null ? { A: String(d.A) } : {}), ...(d.B != null ? { B: String(d.B) } : {}) };
  }
  if (Object.keys(views).length) session.views = views;
  const evf: NonNullable<Session['events']> = {};
  for (const t of kept) {
    if (t.ws || noFile(t)) continue;
    const f = t.key === tabs.active ? { hidden: [...events.hidden], follow: events.follow, files: [...events.hiddenFiles] } : tabData.get(t.key)?.evFilter;
    if (f && (f.hidden.length || f.files?.length || f.follow !== settings.evChartsFollow)) evf[t.path] = { hidden: [...f.hidden], follow: f.follow, ...(f.files?.length ? { files: [...f.files] } : {}) };
  }
  if (Object.keys(evf).length) session.events = evf;
  const groups: NonNullable<Session['groups']> = {};
  // a file tab's first, then a layout tab's (Save as… on a tab of several files makes it one: its files came back without
  // the others and the layout asked for a file; owner, Dec 3). A layout tab shows its path's file tab's file, so one
  // entry a path serves both.
  for (const t of [...kept.filter((x) => !x.ws), ...kept.filter((x) => x.ws)]) {
    const ms = fileOf(t.key)?.members;
    if (ms && ms.length > 1 && !groups[t.path]) groups[t.path] = ms.slice(1).map((m) => ({ path: m.path, ...(m.part ? { part: m.part } : {}), ...alignSaved(m.align, m.knots) }));
  }
  if (Object.keys(groups).length) session.groups = groups;
  session.at = Date.now();
  return session;
}

/** The folder's session (its tabs, open files, each file's view and cursors), to reopen with the folder. */
function saveSession(): void {
  if (sessionBusy) return;
  clearTimeout(sessionTimer);
  const kept = tabs.list.filter((t) => !t.live);
  let front = frontTab();
  // Report tabs still to come are in it all the same: the app may close first, or another folder open
  if (late?.folder === settings.folder) {
    if (late.seen !== tabsNow()) late.active = undefined;
    for (const r of late.reports) {
      const t: TabInfo = { key: -2, path: late.folder, name: '', report: r.set };
      kept.splice(r.at, 0, t);
      if (r.set === late.active) front = t;
    }
  }
  const session = sessionOf(kept, front);
  // the first window's tabs are the folder's session; another window's go with the window
  if (WINDOW === 'main') setSetting('sessions', { ...settings.sessions, [settings.folder]: session });
  void saveWindow(session);
}

/** Remembers where this window is, and for a window other than the first what it shows (see `WindowSaved`). */
async function saveWindow(session?: Session): Promise<void> {
  const frame = await invoke<WindowSaved['frame'] | null>('window_frame').catch(() => null);
  const prev = settings.windows[WINDOW];
  const entry: WindowSaved = {
    folder: settings.folder,
    ...(WINDOW !== 'main' ? { session: session ?? prev?.session } : {}),
    ...((frame ?? prev?.frame) ? { frame: frame ?? prev?.frame } : {}),
  };
  if (JSON.stringify(entry) !== JSON.stringify(prev)) setSetting('windows', { ...settings.windows, [WINDOW]: entry });
}

/** Follows the windows that link their time view with this one (when this one links too and isn't locked). */
function followLinkedWindows(): void {
  void getCurrentWindow().listen<{ from: string; view: { t0: string; t1: string; cursors: { A: string | null; B: string | null } | null } }>('view-linked', (e) => {
    const { from, view } = e.payload;
    if (from === WINDOW || !settings.linkView || isLocked() || !state.file) return;
    linkApplying = true;
    try {
      setView(BigInt(view.t0), BigInt(view.t1));
      if (view.cursors && settings.linkCursors) {
        state.A = view.cursors.A == null ? null : BigInt(view.cursors.A);
        state.B = view.cursors.B == null ? null : BigInt(view.cursors.B);
        scheduleDraw();
        void refreshMeasure();
      }
    } finally {
      linkApplying = false;
    }
  });
}

let frameTimer = 0;
/** Opens the windows the last run had besides the first, and keeps this window's place saved. */
async function restoreWindows(): Promise<void> {
  const here = getCurrentWindow();
  const later = () => {
    clearTimeout(frameTimer);
    frameTimer = window.setTimeout(() => void saveWindow(), 400);
  };
  if (WINDOW === 'main') {
    const saved = settings.windows;
    const frame = saved.main?.frame;
    if (frame) await invoke('window_place', { frame }).catch(() => {});
    const others = Object.entries(saved).filter(([k]) => k !== 'main');
    // they save themselves again under their new names
    setSetting('windows', saved.main ? { main: saved.main } : {});
    for (const [, w] of others) await invoke('window_new', { handoff: { session: w.session, folder: w.folder }, frame: w.frame ?? null });
  } else {
    // a window the user closes is forgotten; quitting the app keeps every window for the next run. onCloseRequested, not a
    // plain listen: any page listener for close-requested makes Tauri hold the close for the page, and onCloseRequested
    // closes the window once the handler is done (a plain listener left it open, and forgotten: sheet C3)
    void here.onCloseRequested(() => setSetting('windows', Object.fromEntries(Object.entries(settings.windows).filter(([k]) => k !== WINDOW))));
  }
  void here.listen('tauri://move', later);
  void here.listen('tauri://resize', later);
}

/** What a tab is, to show in another window: a live source by its id (held there from the start), or a file by its
 *  session (path, view, aligned files). */
function tabHandoff(t: TabInfo): { tab: { session?: Session; folder?: string; live?: { id: number; name: string; endpoint: string } }; hold: number[] } | null {
  if (t.live) {
    const f = fileOf(t.key);
    if (!f || f.members) return null;
    return { tab: { live: { id: liveId(f), name: t.name, endpoint: t.path } }, hold: [liveId(f)] };
  }
  return { tab: { session: sessionOf([t], t), folder: settings.folder }, hold: [] };
}

/** Shows a tab in a window of its own (or `to`, another window, or a new one at `frame`) and, unless `keep`, closes it
 *  here. */
async function moveTabToWindow(key: number, keep = false, to?: string | null, frame?: { x: number; y: number; w: number; h: number }): Promise<void> {
  const t = tabs.list.find((x) => x.key === key);
  const h = t && tabHandoff(t);
  if (!t || !h) return;
  if (to) await invoke('tab_send', { to, tab: h.tab, hold: h.hold });
  else await invoke('window_new', { handoff: h.tab, frame: frame ?? null, hold: h.hold });
  if (!keep) await closeTab(key);
}

/** A tab dragged out of the strip and let go at a screen point: it joins the window whose strip is there, or opens a
 *  window of its own. */
async function dropTabAt(key: number, x: number, y: number): Promise<void> {
  const to = await invoke<string | null>('window_at', { x, y }).catch(() => null);
  await moveTabToWindow(key, false, to, to ? undefined : { x: Math.max(0, x - 120), y: Math.max(0, y - 20), w: 1000, h: 700 });
}

/** The switch waiting for its folder's listing (0: none), and how many there were: a folder opened during the wait takes over, and
 *  one opened while a session's files are still opening calls the rest of them off. */
let switching = 0;
let switches = 0;
/** The file the app was asked to open at launch, until it is in front: with its session called off, it goes to the next one. */
let wanted: string | null = null;

/** A tab another window handed over. */
function followIncomingTabs(): void {
  void getCurrentWindow().listen<{ session?: Session; live?: { id: number; name: string; endpoint: string } }>('tab-incoming', (e) => {
    if (e.payload.live) void adoptLive(e.payload.live);
    else if (e.payload.session) void restoreSession(e.payload.session, null, true);
  });
}

/** A session's Report tabs, until its folder and the check sets it shares are read: a slow drive may take any time, and nothing
 *  waits for it. `base`: the tabs that were there before the session's. `active`: the one to bring to the front, unless the
 *  person opened, chose, moved or closed a tab since (`seen`). */
let late: { folder: string; base: number; reports: { set: string; at: number }[]; active: string | undefined; seen: string } | null = null;
const tabsNow = () => `${tabs.active}: ${tabs.list.map((t) => t.key).join()}`;

/** Puts the late Report tabs in their places, once the folder is read. */
async function lateReports(): Promise<void> {
  const l = late;
  if (!l || l.folder !== settings.folder) return;
  if (!checks.sets.length) await loadCheckSets();
  if (late !== l) return;
  late = null;
  const front = l.active && l.seen === tabsNow() ? l.active : null;
  // the sets that still exist (a report's key is its sets, one per line)
  const keyOf = (set: string) => reportKey(reportSets(set).filter((n) => checks.sets.some((x) => x.name === n)));
  for (const r of l.reports) {
    if (!keyOf(r.set)) continue;
    const key = addReportTab(keyOf(r.set));
    const k = tabs.list.findIndex((t) => t.key === key);
    if (k >= 0 && k !== l.base + r.at) tabs.list.splice(l.base + r.at, 0, ...tabs.list.splice(k, 1));
  }
  const t = front ? tabs.list.find((x) => x.report && x.report === keyOf(front)) : null;
  if (t) await showTab(t.key);
  saveSession();
}

/** Opens a session's tabs (and `front`, a file asked for, in front), each file at its view with its cursors. Returns
 * the note naming files that are gone, if any, for the caller to show again once it clears what restoring said. */
async function restoreSession(s: Session | undefined, front: string | null = null, handed = false): Promise<(() => void) | null> {
  const n = switches;
  const off = () => !handed && switches !== n;
  if (!handed) wanted = front;
  sessionBusy = true;
  const there = tabs.list.length;
  const folder = settings.folder;
  let told: (() => void) | null = null;
  try {
    const { files = [], active = null, behind = [], ws, activeWs, views, events: evf, stats: fstats, activeStats } = s ?? {};
    const before = new Set(tabs.list.map((t) => t.key));
    /** Layout and File stats tabs this brought back, and where each was among the session's tabs. */
    const placed = new Map<number, number>();
    /** Tabs of files that only layout tabs showed: opened for them, and closed once they are in. */
    const spare: number[] = [];
    const at = (path: string) => {
      const v = views?.[path];
      if (state.file?.info.path === path && evf?.[path]) {
        events.hidden = [...evf[path].hidden];
        events.hiddenFiles = [...(evf[path].files ?? [])];
        events.follow = evf[path].follow;
      }
      if (!v || state.file?.info.path !== path) return;
      setView(BigInt(v.t0), BigInt(v.t1));
      state.A = v.A != null ? BigInt(v.A) : null;
      state.B = v.B != null ? BigInt(v.B) : null;
      scheduleDraw();
      void refreshMeasure();
    };
    // tabs of several files need the recipes that read their other files, before their panes look for those channels
    if (s?.groups) await refreshRecipes().catch(() => {});
    if (off()) return null;
    // a file found gone in a tab of several isn't tried again (its own tab, a layout on it, the tab in front): that would put a plainer note over the one naming it
    const missing = new Set<string>();
    for (const f of files) {
      if (missing.has(f)) continue;
      const fresh = !tabs.list.some((t) => t.path === f && !t.ws && !t.live);
      await openPath(f, undefined, off);
      if (off()) return null;
      const group = s?.groups?.[f] ?? [];
      if (state.file?.info.path !== f) {
        // the tab's first file is gone: say so by name, and offer the rest together
        const rest = [...new Set(group.map((m) => m.path))];
        if (rest.length) (told = () => note(`${nameOf(f)} isn't where it was, so its tab of ${rest.length + 1} files didn't open.`, () => void openTogether(rest), rest.length === 1 ? `Open ${nameOf(rest[0])}` : 'Open the rest together'))();
        continue;
      }
      if (fresh && behind.includes(f)) spare.push(tabs.active);
      const gone: string[] = [];
      await addingFiles(async () => {
        for (const m of group) {
          await addToTab(m.path, m, m.part, off);
          if (off()) return;
          if (!membersOf(state.file!).some((x) => x.path === m.path && (x.part ?? null) === (m.part ?? null))) {
            gone.push(tabName(m.path, m.part));
            if (m.part == null) missing.add(m.path);
          }
        }
      });
      if (off()) return null;
      // its panes may plot the other files' channels, which it hadn't when it opened: they fit now (1.0.0's release test:
      // the tab came back with the first file's starter charts)
      const kept = fresh && group.length && state.file?.info.path === f ? keptPanes(layoutKey(f, state.file.info.part), channelNames()) : null;
      if (kept) {
        stack.panes = kept;
        stack.sel = 0;
        normalize();
        await tick();
        if (off()) return null;
        renderPanes();
        state.ovStale = true;
        void requestView('exact');
      }
      if (gone.length) (told = () => note(`${gone.join(', ')} ${gone.length === 1 ? "isn't" : "aren't"} where ${gone.length === 1 ? 'it was' : 'they were'}: the tab opened with the other files.`))();
      at(f);
    }
    if (ws?.some((w) => w.shared || !findWs(w.name))) await loadShared().catch(() => {});
    for (const w of ws ?? []) {
      if (off()) return null;
      if (missing.has(w.path)) continue;
      await openPath(w.path, undefined, off);
      if (off()) return null;
      if (state.file?.info.path !== w.path) continue;
      // on the file it was open on: the same layout may be open on another too. It shows on the files that are there (no slot
      // picker: a file that is gone was named already, and the layout keeps every channel for when it is back)
      const open = tabs.list.find((t) => t.ws === w.name && t.shared === w.shared && t.path === w.path);
      const layout = w.shared ? ui.shared.find((v) => v.file === w.shared)?.ws : (findWs(w.name) ?? ui.shared.find((v) => v.ws?.name === w.name)?.ws);
      if (open) await showTab(open.key);
      else if (layout) await openLayout(layout, w.shared, true);
      if (off()) return null;
      const t = frontTab();
      if (t?.ws && !before.has(t.key)) placed.set(t.key, w.at);
    }
    for (const key of spare) {
      if (off()) return null;
      const t = tabs.list.find((x) => x.key === key);
      // a layout deleted meanwhile leaves its file a tab of its own
      if (t && tabs.list.some((x) => x.ws && x.path === t.path)) await closeTab(key);
    }
    for (const f of fstats ?? []) {
      const key = addFileStatsTab(f.spec);
      if (!before.has(key)) placed.set(key, f.at);
    }
    if (off()) return null;
    // each back where it was among the session's tabs, which follow those there already (reports take their places last)
    const moved = [...placed].sort((a, b) => a[1] - b[1]).map(([key, at]) => [tabs.list.splice(tabs.list.findIndex((t) => t.key === key), 1)[0], at] as const);
    for (const [t, at] of moved) tabs.list.splice(before.size + at - (s?.reports ?? []).filter((r) => r.at < at).length, 0, t);
    const wsFront = !front && activeWs ? (tabs.list.find((t) => t.ws === activeWs && t.path === active) ?? tabs.list.find((t) => t.ws === activeWs)) : null;
    const statsFront = !front && activeStats ? tabs.list.find((t) => t.stats && statsKey(t.stats) === activeStats) : null;
    if (wsFront) await showTab(wsFront.key);
    else if (statsFront) await showTab(statsFront.key);
    else if (front) await openPath(front, undefined, off);
    else if (active && !missing.has(active)) await openPath(active, undefined, off);
    if (off()) return null;
    await lateRecipes();
  } finally {
    // (after another folder was opened, that is its switch's to say)
    if (switches === n) sessionBusy = false;
  }
  if (off()) return null;
  if (!handed) wanted = null;
  if (s?.reports?.length && folder === settings.folder) {
    // (a tab another window handed over joins those still to come)
    const also = late?.folder === folder ? late : null;
    late = { folder, base: also?.base ?? there, reports: [...(also?.reports ?? []), ...s.reports], active: front ? undefined : s.activeReport, seen: tabsNow() };
    if (!folder || folderRead === folder) await lateReports();
  }
  saveSession();
  return told;
}

/** Puts the folder's session away (its tabs close quietly; live sources keep going), then opens folder `path`'s. */
async function switchSession(path: string, list: () => Promise<void>): Promise<void> {
  // (a session whose files are still opening isn't saved: it stays as it was)
  saveSession();
  late = null;
  const mine = (switching = ++switches);
  addingBatch = 0;
  for (const o of opening.values()) if (o.job.off?.()) o.job.unplace?.();
  sessionBusy = true;
  try {
    for (const t of tabs.list.filter((t) => !t.live)) await closeTab(t.key);
    await list();
  } finally {
    if (switching === mine) (switching = 0), (sessionBusy = false);
  }
  if (switches !== mine) return;
  const told = await restoreSession(settings.sessions[path], wanted);
  if (switches !== mine) return;
  ui.note = '';
  told?.();
}

// ---------- Workspaces: saved layouts, each shown in a tab of its own on the file in front ----------

const frontTab = () => tabs.list.find((t) => t.key === tabs.active);
/** The file tab `key` shows. */
const fileOf = (key: number) => (key === tabs.active ? state.file : tabData.get(key)?.file) ?? null;
const channelNames = () => state.file?.info.channels.map((c) => c.name) ?? [];
const findWs = (name: string) => settings.workspaces.find((w) => w.name === name);
/** The front tab's panes as a layout's, to compare with the layout as loaded or saved. */
/** The tab's Events filters as a layout keeps them (S5.2-16): only when they aren't the defaults. */
const wsEvents = (): Workspace['events'] => (events.hidden.length || events.follow !== settings.evChartsFollow ? { hidden: [...events.hidden], follow: events.follow } : undefined);
/** A layout of the tab in front: its panes and its Events filters. */
function wsOfTab(name: string): Workspace {
  const ev = wsEvents();
  return { ...toWorkspace(name, stack.panes, channelNames(), stack.colors), ...(ev ? { events: ev } : {}) };
}
const wsSnapshot = () => JSON.stringify([toWorkspace('', stack.panes, channelNames()).panes, wsEvents() ?? null]);
/** Each workspace tab's panes as loaded or last saved. */
const wsBase = new Map<number, string>();

function markDirty(): void {
  const t = frontTab();
  // a layout tab that is still opening has no saved state to differ from yet
  if (!t?.ws || !wsBase.has(t.key)) return;
  const dirty = wsSnapshot() !== wsBase.get(t.key);
  if (!!t.dirty !== dirty) t.dirty = dirty;
}

function storeWs(ws: Workspace, at?: number): void {
  const i = settings.workspaces.findIndex((w) => w.name === ws.name);
  if (i >= 0) settings.workspaces[i] = ws;
  else settings.workspaces.splice(at ?? settings.workspaces.length, 0, ws);
  saveSettings();
  mirrorConfig();
}

function nameError(name: string, own?: string): string | null {
  if (!name) return 'Give the layout a name.';
  if (name !== own && findWs(name)) return `There is already a layout called "${name}".`;
  return null;
}

/** Brings tab `key` to the front, then runs `f` there. */
async function atTab(key: number, f: () => void | Promise<void>): Promise<void> {
  if (key !== tabs.active) await showTab(key);
  if (key === tabs.active) await f();
}

/** A Save as… onto a name that's taken: the first Save says so, the same name saved again replaces it (owner, Dec 3). */
let replacing = '';
/** Save as…: a layout of tab `key`'s panes, which the tab then shows. */
function saveAs(key: number, raw: string): string | null {
  const name = raw.trim();
  const t = tabs.list.find((x) => x.key === key);
  if (!t) return 'That tab is closed.';
  const own = t.shared ? undefined : t.ws;
  const mine = !!findWs(name);
  const theirs = ui.shared.some((v) => v.ws?.name === name);
  if (name && name !== own && (mine || theirs) && replacing !== name) {
    replacing = name;
    return mine ? `There is already a layout called "${name}". Save again to replace it.` : `This folder shares a layout called "${name}". Save again to keep yours under that name: it opens instead of the folder's.`;
  }
  replacing = '';
  if (!name) return 'Give the layout a name.';
  void atTab(key, () => {
    storeWs(wsOfTab(name));
    Object.assign(t, { ws: name, name, dirty: false, shared: undefined });
    wsBase.set(key, wsSnapshot());
    saveSession();
    note(`Saved layout "${name}".`);
  });
  return null;
}

function saveWs(key: number): void {
  const t = tabs.list.find((x) => x.key === key);
  if (!t?.ws || t.shared) return;
  void atTab(key, () => {
    storeWs(wsOfTab(t.ws!));
    wsBase.set(key, wsSnapshot());
    t.dirty = false;
  });
}

function revertWs(key: number): void {
  const t = tabs.list.find((x) => x.key === key);
  const ws = t?.shared ? ui.shared.find((v) => v.file === t.shared)?.ws : t?.ws ? findWs(t.ws) : null;
  if (!t || !ws) return;
  void atTab(key, () => {
    stack.panes = fromWorkspace(ws, channelNames()).panes;
    stack.sel = 0;
    events.hidden = [...(ws.events?.hidden ?? [])];
    events.follow = ws.events?.follow ?? settings.evChartsFollow;
    normalize();
    void layoutChanged();
  });
}

/** Rename…: layout `from` becomes `raw`; its open tabs follow. A copy shared in a folder keeps its name until the next
 * Share…. A step of the Undo history (⌘Z), whichever file is in front. */
function renameWs(from: string, raw: string): string | null {
  const to = raw.trim();
  const at = settings.workspaces.findIndex((w) => w.name === from);
  if (at < 0) return 'That layout is gone.';
  if (to === from) return null;
  const err = nameError(to, from);
  if (err) return err;
  setWsName(from, to);
  const back = undoable(() => setWsName(to, from), () => setWsName(from, to), true);
  note(`Renamed layout "${from}" to "${to}".`, back);
  return null;
}

/** Layout `from` is called `to` now, and its open tabs with it (for Rename and its undo and redo). */
function setWsName(from: string, to: string): void {
  const at = settings.workspaces.findIndex((w) => w.name === from);
  if (at < 0 || (to !== from && findWs(to))) return;
  settings.workspaces[at] = { ...settings.workspaces[at], name: to };
  for (const t of tabs.list) if (t.ws === from && !t.shared) Object.assign(t, { ws: to, name: to });
  // its pin on the top bar follows the new name
  if (settings.pins.some((p) => p.kind === 'layout' && p.name === from)) settings.pins = settings.pins.map((p) => (p.kind === 'layout' && p.name === from ? { ...p, name: to } : p));
  saveSettings();
  mirrorConfig();
  saveSession();
}

/** Open with layout ▸: shows `path`, then layout `name` (yours or the folder's shared one) on it, in a tab of its own. */
async function openWithLayout(path: string, name: string, shared?: string): Promise<void> {
  const ws = shared ? ui.shared.find((v) => v.file === shared)?.ws : findWs(name);
  if (!ws) return void note(`The layout "${name}" is gone.`);
  await openLaidOut(path, ws);
}

/** Open each with layout (D-ui-92): one tab per file, each laid out with the layout (Open together puts them in one).
 *  More than 8 files ask first. A file that doesn't open (its CSV wants import settings) is left out. */
async function openEachWithLayout(paths: string[], name: string, shared?: string): Promise<void> {
  const ws = shared ? ui.shared.find((v) => v.file === shared)?.ws : findWs(name);
  if (!ws) return void note(`The layout "${name}" is gone.`);
  if (paths.length > 8 && !(await ask(`Open each of the ${paths.length} files in a tab of its own, laid out with "${name}"?`, { title: `Open ${paths.length} tabs?`, okLabel: 'Open', cancelLabel: 'Cancel' }))) return;
  for (const p of paths) {
    // a file that has this layout's tab already is not opened again
    if (tabs.list.some((t) => t.path === p && t.ws === ws.name && t.shared === shared)) continue;
    await openLaidOut(p, ws, shared, true);
  }
}

/** Deletes one of your layouts and closes its tabs. A step of the Undo history (⌘Z), whichever file is in front:
 * undo puts the layout back where it was; its tabs stay closed. */
function deleteWs(name: string): void {
  const at = settings.workspaces.findIndex((w) => w.name === name);
  if (at < 0) return;
  const gone = settings.workspaces[at];
  dropWs(name);
  const back = undoable(() => storeWs(gone, at), () => dropWs(name), true);
  note(`Deleted layout "${name}".`, back);
}

/** Takes layout `name` out of yours and closes its tabs (for Delete and its redo). */
function dropWs(name: string): void {
  const at = settings.workspaces.findIndex((w) => w.name === name);
  if (at < 0) return;
  settings.workspaces.splice(at, 1);
  saveSettings();
  mirrorConfig();
  void (async () => {
    for (const t of tabs.list.filter((t) => t.ws === name && !t.shared)) await closeTab(t.key);
  })();
}

/** Opens layout `name` in a tab of its own on the file in front (or brings its tab forward). */
async function openWs(name: string): Promise<void> {
  const open = tabs.list.find((t) => t.ws === name && !t.shared);
  if (open) return showTab(open.key);
  const ws = findWs(name);
  if (ws) await openLayout(ws);
}

/** The layout the slot picker is asking files for. */
let pendingLayout: { ws: Workspace; shared?: string } | null = null;

/** A layout with the recipes its panes plot embedded, for sharing (D-cfg-07). */
function withRecipes(ws: Workspace): Workspace {
  const used = namesUsed(ws);
  const own = recipes.list.filter((r) => used.has(r.name)).map((r) => ({ name: r.name, expr: r.expr, unit: r.unit ?? null, category: r.category ?? null, decimals: r.decimals ?? null }));
  const { recipes: _drop, ...rest } = ws;
  return own.length ? { ...rest, recipes: own } : rest;
}

/** A shared layout plots recipes the tab's files don't have (D-cfg-07): offers, in one click, to add the ones you lack to
 *  your library and each to the file the layout plots it from (`speed_kmh·2`: file 2), so the view opens with them
 *  (owner, Dec 3). A recipe of yours by the same name is used as it is. */
function offerRecipes(ws: Workspace): boolean {
  const f = state.file;
  if (!f || !ws.recipes?.length) return false;
  const ms = membersOf(f);
  const shown = new Set(f.info.channels.map((c) => c.name));
  const slots = new Map<string, Set<number>>();
  const see = (n: string | undefined) => {
    if (!n) return;
    const m = /^(.*)·(\d+)$/.exec(n);
    const [name, slot] = m ? [m[1], +m[2]] : [n, 1];
    if (!shown.has(n) && slot <= ms.length) slots.set(name, (slots.get(name) ?? new Set()).add(slot));
  };
  for (const p of ws.panes) {
    p.channels?.forEach(see);
    see(p.x);
    p.hide?.forEach(see);
    Object.keys(p.widgets ?? {}).forEach(see);
  }
  const lack = ws.recipes.filter((r) => slots.has(r.name));
  if (!lack.length) return false;
  const list = lack.slice(0, 3).map((r) => r.name).join(', ') + (lack.length > 3 ? ', …' : '');
  note(
    `"${ws.name}" plots ${lack.length === 1 ? 'a recipe' : `${lack.length} recipes`} ${ms.length > 1 ? 'these files' : 'this file'} ${lack.length === 1 ? "doesn't" : "don't"} have: ${list}.`,
    () => {
      void (async () => {
        for (const r of lack) if (!recipes.list.some((x) => x.name === r.name)) await invoke('recipe_save', { recipe: { ...r, automatic: false }, replacing: null });
        const att = { ...settings.fileRecipes };
        for (const r of lack) for (const k of slots.get(r.name)!) att[ms[k - 1].path] = dedupe([...(att[ms[k - 1].path] ?? []), r.name]);
        setSetting('fileRecipes', att);
        await refreshRecipes();
        await reapplyAll();
        note(`Added ${lack.length === 1 ? lack[0].name : `${lack.length} recipes`}.`);
      })();
    },
    lack.length === 1 ? 'Add recipe' : 'Add recipes',
  );
  return true;
}

/** Shows `ws` in a new tab on the file in front; a shared view's (`shared`) also sets its time range, as does one opened with
 *  the file it was made on (`range`). */
async function openLayout(ws: Workspace, shared?: string, picked = false, range = !!shared): Promise<void> {
  const f = state.file;
  if (!f || live.on) {
    note(`Open a recording first: "${ws.name}" shows on the file in front.`);
    return;
  }
  // the layout names files the tab doesn't have (`accel_x·2`): ask which ones fill the empty slots first
  const have = membersOf(f).length;
  const used = slotsUsed(ws);
  if (used > have && !picked) {
    const pick: Record<number, string> = {};
    for (const k of Array.from({ length: used - have }, (_, i) => have + 1 + i)) {
      // a shared view lists its files by path in its folder
      const sf = ws.files?.find((x) => x.slot === k);
      if (sf && settings.folder) pick[k] = fileIn(settings.folder, sf.path);
    }
    pendingLayout = { ws, shared };
    ui.slotPick = { name: ws.name, need: Array.from({ length: used - have }, (_, i) => have + 1 + i), pick };
    return;
  }
  stashTab();
  const cur = tabData.get(tabs.active)!;
  const { panes, missing } = fromWorkspace(ws, channelNames());
  const key = nextTab++;
  const at = (s: number) => f.first + BigInt(Math.round(s * 1e9));
  const view = range && ws.view && ws.view[1] > ws.view[0] ? { t0: at(ws.view[0]), t1: at(ws.view[1]) } : {};
  // the layout's Events filters (S5.2-16): a layout saved without any opens with the defaults, as Revert would give
  const evFilter = { hidden: [...(ws.events?.hidden ?? [])], follow: ws.events?.follow ?? settings.evChartsFollow, files: [] as string[] };
  // a layout's own colours, whatever the file's tab has; one saved without any (before 1.1.0) starts from the file's
  const colors = panes.some((p) => p.colors) ? {} : cur.colors;
  tabData.set(key, { ...cur, panes, sel: 0, colors, history: [], future: [], play: null, live: null, ...view, evFilter });
  tabs.list.push({ key, path: f.info.path, name: ws.name, ws: ws.name, shared });
  await showTab(key);
  wsBase.set(key, wsSnapshot());
  // channels only the layout's own recipes make are not missing: the offer says what to add instead
  if (offerRecipes(ws)) return;
  if (missing.length) {
    const list = missing.slice(0, 3).join(', ') + (missing.length > 3 ? ', …' : '');
    note(`${nameOf(f.info.path)} has no ${missing.length === 1 ? 'channel' : 'channels'} ${list}: ${missing.length === 1 ? 'it stays' : 'they stay'} out of "${ws.name}".`);
  }
}

// ---------- shared views: `.tlmbench/views/` in Explorer's folder ----------

/** The folder's shared views, read again (the + menu does this as it opens). */
async function loadShared(): Promise<void> {
  const folder = settings.folder;
  if (!folder) {
    ui.shared = [];
    return;
  }
  const got = await invoke<{ file: string; view: unknown; error: string | null }[]>('shared_views', { folder });
  if (folder !== settings.folder) return;
  // a folder's files are other people's: only what a layout may hold is taken from them
  ui.shared = got.map((v) => {
    try {
      return { file: v.file, ws: layoutOf(v.view), error: null };
    } catch (e) {
      return { file: v.file, ws: null, error: v.error ?? (e as Error).message };
    }
  });
}

/** Opens a shared view: its primary file (from the folder), then the layout on it with its time range. */
async function openShared(file: string): Promise<void> {
  const open = tabs.list.find((t) => t.shared === file);
  if (open) return showTab(open.key);
  const ws = ui.shared.find((v) => v.file === file)?.ws;
  if (ws) await openView(ws, file);
}

/** Opens a view with its files from Explorer's folder: a shared one (`shared`), or a layout file's. */
async function openView(ws: Workspace, shared?: string): Promise<void> {
  const primary = ws.files?.find((f) => f.slot === 1);
  // the other files join the primary's timeline with the alignment the view was shared with
  const more = () =>
    addingFiles(async () => {
      for (const m of (ws.files ?? []).filter((x) => x.slot > 1 && x.align).sort((a, b) => a.slot - b.slot)) {
        await addToTab(fileIn(settings.folder, m.path), { path: m.path, ...m.align! });
      }
    });
  if (!primary) {
    await more();
    return openLayout(ws, shared);
  }
  await openLaidOut(fileIn(settings.folder, primary.path), ws, shared, false, more, true);
}

/** Open file… in a browser tab: layout files chosen here. */
function layoutsImport(): void {
  const input = document.createElement('input');
  input.type = 'file';
  input.accept = '.json';
  input.onchange = () => void openLayoutFiles([...(input.files ?? [])]);
  input.click();
}

/** Layout files somebody sent (`.tlmview.json`), chosen or dropped on a browser tab: each joins your layouts (one of yours by
 *  that name is replaced once you say so), and the last one shows. It opens with its own files and time range when the open
 *  folder has them all, else on the file in front. */
async function openLayoutFiles(files: File[]): Promise<void> {
  /** The tab that shows your layout `name`. */
  const showing = (name: string) => tabs.list.find((t) => t.ws === name && !t.shared);
  const { last: ws, failed } = await readLayouts(files, async (got) => {
    if (findWs(got.name) && !(await window.confirm(replaceQuestion(got.name, !!showing(got.name)?.dirty)))) return false;
    storeWs(got);
    return true;
  });
  let more = '';
  if (ws) {
    const tab = showing(ws.name);
    const listed = (es: FolderEntry[]): string[] => es.flatMap((c) => (c.dir ? listed(c.children ?? []) : [c.path]));
    const here = new Set(ui.folder ? listed(ui.folder.children) : []);
    // open in a tab already: that tab takes what the file holds
    if (tab) revertWs(tab.key);
    else if (ws.files?.some((x) => x.slot === 1) && ws.files.every((x) => here.has(fileIn(settings.folder, x.path)))) await openView(ws);
    else if (state.file && !live.on) await openLayout(ws);
    else more = `Added "${ws.name}" to your layouts. Open a recording to show it.`;
  }
  if (failed || more) note([failed, more].filter(Boolean).join(' '));
}

/** Opens `path` with layout `ws` (and `more`, the files that join it, before the layout goes on). A file that has no
 *  tab of its own opens straight into the layout's tab: its own layout doesn't show first, and no tab of the file stays
 *  beside the layout's (owner, testing rc.8: shared views and Open with layout made two tabs); one already open keeps
 *  its tab. `shared` and `picked` are [`openLayout`]'s. */
async function openLaidOut(path: string, ws: Workspace, shared?: string, picked = false, more?: () => Promise<void>, range = !!shared): Promise<void> {
  const fresh = !tabs.list.some((t) => t.path === path && !t.ws && !t.live);
  let into: number | null = null;
  if (fresh) ui.assembling = `Opening ${ws.name}…`;
  try {
    if (fresh) openingAs = { path, name: ws.name };
    try {
      await openPath(path);
    } finally {
      openingAs = null;
    }
    if (state.file?.info.path !== path) return;
    if (fresh) into = tabs.active;
    if (more) await more();
    await openLayout(ws, shared, picked, range);
  } finally {
    if (fresh) ui.assembling = null;
  }
  if (into == null) return;
  const view = frontTab();
  if (view && view.key !== into && view.ws === ws.name) {
    // the layout's tab takes the file tab's place, and the file tab goes (the layout's tab keeps the file open)
    tabs.list.splice(tabs.list.indexOf(view), 1);
    tabs.list.splice(tabs.list.findIndex((t) => t.key === into), 0, view);
    await closeTab(into);
  } else if (tabs.active === into && state.file && !stack.panes.length) {
    // the layout didn't open (it waits for files to fill its slots, say): the file shows its own layout meanwhile
    const f = state.file;
    const t = frontTab();
    if (t) t.name = tabName(f.info.path, f.info.part);
    stack.panes = panesFor(layoutKey(f.info.path, f.info.part), f.info.channels, f.derived.length, timeName(f.info));
    normalize();
    await tick();
    renderPanes();
    void requestView('exact');
  }
}

/** Tab `key`'s layout as a shared view: its files relative to the folder (with the alignment of each file after the
 * first: method, what it found and the knots, so the view opens exactly as it was left) and the time range in view. */
function sharedView(name: string): Workspace | string {
  const f = state.file;
  if (!f) return 'Open a recording first.';
  const members = f.members ?? [{ path: f.info.path, align: null as AlignView | null, knots: [] as [string, string][] }];
  const outside = members.find((m) => relIn(settings.folder, m.path) == null);
  if (outside) return `Share writes into the folder Explorer shows, and ${nameOf(outside.path)} isn't in it.`;
  const secs = (t: bigint) => Number(t - f.first) / 1e9;
  const files = members.map((m, i) => ({
    path: relIn(settings.folder, m.path)!,
    slot: i + 1,
    ...(i > 0 && m.align ? { align: alignSaved(m.align, m.knots) } : {}),
  }));
  // the recipes its panes plot go with it (owner, Dec 3: a view of several files with derived channels lost them)
  return withRecipes({ ...wsOfTab(name), files, view: [secs(state.t0), secs(state.t1)] });
}

/** Share…: writes tab `key`'s layout to the folder's `.tlmbench/views/`; a folder that can't be written offers
 * Export file… instead. */
function share(key: number, raw: string): string | null {
  const name = raw.trim();
  if (!name) return 'Give the view a name.';
  if (!settings.folder) return 'Open a folder first: a view is shared with the folder Explorer shows.';
  void atTab(key, async () => {
    const view = sharedView(name);
    if (typeof view === 'string') return note(view);
    const file = viewFile(name);
    try {
      await invoke('share_view', { folder: settings.folder, file, view });
      note(`Shared as .tlmbench/views/${file}. Anyone who opens this folder sees it under "Shared in this folder".`);
      const t = frontTab();
      if (t?.shared === file) {
        wsBase.set(t.key, wsSnapshot());
        t.dirty = false;
      }
      void loadShared();
    } catch (e) {
      // the folder looked writable but refused (a network share, a lock): say so and offer Export file… instead
      note(`Couldn't share "${name}": ${e}`, () => exportWs(key, name), 'Export file…');
    }
  });
  return null;
}

/** Export file…: tab `key`'s layout (with its file and time range) as a .tlmview.json where the person chooses (a browser
 *  tab, which can't ask, downloads it). */
function exportWs(key: number, name?: string): void {
  void atTab(key, async () => {
    const t = frontTab();
    const n = name ?? t?.ws ?? nameOf(t?.path ?? 'view').replace(/\.[^.]*$/, '');
    const view = sharedView(n);
    const ws = typeof view === 'string' ? toWorkspace(n, stack.panes, channelNames(), stack.colors) : view;
    if (ui.browserOnly) return saveDownload(viewFile(n), 'application/json', `${JSON.stringify(ws, null, 2)}\n`);
    const path = await saveDialog({ defaultPath: viewFile(n), filters: [{ name: 'TelemetryBench view', extensions: ['json'] }] });
    if (!path) return;
    try {
      await invoke('export_view', { path, view: ws });
      note(`Exported "${n}" to ${nameOf(path)}.`);
    } catch (e) {
      note(`Couldn't export "${n}": ${e}`);
    }
  });
}

// ---------- Shared configuration: Share…, Use the folder's, Export… ----------

/** The open files that are in the folder Explorer shows, by their path in it, with their file ids. */
function openRecordings(): { name: string; file: number }[] {
  const recordings: { name: string; file: number }[] = [];
  for (const t of tabs.list) {
    const f = t.live ? null : fileOf(t.key);
    for (const m of f ? (f.members ?? [{ id: f.id, path: f.info.path }]) : []) {
      const name = relIn(settings.folder, m.path);
      if (name && !recordings.some((r) => r.name === name)) recordings.push({ name, file: m.id });
    }
  }
  return recordings;
}

/** Shared events filed under a recording's old name: matched by identity, and one click writes the new name (D-cfg-04). */
const offeredRenames = new Set<string>();
async function offerRenames(): Promise<void> {
  const folder = settings.folder;
  if (!folder || !cfg.dir || !cfg.writable || ui.viewer) return;
  const recordings = openRecordings();
  if (!recordings.length) return;
  const found = await invoke<{ file: string; from: string; to: string }[]>('shared_renames', { folder, recordings }).catch(() => []);
  const fresh = found.filter((r) => !offeredRenames.has(`${r.from}\u0000${r.to}`));
  if (!fresh.length || folder !== settings.folder) return;
  for (const r of fresh) offeredRenames.add(`${r.from}\u0000${r.to}`);
  const one = fresh.length === 1;
  note(
    one ? `The shared events for ${fresh[0].to} are filed under its old name, ${fresh[0].from}.` : `Shared events for ${fresh.length} recordings are filed under their old names.`,
    () => {
      void (async () => {
        try {
          const n = await invoke<number>('shared_renames_apply', { folder, recordings: openRecordings() });
          await configUse();
          note(`Updated ${n} shared events file${n === 1 ? '' : 's'} in ${folder}.`);
        } catch (e) {
          note(`Couldn't update the shared events: ${e}`);
        }
      })();
    },
    'Update the folder',
  );
}

/** What the app's settings and open files hold that the folder's `.tlmbench/` can hold too. */
/** What Share writes to the folder's channels.toml: for every channel the folder has an entry for, or that an open
 *  file in it has and you set something for, the folder's unit, decimals, labels and limits (yours where you chose
 *  yours, or the folder has none) and your colour and line over the folder's (owner, Dec 3). */
function sharedChannels(): Record<string, ChannelShared> {
  const names = new Set(Object.keys(cfg.channels));
  const mine = (n: string) => Object.hasOwn(settings.chdisp, n) || Object.hasOwn(settings.limits, n) || Object.hasOwn(settings.valueMaps, n);
  for (const t of tabs.list) {
    const f = t.live ? null : fileOf(t.key);
    for (const c of f?.info.channels ?? []) {
      const n = c.name.replace(/·\d+$/, '');
      if (mine(n)) names.add(n);
    }
  }
  const out: Record<string, ChannelShared> = {};
  for (const n of [...names].sort()) {
    const f = cfg.channels[n] ?? {};
    const d = settings.chdisp[n] ?? {};
    const e: ChannelShared = {};
    if (folderWins(n)) {
      for (const k of ['unit', 'decimals', 'labels', 'alarm_low', 'warn_low', 'warn_high', 'alarm_high'] as const) if (f[k] != null) (e as Record<string, unknown>)[k] = f[k];
    } else {
      if (d.unit) e.unit = d.unit;
      if (d.dec != null) e.decimals = d.dec;
      const labels = settings.valueMaps[n];
      if (labels && Object.keys(labels).length) e.labels = labels;
      const l = Object.hasOwn(settings.limits, n) ? settings.limits[n] : {};
      if (l.al != null) e.alarm_low = l.al;
      if (l.wl != null) e.warn_low = l.wl;
      if (l.wh != null) e.warn_high = l.wh;
      if (l.ah != null) e.alarm_high = l.ah;
    }
    const color = d.color ?? f.color;
    if (color != null) e.color = color;
    const width = d.width ?? f.width;
    if (width != null) e.width = width;
    const dash = d.dash ?? f.dash;
    if (dash != null) e.dash = dash;
    const step = d.step ?? f.step;
    if (step != null) e.step = step;
    if (Object.keys(e).length) out[n] = e;
  }
  return out;
}

function ownConfig(): Record<string, unknown> {
  // the open files in the folder: their events are shared by name and identity
  const recordings = openRecordings();
  return {
    categories: settings.eventCats.map((c) => ({ id: c.id, name: c.name, color: c.color, show_on_charts: c.chart })),
    widgets: settings.customWidgets.filter((w) => !w.shared).map((w) => ({ id: w.id, name: w.name, icon: w.icon ?? null, svg: w.svg ?? null, angle: w.angle ?? null, code: w.code ?? null, by: w.by ?? null, inputs: w.inputs ?? [], params: w.params ?? [] })),
    icons: settings.userIcons.map((i) => ({ name: i.name, svg: i.svg })),
    views: settings.workspaces.map((w) => ({ file: viewFile(w.name), view: withRecipes(plain(w)) })),
    recordings,
    alignment: settings.alignRules[settings.folder] ?? null,
    channels: sharedChannels(),
    plugin_settings: pluginSettingsToShare(),
  };
}

/** The folder whose configuration the core was last asked for and gave ('': none yet, or no folder). */
let configOf = '';

/** Points the core at the folder's nearest `.tlmbench/`: its recipes, check sets, profiles, decoders and events are
 * read besides yours, and its categories and widgets are used where yours don't say otherwise. False: it couldn't be read. */
async function configUse(): Promise<boolean> {
  const folder = settings.folder;
  try {
    const r = await invoke<{ dir: string | null; from: { categories: typeof cfg.categories; widgets: Record<string, unknown>[]; icons?: { name: string; svg: string }[]; alignment?: AlignRule | null; channels?: Record<string, ChannelShared>; plugin_settings?: Record<string, Record<string, string>> }; recipes: string[]; checks: string[]; problems: Problem[]; writable: boolean }>('config_use', { folder: folder || null });
    // another folder was opened since: its own counts, read again if this one came after it (the core keeps the last)
    if (folder !== settings.folder) return configOf === settings.folder && configUse();
    configOf = folder;
    Object.assign(cfg, { dir: r.dir, recipes: r.recipes, checks: r.checks, problems: r.problems, categories: r.from.categories, writable: r.writable !== false, alignRule: r.from.alignment ?? null, channels: r.from.channels ?? {}, pluginSettings: r.from.plugin_settings ?? {} });
    // the folder's labels and limits, for expressions and checks
    void labelsChanged();
    cfg.widgets = r.from.widgets.map((w) => widgetFrom(w, r.dir ?? ''));
    cfg.icons = r.from.icons ?? [];
    await Promise.all([refreshRecipes(), loadCheckSets()]);
    // tabs that came back before the library was read; those still coming back get theirs at the end
    if (!sessionBusy) await lateRecipes();
    if (state.file) void loadEvents();
    // plugins the folder shares wait for your OK (Settings › Plugins)
    await readPlugins();
    const waiting = pluginsState.list.filter((p) => p.status.state === 'untrusted').length;
    if (waiting) note(`This folder shares ${waiting === 1 ? 'a plugin' : `${waiting} plugins`}. It won't load until you trust the folder in Settings › Plugins.`);
    return true;
  } catch (e) {
    if (folder !== settings.folder) return false;
    note(`Couldn't read the folder's configuration: ${e}`);
    return false;
  }
}

/** A widget the core read from a folder, as the app keeps widgets (code from a folder asks before it runs). */
function widgetFrom(w: Record<string, unknown>, dir: string): CustomWidget {
  const out: CustomWidget = { id: `fw_${w.id}`, name: String(w.name), shared: dir };
  for (const k of ['icon', 'svg', 'code', 'by'] as const) if (typeof w[k] === 'string') out[k] = w[k] as string;
  if (Array.isArray(w.angle)) out.angle = [Number(w.angle[0]), Number(w.angle[1])];
  if (Array.isArray(w.inputs) && w.inputs.length) out.inputs = w.inputs as CustomWidget['inputs'];
  if (Array.isArray(w.params) && w.params.length) out.params = w.params as CustomWidget['params'];
  return out;
}

/** The recording patterns Share asks git to leave out: the file types in the folder that open as recordings. */
function recordingPatterns(): string[] {
  const exts = new Set<string>();
  const walk = (e: FolderEntry | null) => {
    for (const c of e?.children ?? []) {
      if (c.dir) walk(c);
      else if (c.openable !== false && /\.[a-z0-9]+$/i.test(c.name) && c.name !== '.gitignore') exts.add(c.name.slice(c.name.lastIndexOf('.')).toLowerCase());
    }
  };
  walk(ui.folder);
  return [...exts].sort().map((x) => `*${x}`);
}

async function shareOpen(): Promise<void> {
  if (!settings.folder) return void note('Open a folder first: Share writes into the folder Explorer shows.');
  Object.assign(shareDlg, { open: true, busy: true, error: '', done: '', rows: [], problems: [], pick: {}, showSame: false });
  await shareScan();
}

/** Reads the folder against what you have; each row gets its default choice (kept for rows still there). */
async function shareScan(): Promise<void> {
  shareDlg.busy = true;
  try {
    const r = await invoke<{ rows: ShareRow[]; problems: Problem[]; writable: boolean; git: boolean }>('config_scan', { folder: settings.folder, own: ownConfig() });
    const was = shareDlg.pick;
    shareDlg.pick = {};
    for (const row of r.rows) shareDlg.pick[rowKey(row)] = rowKey(row) in was && choices(row, r.writable).some((c) => c.value === was[rowKey(row)]) ? was[rowKey(row)] : defaultPick(row);
    Object.assign(shareDlg, { rows: r.rows, problems: r.problems, writable: r.writable, git: r.git });
  } catch (e) {
    shareDlg.error = `Couldn't read ${settings.folder}: ${e}`;
  } finally {
    shareDlg.busy = false;
  }
}

/** Apply: writes the rows set to Share, takes the rows set to Use. */
async function shareApply(): Promise<void> {
  const keys = (p: string) => shareDlg.rows.filter((r) => shareDlg.pick[rowKey(r)] === p).map(rowKey);
  const [mine, theirs] = [keys('share'), keys('use')];
  const pluginRows = (p: string) => shareDlg.rows.filter((r) => r.kind === 'plugin-settings' && shareDlg.pick[rowKey(r)] === p).map((r) => r.name);
  Object.assign(shareDlg, { busy: true, error: '', done: '' });
  try {
    const parts: string[] = [];
    if (mine.length) {
      const written = await invoke<string[]>('config_share', { folder: settings.folder, own: ownConfig(), keys: mine });
      await useFolders(pluginRows('share'));
      parts.push(written.length ? `Wrote ${written.length} file${written.length === 1 ? '' : 's'} to .tlmbench/` : 'The folder already had what you picked');
      if (shareDlg.git && shareDlg.ignore && written.length) {
        const added = await invoke<string[]>('config_gitignore', { folder: settings.folder, lines: recordingPatterns() });
        if (added.length) parts.push(`added ${added.join(', ')} to .gitignore`);
      }
    }
    if (theirs.length) {
      const got = await invoke<{ from: { categories: Record<string, unknown>[]; widgets: Record<string, unknown>[]; alignment?: AlignRule | null; channels?: Record<string, ChannelShared> }; views: { file: string; view: Workspace }[]; taken: string[] }>('config_pull', { folder: settings.folder, own: ownConfig(), keys: theirs });
      await takePulled(got);
      await useFolders(pluginRows('use'));
      parts.push(`took ${theirs.length} from the folder`);
    }
    shareDlg.done = parts.join('; ') + '.';
    await configUse();
    await shareScan();
  } catch (e) {
    shareDlg.error = `${e}`;
    if (mine.length) shareDlg.writable = false;
  } finally {
    shareDlg.busy = false;
  }
}

/** The settings-owned objects Use the folder's brought back: categories (the folder's win an id), widgets and layouts. */
async function takePulled(got: { from: { categories: Record<string, unknown>[]; widgets: Record<string, unknown>[]; alignment?: AlignRule | null; channels?: Record<string, ChannelShared> }; views: { file: string; view: Workspace }[] }): Promise<void> {
  const taken = Object.keys(got.from.channels ?? {});
  if (taken.length && settings.folder) {
    cfg.channels = got.from.channels!;
    const disp = { ...settings.chdisp };
    for (const n of taken) {
      if (!disp[n]) continue;
      const { color: _c, width: _w, dash: _d, step: _s, ...rest } = disp[n];
      if (Object.keys(rest).length) disp[n] = rest;
      else delete disp[n];
    }
    setSetting('chdisp', disp);
    const left = (settings.chMine[settings.folder] ?? []).filter((n) => !taken.includes(n));
    const all = { ...settings.chMine };
    if (left.length) all[settings.folder] = left;
    else delete all[settings.folder];
    setSetting('chMine', all);
  }
  if (got.from.alignment && settings.folder) setSetting('alignRules', { ...settings.alignRules, [settings.folder]: got.from.alignment });
  if (got.from.categories.length) {
    const cats = [...settings.eventCats];
    for (const c of got.from.categories) {
      const next = { id: String(c.id), name: String(c.name), color: String(c.color), chart: c.show_on_charts !== false };
      const i = cats.findIndex((x) => x.id === next.id);
      if (i >= 0) cats[i] = next;
      else cats.push(next);
    }
    setSetting('eventCats', cats);
  }
  if (got.from.widgets.length) {
    const list = settings.customWidgets.filter((w) => !got.from.widgets.some((n) => `sw_${n.id}` === w.id));
    setSetting('customWidgets', [...list, ...got.from.widgets.map((w) => ({ ...widgetFrom(w, cfg.dir ?? settings.folder), id: `sw_${w.id}` }))]);
  }
  for (const v of got.views) if (isWorkspace(v.view)) storeWs(v.view);
  await Promise.all([refreshRecipes(), loadCheckSets()]);
  if (state.file) await loadEvents();
}

/** Export…: the same files, written to a folder you choose (a read-only folder can't be shared to). */
async function shareExport(): Promise<void> {
  const dir = await openDialog({ directory: true, multiple: false, title: 'Choose where to write the .tlmbench folder' });
  if (typeof dir !== 'string') return;
  try {
    const written = await invoke<string[]>('config_export', { out: dir, own: ownConfig() });
    shareDlg.done = `Wrote ${written.length} file${written.length === 1 ? '' : 's'} to ${dir}. Put the folder next to the recordings as .tlmbench, or use --config.`;
  } catch (e) {
    shareDlg.error = `Couldn't export to ${dir}: ${e}`;
  }
}

/** Keeps the app's own settings where `tlmbench config export` finds them (when they change). */
let mirrorTimer = 0;
function mirrorConfig(): void {
  clearTimeout(mirrorTimer);
  mirrorTimer = window.setTimeout(() => void invoke('config_mirror', { own: ownConfig() }).catch(() => {}), 1500);
}

/** A new, empty layout, opened in a tab. */
function newWs(raw: string): string | null {
  const name = raw.trim();
  const err = nameError(name);
  if (err) return err;
  storeWs({ schema: 1, name, panes: [{ channels: [] }] });
  void openWs(name);
  return null;
}

/** A tab's building state from the core's progress (null once read to the end). */
function buildingOf(p: Progress): TabData['building'] {
  return p.done >= p.total ? null : { done: p.done, total: p.total, until: p.builtUntil != null ? BigInt(p.builtUntil) : null };
}

/** A file's own progress where it is one of a tab's several files: the core's build of the tab waits for that file's
 *  build, saying nothing meanwhile, so the tab takes it from the file (counted over the tab's files as the core counts
 *  them) and never goes back (rc.4: the tab kept its first file's percentage from when it became a tab of two). */
function memberProgress(file: number, p: Progress): void {
  const groups = new Set<OpenFile>();
  for (const t of tabs.list) {
    const f = fileOf(t.key);
    if (f?.members?.some((m) => m.id === file)) groups.add(f);
  }
  for (const g of groups) {
    const ms = g.members!;
    const k = ms.findIndex((m) => m.id === file);
    const total = ms.reduce((a, m) => a + m.info.samples, 0);
    const before = ms.slice(0, k).reduce((a, m) => a + m.info.samples, 0);
    const n = ms[k].info.samples;
    const done = before + Math.floor((Math.min(p.done, p.total) * n) / Math.max(1, p.total));
    const now = state.file === g ? state.building : [...tabData.values()].find((d) => d.file === g)?.building;
    // only forward, and only while the tab is still building (the core's own progress wins for the files after it)
    if (!now || done <= now.done) continue;
    onProgress(g.id, { done, total, builtUntil: null, error: null });
  }
}

let progressRefresh = 0;
function onProgress(file: number, p: Progress): void {
  if (p.error) {
    const t = tabs.list.find((t) => fileOf(t.key)?.id === file);
    note(`Couldn't read ${t ? nameOf(t.path) : 'a file'} to the end: ${p.error}`);
    return;
  }
  const done = p.done >= p.total;
  const building = buildingOf(p);
  // tabs behind keep their file's progress for when they come to the front
  for (const t of tabs.list) {
    const d = tabData.get(t.key);
    if (t.key !== tabs.active && d?.file.id === file) d.building = building;
  }
  if (state.file?.id !== file) return void memberProgress(file, p);
  state.building = building;
  if (!done) ui.perf = `Reading ${Math.floor((100 * p.done) / Math.max(1, p.total))}%`;
  // new summaries: fill in the panes (at most four times a second)
  const now = performance.now();
  if (done || now - progressRefresh > 250) {
    progressRefresh = now;
    // what was just read is in memory: exact views of it come quickly, with no coarse one first
    state.ovStale = true;
    void requestView('exact');
    if (done && state.A != null && state.B != null) void refreshMeasure();
    else if (done) schedulePaneStats();
  }
  scheduleDraw();
}

/** Explorer's Open folder: the native picker, then the folder's recordings listed (it is only read). */
async function chooseFolder(): Promise<void> {
  let path: string | string[] | null;
  try {
    path = await openDialog({ directory: true, multiple: false });
  } catch (e) {
    // a browser that has the folder picker but refuses it here (a setting, or an organization's policy): say so, and
    // from now on offer what a browser with no picker does
    if (ui.browserOnly) {
      ui.canFolder = false;
      note("This browser doesn't allow opening folders here (a browser setting or your organization's policy). Open files instead, or drop them on the page.");
    } else note(`Couldn't open the folder: ${e}`);
    return;
  }
  if (typeof path === 'string') await showFolder(path);
}

/** Lists folder `path` in Explorer; a different folder brings its own session (the current one is kept for later). */
async function showFolder(path: string): Promise<void> {
  asked = path;
  if (switching || settings.folder !== path) return switchSession(path, () => listFolder(path));
  await listFolder(path);
}

/** The folder the core watches for new and removed files (D-ui-02). */
let watching = '';
// a plugin built again, added or removed in a plugins folder: the core read them again (hot reload); Settings follows
void listen('plugins-changed', () => {
  void readPlugins().then(() => {
    fileStatsStale();
    note('Plugins changed on disk: read them again.');
  });
});

// another window's Settings chose something for a plugin
void listen<{ from: string }>('plugin-choices', (e) => {
  if (e.payload.from !== WINDOW) choicesChanged();
});

void listen<{ path: string }>('folder-changed', (e) => {
  if (e.payload.path === settings.folder && ui.folder) void listFolder(settings.folder);
});

// a folder of many files takes a while to list: Explorer says so, with the count found so far (Windows test plan 2.1)
// (counted from the start: the notice shows the latest count when it appears)
const found = { path: '', files: 0 };
void listen<{ path: string; files?: number; done?: boolean }>('folder-listing', (e) => {
  if (e.payload.files == null || e.payload.path !== found.path) return;
  found.files = e.payload.files;
  if (ui.listing?.path === found.path) ui.listing.files = found.files;
});

const forFiles = (d: FolderEntry | null, f: (e: FolderEntry) => void): void => d?.children.forEach((c) => (c.dir ? forFiles(c, f) : f(c)));

/** What `folder_sniff` said of a file's first bytes (binary, text, or null: unreadable), with the size it had then. */
const sniffed = new Map<string, { bytes: number; binary: boolean | null }>();
/** Files waiting to be looked into, and whether a batch is out. */
const sniffWait = new Set<string>();
let sniffing = false;

function sniffApply(e: FolderEntry, binary: boolean | null): void {
  e.sniff = false;
  // binary: the descriptor form opens for it; text: hidden like other files the app can't open; unreadable: listed,
  // and opening it says why
  if (binary) e.needsDescriptor = true;
  else if (binary === false) e.openable = false;
}

/** Looks into the listed files Explorer shows that nothing names yet (a listing opens no file, so a big folder lists as
 *  fast as the system's file manager; Windows, Dec 3): in the background, 48 files a request, one request at a time. */
async function sniffFiles(paths: string[]): Promise<void> {
  for (const p of paths) if (!sniffed.has(p)) sniffWait.add(p);
  if (sniffing) return;
  sniffing = true;
  try {
    while (sniffWait.size) {
      const batch = [...sniffWait].slice(0, 48);
      batch.forEach((p) => sniffWait.delete(p));
      const got = await invoke<(boolean | null)[]>('folder_sniff', { paths: batch }).catch(() => batch.map(() => null));
      const at = new Map<string, FolderEntry>();
      forFiles(ui.folder, (e) => e.sniff && at.set(e.path, e));
      batch.forEach((p, k) => {
        const e = at.get(p);
        if (!e) return;
        sniffed.set(p, { bytes: e.bytes, binary: got[k] ?? null });
        sniffApply(e, got[k] ?? null);
      });
    }
  } finally {
    sniffing = false;
  }
}

/** The folder that is listed and whose `.tlmbench/` is read ('': none yet). */
let folderRead = '';
/** The folder last asked for: an earlier one that answers after it (a slow drive) isn't wanted any more. */
let asked = '';

/** A browser tab holds the files and `.tlmbench/` of the folder it read last: after one that isn't wanted, the open one's again. */
async function listAgain(): Promise<void> {
  if (ui.browserOnly && ui.folder?.path === asked) await listFolder(asked);
}

async function listFolder(path: string): Promise<void> {
  if (ui.folder?.path !== path) folderRead = '';
  // a refresh of the folder shown, while another is on its way, doesn't call that one off
  if (!switching) asked = path;
  if (ui.listing?.path !== asked) ui.listing = null;
  const open = settings.folder === path;
  // another folder was opened since, or this one was taken out of Explorer
  const unwanted = () => asked !== path || (open && settings.folder !== path);
  // only a listing that takes a moment shows (a quick one, or a refresh, would flash)
  if (asked === path) Object.assign(found, { path, files: 0 });
  const said = setTimeout(() => unwanted() || (ui.listing = { path, name: baseName(path), files: found.files }), 250);
  try {
    const got = await invoke<FolderEntry>('list_folder', { path });
    if (unwanted()) return await listAgain();
    ui.folder = got;
    // what was learnt of a file's bytes holds while its size does (a refresh doesn't look again)
    forFiles(ui.folder, (e) => {
      const known = e.sniff ? sniffed.get(e.path) : undefined;
      if (known && known.bytes === e.bytes) sniffApply(e, known.binary);
    });
    if (settings.folder !== path) {
      setSetting('folder', path);
      setSetting('exExpanded', ui.folder.children.filter((c) => c.dir).map((c) => c.path));
      // a different folder lists everything: "only the open files" would hide all of it
      setSetting('exOnlyOpen', false);
    }
    if (settings.recentFolders[0] !== path) setSetting('recentFolders', [path, ...settings.recentFolders.filter((f) => f !== path)].slice(0, 6));
    // new and removed files show without asking (the core watches the folder; Refresh lists it by hand)
    if (watching !== path) {
      watching = path;
      void invoke('watch_folder', { path }).catch(() => (watching = ''));
    }
    // the views shared in it count under Explorer's .tlmbench row and fill Layouts; its other shared objects are read too
    void loadShared().catch(() => settings.folder === path && (ui.shared = []));
    void configUse().then((read) => {
      if (!read || settings.folder !== path) return;
      folderRead = path;
      return lateReports();
    });
  } catch (e) {
    if (unwanted()) return await listAgain();
    ui.folder = null;
    setSetting('folder', '');
    note(`Couldn't list ${path}: ${e}`);
  } finally {
    clearTimeout(said);
    if (ui.listing?.path === path) ui.listing = null;
  }
}

/** Closes every tab and its file: the panes empty, the folder stays listed. */
async function closeAll(): Promise<void> {
  const files = [...new Set(tabs.list.filter((t) => !t.ws && !t.live && !noFile(t)).map((t) => t.path))];
  const front = frontTab()?.path;
  late = null;
  for (const t of [...tabs.list]) await closeTab(t.key);
  if (files.length)
    note(`Closed ${files.length === 1 ? nameOf(files[0]) : `${files.length} files`}.`, () =>
      void (async () => {
        for (const f of files) await openPath(f);
        if (front) actions.showTab(tabs.list.find((t) => t.path === front && !t.ws)?.key ?? tabs.active);
      })(),
    );
}

/** No tab: the window as at launch. */
function emptyWindow(): void {
  ui.report = null;
  ui.fileStats = false;
  closePlay();
  freeLayers();
  Object.assign(state, { file: null, building: null, A: null, B: null, history: [], future: [] });
  stack.panes = [];
  stack.colors = {};
  Object.assign(ui, { file: '', path: '', channels: [], range: '', span: '', pointer: '', canBack: false, cursors: false, anyCursor: false, perf: '', slots: [] });
  $('empty').hidden = false;
  renderPanes();
  renderOverviewHead();
  void refreshMeasure();
}

async function chooseFile(): Promise<void> {
  // any file: one that nothing reads yet (a binary log) goes on to the descriptor form, as a drop does (R7, Nov 23)
  const picked = await openDialog({ multiple: true });
  const paths = typeof picked === 'string' ? [picked] : Array.isArray(picked) ? picked : [];
  if (paths.length) await openWithImport(paths);
}

// ---------- CSV import: the dialog on a first open, the core's profile after ----------

/** Files that need no dialog (a profile for their header is saved, or they aren't CSV): opened once the dialog is done. */
let importDirect: string[] = [];
/** Open together's files, in their order, while the import dialog asks about the new headers among them. */
let importTogether: string[] | null = null;
/** A file whose import settings are being changed again: it reopens with them. */
let importRedo: string | null = null;

/** Opens files the user chose (Explorer, Open…, a drop). A CSV whose header has no saved profile asks first. */
async function openWithImport(paths: string[], importOnly = false): Promise<void> {
  // files already in a tab only come to the front (Import all opens nothing)
  const fresh = paths.filter((p) => !tabs.list.some((t) => t.path === p && !t.ws));
  if (!importOnly) for (const p of paths) if (!fresh.includes(p)) await openPath(p);
  paths = fresh;
  if (!paths.length) return;
  let found: Inspected[];
  try {
    found = await invoke<Inspected[]>('import_inspect', { paths });
  } catch {
    for (const p of paths) await openPath(p);
    return;
  }
  const direct: string[] = [];
  const groups = new Map<string, { paths: string[]; i: Inspected }>();
  for (const f of found) {
    if (!f.inspection || f.found.exact) direct.push(f.path);
    else {
      const g = groups.get(f.inspection.header_key);
      if (g) g.paths.push(f.path);
      else groups.set(f.inspection.header_key, { paths: [f.path], i: f });
    }
  }
  if (!groups.size) {
    if (!importOnly) for (const p of direct) await openPath(p);
    else note(`${paths.length === 1 ? 'It has' : 'All have'} import settings already. Open ${paths.length === 1 ? 'it' : 'them'} from Explorer.`);
    return;
  }
  importDirect = importOnly ? [] : direct;
  importRedo = null;
  Object.assign(imp, { jobs: [...groups.values()].map((g) => makeJob(g.paths, g.i.inspection!, g.i.found.near)), sel: 0, bad: [], error: '', busy: false, open: true, where: importOnly ? 'none' : settings.importWhere });
}

/** Open together, asking first about CSVs whose header has no import settings (owner, Dec 3: five files opened with
 *  detected settings and no dialog): the dialog has a page for each new header, and the tab opens when it is done. */
async function openTogetherAsking(paths: string[]): Promise<void> {
  if (!paths.length) return;
  let found: Inspected[];
  try {
    found = await invoke<Inspected[]>('import_inspect', { paths });
  } catch {
    return openTogether(paths);
  }
  const groups = new Map<string, { paths: string[]; i: Inspected }>();
  for (const f of found) {
    if (!f.inspection || f.found.exact) continue;
    const g = groups.get(f.inspection.header_key);
    if (g) g.paths.push(f.path);
    else groups.set(f.inspection.header_key, { paths: [f.path], i: f });
  }
  if (!groups.size) return openTogether(paths);
  importDirect = [];
  importRedo = null;
  importTogether = paths;
  Object.assign(imp, { jobs: [...groups.values()].map((g) => makeJob(g.paths, g.i.inspection!, g.i.found.near)), sel: 0, bad: [], error: '', busy: false, open: true, where: paths.length > 1 ? 'shared' : 'tabs' });
}

/** The import dialog again for a file that has settings: they are filled in; saving reopens the file with them. */
async function importAgain(path: string): Promise<void> {
  let f: Inspected | undefined;
  try {
    f = (await invoke<Inspected[]>('import_inspect', { paths: [path] }))[0];
  } catch {
    f = undefined;
  }
  if (!f?.inspection) return note(`${nameOf(path)} has no import settings: they are for CSV, HDF5 and MAT files.`);
  const job = makeJob([path], f.inspection, f.found.near);
  if (f.found.exact) applyProfile(job, f.found.exact, 'its saved settings');
  importDirect = [];
  importRedo = path;
  Object.assign(imp, { jobs: [job], sel: 0, bad: [], error: '', busy: false, open: true, where: 'tabs' });
}

const headerOf = (job: Job) => job.insp.columns.map((c) => c.source);

async function importGo(): Promise<void> {
  if (imp.busy) return;
  imp.busy = true;
  imp.error = '';
  try {
    for (const job of imp.jobs) await invoke('profile_save', { header: headerOf(job), profile: toProfile(job) });
    fileStatsStale();
  } catch (e) {
    imp.busy = false;
    imp.error = `Couldn't save the settings: ${e}`;
    return;
  }
  const together = importTogether;
  importTogether = null;
  // Open together's: every file it was given, in its order, not only the ones the dialog asked about
  const paths = together ?? imp.jobs.flatMap((j) => j.paths);
  const where = imp.where;
  const redo = importRedo;
  const direct = together ? [] : importDirect;
  imp.open = false;
  imp.busy = false;
  setSetting('importWhere', where);
  if (redo) {
    // the same file with its new settings: close its tabs and open it again
    const front = frontTab()?.path === redo;
    for (const t of tabs.list.filter((t) => t.path === redo && !t.ws)) await closeTab(t.key);
    await openPath(redo);
    if (!front) ui.note = '';
    return;
  }
  for (const p of direct) await openPath(p);
  if (where === 'tabs') for (const p of paths) await openPath(p);
  else if (where === 'shared' || (where === 'current' && !state.file)) await openTogether(paths);
  else if (where === 'current') for (const p of paths) await addToTab(p);
  else {
    // Explorer only: the settings are kept and nothing opens. The files show in Explorer when they are in its folder
    // (their own folder is listed when no folder or tab is open); otherwise the settings are saved for their next open.
    const who = paths.length === 1 ? nameOf(paths[0]) : `${paths.length} files`;
    if (!ui.folder && !tabs.list.length) {
      const dir = paths[0].replace(/[\\/][^\\/]*$/, '');
      if (dir) await showFolder(dir);
    }
    const shown = ui.folder && paths.every((p) => p.startsWith(ui.folder!.path));
    note(shown ? `Added ${who} to Explorer. ${paths.length === 1 ? 'It opens' : 'They open'} with these settings, without asking.` : `Saved the import settings for ${who}. ${paths.length === 1 ? 'It opens' : 'They open'} without asking from now on.`);
  }
}

function importCancel(): void {
  imp.open = false;
  importDirect = [];
  importTogether = null;
  importRedo = null;
}


// ---------- Format descriptors: the form on a binary file nothing claims ----------

let dscSeq = 0;

/** Loads a known descriptor into the form for editing (a copy of it). */
function dscLoad(k: Known): void {
  dsc.d = normalizeDescriptor(k.descriptor);
  if (!dsc.d.files.length) dsc.d.files = [namePattern(nameOf(dsc.path))];
  Object.assign(dsc, { pick: k.path, pickShared: k.shared, autoSize: false, found: null, base: JSON.stringify(editing()) });
}

/** The folder's shared descriptor the form's one stands for: the one picked, or the one your copy (same id) is of. */
function dscFolders(): Known | undefined {
  const picked = dsc.known.find((x) => x.path === dsc.pick);
  return picked && dsc.known.find((x) => x.shared && x.id === picked.id);
}

/** The form for a file: the descriptor that names it (or `base`), else a new one made for it. */
async function dscOpenForm(path: string, base?: string): Promise<void> {
  let known: Known[] = [];
  try {
    known = await invoke<Known[]>('descriptor_list', { path });
  } catch {
    known = [];
  }
  Object.assign(dsc, { open: true, path, known, pv: null, pvD: null, error: '', found: null, confirmShare: false, busy: false });
  const k = known.find((x) => (base ? x.path === base : x.claims));
  if (k) dscLoad(k);
  else Object.assign(dsc, { d: blankFor(path), pick: '', pickShared: false, autoSize: true, sizeFloor: 1 });
  if (!k) dsc.base = JSON.stringify(editing());
}

/** Closes the form; edits not saved are thrown away only when the person says so. */
async function dscClose(): Promise<void> {
  if (dsc.open && dsc.base && JSON.stringify(editing()) !== dsc.base) {
    const go = await ask('Your changes to this descriptor are not saved.', { title: 'Discard the changes?', okLabel: 'Discard', cancelLabel: 'Keep editing', kind: 'warning' }).catch(() => true);
    if (!go) return;
  }
  dsc.open = false;
}

/** Use the folder's: drops your copy of the folder's descriptor (saving the folder's as yours keeps no copy), so the
 *  folder's opens the files again and its changes are seen (owner, Dec 3). */
async function dscUseFolders(): Promise<void> {
  const folders = dscFolders();
  if (!folders || dsc.busy) return;
  dsc.busy = true;
  try {
    await invoke<Known>('descriptor_save', { descriptor: folders.descriptor, replace: null, shadow: folders.path });
    dsc.known = await invoke<Known[]>('descriptor_list', { path: dsc.path });
    const now = dsc.known.find((x) => x.path === folders.path);
    if (now) dscLoad(now);
    if (settings.folder && dsc.path.startsWith(settings.folder)) await listFolder(settings.folder);
  } catch (e) {
    dsc.error = `Couldn't use the folder's descriptor: ${e}`;
  } finally {
    dsc.busy = false;
  }
}

function dscPick(path: string): void {
  const k = dsc.known.find((x) => x.path === path);
  if (k) dscLoad(k);
  else Object.assign(dsc, { pick: '', pickShared: false, found: null, d: { ...blankFor(dsc.path), name: dsc.d.name, files: dsc.d.files }, autoSize: true, sizeFloor: 1 });
}

/** Asks the core to decode the file's first records through the form's descriptor (the latest answer wins). */
async function dscPreview(): Promise<void> {
  const seq = ++dscSeq;
  if (dsc.autoSize) dsc.d.record_size = Math.max(dsc.sizeFloor, fieldsEnd(dsc.d));
  try {
    const sent = editing();
    const pv = await invoke<Preview>('descriptor_preview', { path: dsc.path, descriptor: sent });
    if (seq === dscSeq) Object.assign(dsc, { pv, pvD: sent });
  } catch (e) {
    if (seq === dscSeq) dsc.pv = { toml: '', problem: String(e), error: null, rows: [], stride: 0, start: 0, skipped: 0, bad_checks: 0, checked: false, hex_at: 0, hex: [] };
  }
}

/** Find frames: a sync word and frame length that repeat in the file make it packets. */
async function dscFind(): Promise<void> {
  let f: Frames | null = null;
  try {
    f = await invoke<Frames | null>('descriptor_find_frames', { path: dsc.path });
  } catch {
    f = null;
  }
  dsc.found = f ?? false;
  if (!f) return;
  const d = dsc.d;
  d.packets = { checksum: 'none', compression: 'none', ...d.packets, sync: f.sync, header_size: Math.max(d.packets?.header_size ?? 2, f.sync.length / 2) };
  d.header_size = f.start;
  dsc.autoSize = false;
  d.record_size = Math.max(1, f.stride - d.packets.header_size - checkSize(d));
}

/** Save: the descriptor goes to the app cache (never beside the data). */
async function dscSave(): Promise<Known | null> {
  if (dsc.busy) return null;
  dsc.busy = true;
  dsc.error = '';
  try {
    const descriptor = editing();
    // an edit to a folder's descriptor is saved as your copy of it, under its id: yours opens the files from then on,
    // and the folder's file is left as it is until Share (owner, Dec 3: the edit didn't stick, the folder's won)
    const picked = dsc.known.find((x) => x.path === dsc.pick);
    const folders = dscFolders();
    const was = picked ? (dsc.known.find((x) => !x.shared && x.id === picked.id)?.id ?? null) : null;
    let k = await invoke<Known>('descriptor_save', { descriptor, replace: was, shadow: folders?.path ?? null });
    // Open needs the file's name among the names it claims
    const listed = await invoke<Known[]>('descriptor_list', { path: dsc.path });
    if (!listed.find((x) => x.path === k.path)?.claims) {
      descriptor.files = [...descriptor.files, nameOf(dsc.path)];
      dsc.d.files = descriptor.files;
      k = await invoke<Known>('descriptor_save', { descriptor, replace: k.id, shadow: folders?.path ?? null });
    }
    dsc.known = await invoke<Known[]>('descriptor_list', { path: dsc.path });
    Object.assign(dsc, { pick: k.path, pickShared: k.shared, base: JSON.stringify(editing()) });
    // the folder's files that this descriptor now names stop asking for one
    if (settings.folder && dsc.path.startsWith(settings.folder)) await listFolder(settings.folder);
    return k;
  } catch (e) {
    dsc.error = `Couldn't save the descriptor: ${e}`;
    return null;
  } finally {
    dsc.busy = false;
  }
}

/** Open: saves the descriptor, then opens the file through it. */
async function dscOpen(): Promise<void> {
  const k = await dscSave();
  if (!k) return;
  dsc.open = false;
  const path = dsc.path;
  await openPath(path);
}

/** Share…, once confirmed: writes the descriptor into the file's folder, the one write beside the data. */
async function dscShareGo(): Promise<void> {
  dsc.confirmShare = false;
  try {
    // an edit to the folder's descriptor writes over its file, and your copy of it goes
    const out = await invoke<string>('descriptor_share', { path: dsc.path, descriptor: editing(), over: dscFolders()?.path ?? null });
    dsc.known = await invoke<Known[]>('descriptor_list', { path: dsc.path }).catch(() => dsc.known);
    const now = dsc.known.find((x) => x.path === out);
    if (now) Object.assign(dsc, { pick: now.path, pickShared: true });
    dsc.base = JSON.stringify(editing());
    note(`Shared as ${out.split(/[\\/]/).slice(-3).join('/')}. Anyone who opens this folder decodes these files the same way.`);
  } catch (e) {
    dsc.error = `Couldn't share the descriptor: ${e}`;
  }
}


// ---------- Export data… and Save the view as an image… ----------

/** What an export of the front tab is named: its file, or for a tab of several files the tab's name ("flight-1 + flight-2";
 *  owner, Nov 16), with what file names can't hold replaced. */
function exportBase(f: OpenFile): string {
  const own = nameOf(f.info.path).replace(/\.[^.]*$/, '') + (f.info.part ? `.${f.info.part}` : '');
  const tab = f.members && f.members.length > 1 ? frontTab()?.name : null;
  return (tab && !frontTab()?.ws ? tab : own).replace(/[\\/:*?"<>|]+/g, '-').trim() || own;
}

/** What the front tab shows, for Export data…: its channels, the time view, the cursors and the whole recording. */
function exportContext(): ExportContext | null {
  const f = state.file;
  if (!f) return null;
  const named = (c: number): [number, string] => [c, f.info.channels[c].name];
  const inPanes = [...new Set(stack.panes.flatMap((p) => p.channels))].filter((c) => c < f.info.channels.length);
  return {
    base: exportBase(f),
    tab: inPanes.map(named),
    all: f.info.channels.map((_, c) => named(c)),
    view: [state.t0, state.t1],
    cursors: state.A != null && state.B != null ? (state.A < state.B ? [state.A, state.B] : [state.B, state.A]) : null,
    whole: [f.first, f.last + 1n],
    samples: f.info.samples,
  };
}

// ---------- Derived channels: Derive…, Edit recipe…, Remove ----------

const dedupe = (names: string[]) => [...new Set(names)];
const autoSymbol: Record<string, string> = { diff2: '−', ratio: '÷', prod: '×', sum2: '+' };

/** The expression a template gives for the channels the dialog starts from. */
function fillTemplate(expr: string): string {
  const [a, b] = derive.base;
  const A = a ? quoteName(a.name) : 'X';
  const B = b ? quoteName(b.name) : 'B';
  // in one pass: a name can hold these letters itself ("Phase A")
  return expr.replace(/\b[XAB]\b/g, (x) => (x === 'B' ? B : A));
}

function autoName(id: string): string {
  const [a, b] = derive.base;
  const T = derive.base.length === 2 ? TEMPLATES2 : TEMPLATES;
  const t = T.find((x) => x.id === id);
  if (!t) return '';
  if (a && b) return `${a.name} ${autoSymbol[id] ?? '+'} ${b.name}`;
  if (id === 'custom') return a ? `${a.name} derived` : 'Derived';
  return `${a ? `${a.name} ` : ''}${t.label.replace(/ \(.*\)$/, '').toLowerCase()}`;
}

async function refreshRecipes(): Promise<void> {
  recipes.list = await invoke<Recipe[]>('recipes_list');
  fileStatsLibrary(recipes.list);
}

let deriveCheckToken = 0;
let deriveCheckTimer = 0;

/** Checks the expression against the open file, a moment after typing stops: the mistake and where, or a preview. */
function deriveCheckSoon(): void {
  clearTimeout(deriveCheckTimer);
  derive.status = { ok: false, text: 'Checking…', pending: true };
  deriveCheckTimer = window.setTimeout(() => void deriveCheck(), 150);
}

async function deriveCheck(): Promise<void> {
  const f = state.file;
  const expr = derive.expr;
  const token = ++deriveCheckToken;
  if (!f) return;
  const r = await invoke<{ preview: { samples: number; values: number; min: number | null; max: number | null; number: number | null } | null; error: { msg: string; at: number } | null }>('derive_check', { file: f.id, expr, prefixes: f.members ? prefixesOf(f) : null }).catch((e) => ({ preview: null, error: { msg: String(e), at: -1 } }));
  if (token !== deriveCheckToken) return;
  const u = derive.unit ? ` ${derive.unit}` : '';
  const sig = (x: number | null) => (x == null ? '' : +x.toPrecision(4));
  if (r.error) derive.status = { ok: false, text: `${r.error.msg}${r.error.at >= 0 ? ` (at character ${r.error.at + 1})` : ''}`, pending: false };
  else if (r.preview?.number != null) derive.status = { ok: true, text: `One number for the whole file: ${+r.preview.number.toPrecision(6)}${u}. It plots as a flat line and shows as the channel's value.`, pending: false };
  else if (r.preview && r.preview.values > 0) derive.status = { ok: true, text: `${r.preview.values.toLocaleString('en-US')} samples${r.preview.samples < f.info.samples ? ' at the start' : ''} · from ${sig(r.preview.min)} to ${sig(r.preview.max)}${u}`, pending: false };
  else derive.status = { ok: false, text: 'No values: every sample is a gap (check the window or the inputs).', pending: false };
}

function deriveTemplate(id: string): void {
  const T = derive.base.length === 2 ? TEMPLATES2 : TEMPLATES;
  const t = T.find((x) => x.id === id);
  if (!t) return;
  derive.tpl = id;
  derive.expr = fillTemplate(t.expr);
  derive.unit = t.unit(derive.base[0]?.unit ?? '');
  if (!derive.named) derive.name = autoName(id) || derive.name;
  deriveCheckSoon();
}

function deriveOpen(chs: number[]): void {
  if (!state.file) return;
  const base = chs.slice(0, 2).map((ch) => ({ name: ui.channels[ch]?.name ?? '', unit: ui.channels[ch]?.unit ?? '' }));
  Object.assign(derive, { open: true, editing: null, busy: false, base, named: false, category: 'Derived', decimals: 3, scope: 'file', error: '' });
  void refreshRecipes();
  deriveTemplate((base.length === 2 ? TEMPLATES2 : TEMPLATES)[0].id);
}

function deriveEdit(ch: number): void {
  deriveEditRecipe(ui.channels[ch]?.name ?? '');
}

/** A recipe name that isn't taken: `temp_avg copy`, `temp_avg copy 2`. */
function copyName(name: string): string {
  let copy = `${name} copy`;
  for (let n = 2; recipes.list.some((x) => x.name === copy); n++) copy = `${name} copy ${n}`;
  return copy;
}

/** Duplicate recipe…: the Derive dialog as a new recipe, prefilled with `name`'s expression, unit and category. */
function deriveDuplicate(name: string): void {
  const go = (r: Recipe) => {
    Object.assign(derive, { open: true, editing: null, busy: false, base: [], tpl: 'custom', named: true, name: copyName(r.name), expr: r.expr, unit: r.unit ?? '', category: r.category ?? 'Derived', decimals: r.decimals ?? 3, scope: r.automatic ? 'auto' : 'file', error: '' });
    deriveCheckSoon();
  };
  const r = recipes.list.find((x) => x.name === name);
  if (r) return go(r);
  void refreshRecipes().then(() => {
    const found = recipes.list.find((x) => x.name === name);
    if (found) go(found);
  });
}

/** Save as new, beside Save in Edit recipe: what the dialog shows becomes a recipe of its own (a copy name when the
 * name wasn't changed), and the recipe being edited stays as it was. */
function deriveSaveAsNew(): void {
  const was = derive.editing;
  if (was == null) return;
  const old = recipes.list.find((r) => r.name === was);
  if (!derive.name.trim() || derive.name.trim() === was) derive.name = copyName(was);
  derive.scope = derive.scope === 'keep' ? (old?.automatic ? 'auto' : 'file') : derive.scope;
  derive.editing = null;
  void deriveSubmit();
}

function deriveEditRecipe(name: string): void {
  const r = recipes.list.find((x) => x.name === name);
  const go = (r: Recipe) => {
    Object.assign(derive, { open: true, editing: r.name, busy: false, base: [], tpl: 'custom', named: true, name: r.name, expr: r.expr, unit: r.unit ?? '', category: r.category ?? 'Derived', decimals: r.decimals ?? 3, scope: 'keep', error: '' });
    deriveCheckSoon();
  };
  if (r) return go(r);
  void refreshRecipes().then(() => {
    const found = recipes.list.find((x) => x.name === name);
    if (found) go(found);
  });
}

// ---------- events ----------

/** The files of a tab that holds several (slot order), else null. */
const severalOf = (f: OpenFile | null): Member[] | null => (f?.members && f.members.length > 1 ? f.members : null);
/** What the Events panel and markers call a file of a tab. */
const fileLabel = (m: Member) => m.name || shortOf(m.path);
/** An event's id in a tab of several files: the core's, after the slot for every file but the primary (ids are per file). */
const tabEventId = (slot: number, id: string) => (slot > 1 ? `${slot}/${id}` : id);
const ownEventId = (e: TlmEvent) => ((e.slot ?? 1) > 1 ? e.id.slice(e.id.indexOf('/') + 1) : e.id);

/** A file's events on the tab's timeline: each start and end through its time map, labelled with its file (S5.6-12). */
function eventsOnTab(list: TlmEvent[], m: Member, slot: number): TlmEvent[] {
  return list.map((e) => {
    const a = mapAt(m.knots, BigInt(e.start));
    const b = mapAt(m.knots, BigInt(e.start) + BigInt(e.duration));
    return { ...e, id: tabEventId(slot, e.id), start: String(a), duration: String(b - a), file: fileLabel(m), slot };
  });
}

/** An event of the tab as its file keeps it: in its own clock, with the core's id. */
function eventInFile(e: TlmEvent, m: Member): TlmEvent {
  const a = mapAt(m.knots, BigInt(e.start), true);
  const b = mapAt(m.knots, BigInt(e.start) + BigInt(e.duration), true);
  const { file: _f, slot: _s, ...rest } = e;
  return { ...rest, id: ownEventId(e), start: String(a), duration: String(b > a ? b - a : 0n), channels: [...e.channels] };
}

/** Reads the open file's events from the core: in a tab of several files, every file's, through its time map.
 *  `keep`: an edit in progress stays open. */
async function loadEvents(keep = false): Promise<void> {
  const f = state.file;
  if (!keep) {
    events.msg = '';
    events.editing = null;
  }
  if (!f) {
    setMine([]);
    setAuto([]);
    setFileEvents([]);
    return;
  }
  try {
    const ms = severalOf(f);
    if (ms) {
      const mine: TlmEvent[] = [];
      const made: TlmEvent[] = [];
      for (const [i, m] of ms.entries()) {
        mine.push(...eventsOnTab(await invoke<TlmEvent[]>('events_list', { file: m.id }), m, i + 1));
        if (m.eventChannels?.length) made.push(...eventsOnTab(await invoke<TlmEvent[]>('file_events', { file: m.id, channels: m.eventChannels }), m, i + 1));
      }
      if (state.file !== f) return;
      setMine(mine);
      setFileEvents(made);
      // a file that left the tab takes its hidden chip with it
      const names = new Set(ms.map(fileLabel));
      if (events.hiddenFiles.some((n) => !names.has(n))) events.hiddenFiles = events.hiddenFiles.filter((n) => names.has(n));
      return;
    }
    const list = await invoke<TlmEvent[]>('events_list', { file: f.id });
    if (state.file === f) setMine(list);
    // the columns and fields marked as events make one event at each change (D-ui-12)
    const marked = f.eventChannels ?? [];
    if (!marked.length) setFileEvents([]);
    else {
      const made = await invoke<TlmEvent[]>('file_events', { file: f.id, channels: marked });
      if (state.file === f) setFileEvents(made);
    }
  } catch (e) {
    note(`Couldn't read the events: ${e}`);
  }
}

onMarksChange(() => scheduleDraw());
// a filter change is kept with the session, and is an unsaved change of a layout tab (S5.2-16)
onFiltersChange(() => (scheduleSessionSave(), markDirty()));

/** The tooltip over an event marker: name, category, start and duration (design: Events). */
let evTip: HTMLElement | null = null;
let pointerAt = { x: 0, y: 0 };
stackEl.addEventListener('pointermove', (e) => (pointerAt = { x: e.clientX, y: e.clientY }), true);
function showEventTip(hit: TlmEvent | null): void {
  if (!hit) {
    evTip?.remove();
    evTip = null;
    return;
  }
  if (!evTip) {
    evTip = document.createElement('div');
    evTip.className = 'tip evtip';
    evTip.id = 'evTip';
    document.body.append(evTip);
  }
  const span = Number(state.t1 - state.t0);
  const len = BigInt(hit.duration);
  // in a tab of several files a marker says whose event it is (S5.6-12)
  const whose = hit.file && severalOf(state.file) ? `${esc(hit.file)} · ` : '';
  evTip.innerHTML = `<b>${esc(hit.name)}</b><br>${whose}${esc(catName(hit.category))} · ${esc(readoutTime(BigInt(hit.start), span))} · ${len > 0n ? esc(duration(Number(len))) : 'instant'}${hit.note ? `<div class="evtipnote">${esc(noteStart(hit, 240, 6))}</div>` : ''}`;
  const [w, h] = [evTip.offsetWidth, evTip.offsetHeight];
  evTip.style.left = `${Math.max(8, Math.min(window.innerWidth - w - 8, pointerAt.x + 12))}px`;
  evTip.style.top = `${Math.max(8, Math.min(window.innerHeight - h - 8, pointerAt.y + 18))}px`;
}

/** The marked event the pointer time is in (an instant: within a few pixels of it). */
function eventAt(t: bigint): TlmEvent | null {
  const tol = BigInt(Math.round(Number(state.t1 - state.t0) / 250));
  return marked().find((e) => t >= BigInt(e.start) - tol && t <= BigInt(e.start) + BigInt(e.duration) + tol) ?? null;
}

/** Adds a marker at cursor A, or a range from A to B, to the open file. */
async function eventAdd(range: boolean): Promise<void> {
  const f = state.file;
  if (!f) {
    events.msg = 'Open a recording first: events are stored with a file.';
    return;
  }
  if (state.A == null || (range && state.B == null)) {
    events.msg = range ? 'Place cursors A and B first (press C, then click the chart twice).' : 'Place cursor A first (press C, then click the chart).';
    return;
  }
  events.msg = '';
  const a = range ? (state.A < state.B! ? state.A : state.B!) : state.A;
  const dur = range ? (state.B! > state.A ? state.B! - state.A : state.A - state.B!) : 0n;
  // in a tab of several files it goes to file 1, unless the selected pane shows only another file's channels
  const ms = severalOf(f);
  const slots = new Set((stack.panes[stack.sel]?.channels ?? []).map((ch) => ms?.findIndex((m) => ch >= m.first && ch < m.first + m.count) ?? -1).filter((k) => k >= 0).map((k) => k + 1));
  const slot = ms && slots.size === 1 ? [...slots][0] : 1;
  const ev: TlmEvent = { id: newId(), name: range ? 'Range' : 'Marker', start: a.toString(), duration: dur.toString(), category: settings.eventCats[0]?.id ?? '', source: 'user', channels: [], ...(ms ? { slot } : {}) };
  await eventSave(ev);
  events.editing = ms ? tabEventId(slot, ev.id) : ev.id;
}

/** Keeps an event (added or edited). */
async function eventSave(e: TlmEvent): Promise<void> {
  const f = state.file;
  if (!f) return;
  const ms = severalOf(f);
  if (ms) {
    const m = ms[(e.slot ?? 1) - 1] ?? ms[0];
    try {
      await invoke<TlmEvent[]>('event_save', { file: m.id, event: eventInFile(e, m) });
      await loadEvents(true);
      renderPanes();
    } catch (err) {
      events.msg = String(err).replace(/^Error:\s*/, '');
    }
    return;
  }
  try {
    const list = await invoke<TlmEvent[]>('event_save', { file: f.id, event: { ...e, channels: [...e.channels] } });
    if (state.file === f) setMine(list);
    renderPanes();
  } catch (err) {
    events.msg = String(err).replace(/^Error:\s*/, '');
  }
}

async function eventDelete(id: string): Promise<void> {
  const f = state.file;
  if (!f) return;
  const ms = severalOf(f);
  if (ms) {
    const e = events.list.find((x) => x.id === id);
    const m = ms[(e?.slot ?? 1) - 1];
    if (e && m) await invoke<TlmEvent[]>('event_delete', { file: m.id, id: ownEventId(e) });
    events.editing = null;
    await loadEvents(true);
    renderPanes();
    return;
  }
  const list = await invoke<TlmEvent[]>('event_delete', { file: f.id, id });
  if (state.file === f) setMine(list);
  events.editing = null;
  renderPanes();
}

/** Export… in a browser tab: the events you added to file `slot` as a download, the file a folder's `.tlmbench/events/` holds. */
async function eventsExport(slot: number): Promise<void> {
  const f = state.file;
  if (!f) return;
  try {
    const r = await invoke<{ file: string; text: string }>('events_text', { file: membersOf(f)[slot - 1]?.id ?? f.id });
    saveDownload(r.file, 'application/toml', r.text);
  } catch (e) {
    events.msg = String(e).replace(/^Error:\s*/, '');
  }
}

/** Moves an event you added to another file of the tab (the add form's file picker): the same times on the tab's
 *  timeline, kept by that file in its own clock. */
async function eventMove(id: string, slot: number): Promise<void> {
  const f = state.file;
  const ms = severalOf(f);
  const e = events.list.find((x) => x.id === id);
  const from = ms?.[(e?.slot ?? 1) - 1];
  const to = ms?.[slot - 1];
  if (!e || !from || !to || from === to) return;
  try {
    await invoke('event_save', { file: to.id, event: eventInFile({ ...e, slot }, to) });
    await invoke('event_delete', { file: from.id, id: ownEventId(e) });
    await loadEvents(true);
    events.editing = tabEventId(slot, ownEventId(e));
    renderPanes();
  } catch (err) {
    events.msg = String(err).replace(/^Error:\s*/, '');
  }
}

/** Frames an event with some context either side (an instant keeps the span in view). */
function eventShow(id: string): void {
  const e = events.list.find((x) => x.id === id);
  if (!e) return;
  const start = BigInt(e.start);
  const dur = BigInt(e.duration);
  if (dur > 0n) {
    const pad = dur / 2n + 1n;
    glideTo(start - pad, start + dur + pad);
  } else {
    const half = (state.t1 - state.t0) / 2n;
    glideTo(start - half, start + half);
  }
}

// ---------- rules and checks ----------

/** A copy of reactive state as plain data. */
const plain = <T>(x: T): T => JSON.parse(JSON.stringify(x));

/** The core's check sets. */
async function loadCheckSets(): Promise<void> {
  try {
    checks.sets = await invoke<CheckSet[]>('check_sets_list');
  } catch (e) {
    note(`Couldn't read the check sets: ${e}`);
  }
}

let checkTimer: ReturnType<typeof setTimeout> | undefined;
let checkGen = 0;
/** Runs what applies to the open file in a moment (one run for a burst of changes). */
function scheduleChecks(ms = 200): void {
  clearTimeout(checkTimer);
  checkTimer = setTimeout(() => void runChecks(), ms);
}

const layoutNow = (): string | null => tabs.list.find((t) => t.key === tabs.active)?.ws ?? null;

type CheckRunOut = { set: string; result: SetResult; events: TlmEvent[] };
/** What each file of a tab of several found, as the core gave it (in the file's own clock); `publishRuns` puts it on the
 *  tab's timeline, again whenever an alignment changes, without running anything. */
const tabRuns = new WeakMap<OpenFile, { key: string; slot: number; runs: CheckRunOut[] }[]>();
/** Where a tab's file keeps its results: its path, or for a packet file's other types the path and the type. */
const runKey = (ms: Member[], i: number) => (i > 0 && ms.slice(0, i).some((x) => x.path === ms[i].path) ? `${ms[i].path}\u0000${ms[i].part ?? i + 1}` : ms[i].path);

/** A file's result on the tab's timeline: violations and worst times through its map, channels by the tab's names. */
function resultOnTab(r: SetResult, m: Member, slot: number): SetResult {
  const at = (t: string) => String(mapAt(m.knots, BigInt(t)));
  const name = (c: string) => (slot > 1 ? `${c}·${slot}` : c);
  return { ...r, outcomes: r.outcomes.map((o) => ({ ...o, runs: o.runs.map((x) => ({ ...x, start: at(x.start), end: at(x.end) })), ...(o.at ? { at: { start: at(o.at.start), end: at(o.at.end) } } : {}), ...(o.worst_t ? { worst_t: at(o.worst_t) } : {}), channels: o.channels.map(name) })) };
}

/** Puts what every file of the tab found on its timeline: the results each file's row reads, the events they made. */
function publishRuns(f: OpenFile): void {
  const ms = f.members;
  const raw = tabRuns.get(f);
  if (!ms || !raw) return;
  const auto: TlmEvent[] = [];
  for (const r of raw) {
    const m = ms[r.slot - 1];
    if (!m) continue;
    checks.runs[r.key] = Object.fromEntries(r.runs.map((x) => [x.set, resultOnTab(x.result, m, r.slot)]));
    auto.push(...eventsOnTab(r.runs.flatMap((x) => x.events).map((e) => ({ ...e, channels: e.channels.map((c) => (r.slot > 1 ? `${c}·${r.slot}` : c)) })), m, r.slot));
  }
  if (state.file === f) setAuto(auto);
}

/** A folder run's cell asked to see its group's first violation in this file: go there once the results are in. */
function gotoFirst(path: string): void {
  const g = checks.goto;
  if (!g || g.path !== path) return;
  checks.goto = null;
  const set = checks.sets.find((s) => s.name === g.set);
  const res = checks.runs[path]?.[g.set];
  const first = set?.check
    .map((k, n) => ({ k, o: res?.outcomes[n] }))
    .filter((x) => x.k.group === g.group && places(x.o).length)
    .map((x) => places(x.o)[0])
    .sort((a, b) => (BigInt(a.start) < BigInt(b.start) ? -1 : 1))[0];
  if (first) checkShow(first.start, first.end);
}

/** Each run of the file in front's sets: when it began (performance.now) and its parts' times (ms). */
const checkPasses: { at: number; env: number; run: number; after: number }[] = [];

/** Runs the sets that apply to the file in front, or reads the results kept for its contents and their versions; the
 *  events they make join the Events list. In a tab of several files, each file's sets run on that file (S5.6-12). */
async function runChecks(): Promise<void> {
  const f = state.file;
  const gen = ++checkGen;
  if (!f) return;
  const path = f.info.path;
  if (!checks.sets.length) await loadCheckSets();
  const ms = severalOf(f);
  if (ms) {
    checks.running = events.checking = true;
    try {
      await syncExprEnv();
      const raw: { key: string; slot: number; runs: CheckRunOut[] }[] = [];
      for (const [i, m] of ms.entries()) {
        const key = runKey(ms, i);
        const names = setsFor(m.path, layoutNow()).map((s) => s.name);
        if (!names.length) {
          delete checks.runs[key];
          continue;
        }
        const runs = await invoke<CheckRunOut[]>('checks_run', { file: m.id, sets: names });
        if (gen !== checkGen || state.file !== f) return;
        raw.push({ key, slot: i + 1, runs });
      }
      tabRuns.set(f, raw);
      publishRuns(f);
      if (!raw.length) setAuto([]);
      for (const m of ms) gotoFirst(m.path);
    } catch (e) {
      note(`Couldn't run the checks: ${e}`);
    } finally {
      if (gen === checkGen) checks.running = events.checking = false;
    }
    return;
  }
  const names = setsFor(path, layoutNow()).map((s) => s.name);
  if (!names.length) {
    delete checks.runs[path];
    setAuto([]);
    return;
  }
  checks.running = events.checking = true;
  try {
    const t0 = performance.now();
    await syncExprEnv();
    const t1 = performance.now();
    const runs = await invoke<CheckRunOut[]>('checks_run', { file: f.id, sets: names });
    if (gen !== checkGen || state.file !== f) return;
    const t2 = performance.now();
    checks.runs[path] = Object.fromEntries(runs.map((r) => [r.set, r.result]));
    setAuto(runs.flatMap((r) => r.events));
    gotoFirst(path);
    // what each run cost the page, for the gates (a live tab runs its sets every couple of seconds)
    checkPasses.push({ at: t0, env: t1 - t0, run: t2 - t1, after: performance.now() - t2 });
    if (checkPasses.length > 500) checkPasses.shift();
  } catch (e) {
    note(`Couldn't run the checks: ${e}`);
  } finally {
    if (gen === checkGen) checks.running = events.checking = false;
  }
}

/** Keeps a set (a new one, or an edit; `was` is its name before) and runs everything again. */
async function checkSetSave(set: CheckSet, was: string | null, file?: string | null, layout?: string | null): Promise<string | null> {
  const name = set.name.trim();
  if (!name) return 'A set needs a name';
  if (checks.sets.some((s) => s.name === name && s.name !== was)) return `There's already a set called ${name}`;
  try {
    await invoke('check_set_save', { set: { ...structuredClone(plain(set)), name }, replacing: was });
  } catch (e) {
    return String(e);
  }
  if (was && was !== name) {
    const A = settings.checkAttach;
    const swap = (m: Record<string, string[]>) => Object.fromEntries(Object.entries(m).map(([k, v]) => [k, v.map((n) => (n === was ? name : n))]));
    setSetting('checkAttach', { files: swap(A.files), layouts: swap(A.layouts) });
  }
  // a new set made while a file is open runs on it from the start, unless the person unticked This file (owner, Dec 1)
  if (!was && file && !set.runs_on_any_file) {
    const A = settings.checkAttach;
    setSetting('checkAttach', { ...A, files: { ...A.files, [file]: [...new Set([...(A.files[file] ?? []), name])] } });
  }
  if (!was && layout && !set.runs_on_any_file) {
    const A = settings.checkAttach;
    setSetting('checkAttach', { ...A, layouts: { ...A.layouts, [layout]: [...new Set([...(A.layouts[layout] ?? []), name])] } });
  }
  await loadCheckSets();
  checks.runs = {};
  scheduleChecks(0);
  return null;
}

async function checkSetDelete(name: string): Promise<void> {
  try {
    await invoke('check_set_delete', { name });
  } catch (e) {
    return note(`Couldn't delete it: ${e}`);
  }
  await loadCheckSets();
  checks.runs = {};
  scheduleChecks(0);
}

/** Export set in a browser tab: the set as a download, the file a folder's `.tlmbench/checks/` holds. */
async function checkSetExport(name: string): Promise<void> {
  const file = `${name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'checks'}.toml`;
  saveDownload(file, 'application/toml', await invoke<string>('check_set_text', { name }));
}

/** Import sets… in a browser tab: the files chosen, each a set; one you already have by that name is replaced once you say so. */
function checkSetsImport(): void {
  const input = document.createElement('input');
  input.type = 'file';
  input.accept = '.toml';
  input.multiple = true;
  input.onchange = async () => {
    const got: string[] = [];
    for (const f of input.files ?? []) {
      let why: string | null = null;
      try {
        const set = await invoke<CheckSet>('check_set_read', { text: await f.text() });
        const had = checks.sets.some((s) => s.name === set.name);
        if (had && !(await window.confirm(`Replace the set ${set.name}?`))) continue;
        why = await checkSetSave(set, had ? set.name : null);
        if (!why) got.push(set.name);
      } catch (e) {
        why = `${(e as Error)?.message ?? e}`;
      }
      if (why) return note(`Couldn't import ${f.name}: ${why}`);
    }
    if (got.length) note(`Imported ${got.join(', ')}.`);
  };
  input.click();
}

/** The editor's live preview: one row run on the file in front, nothing kept. */
async function checkPreview(check: Check): Promise<import('./checks.svelte').Outcome | null> {
  const f = state.file;
  if (!f) return null;
  await syncExprEnv();
  return invoke('check_preview', { file: f.id, check: plain(check) });
}

/** The folder run: the report's sets on every recording in Explorer's folder, three files at a time, each opened by the
 *  core without showing it; every set runs in the one opening of a file (`tlmbench check --set a --set b`). */
let folderRunId = 0;
async function checkFolderRun(sets: string[]): Promise<void> {
  const root = ui.folder;
  if (!root || folderRun.busy || !sets.length) return;
  const id = ++folderRunId;
  const paths = recordingsIn(root.children).map((c) => c.path);
  Object.assign(folderRun, { sets: [...sets], ran: reportKey(sets), files: paths, busy: true, done: 0, rows: {}, at: 0, stopped: false });
  let next = 0;
  const work = async () => {
    for (let i = next++; i < paths.length && id === folderRunId; i = next++) {
      const path = paths[i];
      // a file none of the sets is for is listed at once and never opened (owner, Dec 17: the run read every file)
      if (sets.every((n) => { const s = checks.sets.find((x) => x.name === n); return s && !isFor(s, path); })) {
        folderRun.rows[path] = { res: {}, not: [...sets] };
        folderRun.done++;
        continue;
      }
      try {
        const runs = await invoke<{ set: string; result: SetResult; t_first: string }[]>('checks_run_path', { path, sets: [...sets], adjust: adjustList() });
        // stopped while this file ran: the core finishes it, and its result is left out
        if (id !== folderRunId) return;
        // a set the core left out isn't for this file (its file patterns, or nothing in a set for any file runs here)
        const not = sets.filter((n) => checks.sets.some((s) => s.name === n) && !runs.some((r) => r.set === n));
        folderRun.rows[path] = runs.length || not.length ? { res: Object.fromEntries(runs.map((r) => [r.set, r.result])), first: runs[0]?.t_first, ...(not.length ? { not } : {}) } : { error: `No set called ${sets.join(' or ')}` };
      } catch (e) {
        if (id !== folderRunId) return;
        folderRun.rows[path] = { error: String(e) };
      }
      folderRun.done++;
    }
  };
  await Promise.all([work(), work(), work()]);
  if (id !== folderRunId) return;
  folderRun.busy = false;
  folderRun.at = Date.now();
  for (const set of sets) saveFolderReport(set, root.path);
}

/** Stop (owner, Dec 17): no file is started after it, and the report keeps the files done so far. The up to three files
 *  the core is reading go on in the background; their results are left out. */
function checkFolderStop(): void {
  const root = ui.folder;
  if (!folderRun.busy) return;
  folderRunId++;
  Object.assign(folderRun, { busy: false, stopped: true, at: Date.now() });
  if (root) for (const set of folderRun.sets) saveFolderReport(set, root.path);
}

/** A browser tab's reports, by set: the ones made or read in this visit (null: none was kept). Its private storage keeps them
 *  (browser-reports.ts), as the settings a tab saves have little room. */
type KeptReport = (typeof settings.folderReports)[string];
const tabReports = new Map<string, KeptReport | null>();
const keptReport = (set: string): KeptReport | null | undefined => (ui.browserOnly ? tabReports.get(set) : settings.folderReports[set]);

/** Reads what a tab kept of the sets it hasn't read yet, then shows `sets` again if they still are the report. */
async function readTabReports(unread: string[], sets: string[]): Promise<void> {
  for (const set of unread) {
    const r = await invoke<KeptReport | null>('report_read', { set });
    if (!tabReports.has(set)) tabReports.set(set, r);
  }
  if (folderRun.ran === reportKey(sets)) checkFolderLoad(sets);
}

/** A folder run's results are kept with each set (settings, this computer) so the Report can be opened again without
 *  running every file (S5.3-15), with any other sets kept for the folder. Only what the grid, the report and the CSV
 *  read is kept. */
function saveFolderReport(set: string, folder: string): void {
  const rows: Record<string, unknown> = {};
  for (const [path, r] of Object.entries(folderRun.rows)) {
    const res = r.res?.[set];
    rows[path] = r.not?.includes(set)
      ? { not: true }
      : res
      ? {
          first: r.first,
          res: { set: res.set, rollup: plain(res.rollup), outcomes: res.outcomes.map((o) => ({ verdict: o.verdict, count: o.count, secs: o.secs, ...(o.value != null ? { value: o.value } : {}), ...(o.worst != null ? { worst: o.worst } : {}), runs: [], channels: [], message: '' })) },
        }
      : { error: r.error ?? 'error' };
  }
  const report: KeptReport = { folder, at: folderRun.at, files: [...folderRun.files], rows, ...(folderRun.stopped ? { stopped: true } : {}) };
  if (!ui.browserOnly) return setSetting('folderReports', { ...settings.folderReports, [set]: report });
  tabReports.set(set, report);
  void invoke<boolean>('report_keep', { set, report }).then((kept) => kept || note(`This browser couldn't keep the report of ${set}: it lasts until the tab closes. Results as CSV… saves it.`));
}

/** Opens what was kept of each of `sets` when it was last run on this folder, side by side: its grid and Report, as
 *  they were. A set never run here has empty cells until Run. */
function checkFolderLoad(sets: string[]): void {
  if (folderRun.busy) return;
  const unread = ui.browserOnly ? sets.filter((s) => !tabReports.has(s)) : [];
  if (unread.length) void readTabReports(unread, sets);
  const files: string[] = [];
  const rows: typeof folderRun.rows = {};
  let at = 0;
  let stopped = false;
  for (const set of sets) {
    const r = keptReport(set);
    if (!r || r.folder !== ui.folder?.path) continue;
    at = Math.max(at, r.at);
    stopped ||= !!r.stopped;
    for (const f of r.files) if (!files.includes(f)) files.push(f);
    for (const [path, row] of Object.entries(structuredClone(plain(r.rows)) as Record<string, { error?: string; res?: SetResult; first?: string; not?: boolean }>)) {
      const to = (rows[path] ??= {});
      if (row.res) ((to.res ??= {})[set] = row.res), (to.first ??= row.first);
      else if (row.not) (to.res ??= {}), (to.not ??= []).push(set);
      else if (!to.res) to.error = row.error;
    }
  }
  for (const r of Object.values(rows)) if (r.res) delete r.error;
  Object.assign(folderRun, { sets: [...sets], ran: reportKey(sets), files, busy: false, done: Object.keys(rows).length, rows, at, stopped });
}

/** A folder run's results as CSV, a row per file, set and check, written where the person chooses. */
async function checkFolderCsv(): Promise<void> {
  const sets = folderRun.sets.map((n) => checks.sets.find((s) => s.name === n)).filter((s): s is CheckSet => !!s);
  if (!sets.length) return;
  const q = (x: string) => (/[",\n]/.test(x) ? `"${x.replace(/"/g, '""')}"` : x);
  const lines = ['file,set,group,check,kind,verdict,count,seconds'];
  for (const [path, r] of Object.entries(folderRun.rows)) {
    if (!r.res) lines.push(`${q(path)},,,,,error,,`);
    else
      for (const set of sets) {
        const res = r.res[set.name];
        if (!res) lines.push(`${q(path)},${q(set.name)},,,,${r.not?.includes(set.name) ? 'not for this file' : 'not run'},,`);
        else set.check.forEach((k, n) => lines.push([q(path), q(set.name), q(k.group), q(k.name), k.kind, res.outcomes[n].verdict, res.outcomes[n].count, res.outcomes[n].secs.toFixed(3)].join(',')));
      }
  }
  if (ui.browserOnly) return saveDownload('check-results.csv', 'text/csv', lines.join('\n') + '\n');
  const path = await saveDialog({ defaultPath: 'check-results.csv', filters: [{ name: 'CSV', extensions: ['csv'] }] });
  if (!path) return;
  try {
    await invoke('write_text_file', { path, text: lines.join('\n') + '\n' });
    note(`Wrote ${nameOf(path)}.`);
  } catch (e) {
    note(`Couldn't write the results: ${e}`);
  }
}

/** Save report…: the results and charts as one PDF or HTML file, where the person chooses. The core runs the checks, or
 *  reads their kept results, and writes the file as `tlmbench check --pdf` and `--html` do. */
async function saveCheckReport(of: 'folder' | 'tab'): Promise<void> {
  if (ui.task) return;
  let entries: { path: string; file?: number; sets: string[] }[];
  let base: string;
  let unreached = 0;
  if (of === 'folder') {
    // the files of the run shown; a stopped run's report says how many it never got to, as its grid says "not run"
    entries = folderRun.files.filter((p) => folderRun.rows[p]).map((path) => ({ path, sets: [...folderRun.sets] }));
    unreached = folderRun.files.length - entries.length;
    base = nameOf(ui.folder?.path ?? '');
  } else {
    const f = state.file;
    if (!f) return;
    const ms = severalOf(f) ?? [{ id: f.id, path: f.info.path }];
    entries = ms.map((m) => ({ path: m.path, file: m.id, sets: setsFor(m.path, layoutNow()).map((s) => s.name) })).filter((e) => e.sets.length);
    base = nameOf(f.info.path).replace(/\.[^.]+$/, '');
  }
  if (!entries.length) return void note('No set runs on this file: there is nothing to report.');
  const { format, charts, paper } = settings.exportReport;
  const out = await saveDialog({ defaultPath: `${base || 'checks'}-check-report.${format}`, filters: [{ name: format.toUpperCase(), extensions: [format] }] });
  if (typeof out !== 'string') return;
  ui.task = { label: 'Writing the report', done: 0, total: 1 };
  const stop = await listen<{ done: number; total: number }>('check-report-progress', (e) => ui.task && Object.assign(ui.task, e.payload));
  try {
    await syncExprEnv();
    // files are named from the folder that is open
    const options = { format, charts, paper, root: ui.folder?.path ?? null, unreached };
    const w = await invoke<{ pages: number }>('save_check_report', { entries, adjust: adjustList(), options, out });
    note(`Wrote ${nameOf(out)}${format === 'pdf' ? `: ${w.pages} page${w.pages === 1 ? '' : 's'}` : ''}.`, () => void invoke('reveal_path', { path: out }).catch((e) => note(`Couldn't show it: ${e}`)), REVEAL);
    ui.noteOk = true;
  } catch (e) {
    note(`Couldn't write the report: ${e}`);
  } finally {
    stop();
    ui.task = null;
  }
}

// ---------- The Report tab (S5.3-15, owner Nov 17): a folder run of the sets picked, a tab of its own in the strip ----------
// Several sets at once (owner, Nov 28): the tab's key is its sets, one per line (`reportKey`).

const reportName = (key: string) => `Report · ${reportSets(key).join(', ')}`;
const reportTip = (key: string) => `The folder report of ${reportSets(key).join(', ')}`;

/** A Report tab for `key` at the end of the strip (not shown); its key. One per set list. */
function addReportTab(key: string): number {
  const had = tabs.list.find((t) => t.report === key);
  if (had) return had.key;
  const k = nextTab++;
  tabs.list.push({ key: k, path: ui.folder?.path ?? settings.folder, name: reportName(key), report: key, tip: reportTip(key) });
  return k;
}

/** Opens the Report tab of `set` (else the sets last run, else the first set), or brings it to the front. */
async function openReport(set?: string): Promise<void> {
  const last = folderRun.sets.filter((n) => checks.sets.some((s) => s.name === n));
  const sets = set ? [set] : last.length ? last : checks.sets.slice(0, 1).map((s) => s.name);
  if (!sets.length) return void note('Make a check set first: a report runs sets on every recording in the folder.');
  await showTab(addReportTab(reportKey(sets)));
}

/** Brings a Report tab to the front: no file is in front, the report fills the centre with what was kept from its last run. */
async function showReport(t: TabInfo): Promise<void> {
  if (tabs.active === t.key && ui.report) return;
  stashTab();
  tabs.active = t.key;
  live.on = false;
  emptyWindow();
  $('empty').hidden = true;
  ui.report = { set: t.report! };
  showReportSets(t.report!);
  saveSession();
}

/** The report shown is that of `key`'s sets: their kept rows, unless a run of them is going. */
function showReportSets(key: string): void {
  if (folderRun.busy && folderRun.ran !== key) return;
  if (folderRun.ran === key && folderRun.busy) return void (folderRun.sets = reportSets(key));
  checkFolderLoad(reportSets(key));
}

/** The Report tab in front reports other sets (its name follows); a tab that already reports them comes to the front. */
function reportSetsPick(sets: string[]): void {
  const t = tabs.list.find((x) => x.key === tabs.active && x.report);
  const key = reportKey(sets);
  if (!t || !sets.length || t.report === key || folderRun.busy) return;
  const other = tabs.list.find((x) => x.report === key);
  if (other) return void showTab(other.key);
  Object.assign(t, { report: key, name: reportName(key), tip: reportTip(key) });
  ui.report = { set: key };
  folderRun.group = '';
  showReportSets(key);
  saveSession();
}

// ---------- The File stats tab (owner, Dec 12): every file's statistics side by side; what it reads is filestats.svelte.ts ----------

/** The files open in tabs, each once: every file of a tab of several, live sources aside. */
const openFilePaths = (): string[] => [...new Set(tabs.list.filter((t) => !t.live && !noFile(t)).flatMap((t) => fileOf(t.key)?.members?.map((m) => m.path) ?? [t.path]))];

/** A File stats tab for `spec` at the end of the strip (not shown); its key. One per list of files. */
function addFileStatsTab(spec: StatsSpec): number {
  const had = tabs.list.find((t) => t.stats && statsKey(t.stats) === statsKey(spec));
  if (had) return had.key;
  const key = nextTab++;
  tabs.list.push({ key, path: spec.path ?? '', name: statsName(spec), stats: spec, tip: statsTip(spec) });
  return key;
}
const statsTip = (s: StatsSpec) => (s.from === 'folder' ? `Every file's statistics in ${s.path}` : s.from === 'tabs' ? 'The statistics of every file open in a tab' : `The statistics of ${(s.paths ?? []).map(nameOf).join(', ')}`);

/** Opens the File stats of a folder (Explorer's unless one is named), of the files in tabs or of some files. With `here`
 *  the tab in front lists them instead, with its channels, numbers and order. */
async function openFileStats(from: StatsSpec['from'], paths?: string[], here = false): Promise<void> {
  const files: Pick<StatsSpec, 'from' | 'path' | 'paths'> = from === 'folder' ? { from, path: paths?.[0] ?? ui.folder?.path } : from === 'files' ? { from, paths } : { from };
  if (from === 'folder' && !files.path) return;
  const spec: StatsSpec = { ...files, channels: null, stats: [...settings.fileStatsShow], sort: { by: 'file', desc: false } };
  const t = here ? frontTab() : undefined;
  if (t?.stats) {
    if (statsKey(t.stats) === statsKey(spec)) return;
    const other = tabs.list.find((x) => x.stats && statsKey(x.stats) === statsKey(spec));
    if (other) return showTab(other.key);
    const { channels, stats, sort } = plain(t.stats);
    const next = { ...spec, channels, stats, sort };
    Object.assign(t, { stats: next, path: next.path ?? '', name: statsName(next), tip: statsTip(next) });
    return saveSession();
  }
  // it starts with the channels of the selected pane, when the file in front is one of the files
  const at = state.file ? stack.panes[stack.sel]?.channels ?? [] : [];
  if (at.length && statsFiles(spec, openFilePaths()).includes(state.file!.info.path)) spec.channels = [...new Set(at.map(chBase))].slice(0, 4);
  await showTab(addFileStatsTab(spec));
}

/** Brings a File stats tab to the front: no file is in front, the table fills the centre and reads what it lacks. All at
 *  once, with nothing waited for: a tab clicked meanwhile was emptied (review, Dec 24). */
function showFileStats(t: TabInfo): void {
  if (tabs.active === t.key && ui.fileStats) return;
  stashTab();
  tabs.active = t.key;
  live.on = false;
  emptyWindow();
  $('empty').hidden = true;
  ui.fileStats = true;
  saveSession();
}

/** The file of a row, to the front. A packet file's types share a tab, a slot each: a row of one type goes to the tab that
 *  holds it, or opens the type by itself when the file's tab no longer does. The slot it has there, or null when the file
 *  didn't come up (a CSV with a new header brings the import dialog instead). */
async function openFileOf(path: string, part?: string): Promise<{ member: Member; slot: number } | null> {
  const mine = (m: { path: string; part?: string }) => m.path === path && (part == null || m.part === part);
  const open = part == null ? [] : tabs.list.filter((t) => t.path === path && !t.ws && !t.live && !noFile(t));
  const held = open.find((t) => t.part === part || fileOf(t.key)?.members?.some(mine));
  if (held) await showTab(held.key);
  else if (open.length) await openPath(path, part);
  else await openWithImport([path]);
  const members = state.file ? membersOf(state.file) : [];
  const k = members.findIndex(mine);
  return k < 0 ? null : { member: members[k], slot: k + 1 };
}

/** A min or max in the table: its file, with cursor A there and the channel charted. */
async function openFileAt(path: string, part: string | undefined, channel: string, t: string): Promise<void> {
  const at = await openFileOf(path, part);
  const f = state.file;
  if (!at || !f) return;
  const ch = f.info.channels.findIndex((c) => c.name === (at.slot > 1 ? `${channel}·${at.slot}` : channel));
  if (ch >= 0 && !stack.panes.some((p) => p.channels.includes(ch)) && !viewLocked()) newPaneBelowSelected([ch]);
  // its own time, on the tab's timeline
  const when = mapAt(at.member.knots, BigInt(t));
  if (when < state.t0 || when >= state.t1) setView(f.first, f.last + 1n, true);
  placeCursor('A', when);
}

async function saveFileStats(text: string): Promise<void> {
  const path = await saveDialog({ defaultPath: 'file-stats.csv', filters: [{ name: 'CSV', extensions: ['csv'] }] });
  if (!path) return;
  try {
    await invoke('write_text_file', { path, text });
    note(`Wrote ${nameOf(path)}.`);
  } catch (e) {
    note(`Couldn't write the table: ${e}`);
  }
}

/** A grid cell: open that file and go to its first violation in that set's group. */
function checkOpenCell(path: string, set: string, group: string): void {
  // a set the Report ran that doesn't run on the file yet starts running there, as Run here does, so the sidebar shows
  // the Report's result and not "Not running on this file" (owner's 5.9, Dec 14); the core reads it from the results
  // kept for the file, it doesn't run again
  if (!setsFor(path, null).some((s) => s.name === set)) {
    const A = settings.checkAttach;
    setSetting('checkAttach', { ...A, files: { ...A.files, [path]: [...new Set([...(A.files[path] ?? []), set])] } });
    note(`${set} runs on ${path.split(/[\\/]/).pop()} now`, () => {
      const B = settings.checkAttach;
      setSetting('checkAttach', { ...B, files: { ...B.files, [path]: (B.files[path] ?? []).filter((n) => n !== set) } });
      scheduleChecks(0);
    });
  }
  checks.goto = { path, set, group };
  checks.folder = false;
  if (state.file?.info.path === path) scheduleChecks(0);
  else actions.openPath(path);
}

/** Frames violation `n` (a span of ns) of a check with some context either side. */
function checkShow(start: string, end: string, force = false): void {
  const a = BigInt(start);
  const b = BigInt(end);
  if (b > a) {
    const pad = (b - a) / 2n + 1n;
    glideTo(a - pad, b + pad, force);
  } else {
    const half = (state.t1 - state.t0) / 2n;
    glideTo(a - half, a + half, force);
  }
}

/** Opens the editor on a set (a new empty one: `null`), at a row; `fromLimits`: a new set filled with a check for each
 * channel's limits (Check against limits…, design: Rules and checks). */
function checkEditor(name: string | null, focus = -1, rule = false, fromLimits = false): void {
  if (ui.viewer) return;
  // + Rule (the sidebar): a new rule row in Event rules, yours if you have it, ready to fill in (owner, Dec 17: it
  // opened an empty set, and the row added there was a check)
  if (rule && !name) {
    const had = checks.sets.find((s) => s.name === EVENT_RULES);
    const set = structuredClone(plain(had ?? { ...newSet(EVENT_RULES), runs_on_any_file: true }));
    if (!had) set.runs_on_any_file = true;
    const row = newCheck(true, set.check.at(-1)?.group ?? 'Alarm');
    const first = state.file?.info.channels[0]?.name;
    if (first) row.expect = `${/^[A-Za-z_][A-Za-z0-9_]*$/.test(first) ? first : `"${first}"`} > 0`;
    set.check.push(row);
    checks.editor = { set, was: had ? EVENT_RULES : null, focus: set.check.length - 1, cats: false };
    return;
  }
  const found = name ? checks.sets.find((s) => s.name === name) : null;
  const fresh = fromLimits && !checks.sets.some((s) => s.name === 'Limits') ? 'Limits' : 'New set';
  const set = found ? structuredClone(plain(found)) : newSet(fresh);
  // a new set made while a file is open starts attached to it ("This file" ticked; owner, Dec 1)
  checks.editor = { set, was: found?.name ?? null, focus, cats: false, fromLimits: !found && fromLimits, file: found ? null : ui.path || null };
}

/** Save as rule on a table's filter: its tests as a new rule in Event rules, opened in the editor (S5.3-14). */
function filterRule(i: number): void {
  const f = state.file;
  const pane = stack.panes[i];
  if (!f || !pane) return;
  const parts = Object.entries(pane.filters ?? {})
    .map(([id, text]) => ({ ch: /^c(\d+)$/.exec(id)?.[1], text }))
    .filter((x): x is { ch: string; text: string } => x.ch != null && !!x.text.trim())
    .map((x) => ({ channel: f.info.channels[+x.ch]?.name ?? '', text: x.text.trim() }))
    .filter((x) => x.channel);
  const expr = filterExpr(parts);
  if (!expr) return void note('This filter has nothing a rule can test (blank or not-blank only).');
  const row = newCheck(true, 'Rules');
  row.name = `Filter: ${parts.map((x) => `${x.channel} ${x.text}`).join(', ')}`.slice(0, 60);
  row.expect = expr;
  const set = structuredClone(plain(checks.sets.find((s) => s.name === EVENT_RULES) ?? { ...newSet(EVENT_RULES), runs_on_any_file: true }));
  set.runs_on_any_file = true;
  set.check.push(row);
  checks.editor = { set, was: checks.sets.some((s) => s.name === EVENT_RULES) ? EVENT_RULES : null, focus: set.check.length - 1, cats: false };
}

/** Add check… and Mark when… on a channel: a row for it, prefilled from its limits, in a new set or Event rules. */
function checkFor(ch: number, rule: boolean): void {
  const f = state.file;
  if (!f) return;
  const name = f.info.channels[ch].name;
  const q = /^[A-Za-z_][A-Za-z0-9_]*$/.test(name) ? name : `"${name}"`;
  const l = limitsOf(name);
  const row = newCheck(rule, rule ? 'Alarm' : 'Checks');
  row.name = rule ? `${name} out of range` : `${name} within limits`;
  const hi = l.wh ?? l.ah;
  const lo = l.wl ?? l.al;
  if (rule) row.expect = l.wh != null || l.wl != null ? `past_warn(${q})` : l.ah != null || l.al != null ? `past_alarm(${q})` : `${q} > 0`;
  else row.expect = hi != null && lo != null ? `${q} > ${lo} && ${q} < ${hi}` : hi != null ? `${q} < ${hi}` : lo != null ? `${q} > ${lo}` : `${q} > 0`;
  if (rule) {
    const set = structuredClone(plain(checks.sets.find((s) => s.name === EVENT_RULES) ?? { ...newSet(EVENT_RULES), runs_on_any_file: true }));
    set.runs_on_any_file = true;
    set.check.push(row);
    checks.editor = { set, was: checks.sets.some((s) => s.name === EVENT_RULES) ? EVENT_RULES : null, focus: set.check.length - 1, cats: false };
  } else {
    const set = { ...newSet(`${name} checks`), runs_on_any_file: false, check: [row] };
    checks.editor = { set, was: null, focus: 0, cats: false, file: ui.path || f.info.path };
  }
}

/** Check this… on a table's summary: the check it became, as a row of the channel's own set (`temp checks`, as Add check…
 *  makes; one you already have gets one more), open in the editor to change or save. */
function checkRow(ch: number, k: { name: string; expect: string; when?: string }): void {
  const f = state.file;
  if (!f) return;
  const row = { ...newCheck(false), ...k };
  const name = `${f.info.channels[ch].name} checks`;
  const had = checks.sets.find((s) => s.name === name);
  const set = structuredClone(plain(had ?? newSet(name)));
  set.check.push(row);
  checks.editor = { set, was: had ? name : null, focus: set.check.length - 1, cats: false, ...(had ? {} : { file: ui.path || f.info.path }) };
}

/** Tells the core the value labels and limits that expressions can name. */
async function syncExprEnv(): Promise<void> {
  const named = new Set([...Object.keys(settings.valueMaps), ...Object.keys(cfg.channels)]);
  const labels = [...named].flatMap((channel) => Object.entries(labelsOf(channel) ?? {}).map(([k, text]) => ({ channel, text, value: Number(k) })));
  const names = new Set([...Object.keys(settings.limits), ...Object.keys(cfg.channels), ...(state.file?.info.channels.map((c) => c.name) ?? [])]);
  const limits = [...names].flatMap((channel) => {
    const l = limitsOf(channel);
    return [
      { channel, alarm: false, lo: l.wl ?? null, hi: l.wh ?? null },
      { channel, alarm: true, lo: l.al ?? null, hi: l.ah ?? null },
    ].filter((x) => x.lo != null || x.hi != null);
  });
  await invoke('set_expr_env', { labels, limits });
  fileStatsEnv([labels, limits]);
}

/** After scale, offset or missing values change: every open file opens again with them (one at a time). */
async function adjustChanged(): Promise<void> {
  const key = JSON.stringify(adjustList());
  const seen = new Set<OpenFile>();
  for (const t of tabs.list) {
    const f = tabData.get(t.key)?.file;
    if (f) seen.add(f);
  }
  if (state.file) seen.add(state.file);
  for (const f of seen) if (f.adjustKey !== key) await reapply(f, true);
}

/** After labels or limits change: derived channels whose expressions name one, or use a recipe that may, are computed
 *  again (the core keeps those that don't). */
async function labelsChanged(): Promise<void> {
  await syncExprEnv();
  scheduleChecks();
  const f = state.file;
  if (f?.derived.length && [...f.derived, ...recipes.list].some((r) => /'|past_/i.test(r.expr))) await reapply(f);
}

/** Recipes renamed by the edit being applied: old name → new. */
let renamed: Record<string, string> = {};

/** `f` has other values, or other channels, under the id it had: the panes on it read again what they keep by file and
 *  view (tables, Gauges, XY, Spectrum), and its channels get the decimals of their new ranges. */
function valuesChanged(f: OpenFile): void {
  for (const k of [...decAsked]) if (k.startsWith(`${f.id}:`)) decAsked.delete(k);
  relearnDecimals(f.id);
  ui.revs[f.id] = (ui.revs[f.id] ?? 0) + 1;
}

/** Asks the core to show `file` with the recipes it should have now, and fits the panes to the new channel list. */
async function reapply(file: OpenFile, reopen = false): Promise<void> {
  if (file.members) return reapplyGroup(file, reopen);
  const path = file.info.path;
  const have = new Set(recipes.list.map((r) => r.name));
  // the channels as they stand keep their order (and their numbers); what was added to this file follows
  const att = settings.fileRecipes[path] ?? [];
  const off = settings.fileRecipesOff[path] ?? [];
  const kept = file.derived.filter((d) => !off.includes(d.name) && (d.automatic || att.includes(d.name))).map((d) => d.name);
  const wanted = dedupe([...kept.map((n) => renamed[n] ?? n), ...att]).filter((n) => have.has(n));
  const before = file.info.channels.map((c) => c.name);
  const progress = new Channel<Progress>();
  progress.onmessage = (p) => onProgress(file.id, p);
  const exclude = settings.fileRecipesOff[path] ?? [];
  const adjust = adjustList();
  let o: Opened;
  try {
    o = reopen ? await invoke<Opened>('adjust_apply', { file: file.id, adjust, recipes: wanted, exclude, progress }) : await invoke<Opened>('derive_apply', { file: file.id, recipes: wanted, exclude, progress });
  } catch (e) {
    // a condition that doesn't parse: the editor says so; the file keeps what it had
    editor.error = String(e);
    return;
  }
  if (reopen) {
    editor.error = '';
    file.adjustKey = JSON.stringify(adjust);
  }
  file.missing = o.missing ?? [];
  file.info = o.info;
  file.derived = o.derived ?? [];
  for (const k of o.skipped ?? []) note(`Recipe ${k.name} doesn't apply to ${nameOf(path)}: ${k.why}`);
  // panes keep the channels that are still there, under their new numbers
  const after = o.info.channels.map((c) => c.name);
  const to = (n: number): number | undefined => {
    const k = after.indexOf(renamed[before[n]] ?? before[n]);
    return k < 0 ? undefined : k;
  };
  const fix = (p: Pane) => remapPane(p, to);
  for (const t of tabs.list) {
    const d = tabData.get(t.key);
    if (d?.file === file && t.key !== tabs.active) {
      d.panes.forEach(fix);
      d.colors = remapColors(d.colors, to);
    }
  }
  valuesChanged(file);
  if (state.file === file) {
    stack.panes.forEach(fix);
    stack.colors = remapColors(stack.colors, to);
    ui.channels = chanRows(file);
    normalize();
    await tick();
    renderPanes();
    state.ovStale = true;
    void requestView('exact');
    void refreshMeasure();
    void requestResting();
    // what it checks changed too: a verdict, and the marks on charts and tables
    scheduleChecks();
  }
}

/** The recipes a file should have now: those it has that are still wanted (renamed ones by their new name), then the
 *  ones attached to it, all in the library. */
function wantedRecipes(path: string, derived: DerivedInfo[]): string[] {
  const have = new Set(recipes.list.map((r) => r.name));
  const att = settings.fileRecipes[path] ?? [];
  const off = settings.fileRecipesOff[path] ?? [];
  const kept = derived.filter((d) => !off.includes(d.name) && (d.automatic || att.includes(d.name))).map((d) => d.name);
  return dedupe([...kept.map((n) => renamed[n] ?? n), ...att]).filter((n) => have.has(n));
}

/** Each file's short name in slot order: a recipe of the primary names another file's channel as `"MS Close"` too. */
const prefixesOf = (f: OpenFile): string[] => membersOf(f).map((m) => (m.part ? m.part : shortOf(m.path)));

/** A tab with several files: every file gets its own recipes (an automatic one gives each file that has its channels a
 *  copy, `temp_avg` and `temp_avg·2`; D-derive-03), the others first, then the primary, whose recipes may read the
 *  other files' channels (`"Close·2"`, `"MS Close"`). With `reopen`, each file opens again with the adjustments. */
async function reapplyGroup(file: OpenFile, reopen: boolean): Promise<void> {
  const ms = file.members!;
  const before = ms.map((m) => ({ id: m.id, first: m.first, count: m.count }));
  const names = new Map(ms.map((m) => [m.id, m.info.channels.map((c) => c.name)] as const));
  const adjust = adjustList();
  const progress = new Channel<Progress>();
  progress.onmessage = (p) => onProgress(file.id, p);
  const take = (m: Member, o: Opened, notes: boolean) => {
    m.info = o.info;
    m.derived = o.derived ?? [];
    m.missing = o.missing ?? [];
    if (notes) for (const k of o.skipped ?? []) note(`Recipe ${k.name} doesn't apply to ${tabName(m.path, m.part)}: ${k.why}`);
  };
  try {
    for (const m of ms.slice(1)) {
      const wanted = wantedRecipes(m.path, m.derived);
      const exclude = settings.fileRecipesOff[m.path] ?? [];
      take(m, reopen ? await invoke<Opened>('adjust_apply', { file: m.id, adjust, recipes: wanted, exclude, progress }) : await invoke<Opened>('derive_apply', { file: m.id, recipes: wanted, exclude, group: null, progress }), true);
    }
    const prim = ms[0];
    const wanted = wantedRecipes(prim.path, prim.derived);
    const exclude = settings.fileRecipesOff[prim.path] ?? [];
    if (reopen) {
      // the primary's new values first; its recipes that read other files then run against the group made again
      await invoke<Opened>('adjust_apply', { file: prim.id, adjust, recipes: [], exclude: [], progress });
      file.adjustKey = JSON.stringify(adjust);
    }
    // the group is made again from the files as they are now, so the primary's recipes read them
    await invoke('group_set', { group: file.id, members: ms.map((m) => ({ file: m.id, knots: m.knots })), progress });
    take(prim, await invoke<Opened>('derive_apply', { file: prim.id, recipes: wanted, exclude, group: file.id, prefixes: prefixesOf(file), progress }), true);
  } catch (e) {
    editor.error = String(e);
    return;
  }
  if (reopen) editor.error = '';
  await groupApply(file, ms, before, (id, n) => {
    const m = ms.find((x) => x.id === id);
    const was = names.get(id)?.[n];
    if (!m || was == null) return undefined;
    const k = m.info.channels.findIndex((c) => c.name === (renamed[was] ?? was));
    return k < 0 ? undefined : k;
  });
}

/** Colours by channel number, under a new numbering. */
const remapColors = (c: Record<number, number> | undefined, to: (n: number) => number | undefined): Record<number, number> => Object.fromEntries(Object.entries(c ?? {}).flatMap(([k, v]) => (to(+k) == null ? [] : [[to(+k)!, v]])));

/** A pane's channel numbers (and the table state keyed by them) under a new numbering; `to` is undefined for a gone channel. */
function remapPane(p: Pane, to: (n: number) => number | undefined): void {
  p.channels = p.channels.map(to).filter((n): n is number => n != null);
  if (p.hideCols) p.hideCols = p.hideCols.map(to).filter((n): n is number => n != null);
  if (p.x != null) {
    const x = to(p.x);
    if (x == null) delete p.x;
    else p.x = x;
  }
  if (p.spec?.channel != null) {
    const { channel, ...rest } = p.spec;
    const now = to(channel);
    p.spec = now == null ? rest : { ...rest, channel: now };
  }
  const col = (id: string) => {
    const m = /^c(\d+)$/.exec(id);
    if (!m) return id;
    const n = to(+m[1]);
    return n == null ? null : `c${n}`;
  };
  if (p.sort) p.sort = p.sort.flatMap((k) => (col(k.col) == null ? [] : [{ ...k, col: col(k.col)! }]));
  if (p.colors) p.colors = remapColors(p.colors, to);
  if (p.tileStat) p.tileStat = Object.fromEntries(Object.entries(p.tileStat).flatMap(([k, v]) => (to(+k) == null ? [] : [[to(+k)!, v]])));
  for (const key of ['filters', 'widths'] as const) {
    const rec = p[key] as Record<string, unknown> | undefined;
    if (rec) (p as unknown as Record<string, unknown>)[key] = Object.fromEntries(Object.entries(rec).flatMap(([k, v]) => (col(k) == null ? [] : [[col(k)!, v]])));
  }
}

// ---------- Several files in one tab: slots, time maps and alignment ----------

interface SlotOut { file: number; first: number; count: number; knots: [string, string][]; own: [string, string] | null }
interface GroupOpened { id: number; info: RecordingInfo; range: [string, string] | null; status: Status; slots: SlotOut[] }
interface AlignOut { knots: [string, string][]; residuals: [string, number][]; quality: number; note: string | null; channel: string | null }

const freshAlign = (): AlignView => ({ method: 'starts', seconds: 0, residuals: [], pairs: [], locked: false, offset: 0, drift: 0 });

/** A member's alignment as sessions and shared views keep it (the knots reproduce it exactly). */
const alignSaved = (a: AlignView, knots: [string, string][]) => ({ method: a.method, seconds: a.seconds, ...(a.channel ? { channel: a.channel } : {}), ...(a.plugin ? { plugin: a.plugin, params: a.params ?? '' } : {}), locked: a.locked, knots, pairs: a.pairs });
/** A file's short name: its own prefix (Channel prefix…), else the rule of its import profile, else its name without the extension. */
const shortOf = (path: string) => settings.filePrefix[path] || prefixFor(profileOf[path]?.prefix, path);

/** A tab of several files: the first two short names joined by +, or the first and how many more. */
const groupTabName = (paths: string[]) => (paths.length === 2 ? `${shortOf(paths[0])} + ${shortOf(paths[1])}` : `${shortOf(paths[0])} + ${paths.length - 1} more`);

/** The files of a tab: a plain file is one. */
function membersOf(f: OpenFile): Member[] {
  return f.members ?? [{ id: f.id, path: f.info.path, ...(f.info.part ? { part: f.info.part, name: tabName(f.info.path, f.info.part) } : {}), info: f.info, first: 0, count: f.info.channels.length, knots: [], derived: f.derived, missing: f.missing, align: freshAlign(), own: [f.first, f.last], eventChannels: f.eventChannels }];
}

/** A time map applied (or inverted) at `x`: knots are `[t_file, t_shared]`; one is an offset, more interpolate and the ends continue. */
function mapAt(knots: [string, string][], x: bigint, back = false): bigint {
  const k = knots.map(([a, b]) => (back ? [BigInt(b), BigInt(a)] : [BigInt(a), BigInt(b)]) as [bigint, bigint]);
  if (!k.length) return x;
  if (k.length === 1) return x - k[0][0] + k[0][1];
  let i = k.findIndex((p) => p[0] > x);
  i = i < 0 ? k.length - 1 : Math.max(1, i);
  const [a, b] = [k[i - 1], k[i]];
  return a[1] + ((x - a[0]) * (b[1] - a[1])) / (b[0] - a[0]);
}

/** What a map says about itself: the offset at the file's start (s) and the drift (ppm). */
function mapFacts(knots: [string, string][], own: bigint): { offset: number; drift: number } {
  const offset = Number(mapAt(knots, own) - own) / 1e9;
  if (knots.length < 2) return { offset, drift: 0 };
  const [a, b] = [knots[0], knots[knots.length - 1]].map(([x, y]) => [BigInt(x), BigInt(y)]);
  return { offset, drift: (Number((b[1] - a[1]) - (b[0] - a[0])) / Number(b[0] - a[0])) * 1e6 };
}

/** Mirrors the tab's files into what the sidebar and the channel names read. */
function publishSlots(f: OpenFile | null): void {
  const ms = f?.members;
  if (f && ms && ms.length > 1) {
    saveTimemapsSoon(f);
    // the session keeps each file's alignment too: a Lock changes nothing on the timeline, which is what saved it before
    scheduleSessionSave();
  }
  ui.slots = ms && ms.length > 1 ? ms.map((m, i): SlotRow => ({ slot: i + 1, file: m.id, path: m.path, key: runKey(ms, i), name: m.name || shortOf(m.path), first: m.first, count: m.count, align: { ...m.align, residuals: [...m.align.residuals], pairs: [...m.align.pairs] } })) : [];
}

/** A browser tab has said that an alignment isn't kept. */
let mapUnsaid = false;
/** Keeps each file's alignment against the primary in the app cache (per pair, by identity), so the pair opens aligned
 * next time and Share can write it to `.tlmbench/timemaps/`. */
let timemapTimer = 0;
function saveTimemapsSoon(f: OpenFile): void {
  clearTimeout(timemapTimer);
  timemapTimer = window.setTimeout(() => {
    const ms = f.members;
    if (!ms || ms.length < 2 || live.on) return;
    for (const m of ms.slice(1)) {
      // a packet file's own types share its clock: nothing to keep
      if (m.part && m.path === ms[0].path) continue;
      // the app's default isn't a choice: keeping it would win over a rule made later (owner, rc.7 14.14)
      if (m.align.auto && !m.align.locked) continue;
      const map = { folder: settings.folder, primary: ms[0].id, file: m.id, method: m.align.method, seconds: m.align.seconds, channel: m.align.channel ?? '', inTarget: m.align.inTarget ?? '', plugin: m.align.plugin ?? '', params: m.align.params ?? '', locked: m.align.locked, knots: m.knots, pairs: m.align.pairs };
      void invoke('timemap_save', { map }).catch((e) => {
        // a browser tab with no room left says it, once (a file closed meanwhile says nothing)
        const why = String(e).replace(/^Error:\s*/, '');
        if (!ui.browserOnly || mapUnsaid || !/storage .* is full/.test(why)) return;
        mapUnsaid = true;
        note(why);
      });
    }
  }, 600);
}

/** Opens a file to join a tab: its own id in the core, not shown anywhere until the group lists it. */
async function openMember(path: string, part?: string): Promise<Member> {
  const progress = new Channel<Progress>();
  progress.onmessage = () => {};
  await syncExprEnv();
  const o = await invoke<Opened>('open', { path, part: part ?? null, recipes: settings.fileRecipes[path] ?? [], exclude: settings.fileRecipesOff[path] ?? [], adjust: adjustList(), progress });
  if (o.profile) profileOf[path] = o.profile;
  if (!o.range) {
    void invoke('close', { file: o.id });
    throw new Error('it has no samples');
  }
  const own: [bigint, bigint] = [BigInt(o.range[0]), BigInt(o.range[1])];
  return { id: o.id, path: o.info.path, ...(part ? { part, name: tabName(path, part) } : {}), info: o.info, first: 0, count: o.info.channels.length, knots: [], derived: o.derived ?? [], missing: o.missing ?? [], align: freshAlign(), own, eventChannels: o.event_channels ?? [] };
}

/** Shows the tab's files as `order` (slot order): the core regroups them, and the panes follow their channels to their new numbers. */
async function groupApply(f: OpenFile, order: Member[], before?: { id: number; first: number; count: number }[], localTo?: (id: number, n: number) => number | undefined): Promise<void> {
  // where each file's channels were, before the numbers change
  const old = before ?? membersOf(f).map((m) => ({ id: m.id, first: m.first, count: m.count }));
  const had = !!f.members;
  let gid: number | null = had ? f.id : null;
  let early: Progress | null = null;
  const progress = new Channel<Progress>();
  progress.onmessage = (p) => (gid == null ? (early = p) : onProgress(gid, p));
  const g = await invoke<GroupOpened>('group_set', { group: had ? f.id : null, members: order.map((m) => ({ file: m.id, knots: m.knots })), progress });
  gid = g.id;
  const to = (n: number): number | undefined => {
    const m = old.find((m) => n >= m.first && n < m.first + m.count);
    const k = m ? order.findIndex((o) => o.id === m.id) : -1;
    if (!m || k < 0) return undefined;
    // a file's own channels may have been renamed or gone (its recipes changed): they follow by name
    const local = localTo ? localTo(m.id, n - m.first) : n - m.first;
    return local == null ? undefined : g.slots[k].first + local;
  };
  order.forEach((m, i) => {
    m.first = g.slots[i].first;
    m.count = g.slots[i].count;
    m.knots = g.slots[i].knots;
  });
  f.id = g.id;
  f.info = g.info;
  [f.first, f.last] = g.range ? [BigInt(g.range[0]), BigInt(g.range[1])] : [f.first, f.last];
  f.members = order;
  // progress that came before the reply, once the tab's file has the group's id (handed on before, it went to no tab and
  // a percentage stayed: rc.4, found with the stuck "Reading 0%")
  if (early) onProgress(g.id, early);
  f.derived = order.flatMap((m) => m.derived.map((d) => ({ ...d, channel: d.channel + m.first })));
  f.missing = order.flatMap((m) => m.missing.map((x) => ({ ...x, channel: x.channel + m.first })));
  for (const t of tabs.list) {
    const d = tabData.get(t.key);
    if (d?.file !== f) continue;
    if (t.key !== tabs.active) {
      d.panes.forEach((p) => remapPane(p, to));
      d.colors = remapColors(d.colors, to);
    }
    // a tab is named for its files ("flight-1 + flight-2", "flight-1 + 2 more"; owner, Nov 16), its tooltip listing each
    t.path = f.info.path;
    // a packet file's types in one tab: the tab is the file's, its tooltip lists the types (S4.3-08)
    const oneFile = order.every((m) => m.part && m.path === order[0].path);
    // (a layout's tab keeps the layout's name)
    if (!t.compare && !t.ws) t.name = order.length > 1 ? (oneFile ? nameOf(order[0].path) : groupTabName(order.map((m) => m.path))) : tabName(f.info.path, f.info.part);
    t.tip = order.length > 1 ? order.map((m) => (m.part ? m.name || m.path : m.path)).join('\n') : undefined;
  }
  valuesChanged(f);
  if (state.file === f) {
    stack.panes.forEach((p) => remapPane(p, to));
    stack.colors = remapColors(stack.colors, to);
    state.hover.clear();
    ui.file = nameOf(f.info.path);
    ui.path = f.info.path;
    ui.channels = chanRows(f);
    publishSlots(f);
    normalize();
    await tick();
    renderPanes();
    state.ovStale = true;
    void requestView('exact');
    void refreshMeasure();
    // every file's events, and what its checks found, on the timeline as it is now (S5.6-12)
    void loadEvents(true);
    scheduleChecks();
  }
}

/** Closes a tab's files too (the group, and each file in it). */
function closeMembers(file: OpenFile): void {
  void invoke('close', { file: file.id });
  for (const m of file.members ?? []) void invoke('close', { file: m.id });
}

/** Whether two files' own times overlap: logged on one clock, most likely. */
const overlaps = (a: [bigint, bigint], b: [bigint, bigint]) => a[0] <= b[1] && b[0] <= a[1];

/** Files joining a tab one after another (a session, Open together, a shared view): the tab's recipes are applied once,
 *  when they are all in. */
let addingBatch = 0;
async function addingFiles(add: () => Promise<void>): Promise<void> {
  const n = switches;
  addingBatch++;
  try {
    await add();
  } finally {
    // (another folder's session starts its own count)
    if (switches === n) addingBatch--;
  }
  if (!addingBatch) await groupRecipes();
}

/** The tab in front's file 1 has recipes that read the other files (`"speed·2" - speed`), which it can't have alone:
 *  once its files are in, the group applies them (owner, Dec 3: a reopened tab of two files lost its derived channels). */
async function groupRecipes(): Promise<void> {
  const f = state.file;
  if (f && lacksRecipes(f)) await reapply(f);
}

/** Every tab's recipes that read its other files, once the library has them: the folder's own recipes may be read after its
 *  tabs came back. */
async function lateRecipes(): Promise<void> {
  const n = switches;
  for (const f of new Set(tabs.list.flatMap((t) => fileOf(t.key) ?? []))) {
    // (another folder was opened: these tabs are going)
    if (switches !== n) return;
    if (lacksRecipes(f)) await reapply(f);
  }
}

/** Whether file 1 of a tab of several lacks a recipe it should have. */
function lacksRecipes(f: OpenFile): boolean {
  const prim = f.members?.[0];
  return !!prim && f.members!.length > 1 && wantedRecipes(prim.path, prim.derived).some((n) => !prim.derived.some((d) => d.name === n));
}

/** Whether recipe `name` reads another file of a tab (`"speed·2"`): opened alone, a file doesn't say it can't have it. */
const readsOtherFiles = (name: string) => exprNames(recipes.list.find((r) => r.name === name)?.expr ?? '').some((t) => /·\d+(\||$)/.test(t.name));

async function addToTab(path: string, saved?: NonNullable<Session['groups']>[string][number], part = saved?.part, off?: () => boolean): Promise<boolean> {
  const aligned = await addToTabNow(path, saved, part, off);
  if (!addingBatch) await groupRecipes();
  return aligned;
}

/** Adds a file to the tab in front; true when its alignment came from a session, a time map or a folder rule (not the default). */
async function addToTabNow(path: string, saved?: NonNullable<Session['groups']>[string][number], part = saved?.part, off?: () => boolean): Promise<boolean> {
  const f = state.file;
  if (!f || live.on) return (note('Files join a live tab as sources: use + Add source on its strip.'), false);
  const have = membersOf(f);
  const already = have.find((m) => m.path === path && (m.part ?? null) === (part ?? null));
  // a session's packet type comes back with its file (S4.3-08): only its alignment is the session's
  if (already && saved && already !== have[0]) {
    already.knots = saved.knots;
    already.align = { ...already.align, method: saved.method as AlignMethod, seconds: saved.seconds, channel: saved.channel, plugin: saved.plugin, params: saved.params, locked: saved.locked, pairs: saved.pairs, ...mapFacts(saved.knots, already.own[0]) };
    await groupApply(f, have);
    publishSlots(f);
    return true;
  }
  if (already) return (note(`${tabName(path, part)} is in this tab already.`), false);
  let joining: Member | null = null;
  try {
    const m = (joining = await openMember(path, part));
    if (off?.()) return (void invoke('close', { file: m.id }), false);
    const order = [...have, m];
    // a packet file's types are read from one file: one clock, nothing to align (S4.3-08)
    if (part && !saved && have.some((h) => h.path === path)) {
      m.align = { ...m.align, method: 'clock' };
      await groupApply(f, order);
      publishSlots(f);
      return true;
    }
    if (saved) {
      // a session's file comes back with the alignment it had, knots and all
      m.knots = saved.knots;
      m.align = { ...m.align, method: saved.method as AlignMethod, seconds: saved.seconds, channel: saved.channel, plugin: saved.plugin, params: saved.params, locked: saved.locked, pairs: saved.pairs, ...mapFacts(saved.knots, m.own[0]) };
      await groupApply(f, order);
      // its tab closed meanwhile, with the files it had then
      if (off?.()) return (closeMembers(f), false);
      publishSlots(f);
      return true;
    }
    await groupApply(f, order);
    // a pair aligned before (yours, or the folder's .tlmbench/timemaps) opens as it was left
    const found = await invoke<(NonNullable<Session['groups']>[string][number] & { in_target?: string }) | null>('timemap_find', { folder: settings.folder, primary: have[0].id, file: m.id }).catch(() => null);
    if (found) {
      m.knots = found.knots;
      m.align = { ...m.align, method: found.method as AlignMethod, seconds: found.seconds, channel: found.channel || undefined, inTarget: found.in_target || undefined, plugin: found.plugin || undefined, params: found.params || undefined, locked: found.locked, pairs: found.pairs, ...mapFacts(found.knots, m.own[0]) };
      await groupApply(f, order);
      publishSlots(f);
      return true;
    }
    // a rule for new pairs from this folder (yours, else the folder's alignment.toml; owner, Dec 3); one that doesn't
    // fit this pair says why and the default applies
    const mine = settings.alignRules[settings.folder];
    const rule = mine ?? cfg.alignRule;
    if (rule && (await alignSet(order.length, rule.method, { channel: rule.channel || undefined, inTarget: rule.in_target || undefined, plugin: rule.plugin || undefined, params: rule.params || undefined, rule: mine ? 'yours' : 'folder' }))) return true;
    const why = rule ? m.align.note : undefined;
    // files logged in one session share a clock; separate runs line up at their starts
    await alignSet(order.length, overlaps(order[0].own, m.own) ? 'clock' : 'starts', { auto: true });
    if (why) note(`${mine ? 'Your' : "The folder's"} alignment rule didn't fit ${nameOf(path)}: ${why}`);
  } catch (e) {
    if (!off?.()) note(`Couldn't add ${nameOf(path)}: ${e}`);
    else if (joining) void invoke('close', { file: joining.id });
  }
  return false;
}

/** A packet file's types in one tab (`flight.bin`): the first type is the primary, the others slots 2, 3, … on the same
 *  clock, each named `flight.bin · type`. A new tab gets its saved layout, else one that draws every type. */
async function openPacketTypes(path: string, parts: string[], job: OpenJob = {}): Promise<void> {
  await openPathNow(path, parts[0], job);
  if (job.off?.()) return;
  const t = tabs.list.find((x) => x.path === path && x.part === parts[0] && !x.ws && !x.live);
  if (!t) return;
  await showTab(t.key);
  for (const q of parts.slice(1)) if (!job.off?.()) await addToTab(path, undefined, q, job.off);
  if (job.off?.()) return;
  const f = state.file;
  if (!f?.members || f.members.length < 2) return;
  const kept = keptPanes(layoutKey(path, parts[0]), channelNames());
  stack.panes = kept?.length ? kept : togetherLayout(f);
  stack.sel = 0;
  normalize();
  await tick();
  renderPanes();
  state.ovStale = true;
  void requestView('exact');
}

/** Open together: the first file in a tab of its own, the others on its timeline (slots 2, 3, …). */
async function openTogether(paths: string[]): Promise<void> {
  const [first, ...rest] = paths;
  if (!first) return;
  // a tab that was already open keeps the panes it has; a new one gets a layout that draws every file (owner, Nov 15)
  const fresh = !tabs.list.some((x) => x.path === first && !x.ws && !x.live);
  // a new one shows no panes until every file is in: the first file's own layout (a table, say) showed and then turned
  // into the together layout (owner, Nov 30)
  const assembling = fresh && rest.length > 0;
  if (assembling) ui.assembling = `Opening ${paths.length} files together…`;
  try {
    await openPath(first);
    const t = tabs.list.find((x) => x.path === first && !x.ws && !x.live);
    if (t) await showTab(t.key);
    await addingFiles(async () => {
      for (const p of rest) await addToTab(p);
    });
    const f = state.file;
    if (!fresh || !f?.members || f.members.length < 2) {
      // a single file (the others didn't open): its own layout after all
      if (assembling && f && !f.members?.length && t) {
        stack.panes = panesFor(layoutKey(f.info.path, f.info.part), f.info.channels, f.derived.length, timeName(f.info));
        normalize();
        await tick();
        renderPanes();
        void requestView('exact');
      }
      return;
    }
    stack.panes = togetherLayout(f);
    stack.sel = 0;
    normalize();
    await tick();
    renderPanes();
    state.ovStale = true;
    void requestView('exact');
  } finally {
    if (assembling) ui.assembling = null;
  }
}

/** Open together's first layout: a pane per channel the files share (spread like a starter's, each pane holding every file's
 *  copy of its channels), then each file's starter charts for the channels only it has. */
function togetherLayout(f: OpenFile): Pane[] {
  const ms = f.members!;
  const own = ms.map((m) => m.info.channels.map((c, k) => ({ name: c.name, ch: m.first + k, derived: m.derived.some((d) => d.channel === k) })).filter((c) => !c.derived));
  const count = new Map<string, number>();
  for (const l of own) for (const c of l) count.set(c.name, (count.get(c.name) ?? 0) + 1);
  const shared = [...new Set(own.flatMap((l) => l.map((c) => c.name)))].filter((n) => (count.get(n) ?? 0) > 1);
  // the whole layout is a starter's, at most eight channels in four panes: the shared ones first (each with every file's
  // copy), then each file's own in file order (owner, Dec 3: five files gave 24 panes, four for each file's own)
  const items: number[][] = [
    ...shared.map((n) => own.flatMap((l) => l.filter((c) => c.name === n).map((c) => c.ch))),
    ...own.flatMap((l) => l.filter((c) => (count.get(c.name) ?? 0) < 2).map((c) => [c.ch])),
  ];
  return defaultPanes(items.length).map((p) => ({ channels: p.channels.flatMap((k) => items[k]) }));
}

/** The first channel of up to four groups the two files share, a pane each with both files' channel (the names the files have in common). */
function compareLayout(f: OpenFile): Pane[] {
  const [a, b] = f.members!;
  const mine = new Map(b.info.channels.map((c, k) => [c.name, k] as const));
  const common = a.info.channels.map((c, k) => ({ k, name: c.name })).filter((c) => mine.has(c.name) && !a.derived.some((d) => d.channel === c.k));
  const groups = groupChannels(a.path, a.info.channels);
  const picks: number[] = [];
  for (const g of groups) {
    const c = common.find((c) => g.chs.includes(c.k));
    if (c && picks.length < 4) picks.push(c.k);
  }
  for (const c of common) if (picks.length < 4 && !picks.includes(c.k)) picks.push(c.k);
  return picks.map((k) => ({ channels: [k, b.first + mine.get(a.info.channels[k].name)!] }));
}

/** Compare runs: both files in one tab with starts aligned and a pane per channel they share; two files with no channel in common just open together. */
async function compareRuns(a: string, b: string): Promise<void> {
  await openTogether([a]);
  const f = state.file;
  if (!f || f.info.path !== a) return;
  // a pair aligned before, or a folder rule for new pairs, wins; else separate runs line up at their starts (owner, rc.7 14.14)
  const aligned = await addToTab(b);
  if (!f.members || f.members.length < 2) return;
  if (!aligned) await alignSet(2, 'starts', { auto: true });
  const panes = compareLayout(f);
  if (!panes.length) return void note(`${nameOf(a)} and ${nameOf(b)} have no channel in common: they are open together.`);
  stack.panes = panes;
  stack.sel = 0;
  normalize();
  const t = tabs.list.find((x) => x.key === tabs.active);
  if (t) {
    t.name = `${shortOf(a)} vs ${shortOf(b)}`;
    t.compare = true;
  }
  await tick();
  renderPanes();
  state.ovStale = true;
  void requestView('exact');
}

async function closeSlot(slot: number): Promise<void> {
  if (ui.viewer) return;
  const f = state.file;
  const ms = f?.members;
  if (!f || !ms || ms.length < 2 || slot < 1 || slot > ms.length) return;
  const gone = ms[slot - 1];
  await groupApply(f, ms.filter((_, i) => i !== slot - 1));
  void invoke('close', { file: gone.id });
  // the numbers close up: the others' alignment (measured against the primary) stands, unless the primary went
  if (slot === 1) for (let i = 1; i < f.members!.length; i++) if (!f.members![i].align.locked) await alignSet(i + 1, f.members![i].align.method === 'manual' ? 'starts' : f.members![i].align.method);
}

async function makePrimary(slot: number): Promise<void> {
  const f = state.file;
  const ms = f?.members;
  if (!f || !ms || slot < 2 || slot > ms.length) return;
  const keep = ms.map((m) => ({ id: m.id, method: m.align.method, locked: m.align.locked, knots: m.knots }));
  const order = [ms[slot - 1], ...ms.filter((_, i) => i !== slot - 1)];
  for (const x of order) if (!keep.find((k) => k.id === x.id)?.locked) x.knots = [];
  await groupApply(f, order);
  // the others are measured again from the new primary
  for (let i = 1; i < order.length; i++) {
    const k = keep.find((k) => k.id === order[i].id)!;
    if (k.locked) continue;
    const method = order[i].id === ms[0].id ? (overlaps(order[0].own, order[i].own) ? 'clock' : 'starts') : k.method;
    await alignSet(i + 1, method === 'sync' || method === 'events' ? 'starts' : method);
  }
}

/** The request the core wants for a method. */
function alignRequest(f: OpenFile, m: Member, method: AlignMethod, arg: AlignArg = {}): Record<string, unknown> {
  switch (method) {
    case 'manual':
      return { method, seconds: arg.seconds ?? m.align.seconds };
    case 'sync':
      return { method, pairs: m.align.pairs.map(([a, b]) => [String(f.first + BigInt(Math.round(a * 1e9))), String(f.first + BigInt(Math.round(b * 1e9)))]) };
    case 'xcorr':
      return { method, channel: arg.channel ?? null, windows: null };
    case 'timesrc':
      return { method: 'timesource', channel: arg.channel ?? m.align.channel ?? null, in_target: (arg.inTarget ?? m.align.inTarget) || null };
    case 'events':
      return { method, name: arg.channel ?? null };
    case 'plugin':
      return { method, name: arg.plugin ?? m.align.plugin ?? '', params: arg.params ?? m.align.params ?? '' };
    default:
      return { method };
  }
}

/** Methods that fit something: they show their result for a look (Keep or Undo) rather than just applying. */
const FITS: AlignMethod[] = ['sync', 'events', 'xcorr', 'timesrc', 'plugin'];

/** What a method may be given besides its name. */
type AlignArg = { seconds?: number; channel?: string; inTarget?: string; plugin?: string; params?: string; rule?: 'yours' | 'folder'; auto?: boolean };

/** Lines file `slot` up with the primary by `method`; the result is applied, with a preview to keep or undo for methods that fit. */
async function alignSet(slot: number, method: AlignMethod, arg: AlignArg = {}): Promise<boolean> {
  const f = state.file;
  const m = f?.members?.[slot - 1];
  if (!f || !m || slot < 2 || m.align.locked) return false;
  const before = m.knots;
  // Event matching keeps an event's name where the others keep a channel's: neither is a choice for the other
  if ((m.align.method === 'events') !== (method === 'events')) m.align = { ...m.align, channel: undefined };
  try {
    const a = await invoke<AlignOut>('align_estimate', { group: f.id, slot: slot - 1, method: alignRequest(f, m, method, arg) });
    const res: [number, number][] = a.residuals.map(([t, r]) => [Number(BigInt(t) - f.first) / 1e9, r / 1e6]);
    m.align = { ...m.align, method, seconds: method === 'manual' ? (arg.seconds ?? m.align.seconds) : 0, channel: method === 'events' ? arg.channel : (a.channel ?? m.align.channel), inTarget: method === 'timesrc' ? (arg.inTarget ?? m.align.inTarget) : undefined, ...(method === 'plugin' ? { plugin: arg.plugin ?? m.align.plugin, params: arg.params ?? m.align.params ?? '' } : {}), note: a.note ?? undefined, quality: FITS.includes(method) ? a.quality : undefined, residuals: res, preview: FITS.includes(method) && !arg.rule ? { knots: before } : null, rule: arg.rule, auto: arg.auto };
    await setMap(f, slot, a.knots);
    return true;
  } catch (e) {
    // the channels picked stay picked: a Time channel named otherwise in this file fails on the same name until "In
    // this file" picks its own (owner, Dec 4: file 1's pick was dropped, so the second picker never opened)
    const keep = method === 'timesrc' || method === 'xcorr' || method === 'events' ? { channel: 'channel' in arg ? arg.channel : m.align.channel, inTarget: method === 'timesrc' ? ('inTarget' in arg ? arg.inTarget : m.align.inTarget) : m.align.inTarget } : {};
    m.align = { ...m.align, method, ...keep, ...(method === 'plugin' ? { plugin: arg.plugin ?? m.align.plugin, params: arg.params ?? m.align.params ?? '' } : {}), note: String(e).replace(/^Error:\s*/, ''), quality: undefined, residuals: [], preview: null, rule: undefined, auto: arg.auto };
    publishSlots(f);
    return false;
  }
}

/** "Use for new files in this folder": file `slot`'s alignment becomes your rule for new pairs from the folder (Share
 *  writes it to `.tlmbench/alignment.toml`); again, it stops being the rule. */
function alignRuleToggle(slot: number): void {
  const m = state.file?.members?.[slot - 1];
  if (!m || !settings.folder) return;
  const rules = { ...settings.alignRules };
  const rule = ruleFrom(m.align);
  if (sameRule(rules[settings.folder], rule)) delete rules[settings.folder];
  else rules[settings.folder] = rule;
  setSetting('alignRules', rules);
  m.align = { ...m.align, rule: rules[settings.folder] ? 'yours' : undefined };
  publishSlots(state.file!);
}


async function setMap(f: OpenFile, slot: number, knots: [string, string][]): Promise<void> {
  const m = f.members![slot - 1];
  const g = await invoke<GroupOpened>('group_map', { group: f.id, slot: slot - 1, knots });
  m.knots = g.slots[slot - 1].knots;
  Object.assign(m.align, mapFacts(m.knots, m.own[0]));
  if (g.range) [f.first, f.last] = [BigInt(g.range[0]), BigInt(g.range[1])];
  valuesChanged(f);
  if (state.file !== f) return;
  publishSlots(f);
  void loadEvents(true);
  publishRuns(f);
  state.ovStale = true;
  renderPanes();
  void requestView('exact');
  void refreshMeasure();
}

function alignDiscard(slot: number): void {
  const f = state.file;
  const m = f?.members?.[slot - 1];
  if (!f || !m?.align.preview) return;
  const back = m.align.preview.knots;
  m.align = { ...m.align, preview: null, quality: undefined, residuals: [], note: undefined };
  void setMap(f, slot, back);
}

function alignApply(slot: number): void {
  const f = state.file;
  const m = f?.members?.[slot - 1];
  if (!m) return;
  m.align = { ...m.align, preview: null };
  publishSlots(f);
}

function alignNudge(slot: number, seconds: number): void {
  const f = state.file;
  const m = f?.members?.[slot - 1];
  if (!f || !m || m.align.locked) return;
  const d = BigInt(Math.round(seconds * 1e9));
  const knots: [string, string][] = m.knots.length ? m.knots.map(([a, b]) => [a, String(BigInt(b) + d)]) : [['0', String(d)]];
  void setMap(f, slot, knots);
}

function alignLock(slot: number, on: boolean): void {
  const f = state.file;
  const m = f?.members?.[slot - 1];
  if (!m) return;
  m.align = { ...m.align, locked: on };
  publishSlots(f);
}

/** A sync point from the cursors: A is the moment in the primary, B the same moment in this file as drawn now. */
function alignPair(slot: number): void {
  const f = state.file;
  const m = f?.members?.[slot - 1];
  if (!f || !m || state.A == null || state.B == null) return void note('Place cursor A on a moment in file 1 and cursor B on the same moment in this file.');
  const own = mapAt(m.knots, state.B, true);
  m.align = { ...m.align, pairs: [...m.align.pairs, [Number(own - f.first) / 1e9, Number(state.A - f.first) / 1e9]] };
  void alignSet(slot, 'sync');
}

function alignPairs(slot: number, pairs: [number, number][]): void {
  const f = state.file;
  const m = f?.members?.[slot - 1];
  if (!f || !m) return;
  m.align = { ...m.align, pairs };
  if (pairs.length) void alignSet(slot, 'sync');
  else publishSlots(f);
}

function setPrefix(path: string, prefix: string): void {
  const all = { ...settings.filePrefix };
  if (prefix.trim()) all[path] = prefix.trim();
  else delete all[path];
  setSetting('filePrefix', all);
  publishSlots(state.file);
  renderPanes();
}

/** Every open file shows the library as it is now. */
async function reapplyAll(): Promise<void> {
  const files = new Set<OpenFile>();
  for (const t of tabs.list) {
    const f = fileOf(t.key);
    if (f) files.add(f);
  }
  for (const f of files) await reapply(f);
}

/** Adds a recipe to the import profile of a CSV header (or an HDF5 or MAT file's arrays): every file with that header
 *  gets it (S5.1-10), the open ones at once (owner, rc.3 test plan 5.3: they got it only when opened again). The paths of the open files it reaches. */
async function recipeToProfile(path: string, name: string): Promise<string[]> {
  const f = (await invoke<Inspected[]>('import_inspect', { paths: [path] }))[0];
  if (!f?.inspection) return [path];
  const header = f.inspection.columns.map((c) => c.source);
  const base: Profile = f.found.exact ?? profileOf[path] ?? { time: { type: 'auto' }, rate: { type: 'as_recorded' }, columns: [] };
  const profile: Profile = { ...base, recipes: [...new Set([...(base.recipes ?? []), name])] };
  await invoke('profile_save', { header, profile });
  fileStatsStale();
  profileOf[path] = profile;
  // the open files read with the same header: every tab's files, a tab of several files' each one
  const open = new Set<string>();
  for (const t of tabs.list) {
    const of = fileOf(t.key);
    if (!of) continue;
    if (of.members) for (const m of of.members) open.add(m.path);
    else open.add(of.info.path);
  }
  open.delete(path);
  const others = [...open];
  if (!others.length) return [path];
  const same = (a: string[], b: string[]) => a.length === b.length && [...a].sort().join('\u0000') === [...b].sort().join('\u0000');
  const found = await invoke<Inspected[]>('import_inspect', { paths: others }).catch(() => [] as Inspected[]);
  const matched = found.filter((o) => o.inspection && same(o.inspection.columns.map((c) => c.source), header)).map((o) => o.path);
  for (const p of matched) profileOf[p] = { ...(profileOf[p] ?? profile), recipes: profile.recipes };
  return [path, ...matched];
}

async function deriveSubmit(): Promise<void> {
  const f = state.file;
  if (!f || derive.busy || !derive.status.ok) return;
  derive.busy = true;
  derive.error = '';
  const editingName = derive.editing;
  const name = derive.name.trim() || 'Derived';
  const old = editingName ? recipes.list.find((r) => r.name === editingName) : undefined;
  const recipe: Recipe = {
    name,
    expr: derive.expr.trim(),
    unit: derive.unit.trim() || null,
    category: derive.category.trim() || 'Derived',
    decimals: derive.decimals,
    automatic: derive.scope === 'auto' ? true : derive.scope === 'keep' ? (old?.automatic ?? false) : false,
  };
  // in a tab of several files, a new recipe that reads one other file's channels only is that file's own: kept in its
  // names, for its path, so it comes back when the file opens alone or in another tab (owner, Dec 3: it was kept for
  // file 1 as `"speed·2" * 3.6`, which nothing could apply again)
  const own = !editingName && f.members && f.members.length > 1 ? oneFileExpr(recipe.expr, prefixesOf(f), (k, n) => !!f.members![k - 1]?.info.channels.some((c) => c.name === n)) : null;
  const ownM = own ? f.members![own.slot - 1] : null;
  if (own) recipe.expr = own.expr;
  const target = ownM?.path ?? f.info.path;
  try {
    await invoke('recipe_save', { recipe, replacing: editingName });
    // a rename: files that had the recipe keep it under its new name
    if (editingName && editingName !== name) {
      const swap = (m: Record<string, string[]>) => Object.fromEntries(Object.entries(m).map(([k, v]) => [k, v.map((n) => (n === editingName ? name : n))]));
      setSetting('fileRecipes', swap(settings.fileRecipes));
      setSetting('fileRecipesOff', swap(settings.fileRecipesOff));
    }
    if (!editingName && derive.scope === 'profile') {
      // the files open with this header get it as this one does; reapplyAll below computes it for each
      const reach = await recipeToProfile(target, name);
      setSetting('fileRecipes', { ...settings.fileRecipes, ...Object.fromEntries(reach.map((p) => [p, dedupe([...(settings.fileRecipes[p] ?? []), name])])) });
    }
    if (!editingName && derive.scope === 'file') setSetting('fileRecipes', { ...settings.fileRecipes, [target]: dedupe([...(settings.fileRecipes[target] ?? []), name]) });
    // an automatic recipe on a file that had left it out comes back
    if (recipe.automatic && settings.fileRecipesOff[target]?.includes(name)) setSetting('fileRecipesOff', { ...settings.fileRecipesOff, [target]: settings.fileRecipesOff[target].filter((n) => n !== name) });
    await refreshRecipes();
    derive.open = false;
    renamed = editingName && editingName !== name ? { [editingName]: name } : {};
    try {
      await reapplyAll();
    } finally {
      renamed = {};
    }
    if (!editingName) {
      const shown = own ? `${name}·${own.slot}` : name;
      const ch = f.info.channels.findIndex((c, i) => c.name === shown && f.derived.some((d) => d.channel === i));
      if (ch >= 0) addChannels([ch]);
    }
  } catch (e) {
    derive.error = `Couldn't save it: ${e}`;
  } finally {
    derive.busy = false;
  }
}

/** Add to this file (a pinned recipe, the Recipes list): recipe `name` on the file in front; in a tab of several files,
 *  on each file that has every channel it reads (file 1 when none has, as a recipe reading several files is file 1's). */
async function recipeToFront(name: string): Promise<void> {
  const f = state.file;
  if (!f) return void note('Open a recording first: a recipe is added to the file in front.');
  const r = recipes.list.find((x) => x.name === name);
  const ms = membersOf(f);
  const reads = exprNames(r?.expr ?? '');
  const fits = (m: (typeof ms)[number]) => reads.every((t) => t.name.split('|').some((a) => m.info.channels.some((c) => c.name === a)));
  const to = ms.length > 1 ? ms.filter((m) => reads.length && fits(m)).map((m) => m.path) : [];
  const paths = to.length ? [...new Set(to)] : [ms[0]?.path ?? f.info.path];
  const att = { ...settings.fileRecipes };
  const off = { ...settings.fileRecipesOff };
  for (const p of paths) {
    att[p] = dedupe([...(att[p] ?? []), name]);
    if (off[p]?.includes(name)) off[p] = off[p].filter((n) => n !== name);
  }
  setSetting('fileRecipes', att);
  setSetting('fileRecipesOff', off);
  await reapplyAll();
  note(`Added ${name} to ${paths.map(nameOf).join(' and ')}.`);
}

/** Takes a derived channel off this file (an attached recipe is detached; an automatic one is left out) or deletes its recipe; Undo puts it back. */
async function deriveRemove(ch: number, from: 'file' | 'all'): Promise<void> {
  const f = state.file;
  const d = f?.derived.find((x) => x.channel === ch);
  if (!f || !d) return;
  const path = f.info.path;
  const was = recipes.list.find((r) => r.name === d.name);
  const snapshot = { att: settings.fileRecipes, off: settings.fileRecipesOff };
  const without = (m: Record<string, string[]>) => Object.fromEntries(Object.entries(m).map(([k, v]) => [k, v.filter((n) => n !== d.name)]));
  if (from === 'file') {
    setSetting('fileRecipes', { ...settings.fileRecipes, [path]: (settings.fileRecipes[path] ?? []).filter((n) => n !== d.name) });
    if (d.automatic) setSetting('fileRecipesOff', { ...settings.fileRecipesOff, [path]: dedupe([...(settings.fileRecipesOff[path] ?? []), d.name]) });
  } else {
    await invoke('recipe_delete', { name: d.name });
    setSetting('fileRecipes', without(settings.fileRecipes));
    setSetting('fileRecipesOff', without(settings.fileRecipesOff));
  }
  await refreshRecipes();
  await reapplyAll();
  const where = from === 'all' ? 'every file' : nameOf(path);
  note(`Removed ${d.name} from ${where}.`);
  ui.undo = () => {
    void (async () => {
      if (from === 'all' && was) await invoke('recipe_save', { recipe: was, replacing: null });
      setSetting('fileRecipes', snapshot.att);
      setSetting('fileRecipesOff', snapshot.off);
      await refreshRecipes();
      await reapplyAll();
      ui.note = '';
      ui.undo = null;
    })();
  };
}

// ---------- The Recipes manager ----------

async function recipesOpen(): Promise<void> {
  await Promise.all([refreshRecipes(), loadProfiles()]);
  Object.assign(manager, { open: true, panel: '', text: '', error: '' });
}

async function loadProfiles(): Promise<void> {
  manager.profiles = await invoke<SavedProfile[]>('profile_list').catch(() => [] as SavedProfile[]);
}

/** Changes fields of an import profile (null or '' takes one out) and keeps it; files opened with it afterwards use them. */
async function profileChange(header: string[], patch: Record<string, unknown>): Promise<void> {
  const cur = manager.profiles.find((p) => p.header.join('\u0000') === header.join('\u0000'));
  if (!cur) return;
  const next: Record<string, unknown> = { ...cur.profile, ...patch };
  for (const k of Object.keys(next)) if (next[k] == null || next[k] === '' || (Array.isArray(next[k]) && k !== 'columns' && !(next[k] as unknown[]).length)) delete next[k];
  try {
    await invoke('profile_save', { header, profile: next });
    fileStatsStale();
  } catch (e) {
    manager.error = `Couldn't save the profile: ${e}`;
    return;
  }
  manager.error = '';
  await loadProfiles();
}

/** Makes the tab in front the starter layout of an import profile: the panes are kept as a layout of that name. */
function profileLayoutFromTab(header: string[]): void {
  const f = state.file;
  const cur = manager.profiles.find((p) => p.header.join('\u0000') === header.join('\u0000'));
  if (!f || !cur) return void note('Open a file with this profile and arrange its panes first.');
  const base = cur.profile.name?.trim() || header.slice(0, 2).join(', ');
  let name = `${base} layout`;
  for (let n = 2; findWs(name) && n < 50; n++) name = `${base} layout ${n}`;
  storeWs(toWorkspace(name, stack.panes, channelNames(), stack.colors));
  void profileChange(header, { layout: name });
  note(`Saved the panes in front as the layout "${name}": files with this profile open with it.`);
}

async function profileForget(header: string[]): Promise<void> {
  await invoke('profile_delete', { header }).catch(() => {});
  fileStatsStale();
  await loadProfiles();
}

/** Deletes a recipe from the library and every file; Undo puts it back. */
async function recipeDelete(name: string): Promise<void> {
  const was = recipes.list.find((r) => r.name === name);
  if (!was) return;
  const snap = { att: settings.fileRecipes, off: settings.fileRecipesOff };
  const without = (m: Record<string, string[]>) => Object.fromEntries(Object.entries(m).map(([k, v]) => [k, v.filter((n) => n !== name)]));
  try {
    await invoke('recipe_delete', { name });
  } catch (e) {
    return note(`Couldn't delete it: ${e}`);
  }
  setSetting('fileRecipes', without(settings.fileRecipes));
  setSetting('fileRecipesOff', without(settings.fileRecipesOff));
  await refreshRecipes();
  await reapplyAll();
  note(`Deleted recipe ${name}.`);
  ui.undo = () => {
    void (async () => {
      await invoke('recipe_save', { recipe: was, replacing: null });
      setSetting('fileRecipes', snap.att);
      setSetting('fileRecipesOff', snap.off);
      await refreshRecipes();
      await reapplyAll();
      ui.note = '';
      ui.undo = null;
    })();
  };
}

async function recipeDuplicate(name: string): Promise<void> {
  const r = recipes.list.find((x) => x.name === name);
  if (!r) return;
  let copy = `${name} copy`;
  for (let n = 2; recipes.list.some((x) => x.name === copy); n++) copy = `${name} copy ${n}`;
  await invoke('recipe_save', { recipe: { ...r, name: copy, automatic: false }, replacing: null });
  await refreshRecipes();
}

async function recipeAuto(name: string, on: boolean): Promise<void> {
  const r = recipes.list.find((x) => x.name === name);
  if (!r) return;
  await invoke('recipe_save', { recipe: { ...r, automatic: on }, replacing: name });
  await refreshRecipes();
  await reapplyAll();
}

async function recipesImport(text: string): Promise<void> {
  try {
    const names = await invoke<string[]>('recipes_import', { text });
    if (!names.length) throw new Error('No [[recipe]] tables found in that text.');
    await refreshRecipes();
    await reapplyAll();
    Object.assign(manager, { panel: '', text: '', error: '' });
    note(`Imported ${names.length} recipe${names.length === 1 ? '' : 's'}: ${names.join(', ')}.`);
  } catch (e) {
    manager.error = `Couldn't import that: ${e}`;
  }
}

function exportOpen(): void {
  const ctx = exportContext();
  if (!ctx) return;
  Object.assign(exp, { open: true, busy: false, error: '', result: '', ctx });
}

/** Export…: asks where, then the core writes the file and its channel list. */
async function exportGo(): Promise<void> {
  const ctx = exp.ctx;
  const f = state.file;
  if (!ctx || !f || exp.busy) return;
  const o = settings.exportData;
  const range = o.range === 'cursors' && !ctx.cursors ? 'view' : o.range;
  const span = range === 'all' ? null : range === 'cursors' ? ctx.cursors! : ctx.view;
  const chans = o.channels === 'all' ? ctx.all : ctx.tab;
  exp.error = '';
  exp.result = '';
  const folder = await openDialog({ directory: true, title: 'Export to' });
  if (typeof folder !== 'string') return;
  exp.busy = true;
  try {
    const out = `${folder.replace(/[\\/]$/, '')}${sep(folder)}${ctx.base}.${FORMATS[o.format][1]}`;
    const w = await invoke<{ path: string; channelsFile: string; rows: number; bytes: number }>('export_data', {
      req: { file: f.id, format: o.format, out, channels: chans.map((c) => c[0]), from: span ? String(span[0]) : null, until: span ? String(span[1]) : null, layout: o.layout, time: o.time, raw: o.raw, resampleHz: o.resample ? o.hz : null },
    });
    exp.result = `Wrote ${w.rows.toLocaleString('en-US')} rows of ${chans.length} channel${chans.length === 1 ? '' : 's'} to ${nameOf(w.path)} and ${nameOf(w.channelsFile)} in ${folder}.`;
    // Done: the dialog closes and the note says what was written (sheet F10), as Export to HTML… does.
    exp.open = false;
    note(exp.result, () => void invoke('reveal_path', { path: w.path }).catch((e) => note(`Couldn't show it: ${e}`)), REVEAL);
    ui.noteOk = true;
  } catch (e) {
    exp.error = `Couldn't export: ${e}`;
  } finally {
    exp.busy = false;
  }
}

// ---------- Export to HTML… ----------

/** The channels the tab's panes show, and those shown in any view but a chart (they keep raw samples in a Light export). */
function htmlChannels(): { layout: number[]; raw: number[] } {
  const f = state.file;
  const n = f?.info.channels.length ?? 0;
  const inPanes = (keep: (p: (typeof stack.panes)[number]) => boolean) => [...new Set(stack.panes.filter(keep).flatMap((p) => p.channels))].filter((c) => c < n).sort((a, b) => a - b);
  return { layout: inPanes(() => true), raw: inPanes((p) => !!p.mode && p.mode !== 'chart') };
}

function htmlSetsRunning(): string[] {
  const f = state.file;
  return f ? setsFor(f.info.path, layoutNow()).map((s) => s.name) : [];
}

/** Export to HTML…: what the tab shows, and the sizes of the two modes before anything is written. */
function htmlOpen(): void {
  const ctx = exportContext();
  if (!ctx) return;
  const { layout, raw } = htmlChannels();
  Object.assign(html, { open: true, busy: false, error: '', result: '', ctx, sizes: null, layout, raw, sets: htmlSetsRunning() });
  void htmlSizes();
}

async function htmlSizes(): Promise<void> {
  const f = state.file;
  if (!f || !html.ctx) return;
  const o = settings.exportHtml;
  const chans = o.channels === 'all' ? f.info.channels.map((_, c) => c) : html.layout;
  const raw = html.raw.filter((c) => chans.includes(c));
  try {
    const s = await invoke<{ full: number; light: number; budget: number; overhead: number }>('export_html_sizes', { file: f.id, channels: chans, raw });
    if (html.open) html.sizes = s;
  } catch {
    html.sizes = null;
  }
}

/** What a "Show in Finder" button is called here. */
const REVEAL = /Mac/.test(navigator.platform) ? 'Show in Finder' : /Win/.test(navigator.platform) ? 'Show in Explorer' : 'Show in folder';

/** Export…: asks where, then the dialog closes and the core writes the folder (the viewer and the data) there, with its
 * progress under the top bar; the note at the end says where it went, with Show in Finder (sheet F1). */
async function htmlGo(): Promise<void> {
  const ctx = html.ctx;
  const f = state.file;
  if (!ctx || !f || html.busy || ui.task) return;
  const o = settings.exportHtml;
  const one = o.format === 'file';
  const folder = one ? null : await openDialog({ directory: true, title: 'Export to' });
  const file = one ? await saveDialog({ defaultPath: `${ctx.base}.html`, filters: [{ name: 'HTML page', extensions: ['html'] }] }) : null;
  if (one ? typeof file !== 'string' : typeof folder !== 'string') return;
  const chans = o.channels === 'all' ? f.info.channels.map((_, c) => c) : html.layout;
  const raw = html.raw.filter((c) => chans.includes(c));
  const secs = (t: bigint) => Number(t - f.first) / 1e9;
  const layout = { ...toWorkspace(frontTab()?.ws ?? ctx.base, stack.panes, channelNames(), stack.colors), view: [secs(state.t0), secs(state.t1)] };
  // check tiles carry their result as it is now: the export shows that snapshot and runs no checks (owner, Dec 12)
  for (const p of layout.panes)
    p.checkTiles = p.checkTiles?.map((t) => {
      const o = outcomeOf(ui.path, t.set, t.check);
      return o ? { set: t.set, check: t.check, snap: { verdict: o.verdict, key: keyText(o), count: o.count, secs: o.secs, first: places(o)[0] ? [places(o)[0].start, places(o)[0].end] : null } } : { set: t.set, check: t.check };
    });
  const span = o.range === 'all' ? null : ctx.view;
  // the exported channels' limits, looks and value labels as they are now (the folder's where they win), so the viewer
  // draws them as the app does; without them it showed no limits of yours and its own decimals (owner, Dec 21)
  const looks: Record<string, ChannelDisplay> = {};
  const limits: Record<string, Limits> = {};
  const labels: Record<string, Record<string, string>> = {};
  for (const c of chans) {
    const name = ui.channels[c]?.name;
    if (!name) continue;
    const { alias, color, unit, width, dash, step } = chDisp(c);
    // the decimals the app shows, the person's or those it learned, so the viewer's values read the same
    const dec = chDisp(c).dec ?? decs[`${f.id}:${c}`];
    const look = Object.fromEntries(Object.entries({ alias, color, dec, unit, width, dash, step }).filter(([, v]) => v != null)) as ChannelDisplay;
    if (Object.keys(look).length) looks[name] = look;
    const lim = chLimits(c);
    if (hasLimits(lim)) limits[chBase(c)] = lim;
    const lab = labelsOf(chBase(c));
    if (lab && Object.keys(lab).length) labels[chBase(c)] = lab;
  }
  const out = one ? file! : `${folder!.replace(/[\\/]$/, '')}${sep(folder!)}${ctx.base}-export`;
  const where = one ? ` in ${nameOf(file!.replace(/[\\/][^\\/]*$/, '')) || file}` : ` in ${folder}`;
  Object.assign(html, { open: false, busy: true, error: '', result: '' });
  ui.task = { label: `Exporting ${ctx.base} to HTML`, done: 0, total: 1 };
  const stop = await listen<{ done: number; total: number }>('html-export-progress', (e) => ui.task && Object.assign(ui.task, e.payload));
  try {
    const w = await invoke<{ out: string; viewer: boolean; bytes: number; report: { mode: string; bytes: number; trimmed: boolean } }>('export_html', {
      req: { file: f.id, out, layout, channels: chans, raw, mode: o.mode, budget: one ? null : Math.round(Math.max(1, o.budget || 250) * 1048576), from: span ? String(span[0]) : null, until: span ? String(span[1]) : null, sets: o.checks ? html.sets : [], widgets: settings.customWidgets, detail: htmlDetail(o), connectGaps: settings.gapLines === 'connect', channelLooks: looks, limits, labels, single: one, singleLimit: one ? Math.round(Math.max(1, o.limit) * 1048576) : null },
    });
    const sz = one ? w.bytes : w.report.bytes;
    const mb = (sz / 1048576).toFixed(sz > 1e7 ? 0 : 1);
    html.result = `Exported to ${nameOf(w.out)}${where}: ${mb} MB, ${w.report.mode === 'full' ? 'Full' : 'Light'}${w.report.trimmed ? ', trimmed to fit' : ''}.${w.viewer ? '' : ' This build has no viewer: the folder holds the data only.'}`;
    note(html.result, () => void invoke('reveal_path', { path: w.out }).catch((e) => note(`Couldn't show it: ${e}`)), REVEAL);
    ui.noteOk = true;
  } catch (e) {
    html.error = `Couldn't export: ${e}`;
    note(html.error, htmlOpen, 'Try again');
  } finally {
    stop();
    ui.task = null;
    html.busy = false;
  }
}

/** Settings › Reset app… (owner decision 1, sheet A3): removes what was ticked. The core removes what the cache holds
 * (import profiles, recipes, check sets, your events, alignments, and the summaries with "cache"); settings, layouts and
 * widgets are reset here. Nothing beside the data is touched. */
async function resetApp(what: string[]): Promise<void> {
  const has = (k: string) => what.includes(k);
  const kinds = ['profiles', 'recipes', 'checks', 'events', 'alignments'].filter(has);
  // what a tab keeps apart from its settings
  if (ui.browserOnly && has('remembered')) (tabReports.clear(), kinds.push('reports'));
  try {
    if (kinds.length) await invoke('reset_app', { kinds });
    if (has('cache')) await invoke('cache_clear');
  } catch (e) {
    return note(`Couldn't reset: ${e}`);
  }
  // Settings resets what Settings shows; "Things the app remembers" the rest (sheet R3). Layouts and widgets go only when
  // ticked themselves, whichever of those two is.
  const own: (keyof typeof settings)[] = ['layouts', 'layoutNames', 'workspaces', 'customWidgets', 'trustedWidgetSources'];
  const keep = (Object.keys(settings) as (keyof typeof settings)[]).filter((k) =>
    own.includes(k) || (REMEMBERED.includes(k) ? !has('remembered') : !has('settings')));
  if (has('profiles')) fileStatsStale();
  if (has('remembered')) late = null;
  if (has('settings') || has('remembered')) resetAllSettings(keep);
  if (has('layouts')) (setSetting('workspaces', []), setSetting('layouts', {}), setSetting('layoutNames', {}));
  if (has('widgets')) (setSetting('customWidgets', []), setSetting('trustedWidgetSources', []));
  await Promise.all([refreshRecipes(), loadCheckSets()]);
  if (state.file) await loadEvents();
  note(`Reset: ${what.length} ${what.length === 1 ? 'item' : 'items'}. Files open as if for the first time where their import settings went.`);
}

/** What Save the view as an image… pictures: the panes to save as they are laid out on screen (rows, columns, sizes and
 * every view, not only charts: rc.3 test plan 10.4), as the part of the page they cover, in client pixels. A layout
 * taller than the window is pictured as far as the stack shows it (`cut`). */
function imageRegion(): { panes: number[]; x: number; y: number; w: number; h: number } | null {
  // the whole layout, the panes scrolled out of view too (owner, Dec 6: rc.5 test plan 10.4 saved only what showed)
  const which = settings.exportImage.what === 'sel' ? [stack.sel] : stack.panes.map((_, i) => i);
  const rects = which.map((i) => stackEl.querySelector(`section.pane[data-pane="${i}"]`)?.getBoundingClientRect()).filter((r): r is DOMRect => !!r && r.width > 0 && r.height > 0);
  if (!rects.length) return null;
  const x = Math.floor(Math.min(...rects.map((r) => r.left)));
  const y = Math.floor(Math.min(...rects.map((r) => r.top)));
  const w = Math.ceil(Math.max(...rects.map((q) => q.right)) - x);
  const h = Math.ceil(Math.max(...rects.map((q) => q.bottom)) - y);
  return { panes: which, x, y, w, h };
}
type ImageRegion = NonNullable<ReturnType<typeof imageRegion>>;

/** The stack's elements an image leaves out: panes not saved, the drop gaps, and the buttons that show on selection or
 * under the pointer (a pane's actions, a chip's ×, a widget's menu). */
const imageSkip = (panes: number[]) => (el: Element) =>
  (el.matches('section.pane') && !panes.includes(Number((el as HTMLElement).dataset.pane))) || el.matches('.dropgap, .tip, [role="tooltip"], .pmore, .cx, .gwt');

/** The page's own background behind the panes. */
function imageBg(): string {
  for (let el: Element | null = stackEl; el; el = el.parentElement) {
    const c = getComputedStyle(el).backgroundColor;
    if (c && c !== 'transparent' && !/rgba\([^)]*,\s*0\)$/.test(c)) return c;
  }
  return tokens()['--bg'];
}

/** Opens Save the view as an image…. */
function imageOpen(): void {
  const f = state.file;
  if (!f) return;
  Object.assign(img, { open: true, busy: false, error: '', result: '', panes: stack.panes.length, sel: stack.sel, base: exportBase(f) });
}

/** Runs `paint` with the selected pane drawn as unselected: the selection is the screen's, not the picture's (audit,
 *  Dec 11). Synchronous, so the screen never shows it. */
function unselected<T>(paint: () => T): T {
  const el = stackEl.querySelector('section.pane.sel');
  el?.classList.remove('sel');
  try {
    return paint();
  } finally {
    el?.classList.add('sel');
  }
}

/** The image as a PNG: the panes' elements painted as on screen, and the chart canvases over them as they are drawn now
 * (traces, axes, cursors, markers). */
async function imagePng(g: ImageRegion, scale: number): Promise<Uint8Array> {
  const origin = { x: g.x, y: g.y };
  const skip = imageSkip(g.panes);
  const images = await preloadSvg(stackEl, origin, skip);
  // a canvas has a largest size: a very tall layout is saved smaller rather than not at all
  scale = Math.min(scale, IMAGE_MAX / g.w, IMAGE_MAX / g.h);
  const out = document.createElement('canvas');
  out.width = Math.round(g.w * scale);
  out.height = Math.round(g.h * scale);
  const c = out.getContext('2d')!;
  c.scale(scale, scale);
  c.fillStyle = imageBg();
  c.fillRect(0, 0, g.w, g.h);
  unselected(() => paintDom(stackEl, origin, new CanvasPainter(c, images), skip, true));
  imageCharts(c, g);
  (window as unknown as { __tlmImage?: HTMLCanvasElement }).__tlmImage = out;
  return new Promise((ok, no) =>
    out.toBlob((b) => {
      if (b) void b.arrayBuffer().then((a) => ok(new Uint8Array(a)));
      else no(new Error('the browser made no image'));
    }, 'image/png'),
  );
}

/** The largest side of a saved PNG, in pixels (browsers refuse bigger canvases). */
const IMAGE_MAX = 16384;

/** Copies the charts into the image `c` (in the region's pixels): the chart canvases hold only what is in view, so the
 *  stack is scrolled over the region a window at a time, each window drawn and copied, and put back as it was. */
function imageCharts(c: CanvasRenderingContext2D, g: ImageRegion): void {
  const gl = $<HTMLCanvasElement>('gl');
  const v = stackEl.getBoundingClientRect();
  const view = { x: v.left + stackEl.clientLeft, y: v.top + stackEl.clientTop, w: stackEl.clientWidth, h: stackEl.clientHeight };
  if (view.w <= 0 || view.h <= 0) return;
  const s0 = { l: stackEl.scrollLeft, t: stackEl.scrollTop };
  try {
    for (let ty = 0; ty < g.h; ty += view.h) {
      for (let tx = 0; tx < g.w; tx += view.w) {
        stackEl.scrollLeft = s0.l + g.x + tx - view.x;
        stackEl.scrollTop = s0.t + g.y + ty - view.y;
        // how far the stack moved (a scroll stops at its end), in the client pixels the region was measured in
        const dx = stackEl.scrollLeft - s0.l;
        const dy = stackEl.scrollTop - s0.t;
        const x0 = Math.max(view.x + dx, g.x + tx);
        const y0 = Math.max(view.y + dy, g.y + ty);
        const x1 = Math.min(view.x + dx + view.w, g.x + Math.min(g.w, tx + view.w));
        const y1 = Math.min(view.y + dy + view.h, g.y + Math.min(g.h, ty + view.h));
        if (x1 <= x0 || y1 <= y0) continue;
        draw(); // the GL canvas is only readable in the task that drew it
        for (const cv of [gl, overlay]) {
          const r = cv.getBoundingClientRect();
          if (!r.width || !r.height) continue;
          const k = cv.width / r.width;
          c.drawImage(cv, (x0 - dx - r.left) * k, (y0 - dy - r.top) * k, (x1 - x0) * k, (y1 - y0) * k, x0 - g.x, y0 - g.y, x1 - x0, y1 - y0);
        }
      }
    }
  } finally {
    stackEl.scrollLeft = s0.l;
    stackEl.scrollTop = s0.t;
    draw();
  }
}

/** The image as SVG: the panes' elements as SVG elements where they sit, and over each chart the axes and cursors the
 * screen draws (recorded from the same functions) with each trace as a line from the points the core sent. */
function imageSvg(g: ImageRegion): string {
  const tk = tokens();
  const style: AxesStyle = { grid: tk['--grid'], muted: tk['--fg-muted'], mono: tk['--font-data'], timeLabels: false };
  const span = Number(state.t1 - state.t0);
  const painter = new SvgPainter('k');
  painter.fill({ x: 0, y: 0, w: g.w, h: g.h }, 0, imageBg());
  unselected(() => paintDom(stackEl, { x: g.x, y: g.y }, painter, imageSkip(g.panes), true));
  const parts: string[] = [...painter.out];
  const c = center.getBoundingClientRect();
  g.panes.filter((i) => hasPlot(i)).forEach((i, k) => {
    const inner: string[] = [];
    const plot = plotRect(i);
    // the plot in the picture's coordinates
    const r: Rect = { x: plot.x + c.left - g.x, y: plot.y + c.top - g.y, w: plot.w, h: plot.h };
    const ctx = new SvgContext();
    const ranges = isSpec(i) ? ({ u0: specAxis(i) } as Record<AxisKey, YAxis>) : paneY[i];
    if (!ranges) return;
    drawAxes(ctx as unknown as CanvasRenderingContext2D, r, { t0: state.t0, t1: state.t1, left: ranges.u0, right: ranges.u1 }, { ...style, timeLabels: labelled(i) });
    const main = isSpec(i) ? null : state.layers[i];
    const keys = ranges.u1 ? ['u0', 'u1'] : ['u0'];
    const keyOf = new Map(panes()[i].map((ch) => [ch, keys.length > 1 ? axisKey(i, ch) : 'u0']));
    inner.push(...ctx.out);
    const spec = isSpec(i) ? specOf(i).reply : null;
    const picture = spec && specImage(specOf(i), stack.panes[i].spec?.span ?? SPAN_DB, tk);
    if (spec && picture) {
      const at = specPlace(spec, r, ranges.u0.min, ranges.u0.max);
      inner.push(svg.group(0, 0, [svg.image(picture.toDataURL('image/png'), at.x, at.y, at.w, at.h)], [r.x, r.y, r.w, r.h], `clip${k}`));
    }
    if (main && span > 0) {
      const lines: string[] = [];
      for (const ch of panes()[i]) {
        const t = main.traces.get(ch);
        const yr = ranges[keyOf.get(ch) ?? 'u0'];
        if (!t || !yr || t.log !== !!yr.log) continue;
        const xa = (2 * main.xScaleNs) / span;
        const xb = (2 * Number(main.originNs - state.t0)) / span - 1;
        const ya = 2 / (yr.max - yr.min);
        const yb = (-2 * yr.min) / (yr.max - yr.min) - 1;
        let run: string[] = [];
        const flush = () => {
          if (run.length > 1) lines.push(svg.polyline(run.join(' '), colorOf(ch), LINE_WIDTH * lineOf(ch).width, lineOf(ch).dash));
          run = [];
        };
        for (let p = 0; p < t.x.length; p++) {
          const yv = t.y[p];
          if (!Number.isFinite(yv)) {
            flush();
            continue;
          }
          const px = r.x + ((xa * t.x[p] + xb + 1) / 2) * r.w;
          const py = r.y + (1 - (ya * yv + yb + 1) / 2) * r.h;
          run.push(`${Math.round(px * 100) / 100},${Math.round(py * 100) / 100}`);
        }
        flush();
      }
      inner.push(svg.group(0, 0, lines, [r.x, r.y, r.w, r.h], `clip${k}`));
    }
    const cur = new SvgContext();
    drawCursors(cur as unknown as CanvasRenderingContext2D, r, tk);
    inner.push(...cur.out);
    parts.push(svg.group(0, 0, inner));
  });
  return svg.doc(g.w, g.h, parts);
}

/** Saves text in a browser, which can't ask where: a download named `name`. */
function saveDownload(name: string, type: string, data: BlobPart): void {
  const url = URL.createObjectURL(new Blob([data], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
  note(`Saved ${name} to your downloads.`);
}

/** Save in a browser: the image as a download named `name`. */
async function imageDownload(g: ImageRegion, name: string): Promise<void> {
  const o = settings.exportImage;
  img.busy = true;
  try {
    const late = await spectrogramsReady(g.panes);
    const bytes = o.format === 'png' ? await imagePng(g, o.scale) : new TextEncoder().encode(imageSvg(g));
    saveDownload(name, o.format === 'png' ? 'image/png' : 'image/svg+xml', bytes as BlobPart);
    const n = g.panes.length;
    img.result = `Saved ${name} (${n} pane${n === 1 ? '' : 's'}) to your downloads.${late}`;
    img.open = false;
    note(img.result);
    ui.noteOk = true;
  } catch (e) {
    img.error = `Couldn't save the image: ${e}`;
  } finally {
    img.busy = false;
  }
}

/** Save: asks where, then writes the image the core gives no part in: the page makes it and the core writes the bytes. */
async function imageGo(): Promise<void> {
  const o = settings.exportImage;
  if (img.busy) return;
  const region = imageRegion();
  if (!region) {
    img.error = 'No pane on screen to save.';
    return;
  }
  img.error = '';
  img.result = '';
  const name = `${img.base}${o.what === 'all' ? '' : `-pane-${stack.sel + 1}`}.${o.format}`;
  // a browser tab or an export's viewer can't ask where: the image is a download (the browser's own folder)
  if (ui.browserOnly || ui.viewer) return imageDownload(region, name);
  const path = await saveDialog({ defaultPath: name, filters: [{ name: o.format === 'png' ? 'PNG image' : 'SVG drawing', extensions: [o.format] }] });
  if (!path) return;
  img.busy = true;
  try {
    const g = region;
    const late = await spectrogramsReady(g.panes);
    const bytes = o.format === 'png' ? await imagePng(g, o.scale) : new TextEncoder().encode(imageSvg(g));
    const n = g.panes.length;
    await invoke('save_file', { path, bytes: Array.from(bytes) });
    img.result = `Saved ${nameOf(path)} (${n} pane${n === 1 ? '' : 's'}).${late}`;
    img.open = false;
    note(img.result, () => void invoke('reveal_path', { path }).catch((e) => note(`Couldn't show it: ${e}`)), REVEAL);
    ui.noteOk = true;
  } catch (e) {
    img.error = `Couldn't save the image: ${e}`;
  } finally {
    img.busy = false;
  }
}
// ---------- interaction ----------

const setMode = (m: Mode) => setSetting('mode', m);

/** The pane and plot rectangle under a pointer event, if any. */
function paneAt(e: { clientX: number; clientY: number }): { i: number; r: Rect; x: number } | null {
  const c = center.getBoundingClientRect();
  const x = e.clientX - c.left;
  const y = e.clientY - c.top;
  for (let i = 0; i < stack.panes.length; i++) {
    const r = plotRect(i);
    if (r.w <= 0) continue;
    const inX = x >= r.x - PAD.left && x <= r.x + r.w + rightPad();
    if (inX && y >= r.y - 4 && y <= r.y + r.h + 4) return { i, r, x };
  }
  return null;
}

/** The time under the pointer on a chart's plot, for its right-click menu; null off every plot. */
function timeAtPointer(clientX: number, clientY: number): { pane: number; t: bigint } | null {
  const hit = paneAt({ clientX, clientY });
  if (!hit || hit.x < hit.r.x || hit.x > hit.r.x + hit.r.w) return null;
  return { pane: hit.i, t: tAt(hit.r, hit.x) };
}

function nearCursor(r: Rect, x: number): 'A' | 'B' | null {
  let best: 'A' | 'B' | null = null;
  let bd = 7;
  for (const k of ['A', 'B'] as const) {
    const t = state[k];
    if (t == null || t < state.t0 || t > state.t1) continue;
    const d = Math.abs(xAt(r, t) - x);
    if (d < bd) [bd, best] = [d, k];
  }
  return best;
}

function placeCursor(which: 'A' | 'B', t: bigint): void {
  if (isLocked() && !settings.lockCursors) return void locked();
  state[which] = t;
  linkSend();
  scheduleDraw();
  void refreshMeasure();
  if (which === 'A' && state.hoverT == null) void requestResting();
}

type Drag =
  | { type: 'pan'; cx: number; t0: bigint; t1: bigint; w: number }
  | { type: 'yaxis'; i: number; key: AxisKey; r: Rect; y: number; cy: number; from: YAxis }
  | { type: 'box'; pane: number; r: Rect }
  | { type: 'cursor'; which: 'A' | 'B'; r: Rect }
  | { type: 'overview'; r: Rect; offset: bigint }
  | { type: 'ovbox'; r: Rect; t: bigint }
  | { type: 'ovcursor'; which: 'A' | 'B'; r: Rect };
let drag: Drag | null = null;
let lastPointer: { clientX: number; clientY: number } | null = null;

// ---------- y zoom: Shift + scroll over a chart, or a drag on a y-axis; it sets the axis's fixed range ----------

/** The y-axis under the pointer: the left gutter is the first unit's, the right one the second's (null: the plot). */
function axisAt(hit: { i: number; r: Rect; x: number }): AxisKey | null {
  if (hit.x < hit.r.x) return 'u0';
  if (hit.x > hit.r.x + hit.r.w) return units(hit.i).length > 1 ? 'u1' : null;
  return null;
}

/** Zooms axis `key` of pane `i` by `factor` (under 1: in) about the value at `y` (CSS pixels on the canvases). */
function zoomAxis(i: number, key: AxisKey, r: Rect, y: number, factor: number, from: YAxis | undefined = paneY[i]?.[key]): void {
  if (!from || !(from.max > from.min) || r.h <= 0) return;
  const v = from.max - (Math.min(r.h, Math.max(0, y - r.y)) / r.h) * (from.max - from.min);
  const [lo, hi] = [v - (v - from.min) * factor, v + (from.max - v) * factor];
  if (!(hi > lo)) return;
  if (isSpec(i)) {
    const top = (specHeld[i]?.reply?.rate ?? 0) / 2;
    if (top > 0) setSpec(i, { hz: bandOf(lo, hi, top) });
    return;
  }
  const real = (u: number) => (from.log ? 10 ** u : u);
  setAxis(i, key, { range: 'fixed', min: +real(lo).toPrecision(6), max: +real(hi).toPrecision(6) });
}

stackEl.addEventListener('pointerdown', (e) => {
  if (!state.file) return;
  const pane = (e.target as HTMLElement).closest<HTMLElement>('[data-pane]');
  if (pane) selectPane(Number(pane.dataset.pane));
  if (!(e.target as HTMLElement).closest('.plot')) return;
  const hit = paneAt(e);
  if (!hit) return;
  const key = e.button === 0 ? axisAt(hit) : null;
  if (key && paneY[hit.i]?.[key]) {
    e.preventDefault();
    stackEl.setPointerCapture(e.pointerId);
    drag = { type: 'yaxis', i: hit.i, key, r: hit.r, y: e.clientY - center.getBoundingClientRect().top, cy: e.clientY, from: { ...paneY[hit.i][key] } };
    return;
  }
  const panGesture = e.button === 1 || (e.button === 0 && e.shiftKey);
  if (e.button !== 0 && !panGesture) return;
  e.preventDefault();
  stopGlide();
  stackEl.setPointerCapture(e.pointerId);
  const near = nearCursor(hit.r, hit.x);
  if (near && !panGesture) {
    drag = { type: 'cursor', which: near, r: hit.r };
  } else if (settings.mode === 'cursor' && !panGesture) {
    const t = tAt(hit.r, hit.x);
    const which = state.A == null ? 'A' : state.B == null ? 'B' : abs(t - state.A) < abs(t - state.B) ? 'A' : 'B';
    drag = { type: 'cursor', which, r: hit.r };
    placeCursor(which, t);
  } else if (settings.mode === 'box' && !panGesture) {
    drag = { type: 'box', pane: hit.i, r: hit.r };
    state.box = { pane: hit.i, x0: hit.x, x1: hit.x };
  } else if (!locked()) {
    drag = { type: 'pan', cx: e.clientX, t0: state.t0, t1: state.t1, w: hit.r.w };
    center.classList.add('dragging');
  }
});

const abs = (v: bigint) => (v < 0n ? -v : v);

stackEl.addEventListener('pointermove', (e) => {
  lastPointer = e;
  const hit = paneAt(e);
  if (drag?.type === 'yaxis') {
    // up zooms in, down out, about where the drag started
    zoomAxis(drag.i, drag.key, drag.r, drag.y, Math.exp((e.clientY - drag.cy) * 0.01), drag.from);
  } else if (drag?.type === 'pan') {
    const shift = BigInt(Math.round(((drag.cx - e.clientX) / drag.w) * Number(drag.t1 - drag.t0)));
    setView(drag.t0 + shift, drag.t1 + shift);
  } else if (drag?.type === 'box' && state.box) {
    const x = e.clientX - center.getBoundingClientRect().left;
    state.box.x1 = Math.max(drag.r.x, Math.min(drag.r.x + drag.r.w, x));
    scheduleDraw();
  } else if (drag?.type === 'cursor') {
    const x = e.clientX - center.getBoundingClientRect().left;
    placeCursor(drag.which, tAt(drag.r, Math.max(drag.r.x, Math.min(drag.r.x + drag.r.w, x))));
  }
  // the band's tag stays while the pointer is on it
  if ((e.target as Element).closest?.('[data-bandtag]')) return;
  // over a table row, the row sets the hover time (see hoverAt)
  if ((e.target as Element).closest?.('[data-table]')) return;
  const over = hit && hit.x >= hit.r.x && hit.x <= hit.r.x + hit.r.w;
  state.hoverT = over ? tAt(hit.r, hit.x) : null;
  // over the band of a table's rows: a small tag says whose it is, only while pointing at it (owner, Dec 3)
  const own = bandOwner();
  const band = own != null ? ui.bands[own] : undefined;
  if (!drag && hit && band && own !== hit.i && state.hoverT != null && state.hoverT >= band[0] && state.hoverT <= band[1]) {
    const c = center.getBoundingClientRect();
    ui.bandTag = { pane: own!, x: e.clientX + 10, y: c.top + hit.r.y + 4 };
  } else if (ui.bandTag) ui.bandTag = null;
  void requestHover(readoutT());
  updateChips();
  scheduleDraw();
});

stackEl.addEventListener('pointerleave', (e) => {
  if (drag) return;
  // onto the band's tag: it stays to be clicked
  if (!(e.relatedTarget as Element | null)?.closest?.('[data-bandtag]')) ui.bandTag = null;
  lastPointer = null;
  state.hoverT = null;
  void requestHover(readoutT());
  scheduleDraw();
});

const endDrag = () => {
  if (drag?.type === 'box' && state.box) {
    const [a, b] = [Math.min(state.box.x0, state.box.x1), Math.max(state.box.x0, state.box.x1)];
    if (b - a >= 4) glideTo(tAt(drag.r, a), tAt(drag.r, b));
    else if (b - a > 0 && lastPointer) flash('Drag wider to zoom', lastPointer.clientX, lastPointer.clientY, 'box-narrow');
    state.box = null;
    scheduleDraw();
  }
  drag = null;
  center.classList.remove('dragging');
};
stackEl.addEventListener('pointerup', endDrag);
stackEl.addEventListener('pointercancel', endDrag);
stackEl.addEventListener('dblclick', (e) => {
  // by position: a press on a y-axis captures the pointer, so the event lands on the stack
  const hit = paneAt(e);
  const key = hit && axisAt(hit);
  // on a y-axis: back to fitting what's in view
  if (hit && key && isSpec(hit.i)) setSpec(hit.i, { hz: undefined });
  else if (hit && key) setAxis(hit.i, key, { range: undefined, min: undefined, max: undefined });
  // on the plot (by position too: a press there captures the pointer, so the double-click lands on the stack)
  else if (settings.dblFit && (hit || (e.target as HTMLElement).closest('.plot'))) fit();
});

stackEl.addEventListener(
  'wheel',
  (e) => {
    // a menu or dialog drawn in a pane scrolls itself: the pane under it by position doesn't take the wheel (rc.4 macOS 7.1)
    if ((e.target as HTMLElement).closest?.('.menu, [role="dialog"]')) return;
    const hit = paneAt(e);
    if (!state.file || !hit) return;
    e.preventDefault();
    // Shift + scroll zooms y (the time view's lock doesn't hold it; locking the layout does): the axis under the pointer, or every axis of the pane over the plot
    if (e.shiftKey) {
      let d = e.deltaY || e.deltaX;
      if (e.deltaMode === 1) d *= 16;
      const factor = Math.exp(Math.max(-200, Math.min(200, d)) * 0.0015);
      const y = e.clientY - center.getBoundingClientRect().top;
      const key = axisAt(hit);
      for (const k of key ? [key] : (Object.keys(paneY[hit.i] ?? {}) as AxisKey[])) zoomAxis(hit.i, k, hit.r, y, factor);
      return;
    }
    if (locked()) return;
    stopGlide();
    const span = Number(state.t1 - state.t0);
    let dy = e.deltaY;
    if (!settings.wheelZoom && !(e.ctrlKey || e.metaKey)) {
      // the wheel pans, a notch a tenth of the view
      if (e.deltaMode === 1) dy *= 16;
      const shift = BigInt(Math.round(Math.sign(dy) * Math.min(1, Math.abs(dy) / 100) * span * 0.1));
      setView(state.t0 + shift, state.t1 + shift);
      return;
    }
    if (e.deltaMode === 1) dy *= 16;
    if (Math.abs(e.deltaX) > Math.abs(dy)) {
      const shift = BigInt(Math.round((e.deltaX / hit.r.w) * span));
      setView(state.t0 + shift, state.t1 + shift);
      return;
    }
    const speed = { slow: 0.5, normal: 1, fast: 2 }[settings.zoomSpeed];
    const factor = Math.exp(Math.max(-200, Math.min(200, dy)) * (e.ctrlKey ? 0.01 : 0.0015) * speed);
    const frac = Math.min(1, Math.max(0, (hit.x - hit.r.x) / hit.r.w));
    const anchor = frac * span;
    const t0 = state.t0 + BigInt(Math.round(anchor - anchor * factor));
    setView(t0, t0 + BigInt(Math.max(1, Math.round(span * factor))));
  },
  { passive: false },
);

// overview: by the mouse mode. Box drags out a new view (a click centres on it); Pan drags the window (a click
// moves it there); Cursors places A and B; the wheel zooms
const ovTime = (clientX: number, r: Rect) => {
  const f = state.file!;
  const c = center.getBoundingClientRect();
  const t = f.first + BigInt(Math.round(((clientX - c.left - r.x) / r.w) * Number(f.last + 1n - f.first)));
  return t < f.first ? f.first : t > f.last ? f.last : t;
};
center.addEventListener('pointerdown', (e) => {
  const f = state.file;
  const target = e.target as HTMLElement;
  if (target.closest('[data-ovtop]')) {
    setSetting('overviewTop', !settings.overviewTop);
    return;
  }
  if (!f || !target.closest('.ovplot') || e.button !== 0) return;
  const r = ovRect()!;
  const c = center.getBoundingClientRect();
  const t = ovTime(e.clientX, r);
  const x = e.clientX - c.left;
  if (settings.mode === 'cursor') {
    const which = state.A == null ? 'A' : state.B == null ? 'B' : abs(t - state.A) < abs(t - state.B) ? 'A' : 'B';
    placeCursor(which, t);
    drag = { type: 'ovcursor', which, r };
    center.setPointerCapture(e.pointerId);
    return;
  }
  if (locked()) return;
  stopGlide();
  if (settings.mode === 'box') {
    state.ovBox = { x0: x, x1: x };
    drag = { type: 'ovbox', r, t };
    center.setPointerCapture(e.pointerId);
    return;
  }
  if (t < state.t0 || t > state.t1) {
    const half = (state.t1 - state.t0) / 2n;
    setView(t - half, t + half, true);
  }
  drag = { type: 'overview', r, offset: t - state.t0 };
  center.setPointerCapture(e.pointerId);
});
center.addEventListener('pointermove', (e) => {
  const f = state.file;
  if (!f || !drag) return;
  if (drag.type === 'overview') {
    const t = ovTime(e.clientX, drag.r);
    const span = state.t1 - state.t0;
    setView(t - drag.offset, t - drag.offset + span);
  } else if (drag.type === 'ovbox' && state.ovBox) {
    const c = center.getBoundingClientRect();
    state.ovBox.x1 = Math.max(drag.r.x, Math.min(drag.r.x + drag.r.w, e.clientX - c.left));
    scheduleDraw();
  } else if (drag.type === 'ovcursor') placeCursor(drag.which, ovTime(e.clientX, drag.r));
});
center.addEventListener('pointerup', (e) => {
  if (drag?.type === 'ovbox' && state.file && state.ovBox) {
    const { x0, x1 } = state.ovBox;
    const r = drag.r;
    state.ovBox = null;
    if (Math.abs(x1 - x0) >= 4) {
      const c = center.getBoundingClientRect();
      glideTo(ovTime(Math.min(x0, x1) + c.left, r), ovTime(Math.max(x0, x1) + c.left, r));
    } else {
      const half = (state.t1 - state.t0) / 2n;
      const t = ovTime(e.clientX, r);
      glideTo(t - half, t + half);
    }
    scheduleDraw();
  }
  if (drag?.type === 'overview' || drag?.type === 'ovbox' || drag?.type === 'ovcursor') drag = null;
});
center.addEventListener(
  'wheel',
  (e) => {
    const f = state.file;
    if (!f || !(e.target as HTMLElement).closest('.ovplot')) return;
    e.preventDefault();
    if (locked()) return;
    stopGlide();
    const r = ovRect()!;
    const t = ovTime(e.clientX, r);
    const factor = Math.exp(Math.max(-200, Math.min(200, e.deltaY)) * 0.0015);
    const span = Number(state.t1 - state.t0);
    const left = Number(t - state.t0);
    const t0 = t - BigInt(Math.round(left * factor));
    setView(t0, t0 + BigInt(Math.max(1, Math.round(span * factor))));
  },
  { passive: false },
);
center.addEventListener('change', (e) => {
  const t = e.target as HTMLSelectElement;
  if (!t.matches('[data-ovch]')) return;
  setSetting('overviewCh', t.value === '' ? null : Number(t.value));
  state.ovStale = true;
  renderOverviewHead();
  void requestView();
});

$('addPane').addEventListener('click', addPaneBelowSelected);
onStackChange(() => void layoutChanged());

// Measure's stats channel picker, wherever its panel sits
document.addEventListener('change', (e) => {
  const t = e.target as HTMLSelectElement;
  if (!t.matches('#mpStats [data-mch]')) return;
  measureCh = Number(t.value);
  void refreshMeasure();
});

// ---------- channel menu and gap factor ----------

let popup: HTMLElement | null = null;
/** A channel's menu (the Menu component), open instead of `popup`. */
let popMenu: ReturnType<typeof mount> | null = null;
function closePopup(): boolean {
  if (popMenu) {
    void unmount(popMenu);
    popMenu = null;
    return true;
  }
  if (!popup) return false;
  popup.remove();
  popup = null;
  return true;
}

/** Places a popup at (x, y), kept inside the window. */
function place(el: HTMLElement, x: number, y: number): void {
  closePopup();
  document.body.append(el);
  popup = el;
  el.style.left = `${Math.max(8, Math.min(window.innerWidth - el.offsetWidth - 8, x))}px`;
  el.style.top = `${Math.max(8, Math.min(window.innerHeight - el.offsetHeight - 8, y))}px`;
}

/** In a tab with several files, a chip's From file ▸ (the file it reads, matched by name) and Add from every file (owner, Nov 15). */
function filesItems(ch: number, pane: number | null): MenuItem[] {
  if (pane == null || ui.slots.length < 2 || !stack.panes[pane]) return [];
  const own = ui.slots.find((s) => ch >= s.first && ch < s.first + s.count);
  const twins = ui.slots.flatMap((sl) => (sl.slot === own?.slot ? [] : [{ sl, to: twinIn(ch, sl) }])).filter((t): t is { sl: (typeof ui.slots)[number]; to: number } => t.to != null);
  if (!twins.length) return [];
  const lk = viewLocked();
  return [
    ...twins.map((t): MenuItem => ({ label: `From file ${t.sl.slot} · ${t.sl.name}`, data: { cm: `from${t.sl.slot}` }, disabled: lk, tip: lk ? 'Unlock to change panes' : 'Read this channel from that file instead', run: () => swapChannel(pane, ch, t.to) })),
    { label: 'Add from every file', data: { cm: 'every' }, disabled: lk, tip: lk ? 'Unlock to change panes' : "Put every file's version of this channel in the pane", run: () => addChannelsTo(pane, twins.map((t) => t.to)) },
    { sep: true },
  ];
}

function channelMenu(ch: number, x: number, y: number, pane: number | null = null): void {
  const f = state.file;
  if (!f) return;
  closePopup();
  const name = f.info.channels[ch].name;
  const items: MenuItem[] = [
    { heading: name },
    // from a chip: take it out of that pane, one click however long the name (owner, Dec 3)
    ...(pane != null ? [{ label: `Remove from pane ${pane + 1}`, data: { cm: 'rm-pane' }, disabled: viewLocked(), tip: viewLocked() ? 'Unlock to change panes' : undefined, run: () => removeChannelsFrom(pane, [ch]) } as MenuItem, { sep: true } as const] : []),
    ...filesItems(ch, pane),
    { label: 'Move to a category…', meta: groupChannels(f.info.path, f.info.channels).find((g) => g.chs.includes(ch))?.name ?? '', data: { cat: '' }, run: () => categoryDialog([ch], x, y) },
    { label: 'Display…', data: { cm: 'display' }, run: () => openChannelEditor(ch) },
    { label: 'Value labels…', data: { cm: 'labels' }, run: () => openChannelEditor(ch, 'labels') },
    { label: 'Gap factor…', meta: `${gapFactor(ch)}×`, data: { gap: '' }, run: () => gapDialog(ch, x, y) },
    { sep: true },
    { label: 'Mark when…', data: { cm: 'mark' }, run: () => checkFor(ch, true) },
    { label: 'Add check…', data: { cm: 'check' }, run: () => checkFor(ch, false) },
    { sep: true },
    ...(f.derived.some((d) => d.channel === ch)
      ? [
          { label: 'Edit recipe…', data: { cm: 'edit' }, run: () => deriveEdit(ch) },
          { label: 'Duplicate recipe…', data: { cm: 'dup' }, run: () => deriveDuplicate(ui.channels[ch]?.name ?? '') },
          { label: 'Derive from this…', data: { cm: 'derive' }, run: () => deriveOpen([ch]) },
          { label: 'Remove from this file', data: { cm: 'rm-file' }, run: () => void deriveRemove(ch, 'file') },
          { label: 'Remove from every file', data: { cm: 'rm-all' }, run: () => void deriveRemove(ch, 'all') },
        ]
      : [{ label: 'Derive…', data: { cm: 'derive' }, run: () => deriveOpen([ch]) }]),
  ];
  // its pick opens a dialog in `popup`: unmount the menu first (onclose), then run
  popMenu = mount(Menu, { target: document.body, props: { class: 'chmenu chanmenu', label: name, at: { x, y }, items, onclose: () => closePopup() } });
}

/** Moves channel `ch` to a category of your own (a name; empty puts it back where its name says). */
/** Moves channels to a category of their own (kept per file, by name), one step in the Undo history; with several, the
 * box starts empty unless they already share one. */
function categoryDialog(chs: number[], x: number, y: number): void {
  const f = state.file;
  if (!f || !chs.length) return;
  const names = chs.map((ch) => f.info.channels[ch].name);
  const keys = names.map((n) => overrideKey(f.info.path, n));
  const cats = groupChannels(f.info.path, f.info.channels).map((g) => g.name);
  const now = [...new Set(keys.map((k) => settings.catOverride[k] ?? ''))];
  const who = chs.length === 1 ? names[0] : `${chs.length} channels`;
  const el = document.createElement('div');
  el.className = 'dlg';
  el.setAttribute('role', 'dialog');
  el.setAttribute('aria-label', `Category of ${who}`);
  el.innerHTML =
    `<header><b>Category</b><span class="dsub">${esc(who)}</span></header>` +
    `<div class="dbody"><p>Pick one or type a new name. It's kept for this file.</p>` +
    `<label class="dfield"><input class="num" type="text" list="catlist" data-cat-input value="${esc(now.length === 1 ? now[0] : '')}" placeholder="a category" style="width:180px"><datalist id="catlist">${cats.map((c) => `<option value="${esc(c)}">`).join('')}</datalist></label></div>` +
    `<footer><button class="linkbtn" data-reset>Use the default</button><span class="spacer"></span><button class="btn" data-cancel>Cancel</button><button class="btn primary" data-apply>Move</button></footer>`;
  const input = el.querySelector('input')!;
  const put = (m: Record<string, string | undefined>) => {
    const next = { ...settings.catOverride };
    for (const [k, v] of Object.entries(m)) if (v == null) delete next[k];
    else next[k] = v;
    setSetting('catOverride', next);
  };
  const apply = (name: string) => {
    const to = name.trim() || undefined;
    const before = Object.fromEntries(keys.map((k) => [k, settings.catOverride[k] as string | undefined]));
    const after = Object.fromEntries(keys.map((k) => [k, to]));
    put(after);
    closePopup();
    if (chs.length > 1) note(`Moved ${who} to ${to ?? 'their default categories'}.`, undoable(() => put(before), () => put(after)));
    else undoable(() => put(before), () => put(after));
  };
  el.querySelector('[data-apply]')!.addEventListener('click', () => apply(input.value));
  el.querySelector('[data-reset]')!.addEventListener('click', () => apply(''));
  el.querySelector('[data-cancel]')!.addEventListener('click', () => closePopup());
  input.addEventListener('keydown', (e) => e.key === 'Enter' && apply(input.value));
  place(el, x, y);
  input.focus();
}

/** Sets how far apart samples of channel `ch` must be to break its line, in median intervals. */
function gapDialog(ch: number, x: number, y: number): void {
  const f = state.file;
  if (!f) return;
  const c = f.info.channels[ch];
  const el = document.createElement('div');
  el.className = 'dlg';
  el.setAttribute('role', 'dialog');
  el.setAttribute('aria-label', `Gap factor of ${c.name}`);
  const note =
    f.info.time.kind === 'column'
      ? ''
      : '<p class="dnote">This file has a fixed sample rate, so its lines have no gaps to break.</p>';
  el.innerHTML =
    `<header><b>Gap factor</b><span class="dsub">${esc(c.name)}</span></header>` +
    `<div class="dbody"><p>Break the line where samples are more than this many times the usual interval apart.</p>` +
    `<label class="dfield"><input class="num" type="number" min="${GAP_MIN}" step="0.5" value="${gapFactor(ch)}"><span>× the median interval</span></label>` +
    `<p class="dnote" data-err hidden>Use ${GAP_MIN} or more.</p>${note}</div>` +
    `<footer><button class="linkbtn" data-reset>Reset to ${GAP_DEFAULT}</button><span class="spacer"></span><button class="btn" data-cancel>Cancel</button><button class="btn primary" data-apply>Apply</button></footer>`;
  const input = el.querySelector('input')!;
  const err = el.querySelector<HTMLElement>('[data-err]')!;
  const apply = (v: number) => {
    if (!(v >= GAP_MIN)) {
      err.hidden = false;
      input.focus();
      return;
    }
    const byCh = (settings.gapFactors[f.info.path] ??= {});
    if (v === GAP_DEFAULT) delete byCh[ch];
    else byCh[ch] = v;
    if (!Object.keys(byCh).length) delete settings.gapFactors[f.info.path];
    saveSettings();
    closePopup();
    // the gap index keeps every jump over 2× the median, so this only redraws
    if (panes()[stack.sel]?.includes(ch)) overviewChanged();
    else void requestView();
  };
  el.querySelector('[data-apply]')!.addEventListener('click', () => apply(input.valueAsNumber));
  el.querySelector('[data-reset]')!.addEventListener('click', () => apply(GAP_DEFAULT));
  el.querySelector('[data-cancel]')!.addEventListener('click', () => closePopup());
  input.addEventListener('input', () => (err.hidden = true));
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') apply(input.valueAsNumber);
  });
  place(el, x, y);
  input.focus();
  input.select();
}

function onChannelContext(e: MouseEvent): void {
  const hit = (e.target as HTMLElement).closest<HTMLElement>('[data-ch]');
  if (!hit) return;
  e.preventDefault();
  // a chip in a pane knows which pane it is in (From file ▸ and Add from every file change that pane)
  const paneAt = hit.closest<HTMLElement>('[data-pane]')?.dataset.pane;
  channelMenu(Number(hit.dataset.ch), e.clientX, e.clientY, paneAt != null && hit.classList.contains('chip') ? Number(paneAt) : null);
}
$('side').addEventListener('contextmenu', onChannelContext);
stackEl.addEventListener('contextmenu', onChannelContext);
// the desktop window shows no menu of the webview's own (it offered Reload wherever the app had none: owner, Nov 28);
// text fields keep theirs (cut, copy, paste) and so does text selected to copy
if (!ui.viewer && !ui.browserOnly)
  window.addEventListener('contextmenu', (e) => {
    const el = e.target as HTMLElement | null;
    if (e.defaultPrevented || el?.closest('input, textarea, [contenteditable=""], [contenteditable="true"]') || !!window.getSelection()?.toString()) return;
    e.preventDefault();
  });
document.addEventListener('pointerdown', (e) => {
  if (popup && !(e.target as HTMLElement).closest('.menu, .dlg')) closePopup();
});

/** ⌘Z: the change the note offers to undo (the latest: a removed event, closed files), else the last layout change. */
function undo(): void {
  if (ui.note && ui.undo && ui.noteAction === 'Undo') {
    const f = ui.undo;
    ui.note = '';
    ui.undo = null;
    return f();
  }
  if (!undoLayout()) note('Nothing to undo.');
}
function redo(): void {
  if (!redoLayout()) note('Nothing to redo.');
}

function clearCursors(): void {
  state.A = state.B = null;
  linkSend();
  ui.measureDismissed = false;
  scheduleDraw();
  void refreshMeasure();
}

/** What each command of the table does (commands.ts): the menu bar, the shortcuts and the ⋯ menu run the same actions. */
const RUN: Record<string, () => void> = {
  open: () => void chooseFile(),
  openFolder: () => void chooseFolder(),
  saveLayout: () => actions.saveFront(),
  exportData: () => actions.exportOpen(),
  exportHtml: () => actions.htmlOpen(),
  saveImage: () => actions.imageOpen(),
  closeTab: () => tabs.active >= 0 && actions.closeTab(tabs.active),
  // a focused text field keeps its own undo; anywhere else it is the app's
  undo: () => (inTextField() ? void document.execCommand('undo') : undo()),
  redo: () => (inTextField() ? void document.execCommand('redo') : redo()),
  clearCursors,
  back,
  fit,
  zoomIn: () => zoomBy(0.7),
  zoomOut: () => zoomBy(1 / 0.7),
  events: () => setSetting('eventsOn', !settings.eventsOn),
  lock: () => setLocked(!isLocked()),
  overviewTop: () => setSetting('overviewTop', !settings.overviewTop),
  theme: toggleTheme,
  settings: () => setSetting('leftPanel', 'settings'),
  newPane: addPaneBelowSelected,
  duplicate: () => duplicate(stack.sel, false),
  duplicateBeside: () => duplicate(stack.sel, true),
  removeChannels: clearChannels,
  removePanes: clearPanes,
  focus: () => toggleFocus(),
  panels: toggleAllPanels,
  perf: () => setSetting('showPerf', !settings.showPerf),
  tipsAgain: () => (setSetting('tipsSeen', {}), note('Tips will show again.')),
  installCli: () => void installCli(),
  manual: () => void openManual(false),
  manualOnline: () => void openManual(true),
  notices: () => void openNotices(),
};

/** The manual's web copy (decision 7: GitHub Pages, beside the browser-only app). */
export const MANUAL_URL = 'https://rafyarvelo.github.io/tlmbench/manual/';

/** Help › User manual opens the PDF the app is bundled with in the system's viewer; Online manual, the web copy (decision 6). */
async function openManual(online: boolean): Promise<void> {
  if (ui.viewer || ui.browserOnly) return void window.open(MANUAL_URL, '_blank', 'noopener');
  try {
    await invoke('manual_open', { online });
  } catch (e) {
    note(`Couldn't open the manual: ${String(e).replace(/^Error:\s*/, '')}`);
  }
}

/** The notices' copy in the repository, for the browser builds (the app opens the one it is bundled with). */
const NOTICES_URL = 'https://github.com/rafyarvelo/tlmbench/blob/main/THIRD_PARTY_LICENSES.md';

/** Help › Third-party licences: the open-source software the app is built with and their licences
 *  (THIRD_PARTY_LICENSES.md, bundled beside the app), in the system's viewer. */
async function openNotices(): Promise<void> {
  if (ui.viewer || ui.browserOnly) return void window.open(NOTICES_URL, '_blank', 'noopener');
  try {
    await invoke('notices_open');
  } catch (e) {
    note(`Couldn't open the licences: ${String(e).replace(/^Error:\s*/, '')}`);
  }
}

/** Help › Install command-line tool…: the `tlmbench` beside the app, where a terminal finds it (R4). */
async function installCli(): Promise<void> {
  try {
    const r = await invoke<{ at: string; onPath: boolean; pathLine: string | null; profile: string | null }>('cli_install');
    if (r.onPath) return void note(`Installed: a new terminal runs tlmbench (${r.at}).`);
    const line = r.pathLine ?? '';
    await showLine('Add the command-line tool to your PATH', line, `Installed as ${r.at}. Its folder isn't on your PATH yet: add this line to ${r.profile}, then open a new terminal.`);
  } catch (e) {
    note(`Couldn't install the command-line tool: ${String(e).replace(/^Error:\s*/, '')}`);
  }
}
/** When a command can run; none listed: always. */
const ENABLED: Record<string, () => boolean> = {
  saveLayout: () => tabs.active >= 0,
  installCli: () => !ui.viewer && !ui.browserOnly,
  manual: () => !ui.viewer && !ui.browserOnly,
  exportData: () => !!state.file && !ui.viewer,
  exportHtml: () => !!state.file && !ui.viewer,
  saveImage: () => !!state.file && stack.panes.length > 0,
  closeTab: () => tabs.active >= 0 && !ui.viewer,
  undo: () => true,
  clearCursors: () => ui.anyCursor,
  back: () => ui.canBack,
  fit: () => !!state.file,
  zoomIn: () => !!state.file,
  zoomOut: () => !!state.file,
  newPane: () => !!state.file,
  duplicate: () => !!state.file,
  duplicateBeside: () => !!state.file,
  removeChannels: () => stack.panes.some((p) => p.channels.length > 0),
  removePanes: () => stack.panes.length > 0,
};
const CHECKED: Record<string, () => boolean> = {
  events: () => settings.eventsOn,
  lock: () => isLocked(),
  overviewTop: () => settings.overviewTop,
  perf: () => settings.showPerf,
};
const inTextField = (): boolean => !!document.activeElement?.closest('input, textarea, [contenteditable]');
/** The command a key press or a menu click just ran: one key can come as both (the menu's accelerator and the page's
 *  key event), in either order, and the second is ignored (CI, Nov 29: menu first, then the key, toggled twice). */
let lastKey: { id: string; at: number } | null = null;
let lastMenu: { id: string; at: number } | null = null;
const just = (r: { id: string; at: number } | null, id: string) => r?.id === id && performance.now() - r.at < 250;

function runCommand(id: string, fromMenu = false): void {
  if (fromMenu && just(lastKey, id)) return;
  if (ENABLED[id] && !ENABLED[id]()) return;
  if (fromMenu) lastMenu = { id, at: performance.now() };
  RUN[id]?.();
}

/** The table, the actions and the state a test (or the menu) reads. */
export const commandInfo = () => ({ commands: COMMANDS, run: Object.keys(RUN), enabled: Object.fromEntries(COMMANDS.map((c) => [c.id, ENABLED[c.id]?.() ?? true])) });

/** Sends the table to the core, which builds the native menu bar from it (the app's own window only: a browser tab has no menu). */
async function installMenu(): Promise<void> {
  if (!('__TAURI_INTERNALS__' in window) || ui.viewer) return;
  try {
    await invoke('menu_set', { entries: COMMANDS.map((c) => ({ id: c.id, menu: c.menu, label: menuLabel(c), accel: c.accel ?? null, sep: !!c.sep, check: !!c.check })) });
    await listen<string>('menu-action', (e) => runCommand(e.payload, true));
    let sent = '';
    const push = () => {
      const state = COMMANDS.map((c) => ({ id: c.id, enabled: ENABLED[c.id]?.() ?? true, checked: CHECKED[c.id]?.() ?? false }));
      const text = JSON.stringify(state);
      if (text === sent) return;
      sent = text;
      void invoke('menu_state', { updates: state }).catch(() => {});
    };
    push();
    setInterval(push, 400);
  } catch {
    /* no menu bar here (a test's fake core): the shortcuts still work */
  }
}
void installMenu();

window.addEventListener('keydown', (e) => {
  const k = e.key.toLowerCase();
  if (e.key === 'Escape' && closePopup()) return;
  if (e.key === 'Escape' && ui.start) return void (ui.start = false);
  if (e.key === ' ' && state.file && !(e.target as HTMLElement).closest('input, select, textarea, button')) {
    e.preventDefault();
    togglePlay();
    return;
  }
  // the command table's shortcuts (the menu binds them too; a text field keeps the ones marked `text`)
  const cmd = COMMANDS.find((c) => matches(c, e));
  if (cmd && !(cmd.text && (e.target as HTMLElement).closest('input, textarea, [contenteditable]'))) {
    if (popup && cmd.id !== 'open') return;
    if (ENABLED[cmd.id] && !ENABLED[cmd.id]()) return;
    e.preventDefault();
    if (just(lastMenu, cmd.id)) return;
    lastKey = { id: cmd.id, at: performance.now() };
    return RUN[cmd.id]?.();
  }
  if (popup) return;
  // ⌘Y also redoes (Windows and Linux); a text field keeps its own
  if ((e.metaKey || e.ctrlKey) && k === 'y' && !(e.target as HTMLElement).closest('input, textarea, [contenteditable]')) {
    e.preventDefault();
    return redo();
  }
  if (e.metaKey || e.ctrlKey) return;
  if (e.key === 'Escape' && ui.focus) return toggleFocus(false);
  if (!(e.target as HTMLElement).closest('input, select, textarea')) {
    if (k === 't') return toggleTheme();
    if (k === 'l') return setLocked(!isLocked());
  }
  // the arrows on a focused grip or slider resize there; they don't also pan, zoom or go back (owner, rc.8 15.2)
  if (e.key.startsWith('Arrow') && (e.target as HTMLElement).closest('[role="slider"], [role="separator"]')) return;
  // ⌥← ⌥→ in a field move by a word there, not the view back or forward (owner, Dec 3)
  const inField = !!(e.target as HTMLElement).closest('input, select, textarea, [contenteditable]');
  if (!inField && ((e.altKey && e.key === 'ArrowLeft') || e.key === 'Backspace')) return back();
  if (!inField && e.altKey && e.key === 'ArrowRight') return forward();
  if (e.key === 'Escape') return clearCursors();
  if (!state.file) return;
  // End: back to the live edge of a live tab (the prototype's key; the strip's Jump to live)
  if (e.key === 'End' && live.on && !live.following && !(e.target as HTMLElement).closest('input, select, textarea, [role="grid"], .tscroll')) return liveActions.jump();
  // the letter keys below are for the charts: typing in a field (a layout's name) keeps them (owner, Dec 3: an "a" in
  // a name placed cursor A)
  if (inField) return;
  // A and B over a table row (or on the row with focus) place the cursors at that row's time; a click places nothing
  // (owner, rc.7 14.13)
  const row = (k === 'a' || k === 'b') && state.file ? (document.querySelector<HTMLElement>('[data-row][data-t]:hover') ?? document.querySelector<HTMLElement>('[data-row][data-t]:focus')) : null;
  if (row) return placeCursor(k === 'a' ? 'A' : 'B', BigInt(row.dataset.t!));
  // A and B over a plot place the cursors there; elsewhere B is Box zoom
  const hit = lastPointer && paneAt(lastPointer);
  if ((k === 'a' || k === 'b') && hit && state.hoverT != null) return placeCursor(k === 'a' ? 'A' : 'B', state.hoverT);
  if (k === 'b') setMode('box');
  else if (k === 'p') setMode('pan');
  else if (k === 'c') setMode('cursor');
  else if (k === 'f') fit();
  else if (k === 'e') setSetting('eventsOn', !settings.eventsOn);
  else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') panBy(e.key === 'ArrowLeft' ? -0.15 : 0.15);
  else if (k === '+' || k === '=' || e.key === 'ArrowUp') zoomBy(0.7);
  else if (k === '-' || e.key === 'ArrowDown') zoomBy(1 / 0.7);
});

/** Keyboard pan by a fraction of the view, and zoom about its centre. */
function panBy(frac: number): void {
  if (locked()) return;
  stopGlide();
  const s = BigInt(Math.round(Number(state.t1 - state.t0) * frac));
  setView(state.t0 + s, state.t1 + s);
}
function zoomBy(factor: number): void {
  if (locked()) return;
  const span = Number(state.t1 - state.t0);
  const c = Number(state.t0 + state.t1) / 2;
  const half = Math.max(1, (span * factor) / 2);
  glideTo(BigInt(Math.round(c - half)), BigInt(Math.round(c + half)));
}

function toggleTheme(): void {
  setSetting('theme', shownTheme() === 'dark' ? 'light' : 'dark');
}
function toggleFocus(on = !ui.focus): void {
  ui.focus = on;
  requestAnimationFrame(() => window.dispatchEvent(new Event('resize')));
}

Object.assign(actions, {
  eventsRedraw: () => (saveLayout(), renderPanes()),
  eventAdd: (range: boolean) => void eventAdd(range),
  eventSave: (e: TlmEvent) => void eventSave(e),
  eventDelete: (id: string) => void eventDelete(id),
  eventMove: (id: string, slot: number) => void eventMove(id, slot),
  eventsExport: (slot: number) => void eventsExport(slot),
  eventShow,
  checkSave: checkSetSave,
  checkDelete: (name: string) => void checkSetDelete(name),
  checkPreview,
  checkShow,
  checkEditor,
  filterRule,
  checkRow,
  checkFolderLoad,
  openReport: (set?: string) => void openReport(set),
  reportSets: reportSetsPick,
  openFileStats: (from: StatsSpec['from'], paths?: string[], here?: boolean) => void openFileStats(from, paths, here),
  stopFileStats,
  saveFileStats: (csv: string) => void saveFileStats(csv),
  openFilePaths,
  openFileOf: (path: string, part?: string) => void openFileOf(path, part),
  openFileAt: (path: string, part: string | undefined, channel: string, t: string) => void openFileAt(path, part, channel, t),
  syncExprEnv,
  checkRun: () => scheduleChecks(0),
  checkFolderRun: (sets: string[]) => void checkFolderRun(sets),
  checkFolderStop,
  checkFolderCsv: () => void checkFolderCsv(),
  checkSetExport: (name: string) => void checkSetExport(name),
  checkSetsImport,
  saveCheckReport: (of: 'folder' | 'tab') => void saveCheckReport(of),
  checkOpenCell,
  redraw: () => scheduleDraw(),
  hoverAt: (t: bigint | null) => {
    if (state.hoverT === t) return;
    state.hoverT = t;
    void requestHover(readoutT());
    updateChips();
    scheduleDraw();
  },
  refreshViews: () => {
    specMasks++;
    state.ovStale = true;
    void requestView('exact');
    void refreshMeasure();
  },
  open: () => void chooseFile(),
  openFolder: () => void chooseFolder(),
  refreshFolder: () => void (settings.folder && listFolder(settings.folder)),
  openPath: (p: string) => void openWithImport([p]),
  openOnly: (p: string) =>
    void (async () => {
      await openPath(p);
      for (const t of [...tabs.list].filter((t) => t.path !== p)) await closeTab(t.key);
    })(),
  addToTab: (p: string) => void addToTab(p),
  slotPickCancel: () => {
    ui.slotPick = null;
    pendingLayout = null;
  },
  slotPickGo: () =>
    void (async () => {
      const sp = ui.slotPick;
      const pend = pendingLayout;
      ui.slotPick = null;
      pendingLayout = null;
      if (!sp || !pend) return;
      // the chosen files join in slot order (a gap can't be skipped: later ones take the next number and the layout's names for them stay out)
      await addingFiles(async () => {
        for (const k of sp.need) if (sp.pick[k]) await addToTab(sp.pick[k]);
      });
      await openLayout(pend.ws, pend.shared, true);
    })(),
  openTogether: (ps: string[]) => void openTogetherAsking(ps),
  compare: (a: string, b: string) => void compareRuns(a, b),
  closeSlot: (n: number) => void closeSlot(n),
  makePrimary: (n: number) => void makePrimary(n),
  alignSet: (n: number, m: AlignMethod, a?: AlignArg) => void alignSet(n, m, a),
  alignRuleToggle,
  alignApply,
  alignDiscard,
  alignNudge,
  alignLock,
  alignPair,
  alignPairs,
  setPrefix,
  // an export's viewer offers no Close, as it offers no Open: closing its file left nothing but Undo (owner, Dec 3)
  closeFile: () => void (ui.viewer || closeAll()),
  showTab: (key: number) => void showTab(key),
  closeTab: (key: number) =>
    void (async () => {
      if (ui.viewer) return;
      const t = tabs.list.find((x) => x.key === key);
      await closeTab(key);
      if (t && !t.ws && !t.live) note(`Closed ${t.name}.`, () => void openPath(t.path));
    })(),
  moveToWindow: (key: number, keep = false) => void moveTabToWindow(key, keep),
  dropTab: (key: number, x: number, y: number) => void dropTabAt(key, x, y),
  openWithSystem: (path: string) => void invoke('open_with_system', { path }).catch((e) => note(`Couldn't open ${nameOf(path)} in its default app: ${e}`)),
  revealPath: (path: string) => void invoke('reveal_path', { path }).catch((e) => note(`Couldn't show ${nameOf(path)}: ${e}`)),
  closePath: (path: string) =>
    void (async () => {
      if (ui.viewer) return;
      for (const t of tabs.list.filter((t) => t.path === path)) await closeTab(t.key);
    })(),
  resetSession: () =>
    void (async () => {
      late = null;
      sessionBusy = true;
      try {
        for (const t of tabs.list.filter((t) => !t.live)) await closeTab(t.key);
      } finally {
        sessionBusy = false;
      }
      const { [settings.folder]: _, ...rest } = settings.sessions;
      setSetting('sessions', rest);
    })(),
  openSession: (folder: string) => {
    if (folder === settings.folder && !switching) return;
    if (folder) void showFolder(folder);
    else
      void switchSession('', async () => {
        asked = '';
        setSetting('folder', '');
        ui.folder = null;
      });
  },
  openPaths: (paths: string[]) => void openWithImport(paths),
  importAgain: (p: string) => void importAgain(p),
  importAll: (paths: string[]) => void openWithImport(paths, true),
  importGo: () => void importGo(),
  importCancel,
  importExtras: () => Promise.all([refreshRecipes(), loadCheckSets()]).then(() => undefined),
  deriveOpen,
  categoryDialog,
  deriveEdit,
  deriveTemplate,
  deriveExpr: (text: string) => {
    derive.expr = text;
    deriveCheckSoon();
  },
  deriveSubmit: () => void deriveSubmit(),
  deriveClose: () => {
    derive.open = false;
  },
  deriveRemove: (ch: number, from: 'file' | 'all') => void deriveRemove(ch, from),
  shareOpen: () => void shareOpen(),
  mirrorConfig,
  shareClose: () => {
    shareDlg.open = false;
  },
  shareApply: () => void shareApply(),
  shareExport: () => void shareExport(),
  recipesOpen: () => void recipesOpen(),
  profileChange: (h: string[], patch: Record<string, unknown>) => void profileChange(h, patch),
  profileLayoutFromTab,
  profileForget: (h: string[]) => void profileForget(h),
  recipesClose: () => {
    manager.open = false;
  },
  recipeEdit: (name: string) => deriveEditRecipe(name),
  deriveDuplicate,
  deriveSaveAsNew,
  recipeDuplicate: (name: string) => void recipeDuplicate(name),
  recipeDelete: (name: string) => void recipeDelete(name),
  recipeAuto: (name: string, on: boolean) => void recipeAuto(name, on),
  recipesExport: () => {
    void invoke<string>('recipes_export', { names: [] }).then((text) => Object.assign(manager, { panel: 'export', text, error: '' }));
  },
  recipesImport: (text: string) => void recipesImport(text),
  exportOpen,
  resetApp,
  htmlOpen,
  htmlGo: () => void htmlGo(),
  htmlSizes: () => void htmlSizes(),
  htmlClose: () => {
    html.open = false;
  },
  exportGo: () => void exportGo(),
  exportClose: () => {
    exp.open = false;
  },
  imageOpen,
  imageGo: () => void imageGo(),
  imageClose: () => {
    img.open = false;
  },
  descriptorForm: (p: string) => void dscOpenForm(p),
  sniffFiles: (paths: string[]) => void sniffFiles(paths),
  dscPick,
  dscUseFolders,
  dscPreview: () => void dscPreview(),
  dscFind: () => void dscFind(),
  dscSave: () => void dscSave(),
  dscOpen: () => void dscOpen(),
  dscShareGo: () => void dscShareGo(),
  dscClose: () => void dscClose(),
  closePaths: (paths: string[]) =>
    void (async () => {
      const gone = paths.filter((p) => tabs.list.some((t) => t.path === p));
      for (const t of tabs.list.filter((t) => gone.includes(t.path))) await closeTab(t.key);
      if (gone.length) note(`Closed ${gone.length === 1 ? nameOf(gone[0]) : `${gone.length} files`}.`, () => void (async () => { for (const p of gone) await openPath(p); })());
    })(),
  closeOtherTabs: (key: number) =>
    void (async () => {
      const gone = tabs.list.filter((t) => t.key !== key);
      await Promise.all(gone.map((t) => closeTab(t.key)));
      const files = [...new Set(gone.filter((t) => !t.ws && !t.live).map((t) => t.path))];
      if (files.length) note(`Closed ${files.length === 1 ? nameOf(files[0]) : `${files.length} files`}.`, () => void Promise.all(files.map((f) => openPath(f))));
    })(),
  saveSession,
  pickFile: async (ext: string[]) => {
    const p = await openDialog({ multiple: false, filters: [{ name: ext.join(', '), extensions: ext }] });
    return typeof p === 'string' ? p : null;
  },
  fit,
  toggleTheme,
  toggleFocus,
  back,
  clearCursors,
  refreshMeasure: () => void refreshMeasure(),
  cursorAAt,
  paneStatsSoon: schedulePaneStats,
  placeCursor,
  timeAt: timeAtPointer,
  timeText: (t: bigint) => readoutTime(t, Number(state.t1 - state.t0)),
  saveAs,
  saveWs,
  revertWs,
  deleteWs,
  renameWs,
  openWithLayout,
  openEachWithLayout,
  openWs: (name: string) => void openWs(name),
  togglePin: (kind: Pin['kind'], name: string) => {
    const has = settings.pins.some((p) => p.kind === kind && p.name === name);
    if (!has && settings.pins.length >= 8) return void note('Eight things are pinned already: unpin one first (right-click it in the top bar).');
    setSetting('pins', has ? settings.pins.filter((p) => !(p.kind === kind && p.name === name)) : [...settings.pins, { kind, name }]);
  },
  runPin: (kind: Pin['kind'], name: string) => {
    if (kind === 'shared') return void openShared(name);
    if (kind === 'layout') {
      const open = tabs.list.find((t) => t.ws === name && !t.shared);
      return void (open ? showTab(open.key) : openWs(name));
    }
    void recipeToFront(name);
  },
  recipeToFront: (name: string) => void recipeToFront(name),
  newWs,
  loadShared: () => void loadShared().catch((e) => note(`Couldn't read the folder's shared views: ${e}`)),
  openShared: (file: string) => void openShared(file),
  layoutsImport,
  share,
  exportWs: (key: number) => exportWs(key),
  axisRange: (i: number, key: AxisKey): [number, number] | null => {
    const y = paneY[i]?.[key];
    if (!y) return null;
    return y.log ? [10 ** y.min, 10 ** y.max] : [y.min, y.max];
  },
  setTimeView: (t0: bigint, t1: bigint) => {
    if (locked()) return;
    stopGlide();
    setView(t0, t1, true);
  },
  centreOn: (t: bigint) => {
    stopGlide();
    const span = state.t1 - state.t0;
    setView(t - span / 2n, t - span / 2n + span, true);
  },
});
/** Points the time labels at the settings and the open file's start. */
function applyTimeFormat(): void {
  setTimeFormat(
    settings.timeFormat,
    settings.timeDecimals === 'auto' ? null : Number(settings.timeDecimals),
    () => state.file?.first ?? 0n,
    () => (state.file ? fileTime(state.file.info.time.kind === 'index', state.file.first) : 'relative'),
    () => (state.file ? Number(state.file.last - state.file.first) : 0),
  );
}
applyTimeFormat();

/** Hands Settings › Cache's limits to the core, which writes them to the cache's limits.json (the CLI and Python read
 * it too); `trim` trims the cache to them at once. At launch it only writes them. */
function cacheLimits(trim: boolean): void {
  if (ui.browserOnly || ui.viewer) return;
  void invoke('cache_limits', { capGb: settings.cacheCapGb, keepNewest: settings.cacheKeepNewest, trim })
    .catch(() => {})
    .then(() => ui.cacheTick++);
}
cacheLimits(false);

if (ui.browserOnly) onUnsaved(() => note('This browser didn’t keep your settings: its storage for this page is full or turned off. Changes last until the tab closes.'));
onSetting((key) => {
  if (key === 'cacheCapGb' || key === 'cacheKeepNewest') return cacheLimits(true);
  if (key === 'eventCats' || key === 'customWidgets' || key === 'workspaces') mirrorConfig();
  if (key === 'timeFormat' || key === 'timeDecimals' || key === 'timeAxis') {
    applyTimeFormat();
    updateRange();
    void refreshMeasure();
    renderPanes();
    scheduleResize();
    return;
  }
  if (key === 'checkAttach') {
    scheduleChecks(0);
    return;
  }
  if (key === 'eventsOn' || key === 'evChartsFollow' || key === 'eventCats') {
    renderPanes();
    return;
  }
  if (key === 'limits' || key === 'chdisp' || key === 'valueMaps' || key === 'chMine') {
    if (key !== 'chdisp') void labelsChanged();
    else void adjustChanged();
    updateChips();
    void requestResting();
    if (key === 'chdisp') void requestView(); // steps change what is uploaded
    renderPanes();
    return;
  }
  if (key === 'theme') {
    applyTheme();
    tokenCache = null;
    ui.themeTick++;
    renderPanes();
  } else if (key === 'drawRaw' || key === 'gapLines') {
    if (key === 'gapLines') state.ovStale = true;
    void requestView();
  } else if (key === 'axisUnits') {
    scheduleDraw();
  } else if (key === 'overviewTop') {
    renderOverviewHead();
    scheduleResize();
  }
});
new ResizeObserver(scheduleResize).observe(center);
// panes scroll in the stack when they don't fit: they move under the canvases, so draw again
new ResizeObserver(scheduleResize).observe(stackEl);
stackEl.addEventListener('scroll', scheduleDraw, { passive: true });

/** Whether the drop listener is in place: it registers asynchronously, and a drop before then is lost (a test that
 * dropped a file as soon as the page started lost it on a loaded runner, Nov 24). */
let dropListening = false;
void getCurrentWebview()
  .onDragDropEvent((e) => {
    const p = e.payload;
    center.classList.toggle('drop', p.type === 'over' || p.type === 'enter');
    if (p.type === 'drop' && p.paths.length) void openDropped(p.paths);
  })
  .then(() => (dropListening = true));

/** A Finder drop: a folder does what Open folder… does (the first, when several are dropped) and files open as Open… does
 * (sheet A4: a dropped folder was opened as a file, "Is a directory"). */
async function openDropped(paths: string[]): Promise<void> {
  let dirs: boolean[] = [];
  try {
    dirs = await invoke<boolean[]>('paths_are_folders', { paths });
  } catch {
    dirs = [];
  }
  const folders = paths.filter((_, k) => dirs[k]);
  if (folders.length) {
    await showFolder(folders[0]);
    if (folders.length > 1) note(`Opened ${nameOf(folders[0])} in Explorer. Explorer shows one folder at a time.`);
  }
  // a browser tab also takes layout files, once the recordings dropped with them are open
  const layouts = ui.browserOnly ? paths.filter((p, k) => !dirs[k] && LAYOUT_FILE.test(p)) : [];
  const files = paths.filter((p, k) => !dirs[k] && !layouts.includes(p));
  if (files.length) await openWithImport(files);
  if (layouts.length) await openLayoutFiles(await Promise.all(layouts.map((path) => invoke<File>('dropped_file', { path }))));
}

// tooltips: `data-tip` (CLAUDE.md); the native title for now
bindTips();
applyTheme();
updateRange();
void refreshMeasure();

/** What the UI tests drive in Play (seconds from the file's first sample). */
(window as unknown as { __tlmPlay: unknown }).__tlmPlay = {
  state: () => ({ ...play }),
  /** What gauges and tiles read at (ns, decimal), the pointer's time, and the Stats pane's span over the view. */
  readouts: () => ({ readAt: ui.readAt, hover: state.hoverT == null ? null : String(state.hoverT), statsView: stack.stats.view ? `${stack.stats.view.span} ${JSON.stringify(stack.stats.view.rows)}` : null }),
  seek: (t: number) => seekPlay(t),
  speed: (s: number) => (play.speed = s),
  cursors: (a: number | null, b: number | null) => {
    const f = state.file;
    if (!f) return;
    state.A = a == null ? null : f.first + BigInt(Math.round(a * 1e9));
    state.B = b == null ? null : f.first + BigInt(Math.round(b * 1e9));
    scheduleDraw();
    void refreshMeasure();
  },
};

/** What the gate scripts drive. */
export const gateApi = {
  get file() {
    return state.file;
  },
  /** Each frame's draw time (ms), the last 4000. */
  get drawMs() {
    return drawMs;
  },
  /** The runs of the sets on the file in front, the last 500. */
  get checkPasses() {
    return checkPasses;
  },
  get panes() {
    return panes();
  },
  widthPx,
  /** Sets the view without scheduling a frame: the gate draws in its own animation frames. */
  setView(t0: bigint, t1: bigint) {
    state.t0 = t0;
    state.t1 = t1;
    void requestView();
  },
  draw,
  open: openPath,
  set onQuery(f: ((q: QueryStats) => void) | null) {
    state.onQuery = f;
  },
  set onPaint(f: ((p: { coarse: boolean; complete: boolean }) => void) | null) {
    state.onPaint = f;
  },
  connect: (endpoint: string, descriptor: string) =>
    openLive({ endpoint, descriptor, name: '', record: true }, false, { kind: 'tcp', name: '', record: true, port: '', baud: '115200', address: '', path: '', descriptor, recording: '', speed: 1, startAt: 0, loop: false }),
  liveWindow: (s: number) => liveActions.setWindow(s),
  set onDraw(f: (() => void) | null) {
    gateOnDraw = f;
  },
  drawnEdge,
  liveHealth: () => live.health as LiveHealth | null,
  stopLive: async () => {
    const f = state.file;
    return f ? invoke<LiveHealth>('live_stop', { file: liveId(f) }) : null;
  },
  /** Resolves when the pyramid is built. */
  built(): Promise<void> {
    return new Promise((done) => {
      const check = () => (state.building ? setTimeout(check, 50) : done());
      check();
    });
  },
};

/** Settings as the tests set and read them. */
(window as unknown as { __tlmSettings: unknown }).__tlmSettings = {
  get: (k: keyof typeof settings) => JSON.parse(JSON.stringify(settings[k] ?? null)),
  set: (k: keyof typeof settings, v: never) => setSetting(k, v),
};

/** What the UI tests read (app/ui/tests): the view, cursors and build state, as plain values. */
(window as unknown as { __tlmApp: unknown }).__tlmApp = {
  clockNotes: () => clockNotes,
  /** Whether a file dropped on the window now opens (tests wait for it before they drop one). */
  dropReady: () => dropListening,
  /** A channel's decimals learned from a range, and how a measurement of it reads (Stats, cursors). */
  learnDecimals: (file: number, ch: number, lo: number, hi: number, whole?: boolean) => learnDecimals(file, ch, lo, hi, whole),
  fmtMeasure: (file: number, ch: number, v: number) => fmtMeasure(file, ch, v),
  gNum: (v: number, dec?: number) => gNum(v, dec),
  /** A duration as Stats and Measure write it. */
  duration: (ns: number) => duration(ns),
  /** The SVG sanitiser shared widgets and icons go through, in the app and in exports (R6's security review). */
  sanitizeSvg: (src: string) => sanitizeSvg(src),
  /** What the folder's .tlmbench/ gave: its dir, categories and widgets (tests of shared configuration). */
  sharedConfig: () => ({ dir: cfg.dir, categories: JSON.parse(JSON.stringify(cfg.categories)), widgets: cfg.widgets.map((w) => ({ id: w.id, name: w.name, svg: !!w.svg, code: !!w.code })), channels: JSON.parse(JSON.stringify(cfg.channels)) }),
  /** Adds a file to the tab in front, on its timeline (what the import dialog's "This tab" does). */
  addToTab: (path: string) => addToTab(path),
  /** Save as… on the tab in front, and the view Share… would write for it (its files, panes and recipes). */
  saveAs: (name: string) => saveAs(tabs.active, name),
  sharedView: (name: string) => JSON.parse(JSON.stringify(sharedView(name))),
  /** Replaces the panes of the tab in front (channel numbers each) and selects the first. */
  setPanes: (ps: { channels: number[]; mode?: Pane['mode']; widgets?: Pane['widgets']; checkTiles?: Pane['checkTiles']; spec?: Pane['spec']; beside?: boolean; under?: boolean; h?: number }[]) => {
    stack.panes = ps.map((p) => ({ channels: [...p.channels], ...(p.mode ? { mode: p.mode } : {}), ...(p.widgets ? { widgets: p.widgets } : {}), ...(p.checkTiles ? { checkTiles: p.checkTiles } : {}), ...(p.spec ? { spec: p.spec } : {}), ...(p.beside ? { beside: true } : {}), ...(p.under ? { under: true } : {}), ...(p.h ? { h: p.h } : {}) }));
    stack.sel = 0;
    normalize();
    renderPanes();
  },
  /** Following live (D-live-09): each tail a pane joined, and the points a pane holds (absolute times as strings). */
  liveTail: () => liveTail.slice(),
  heldPoints: (i: number) => {
    const r = held.get(i)?.reply;
    return r ? r.traces.map((t) => ({ channel: t.channel, kind: t.kind, t: Array.from(t.x, (x) => String(r.originNs + BigInt(Math.round(x * r.xScaleNs)))), y: Array.from(t.y) })) : null;
  },
  /** Shows a time span (ns, as decimal strings). */
  setView: (t0: string, t1: string) => (stopGlide(), setView(BigInt(t0), BigInt(t1))),
  /** Places cursor A at a time (ns, as a decimal string). */
  setCursor: (which: 'A' | 'B', t: string) => {
    state[which] = BigInt(t);
    scheduleDraw();
    void refreshMeasure();
  },
  /** Reads the events of the tab in front again (after a test gave the fake core some). */
  loadEvents: () => loadEvents(),
  /** The Events list as it is (every file's events in a tab of several, on its timeline). */
  eventList: () => JSON.parse(JSON.stringify(events.list)),
  /** The check results by file key, as the panels read them. */
  checkRuns: () => JSON.parse(JSON.stringify(checks.runs)),
  /** What is kept of a set's last folder run. */
  folderReport: (set: string) => JSON.parse(JSON.stringify(keptReport(set) ?? null)),
  /** What a drop or the Explorer's Open does: files the user chose. */
  openPaths: (paths: string[]) => openWithImport(paths),
  view: () => ({ t0: String(state.t0), t1: String(state.t1), back: state.history.length }),
  /** A value as readouts show it, and pane `i`'s left axis's texts (a text channel, D-ingest-12). */
  fmt: (ch: number, v: number) => fmtCh(null, ch, v),
  axisLabels: (i: number) => paneY[i]?.u0?.labels ?? null,
  setValueMap: (name: string, m: Record<string, string>) => setSetting('valueMaps', { ...settings.valueMaps, [name]: m }),
  cursors: () => ({ A: state.A == null ? null : String(state.A), B: state.B == null ? null : String(state.B) }),
  hoverT: () => (state.hoverT == null ? null : String(state.hoverT)),
  /** Moves the pointer's time as a chart would (tests of what follows it: widgets). */
  hoverAt: (t: string | null) => actions.hoverAt(t == null ? null : BigInt(t)),
  building: () => state.building && { done: state.building.done, total: state.building.total },
  panes: () => panes().map((p) => [...p]),
  layout: () => stack.panes.map((p) => (p.beside ? 'beside' : p.under ? 'under' : 'row')),
  modes: () => stack.panes.map((p) => p.mode ?? 'chart'),
  /** The panes' rows: each row's pane numbers (side by side within a row). */
  rows: () => paneRows().map((r) => [...r]),
  /** A Checks pane's folded headings. */
  paneFold: (i: number) => [...(stack.panes[i]?.fold ?? [])],
  /** Each pane's axes as last drawn (log axes in log10 units). */
  axes: () => paneY.map((r) => r && JSON.parse(JSON.stringify(r))),
  /** The left gutter every pane's plot starts after (it widens for long value labels), and each pane's plot's left. */
  gutter: () => ({ px: PAD.left, lefts: panes().map((_, i) => (hasPlot(i) ? Math.round(plotRect(i).x) : null)) }),
  /** Each plot's top as last drawn, and where its pane has it now. */
  plotTops: () => panes().flatMap((_, i) => (hasPlot(i) ? [{ drawn: drawnTop[i] ?? null, now: Math.round(plotRect(i).y) }] : [])),
  sel: () => stack.sel,
  mode: () => settings.mode,
  drawn: () => state.layers.map((l) => (l ? [...l.traces.keys()] : null)),
  /** The command table, the actions and what is enabled (t_menubar). */
  commandInfo,
  settingsNow: () => ({ ...settings }),
  focusOn: () => ui.focus,
  /** Per pane and channel: the runs of the min/max band under a reduced line (0 for a raw trace). */
  envelopes: () => state.layers.map((l) => (l ? [...l.traces.values()].map((t) => t.gl.env?.runs.length ?? 0) : null)),
  /** Per pane and channel: the connected stretches drawn dashed, and the solid runs. */
  dashes: () => state.layers.map((l) => (l ? [...l.traces.values()].map((t) => [t.gl.dashes.length, t.gl.runs.length]) : null)),
  /** The marks the charts draw: matches and rows left out. */
  bands: () => Object.entries(ui.bands).map(([i, [a, b]]) => [Number(i), String(a), String(b)]),
  /** The pane whose band the charts draw (null: none). */
  bandOwner: () => bandOwner(),
  marks: () => (ui.marks ? { pane: ui.marks.pane, hits: ui.marks.hits.length, excluded: ui.marks.excluded.length, overview: ui.marks.overview.length } : null),
  /** How many events each pane drew last. */
  eventsDrawn: () => [...evDrawn],
  /** What pane `i`'s spectrogram was drawn from: the reply's size, frequencies and time, whether another is on its way, and
   *  the axis and the plot it is on. Null before the first reply. */
  spectrogram: (i: number) => {
    const { reply: s, busy } = specOf(i);
    const { min, max } = specAxis(i);
    return s && { cols: s.cols, rows: s.rows, window: s.window, lo: s.lo, hi: s.hi, t0: String(s.t0), t1: String(s.t1), busy, axis: [min, max], plot: { ...plotRect(i), top: center.getBoundingClientRect().top, left: center.getBoundingClientRect().left } };
  },
  /** How many sample markers each pane drew last. */
  markers: () => [...markers],
  /** The overview's channels as last drawn: columns with values and those with a band. */
  overview: () => ovDrawn.map((d) => ({ ...d })),
};

// nothing saves the session before it is back
sessionBusy = true;
if (settings.folder) void showFolder(settings.folder);
const launch = await invoke<{ file: string | null; gate: '1' | '2' | '3' | '4' | 'self' | 'perf' | null; gateMode: string | null; gateSeconds: number | null; gateStamp: string | null }>('launch');
if (launch.gate) sessionBusy = false;
if (launch.gate === 'perf' && launch.file) await runGatePerf(gateApi, launch.file, launch.gateMode ?? 'table');
else if (launch.gate === 'self' && launch.file) await (await import('./selftest')).runSelftest(gateApi, launch.file);
else if (launch.gate === '4' && launch.file) await runGate4(gateApi, launch.file);
else if (launch.gate === '3' && launch.file) await runGate3(gateApi, launch.file, launch.gateMode ?? '', launch.gateSeconds ?? 60, launch.gateStamp);
else if (launch.gate === '2' && launch.file) await runGate2(gateApi, launch.file, launch.gateMode ?? 'reopen');
else if (launch.gate === '1' && launch.file) {
  await openPath(launch.file);
  await runGate(gateApi);
} else {
  // the folder's session from when the app last closed, then a file it was asked to open (in front); a window made
  // by moving a tab opens what it was handed
  await restoreWindows();
  followLinkedWindows();
  followIncomingTabs();
  const handoff = WINDOW === 'main' ? null : await invoke<{ session?: Session; folder?: string; live?: { id: number; name: string; endpoint: string } } | null>('window_take');
  let told: (() => void) | null = null;
  // (a folder opened already has its own session, and says when it is back)
  if (!switches) sessionBusy = false;
  if (WINDOW === 'main' && !switches) told = await restoreSession(settings.sessions[settings.folder], launch.file);
  else if (WINDOW === 'main') await (launch.file && openPath(launch.file));
  else if (handoff?.live) await adoptLive(handoff.live);
  else if (handoff?.session) told = await restoreSession(handoff.session, null, true);
  // what restoring said goes, but not a note naming files that are gone
  if (!switches) {
    ui.note = '';
    told?.();
  }
  if (!switches && settings.showStart && !launch.file && tabs.list.length) ui.start = true;
  // files the OS asks this app to open (a double-click on a .tlm, Open With, a second launch): those asked for while
  // it started, then each as it comes (R4)
  if (WINDOW === 'main' && !ui.viewer && !ui.browserOnly) {
    void listen<string[]>('open-paths', (e) => void openWithImport(e.payload));
    const asked = await invoke<string[]>('opened_take').catch(() => [] as string[]);
    if (asked.length) await openWithImport(asked);
  }
}

/** How an HTML export draws, as the app had it when it exported: gaps, and the exported channels' limits, looks and
 * value labels (by channel name). */
interface ExportDisplay {
  gap_lines?: 'break' | 'connect';
  limits?: Record<string, Limits>;
  channels?: Record<string, ChannelDisplay>;
  labels?: Record<string, Record<string, string>>;
  /** false: open unlocked (Python's `show()`: the person who made the page is the one looking). */
  locked?: boolean;
}

// A viewer (an HTML export): open the export's files and show the layout it was exported with.
if ((window as unknown as { __tlmViewer?: boolean }).__tlmViewer) {
  const boot = await invoke<{ files: string[]; layout: Workspace | null; widgets?: CustomWidget[]; display?: ExportDisplay | null }>('viewer_boot');
  if (boot.display?.gap_lines) setSetting('gapLines', boot.display.gap_lines);
  // the channels' limits, looks and value labels as the app had them; none in an export means none (the viewer's
  // page storage may hold another export's)
  setSetting('limits', boot.display?.limits ?? {});
  setSetting('chdisp', boot.display?.channels ?? {});
  setSetting('valueMaps', boot.display?.labels ?? {});
  // the export's widgets: SVG made safe and code as value cards, so nothing the file carries runs
  if (boot.widgets?.length) setSetting('customWidgets', boot.widgets);
  // several files are one tab: the first, and the others on its timeline (the export says how each lines up)
  if (boot.files.length > 1) await openTogetherAsking(boot.files);
  else for (const p of boot.files) await openPath(p);
  if (boot.files.length && boot.layout?.panes) {
    // the layout is of the first file
    const first = tabs.list[0];
    if (first) await showTab(first.key);
    await openLayout(boot.layout, boot.layout.name);
    // the layout's tab is the view; the file's own tab behind it only repeats it
    const plain = tabs.list.findIndex((t) => t.key === first?.key);
    if (plain >= 0 && tabs.list.some((t) => t.ws)) tabs.list.splice(plain, 1);
  }
  // a link from a check report: `#show=<start>,<end>` (ns) frames that span, a violation with context either side (a locked
  // export too: the link is the sender's choice of view, not a gesture)
  const show = /^#show=(-?\d+),(-?\d+)$/.exec(location.hash);
  if (show && state.file) checkShow(show[1], show[2], true);
  if (boot.display?.locked === false) ui.locked = false;
  ui.start = false;
}
