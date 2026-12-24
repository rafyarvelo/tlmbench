// Plugins as the core last read them: Settings lists them, and the Alignment section offers the estimators.
import { invoke } from './busy.svelte';
import { cfg } from './share.svelte';
import { actions } from './ui.svelte';

/** A file a plugin asks for besides the recording, and a field it asks for in Settings (crates/decode/src/companion.rs). */
export interface PluginFile {
  id: string;
  /** Its name or pattern in a folder; empty: only ever the file chosen in Settings. */
  name: string;
  label: string;
  required: boolean;
}
export interface PluginField {
  key: string;
  label: string;
  help: string | null;
  kind: 'text' | 'number' | 'toggle' | 'choice';
  choices?: string[];
  default: string;
  /** Each person's own: never shared with a folder, nor taken from one. */
  personal?: boolean;
}
export interface PluginNeeds {
  files: PluginFile[];
  settings: PluginField[];
}
/** What is chosen for them: a value by key, a file's path by id. */
export interface PluginChoice {
  settings?: Record<string, string>;
  files?: Record<string, string>;
  /** The folders (their `.tlmbench/`) whose shared settings you set aside for yours. */
  mine?: string[];
}

export interface PluginRow {
  file: string;
  path: string;
  tier: 'wasm' | 'native';
  kind: 'decoder' | 'estimator' | 'payload' | null;
  name: string;
  version: string | null;
  description: string | null;
  /** Found in the open folder's .tlmbench/plugins/ and not in your own folder. */
  shared: boolean;
  /** For a shared plugin: its plugins folder, which trusting is keyed by. */
  folder: string | null;
  status: { state: 'loaded' | 'off' | 'untrusted' | 'failed'; why?: string };
  needs?: PluginNeeds;
  choice?: PluginChoice;
  /** What its choices are kept under. */
  choice_key?: string;
}

export const pluginsState = $state<{ list: PluginRow[] }>({ list: [] });

/** The list as of the core's last scan. */
export async function readPlugins(): Promise<void> {
  pluginsState.list = await invoke<PluginRow[]>('plugins_list').catch(() => pluginsState.list);
}

/** Reads the plugins folders again; `nativeOn` is which native plugins are turned on, `trusted` which folders' shared plugins may load. */
export async function scanPlugins(nativeOn?: string[], trusted?: string[]): Promise<void> {
  pluginsState.list = await invoke<PluginRow[]>('plugins_scan', { nativeOn: nativeOn ?? null, trusted: trusted ?? null }).catch(() => pluginsState.list);
}

let choosing: Promise<void> = Promise.resolve();
/** Changes what is chosen for the plugin at `path`; the core keeps it and reads the plugins again. Changes take turns,
 *  each on what the one before left, so two made quickly both count. */
export function choosePlugin(path: string, change: (was: PluginChoice) => PluginChoice): Promise<void> {
  const mine = choosing.then(async () => {
    const p = pluginsState.list.find((x) => x.path === path);
    if (!p) throw new Error('That plugin isn’t loaded');
    pluginsState.list = await invoke<PluginRow[]>('plugin_choose', { key: p.choice_key, choice: change(p.choice ?? {}) });
    actions.mirrorConfig();
  });
  choosing = mine.catch(() => {});
  return mine;
}

/** Another window changed what is chosen for a plugin: read again, in turn with this window's own changes, so the next one
 *  starts from it. */
export function choicesChanged(): void {
  choosing = choosing.then(readPlugins).catch(() => {});
}

// ---------- the settings a folder shares (`.tlmbench/plugin-settings/`) ----------

const shareable = (p: PluginRow): PluginField[] => (p.needs?.settings ?? []).filter((s) => !s.personal);
/** What the open folder shares of the settings `p` asks for. */
export const folderHas = (p: PluginRow): Record<string, string> => {
  const f = Object.hasOwn(cfg.pluginSettings, p.name) ? cfg.pluginSettings[p.name] : {};
  return Object.fromEntries(shareable(p).filter((s) => Object.hasOwn(f, s.key)).map((s) => [s.key, f[s.key]]));
};
/** You set the open folder's aside ("Use mine instead"). */
export const mineInFolder = (p: PluginRow): boolean => !!cfg.dir && !!p.choice?.mine?.includes(cfg.dir);
/** The values that come from the open folder: they win until you set them aside. */
export const fromFolder = (p: PluginRow): Record<string, string> => (mineInFolder(p) ? {} : folderHas(p));
/** Whether you set anything of `p`'s that a folder may hold. */
export const canShare = (p: PluginRow): boolean => shareable(p).some((s) => p.choice?.settings?.[s.key] != null);

/** What Share offers the folder, by plugin. Where the folder's are in use they stay as they are, with what you set that
 *  it lacks; for the plugins you set one of, or set the folder's aside for, every setting that isn't personal as it is. */
export function pluginSettingsToShare(): Record<string, Record<string, string>> {
  const out: Record<string, Record<string, string>> = { ...cfg.pluginSettings };
  const seen = new Set<string>();
  for (const p of pluginsState.list) {
    if (p.status.state !== 'loaded' || seen.has(p.name)) continue;
    seen.add(p.name);
    const yours = p.choice?.settings ?? {};
    if (Object.hasOwn(cfg.pluginSettings, p.name) && !mineInFolder(p)) {
      const more = shareable(p).filter((s) => yours[s.key] != null && !Object.hasOwn(cfg.pluginSettings[p.name], s.key));
      out[p.name] = { ...cfg.pluginSettings[p.name], ...Object.fromEntries(more.map((s) => [s.key, yours[s.key]])) };
    } else if (mineInFolder(p) || canShare(p)) {
      out[p.name] = Object.fromEntries(shareable(p).map((s) => [s.key, yours[s.key] ?? s.default]));
    }
  }
  return out;
}

/** Once a folder has your settings, or you took its: nothing of that folder's is set aside any more. */
export async function useFolders(names: string[]): Promise<void> {
  for (const p of pluginsState.list.filter((p) => names.includes(p.name) && mineInFolder(p))) await setMineInFolder(p, false);
}
export const setMineInFolder = (p: PluginRow, mine: boolean): Promise<void> =>
  choosePlugin(p.path, (c) => ({ ...c, mine: [...(c.mine ?? []).filter((d) => d !== cfg.dir), ...(mine && cfg.dir ? [cfg.dir] : [])] }));

/** The alignment estimators that are loaded. */
export const estimators = (): PluginRow[] => pluginsState.list.filter((p) => p.kind === 'estimator' && p.status.state === 'loaded');
