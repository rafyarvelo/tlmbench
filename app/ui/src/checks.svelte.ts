// Rules & checks: the sets the core keeps, which of them run on the open file, and what they found. A check says what
// should hold ("expect X when S") and gets a verdict; a rule marks events where its condition holds. The core runs
// them and caches the results by the file's contents and the set's version; here is what the panel, the badges, the
// chips and the events read. Results are kept by file path, so a tab that isn't in front keeps its badge.

import { profileOf } from './imports.svelte';
import { settings } from './settings.svelte';

export type Verdict = 'fail' | 'warn' | 'err' | 'cant' | 'pass' | 'na' | 'mark' | 'off';

/** One row of a set, as the core keeps it (`check` is the core's name for the rows). */
export interface Check {
  name: string;
  kind: 'check' | 'rule';
  group: string;
  expect: string;
  when?: string;
  severity: 'fail' | 'warn';
  category?: string;
  grace: number;
  settle: number;
  /** "fail": a missing value counts as breaking the check (else missing values are no data; D-check-02). */
  missing?: 'fail';
  enabled: boolean;
  /** A rule marks only the first stretch where its condition holds. */
  first_only?: boolean;
}

export interface CheckSet {
  schema: number;
  name: string;
  runs_on_any_file: boolean;
  /** Only the files whose name matches one of these patterns (`flight-*.csv`; with a `/`, the end of the path). */
  files?: string[];
  info_groups: string[];
  /** Light's raw windows around this set's violations and events, as `--detail` says them (`3x,30s,10min`, `30s`, `0`): the default an HTML export uses when the dialog's fields are untouched (D-cli-06). */
  detail?: string;
  check: Check[];
}

export interface Span {
  start: string;
  end: string;
}

export interface Outcome {
  name: string;
  verdict: Verdict;
  count: number;
  secs: number;
  runs: Span[];
  worst?: number;
  worst_t?: string;
  /** A failed summary check: where its number comes from (a max's sample, a longest gap, a first time; owner, Dec 17). */
  at?: Span;
  value?: number;
  function?: string;
  limit?: number;
  scope_secs?: number;
  message?: string;
  channels: string[];
}

export interface GroupRoll {
  name: string;
  verdict: Verdict;
  events: number;
  info: boolean;
  total: number;
  failed: number;
  warned: number;
  passed: number;
}

export interface Rollup {
  groups: GroupRoll[];
  verdict: Verdict;
  failed: number;
  warned: number;
  events: number;
  applies: boolean;
}

export interface SetResult {
  set: string;
  outcomes: Outcome[];
  rollup: Rollup;
}

export const RANK: Record<Verdict, number> = { fail: 5, warn: 4, err: 3, cant: 2, pass: 1, na: 0, mark: 0, off: 0 };
export const WORD: Record<Verdict, string> = { fail: 'Fail', warn: 'Warn', err: 'Error', cant: "Can't run", pass: 'Pass', na: 'Not applicable', mark: 'Marks events', off: 'Off' };
/** What each row kind does, in one plain line (the editor and the empty states; sheet E1). */
export const KIND_HELP = {
  check: 'A check passes or fails. Expect says what should hold, for example battery_v > 21; failures are counted and listed.',
  rule: 'A rule marks events. Wherever Mark when holds, it adds an event in its category to the charts and the table.',
} as const;
/** The fields of a row, for their tips. */
export const FIELD_HELP = {
  when: 'Only look while this holds, for example while armed. Leave it out to look at the whole file.',
  grace: 'How long it may break before it counts, in seconds. Short blips under this are ignored.',
  settle: 'How long to wait after When starts before looking, in seconds.',
  missing: 'On: a missing value breaks the check. Off: missing values are no data.',
  first: 'Mark only the first time it holds, not every time.',
  sev: 'Fail or Warn: how a broken check counts in the summary.',
} as const;
export const ICONCH: Record<Verdict, string> = { fail: '✗', warn: '!', err: '?', cant: '–', pass: '✓', na: '·', mark: '⚑', off: '○' };

export const checks = $state({
  /** The sets the core keeps. */
  sets: [] as CheckSet[],
  /** Results by file path, then set name. */
  runs: {} as Record<string, Record<string, SetResult>>,
  /** Running on the open file (the panel says "Checking…"). */
  running: false,
  /** Sets and groups the panel shows closed (`set` or `set/group`). */
  closed: [] as string[],
  /** The selected row (`set/index`). */
  sel: null as string | null,
  /** The editor: the set being edited (a copy), its original name, and the row to focus. */
  editor: null as null | {
    set: CheckSet;
    was: string | null;
    focus: number;
    cats: boolean;
    /** fill it from the file's limits as it opens (Check against limits…) */
    fromLimits?: boolean;
    /** A new set's "This file": the file it is attached to when saved (the file open as it was made; owner, Dec 1). */
    file?: string | null;
    /** A new set's "Whenever the layout … is in front": the layout it is attached to when saved. */
    layout?: string | null;
  },
  /** The folder run's dialog. */
  folder: false,
  /** A folder run's grid cell that was clicked: once its file is open and has run, go to the first violation in that group. */
  goto: null as null | { path: string; set: string; group: string },
  /** In a tab of several files, the file whose results the panel shows (its slot's key; empty: the primary). */
  file: '',
});

/** A folder run: one or more sets over the files of a folder (owner, Nov 28: several sets at once, as
 *  `tlmbench check --set a --set b`). Each row is a file's result per set (or why it couldn't be checked). */
export const folderRun = $state({
  /** The sets the report shows, in the order picked. */
  sets: [] as string[],
  files: [] as string[],
  busy: false,
  done: 0,
  /** Each file's result per set; `not` lists the sets that aren't for it (their file patterns, or a set for any file
   *  with nothing that runs there). */
  rows: {} as Record<string, { error?: string; res?: Record<string, SetResult>; first?: string; not?: string[] }>,
  /** When the rows were run (ms since 1970); 0 for none yet. */
  at: 0,
  /** The run was stopped (owner, Dec 17): the files it didn't reach have no row and show "not run". */
  stopped: false,
  /** The report a run is going for (its key, `reportKey`). */
  ran: '',
  tab: 'grid' as 'grid' | 'report',
  /** The pass rates' filter: `set\ngroup`, or empty for every group. */
  group: '',
});

/** A Report tab's key: its sets, one per line (a set's name has no line break). */
export const reportKey = (sets: string[]): string => sets.join('\n');
export const reportSets = (key: string): string[] => key.split('\n').filter(Boolean);
/** The worse of two results, for a file's result over several sets. */
export const worse = (a: Verdict, b: Verdict): Verdict => (RANK[b] > RANK[a] ? b : a);

/** `pat` against one part of a path: `*` any characters, `?` one, case ignored. */
const glob = (pat: string, text: string) => {
  const re = pat.replace(/[.+^$()|[\]{}\\]/g, (c) => '\\' + c).replace(/\*/g, '.*').replace(/\?/g, '.');
  return new RegExp('^' + re + '$', 'is').test(text);
};

/** Whether a set is for the file at `path`: it names no files, or one of its patterns matches the file's name (a pattern
 *  with a `/`, the end of its path). The core's `CheckSet::is_for`, which decides where a set runs. */
export function isFor(set: CheckSet, path: string): boolean {
  const pats = (set.files ?? []).map((p) => p.trim()).filter(Boolean);
  if (!pats.length) return true;
  const parts = path.split(/[\\/]/).filter((x) => x && x !== '.');
  return pats.some((p) => {
    const segs = p.replace(/\\/g, '/').replace(/^\/+|\/+$/g, '').split('/');
    return segs.length <= parts.length && segs.every((s, i) => glob(s, parts[parts.length - segs.length + i]));
  });
}

/** The sets that run on a file: the ones that run on any file, the ones attached to the file, to the layout in front
 *  and to the file's import profile; only those for the file (`isFor`). */
export function setsFor(path: string, layout: string | null, profile: string[] = profileOf[path]?.check_sets ?? []): CheckSet[] {
  const A = settings.checkAttach;
  const names = new Set([...(A.files[path] ?? []), ...(layout ? (A.layouts[layout] ?? []) : []), ...profile]);
  return checks.sets.filter((s) => (s.runs_on_any_file || names.has(s.name)) && isFor(s, path));
}

/** A set for every file with its channels, none of whose checks could run on this file: the file isn't one it is for
 *  (design: files where nothing can run don't show it; a folder run leaves it out the same way). One with an expression
 *  that fails, or with every row off, stays: that is about the set. */
export const notForFile = (set: CheckSet, r: SetResult | undefined): boolean =>
  !!r && set.runs_on_any_file && !r.rollup.applies && !r.rollup.events && r.outcomes.some((o) => o.verdict === 'cant') && r.outcomes.every((o) => o.verdict === 'cant' || o.verdict === 'off');

export const resultsOf = (path: string): SetResult[] => Object.values(checks.runs[path] ?? {}).filter((r) => r.rollup.applies || r.rollup.events > 0 || r.rollup.verdict === 'mark');

/** What a file's badge says: checks (not rules) that failed and warned, over the sets that ran on it. */
export function summary(path: string): { failed: number; warned: number; passed: number; groups: string[]; sets: number } | null {
  const rs = resultsOf(path);
  if (!rs.length) return null;
  const sum = { failed: 0, warned: 0, passed: 0, groups: [] as string[], sets: 0 };
  for (const r of rs) {
    const set = checks.sets.find((s) => s.name === r.set);
    if (!set) continue;
    let counted = false;
    for (const g of r.rollup.groups) {
      if (g.info) continue;
      sum.failed += g.failed;
      sum.warned += g.warned;
      sum.passed += g.passed;
      counted ||= g.total > 0;
      if (g.failed || g.warned) sum.groups.push(`${r.set} · ${g.name}`);
    }
    if (counted) sum.sets++;
  }
  return sum.sets ? sum : null;
}

/** Channels used by a failing (or warning) check on a file, with the worst verdict. */
export function failingChannels(path: string): Map<string, Verdict> {
  const out = new Map<string, Verdict>();
  for (const r of Object.values(checks.runs[path] ?? {})) {
    const set = checks.sets.find((s) => s.name === r.set);
    if (!set) continue;
    set.check.forEach((k, i) => {
      const o = r.outcomes[i];
      if (k.kind !== 'check' || !o || (o.verdict !== 'fail' && o.verdict !== 'warn')) return;
      for (const c of o.channels) if (!out.has(c) || RANK[o.verdict] > RANK[out.get(c)!]) out.set(c, o.verdict);
    });
  }
  return out;
}

/** The violations of failing checks that read `channel` and cover `t` (ns): the gauges' "✗ check". */
export function violationAt(path: string, channel: string, t: bigint): { set: string; check: string } | null {
  for (const r of Object.values(checks.runs[path] ?? {})) {
    const set = checks.sets.find((s) => s.name === r.set);
    if (!set) continue;
    for (let i = 0; i < set.check.length; i++) {
      const o = r.outcomes[i];
      if (set.check[i].kind !== 'check' || !o || (o.verdict !== 'fail' && o.verdict !== 'warn') || !o.channels.includes(channel)) continue;
      if (o.runs.some((s) => t >= BigInt(s.start) && t <= BigInt(s.end))) return { set: r.set, check: set.check[i].name };
    }
  }
  return null;
}

/** A new row, empty. */
export const newCheck = (rule: boolean, group = 'Checks'): Check => ({ name: rule ? 'New rule' : 'New check', kind: rule ? 'rule' : 'check', group, expect: '', severity: 'fail', category: rule ? 'alarm' : undefined, grace: 0, settle: 0, enabled: true });

export const EVENT_RULES = 'Event rules';
export const newSet = (name: string): CheckSet => ({ schema: 1, name, runs_on_any_file: false, info_groups: [], check: [] });

/** The wording of one result: "Fail · 3× · worst 7995 at …", "max 16.2 (limit 20)", or why it didn't run. */
/** Where a click on a row goes: its violations, else a failed summary's one place (none for a mean or a pass). */
export const places = (o: Outcome | undefined): Span[] => (o?.runs.length ? o.runs : o?.at ? [o.at] : []);

export function outcomeText(o: Outcome, fmtTime: (ns: string) => string, fmtSecs: (s: number) => string): string {
  const num = (x: number) => (Math.abs(x) >= 1000 || Number.isInteger(x) ? x.toFixed(0) : String(+x.toFixed(3)));
  if ((o.verdict === 'fail' || o.verdict === 'warn' || o.verdict === 'mark') && o.count > 0) {
    const p = [`${o.count}×`, fmtSecs(o.secs)];
    if (o.worst != null && o.worst_t) p.push(`worst ${num(o.worst)} at ${fmtTime(o.worst_t)}`);
    if (o.runs[0]) p.push(`first at ${fmtTime(o.runs[0].start)}`);
    return p.join(' · ');
  }
  if (o.value != null && o.function) return `${o.function} ${num(o.value)}${o.limit != null ? ` (limit ${num(o.limit)})` : ''}${o.at ? ` at ${fmtTime(o.at.start)}` : ''}`;
  if (o.verdict === 'mark') return 'no events';
  return o.message ?? '';
}

/** Check `check` of set `set` on file `path`: its outcome, when it ran (D-ui-91, the check tile). */
export function outcomeOf(path: string, set: string, check: string): Outcome | null {
  return checks.runs[path]?.[set]?.outcomes.find((o) => o.name === check) ?? null;
}

/** A check tile's key number: what it measured against its limit ("min 11.1 · limit 12"), else its worst. */
export function keyText(o: Outcome): string {
  const num = (x: number) => (Math.abs(x) >= 1000 || Number.isInteger(x) ? x.toFixed(0) : String(+x.toFixed(3)));
  if (o.value != null && o.function) return `${o.function} ${num(o.value)}${o.limit != null ? ` · limit ${num(o.limit)}` : ''}`;
  if (o.worst != null) return `worst ${num(o.worst)}`;
  return o.message ?? '';
}
