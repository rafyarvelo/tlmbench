// Workspaces: saved layouts (design: Files, workspaces and sharing). A layout names its channels instead of numbering
// them, so it applies to any recording that has them; yours are kept in the app's settings, never beside the data.
// The format is the one shared views use (`.tlmbench/views/*.tlmview.json`).

import type { AxisKey, AxisSettings, CheckTile, Pane, PaneMode, StatOver, TileStat, WidgetCfg } from './stack.svelte';
import { sumOf, type TableSum } from './tablesum';

/** A Spectrogram pane's choices (the stack's `SpecSettings`, with the channel by name). */
export interface WsSpec {
  /** The channel shown, by name; the pane's first when left out. */
  channel?: string;
  /** Samples in each window, a power of two from 64 to 16384; it follows the zoom when left out. */
  window?: number;
  /** How far the colours go below the strongest amplitude, in decibels: 20, 40, 80, 100 or 120; 60 when left out. */
  span?: number;
  /** The lowest and highest frequency shown, in Hz; all of them when left out. */
  hz?: [number, number];
}

export interface WsPane {
  /** The pane's channels by name, in order; a `·n` suffix names file n of a shared view of several files (`speed·2`). */
  channels: string[];
  /** The pane's own name, where it has one. */
  name?: string;
  /** Right of the pane before, in the same row (a new column). */
  beside?: boolean;
  /** Below the pane before, in the same column. */
  under?: boolean;
  /** The pane's view (`cv` is chart and values); left out for a chart. */
  view?: PaneMode;
  /** The value axes' settings: `u0` for the first unit (left), `u1` for the second (right). */
  axis?: Partial<Record<AxisKey, AxisSettings>>;
  /** Table column widths in px: `n` and `t` for the sample and time columns, `c:<channel name>` for a channel's. */
  widths?: Record<string, number>;
  /** The table's height in px under a chart (`both`), where dragged. */
  tableH?: number;
  /** The pane's height in px, where dragged (a chart's plot, or a Values, Stats, Checks, Gauges or XY pane). */
  h?: number;
  /** Its column's share of a row's width, where dragged (1 each by default). */
  grow?: number;
  /** Table sort keys in order, with columns named as `widths` does (the sample column can't sort). */
  sort?: { col: string; desc: boolean }[];
  /** Table filters by column, named as `widths` does: the text typed (`> 1.5`, `1..2`, `blank`, joined with `and` / `or`). */
  filters?: Record<string, string>;
  /** Where the table's filter looks: `scope` `"file"` for every row (else the rows in view); `apply` leaves the rows it
   *  filters out of this file's charts, statistics and values. */
  tfilt?: { scope?: 'file'; apply?: boolean };
  /** Channels (by name) whose columns the table leaves out. */
  hide?: string[];
  /** The summary under the table (none when left out). */
  sum?: TableSum;
  /** Gauges: widget choices by channel name. */
  widgets?: Record<string, WidgetCfg>;
  /** XY: the X channel by name (the pane's first channel when left out). */
  x?: string;
  /** XY: the axes keep equal scale (on for a longitude/latitude pair). */
  xyEqual?: boolean;
  /** XY: the local zoom as `[x0, x1, y0, y1]`. */
  xyView?: [number, number, number, number];
  /** Spectrogram: the channel shown and how, where that isn't automatic. */
  spec?: WsSpec;
  /** A Stats pane's span (D-ui-89). */
  over?: StatOver;
  /** Tiles that show a statistic, by channel name (D-ui-90). */
  tileStat?: Record<string, TileStat>;
  /** A Gauges pane's check tiles (D-ui-91), with an export's snapshot. */
  checkTiles?: CheckTile[];
  /** The automatic colour each channel had, by name: a palette slot 1 to 8. A channel left out gets one as it is plotted. */
  colors?: Record<string, number>;
}

/** The automatic colours pane `p`'s channels are drawn in, as a layout keeps them (palette slots 1 to 8, by channel). */
export const paneColors = (p: Pane, colors: Record<number, number>): Record<number, number> => Object.fromEntries(p.channels.flatMap((ch) => (colors[ch] != null ? [[ch, colors[ch] + 1]] : [])));

/** How a shared view's file lines up with the primary: the method and what it found (the knots are the map itself, so the
 * file opens exactly as it was left; the method says how to make it again). */
export interface SavedAlign {
  /** How it was lined up, as the Alignment section names it. */
  method: string;
  /** The offset found, in seconds. */
  seconds: number;
  /** The channel it was lined up on, where the method uses one. */
  channel?: string;
  /** The alignment plugin's name, where the method is one. */
  plugin?: string;
  /** What it was run with (JSON, as typed). */
  params?: string;
  /** Locked in the Alignment section: nothing realigns it. */
  locked: boolean;
  /** The map: `[file time, shared time]` pairs in nanoseconds, as text. */
  knots: [string, string][];
  /** Sync points as seconds from each file's first sample. */
  pairs: [number, number][];
}

export interface Workspace {
  /** The format's version. */
  schema: 1;
  /** The layout's name, as the Layouts menu shows it. */
  name: string;
  /** Who shared it (shared views only). */
  by?: string;
  /** A shared view's files, by path relative to its folder (slot 1 is the primary file). */
  files?: { path: string; slot: number; align?: SavedAlign }[];
  /** A shared view's time range: seconds from the primary file's first sample. */
  view?: [number, number];
  /** A shared layout's recipes: the ones its panes plot, so a person who lacks them can add them (D-cfg-07). */
  recipes?: { name: string; expr: string; unit?: string | null; category?: string | null; decimals?: number | null }[];
  /** The Events panel's filters in its tab: hidden categories and whether charts follow the chips. */
  events?: { hidden: string[]; follow: boolean };
  /** The panes, top to bottom; `beside` and `under` place a pane next to or below the one before. */
  panes: WsPane[];
}

/** The channel names a layout's panes use, without a file's `·n` slot suffix. */
export function namesUsed(ws: Workspace): Set<string> {
  const out = new Set<string>();
  const add = (n: string | undefined) => n && out.add(n.replace(/·\d+$/, ''));
  for (const p of ws.panes) {
    p.channels?.forEach(add);
    add(p.x);
    p.hide?.forEach(add);
    Object.keys(p.widgets ?? {}).forEach(add);
  }
  return out;
}

/** A shared view's file name for a layout name: `flight-review.tlmview.json`. */
export const viewFile = (name: string) => `${name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'view'}.tlmview.json`;

/** A layout of `panes` over a recording whose channels are `names`, with the automatic `colors` they are drawn in. */
export function toWorkspace(name: string, panes: Pane[], names: string[], colors: Record<number, number> = {}): Workspace {
  return {
    schema: 1,
    name,
    panes: panes.map((p) => {
      const w: WsPane = { channels: p.channels.map((ch) => names[ch]).filter((n) => n != null) };
      if (p.name) w.name = p.name;
      if (p.beside) w.beside = true;
      if (p.under) w.under = true;
      if (p.mode && p.mode !== 'chart') w.view = p.mode;
      if (p.axis) w.axis = JSON.parse(JSON.stringify(p.axis));
      if (p.widths) w.widths = Object.fromEntries(Object.entries(p.widths).map(([k, v]) => [k.startsWith('c') ? `c:${names[Number(k.slice(1))]}` : k, v]));
      if (p.tableH != null) w.tableH = p.tableH;
      if (p.h != null) w.h = p.h;
      if (p.grow != null) w.grow = p.grow;
      const colName = (c: string) => (c.startsWith('c') ? `c:${names[Number(c.slice(1))]}` : c);
      if (p.sort?.length) w.sort = p.sort.map((k) => ({ col: colName(k.col), desc: k.desc }));
      if (p.filters) w.filters = Object.fromEntries(Object.entries(p.filters).map(([k, v]) => [colName(k), v]));
      if (p.tfilt) w.tfilt = { ...p.tfilt };
      if (p.hideCols?.length) w.hide = p.hideCols.map((c) => names[c]).filter((n) => n != null);
      if (p.sum) w.sum = JSON.parse(JSON.stringify(p.sum));
      if (p.widgets) w.widgets = JSON.parse(JSON.stringify(p.widgets));
      if (p.x != null && names[p.x] != null) w.x = names[p.x];
      if (p.xyEqual != null) w.xyEqual = p.xyEqual;
      if (p.xyView) w.xyView = [...p.xyView];
      if (p.spec) {
        const { channel, ...rest } = JSON.parse(JSON.stringify(p.spec)) as NonNullable<Pane['spec']>;
        const spec = { ...rest, ...(channel != null && names[channel] != null ? { channel: names[channel] } : {}) };
        if (Object.keys(spec).length) w.spec = spec;
      }
      if (p.over) w.over = p.over;
      const ts = Object.entries(p.tileStat ?? {}).flatMap(([k, v]) => (names[Number(k)] != null ? [[names[Number(k)], { ...v }]] : []));
      if (ts.length) w.tileStat = Object.fromEntries(ts);
      if (p.checkTiles?.length) w.checkTiles = JSON.parse(JSON.stringify(p.checkTiles));
      const cs = Object.entries(paneColors(p, colors)).flatMap(([k, v]) => (names[Number(k)] != null ? [[names[Number(k)], v]] : []));
      if (cs.length) w.colors = Object.fromEntries(cs);
      return w;
    }),
  };
}

/** `ws` over a recording whose channels are `names`: its panes, and the channels it names that the recording lacks. */
export function fromWorkspace(ws: Workspace, names: string[]): { panes: Pane[]; missing: string[] } {
  const index = new Map(names.map((n, i) => [n, i]));
  const missing = new Set<string>();
  const panes = ws.panes.map((w) => {
    const channels: number[] = [];
    for (const n of w.channels ?? []) {
      const i = index.get(n);
      if (i == null) missing.add(n);
      else if (!channels.includes(i)) channels.push(i);
    }
    const p: Pane = { channels };
    if (typeof w.name === 'string' && w.name.trim()) p.name = w.name.trim().slice(0, 60);
    if (w.beside) p.beside = true;
    if (w.under) p.under = true;
    if (w.view && w.view !== 'chart') p.mode = w.view;
    if (w.axis) p.axis = JSON.parse(JSON.stringify(w.axis));
    if (w.widths) {
      const widths: Record<string, number> = {};
      for (const [k, v] of Object.entries(w.widths)) {
        const id = k.startsWith('c:') ? index.get(k.slice(2)) : null;
        if (!k.startsWith('c:')) widths[k] = v;
        else if (id != null) widths[`c${id}`] = v;
      }
      if (Object.keys(widths).length) p.widths = widths;
    }
    if (w.tableH != null) p.tableH = w.tableH;
    if (typeof w.h === 'number' && Number.isFinite(w.h)) p.h = Math.round(Math.max(60, Math.min(800, w.h)));
    if (w.grow != null && w.grow > 0) p.grow = w.grow;
    const colId = (c: string) => (c.startsWith('c:') ? (index.has(c.slice(2)) ? `c${index.get(c.slice(2))}` : null) : c);
    const sort = (w.sort ?? []).flatMap((k) => (colId(k.col) ? [{ col: colId(k.col)!, desc: !!k.desc }] : []));
    if (sort.length) p.sort = sort;
    const filters = Object.fromEntries(Object.entries(w.filters ?? {}).flatMap(([k, v]) => (colId(k) ? [[colId(k)!, v]] : [])));
    if (Object.keys(filters).length) p.filters = filters;
    if (w.tfilt) p.tfilt = { ...w.tfilt };
    const hide = (w.hide ?? []).flatMap((n) => (index.has(n) ? [index.get(n)!] : []));
    if (hide.length) p.hideCols = hide;
    const sum = sumOf(w.sum);
    if (sum) p.sum = sum;
    if (w.widgets) p.widgets = JSON.parse(JSON.stringify(w.widgets));
    if (w.x != null && index.has(w.x)) p.x = index.get(w.x);
    if (w.xyEqual != null) p.xyEqual = w.xyEqual;
    if (w.xyView) p.xyView = [...w.xyView];
    if (w.spec) {
      const { channel, ...rest } = JSON.parse(JSON.stringify(w.spec)) as NonNullable<WsPane['spec']>;
      const spec = { ...rest, ...(channel != null && index.has(channel) ? { channel: index.get(channel) } : {}) };
      if (Object.keys(spec).length) p.spec = spec;
    }
    if (w.over === 'file' || w.over === 'ab') p.over = w.over;
    const ts = Object.entries(w.tileStat ?? {}).flatMap(([n, v]) => (index.has(n) && v && typeof v.show === 'string' ? [[String(index.get(n)), { ...v }]] : []));
    if (ts.length) p.tileStat = Object.fromEntries(ts);
    const ck = (w.checkTiles ?? []).filter((t) => t && typeof t.set === 'string' && typeof t.check === 'string');
    if (ck.length) p.checkTiles = JSON.parse(JSON.stringify(ck));
    const cs = Object.entries(w.colors ?? {}).flatMap(([n, v]) => (index.has(n) && Number.isInteger(v) && v >= 1 && v <= 8 ? [[index.get(n)!, v]] : []));
    if (cs.length) p.colors = Object.fromEntries(cs);
    return p;
  });
  return { panes, missing: [...missing] };
}

/** Whether `ws` is a layout this app can open (a shared file may hold anything). */
export function isWorkspace(ws: unknown): ws is Workspace {
  const w = ws as Workspace;
  return !!w && typeof w.name === 'string' && Array.isArray(w.panes) && w.panes.every((p) => Array.isArray(p?.channels) && p.channels.every((c) => typeof c === 'string'));
}

/** The most files a layout needs: the highest `·n` on a channel it names (file 1, the primary, when none does). */
export function slotsUsed(ws: Workspace): number {
  let n = 1;
  const see = (name: string | undefined) => {
    const m = name ? /·(\d+)$/.exec(name) : null;
    if (m) n = Math.max(n, +m[1]);
  };
  for (const p of ws.panes) {
    p.channels?.forEach(see);
    see(p.x);
    p.hide?.forEach(see);
    Object.keys(p.widgets ?? {}).forEach(see);
  }
  return n;
}
