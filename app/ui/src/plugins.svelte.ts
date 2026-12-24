// Plugins as the core last read them: Settings lists them, and the Alignment section offers the estimators.
import { invoke } from './busy.svelte';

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
}
export interface PluginNeeds {
  files: PluginFile[];
  settings: PluginField[];
}
/** What is chosen for them: a value by key, a file's path by id. */
export interface PluginChoice {
  settings?: Record<string, string>;
  files?: Record<string, string>;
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

/** Keeps what is chosen for a plugin's files and settings; the core reads the plugins again with it. */
export async function choosePlugin(p: PluginRow, choice: PluginChoice): Promise<void> {
  pluginsState.list = await invoke<PluginRow[]>('plugin_choose', { key: p.choice_key, choice });
}

/** The alignment estimators that are loaded. */
export const estimators = (): PluginRow[] => pluginsState.list.filter((p) => p.kind === 'estimator' && p.status.state === 'loaded');
