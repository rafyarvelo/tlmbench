// Derived channels in the UI: the recipe library as the core keeps it, the Derive… dialog's state, and the starting
// points (templates) the dialog offers. The core evaluates; the dialog only checks what is typed against the open file.

/** A recipe, as the core keeps it (`tlmbench_expr::Recipe`). */
export interface Recipe {
  name: string;
  expr: string;
  unit?: string | null;
  category?: string | null;
  decimals?: number | null;
  /** "Any file with these channels" gets it without being asked. */
  automatic: boolean;
}

/** A derived channel of the open file, from `open`. */
export interface DerivedInfo {
  channel: number;
  name: string;
  expr: string;
  automatic: boolean;
}

/** A starting expression: `X` is the selected channel, `A` and `B` two selected ones. */
export interface Template {
  id: string;
  label: string;
  expr: string;
  /** The unit the result has, from the first channel's. */
  unit: (u: string) => string;
}

export const TEMPLATES: Template[] = [
  { id: 'delta', label: 'Delta (change per sample)', expr: 'delta(X)', unit: (u) => u },
  { id: 'rate', label: 'Rate of change (per second)', expr: 'rate(X)', unit: (u) => (u ? `${u}/s` : '/s') },
  { id: 'pct', label: 'Returns (% change)', expr: 'pct_change(X) * 100', unit: () => '%' },
  { id: 'log', label: 'Log returns', expr: 'ln(X / prev(X))', unit: () => '' },
  { id: 'sma', label: 'Moving average (20 samples)', expr: 'sma(X, 20)', unit: (u) => u },
  { id: 'ema', label: 'Exponential average (20 samples)', expr: 'ema(X, 20)', unit: (u) => u },
  { id: 'vol', label: 'Rolling volatility (20, annualised %)', expr: 'rolling_std(pct_change(X), 20) * sqrt(252) * 100', unit: () => '%' },
  { id: 'dd', label: 'Drawdown %', expr: '(X / running_max(X) - 1) * 100', unit: () => '%' },
  { id: 'scale', label: 'Scale and offset', expr: 'X * 1 + 0', unit: (u) => u },
  { id: 'abs', label: 'Absolute value', expr: 'abs(X)', unit: (u) => u },
  { id: 'cum', label: 'Cumulative sum', expr: 'cumsum(X)', unit: (u) => u },
  { id: 'int', label: 'Integral over time', expr: 'integral(X)', unit: (u) => (u ? `${u}·s` : '') },
  { id: 'mean', label: 'Mean of the whole file (one number)', expr: 'mean(X)', unit: (u) => u },
  { id: 'custom', label: 'Custom expression', expr: 'X', unit: (u) => u },
];

export const TEMPLATES2: Template[] = [
  { id: 'diff2', label: 'A − B', expr: 'A - B', unit: (a) => a },
  { id: 'ratio', label: 'A ÷ B', expr: 'A / B', unit: () => '' },
  { id: 'prod', label: 'A × B', expr: 'A * B', unit: () => '' },
  { id: 'sum2', label: 'A + B', expr: 'A + B', unit: (a) => a },
];

const FUNCTIONS = new Set(['abs', 'sqrt', 'ln', 'log', 'log10', 'exp', 'pow', 'min', 'max', 'clamp', 'round', 'floor', 'ceil', 'sign', 'sin', 'cos', 'tan', 'asin', 'acos', 'atan', 'atan2', 'deg', 'rad', 'if', 'delta', 'diff', 'prev', 'pct_change', 'rate', 'cumsum', 'integral', 'running_max', 'running_min', 'sma', 'rolling_mean', 'rolling_std', 'rolling_min', 'rolling_max', 'rolling_sum', 'ema', 'movavg', 'median', 'p95', 'p99', 'lowpass', 'highpass', 'bandpass', 'interp', 'mean', 'sum', 'std', 'first', 'last', 'count', 'pct', 'duration', 'occurrences', 'since', 'first_time', 'last_time', 'time', 'present', 'gap', 'longest_gap', 'gaps', 'pct_present', 'past_warn', 'past_alarm', 'pi', 'e']);

/** A channel's name as an expression writes it: bare when it can be, else in quotes. */
export const quoteName = (n: string) => (/^[A-Za-z_][A-Za-z0-9_.]*$/.test(n) && !FUNCTIONS.has(n.toLowerCase()) ? n : `"${n}"`);

/** The functions, for autocomplete and the dialog's help. */
export const FUNCTION_NAMES = [...FUNCTIONS].filter((f) => f !== 'pi' && f !== 'e').sort();

export const FN_HELP =
  'Math: + − × ÷ ^ %, abs sqrt ln log10 exp pow min max clamp round floor ceil sign sin cos tan atan2 deg rad, if(cond, a, b). ' +
  'Sample to sample: delta prev(x, n) pct_change rate cumsum integral running_max running_min. Rolling (20 samples or 30d): sma ema rolling_std rolling_min rolling_max rolling_sum. ' +
  'Filters: lowpass(x, Hz) highpass(x, Hz) bandpass(x, Hz, Hz) movavg(x, 20) median(x, 5) of 5 samples; interp(x) resamples linearly. ' +
  'One number: mean std min max median(x) p95(x) (p0 to p100) first last sum, pct(cond) duration(cond) occurrences(cond). since(cond): seconds since it last held; first_time(cond) last_time(cond): when it first and last held. ' +
  'Dropouts: time(x) present(x) gap(x), longest_gap(x) gaps(x, s) pct_present(x). ' +
  'Names with spaces go in quotes; "Close|Adj Close" takes whichever exists.';

/** The recipe library, as the core has it. */
export const recipes = $state({ list: [] as Recipe[] });

/** What the Derive… dialog is doing. `editing` is the recipe's name when it edits one. */
export const derive = $state({
  open: false,
  editing: null as string | null,
  busy: false,
  /** The names of the channels it starts from (none, one, or two for A − B and the like), and their units. */
  base: [] as { name: string; unit: string }[],
  tpl: 'delta',
  name: '',
  /** The name was typed: Start from no longer renames it. */
  named: false,
  expr: '',
  unit: '',
  category: 'Derived',
  decimals: 3,
  /** Where it applies: this file, any file with these channels, or (editing) where it applies now. */
  scope: 'file' as 'file' | 'auto' | 'keep' | 'profile',
  /** The check of the expression against the open file: what to say, whether it can be saved, and a preview's numbers. */
  status: { ok: false, text: '', pending: false },
  error: '',
});

/** The Recipes manager: the library's list, and the text panel for Export… and Import…. */
/** An import profile the cache holds, by its header (S5.1-12: the manager's second tab). */
export interface SavedProfile {
  header: string[];
  profile: import('./imports.svelte').Profile;
}
export const manager = $state({ open: false, tab: 'recipes' as 'recipes' | 'profiles', panel: '' as '' | 'export' | 'import', text: '', error: '', profiles: [] as SavedProfile[] });

/** The channel names an expression reads, in order, each with where it is written (`at`..`end`) and whether it is in
 *  quotes; a quoted `"Close|Adj Close"` is one name of alternatives. Follows the core's lexer (`crates/expr/src/lex.rs`):
 *  numbers (with a unit, `5s`), single-quoted value labels and calls are not names, nor are `pi` and `e`. */
export function exprNames(expr: string): { name: string; at: number; end: number }[] {
  const out: { name: string; at: number; end: number }[] = [];
  const c = expr;
  let i = 0;
  while (i < c.length) {
    const ch = c[i];
    if (/\d/.test(ch) || (ch === '.' && /\d/.test(c[i + 1] ?? ''))) {
      i++;
      while (i < c.length && /[\d.]/.test(c[i])) i++;
      if (/[eE]/.test(c[i] ?? '') && /[\d+-]/.test(c[i + 1] ?? '')) {
        i += 2;
        while (i < c.length && /\d/.test(c[i])) i++;
      }
      while (i < c.length && /[A-Za-z]/.test(c[i])) i++; // a unit: 5s, 30d, 2ms
      continue;
    }
    if (ch === "'" || ch === '"' || ch === '`') {
      const j = c.indexOf(ch, i + 1);
      if (j < 0) break;
      if (ch !== "'") out.push({ name: c.slice(i + 1, j), at: i, end: j + 1 });
      i = j + 1;
      continue;
    }
    if (/[A-Za-z_]/.test(ch)) {
      const at = i;
      while (i < c.length && /[A-Za-z0-9_.]/.test(c[i])) i++;
      const name = c.slice(at, i);
      const call = c.slice(i).trimStart().startsWith('(');
      if (!call && name !== 'pi' && name !== 'e') out.push({ name, at, end: i });
      continue;
    }
    i++;
  }
  return out;
}

/** An expression made in a tab of several files that reads one file's channels only, as that file's own recipe: which
 *  file (its slot, 2 or more) and the expression in its own names (`"speed·2" * 3.6` → `speed * 3.6`). `prefixes` are
 *  each file's short names in slot order (`"MS Close"` is file 2's Close), `has(slot, name)` whether a file has a
 *  channel. Null when it reads file 1's channels, several files', or none. */
export function oneFileExpr(expr: string, prefixes: string[], has: (slot: number, name: string) => boolean): { slot: number; expr: string } | null {
  const names = exprNames(expr);
  if (!names.length) return null;
  const local = (n: string): { slot: number; name: string } => {
    const m = /^(.*)·(\d+)$/.exec(n);
    if (m && +m[2] >= 2) return { slot: +m[2], name: m[1] };
    for (let k = 2; k <= prefixes.length; k++) {
      const p = prefixes[k - 1];
      if (p && n.startsWith(`${p} `) && has(k, n.slice(p.length + 1))) return { slot: k, name: n.slice(p.length + 1) };
    }
    return { slot: 1, name: n };
  };
  let slot = 0;
  const parts = names.map((t) => {
    const alts = t.name.split('|').map(local);
    for (const a of alts) {
      if (slot && a.slot !== slot) slot = -1;
      else if (!slot) slot = a.slot;
    }
    return alts.map((a) => a.name).join('|');
  });
  if (slot < 2) return null;
  let out = expr;
  for (let k = names.length - 1; k >= 0; k--) {
    const p = parts[k];
    out = out.slice(0, names[k].at) + (p.includes('|') ? `"${p}"` : quoteName(p)) + out.slice(names[k].end);
  }
  return { slot, expr: out };
}
