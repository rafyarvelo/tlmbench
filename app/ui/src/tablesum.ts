// A table's summary (owner, Dec 3): the statistics it can show under each column, and the check one of them becomes.
// Pure, so it is tested without a browser (tests/t_tablesum.mjs); the footer is shell/TableSummary.svelte.
import { filterExpr, quoted } from './filterrule';

export type SumStat = 'min' | 'max' | 'mean' | 'std' | 'median' | 'p95' | 'p99';

/** A table's summary as its pane keeps it. */
export interface TableSum {
  /** `"file"` for the whole file; the rows in view when left out. A filter's rows, while one is on. */
  over?: 'file';
  /** The statistics shown, a line each: `min`, `max`, `mean` and `std` when left out. */
  show?: SumStat[];
}

/** In the order shown. `p`: a percentile, which the core reads every sample for. */
export const SUM_STATS: { id: SumStat; label: string; word: string; p?: number }[] = [
  { id: 'min', label: 'Min', word: 'min' },
  { id: 'max', label: 'Max', word: 'max' },
  { id: 'mean', label: 'Mean', word: 'mean' },
  { id: 'std', label: 'Std', word: 'standard deviation' },
  { id: 'median', label: 'Median', word: 'median', p: 0.5 },
  { id: 'p95', label: 'p95', word: '95th percentile', p: 0.95 },
  { id: 'p99', label: 'p99', word: '99th percentile', p: 0.99 },
];
const FIRST: SumStat[] = ['min', 'max', 'mean', 'std'];

/** The statistics a summary shows (Min, Max, Mean and Std until chosen), in their order. */
export const shownStats = (sum: TableSum | undefined) => (sum ? SUM_STATS.filter((s) => (sum.show ?? FIRST).includes(s.id)) : []);

/** A summary read from a layout's file, which may hold anything: only what this app knows. */
export function sumOf(raw: unknown): TableSum | undefined {
  if (!raw || typeof raw !== 'object') return undefined;
  const { over, show } = raw as { over?: unknown; show?: unknown };
  const known = Array.isArray(show) ? SUM_STATS.map((s) => s.id).filter((id) => show.includes(id)) : [];
  return { ...(over === 'file' ? { over } : {}), ...(known.length ? { show: known } : {}) };
}

/** `sum` with statistic `id` shown or not; the last one stays. */
export function toggleStat(sum: TableSum, id: SumStat): TableSum {
  const now = shownStats(sum).map((s) => s.id);
  const next = now.includes(id) ? now.filter((x) => x !== id) : [...now, id];
  if (!next.length) return sum;
  const { show: _, ...rest } = sum;
  return next.length === FIRST.length && FIRST.every((x) => next.includes(x)) ? rest : { ...rest, show: SUM_STATS.map((s) => s.id).filter((x) => next.includes(x)) };
}

/** A summary line's height, px (a line above the first is 1 more). */
export const SUM_LINE = 22;
/** The height that `lines` summary lines take, px. */
export const sumHeight = (lines: number) => (lines ? lines * SUM_LINE + 1 : 0);
/** How many of `lines` summary lines fit under a table's rows with `room` px for both: three rows of `row` px come first. */
export const linesThatFit = (lines: number, room: number, row: number) => Math.max(0, Math.min(lines, Math.floor((room - 3 * row - 1) / SUM_LINE)));
/** How far a table scrolls to show row `r` in the middle of `room` px, what the header and the summary leave of it. */
export const rowToMiddle = (r: number, row: number, room: number) => Math.max(0, r * row + row / 2 - Math.max(row, room) / 2);
/** The first line shown after `by` steps from `first`, with `fit` of `lines` on screen. */
export const lineAfter = (first: number, by: number, lines: number, fit: number) => Math.max(0, Math.min(lines - fit, first + by));

/** What the core answers for a column. */
export interface ColNumbers {
  count: number;
  min: number | null;
  minT: string | null;
  max: number | null;
  maxT: string | null;
  mean: number | null;
  std: number | null;
  /** Percentiles by their fraction. */
  p: Record<string, number | null>;
}

export const statOf = (n: ColNumbers, id: SumStat): number | null | undefined => {
  const p = SUM_STATS.find((s) => s.id === id)?.p;
  return p != null ? n.p[p] : (n[id as 'min' | 'max' | 'mean' | 'std'] ?? null);
};

/** The next number past `v` on the way up (or down), written in as many decimals as `text`, the cell's own: a limit the
 *  column keeps to today, as short as what the cell shows. 81.234 shown as 81.23 gives 81.24. */
export function justPast(v: number, up: boolean, text: string): string {
  const plain = /^-?\d+(\.\d+)?$/.test(text);
  const digits = plain ? (text.split('.')[1]?.length ?? 0) : 3 - Math.floor(Math.log10(Math.abs(v) || 1));
  // a number too large for its last decimal to be told apart moves by a digit it has; one next to zero by 1e-290
  const d = Math.min(digits, 14 - Math.ceil(Math.log10(Math.abs(v) || 1)), 290);
  const units = d >= 0 ? v * 10 ** d : v / 10 ** -d;
  let n = up ? Math.floor(units) + 1 : Math.ceil(units) - 1;
  // read back as text, so 8124 hundredths are 81.24 exactly
  const num = () => Number(`${n}e${-d}`);
  while (up ? num() <= v : num() >= v) n += up ? 1 : -1;
  return String(num());
}

/** The check that a summary's cell becomes: `max(temp) < 81.24`, a limit just past the number it shows. The rows a filter
 *  left out are out of the check too, by its When; `lost` says that a filter has no check form (a time, blank). */
export function sumCheck(id: SumStat, channel: string, n: ColNumbers, text: string, filters: { channel: string | null; text: string }[] = []): { name: string; expect: string; when?: string; lost: boolean } | null {
  let v = statOf(n, id);
  if (v == null || !Number.isFinite(v)) return null;
  // the table's is the spread of these samples, as the Stats pane's; a check's std() is the usual estimate, a little more
  if (id === 'std' && n.count > 1) v *= Math.sqrt(n.count / (n.count - 1));
  const s = SUM_STATS.find((x) => x.id === id)!;
  const low = id === 'min';
  const expect = `${id}(${quoted(channel)}) ${low ? '>' : '<'} ${justPast(v, !low, text)}`;
  const parts = filters.filter((f) => f.text.trim());
  const named = parts.filter((f): f is { channel: string; text: string } => f.channel != null);
  const when = filterExpr(named);
  // every condition must be in the expression: one it can't write (blank) would widen what the check covers
  const lost = named.length < parts.length || named.some((f) => !filterExpr([f]) || /blank|empty|missing/i.test(f.text));
  return { name: `${channel} ${s.word}`, expect, ...(when ? { when } : {}), lost };
}
