// Feedback for slow work (owner, Nov 30: "UI feedback for slow tasks in general"). The UI calls the core through this
// `invoke` (not @tauri-apps/api/core's directly); a command named here that takes over half a second shows "<what>…"
// under the top bar until it finishes. A command not named here never shows (native dialogs wait for the person; live
// and per-frame commands come and go on their own). Work with its own progress (a recording's build, the table's sort
// and filter, an HTML export) keeps it. It wraps the call, never the page's `__TAURI_INTERNALS__.invoke`: Tauri defines
// that read-only, and assigning it threw and stopped the app's UI (CI's self-test, Nov 30).
// Imports nothing of the app's, so it can't be part of an import cycle (settings call the core while modules load).
import { invoke as raw, type InvokeArgs, type InvokeOptions } from '@tauri-apps/api/core';

/** The slow command being said under the top bar (null: none). */
export const busy = $state({ label: null as string | null });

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
  spectrogram: () => 'Computing the spectrogram',
  xy_points: () => 'Drawing the XY',
  derive_apply: () => 'Computing derived channels',
  adjust_apply: () => 'Applying the change',
  group_set: () => 'Lining up the files',
  align_estimate: () => 'Aligning',
  checks_run: () => 'Running checks',
  checks_run_path: (a) => `Checking ${base(a.path)}`,
  file_stats: (a) => `Reading ${base(a.path)}`,
  check_preview: () => 'Checking',
  export_data: () => 'Exporting',
  export_view: () => 'Exporting',
  config_export: () => 'Exporting the configuration',
  config_scan: () => 'Reading the folder’s configuration',
  recipes_import: () => 'Importing recipes',
  plugins_scan: () => 'Reading plugins',
  plugin_choose: () => 'Reading plugins',
  packet_parts: (a) => `Reading ${base(a.path)}`,
  descriptor_preview: () => 'Reading with the descriptor',
  descriptor_find_frames: () => 'Finding frames',
  cache_clear: () => 'Clearing the cache',
  cache_limits: () => 'Trimming the cache',
  recordings_list: () => 'Reading the recordings',
  recording_delete: () => 'Deleting the recording',
};
/** After this long a command says what it is doing. */
export const SLOW_MS = 500;

const pending = new Map<number, { label: string; at: number }>();
let next = 1;
function refresh(): void {
  const now = performance.now();
  let oldest: { label: string; at: number } | null = null;
  for (const p of pending.values()) if (now - p.at >= SLOW_MS - 1 && (!oldest || p.at < oldest.at)) oldest = p;
  busy.label = oldest?.label ?? null;
}

/** The core's command `cmd`, said under the top bar when it is slow. */
export function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  const label = LABELS[cmd]?.((args ?? {}) as Args);
  if (!label) return raw<T>(cmd, args, options);
  const id = next++;
  pending.set(id, { label, at: performance.now() });
  const t = setTimeout(refresh, SLOW_MS);
  return raw<T>(cmd, args, options).finally(() => {
    clearTimeout(t);
    pending.delete(id);
    refresh();
  });
}
