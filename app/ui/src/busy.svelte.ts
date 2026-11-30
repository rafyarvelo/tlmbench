// Feedback for slow work (owner, Nov 30: "UI feedback for slow tasks in general"). Every command the UI sends the core
// goes through `__TAURI_INTERNALS__.invoke`; the ones named here, when one takes over half a second, show
// "<what>…" under the top bar until they finish. A command not named here never shows (native dialogs wait for the
// person; live and per-frame commands come and go on their own). Work with its own progress (a recording's build, the
// table's sort and filter, an HTML export) keeps it.
import { ui } from './ui.svelte';

const base = (p: unknown) => String(p ?? '').replace(/\?.*$/, '').split(/[\\/]/).pop() || String(p ?? '');
type Args = Record<string, unknown>;
const LABELS: Record<string, (a: Args) => string> = {
  open: (a) => `Opening ${base(a.path)}`,
  import_inspect: (a) => `Reading ${base(a.path)}`,
  list_folder: (a) => `Reading ${base(a.path)}`,
  view: () => 'Drawing',
  rows: () => 'Reading the table',
  table_query: () => 'Sorting and filtering',
  stats: () => 'Measuring',
  values_at: () => 'Reading values',
  spectrum: () => 'Computing the spectrum',
  xy_points: () => 'Drawing the XY',
  derive_apply: () => 'Computing derived channels',
  adjust_apply: () => 'Applying the change',
  group_set: () => 'Lining up the files',
  align_estimate: () => 'Aligning',
  checks_run: () => 'Running checks',
  checks_run_path: (a) => `Checking ${base(a.path)}`,
  check_preview: () => 'Checking',
  export_data: () => 'Exporting',
  export_view: () => 'Exporting',
  config_export: () => 'Exporting the configuration',
  config_scan: () => 'Reading the folder’s configuration',
  recipes_import: () => 'Importing recipes',
  plugins_scan: () => 'Reading plugins',
  packet_parts: (a) => `Reading ${base(a.path)}`,
  descriptor_preview: () => 'Reading with the descriptor',
  descriptor_find_frames: () => 'Finding frames',
  cache_clear: () => 'Clearing the cache',
};
/** After this long a command says what it is doing. */
export const SLOW_MS = 500;

const pending = new Map<number, { label: string; at: number }>();
let next = 1;
function refresh(): void {
  const now = performance.now();
  let oldest: { label: string; at: number } | null = null;
  for (const p of pending.values()) if (now - p.at >= SLOW_MS - 1 && (!oldest || p.at < oldest.at)) oldest = p;
  ui.busy = oldest?.label ?? null;
}

/** Wraps the page's invoke once (the app's IPC, the daemon's WebSocket, browser-only mode or a test's fake core). */
export function watchBusy(): void {
  const w = window as unknown as { __TAURI_INTERNALS__?: { invoke: (c: string, a?: Args, o?: unknown) => Promise<unknown>; __busy?: boolean } };
  const int = w.__TAURI_INTERNALS__;
  if (!int || int.__busy) return;
  const inner = int.invoke.bind(int);
  int.invoke = (cmd, args, opts) => {
    const label = LABELS[cmd]?.(args ?? {});
    if (!label) return inner(cmd, args, opts);
    const id = next++;
    pending.set(id, { label, at: performance.now() });
    const t = setTimeout(refresh, SLOW_MS);
    return Promise.resolve(inner(cmd, args, opts)).finally(() => {
      clearTimeout(t);
      pending.delete(id);
      refresh();
    });
  };
  int.__busy = true;
}
