// The pane stack: panes in rows, a row's panes side by side in columns, a column's panes stacked (the prototype's
// model). Each pane lists its channels; `beside` puts it right of the pane before, `under` below it in the same
// column. app.ts draws into each pane's plot; PaneStack.svelte renders the panes, and these edits change them.

import { PAD, value } from './axes';
import { setSetting, settings } from './settings.svelte';
import { isLocked, setLocked, ui, viewLocked } from './ui.svelte';
import { dispOf, labelsOf } from './display.svelte';
import type { TableSum } from './tablesum';

/** How a pane shows its channels: the chart (the default, left out of saved layouts), a table of the samples in
 * view, the chart with its table below, or value tiles. */
export type PaneMode = 'chart' | 'table' | 'both' | 'values' | 'spectrum' | 'spectrogram' | 'checks' | 'gauges' | 'xy' | 'cv' | 'stats';

/** What a statistic is taken over: the whole file, the time view, or between cursors A and B. */
export type StatOver = 'file' | 'view' | 'ab';
/** What a Values or Gauges tile shows (D-ui-90): the live value, or one statistic. */
export type StatShow = 'value' | 'min' | 'max' | 'mean' | 'std' | 'count' | 'missing' | 'atA' | 'atB' | 'delta';
export interface TileStat {
  /** What the tile shows. */
  show: StatShow;
  /** What a statistic is taken over (in view when left out). */
  over?: StatOver;
}
/** One channel's statistics as shown (formatted), with where its min and max are (raw times, and as read). */
export interface StatRow {
  count: string;
  min: string;
  max: string;
  mean: string;
  std: string;
  missing: string;
  /** The raw numbers, for a gauge's needle. */
  n: Partial<Record<'count' | 'min' | 'max' | 'mean' | 'std' | 'missing', number>>;
  minT: string | null;
  maxT: string | null;
  minAt: string;
  maxAt: string;
}
/** The menu's words for what a tile shows and what it is taken over. */
export const SHOW_WORDS: [StatShow, string][] = [['value', 'Value'], ['min', 'Min'], ['max', 'Max'], ['mean', 'Mean'], ['std', 'Std'], ['count', 'Count'], ['missing', 'Missing'], ['atA', 'At A'], ['atB', 'At B'], ['delta', 'A–B change']];
export const OVER_WORDS: [StatOver, string][] = [['file', 'Whole file'], ['view', 'In view'], ['ab', 'A–B']];

/** One of a pane's value axes (design: Pane axes); what's left out is the default (fit the view, auto decimals). */
export interface AxisSettings {
  /** Fit ignoring outliers (the 0.1st–99.9th percentile; spikes are clipped and marked), fit including zero, or fixed. */
  range?: 'robust' | 'zero' | 'fixed';
  /** The fixed range's low end (with `range` `"fixed"`). */
  min?: number;
  /** The fixed range's high end. */
  max?: number;
  /** Decimals on the axis's labels (automatic when left out). */
  dec?: number;
  /** The axis's title (the unit when left out). */
  label?: string;
  /** A logarithmic scale. */
  log?: boolean;
}

/** A pane's axes: u0 for its first unit (left), u1 for its second (right). */
export type AxisKey = 'u0' | 'u1';

export interface Pane {
  channels: number[];
  /** A name of the person's own (none by default): shown before the chips, kept in layouts and exports (owner, Nov 15). */
  name?: string;
  mode?: PaneMode;
  axis?: Partial<Record<AxisKey, AxisSettings>>;
  /** Table column widths by column id ('n', 't', 'c<channel>'), where resized. */
  widths?: Record<string, number>;
  /** The chart's plot height in px, where dragged (a row's panes share it); a Checks pane's height. */
  h?: number;
  /** A Checks pane's folded headings: `s:<set>` for a set, `g:<set> › <group>` for a group in it. */
  fold?: string[];
  /** The table's height under a chart ('both'), where dragged. */
  tableH?: number;
  /** A column's share of its row's width (on the column's first pane), where dragged: 1 each by default. */
  grow?: number;
  /** Table sort keys in order, by column id ('t', 'c<channel>'; the sample column can't sort). */
  sort?: { col: string; desc: boolean }[];
  /** Table filters by column id: the text typed (`> 1.5`, `1..2`, `blank`, joined with and / or). */
  filters?: Record<string, string>;
  /** Where a table's filter looks: `scope` 'file' for every row (else the rows in view), and `apply` to leave the rows it
   *  filters out from this file's charts, statistics and values (always over the whole file). */
  tfilt?: { scope?: 'file'; apply?: boolean };
  /** Channels whose columns the table leaves out (they stay in the pane and its chart). */
  hideCols?: number[];
  /** The summary under the table (none when left out). */
  sum?: TableSum;
  /** Event markers on this pane: its own choice; left out, it follows the top bar's E (owner decision 5, Nov 14). */
  events?: boolean;
  /** Gauges: each channel's widget choices by channel name (type, range, size, min/max marks, ...). */
  widgets?: Record<string, WidgetCfg>;
  /** XY: the X channel (the pane's first channel when left out), whether the axes keep equal scale (on for a
   *  longitude/latitude pair), and the local zoom as `[x0, x1, y0, y1]`. */
  x?: number;
  xyEqual?: boolean;
  xyView?: [number, number, number, number];
  /** Spectrogram: the channel shown, by number (the pane's first when left out), and what is not as by default. */
  spec?: SpecSettings & { channel?: number };
  beside?: boolean;
  under?: boolean;
  /** A Stats pane's span (D-ui-89; in view when left out). */
  over?: StatOver;
  /** Tiles that show a statistic instead of the value, by channel (D-ui-90). */
  tileStat?: Record<string, TileStat>;
  /** A Gauges pane's check tiles (D-ui-91), by set and check name. */
  checkTiles?: CheckTile[];
  /** In panes just read from a layout: the automatic colour each channel was drawn in, a palette slot 1 to 8. The tab
   *  takes them over (`stack.colors`) as it shows the panes. */
  colors?: Record<number, number>;
}

/** How a Spectrogram pane shows its channel; what's left out is automatic. */
export interface SpecSettings {
  /** Samples in each window, a power of two: more tell closer frequencies apart, fewer tell closer times apart. */
  window?: number;
  /** The colours' span in decibels down from the strongest amplitude shown (60 when left out). */
  span?: number;
  /** The frequencies shown, `[lowest, highest]` in Hz (all of them when left out). */
  hz?: [number, number];
}

/** A tile bound to one check. `snap` is its result as an HTML export took it (owner, Dec 12: a snapshot, no checks run
 *  in the page); the app reads the live result. */
export interface CheckTile {
  /** The check's set, by name. */
  set: string;
  /** The check, by name. */
  check: string;
  /** The result as an HTML export took it; the app ignores it and shows the live result. */
  snap?: { verdict: string; key: string; count: number; secs: number; first: [string, string] | null };
}

/** What a person chose for one channel's widget; what's left out is automatic. */
export interface WidgetCfg {
  /** A built-in type (`arc`, `ring`, ...) or the id of a widget of your own. */
  type?: string;
  /** The scale's low end; with `max`, else the recording's range widened to its limits. */
  min?: number;
  /** The scale's high end. */
  max?: number;
  /** The tile's size. */
  size?: 'S' | 'M' | 'L' | '2x2';
  /** Min and max in view marks (on unless false). */
  hold?: boolean;
  /** Commanded vs actual: the difference that is fine, in percent. */
  tol?: number;
  /** XY dot: the trail's length in seconds. */
  trail?: number;
  /** A code widget's inputs: its roles bound to channels by name. */
  inputs?: Record<string, string>;
  /** A code widget's parameters' values, by parameter name. */
  params?: Record<string, string>;
}

/** Columns a row holds at most. */
export const MAX_PER_ROW = 4;

export const stack = $state({
  panes: [] as Pane[],
  sel: 0,
  /** The tab's automatic colours: the palette slot (0 to 7) of each channel it has plotted. */
  colors: {} as Record<number, number>,
  /** Each channel's value at the pointer, shown in its chips. */
  values: {} as Record<number, string>,
  /** Each channel's value when the pointer is off the charts: at cursor A, else at the end of the view. */
  resting: {} as Record<number, string>,
  /** Where each channel's shown value stands against its limits (tiles take their colour from it). */
  levels: {} as Record<number, string>,
  restingLevels: {} as Record<number, string>,
  /** Panes drawn from summaries for now (labelled "coarse" until the exact view comes). */
  coarse: [] as boolean[],
  /** Exact statistics for the Stats panes and stat tiles, by span: its words, length and the channels' rows. */
  stats: {} as Partial<Record<StatOver, { span: string; rows: Record<number, StatRow> }>>,
  /** The values at cursors A and B and their change, for tiles that show them. */
  statsAt: { A: {} as Record<number, string>, B: {} as Record<number, string>, delta: {} as Record<number, string>, n: {} as Record<string, number> },
});

/** Decimals each channel's values show, by `file:channel`: from the whole file's range once it is read, and until then
 * from the first range that drew it. */
export const decs: Record<string, number> = $state({});
/** The `file:channel`s whose decimals came from the whole file's range: they no longer change, unless the file's values do. */
const wholeDecs = new Set<string>();

/** The decimals for values from `lo` to `hi`: four digits at the largest magnitude, and enough to tell values three
 * digits apart across the range (1.000004 to 1.000006 read 1.000 in rc.4), 0 to 9; null when the range says nothing. */
export function decimalsOver(lo: number, hi: number): number | null {
  const m = Math.max(Math.abs(lo), Math.abs(hi));
  if (!Number.isFinite(m) || m === 0) return null;
  const span = Math.abs(hi - lo);
  const bySpan = Number.isFinite(span) && span > 0 ? 2 - Math.floor(Math.log10(span)) : 0;
  return Math.max(0, Math.min(9, Math.max(3 - Math.floor(Math.log10(m)), bySpan)));
}

/** Learns channel `ch`'s decimals from a range it was drawn over (`decimalsOver`). The whole file's range (`whole`)
 * replaces one learned from a view: decimals learned from whichever view drew first changed when the same file was
 * opened again (2 decimals, then 3; owner's macOS pass, Dec 21). True when the whole file's range changed them: what was
 * already written with the old ones is due again. */
export function learnDecimals(file: number, ch: number, lo: number, hi: number, whole = false): boolean {
  const k = `${file}:${ch}`;
  const m = Math.max(Math.abs(lo), Math.abs(hi));
  if (wholeDecs.has(k) || (!whole && k in decs) || !Number.isFinite(m)) return false;
  if (whole) wholeDecs.add(k);
  const dec = decimalsOver(lo, hi);
  if (dec == null) return false;
  const changed = whole && decs[k] !== dec;
  decs[k] = dec;
  return changed;
}

/** The file's values changed (a scale, a derived channel): its channels keep the decimals they show until its whole range
 *  is read again (`learnDecimals`). */
export function relearnDecimals(file: number): void {
  for (const k of [...wholeDecs]) if (k.startsWith(`${file}:`)) wholeDecs.delete(k);
}

/** Whether channel `ch`'s decimals came from its whole file. */
export const decimalsKnown = (file: number, ch: number): boolean => wholeDecs.has(`${file}:${ch}`);

/** A channel's value labels: the person's value map over the file's own texts (a CSV text column, D-ingest-12). `at`,
 *  the channel's index when the caller has it, saves looking for it by name (a Gauges frame formats every card's value:
 *  the look-up was half its time, S5.4-12). */
export function valueMap(name: string, at?: number): Record<string, string> | undefined {
  const c = at != null && ui.channels[at]?.name === name ? ui.channels[at] : ui.channels.find((x) => x.name === name);
  const own = c?.labels;
  const mine = labelsOf(name);
  if (!own?.length) return mine;
  return { ...Object.fromEntries(own.map((l, k) => [String(k), l])), ...mine };
}

/** A channel's value in its decimals (about six significant digits until they're known). */
export function fmtCh(file: number | null, ch: number, v: number | null | undefined): string {
  const name = ui.channels[ch]?.name ?? '';
  const label = v == null ? undefined : valueMap(name, ch)?.[String(v)];
  if (label != null) return label;
  const d = dispOf(name).dec ?? (file == null ? undefined : decs[`${file}:${ch}`]);
  if (d == null || v == null || !Number.isFinite(v)) return value(v);
  return v.toFixed(d);
}

/** A measurement (Stats, a cursor's value or Δ) in the channel's decimals, with more when those would hide it: at least
 * three significant digits (a std dev of 0.000004 on a channel shown to 3 decimals read 0.000 in rc.4); exponent form
 * below 1e-9. */
export function fmtMeasure(file: number | null, ch: number, v: number | null | undefined): string {
  return enoughDigits(fmtCh(file, ch, v), v);
}

/** `out`, how `v` reads in its channel's decimals, with more of them when those would hide it. */
export function enoughDigits(out: string, v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v) || v === 0 || !/^-?\d+\.?\d*$/.test(out)) return out;
  const need = 2 - Math.floor(Math.log10(Math.abs(v)));
  const have = out.includes('.') ? out.length - out.indexOf('.') - 1 : 0;
  if (need <= have) return out;
  return need > 9 ? v.toExponential(2) : v.toFixed(need);
}

/** Called after every edit (app.ts saves the layout and asks for a view). */
let changed = () => {};
export function onStackChange(f: () => void): void {
  changed = f;
}

/** Rows of pane indexes: a pane starts a new row unless it is beside or under the one before. */
export function rows(): number[][] {
  const out: number[][] = [];
  stack.panes.forEach((p, i) => {
    if ((!p.beside && !p.under) || !out.length) out.push([i]);
    else out[out.length - 1].push(i);
  });
  return out;
}

/** A row's columns: each a run of panes, the first one beside (or starting the row), the rest under it. */
export function columns(row: number[]): number[][] {
  const out: number[][] = [];
  for (const i of row) {
    if (stack.panes[i].under && out.length) out[out.length - 1].push(i);
    else out.push([i]);
  }
  return out;
}

/** Whether pane `i` is the bottom of its column in the last row: its plot carries the time labels. */
export function labelled(i: number): boolean {
  if (settings.timeAxis === 'every' || (settings.timeAxis === 'auto' && window.innerWidth < 700)) return hasChart(i);
  const rs = rows();
  const last = rs[rs.length - 1] ?? [];
  return columns(last).some((c) => c[c.length - 1] === i);
}

/** The palette slot of channel `ch` (its number's, until it is plotted and assigned one). */
export const colorIdx = (ch: number): number => stack.colors[ch] ?? ch % 8;

/** Gives every plotted channel without one a palette slot: the one its layout was saved with, else the least-used one,
 *  and not one already in its pane. */
function assignColors(): void {
  const colors = stack.colors;
  for (const p of stack.panes) {
    if (!p.colors) continue;
    for (const [ch, slot] of Object.entries(p.colors)) colors[Number(ch)] = slot - 1;
    delete p.colors;
  }
  const used = new Array<number>(8).fill(0);
  for (const p of stack.panes) for (const ch of p.channels) if (colors[ch] != null) used[colors[ch]]++;
  for (const p of stack.panes) {
    for (const ch of p.channels) {
      if (colors[ch] != null) continue;
      const here = new Set(p.channels.map((c) => colors[c]));
      let best = 0;
      for (let c = 1; c < 8; c++) {
        const [a, b] = [used[best] + (here.has(best) ? 100 : 0), used[c] + (here.has(c) ? 100 : 0)];
        if (b < a) best = c;
      }
      colors[ch] = best;
      used[best]++;
    }
  }
}

/** Keeps the flags consistent: the first pane starts a row, nothing is both beside and under, rows stay narrow. */
export function normalize(): void {
  let cols = 0;
  stack.panes.forEach((p, i) => {
    if (i === 0) p.beside = p.under = false;
    if (p.under && p.beside) p.beside = false;
    if (p.beside && cols >= MAX_PER_ROW) p.beside = false;
    cols = p.under ? cols : p.beside ? cols + 1 : 1;
    if (p.mode === 'chart') delete p.mode;
    if (!p.under) delete p.under;
    if (!p.beside) delete p.beside;
  });
  stack.sel = Math.max(0, Math.min(stack.sel, stack.panes.length - 1));
  assignColors();
}

/** Whether a locked view stops tables sorting and filtering. */
export const sortLocked = () => isLocked() && !settings.lockSortFilter;

/** A pane placed into a row takes the row's height, so panes side by side stay level (the others' height wins). */
function levelRow(p: Pane): void {
  const row = rows().find((r) => r.some((k) => stack.panes[k] === p));
  const other = row?.map((k) => stack.panes[k]).find((q) => q !== p);
  if (!other) return;
  if (other.h == null) delete p.h;
  else p.h = other.h;
}

function edit(f: () => void, viewOnly = false): void {
  if (!viewOnly && viewLocked()) {
    note('The layout is locked.', () => setLocked(false), 'Unlock');
    return;
  }
  remember();
  f();
  normalize();
  changed();
}

/** Undo and redo for the layout (panes, their channels and views): ⌘Z and ⇧⌘Z, as any Mac app (owner, Nov 14). A step
 * belongs to the file in front; another file's history is dropped. Other edits of the file in front (channels moved
 * into a category) join the same history as steps with their own undo and redo (owner, X4 Nov 22: one Undo everywhere).
 * An edit of no file (a layout renamed or deleted) is a step of every file's history: it stays when the file changes. */
type Snap = { path: string; panes: Pane[]; sel: number };
type Act = { path: string; undo: () => void; redo: () => void };
type Step = Snap | Act;
const past: Step[] = [];
const future: Step[] = [];
const snap = (): Snap => ({ path: ui.path, panes: $state.snapshot(stack.panes) as Pane[], sel: stack.sel });
/** Steps of no one file (`path` ANY) are kept when the file in front changes. */
const ANY = '\u0000any';
const here = (s: Step): boolean => s.path === ui.path || s.path === ANY;
function push(s: Step): void {
  if (past.some((p) => !here(p))) past.splice(0, past.length, ...past.filter(here));
  past.push(s);
  if (past.length > 100) past.shift();
  future.length = 0;
}
const remember = (): void => push(snap());
function restore(from: Step[], to: Step[]): boolean {
  while (from.length && !here(from[from.length - 1])) from.pop();
  const s = from.pop();
  if (!s) return false;
  if ('undo' in s) {
    if (from === past) s.undo();
    else s.redo();
    to.push(s);
    return true;
  }
  to.push(snap());
  stack.panes.splice(0, stack.panes.length, ...s.panes);
  stack.sel = Math.min(s.sel, Math.max(0, stack.panes.length - 1));
  normalize();
  changed();
  return true;
}
/** Takes back the last change; false when there is none. */
export const undoLayout = (): boolean => restore(past, future);
/** Does again what Undo took back; false when there is nothing. */
export const redoLayout = (): boolean => restore(future, past);
/**
 * Adds an edit that isn't the panes' (it is already done) to the Undo history of the file in front. Returns what a
 * toast's Undo runs: the same as ⌘Z when it is the last step, else that step alone, taken out of the history. With
 * `anyFile` the edit is no file's (a layout's): it stays in the history whichever file is in front.
 */
export function undoable(undo: () => void, redo: () => void, anyFile = false): () => void {
  const s: Act = { path: anyFile ? ANY : ui.path, undo, redo };
  push(s);
  return () => {
    if (past[past.length - 1] === s) return void undoLayout();
    const k = past.indexOf(s);
    if (k < 0) return;
    past.splice(k, 1);
    s.undo();
  };
}

/** A toast's Undo for the edit just made: ⌘Z while that edit is still the last step (so ⇧⌘Z can redo it), else `fallback`. */
function stepBack(fallback: () => void): () => void {
  const s = past[past.length - 1];
  return () => (past[past.length - 1] === s ? void undoLayout() : fallback());
}

const rowOf = (i: number) => rows().find((r) => r.includes(i)) ?? [i];
const copy = (panes: Pane[]): Pane[] => panes.map((p) => ({ ...p, channels: [...p.channels] }));

export function addPaneBelow(i: number): void {
  const r = rowOf(i);
  edit(() => {
    stack.panes.splice(r[r.length - 1] + 1, 0, { channels: [] });
    stack.sel = r[r.length - 1] + 1;
  });
}

/** A new, empty pane below the selected pane's row, or at the bottom when no pane is selected (Add pane, ⋯ New
 * pane, ⌘⇧N; owner, rc.1 test plan 3.5: always at the bottom made a layout hard to build). */
export function addPaneBelowSelected(): void {
  const n = stack.panes.length;
  addPaneBelow(stack.sel >= 0 && stack.sel < n ? stack.sel : n - 1);
}

/** A new, empty pane below pane `i`, in its column. */
export function splitDown(i: number): void {
  edit(() => {
    stack.panes.splice(i + 1, 0, { channels: [], under: true });
    stack.sel = i + 1;
  });
}

/** A new, empty pane right of pane `i`'s column, in its row. */
export function splitRight(i: number): void {
  const col = columns(rowOf(i)).find((c) => c.includes(i)) ?? [i];
  const at = col[col.length - 1] + 1;
  edit(() => {
    stack.panes.splice(at, 0, { channels: [], beside: true });
    stack.sel = at;
  });
}

export const canSplitRight = (i: number) => columns(rowOf(i)).length < MAX_PER_ROW;

/** The same channels again, below pane `i` (or, with `beside`, right of it). */
export function duplicate(i: number, beside = false): void {
  const p = stack.panes[i];
  edit(() => {
    const again = { ...p, channels: [...p.channels], beside: undefined, under: undefined, ...(p.name ? { name: `${p.name} copy` } : {}) };
    stack.panes.splice(i + 1, 0, beside ? { ...again, beside: true } : { ...again, under: p.under });
    stack.sel = i + 1;
  });
}

/** A copy of pane `i` with `channels` in place of its own, below it (Duplicate for ▸ file N). */
export function duplicateFor(i: number, channels: number[]): void {
  const p = stack.panes[i];
  edit(() => {
    stack.panes.splice(i + 1, 0, { ...p, channels: [...channels], beside: undefined, under: p.under, ...(p.name ? { name: `${p.name} copy` } : {}) });
    stack.sel = i + 1;
  });
}

/** Pane `i` reads channel `to` where it read `from` (From file ▸); where it has `to` already, `from` just goes. */
export function swapChannel(i: number, from: number, to: number): void {
  edit(() => {
    const p = stack.panes[i];
    const at = p.channels.indexOf(from);
    if (at < 0) return;
    if (p.channels.includes(to)) p.channels.splice(at, 1);
    else p.channels[at] = to;
  });
}

/** Adds the channels pane `i` doesn't have yet (Add from every file). */
export function addChannelsTo(i: number, chs: number[]): void {
  edit(() => {
    const p = stack.panes[i];
    for (const c of chs) if (!p.channels.includes(c)) p.channels.push(c);
  });
}

/** A pane's name where it is told apart from the others (the overview's picker): its own, else its number. */
export const paneTitle = (i: number): string => stack.panes[i]?.name?.trim() || `pane ${i + 1}`;

/** Gives pane `i` a name of its own, or none for an empty one; with Undo like any change to the panes. */
export function renamePane(i: number, raw: string): void {
  const name = raw.trim().slice(0, 60);
  if ((stack.panes[i]?.name ?? '') === name) return;
  edit(() => {
    if (name) stack.panes[i].name = name;
    else delete stack.panes[i].name;
  });
}

/** Closes the panes `keep` leaves out, with Undo in the note under the top bar. */
/**
 * The panes `keep` keeps, with their flags redone so each stays in its own row and column: the first one left in a row
 * starts it, the first one left in a column goes beside the one before, the rest stay under it. (A pane after a closed
 * one never moves up a row.)
 */
export function prune(arr: Pane[], keep: (p: Pane, i: number) => boolean): Pane[] {
  let row = -1;
  let col = -1;
  const at = arr.map((p, i) => {
    if (i === 0 || (!p.beside && !p.under)) (row++, (col = 0));
    else if (!p.under) col++;
    return { row, col };
  });
  const out: Pane[] = [];
  let last: { row: number; col: number } | null = null;
  arr.forEach((p, i) => {
    if (!keep(p, i)) return;
    const { row, col } = at[i];
    if (!last || last.row !== row) Object.assign(p, { beside: undefined, under: undefined });
    else if (last.col !== col) Object.assign(p, { beside: true, under: undefined });
    else Object.assign(p, { beside: undefined, under: true });
    last = at[i];
    out.push(p);
  });
  return out;
}

function closeExcept(keep: (i: number) => boolean, what: string): void {
  const before = copy(stack.panes);
  const sel = stack.sel;
  const n = stack.panes.filter((_, i) => !keep(i)).length;
  if (!n) return;
  // prune rewrites the panes left (their row flags) in place: inside edit, after Undo has its snapshot (owner, Y1 Nov 23)
  edit(() => {
    const kept = prune(stack.panes.slice(), (_, i) => keep(i));
    const newSel = Math.max(0, kept.indexOf(stack.panes[sel]));
    stack.panes = kept;
    stack.sel = newSel;
  });
  note(
    `Closed ${n} pane${n === 1 ? '' : 's'} (${what}).`,
    stepBack(() =>
      edit(() => {
        stack.panes = before;
        stack.sel = sel;
      }),
    ),
  );
}

/** Adds channels to pane `i` (those it has already stay), and selects it. */
export function addChannels(chs: number[], i = stack.sel): void {
  edit(() => {
    if (!stack.panes.length) stack.panes.push({ channels: [] });
    const p = stack.panes[Math.min(i, stack.panes.length - 1)];
    for (const ch of chs) if (!p.channels.includes(ch)) p.channels.push(ch);
    stack.sel = Math.min(i, stack.panes.length - 1);
  });
}

/** Takes `ch` out of pane `from`; a pane that has none left is removed, its column carried on (the prototype's). Returns the panes. */
function leave(arr: Pane[], ch: number, from: number): Pane[] {
  const src = arr[from];
  if (!src) return arr;
  src.channels = src.channels.filter((c) => c !== ch);
  if (src.channels.length) return arr;
  return prune(arr, (_, k) => k !== from);
}

/** Moves (or, with `copy`, copies) channel `ch` from pane `from` to pane `to`, before channel `before` there (the end when null). */
export function moveChannel(ch: number, from: number, to: number, before: number | null = null, copy = false): void {
  edit(() => {
    const src = stack.panes[from];
    const dst = stack.panes[to];
    if (!src || !dst) return;
    dst.channels = dst.channels.filter((c) => c !== ch);
    const at = before == null ? -1 : dst.channels.indexOf(before);
    if (at >= 0) dst.channels.splice(at, 0, ch);
    else dst.channels.push(ch);
    if (!copy && from !== to) stack.panes = leave(stack.panes.slice(), ch, from);
    stack.sel = stack.panes.indexOf(dst);
  });
}

/** Takes one channel out of pane `i`. */
export function removeChannel(ch: number, i: number): void {
  edit(() => {
    if (stack.panes[i]) stack.panes[i].channels = stack.panes[i].channels.filter((c) => c !== ch);
  });
}

/** Takes channels out of every pane. */
export function removeChannels(chs: number[]): void {
  edit(() => stack.panes.forEach((p) => (p.channels = p.channels.filter((c) => !chs.includes(c)))));
}

/** Takes these channels out of pane `i` only (Explorer's selection bar: Remove from pane N); the pane stays. */
export function removeChannelsFrom(i: number, chs: number[]): void {
  if (!stack.panes[i]) return;
  edit(() => (stack.panes[i].channels = stack.panes[i].channels.filter((c) => !chs.includes(c))));
}

/** A new pane (a chart, or a table) at the end of the stack with these channels, selected. */
export function newPaneWith(chs: number[], mode?: PaneMode, out?: { ch: number; from: number }): void {
  edit(() => {
    if (out) stack.panes = leave(stack.panes.slice(), out.ch, out.from);
    stack.panes.push({ channels: [...chs], ...(mode && mode !== 'chart' ? { mode } : {}) });
    stack.sel = stack.panes.length - 1;
  });
}

/** A new pane with these channels below the selected pane's row (at the end when none is selected), selected: what
 * "open in a new chart / table" does from the Explorer, a table's selected columns and a check (owner, rc.1 test plan
 * 3.5, as the prototype). A drop on empty space keeps newPaneWith: it goes where it was dropped. */
export function newPaneBelowSelected(chs: number[], mode?: PaneMode): void {
  const n = stack.panes.length;
  if (!(stack.sel >= 0 && stack.sel < n)) return newPaneWith(chs, mode);
  const r = rowOf(stack.sel);
  const at = r[r.length - 1] + 1;
  edit(() => {
    stack.panes.splice(at, 0, { channels: [...chs], ...(mode && mode !== 'chart' ? { mode } : {}) });
    stack.sel = at;
  });
}

/** A new chart pane for each channel, in the order given, below the selected pane's row (at the end when none is
 * selected); the last is selected. One step of Undo, also in the note (owner, Windows test plan note 2). */
/** How One pane each lays its panes out: one under another, side by side (at most four a row, more wrap evenly), or in
 *  a grid of about √N across (owner, Dec 3). */
export type Arrange = 'stacked' | 'row' | 'grid';

/** The rows of `n` panes for an arrangement: how many in each row. `across` is the grid's override (0: about √N). */
export function arrangeRows(n: number, arrange: Arrange, across = 0, width = Infinity): number[] {
  if (arrange === 'stacked' || n <= 1) return Array.from({ length: n }, () => 1);
  if (arrange === 'row') {
    const rows = Math.ceil(n / MAX_PER_ROW);
    const base = Math.floor(n / rows);
    return Array.from({ length: rows }, (_, r) => base + (r < n % rows ? 1 : 0));
  }
  // a grid: about √N across, at most four and at least ~320 px a pane; the last row is the short one
  let k = across >= 2 ? Math.min(across, MAX_PER_ROW) : Math.min(MAX_PER_ROW, Math.ceil(Math.sqrt(n)));
  if (!(across >= 2)) k = Math.max(1, Math.min(k, Math.floor(width / 320)));
  return Array.from({ length: Math.ceil(n / k) }, (_, r) => Math.min(k, n - r * k));
}

/** One pane each, after the selected pane's row, arranged as asked; over 16 panes a note asks first. One undo step. */
export function newPaneEach(chs: number[], arrange: Arrange = 'stacked', confirmed = false): void {
  if (!chs.length) return;
  if (viewLocked()) return void note('The layout is locked.', () => setLocked(false), 'Unlock');
  if (chs.length > 16 && !confirmed) return void note(`One pane each makes ${chs.length} panes.`, () => newPaneEach(chs, arrange, true), `Make ${chs.length} panes`);
  const n = stack.panes.length;
  const at = stack.sel >= 0 && stack.sel < n ? rowOf(stack.sel).slice(-1)[0] + 1 : n;
  const before = copy(stack.panes);
  const sel = stack.sel;
  const width = typeof document === 'undefined' ? Infinity : (document.getElementById('stack')?.clientWidth ?? Infinity);
  const lay = (across: number) => {
    const rows = arrangeRows(chs.length, arrange, across, width);
    const made: Pane[] = [];
    let k = 0;
    for (const len of rows) for (let c = 0; c < len; c++) made.push({ channels: [chs[k++]], ...(c > 0 ? { beside: true } : {}) });
    edit(() => {
      const arr = copy(before);
      arr.splice(at, 0, ...made);
      stack.panes = arr;
      stack.sel = at + chs.length - 1;
    });
    return rows;
  };
  const rows = lay(settings.eachAcross);
  const back = stepBack(() =>
    edit(() => {
      stack.panes = before;
      stack.sel = sel;
    }),
  );
  const what = `Added ${chs.length === 1 ? 'a pane' : `${chs.length} panes`}, one per channel${arrange === 'stacked' ? '' : arrange === 'row' ? ', side by side' : `, ${rows[0]} across`}.`;
  if (arrange !== 'grid' || chs.length < 3) return void note(what, back);
  // a grid offers the next width: 2, 3, 4 across, remembered for the next grid
  const next = (rows[0] % MAX_PER_ROW) + 1 < 2 ? 2 : (rows[0] % MAX_PER_ROW) + 1;
  note(what, () => {
    setSetting('eachAcross', next);
    const again = lay(next);
    note(`${chs.length} panes, ${again[0]} across.`, back);
  }, `${next} across`);
}

/** A new pane, a row of its own, before pane `before` (a row's first pane). */
export function newPaneBefore(chs: number[], before: number, mode?: PaneMode, out?: { ch: number; from: number }): void {
  const target = stack.panes[before];
  if (!target) return newPaneWith(chs, mode, out);
  edit(() => {
    const arr = out ? leave(stack.panes.slice(), out.ch, out.from) : stack.panes.slice();
    const k = Math.max(0, arr.indexOf(target));
    arr.splice(k, 0, { channels: [...chs], ...(mode && mode !== 'chart' ? { mode } : {}) });
    stack.panes = arr;
    stack.sel = k;
  });
}

/** A new pane with these channels on the left or right of pane `to`, in its row (a column of its own). */
export function newPaneBeside(chs: number[], to: number, side: 'left' | 'right', mode?: PaneMode, out?: { ch: number; from: number }): void {
  if (!stack.panes[to]) return newPaneWith(chs, mode, out);
  edit(() => {
    const target = stack.panes[to];
    // a chip moved to its own pane's edge leaves that pane too (it keeps its other channels)
    if (out && out.from === to && target.channels.length === 1 && target.channels[0] === out.ch) return;
    const arr = out ? leave(stack.panes.slice(), out.ch, out.from) : stack.panes.slice();
    to = arr.indexOf(target);
    if (to < 0) return;
    const made: Pane = { channels: [...chs], ...(mode && mode !== 'chart' ? { mode } : {}) };
    let k = to;
    if (side === 'right') {
      k++;
      while (k < arr.length && arr[k].under) k++;
      made.beside = true;
    } else {
      while (k > 0 && arr[k].under) k--;
      made.beside = arr[k].beside;
      arr[k].beside = true;
    }
    arr.splice(k, 0, made);
    stack.panes = arr;
    stack.sel = k;
    levelRow(stack.panes[k]);
  });
}

/** Takes every channel out of every pane, keeping the panes, with Undo. */
export function clearChannels(): void {
  const before = copy(stack.panes);
  if (!before.some((p) => p.channels.length)) return;
  edit(() => stack.panes.forEach((p) => (p.channels = [])));
  note('Removed every channel from the panes.', stepBack(() => edit(() => (stack.panes = before))));
}

/** Takes every channel out of pane `i`, keeping the pane, with Undo (a pane's ⋯ menu: owner, Windows test plan note 8). */
export function clearPane(i: number): void {
  if (!stack.panes[i]?.channels.length) return;
  if (viewLocked()) return edit(() => {});
  const before = copy(stack.panes);
  const sel = stack.sel;
  const name = paneTitle(i);
  edit(() => {
    stack.panes[i].channels = [];
    stack.sel = i;
  });
  note(
    `Removed every channel from ${name}.`,
    stepBack(() =>
      edit(() => {
        stack.panes = before;
        stack.sel = sel;
      }),
    ),
  );
}

/** Closes every pane, with Undo. */
export function clearPanes(): void {
  const before = copy(stack.panes);
  const sel = stack.sel;
  if (!before.length) return;
  edit(() => {
    stack.panes = [];
    stack.sel = 0;
  });
  note(
    `Removed ${before.length === 1 ? 'the pane' : `all ${before.length} panes`}.`,
    stepBack(() =>
      edit(() => {
        stack.panes = before;
        stack.sel = sel;
      }),
    ),
  );
}

export const closePane = (i: number) => closeExcept((k) => k !== i, 'close pane');
export const closeOthers = (i: number) => closeExcept((k) => k === i, 'close others');
export function closeBelow(i: number): void {
  const r = rowOf(i);
  closeExcept((k) => k <= r[r.length - 1], 'close panes below');
}
export const hasBelow = (i: number) => {
  const r = rowOf(i);
  return r[r.length - 1] < stack.panes.length - 1;
};

export type Zone = 'left' | 'right' | 'top' | 'bottom' | 'middle';

/**
 * Drops pane `from` on pane `to`: onto its left or right edge (beside it), top or bottom (a row of its own above or
 * below), or the middle (its channels join `to`'s). `copy` leaves the original in place.
 */
export function dropPane(from: number, to: number, zone: Zone, copy = false): void {
  if (!stack.panes[from] || !stack.panes[to] || (from === to && (zone === 'middle' || copy))) return;
  edit(() => {
    const src = stack.panes[from];
    const target = stack.panes[to];
    if (zone === 'middle') {
      for (const ch of src.channels) if (!target.channels.includes(ch)) target.channels.push(ch);
      if (!copy) stack.panes = prune(stack.panes.slice(), (_, k) => k !== from);
      stack.sel = stack.panes.indexOf(target);
      return;
    }
    const moved: Pane = { ...src, channels: [...src.channels], beside: undefined, under: undefined };
    // the panes left keep their rows and columns
    const arr = copy ? stack.panes.slice() : prune(stack.panes.slice(), (_, k) => k !== from);
    const at = arr.indexOf(target);
    const rowStart = () => {
      let k = at;
      while (k > 0 && (arr[k].beside || arr[k].under)) k--;
      return k;
    };
    let placed = moved;
    if (zone === 'top') arr.splice(rowStart(), 0, moved);
    else if (zone === 'bottom') {
      let k = at + 1;
      while (k < arr.length && (arr[k].beside || arr[k].under)) k++;
      arr.splice(k, 0, moved);
    } else if (zone === 'right') {
      let k = at + 1;
      while (k < arr.length && arr[k].under) k++;
      placed = { ...moved, beside: true };
      arr.splice(k, 0, placed);
    } else {
      let k = at;
      while (k > 0 && arr[k].under) k--;
      const top = arr[k];
      placed = { ...moved, beside: top.beside };
      arr.splice(k, 0, placed);
      top.beside = true;
    }
    stack.panes = arr;
    stack.sel = arr.indexOf(placed);
    if (zone === 'left' || zone === 'right') levelRow(stack.panes[stack.sel]);
  });
}

/** The views "every pane as…" leaves as they are, by the name a note gives them. */
const KEEPS: Partial<Record<PaneMode, string>> = { values: 'values', spectrum: 'spectrum', spectrogram: 'spectrogram', checks: 'checks', gauges: 'gauges', xy: 'XY', stats: 'stats' };
/** Every pane with channels as a chart, a table or both (panes of values keep their view, and a note says so: owner,
 * Windows test plan note 7). */
export function setAllModes(mode: 'chart' | 'table' | 'both'): void {
  if (viewLocked()) return edit(() => {});
  // when every pane with channels shows one of those views (as Every pane as… leaves them), they all change: else
  // there'd be no way back from it
  const one = allView();
  const keep = (p: Pane) => !!(p.mode && KEEPS[p.mode]) && !(one && KEEPS[one] && p.channels.length);
  const kept = [...new Set(stack.panes.flatMap((p) => (keep(p) ? [KEEPS[p.mode!]!] : [])))];
  edit(() => {
    for (const p of stack.panes) if (!keep(p)) p.mode = mode;
  });
  if (!kept.length) return;
  const names = kept.length === 1 ? kept[0] : `${kept.slice(0, -1).join(', ')} and ${kept[kept.length - 1]}`;
  note(`${names[0].toUpperCase()}${names.slice(1)} panes stay as they are.`);
}

/** The views "every pane as…" offers besides chart, table and both (the top bar's ⋯; XY is left out: it needs a pair). */
export type AllView = 'cv' | 'values' | 'gauges' | 'stats' | 'spectrum' | 'spectrogram' | 'checks';
/** Every pane with channels as `mode`, whatever it showed (owner, Dec 15); a pane with no channels stays as it is. */
export function setAllViews(mode: AllView): void {
  if (viewLocked()) return edit(() => {});
  edit(() => {
    for (const p of stack.panes) if (p.channels.length) p.mode = mode;
  });
}

/** The view every pane with channels shares, of any kind, when they do (else null). */
export function allView(): PaneMode | null {
  const ms = new Set(stack.panes.filter((p) => p.channels.length).map((p) => p.mode ?? 'chart'));
  return ms.size === 1 ? [...ms][0] : null;
}

/** The view every pane shares, when they do (else null). */
export function allMode(): null | 'chart' | 'table' | 'both' {
  const ms = new Set(stack.panes.filter((p) => p.channels.length && p.mode !== 'values' && p.mode !== 'spectrum' && p.mode !== 'spectrogram' && p.mode !== 'checks' && p.mode !== 'stats').map((p) => p.mode ?? 'chart'));
  return ms.size === 1 ? ([...ms][0] as 'chart' | 'table' | 'both') : null;
}

export function setMode(i: number, mode: PaneMode): void {
  edit(() => {
    stack.panes[i].mode = mode;
    stack.sel = i;
  });
}

/** Sets the plot height of pane `i` and the panes beside it (undefined: back to the default). */
export function setPlotH(i: number, h: number | undefined): void {
  edit(() => {
    for (const k of rowOf(i)) {
      if (h == null) delete stack.panes[k].h;
      else stack.panes[k].h = Math.round(Math.max(60, Math.min(800, h)));
    }
  });
}

/** The columns of a row (by their first panes) take these shares of its width; none: equal again. */
export function setGrow(firsts: number[], shares: number[] | null): void {
  edit(() => {
    firsts.forEach((k, n) => {
      if (!shares) delete stack.panes[k].grow;
      else stack.panes[k].grow = Math.round(shares[n] * 1000) / 1000;
    });
  });
}

/** Folds or unfolds a heading of Checks pane `i` (`key`: `s:<set>` or `g:<set> › <group>`). */
export function setFold(i: number, key: string, folded: boolean): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p) return;
    const next = (p.fold ?? []).filter((k) => k !== key);
    if (folded) next.push(key);
    if (next.length) p.fold = next;
    else delete p.fold;
  });
}

/** Folds every heading of pane `i` in `keys`, or (an empty list) unfolds all: a Checks pane's Collapse all and Expand all. */
export function setFolds(i: number, keys: string[]): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p) return;
    if (keys.length) p.fold = [...new Set([...(p.fold ?? []), ...keys])];
    else delete p.fold;
  });
}

/** Changes what pane `i` shows for channel `name`'s widget (undefined values go back to automatic). */
/** Adds a check tile to Gauges pane `i` (once per check). */
export function addCheckTile(i: number, set: string, check: string): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p || p.checkTiles?.some((t) => t.set === set && t.check === check)) return;
    p.checkTiles = [...(p.checkTiles ?? []), { set, check }];
  });
}

/** Takes check tile `k` out of pane `i`. */
export function removeCheckTile(i: number, k: number): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p?.checkTiles) return;
    const rest = p.checkTiles.filter((_, n) => n !== k);
    if (rest.length) p.checkTiles = rest;
    else delete p.checkTiles;
  });
}

/** A Stats pane's span (kept with the layout). */
export function setStatsOver(i: number, over: StatOver): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p) return;
    if (over === 'view') delete p.over;
    else p.over = over;
  });
}

/** What channel `ch`'s tile in pane `i` shows: a statistic, or (null, or Value) its value again. */
export function setTileStat(i: number, ch: number, cfg: TileStat | null): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p) return;
    const all = { ...(p.tileStat ?? {}) };
    if (!cfg || cfg.show === 'value') delete all[ch];
    else all[ch] = { show: cfg.show, ...(cfg.over && cfg.over !== 'view' ? { over: cfg.over } : {}) };
    if (Object.keys(all).length) p.tileStat = all;
    else delete p.tileStat;
  });
}

/** A tile's statistic as shown, and its raw number (for a gauge), or null while it shows the value. */
export function tileStatOf(p: Pane, ch: number): null | { text: string; n: number | null; word: string; at: string | null; t: string | null } {
  const cfg = p.tileStat?.[ch];
  if (!cfg || cfg.show === 'value') return null;
  const word = SHOW_WORDS.find(([k]) => k === cfg.show)![1];
  if (cfg.show === 'atA' || cfg.show === 'atB' || cfg.show === 'delta') {
    const m = cfg.show === 'atA' ? stack.statsAt.A : cfg.show === 'atB' ? stack.statsAt.B : stack.statsAt.delta;
    return { text: m[ch] ?? '–', n: stack.statsAt.n[`${cfg.show}:${ch}`] ?? null, word, at: null, t: null };
  }
  const over = cfg.over ?? 'view';
  const r = stack.stats[over]?.rows[ch];
  const words = `${word} · ${OVER_WORDS.find(([k]) => k === over)![1].toLowerCase()}`;
  if (!r) return { text: '–', n: null, word: words, at: null, t: null };
  const at = cfg.show === 'min' ? r.minAt : cfg.show === 'max' ? r.maxAt : null;
  const t = cfg.show === 'min' ? r.minT : cfg.show === 'max' ? r.maxT : null;
  return { text: r[cfg.show], n: r.n[cfg.show] ?? null, word: words, at, t };
}

/** The Show and Over items of a tile's menu (Values and Gauges): what it shows, and over what span. */
export function tileStatItems(i: number, ch: number): ({ heading: string } | { label: string; checked: boolean; radio: true; disabled?: boolean; data: Record<string, string>; run: () => void })[] {
  const cfg = stack.panes[i]?.tileStat?.[ch] ?? { show: 'value' as StatShow };
  const over = cfg.over ?? 'view';
  const spanless = cfg.show === 'value' || cfg.show === 'atA' || cfg.show === 'atB' || cfg.show === 'delta';
  return [
    { heading: 'Show' },
    ...SHOW_WORDS.map(([k, word]) => ({ label: word, checked: cfg.show === k, radio: true as const, data: { tshow: k }, run: () => setTileStat(i, ch, { show: k, over }) })),
    { heading: 'Over' },
    ...OVER_WORDS.map(([k, word]) => ({ label: word, checked: !spanless && over === k, radio: true as const, disabled: spanless, data: { tover: k }, run: () => setTileStat(i, ch, { show: cfg.show, over: k }) })),
  ];
}

export function setWidget(i: number, name: string, patch: Partial<WidgetCfg>): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p) return;
    const cfg: Record<string, unknown> = { ...(p.widgets?.[name] ?? {}) };
    for (const [k, v] of Object.entries(patch)) if (v === undefined) delete cfg[k];
    else cfg[k] = v;
    const all = { ...(p.widgets ?? {}) };
    if (Object.keys(cfg).length) all[name] = cfg as WidgetCfg;
    else delete all[name];
    if (Object.keys(all).length) p.widgets = all;
    else delete p.widgets;
  });
}

/** Sets an XY pane's X channel, equal scale or local zoom (undefined: automatic). */
const isLon = (n: string) => /(^|_)(lon|lng|longitude)$/i.test(n);
const isLat = (n: string) => /(^|_)(lat|latitude)$/i.test(n);
/** An XY pane's X channel: the one picked, else longitude of a longitude/latitude pair, else the pane's first channel. */
export function xyAxisOf(i: number): number {
  const p = stack.panes[i];
  const chans = p?.channels ?? [];
  const name = (c: number) => ui.channels[c]?.name ?? '';
  if (p?.x != null && chans.includes(p.x)) return p.x;
  const lon = chans.find((c) => isLon(name(c)));
  return lon != null && chans.some((c) => isLat(name(c))) ? lon : (chans[0] ?? -1);
}
/** Whether an XY pane keeps both axes at one scale: as set, else on for a longitude/latitude pair. */
export function xyEqualOf(i: number): boolean {
  const p = stack.panes[i];
  const x = xyAxisOf(i);
  const name = (c: number) => ui.channels[c]?.name ?? '';
  return p?.xyEqual ?? (isLon(name(x)) && (p?.channels ?? []).some((c) => c !== x && isLat(name(c))));
}

/** Whether pane `i` marks events: its own choice, else the top bar's switch (the default for panes without one). */
export const paneEvents = (i: number): boolean => stack.panes[i]?.events ?? settings.eventsOn;

export function setXy(i: number, patch: Partial<Pick<Pane, 'x' | 'xyEqual' | 'xyView'>>): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p) return;
    for (const [k, v] of Object.entries(patch) as [keyof typeof patch, never][]) {
      if (v === undefined) delete p[k];
      else p[k] = v;
    }
  }, true);
}

/** Sets a pane's table widths or height (undefined: back to the default). */
export function setTable(i: number, patch: Partial<Pick<Pane, 'widths' | 'tableH' | 'sort' | 'filters' | 'tfilt' | 'hideCols' | 'sum'>>): void {
  // sort and filters follow their own lock; widths, height and columns are layout
  const viewOnly = Object.keys(patch).every((k) => k === 'sort' || k === 'filters' || k === 'tfilt');
  if (viewOnly && sortLocked()) {
    note('Table sort and filters are locked.', () => setSetting('lockSortFilter', true), 'Allow');
    return;
  }
  edit(() => {
    const p = stack.panes[i];
    if (!p) return;
    for (const [k, v] of Object.entries(patch) as [keyof typeof patch, never][]) {
      if (v === undefined || ((k === 'widths' || k === 'filters' || k === 'tfilt') && !Object.keys(v).length) || ((k === 'sort' || k === 'hideCols') && !(v as unknown[]).length)) delete p[k];
      else p[k] = v;
    }
  }, viewOnly);
}

const unitOf = (ch: number) => ui.channels[ch]?.unit ?? '';
/** Whether pane `i` shows a spectrogram: drawn on a plot with the charts' time axis, and frequencies up the side. */
export const isSpec = (i: number): boolean => stack.panes[i]?.mode === 'spectrogram';
/** The channel a Spectrogram pane shows: the one picked, else the pane's first. */
export function specChannelOf(i: number): number | undefined {
  const p = stack.panes[i];
  return p?.spec?.channel != null && p.channels.includes(p.spec.channel) ? p.spec.channel : p?.channels[0];
}
/** Changes how pane `i` shows its spectrogram (undefined: back to automatic). Looking, not layout: a locked view allows it. */
export function setSpec(i: number, patch: Partial<NonNullable<Pane['spec']>>): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p) return;
    const spec: NonNullable<Pane['spec']> = { ...p.spec, ...patch };
    for (const k of Object.keys(spec) as (keyof typeof spec)[]) if (spec[k] === undefined) delete spec[k];
    if (Object.keys(spec).length) p.spec = spec;
    else delete p.spec;
  }, true);
}
/** Whether pane `i` has a plot over time: a chart, or a spectrogram. */
export const hasChart = (i: number) => !['values', 'table', 'spectrum', 'checks', 'gauges', 'xy', 'stats'].includes(stack.panes[i]?.mode ?? 'chart');
/** Pane `i`'s units, an axis each: the first on the left, the second on the right (any more share the left). A spectrogram
 *  has one axis, in Hz. */
export const units = (i: number): string[] => isSpec(i) ? ['Hz'] : [...new Set((stack.panes[i]?.channels ?? []).map(unitOf))].slice(0, 2);
/** The axis channel `ch` is drawn against in pane `i`. */
export const axisKey = (i: number, ch: number): AxisKey => (units(i).indexOf(unitOf(ch)) === 1 ? 'u1' : 'u0');
export const axisOf = (i: number, key: AxisKey): AxisSettings => stack.panes[i]?.axis?.[key] ?? {};
/** The margin right of every plot: room for a right axis's labels when any chart has one (plots stay aligned). */
export const rightPad = () => (stack.panes.some((_, i) => hasChart(i) && units(i).length > 1) ? PAD.left : PAD.right);

/** Changes one of pane `i`'s axes (undefined fields go back to the default). */
export function setAxis(i: number, key: AxisKey, patch: AxisSettings): void {
  edit(() => {
    const p = stack.panes[i];
    if (!p) return;
    const ax: AxisSettings = { ...p.axis?.[key], ...patch };
    for (const k of Object.keys(ax) as (keyof AxisSettings)[]) if (ax[k] === undefined || ax[k] === '' || ax[k] === false) delete ax[k];
    const axis = { ...p.axis, [key]: ax };
    if (!Object.keys(ax).length) delete axis[key];
    if (Object.keys(axis).length) p.axis = axis;
    else delete p.axis;
  });
}

export function resetAxes(i: number): void {
  edit(() => {
    if (stack.panes[i]) delete stack.panes[i].axis;
  });
}

/** Adds or removes channel `ch` in the selected pane (a new one when there is none). */
export function toggleChannel(ch: number): void {
  edit(() => {
    if (!stack.panes.length) stack.panes.push({ channels: [] });
    const p = stack.panes[stack.sel];
    const k = p.channels.indexOf(ch);
    if (k >= 0) p.channels.splice(k, 1);
    else p.channels.push(ch);
  });
}

let noteTimer = 0;
/** A message under the top bar, with Undo (or another `action`) when given; it goes after 12 s. */
export function note(text: string, undo?: () => void, action = 'Undo'): void {
  ui.note = text;
  ui.undo = undo ?? null;
  ui.noteAction = action;
  ui.noteOk = false;
  clearTimeout(noteTimer);
  noteTimer = window.setTimeout(() => {
    if (ui.note === text) {
      ui.note = '';
      ui.undo = null;
    }
  }, 12_000);
}
