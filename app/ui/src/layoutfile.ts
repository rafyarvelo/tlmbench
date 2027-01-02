// A layout from a file somebody sent, or from a folder: read as untrusted text. Only the fields a layout has are taken, each
// checked for what it may hold; the rest of the file is left behind, so nothing downstream meets a value of the wrong kind.
// The tables below name every field of the types in workspaces.ts and stack.svelte.ts: a field added there and not here
// doesn't compile.

import type { AxisKey, AxisSettings, CheckTile, PaneMode, SpecSettings, StatOver, StatShow, TileStat, WidgetCfg } from './stack.svelte';
import { SPANS_DB, WINDOWS } from './spectrogram';
import { sumOf } from './tablesum';
import { type SavedAlign, slotsUsed, type Workspace, type WsPane } from './workspaces';

/** The files a layout is saved as. */
export const LAYOUT_FILE = /\.tlmview\.json$/i;
/** The largest file read as a layout: one of 800 panes is a tenth of this. */
export const MAX_LAYOUT_BYTES = 1 << 20;
const MAX_PANES = 2000;
/** The most files a layout may ask for (`speed·3`: three): the picker lists one line for each. */
const MAX_SLOTS = 64;
/** The most names and values a layout may hold in all, far past the widest recording: one with more is refused, never cut. */
const MAX_ENTRIES = 200_000;

/** What a field may hold: the value to keep, or undefined to leave it out. */
type Read<T> = (v: unknown) => T | undefined;
type Fields<T> = { [K in keyof Required<T>]: Read<NonNullable<T[K]>> };

const isObject = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const text =
  (max: number): Read<string> =>
  (v) =>
    typeof v === 'string' && v.length <= max ? v : undefined;
/** A channel's, a category's or a widget's name: it has to match one exactly, so it is kept as it is or not at all. */
const name = text(10_000);
/** A name shown to people: control characters and the ones that turn text around are dropped. */
const title =
  (max: number): Read<string> =>
  (v) =>
    typeof v === 'string' ? [...v.replace(/[\p{Cc}\u200e\u200f\u202a-\u202e\u2066-\u2069]/gu, '').trim()].slice(0, max).join('') || undefined : undefined;
const number: Read<number> = (v) => (typeof v === 'number' && Number.isFinite(v) && Math.abs(v) <= 1e300 ? v : undefined);
const within =
  (min: number, max: number): Read<number> =>
  (v) =>
    typeof v === 'number' && v >= min && v <= max ? v : undefined;
const flag: Read<boolean> = (v) => (typeof v === 'boolean' ? v : undefined);
const one =
  <T extends string>(...of: T[]): Read<T> =>
  (v) =>
    of.includes(v as T) ? (v as T) : undefined;
/** A list, with what doesn't read left out (its length is bounded by the whole layout's: see [`layoutOf`]). */
const list =
  <T>(read: Read<T>): Read<T[]> =>
  (v) =>
    Array.isArray(v) ? v.map(read).filter((x) => x !== undefined) : undefined;
/** Values by name, with what doesn't read left out. */
const byName =
  <T>(read: Read<T>): Read<Record<string, T>> =>
  (v) =>
    isObject(v)
      ? Object.fromEntries(
          Object.entries(v).flatMap(([k, x]) => {
            const got = k === '__proto__' || name(k) == null ? undefined : read(x);
            return got === undefined ? [] : [[k, got] as const];
          }),
        )
      : undefined;
/** The fields of `v` that `fields` knows and that hold what they may. */
function some<T>(v: unknown, fields: Fields<T>): Partial<T> {
  if (!isObject(v)) return {};
  const out: Partial<T> = {};
  for (const k of Object.keys(fields) as (keyof T & string)[]) {
    const got = Object.hasOwn(v, k) && v[k] != null ? fields[k](v[k]) : undefined;
    if (got !== undefined) out[k] = got;
  }
  return out;
}
/** An object with every field of `needs`; undefined without one. */
const all =
  <T>(fields: Fields<T>, ...needs: (keyof T)[]): Read<T> =>
  (v) => {
    const got = some(v, fields);
    return needs.every((k) => got[k] !== undefined) ? (got as T) : undefined;
  };

const axis: Fields<AxisSettings> = { range: one('robust', 'zero', 'fixed'), min: number, max: number, dec: (v) => (Number.isInteger(v) ? within(0, 15)(v) : undefined), label: text(200), log: flag };
const axes: Fields<Record<AxisKey, AxisSettings>> = { u0: all(axis), u1: all(axis) };
const widget: Fields<WidgetCfg> = { type: name, min: number, max: number, size: one('S', 'M', 'L', '2x2'), hold: flag, tol: number, trail: number, inputs: byName(name), params: byName(text(1000)) };
const over = one<StatOver>('file', 'view', 'ab');
const tileStat: Fields<TileStat> = { show: one<StatShow>('value', 'min', 'max', 'mean', 'std', 'count', 'missing', 'atA', 'atB', 'delta'), over };
// a tile's result as an export took it is an export's own: the live one is shown here
const checkTile: Fields<CheckTile> = { set: name, check: name, snap: () => undefined };

const spec: Fields<SpecSettings & { channel?: string }> = {
  channel: name,
  window: (v) => (WINDOWS.includes(v as number) ? (v as number) : undefined),
  span: (v) => (SPANS_DB.includes(v as number) ? (v as number) : undefined),
  hz: (v) => {
    const n = Array.isArray(v) && v.length === 2 ? v.map(number) : [];
    return n.length === 2 && n.every((x) => x != null && x >= 0) && n[1]! > n[0]! ? (n as [number, number]) : undefined;
  },
};

const pane: Fields<WsPane> = {
  channels: list(name),
  name: title(60),
  beside: flag,
  under: flag,
  view: one<PaneMode>('chart', 'table', 'both', 'values', 'spectrum', 'spectrogram', 'checks', 'gauges', 'xy', 'cv', 'stats'),
  axis: (v) => some(v, axes),
  widths: byName(within(1, 10_000)),
  tableH: within(1, 10_000),
  h: within(1, 10_000),
  grow: within(0.01, 100),
  sort: list(all<{ col: string; desc: boolean }>({ col: text(1002), desc: flag }, 'col')),
  filters: byName(text(1000)),
  tfilt: (v) => some<NonNullable<WsPane['tfilt']>>(v, { scope: one('file'), apply: flag }),
  hide: list(name),
  widgets: byName((v) => (isObject(v) ? some(v, widget) : undefined)),
  x: name,
  xyEqual: flag,
  xyView: (v) => {
    const n = Array.isArray(v) && v.length === 4 ? v.map(number) : [];
    return n.length === 4 && n.every((x) => x != null) && n[1]! > n[0]! && n[3]! > n[2]! ? (n as [number, number, number, number]) : undefined;
  },
  spec: (v) => {
    const s = some(v, spec);
    return Object.keys(s).length ? s : undefined;
  },
  over,
  tileStat: byName(all(tileStat, 'show')),
  checkTiles: list(all(checkTile, 'set', 'check')),
  colors: byName((v) => (Number.isInteger(v) ? within(1, 8)(v) : undefined)),
  sum: sumOf,
};

/** A time in whole nanoseconds, as text. */
const ns = (v: unknown): bigint | null => {
  const t = typeof v === 'string' && /^-?\d{1,19}$/.test(v) ? BigInt(v) : null;
  return t != null && BigInt.asIntN(64, t) === t ? t : null;
};
/** `[file time, shared time]` pairs, both going up (none: the file's own times): a map that doesn't is left out. */
const knots: Read<[string, string][]> = (v) => {
  if (!Array.isArray(v)) return undefined;
  const k = v.map((p) => (Array.isArray(p) && p.length === 2 ? p.map(ns) : [null]));
  if (k.some((p, i) => p.includes(null) || (i > 0 && !(p[0]! > k[i - 1][0]! && p[1]! > k[i - 1][1]!)))) return undefined;
  return v as [string, string][];
};
const align: Fields<SavedAlign> = {
  method: text(200),
  seconds: number,
  channel: name,
  plugin: name,
  params: text(10_000),
  locked: flag,
  knots,
  pairs: list((p) => (Array.isArray(p) && p.length === 2 && p.every((x) => number(x) != null) ? (p as [number, number]) : undefined)),
};
/** A file's path in its folder: never one that leaves it. */
const path: Read<string> = (v) => (typeof v === 'string' && v.length <= 4000 && v.split('/').every((p) => p && p !== '.' && p !== '..') && !/[\\\p{Cc}]/u.test(v) ? v : undefined);

const recipe: Fields<NonNullable<Workspace['recipes']>[number]> = { name: title(200), expr: text(10_000), unit: text(200), category: text(200), decimals: (v) => (Number.isInteger(v) ? within(0, 15)(v) : undefined) };
const layout: Fields<Workspace> = {
  schema: () => 1,
  name: title(60),
  by: title(200),
  files: list(all<NonNullable<Workspace['files']>[number]>({ path, slot: (v) => (Number.isInteger(v) ? within(1, MAX_SLOTS)(v) : undefined), align: all(align, 'method', 'seconds', 'knots') }, 'path', 'slot')),
  // seconds from the file's start: a span to show
  view: (v) => (Array.isArray(v) && v.length === 2 && v.every((x) => within(-1e9, 1e9)(x) != null) && v[1] > v[0] ? (v as [number, number]) : undefined),
  recipes: list(all(recipe, 'name', 'expr')),
  events: (v) => {
    const e = some<NonNullable<Workspace['events']>>(v, { hidden: list(name), follow: flag });
    return e.hidden || e.follow != null ? { hidden: e.hidden ?? [], follow: e.follow ?? true } : undefined;
  },
  panes: (v) => (Array.isArray(v) && v.length <= MAX_PANES && v.every((p) => isObject(p) && Array.isArray(p.channels) && p.channels.every((c) => typeof c === 'string')) ? v.map((p) => ({ channels: [], ...some(p, pane) })) : undefined),
};

/** Whether `v` holds more than `max` values in all, at any depth (looked at one by one: a file can nest as deep as it likes). */
function holdsMore(v: unknown, max: number): boolean {
  const next = [v];
  for (let n = 0; next.length; ) {
    const x = next.pop();
    if (typeof x !== 'object' || x === null) continue;
    const inside = Object.values(x);
    if ((n += inside.length) > max) return true;
    for (const y of inside) next.push(y);
  }
  return false;
}

/** `v` (a parsed file) as a layout, or an error that says what is wrong with it. */
export function layoutOf(v: unknown): Workspace {
  if (!isObject(v)) throw new Error("it isn't a layout");
  if (typeof v.schema === 'number' && v.schema > 1) throw new Error('it was made by a newer version of TelemetryBench');
  if (holdsMore(v, MAX_ENTRIES)) throw new Error(`it holds more than ${MAX_ENTRIES.toLocaleString('en-US')} names and values, more than a layout may`);
  if (Array.isArray(v.files) && v.files.length > MAX_SLOTS) throw new Error(`it asks for ${v.files.length} files, more than a tab holds`);
  const ws = some(v, layout);
  if (!ws.panes) throw new Error(Array.isArray(v.panes) && v.panes.length > MAX_PANES ? `it has more than ${MAX_PANES} panes` : "it isn't a layout");
  if (!ws.name) throw new Error('it has no name');
  const out = { ...ws, schema: 1 } as Workspace;
  for (const f of out.files ?? []) if (f.align) f.align = { ...f.align, locked: !!f.align.locked, pairs: f.align.pairs ?? [] };
  if (slotsUsed(out) > MAX_SLOTS) throw new Error(`it asks for ${slotsUsed(out)} files, more than a tab holds`);
  return out;
}

/** A layout file's text as a layout, or an error that says what is wrong with it. */
export function readLayout(t: string): Workspace {
  let v: unknown;
  try {
    v = JSON.parse(t);
  } catch {
    throw new Error("it isn't a layout file (.tlmview.json)");
  }
  return layoutOf(v);
}

/** What replacing your layout `name` asks: `unsaved` when a tab shows it with changes you haven't saved. */
export const replaceQuestion = (name: string, unsaved: boolean): string => `Replace your layout ${name}?${unsaved ? ' Its tab has changes you haven’t saved, and they go too.' : ''}`;

/** Reads layout files, each handed to `take` (false: it wasn't taken). Gives the last one taken, and what to say of the files
 *  that couldn't be read: one bad file doesn't stop the others. */
export async function readLayouts(files: { name: string; size: number; text(): Promise<string> }[], take: (ws: Workspace) => Promise<boolean>): Promise<{ last: Workspace | null; failed: string }> {
  let last: Workspace | null = null;
  const bad: string[] = [];
  for (const f of files) {
    try {
      if (f.size > MAX_LAYOUT_BYTES) throw new Error('it is too big to be a layout');
      const ws = readLayout(await f.text());
      if (await take(ws)) last = ws;
    } catch (e) {
      bad.push(`${f.name}: ${(e as Error)?.message ?? e}`);
    }
  }
  return { last, failed: bad.length ? `Couldn't open ${bad.join('; ')}.` : '' };
}
