// File stats: every file's statistics side by side (owner, Dec 12). A tab of its own in the strip, as the folder Report:
// a row per file of Explorer's folder (or of the tabs open, or of files picked), and the stat tiles' numbers of the
// channels picked across, over each whole file. The core opens a file by itself, three at a time, and closes it again;
// what was read is kept while the app is open, so another channel or number asks only for what is missing. A number far
// from the other files' is marked (the core's `stand_out`, which `tlmbench stats` marks files by too).

import { adjustList, dispOf } from './display.svelte';
import { pluginsState } from './plugins.svelte';
import { cfg } from './share.svelte';
import { invoke } from './busy.svelte';
import { setSetting, settings, type StatKey } from './settings.svelte';
import { decimalsOver, enoughDigits } from './stack.svelte';
import { value } from './axes';
import { ui, type FolderEntry } from './ui.svelte';

/** Which files a File stats tab lists: a folder's, sub-folders included; the ones open in tabs; or some picked. */
export type StatsFrom = 'folder' | 'tabs' | 'files';

/** What a File stats tab shows; kept with the session. */
export interface StatsSpec {
  from: StatsFrom;
  /** The folder. */
  path?: string;
  /** The files picked. */
  paths?: string[];
  /** The channels across, by name (null: not picked yet, a few are when the first file is read). */
  channels: string[] | null;
  stats: StatKey[];
  /** `file`, `start`, `length`, `odd`, or a channel's number (`colKey`). */
  sort: { by: string; desc: boolean };
}

/** The numbers a stat tile can show over a whole file, in the Stats pane's words. */
export const STAT_WORDS: [StatKey, string][] = [['min', 'Min'], ['max', 'Max'], ['mean', 'Mean'], ['std', 'Std'], ['count', 'Count'], ['missing', 'Missing']];
export const colKey = (channel: string, stat: StatKey): string => `${channel}\n${stat}`;

/** Two specs that list the same files are the same tab. */
export const statsKey = (s: StatsSpec): string => (s.from === 'folder' ? `folder:${s.path}` : s.from === 'tabs' ? 'tabs' : `files:${(s.paths ?? []).join('\n')}`);

export interface FileChannel {
  name: string;
  unit?: string;
  text?: boolean;
  derived?: boolean;
}
export interface Nums {
  unit?: string;
  count: number;
  min: number | null;
  minT: string | null;
  max: number | null;
  maxT: string | null;
  mean: number | null;
  std: number | null;
  missing: number;
}
/** One recording of a file (a file has one, or one per packet type). */
export interface Rec {
  part?: string;
  /** Its first sample (ns, decimal), and how long it runs (ns); a file with no time has neither. */
  first: string | null;
  duration: number | null;
  /** The channel its times come from. */
  time?: string;
  channels: FileChannel[];
  nums: Record<string, Nums>;
}
interface FileRow {
  /** What it was read with: adjustments, recipes, its size. A row read with others is read again. */
  stamp: string;
  error?: string;
  recs: Rec[];
}
/** A row of the table. */
export interface Row {
  key: string;
  path: string;
  name: string;
  /** Its folder under the one listed, when it isn't directly in it. */
  dir: string;
  error?: string;
  rec?: Rec;
  /** Being read, or waiting to be. */
  waiting?: boolean;
}

/** What the core answers (`Store::file_stats`). */
interface CoreRow {
  part?: string;
  t_first: string | null;
  timed: boolean;
  duration: number;
  time?: string;
  channels: FileChannel[];
  stats: { channel: string; unit?: string; count: number; min: number | null; min_t: string | null; max: number | null; max_t: string | null; mean: number | null; std: number | null; missing: number }[];
}

export const fileStats = $state({
  busy: false,
  done: 0,
  total: 0,
  /** Stopped before every file was read. */
  stopped: false,
  /** Moves on with each Stop: a read asked for before it doesn't start after it. */
  stops: 0,
  /** Moves on when rows were read: what the table shows is worked out again. */
  version: 0,
  /** Moves on when what was read may no longer be so (import settings, recipes, limits): the tab in front reads again. */
  stale: 0,
  /** How far each marked number is from the middle one, by row key and column (`length` or `colKey`), above it or below. */
  odd: {} as Record<string, Record<string, number>>,
});

/** What was read, by path. Not reactive: hundreds of files with thousands of channel names would be slow as state. */
const read = new Map<string, FileRow>();
/** Channel lists seen: a folder's files mostly have the same one, so it is kept once. */
const lists = new Map<string, FileChannel[]>();
/** Moves on when import settings or recipes change: files may read differently. */
let epoch = 0;

/** Import settings or recipes changed: every row is read again, at once when the tab is in front. */
export function fileStatsStale(): void {
  epoch++;
  fileStats.version++;
  fileStats.stale++;
}

/** The recipe library as it was last listed, and the value labels and limits that expressions can name; null at first. */
let library: string | null = null;
let env: string | null = null;

/** The recipe library was listed: another one than before means other derived channels, or others' numbers. */
export function fileStatsLibrary(recipes: unknown): void {
  const now = JSON.stringify(recipes);
  if (library !== null && now !== library) fileStatsStale();
  library = now;
}

/** The core was told the labels and limits that expressions name. Only derived channels read them, so only their numbers
 *  are dropped when they change. */
export function fileStatsEnv(what: unknown): void {
  const now = JSON.stringify(what);
  if (env !== null && now !== env) {
    for (const r of read.values()) for (const rec of r.recs) dropDerived(rec);
    fileStats.version++;
    fileStats.stale++;
  }
  env = now;
}

function dropDerived(rec: Rec): void {
  for (const c of rec.channels) if (c.derived) delete rec.nums[c.name];
}

/** The recordings in a listed folder, sub-folders included, in the tree's order (the folder Report runs on the same). */
export const recordingsIn = (es: FolderEntry[]): FolderEntry[] => es.flatMap((c) => (c.dir ? recordingsIn(c.children ?? []) : c.openable !== false && !c.needsDescriptor && !c.sniff ? [c] : []));
const folderAt = (d: FolderEntry | null, path?: string): FolderEntry | null => {
  if (!d || d.path === path) return d;
  for (const c of d.children) {
    const f = c.dir ? folderAt(c, path) : null;
    if (f?.path === path) return f;
  }
  return null;
};
const nameOf = (p: string): string => p.split(/[\\/]/).pop() ?? p;

/** The files a spec lists now; `open` are the ones in tabs. */
export function statsFiles(s: StatsSpec, open: string[]): string[] {
  if (s.from === 'tabs') return open;
  if (s.from === 'files') return s.paths ?? [];
  const d = folderAt(ui.folder, s.path);
  return d?.path === s.path ? recordingsIn(d!.children).map((c) => c.path) : [];
}

/** The tab's name: what it lists. */
export function statsName(s: StatsSpec): string {
  return `File stats · ${s.from === 'folder' ? nameOf(s.path ?? '') : s.from === 'tabs' ? 'open files' : `${s.paths?.length ?? 0} files`}`;
}

// ---------- reading ----------

/** Sizes as Explorer lists them, so a file written since it was read is read again. */
const sizes = (): Map<string, number> => new Map(ui.folder ? recordingsIn(ui.folder.children).map((c) => [c.path, c.bytes]) : []);
/** What every file is read with: channels' scales, and the plugins that decode (whether each is on, its settings and files,
 *  and the ones the folder shares). */
export const readWith = (): string =>
  JSON.stringify([adjustList(), pluginsState.list.filter((p) => p.kind !== 'estimator').map((p) => [p.path, p.version, p.status.state, p.choice, cfg.pluginSettings[p.name]])]);
const stampOf = (path: string, size: Map<string, number>, adjust: string): string =>
  JSON.stringify([epoch, size.get(path) ?? null, adjust, settings.fileRecipes[path] ?? [], settings.fileRecipesOff[path] ?? []]);

/** The channels of `want` this file still has to be read for; null when it hasn't been read (or not as it is now). */
function lacking(path: string, want: string[], stamp: string): string[] | null {
  const r = read.get(path);
  if (!r || r.stamp !== stamp) return null;
  if (r.error) return [];
  return want.filter((n) => r.recs.some((x) => !(n in x.nums) && x.channels.some((c) => c.name === n)));
}

let run = 0;
/** Tokens the core knows a read by, clear of the tables' own (they share its list of what can be stopped). */
let nextToken = 0x40000000 + Math.floor(Math.random() * 0x20000000);
const reading = new Set<number>();
/** Asked for while a run was going: looked at again when it ends. */
let again: null | (() => void) = null;

/** Reads what the table lacks: files not read yet (every one with `all`), and channels picked since. `pick` is asked for
 *  the channels each time, as they may change while it runs. Resolves when nothing is left, or it was stopped. */
export async function readFileStats(files: () => string[], spec: StatsSpec, all = false): Promise<void> {
  if (fileStats.busy) {
    again = () => void readFileStats(files, spec);
    return;
  }
  const adjust = adjustList();
  const adjusted = readWith();
  const size = sizes();
  if (all) for (const p of files()) read.delete(p);
  const lacks = (): (readonly [string, string[] | null])[] =>
    files().map((p) => [p, lacking(p, spec.channels ?? [], stampOf(p, size, adjusted))] as const).filter(([, l]) => l === null || l.length > 0);
  if (spec.channels && !lacks().length) return;
  const id = ++run;
  Object.assign(fileStats, { busy: true, stopped: false, done: 0, total: 0, odd: {} });
  const one = async (path: string, channels: string[]): Promise<void> => {
    const [stamp, env0] = [stampOf(path, size, adjusted), env];
    const token = nextToken++;
    reading.add(token);
    try {
      const got = await invoke<CoreRow[] | null>('file_stats', { path, channels, recipes: settings.fileRecipes[path] ?? [], exclude: settings.fileRecipesOff[path] ?? [], adjust, token });
      if (id === run && got) {
        keep(path, stamp, got);
        // the limits changed while it was read: its derived channels are asked for again
        if (env0 !== env) read.get(path)?.recs.forEach(dropDerived);
      }
    } catch (e) {
      if (id === run) read.set(path, { stamp, error: String(e), recs: [] });
    } finally {
      reading.delete(token);
    }
  };
  // no channels picked yet: the first file that reads says which there are, the folder's own before a sub-folder's
  if (!spec.channels) {
    const depth = (p: string) => p.split(/[\\/]/).length;
    for (const p of [...files()].sort((a, b) => depth(a) - depth(b))) {
      if (lacking(p, [], stampOf(p, size, adjusted)) === null) await one(p, []);
      if (id !== run) return;
      const r = read.get(p)?.recs[0];
      if (!r) continue;
      spec.channels = r.channels.filter((c) => !c.text && !c.derived && c.name !== r.time).slice(0, 3).map((c) => c.name);
      break;
    }
  }
  const want = [...(spec.channels ?? [])];
  const todo = lacks();
  fileStats.total = todo.length;
  let next = 0;
  const work = async () => {
    for (let i = next++; i < todo.length && id === run; i = next++) {
      const [path, l] = todo[i];
      await one(path, l ?? want);
      if (id !== run) return;
      fileStats.done++;
      showSoon();
    }
  };
  await Promise.all([work(), work(), work()]);
  if (id !== run) return;
  fileStats.busy = false;
  fileStats.version++;
  const more = again;
  again = null;
  more?.();
}

/** Stop: no file is started after it, the ones being read are given up, and the rows read so far stay. */
export function stopFileStats(): void {
  if (!fileStats.busy) return;
  run++;
  again = null;
  for (const token of reading) void invoke('file_stats_stop', { token }).catch(() => {});
  Object.assign(fileStats, { busy: false, stopped: true, stops: fileStats.stops + 1 });
  fileStats.version++;
}

function keep(path: string, stamp: string, got: CoreRow[]): void {
  const was = read.get(path);
  const recs = got.map((g, k): Rec => {
    const id = JSON.stringify(g.channels);
    let channels = lists.get(id);
    if (!channels) lists.set(id, (channels = g.channels));
    const before = was?.stamp === stamp ? was.recs[k]?.nums : undefined;
    const nums = Object.fromEntries(g.stats.map((s): [string, Nums] => [s.channel, { unit: s.unit, count: s.count, min: s.min, minT: s.min_t, max: s.max, maxT: s.max_t, mean: s.mean, std: s.std, missing: s.missing }]));
    return { part: g.part, first: g.timed ? g.t_first : null, duration: g.timed ? g.duration : null, time: g.time, channels, nums: { ...before, ...nums } };
  });
  read.set(path, { stamp, recs });
}

/** Rows that came in show a few times a second, not one by one. */
let showing = 0;
function showSoon(): void {
  showing ||= window.setTimeout(() => ((showing = 0), fileStats.version++), 150);
}

// ---------- the table ----------

/** The rows of `files`, in their order. */
export function rowsOf(files: string[], root: string | undefined): Row[] {
  const adjusted = readWith();
  const size = sizes();
  return files.flatMap((path): Row[] => {
    const r = read.get(path);
    const name = nameOf(path);
    const under = root && path.startsWith(root) ? path.slice(root.length).replace(/^[\\/]+/, '') : name;
    const dir = under.slice(0, under.length - name.length).replace(/[\\/]$/, '');
    if (!r || r.stamp !== stampOf(path, size, adjusted)) return [{ key: path, path, name, dir, waiting: true }];
    if (r.error) return [{ key: path, path, name, dir, error: r.error }];
    return r.recs.map((rec) => ({ key: `${path}\n${rec.part ?? ''}`, path, name: rec.part ? `${name} · ${rec.part}` : name, dir, rec }));
  });
}

/** A channel across the table: its unit in most files, and how its numbers read. */
export interface Column {
  channel: string;
  /** The unit most files give it. */
  unit: string;
  /** The unit shown: the one set for the channel, else `unit`. */
  shown: string;
  decimals: number | null;
}

export function columnsOf(rows: Row[], channels: string[]): Column[] {
  return channels.map((channel) => {
    const units = new Map<string, number>();
    let [lo, hi] = [Infinity, -Infinity];
    for (const r of rows) {
      const n = r.rec?.nums[channel];
      if (!n) continue;
      if (n.unit) units.set(n.unit, (units.get(n.unit) ?? 0) + 1);
      if (n.min != null) lo = Math.min(lo, n.min);
      if (n.max != null) hi = Math.max(hi, n.max);
    }
    const unit = [...units].sort((a, b) => b[1] - a[1])[0]?.[0] ?? '';
    const d = dispOf(channel);
    return { channel, unit, shown: d.unit ?? unit, decimals: d.dec ?? decimalsOver(lo, hi) };
  });
}

/** Another unit than most files give the channel: its numbers aren't compared with theirs. One with none is taken as
 *  the same. */
export const otherUnit = (n: Nums | undefined, c: Column): string | null => (n?.unit && c.unit && n.unit !== c.unit ? n.unit : null);

export const statText = (n: Nums, stat: StatKey, c: Column): string => {
  const v = n[stat];
  if (stat === 'count' || stat === 'missing') return (v as number).toLocaleString('en-US');
  if (v == null) return '–';
  return enoughDigits(c.decimals == null ? value(v) : v.toFixed(c.decimals), v);
};

let marking = 0;
/** Asks the core which numbers stand out: each file's length, and each channel's numbers over the files with its unit. */
export async function markOdd(rows: Row[], columns: Column[], stats: StatKey[]): Promise<void> {
  const [at, mine] = [fileStats.version, ++marking];
  const keys = ['length', ...columns.flatMap((c) => stats.map((s) => colKey(c.channel, s)))];
  const values = [
    rows.map((r) => r.rec?.duration ?? null),
    ...columns.flatMap((c) =>
      stats.map((s) =>
        rows.map((r) => {
          const n = r.rec?.nums[c.channel];
          return !n || otherUnit(n, c) ? null : n[s];
        }),
      ),
    ),
  ];
  const got = await invoke<number[][]>('stand_out', { columns: values }).catch(() => [] as number[][]);
  // rows read, or other columns picked, since: those have their own marks coming
  if (at !== fileStats.version || mine !== marking || fileStats.busy) return;
  const odd: Record<string, Record<string, number>> = {};
  got.forEach((col, k) => col.forEach((s, i) => s && ((odd[rows[i].key] ??= {})[keys[k]] = s)));
  fileStats.odd = odd;
}

/** How a column is called in words: `temp max`, `length`. */
export const colWords = (key: string): string => (key === 'length' ? 'length' : `${key.split('\n')[0]} ${key.split('\n')[1]}`);

/** What a row is sorted by; null (nothing there) goes last whichever way it sorts. */
export function sortValue(r: Row, by: string): number | bigint | string | null {
  if (by === 'file') return `${r.dir}/${r.name}`.toLowerCase();
  if (by === 'odd') {
    const o = Object.values(fileStats.odd[r.key] ?? {}).map(Math.abs);
    // the most marked first, then the farthest off
    return o.length ? o.length + Math.min(0.999, Math.max(...o) / 1e6) : null;
  }
  if (by === 'start') return r.rec?.first == null ? null : BigInt(r.rec.first);
  if (by === 'length') return r.rec?.duration ?? null;
  const [ch, stat] = by.split('\n');
  return r.rec?.nums[ch]?.[stat as StatKey] ?? null;
}

export function sorted(rows: Row[], sort: StatsSpec['sort']): Row[] {
  const v = new Map(rows.map((r, i) => [r, { v: sortValue(r, sort.by), i }]));
  return [...rows].sort((a, b) => {
    const [x, y] = [v.get(a)!, v.get(b)!];
    if (x.v === null || y.v === null) return x.v === y.v ? x.i - y.i : x.v === null ? 1 : -1;
    const c = typeof x.v === 'string' || typeof y.v === 'string' ? String(x.v).localeCompare(String(y.v), undefined, { numeric: true }) : x.v < y.v ? -1 : x.v > y.v ? 1 : 0;
    return (sort.desc ? -c : c) || x.i - y.i;
  });
}

/** Every channel the files have, with how many have it, in the order met. Text channels are left out: their numbers
 *  stand for texts, which differ from file to file. */
export function channelsIn(rows: Row[]): { name: string; unit: string; files: number; derived: boolean }[] {
  const out = new Map<string, { name: string; unit: string; files: number; derived: boolean }>();
  for (const r of rows)
    for (const c of r.rec?.channels ?? []) {
      if (c.text) continue;
      const had = out.get(c.name);
      if (!had) out.set(c.name, { name: c.name, unit: c.unit ?? '', files: 1, derived: !!c.derived });
      else had.files++, (had.unit ||= c.unit ?? '');
    }
  return [...out.values()];
}

/** A date and time as the app writes a recording's (UTC), or '' for times counted from the file's start. */
export function startText(first: string | null | undefined): string {
  if (first == null) return '';
  const d = new Date(Number(BigInt(first) / 1000000n));
  return d.getUTCFullYear() >= 2000 ? d.toISOString().slice(0, 19).replace('T', ' ') : '';
}

/** The table as shown, as CSV: every digit, a row per file. */
export function statsCsv(rows: Row[], columns: Column[], stats: StatKey[]): string {
  const q = (x: string) => (/[",\n]/.test(x) ? `"${x.replace(/"/g, '""')}"` : x);
  const head = ['file', 'start', 'length_s', ...columns.flatMap((c) => stats.map((s) => `${c.channel} ${s}${c.unit && s !== 'count' && s !== 'missing' ? ` [${c.unit}]` : ''}`)), 'stands_out', 'other_units', 'error'];
  const lines = rows.map((r) => {
    if (!r.rec) return [r.path, ...head.slice(2).map(() => ''), r.error ?? 'not read'];
    const others = columns.map((c) => [c.channel, otherUnit(r.rec!.nums[c.channel], c)]).filter(([, u]) => u);
    return [
      r.rec.part ? `${r.path} · ${r.rec.part}` : r.path,
      startText(r.rec.first),
      r.rec.duration == null ? '' : String(r.rec.duration / 1e9),
      ...columns.flatMap((c) => stats.map((s) => String(r.rec!.nums[c.channel]?.[s] ?? ''))),
      Object.keys(fileStats.odd[r.key] ?? {}).map(colWords).join('; '),
      others.map(([c, u]) => `${c} in ${u}`).join('; '),
      '',
    ];
  });
  return [head, ...lines].map((l) => l.map(q).join(',')).join('\n') + '\n';
}

/** The numbers a new File stats tab starts with: the last ones picked. */
export function pickStats(spec: StatsSpec, stats: StatKey[]): void {
  spec.stats = STAT_WORDS.map(([k]) => k).filter((k) => stats.includes(k));
  setSetting('fileStatsShow', [...spec.stats]);
}
