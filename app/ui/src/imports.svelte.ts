// The import dialog's state (CSV files, and HDF5 and MAT files, whose arrays are its columns): what the core found in each file (`import_inspect`), the choices made about its
// time, rate and columns, and the profile those choices make (`profile_save`). The profile is applied by the core
// when the file is decoded; the UI never reads the file's rows itself.

/** One column as the core reads the header (tlmbench_decode::csv::InspectedColumn). */
import type { StarterPanes } from './settings.svelte';

export interface InspectedColumn {
  source: string;
  name: string;
  unit: string | null;
  kind: 'number' | 'text' | 'time';
  /** A text column: its different texts in the rows read (over 256: it is left out; D-ingest-12). */
  texts?: number;
  /** An array's length (HDF5 and MAT files): one of another length than the time's is left out. */
  len?: number;
}

export interface Inspection {
  header_key: string;
  delimiter: string;
  columns: InspectedColumn[];
  time: number | null;
  time_unit: string | null;
  preview: string[][];
  rows: number;
  rows_exact: boolean;
  rate_hz: number | null;
  /** A file of arrays, not a CSV (the import step for HDF5 and MAT: owner, Dec 6). */
  format?: 'HDF5' | 'MAT';
}

/** An import profile as the core takes it (tlmbench_decode::profile::ImportProfile). */
export interface Profile {
  time: { type: 'auto' } | { type: 'none' } | { type: 'column'; name: string; unit: string | null };
  rate: { type: 'as_recorded' } | { type: 'samples' } | { type: 'resample'; hz: number } | { type: 'assume'; hz: number };
  columns: { source: string; name?: string | null; unit?: string | null; kind?: 'number' | 'text' | 'skip' | null; category?: string | null }[];
  /** What the profile adds around the file, none of it a decode choice: check sets and recipes by name, a starter
   *  layout, and the channel prefix rule (tlmbench_decode::profile::PrefixRule). */
  /** The profile's own name in the Recipes manager (S5.1-12). */
  name?: string | null;
  check_sets?: string[];
  recipes?: string[];
  layout?: string | null;
  /** Columns whose changes are events from the file (D-ui-12), by their header names. */
  event_columns?: string[];
  /** The panes its files open with: a starter (D-ui-57); none: Settings' "Files opened for the first time". */
  panes?: StarterPanes | null;
  prefix?: PrefixRule | null;
  /** The time column is only the timeline, not also a channel (it is one by default; owner, Dec 3). */
  time_only?: boolean;
}

export type PrefixRule = { type: 'file_name' } | { type: 'separator' } | { type: 'pattern'; pattern: string } | { type: 'custom'; text: string };

/** The profile each open file was read with, by path (what it carries besides the decode: D-check-01, D-derive-01,
 *  D-share-01, S5.1-10). */
export const profileOf = $state({} as Record<string, Profile>);

/** A file's channel prefix by a profile's rule: the file's name without its extension, cut or matched as the rule says. */
export function prefixFor(rule: PrefixRule | null | undefined, path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  const stem = name.replace(/\.[^.]*$/, '') || name;
  switch (rule?.type) {
    case 'separator': {
      const i = stem.search(/[_\-. ]/);
      return i > 0 ? stem.slice(0, i) : stem;
    }
    case 'pattern': {
      try {
        const m = new RegExp(rule.pattern).exec(stem);
        return (m && (m[1] ?? m[0])) || stem;
      } catch {
        return stem;
      }
    }
    case 'custom':
      return rule.text || stem;
    default:
      return stem;
  }
}

export interface Found {
  exact: Profile | null;
  near: [number, { header: string[]; profile: Profile }] | null;
}

export interface Inspected {
  path: string;
  inspection: Inspection | null;
  error: string | null;
  found: Found;
}

export type RateMode = 'recorded' | 'fixed' | 'assume' | 'samples';
export type Kind = 'number' | 'text' | 'skip';
export type Where = 'tabs' | 'shared' | 'current' | 'none';

export interface Col {
  source: string;
  name: string;
  unit: string;
  kind: Kind;
  category: string;
  /** Its changes are events from the file: one event at each change of its value (D-ui-12). */
  events: boolean;
  /** A text column's different texts in the rows read. */
  texts?: number;
  /** An array's length (HDF5 and MAT files). */
  len?: number;
  /** What the core detected: the name, unit and kind the choices are measured against. */
  det: { name: string; unit: string; kind: Kind };
}

export interface Job {
  paths: string[];
  insp: Inspection;
  timeCol: string | null;
  unit: string;
  rateMode: RateMode;
  /** The rate chosen for Resample and Assume, in hertz. */
  rate: number;
  /** The unit the rate is shown in (a view choice; the profile keeps hertz). */
  rateUnit: string;
  cols: Col[];
  q: string;
  /** A saved profile for a header that nearly matches (offered, never applied unasked). */
  near: Found['near'];
  /** The name of what was applied from a similar file. */
  applied: string | null;
  /** What the profile adds for these files: check sets, recipes, a starter layout, a channel prefix rule. */
  checkSets: string[];
  recipes: string[];
  layout: string;
  /** How its files open ('' follows Settings' choice for a file opened for the first time). */
  panes: '' | StarterPanes;
  prefix: PrefixRule | null;
  /** The time column is also a channel ("Also keep it as a channel"; on by default). */
  timeChannel: boolean;
}

export const RATE_UNITS: [string, number][] = [
  ['kHz', 1e3],
  ['Hz', 1],
  ['per minute', 1 / 60],
  ['per hour', 1 / 3600],
];
export const rateUnitFor = (hz: number): string => (hz >= 1000 ? 'kHz' : hz >= 1 ? 'Hz' : hz >= 1 / 60 ? 'per minute' : 'per hour');
export const rateFactor = (unit: string): number => RATE_UNITS.find(([u]) => u === unit)?.[1] ?? 1;
export const fmtRate = (hz: number): string => {
  const u = rateUnitFor(hz);
  return `${+(hz / rateFactor(u)).toPrecision(4)} ${u === 'per minute' || u === 'per hour' ? u.replace('per ', '/') : u}`;
};

/** A rate as people say it: `1 kHz`, `100 Hz`, `daily · median interval 1 d`, `median interval 2.5 s`. */
export const rateWords = (hz: number): string => {
  if (!(hz > 0)) return '';
  if (hz >= 1000) return `${+(hz / 1000).toPrecision(4)} kHz`;
  if (hz >= 1) return `${+hz.toPrecision(4)} Hz`;
  const p = 1 / hz;
  const [n, unit, word] = p >= 86400 * 0.98 ? [p / 86400, 'd', 'daily'] : p >= 3600 * 0.98 ? [p / 3600, 'h', 'hourly'] : p >= 60 * 0.98 ? [p / 60, 'min', 'every minute'] : [p, 's', ''];
  const every = `median interval ${+n.toPrecision(3)} ${unit}`;
  return word && Math.abs(n - 1) < 0.02 ? `${word} · ${every}` : every;
};

export const TIME_UNITS: [string, string][] = [
  ['s', 'seconds'],
  ['ms', 'milliseconds'],
  ['us', 'microseconds'],
  ['ns', 'nanoseconds'],
  ['iso', 'date and time text'],
];

export const imp = $state({
  open: false,
  jobs: [] as Job[],
  sel: 0,
  where: 'tabs' as Where,
  /** Files left out: what they are not. */
  bad: [] as { path: string; why: string }[],
  busy: false,
  error: '',
});

const toKind = (k: InspectedColumn['kind']): Kind => (k === 'number' ? 'number' : 'text');

/** A job for the files that share one header: its choices start from what the core detected. */
export function makeJob(paths: string[], insp: Inspection, near: Found['near']): Job {
  const t = insp.time == null ? null : insp.columns[insp.time].source;
  const cols = insp.columns.map((c) => {
    const kind = toKind(c.kind);
    return { source: c.source, name: c.name, unit: c.unit ?? '', kind, category: '', events: false, texts: c.texts, len: c.len, det: { name: c.name, unit: c.unit ?? '', kind } };
  });
  return {
    paths,
    insp,
    timeCol: t,
    unit: insp.time_unit ?? 's',
    rateMode: t == null ? 'samples' : 'recorded',
    rate: insp.rate_hz ?? 10,
    rateUnit: rateUnitFor(insp.rate_hz ?? 10),
    cols,
    q: '',
    near,
    applied: null,
    checkSets: [],
    recipes: [],
    layout: '',
    panes: '',
    prefix: null,
    timeChannel: true,
  };
}

/** The length of the arrays a file of arrays opens with: the time array's, else the most common (the core's rule);
 *  arrays of another length are left out. A CSV: null. */
export function groupLen(job: Job): number | null {
  if (!job.insp.format) return null;
  const t = job.cols.find((c) => c.source === job.timeCol);
  return t?.len ?? job.insp.rows;
}

/** The profile a job's choices make. */
export function toProfile(job: Job): Profile {
  const time: Profile['time'] = job.timeCol == null ? { type: 'none' } : { type: 'column', name: job.timeCol, unit: job.unit };
  const rate: Profile['rate'] =
    job.rateMode === 'fixed' ? { type: 'resample', hz: job.rate } : job.rateMode === 'assume' ? { type: 'assume', hz: job.rate } : job.rateMode === 'samples' ? { type: 'samples' } : { type: 'as_recorded' };
  const columns: Profile['columns'] = [];
  for (const c of job.cols) {
    if (c.source === job.timeCol) continue;
    const ch: Profile['columns'][number] = { source: c.source };
    if (c.name.trim() && c.name.trim() !== c.det.name) ch.name = c.name.trim();
    if (c.unit.trim() !== c.det.unit) ch.unit = c.unit.trim();
    if (c.kind !== c.det.kind) ch.kind = c.kind;
    if (c.category.trim()) ch.category = c.category.trim();
    if (Object.keys(ch).length > 1) columns.push(ch);
  }
  const out: Profile = { time, rate, columns };
  if (job.checkSets.length) out.check_sets = [...job.checkSets];
  if (job.recipes.length) out.recipes = [...job.recipes];
  if (job.layout) out.layout = job.layout;
  if (job.panes) out.panes = job.panes;
  const ev = job.cols.filter((c) => c.events && c.kind !== 'skip' && c.source !== job.timeCol).map((c) => c.source);
  if (ev.length) out.event_columns = ev;
  if (job.prefix && job.prefix.type !== 'file_name') out.prefix = job.prefix;
  if (!job.timeChannel && job.timeCol != null) out.time_only = true;
  return out;
}

/** Takes a saved profile's choices for the columns this header has (a similar file's: the rest stay as detected). */
export function applyProfile(job: Job, p: Profile, label: string): void {
  const has = new Set(job.cols.map((c) => c.source));
  if (p.time.type === 'none') job.timeCol = null;
  else if (p.time.type === 'column' && has.has(p.time.name)) {
    job.timeCol = p.time.name;
    job.unit = p.time.unit ?? job.unit;
  }
  job.rateMode = p.rate.type === 'as_recorded' ? 'recorded' : p.rate.type === 'resample' ? 'fixed' : p.rate.type;
  if ('hz' in p.rate) {
    job.rate = p.rate.hz;
    job.rateUnit = rateUnitFor(p.rate.hz);
  }
  if (job.timeCol == null && job.rateMode === 'recorded') job.rateMode = 'samples';
  for (const ch of p.columns) {
    const c = job.cols.find((x) => x.source === ch.source);
    if (!c) continue;
    if (ch.name) c.name = ch.name;
    if (ch.unit != null) c.unit = ch.unit;
    if (ch.kind) c.kind = ch.kind;
    if (ch.category) c.category = ch.category;
  }
  job.timeChannel = !p.time_only;
  job.checkSets = [...(p.check_sets ?? [])];
  job.recipes = [...(p.recipes ?? [])];
  job.layout = p.layout ?? '';
  job.panes = p.panes ?? '';
  for (const c of job.cols) c.events = (p.event_columns ?? []).includes(c.source);
  job.prefix = p.prefix ?? null;
  job.applied = label;
}

/** Why a job can't open yet, or ''. */
export function problem(job: Job): string {
  if (job.timeCol == null && job.rateMode === 'recorded') return 'needs a time column';
  if ((job.rateMode === 'fixed' || job.rateMode === 'assume') && !(job.rate > 0)) return 'needs a rate above zero';
  if (job.rateMode === 'fixed' && job.timeCol == null) return 'needs a time column';
  return '';
}
