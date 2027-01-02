// Browser-only mode: TelemetryBench in a browser tab with no app behind it. The core is compiled to WASM (crates/web), files
// are opened from the page (the picker, or a drop) and read in memory by the decoder's own CSV reader, and what was read is kept
// in the browser's private file storage (OPFS) so opening the same file again skips the parse. Nothing is written beside the
// data, and nothing leaves the machine. (Design: Export to HTML › browser-only mode.)
//
// What it reads and does is smaller than the app's: CSV, Parquet and .tlm files, binary files a descriptor describes (fixed-width
// records or packets, the descriptors kept in this browser and found by their file name patterns; the descriptor form opens on a
// binary file none names), charts, tables, values and Measure, and a folder listed read-only where the browser can open one
// (browser-folder.ts), and WASM decoder plugins in a sandbox of their own (browser-plugins.ts); live sources and native plugins
// need the app; derived channels and a channel's scale, offset and missing values are made by the core in the page, from the
// recipes kept in this browser and the folder's; rules, checks and the folder's report run in it too (browser-checks.ts); saved
// layouts are the app's, kept with the settings, and the folder's shared views open on its files; several files in a tab are lined
// up by the app's own methods. The events you add, and how a pair of files was left, are kept in this browser by what the files
// hold (browser-kept.ts). What a tab leaves out is listed in docs/manual/18-browser-only.md.

import { browserChecks, farCore, forgetSets } from './browser-checks';
import { companionFor, folderFile, folderOf, listFolder, pickFolder, readConfig, readPluginsDir, readViews } from './browser-folder';
import type { CheckSet } from './checks.svelte';
import { eventsOf, findMap, forgetEvents, forgetMaps, identityOf, keepEvents, type Known, ownEvents, recordingName, saveMap, setSharedEvents, setSharedMaps, type SharedMap } from './browser-kept';
import * as plugins from './browser-plugins';
import { forgetReports, keepReport, readReport } from './browser-reports';
import type { PluginChoice } from './plugins.svelte';
import type { TlmEvent } from './events.svelte';
import { isParquet, parquetDump } from './parquet-wasm';
import { type Commands, installInternals, loadCore, nextTask, stubs, TABLE_COMMANDS } from './wasmcore';
import { capMemory } from './wasmcap';

export const LOCAL_PREFIX = 'local://';
const CACHE_DIR = 'tlmbench-cache';

type Handler = (data: unknown) => void;

/** The folder in the browser's private storage, or null where there is none (a private window, an old browser). */
async function cacheDir(): Promise<FileSystemDirectoryHandle | null> {
  try {
    return await (await navigator.storage.getDirectory()).getDirectoryHandle(CACHE_DIR, { create: true });
  } catch {
    return null;
  }
}

/** A name that finds the same file's cache entry again: its name and size, and a hash of its first and last megabyte (the
 *  modified time isn't used: a copy of the file, or a download again, is the same data). */
async function keyOf(f: File): Promise<string> {
  const MB = 1 << 20;
  const head = new Uint8Array(await f.slice(0, MB).arrayBuffer());
  const tail = new Uint8Array(await f.slice(Math.max(0, f.size - MB)).arrayBuffer());
  const h = new Uint8Array(await crypto.subtle.digest('SHA-256', new Uint8Array([...head.slice(0, 1 << 16), ...tail.slice(-(1 << 16))]).buffer));
  const hex = [...h.slice(0, 8)].map((b) => b.toString(16).padStart(2, '0')).join('');
  return `${f.name.replace(/[^\w.-]+/g, '_')}-${f.size}-${hex}`;
}

/** A short hex digest of a text. */
async function digest(text: string): Promise<string> {
  const h = new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text)));
  return [...h].map((b) => b.toString(16).padStart(2, '0')).join('');
}

async function readCache(key: string): Promise<Uint8Array | null> {
  try {
    const dir = await cacheDir();
    if (!dir) return null;
    return new Uint8Array(await (await (await dir.getFileHandle(`${key}.bin`)).getFile()).arrayBuffer());
  } catch {
    return null;
  }
}

async function writeCache(key: string, bytes: Uint8Array<ArrayBuffer>): Promise<void> {
  try {
    const dir = await cacheDir();
    if (!dir) return;
    // under a temporary name, then in place: a tab closed mid-write leaves no half entry
    const tmp = await dir.getFileHandle(`${key}.part`, { create: true });
    const w = await tmp.createWritable();
    await w.write(bytes);
    await w.close();
    const final = await dir.getFileHandle(`${key}.bin`, { create: true });
    const out = await final.createWritable();
    await out.write(bytes);
    await out.close();
    await dir.removeEntry(`${key}.part`);
  } catch {
    /* no storage: the file is read again next time */
  }
}

/** Parses a file in a Worker: what the core keeps of it (its dump), or null where there is no Worker. A parse error throws. */
async function parseInWorker(file: File, path: string, wasm: string, parquetWasm: string, described?: { descriptor: unknown; part: string | null }, profile?: unknown): Promise<ArrayBuffer | null> {
  if (typeof Worker === 'undefined') return null;
  let w: Worker;
  try {
    w = new Worker(new URL('./browser-worker.ts', import.meta.url), { type: 'module' });
  } catch {
    return null;
  }
  return new Promise((done, fail) => {
    w.onmessage = (e: MessageEvent<{ dump?: ArrayBuffer; error?: string }>) => {
      w.terminate();
      if (e.data.dump) done(e.data.dump);
      else fail(new Error(e.data.error ?? 'The file could not be read.'));
    };
    w.onerror = () => {
      w.terminate();
      done(null);
    };
    w.postMessage({ wasm, parquetWasm, file, path, described, profile });
  });
}

/** The file picker: the names it chose as `local://name` paths (the files are kept for `open`). */
function pick(files: Map<string, File>, multiple: boolean): Promise<string[] | null> {
  return new Promise((done) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.multiple = multiple;
    // any file: a binary one opens through a descriptor (or the form makes one)
    input.onchange = () => done(register(files, [...(input.files ?? [])]));
    input.oncancel = () => done(null);
    input.click();
  });
}

function register(files: Map<string, File>, list: File[]): string[] {
  return list.map((f) => {
    const path = `${LOCAL_PREFIX}${f.name}`;
    files.set(path, f);
    return path;
  });
}

const DESCRIPTORS = 'tlmbench.descriptors';
/** The formats the page reads with no descriptor. */
const OWN_FORMAT = /\.(csv|tsv|txt|tlm|parquet|mat)$/i;
/** Files the import dialog is for (HDF5 and MAT v7.3 then say they open in the app). */
const IMPORTABLE = /\.(csv|tsv|txt|h5|hdf5|hdf|he5|mat)$/i;
/** The import profiles this browser keeps (the app keeps them in its cache): each with the header it belongs to. */
const PROFILES = 'tlmbench.importProfiles';
/** Which header each file this browser has read was imported by, so its profile is found with no file to look at. */
const HEADERS = 'tlmbench.localHeaders';
/** What the page reads of an import profile itself (the core reads the rest). */
type Profile = { recipes?: string[]; event_columns?: string[]; columns?: { source: string; name?: string | null }[] };
type SavedProfile = { header: string[]; profile: unknown };
function savedProfiles(): SavedProfile[] {
  try {
    const l = JSON.parse(localStorage.getItem(PROFILES) ?? '[]');
    return Array.isArray(l) ? l : [];
  } catch {
    return [];
  }
}
const sameHeader = (a: string[], b: string[]) => a.length === b.length && a.every((n, i) => n === b[i]);
function keepProfiles(l: SavedProfile[]): void {
  localStorage.setItem(PROFILES, JSON.stringify([...l].sort((a, b) => (a.header.join('\u0000') < b.header.join('\u0000') ? -1 : 1))));
}

/** The recipes this browser keeps (the app keeps them in its cache's recipes/), by name. */
const RECIPES = 'tlmbench.recipes';
type Recipe = { name: string; expr: string; automatic?: boolean };
function keptRecipes(): Recipe[] {
  try {
    const l = JSON.parse(localStorage.getItem(RECIPES) ?? '[]');
    return Array.isArray(l) ? l : [];
  } catch {
    return [];
  }
}
function keepRecipes(l: Recipe[]): void {
  localStorage.setItem(RECIPES, JSON.stringify([...l].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()))));
}

/** The open folder's recipes, read with it; yours win a name, as in the app. */
let sharedRecipes: Recipe[] = [];
const allRecipes = (): Recipe[] => {
  const own = keptRecipes();
  return [...own, ...sharedRecipes.filter((r) => !own.some((o) => o.name === r.name))].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
};

/** A descriptor kept in this browser (the app keeps them in its cache's decoders/): its id and the form's JSON. */
interface Kept {
  id: string;
  descriptor: { name?: string; files?: string[] } & Record<string, unknown>;
}

function keptDescriptors(): Kept[] {
  try {
    return JSON.parse(localStorage.getItem(DESCRIPTORS) ?? '[]') as Kept[];
  } catch {
    return [];
  }
}

/** The open folder's `.tlmbench/decoders/`, read with it (shared: the form edits a copy, never the folder's file). */
let sharedDescriptors: Kept[] = [];
/** The open folder, and the plugin settings its `.tlmbench/` shares. */
let sharedIn: { name: string; dir: string; settings: Record<string, Record<string, string>> } = { name: '', dir: '', settings: {} };
/** Every descriptor the page knows, best first: the folder's, then this browser's (as the app looks: the folder's, then its cache). */
const allDescriptors = (): (Kept & { shared: boolean })[] => [...sharedDescriptors.map((k) => ({ ...k, shared: true })), ...keptDescriptors().map((k) => ({ ...k, shared: false }))];

/** A descriptor's `files` pattern against a file name (`*` is any text), as the decoder matches them. */
export function nameMatches(pattern: string, name: string): boolean {
  const [first, ...rest] = pattern.split('*');
  if (!name.startsWith(first)) return false;
  let tail = name.slice(first.length);
  if (!rest.length) return tail === '';
  const last = rest.pop()!;
  for (const m of rest) {
    const i = tail.indexOf(m);
    if (i < 0) return false;
    tail = tail.slice(i + m.length);
  }
  return tail.length >= last.length && tail.endsWith(last);
}

const fileName = (path: string) => path.slice(path.lastIndexOf('/') + 1);
const keptAsKnown = (k: Kept & { shared?: boolean }, path: string) => ({ id: k.id, path: `${k.shared ? '.tlmbench/decoders' : 'browser://decoders'}/${k.id}.toml`, shared: !!k.shared, descriptor: k.descriptor, claims: (k.descriptor.files ?? []).some((g) => nameMatches(g, fileName(path))) });
const names = (k: Kept, name: string) => (k.descriptor.files ?? []).some((g) => nameMatches(g, name));
/** The descriptor that names this file, if one does. */
const claimOf = (path: string) => allDescriptors().find((k) => names(k, fileName(path))) ?? null;

/** The payload plugins a descriptor names for packet type `part` (its own fields', when it has no types). */
function payloadsOf(d: Kept['descriptor'], part: string | null): string[] {
  type Layout = { name?: string; plugin?: string; fields?: { plugin?: string }[] };
  const types = (d.packet_types as Layout[] | undefined) ?? [];
  const of = types.length ? (part == null ? types.slice(0, 1) : types.filter((t) => t.name === part)) : [d as Layout];
  return [...new Set(of.flatMap((t) => [t.plugin, ...(t.fields ?? []).map((f) => f.plugin)]).filter((n): n is string => !!n))];
}

/** Save in the descriptor form: kept in this browser under an id from its name (`replace`: the one being edited). */
function saveDescriptor(descriptor: Kept['descriptor'], replace: string | null): ReturnType<typeof keptAsKnown> {
  const list = keptDescriptors();
  const base = (descriptor.name ?? 'descriptor').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'descriptor';
  let id = replace ?? base;
  for (let n = 2; !replace && list.some((k) => k.id === id); n++) id = `${base}-${n}`;
  const next = [...list.filter((k) => k.id !== id), { id, descriptor }];
  try {
    localStorage.setItem(DESCRIPTORS, JSON.stringify(next));
  } catch {
    throw new Error('This browser keeps no storage for this page (a private window?): the descriptor lasts until the tab closes.');
  }
  return keptAsKnown({ id, descriptor }, '');
}

/** The plugins folders you trust (Settings › Plugins keeps them in the settings the app saves). */
function trustedFolders(): string[] {
  try {
    return (JSON.parse(localStorage.getItem('tlmbench.settings') ?? '{}') as { trustedPluginFolders?: string[] }).trustedPluginFolders ?? [];
  } catch {
    return [];
  }
}

/** Add plugin…: a .wasm chosen with the picker (a native library is refused: it needs the app). */
function pickPlugin(): Promise<File | null> {
  return new Promise((done) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.wasm,.dylib,.so,.dll';
    input.onchange = () => done(input.files?.[0] ?? null);
    input.oncancel = () => done(null);
    input.click();
  });
}

const MANIFEST = 'tlmbench.local';

/** The files this browser has read, by their `local://` path: the name of the entry that holds each one's columns. A reload
 *  reopens them from there, with no picker. */
function manifest(): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem(MANIFEST) ?? '{}') as Record<string, string>;
  } catch {
    return {};
  }
}

function remember(path: string, key: string): void {
  try {
    localStorage.setItem(MANIFEST, JSON.stringify({ ...manifest(), [path]: key }));
  } catch {
    /* nothing remembered */
  }
}

const headers = (): Record<string, string[]> => {
  try {
    return JSON.parse(localStorage.getItem(HEADERS) ?? '{}') as Record<string, string[]>;
  } catch {
    return {};
  }
};
function rememberHeader(path: string, header: string[] | null): void {
  const { [path]: _, ...rest } = headers();
  try {
    localStorage.setItem(HEADERS, JSON.stringify(header ? { ...rest, [path]: header } : rest));
  } catch {
    /* nothing remembered */
  }
}

/** A saved session, window or recent list that names a file this browser no longer holds can't reopen it: that entry is
 *  dropped, so the app doesn't try. Files it still holds stay, and a reload brings them back. */
async function forgetLocalFiles(): Promise<void> {
  try {
    const raw = localStorage.getItem('tlmbench.settings');
    if (!raw) return;
    const s = JSON.parse(raw) as Record<string, unknown>;
    const dir = await cacheDir();
    const held = new Set<string>();
    for (const [path, key] of Object.entries(manifest())) {
      try {
        await dir?.getFileHandle(`${key}.bin`);
        // a packet type is kept as `path\u0000type`: it holds its file
        held.add(path.split('\u0000')[0]);
      } catch {
        /* gone */
      }
    }
    const lost = (v: unknown) => [...JSON.stringify(v ?? '').matchAll(/local:\/\/[^"\\]*/g)].some((m) => !held.has(m[0]));
    for (const k of ['sessions', 'windows'] as const) if (lost(s[k])) delete s[k];
    if (Array.isArray(s.recent)) s.recent = s.recent.filter((p) => !String(p).startsWith(LOCAL_PREFIX) || held.has(String(p)));
    localStorage.setItem('tlmbench.settings', JSON.stringify(s));
  } catch {
    /* nothing saved yet */
  }
}

/** An alignment method as the Alignment section asks for it. */
type AlignRequest = { method: string; name?: string; params?: string };

/** What the core reads of a folder's `.tlmbench/`. */
interface Shared {
  from: unknown;
  decoders: Kept[];
  recipes: Recipe[];
  checks: CheckSet[];
  timemaps: SharedMap[];
  events: { recording: string; events: TlmEvent[] }[];
}

export async function installBrowserOnly(): Promise<void> {
  (globalThis as Record<string, unknown>).__tlmBrowserOnly = true;
  await forgetLocalFiles();
  const base = new URL('.', document.baseURI).href;
  const core = await loadCore(new URL('tlmbench_web.wasm', base).href);
  const files = new Map<string, File>();
  let nextId = 0;
  let callbacks = new Map<number, Handler>();
  /** What each open file is, for what is kept about it (browser-kept.ts). */
  const known = new Map<number, Known>();
  /** Each open file's adjustments (scale, offset, missing values): recipes are computed again over them. */
  const adjusted = new Map<number, unknown[]>();
  /** The import profile each file opened with: its recipes apply to it as if added. */
  const profileOf = new Map<number, Profile | null>();
  /** The value labels and limits expressions read (the app's set_expr_env). */
  let exprEnv: { labels: unknown[]; limits: unknown[] } = { labels: [], limits: [] };

  /** Rules and checks: a Worker's core runs them, on what this page's core holds (browser-checks.ts). */
  const checks = browserChecks({
    core,
    far: () => farCore(() => new Worker(new URL('./browser-checks-worker.ts', import.meta.url), { type: 'module' }), new URL('tlmbench_web.wasm', base).href),
    library: allRecipes,
    env: () => exprEnv,
    adjustments: (file) => adjusted.get(file) ?? [],
    read: (path, into) => openLocal(path, null, null, into),
    size: async (path) => (await folderFile(path))?.size ?? 0,
    slot: () => nextId++,
    pause: nextTask,
  });

  /** Shows file `file` with these adjustments and recipes (the app's adjust_apply and derive_apply): the core makes them
   *  again from the file's own values, so a file opened earlier needs nothing kept but those. */
  function shape(file: number, adjust: unknown[], attached: string[], exclude: string[], tab: { group?: unknown; prefixes?: unknown } = {}): unknown {
    adjusted.set(file, adjust);
    const recipes = [...attached];
    // the recipes its profile picks apply to it, as if added (it can still turn one off)
    for (const r of profileOf.get(file)?.recipes ?? []) if (!recipes.includes(r) && !exclude.includes(r)) recipes.push(r);
    return core('apply', { file, adjust, library: allRecipes(), recipes, exclude, env: exprEnv, ...tab });
  }

  /** The folder's `.tlmbench/` while it is being read: tabs that come back meanwhile wait for its recipes, but not for a
   *  folder that doesn't answer. */
  let reading: Promise<unknown> = Promise.resolve();
  const read = () => Promise.race([reading, new Promise((r) => setTimeout(r, 3000))]);
  /** The same, for a file that needs what the folder shares to open (null: no folder read yet). */
  let sharing: Promise<Shared | null> | null = null;
  /** Reads a folder's `.tlmbench/` (null: it has none) and keeps what it shares. */
  function readShared(folder: string): Promise<Shared | null> {
    const r = (sharing = readSharedNow(folder));
    reading = r.catch(() => {});
    return r;
  }
  async function readSharedNow(folder: string): Promise<Shared | null> {
    const files = folder.startsWith('local-folder://') ? await readConfig(folder).catch(() => null) : null;
    const c = files ? (core('config_of', { files }) as Shared) : null;
    sharedDescriptors = c?.decoders ?? [];
    sharedIn = { name: folder.slice('local-folder://'.length).split('/')[0], dir: `${folder}/.tlmbench`, settings: (c?.from as { plugin_settings?: Record<string, Record<string, string>> } | undefined)?.plugin_settings ?? {} };
    sharedRecipes = c?.recipes ?? [];
    checks.setFolder(c?.checks ?? []);
    setSharedMaps(c?.timemaps ?? []);
    setSharedEvents(folder, c?.events ?? []);
    // and its plugins/ (they run once you trust the folder, as in the app)
    const found = files ? await readPluginsDir(folder) : { wasm: [], native: [] };
    await plugins.setShared(folder, found.wasm, found.native);
    return c;
  }

  /** The file's first bytes, for the descriptor form and for telling binary from text. */
  async function headOf(path: string, n = 64 << 10): Promise<Uint8Array> {
    const f = files.get(path) ?? (await folderFile(path));
    if (!f) throw new Error(`${fileName(path)} isn't open in this tab: choose it again.`);
    return new Uint8Array(await f.slice(0, n).arrayBuffer());
  }

  // ---------- import profiles (D-brow-12): the import dialog's choices, kept in this browser by the file's header ----------

  /** What the import dialog asks about (the app's import_inspect): a CSV's or MAT file's columns and first rows, and the
   *  saved choices for its header. A file the page can't read is opened as it is. */
  async function inspectForImport(path: string): Promise<{ path: string; inspection: { columns: { source: string }[] } | null; error: string | null; found: { exact?: unknown; near?: unknown } }> {
    const none = (error: string) => ({ path, inspection: null, error, found: {} });
    const f = files.get(path) ?? (await folderFile(path));
    if (!f) return none(`${fileName(path)} isn't open in this tab: choose it again.`);
    if (!IMPORTABLE.test(f.name)) return none('not a CSV, TSV, TXT, HDF5 or MAT file');
    // a CSV's first 4 MB, as the app reads; a MAT file whole
    const bytes = new Uint8Array(await (/\.mat$/i.test(f.name) ? f : f.slice(0, 4 << 20)).arrayBuffer());
    try {
      const inspection = core('import_inspect', { path, len: f.size }, bytes) as { columns: { source: string }[] };
      const header = inspection.columns.map((c) => c.source);
      const found = core('profile_find', { header, saved: savedProfiles() }) as { exact?: unknown; near?: unknown };
      return { path, inspection, error: null, found };
    } catch (e) {
      return none(String((e as Error)?.message ?? e));
    }
  }

  /** The saved choices that apply to this file as they are (its exact header), if any. */
  async function profileFor(path: string, f: File): Promise<{ header: string[]; profile: Profile } | null> {
    if (!IMPORTABLE.test(f.name) || !savedProfiles().length) return null;
    const i = await inspectForImport(path);
    return i.found.exact ? { header: i.inspection!.columns.map((c) => c.source), profile: i.found.exact as Profile } : null;
  }

  /** A profile as a file's cache entry names it: only what changes how the file is read counts, as in the app (nothing for one
   *  that changes nothing), so other choices edited later still find its columns, events and alignments. */
  const readsAs = (profile: unknown): string => core('profile_check', { profile }) as string;
  const asDetected = readsAs({});

  /** Which channels of a file make events: its profile's columns, else its descriptor's fields (the app's event_channels_of). */
  function eventChannels(path: string, profile: Profile | null, channels: { name: string }[]): string[] {
    const marked = (profile?.event_columns ?? []).map((s) => profile!.columns?.find((c) => c.source === s)?.name ?? s);
    marked.push(...((claimOf(path)?.descriptor.events as string[] | undefined) ?? []));
    return [...new Set(marked)].filter((n) => channels.some((c) => c.name === n));
  }

  /** `into`: read it for a folder's report instead, which takes what the core keeps of it; nothing of it stays here. */
  async function openLocal(path: string, progress: Handler | null, part: string | null = null, into: ((dump: ArrayBuffer) => Promise<unknown>) | null = null) {
    const f = files.get(path) ?? (await folderFile(path));
    // a file with several packet types is kept once per type
    const slot = part ? `${path}\u0000${part}` : path;
    if (!f) {
      // opened in an earlier visit: its columns are still in this browser's storage
      const saved = into ? undefined : manifest()[slot];
      const kept = saved ? await readCache(saved) : null;
      if (kept) {
        const k = nextId++;
        known.set(k, { id: identityOf(saved!), path });
        const header = headers()[path];
        profileOf.set(k, header ? ((core('profile_find', { header, saved: savedProfiles() }) as { exact?: Profile }).exact ?? null) : null);
        const r = core('load', { file: k, path }, kept);
        (window as unknown as { __tlmCache?: string }).__tlmCache = 'restored';
        return r;
      }
      throw new Error(`${path.slice(LOCAL_PREFIX.length)} isn't open in this tab: choose it again, or drop it on the page.`);
    }
    // a tab that a reload brings back opens before its folder's .tlmbench/ is read: its decoders, plugins and settings count
    const inFolder = folderOf(path);
    // (the page's own formats need none of them, and wait for its recipes only as long as `read` does)
    const shared = inFolder ? (sharing ?? readShared(inFolder)).catch(() => null) : null;
    if (!OWN_FORMAT.test(f.name)) await shared;
    // anything else is read through the descriptor that names it (the app then asks for its packet types, or the form), or a
    // plugin: the app asks a descriptor first, then the plugins (their patterns, then their sniff), then its own formats
    const claim = OWN_FORMAT.test(f.name) ? null : claimOf(path);
    const plugin = claim || /\.tlm$/i.test(f.name) ? null : await plugins.claim(f, trustedFolders());
    const waiting = !OWN_FORMAT.test(f.name) && !claim && !plugin ? plugins.folderPluginNaming(f.name) : null;
    if (waiting) throw new Error(`${f.name} opens with this folder's plugin ${waiting}, which waits for your OK: trust the folder's plugins in Settings › Plugins.`);
    if (!OWN_FORMAT.test(f.name) && !claim && !plugin) throw new Error(`No descriptor or plugin reads ${f.name}: browser-only mode reads CSV, Parquet, MAT (v5 and v7) and .tlm files, binary files a descriptor describes, and files a WASM plugin decodes.`);
    if (claim && part == null) {
      const parts = core('described_parts', { descriptor: claim.descriptor }) as string[];
      if (parts.length > 1) throw new Error(`${f.name} has ${parts.length} packet types: open the file to see them, each a slot of its tab.`);
    }
    const described = claim ? { descriptor: claim.descriptor, part } : undefined;
    // what its plugins ask for (a companion file, their settings), found before the page's storage is asked: a changed one
    // is another decode
    const around = { beside: (name: string) => companionFor(path, name, nameMatches), ...(path.startsWith(`${LOCAL_PREFIX}${sharedIn.name}/`) ? { dir: sharedIn.dir, settings: sharedIn.settings } : {}) };
    const decoder = plugin ? await plugins.ready(plugin, null, around) : null;
    const payloads = new Map<string, plugins.Ready>();
    if (claim)
      for (const n of payloadsOf(claim.descriptor, part)) payloads.set(n, await plugins.payloadReady(n, (claim.descriptor.companion as string | undefined) ?? null, trustedFolders(), around));
    const asked = [decoder, ...payloads.values()].map((r) => r?.key ?? '').join('');
    // the import dialog's choices for its header, when it has some (D-brow-12)
    const imported = !claim && !plugin ? await profileFor(path, f) : null;
    const profile = imported?.profile ?? null;
    const reads = profile ? readsAs(profile) : asDetected;
    const k = nextId++;
    if (!into) (profileOf.set(k, profile), rememberHeader(path, imported?.header ?? null));
    // a described file's entry also depends on the descriptor and the packet type, an imported one on its choices
    const key =
      (await keyOf(f)) +
      (reads === asDetected ? '' : `-i${reads}`) +
      (claim ? `-${(await digest(JSON.stringify(claim.descriptor))).slice(0, 12)}${part ? `-${part.replace(/[^\w.-]+/g, '_')}` : ''}` : '') +
      (plugin ? `-p${plugin.id.slice(0, 12)}` : '') +
      (asked ? `-a${(await digest(asked)).slice(0, 16)}` : '');
    if (!into) (known.set(k, { id: identityOf(key), path }), remember(slot, key));
    /** Hands on a file this page's core had to read. */
    const handOver = (): Promise<unknown> => {
      const dump = core('dump', { file: k }) as ArrayBuffer;
      core('close', { file: k });
      return into!(dump);
    };
    const note = (done: number, total: number) => progress?.({ message: { done, total, builtUntil: null, error: null }, index: 0 });
    const cached = await readCache(key);
    if (cached) {
      try {
        if (into) return await into(cached.buffer as ArrayBuffer);
        const r = core('load', { file: k, path }, cached);
        (window as unknown as { __tlmCache?: string }).__tlmCache = 'hit';
        return r;
      } catch {
        /* a damaged entry: read the file again */
      }
    }
    note(0, f.size);
    // a descriptor that names a payload plugin (D-ingest-09): the core lists the plugin's work, the plugin runs in its own
    // Worker, then the core reads the file with what it gave
    if (described && /"plugin"/.test(JSON.stringify(described.descriptor))) {
      const r = await openWithPayload(f, k, path, described, payloads);
      if (into) return handOver();
      (window as unknown as { __tlmCache?: string; __tlmParse?: string }).__tlmCache = 'miss';
      (window as unknown as { __tlmParse?: string }).__tlmParse = 'payload';
      setTimeout(() => {
        try {
          void writeCache(key, new Uint8Array(core('dump', { file: k }) as ArrayBuffer));
        } catch {
          /* nothing kept */
        }
      }, 50);
      return r;
    }
    if (plugin) {
      // decoded in the plugin's own Worker, then loaded by the page's core
      const { meta, bin } = await plugins.decode(decoder!, f);
      const r = core('import_columns', { file: k, path, meta }, new Uint8Array(bin));
      if (into) return handOver();
      (window as unknown as { __tlmCache?: string; __tlmParse?: string }).__tlmCache = 'miss';
      (window as unknown as { __tlmParse?: string }).__tlmParse = 'plugin';
      setTimeout(() => {
        try {
          void writeCache(key, new Uint8Array(core('dump', { file: k }) as ArrayBuffer));
        } catch {
          /* nothing kept */
        }
      }, 50);
      return r;
    }
    // the parse runs in a Worker, so the tab keeps drawing and answering while a big file is read; where there is no Worker it
    // runs here, on the page's thread
    const dump = await parseInWorker(f, path, new URL('tlmbench_web.wasm', base).href, new URL('tlmbench_parquet.wasm', base).href, described, profile ?? undefined);
    if (into && dump) return into(dump);
    let r: unknown;
    if (dump) r = core('load', { file: k, path }, new Uint8Array(dump));
    else {
      await new Promise((res) => setTimeout(res, 0));
      const bytes = new Uint8Array(await f.arrayBuffer());
      r = described
        ? core('import_described', { file: k, path, descriptor: described.descriptor, part: described.part }, bytes)
        : isParquet(bytes)
          ? core('load', { file: k, path }, new Uint8Array(await parquetDump(new URL('tlmbench_parquet.wasm', base).href, bytes, path)))
          : core('import_file', { file: k, path, profile }, bytes);
      if (into) return handOver();
    }
    (window as unknown as { __tlmCache?: string; __tlmParse?: string }).__tlmCache = 'miss';
    (window as unknown as { __tlmParse?: string }).__tlmParse = dump ? 'worker' : 'page';
    // keep what was read, for next time, once the page is idle
    setTimeout(() => {
      try {
        void writeCache(key, new Uint8Array(dump ?? (core('dump', { file: k }) as ArrayBuffer)));
      } catch {
        /* nothing kept */
      }
    }, 50);
    return r;
  }

  /** Reads a described file whose descriptor names a payload plugin: a plugin packet type's rows load as a plugin's
   *  columns; plugin fields' values join the descriptor's channels. */
  async function openWithPayload(f: File, k: number, path: string, described: { descriptor: unknown; part: string | null }, payloads: Map<string, plugins.Ready>): Promise<unknown> {
    const bytes = new Uint8Array(await f.arrayBuffer());
    const out = new Uint8Array(core('payload_requests', { descriptor: described.descriptor, part: described.part }, bytes) as ArrayBuffer);
    const n = Number(new DataView(out.buffer, out.byteOffset).getBigUint64(0, true));
    const meta = JSON.parse(new TextDecoder().decode(out.subarray(8, 8 + n))) as {
      kind: 'none' | 'packets' | 'fields';
      plugin?: string;
      params?: string;
      type?: string;
      packets?: number;
      damaged?: number;
      records?: number;
      fields?: { name: string; plugin: string; params: string; dtype: string; size: number }[];
    };
    const work = out.slice(8 + n);
    const args = { file: k, path, descriptor: described.descriptor, part: described.part };
    if (meta.kind === 'packets') {
      const r = await plugins.payloadRun(payloads.get(meta.plugin!)!, { kind: 'packets', type: meta.type!, params: meta.params!, packets: meta.packets!, bin: work.buffer });
      if (r.kind !== 'decoded') throw new Error(`${meta.plugin}: no rows`);
      const notes = meta.damaged ? [`${meta.damaged} damaged packet${meta.damaged === 1 ? '' : 's'} skipped`] : [];
      return core('import_columns', { file: k, path, meta: { ...r.meta, notes } }, new Uint8Array(r.bin));
    }
    if (meta.kind !== 'fields') return core('import_described', args, bytes);
    // each field's bytes are in the list's order; a field's plugin decodes its own, and the values go back in that order
    const fields = meta.fields!;
    const records = meta.records!;
    const values = new Float64Array(fields.length * records);
    let at = 0;
    for (const [i, fd] of fields.entries()) {
      const len = fd.size * records;
      const r = await plugins.payloadRun(payloads.get(fd.plugin)!, { kind: 'fields', records, fields: [{ name: fd.name, params: fd.params, dtype: fd.dtype, size: fd.size }], bin: work.slice(at, at + len).buffer });
      at += len;
      if (r.kind !== 'values') throw new Error(`${fd.plugin}: no values`);
      values.set(new Float64Array(r.bin), i * records);
    }
    const all = new Uint8Array(bytes.length + values.byteLength);
    all.set(bytes);
    all.set(new Uint8Array(values.buffer), bytes.length);
    return core('import_described', { ...args, plugin: values.byteLength }, all);
  }

  const fileKnown = (file: unknown): Known => {
    const k = known.get(Number(file));
    if (!k) throw new Error('that file is not open');
    return k;
  };

  /** What an alignment method finds for file `slot` of a tab (the app's align_estimate). A plugin runs in a Worker of its own:
   *  it names the channels it reads, the core hands over just those, and the core checks its answer. */
  async function estimate(group: number, slot: number, method: AlignRequest): Promise<unknown> {
    if (method.method === 'events') {
      // the events of your own that each file has, as the app matches them
      const { slots } = core('group_state', { group }) as { slots: { file: number }[] };
      const mine = (file: number) => ownEvents(fileKnown(file).id).map((e) => [e.name, e.start]);
      return core('align_estimate', { group, slot, method, events: [mine(slots[0].file), slots[slot] ? mine(slots[slot].file) : []] });
    }
    if (method.method !== 'plugin') return core('align_estimate', { group, slot, method });
    const { name, params = '' } = method;
    const channels = await plugins.estimatorNeeds(name!, params, trustedFolders());
    const input = core('align_plugin_input', { group, slot, channels }) as ArrayBuffer;
    return core('align_plugin_result', { name, estimate: await plugins.estimatorRun(name!, params, input, trustedFolders()) });
  }

  const commands: Commands = {
    ...stubs,
    launch: () => ({ file: null, gate: null, gateMode: null, gateSeconds: null, gateStamp: null }),
    'plugin:dialog|open': (a) => {
      const o = (a.options ?? {}) as { directory?: boolean; multiple?: boolean };
      if (o.directory) return pickFolder(); // read-only, where the browser has the picker (null: cancelled or none)
      return pick(files, !!o.multiple).then((p) => (p == null ? null : o.multiple ? p : p[0]));
    },
    'plugin:dialog|save': () => null,
    'plugin:dialog|message': (a) => (confirm(String(a.message)) ? 'Yes' : 'No'),
    open: async (a) => {
      const ch = a.progress as { id?: number } | string | undefined;
      const id = typeof ch === 'string' ? Number(ch.replace('__CHANNEL__:', '')) : ch?.id;
      const o = (await openLocal(String(a.path), id != null ? (callbacks.get(id) ?? null) : null, typeof a.part === 'string' ? a.part : null)) as { id: number };
      await read();
      // with the adjustments and recipes it should have (owner, Dec 14: derived channels and missing values in v1)
      const r = shape(o.id, (a.adjust as unknown[]) ?? [], (a.recipes as string[]) ?? [], (a.exclude as string[]) ?? []) as { info: { channels: { name: string }[] } };
      const profile = profileOf.get(o.id) ?? null;
      return { ...r, profile, event_channels: eventChannels(String(a.path), profile, r.info.channels) };
    },
    adjust_apply: (a) => shape(Number(a.file), (a.adjust as unknown[]) ?? [], (a.recipes as string[]) ?? [], (a.exclude as string[]) ?? []),
    // `group`: the tab's, when the file is the primary of several, so its recipes can read the others' channels
    derive_apply: (a) => shape(Number(a.file), adjusted.get(Number(a.file)) ?? [], (a.recipes as string[]) ?? [], (a.exclude as string[]) ?? [], { group: a.group ?? null, prefixes: a.prefixes ?? null }),
    derive_check: (a) => core('derive_check', { file: a.file, expr: a.expr, env: exprEnv, prefixes: a.prefixes ?? null }),
    missing_between: (a) => core('missing_between', a),
    set_expr_env: (a) => {
      exprEnv = { labels: (a.labels as unknown[]) ?? [], limits: (a.limits as unknown[]) ?? [] };
      return null;
    },
    // the recipe library, kept in this browser, with the open folder's; the core checks each as the app does
    recipes_list: async () => (await read(), allRecipes()),
    recipe_save: (a) => {
      const r = core('recipe_check', { recipe: a.recipe }) as Recipe;
      const was = typeof a.replacing === 'string' ? a.replacing : null;
      keepRecipes([...keptRecipes().filter((x) => x.name !== r.name && x.name !== was), r]);
      return null;
    },
    recipe_delete: (a) => {
      if (!keptRecipes().some((x) => x.name === a.name) && sharedRecipes.some((x) => x.name === a.name)) throw `${a.name} is the folder's own recipe, and a browser tab never changes the folder.`;
      keepRecipes(keptRecipes().filter((x) => x.name !== a.name));
      return null;
    },
    recipes_import: (a) => {
      const rs = core('recipes_from_toml', { text: a.text }) as Recipe[];
      keepRecipes([...keptRecipes().filter((x) => !rs.some((r) => r.name === x.name)), ...rs]);
      return rs.map((r) => r.name);
    },
    recipes_export: (a) => {
      const names = (a.names as string[]) ?? [];
      return core('recipes_to_toml', { recipes: allRecipes().filter((r) => !names.length || names.includes(r.name)) });
    },
    // descriptors: kept in this browser, found by their file name patterns; the form's preview runs in the core
    packet_parts: (a) => {
      const k = claimOf(String(a.path));
      return k ? core('described_parts', { descriptor: k.descriptor }) : [];
    },
    needs_descriptor: async (a) => {
      const path = String(a.path);
      // a file a descriptor or the folder's plugin names isn't asked about (that plugin may wait for trust: it says so)
      if (OWN_FORMAT.test(path) || claimOf(path) || plugins.folderPluginNaming(fileName(path))) return false;
      const head = await headOf(path, 4096).catch(() => new Uint8Array());
      if (!head.length || !(core('looks_binary', {}, head) as boolean)) return false;
      // nor one your plugin claims: why it didn't open (a missing companion file, say) is what helps
      return !(await plugins.claim(new File([head as BlobPart], fileName(path)), trustedFolders()).catch(() => null));
    },
    descriptor_list: (a) => allDescriptors().map((k) => keptAsKnown(k, String(a.path))),
    descriptor_save: (a) => saveDescriptor(a.descriptor as Kept['descriptor'], (a.replace as string | null) ?? null),
    descriptor_preview: async (a) => core('descriptor_preview', { descriptor: a.descriptor }, await headOf(String(a.path))),
    descriptor_find_frames: async (a) => core('descriptor_find_frames', {}, await headOf(String(a.path))),
    // plugins: yours (kept in this browser) and the folder's (once you trust it); native ones need the app
    plugins_list: () => plugins.rows(trustedFolders()),
    plugins_scan: (a) => plugins.rows(Array.isArray(a.trusted) ? (a.trusted as string[]) : trustedFolders()),
    plugin_add: async () => {
      const f = await pickPlugin();
      return f ? plugins.addPlugin(f) : null;
    },
    plugin_remove: async (a) => {
      await plugins.removePlugin(String(a.file));
      return plugins.rows(trustedFolders());
    },
    plugin_choose: async (a) => {
      await plugins.choose(String(a.key), a.choice as PluginChoice, (p) => files.get(p));
      return plugins.rows(trustedFolders());
    },
    descriptor_share: () => {
      throw new Error('Sharing needs the app: a browser tab never writes to the folder.');
    },
    close: (a) => {
      adjusted.delete(Number(a.file));
      known.delete(Number(a.file));
      profileOf.delete(Number(a.file));
      checks.close(Number(a.file));
      return core('close', { file: a.file });
    },
    view: (a) => core('view', a),
    values_at: (a) => core('values_at', a),
    stats: (a) => core('stats', a),
    rows: (a) => core('rows', a),
    // table sort and filter: they were missing, so a table's sort, filter and ▲ ▼ did nothing (D-ui-62)
    ...Object.fromEntries(TABLE_COMMANDS.map((c) => [c, (a: Record<string, unknown>) => core(c, a)])),
    // the pane views the core answers: they were missing here, so Gauges stayed at "reading…" and XY and Spectrum drew
    // nothing (owner, on a phone, Nov 26)
    xy_points: (a) => core('xy_points', a),
    spectrum: (a) => core('spectrum', a),
    spectrogram: (a) => core('spectrogram', a),
    widgets_frame: (a) => core('widgets_frame', a),
    // events: yours, kept in this browser by what the file holds; the folder's; and the ones its marked columns make
    events_list: (a) => eventsOf(fileKnown(a.file)),
    event_save: (a) => {
      const k = fileKnown(a.file);
      keepEvents(k.id, core('event_put', { events: ownEvents(k.id), event: a.event }) as TlmEvent[]);
      return eventsOf(k);
    },
    event_delete: (a) => {
      const k = fileKnown(a.file);
      keepEvents(k.id, ownEvents(k.id).filter((e) => e.id !== a.id));
      return eventsOf(k);
    },
    // yours as the file a folder's `.tlmbench/events/` holds, named as the open folder names the recording
    events_text: (a) => {
      const k = fileKnown(a.file);
      return core('events_to_toml', { recording: recordingName(k.path), events: ownEvents(k.id) });
    },
    file_events: (a) => core('file_events', { file: a.file, channels: a.channels }),
    // several files in one tab, in the page's core as in an export's viewer; a group's id is one more file's
    group_set: (a) => core('group_set', { group: a.group ?? nextId++, members: a.members }),
    group_state: (a) => core('group_state', { group: a.group }),
    group_map: (a) => core('group_map', { group: a.group, slot: a.slot, knots: a.knots }),
    align_estimate: (a) => estimate(Number(a.group), Number(a.slot), a.method as AlignRequest),
    timemap_save: (a) => {
      const m = a.map as Record<string, unknown>;
      saveMap(m, fileKnown(m.primary), fileKnown(m.file));
      return null;
    },
    timemap_find: (a) => findMap(String(a.folder ?? ''), fileKnown(a.primary), fileKnown(a.file)),
    dropped_file: (a) => files.get(String(a.path)),
    // rules and checks, your sets kept in this browser and the folder's read with it
    ...checks.commands,
    report_keep: (a) => keepReport(String(a.set), a.report),
    report_read: (a) => readReport(String(a.set)),
    list_folder: async (a) => {
      // the folder's own descriptors first, so the files they name list as openable (the app reads them with the listing)
      await readShared(String(a.path).split('/').slice(0, 3).join('/'));
      return listFolder(String(a.path), { claims: (n) => allDescriptors().some((k) => names(k, n)) || plugins.namesFile(n, trustedFolders()) || !!plugins.folderPluginNaming(n), binary: (head) => core('looks_binary', {}, head) as boolean });
    },
    watch_folder: () => null,
    // the folder's shared views, read again each time they are asked for (yours are in the settings this browser keeps)
    shared_views: (a) => readViews(String(a.folder)),
    // the folder's .tlmbench/, read through its handle (D-brow-10): categories, widgets and icons as the app takes them, its
    // decoders/ as descriptors, its recipes and its check sets. Never written: a browser tab has no Share
    // the import dialog (owner, Dec 14: D-brow-12), with its choices kept in this browser
    import_inspect: async (a) => Promise.all((a.paths as string[]).map((p) => inspectForImport(p))),
    profile_save: async (a) => {
      const header = a.header as string[];
      core('profile_check', { profile: a.profile });
      keepProfiles([...savedProfiles().filter((x) => !sameHeader(x.header, header)), { header, profile: a.profile }]);
      return null;
    },
    profile_list: async () => savedProfiles(),
    // Reset app…: what this browser keeps of what the app's cache holds (import profiles, recipes, check sets, alignments, events)
    reset_app: async (a) => {
      if ((a.kinds as string[]).includes('profiles')) localStorage.removeItem(PROFILES);
      if ((a.kinds as string[]).includes('recipes')) localStorage.removeItem(RECIPES);
      if ((a.kinds as string[]).includes('checks')) forgetSets();
      if ((a.kinds as string[]).includes('alignments')) forgetMaps();
      if ((a.kinds as string[]).includes('events')) forgetEvents();
      if ((a.kinds as string[]).includes('reports')) await forgetReports();
      return null;
    },
    profile_delete: async (a) => {
      keepProfiles(savedProfiles().filter((x) => !sameHeader(x.header, a.header as string[])));
      return null;
    },
    config_use: async (a) => {
      const folder = typeof a.folder === 'string' ? a.folder : '';
      const c = await readShared(folder);
      if (!c) return { dir: null, from: { categories: [], widgets: [], icons: [] }, recipes: [], checks: [], problems: [], writable: false };
      return { dir: `${folder}/.tlmbench`, from: c.from, recipes: sharedRecipes.map((r) => r.name), checks: checks.folderNames(), problems: [], writable: false };
    },
    cache_info: async () => {
      const dir = await cacheDir();
      let bytes = 0;
      let n = 0;
      if (dir) for await (const [, h] of (dir as unknown as { entries(): AsyncIterable<[string, FileSystemHandle]> }).entries()) if (h.kind === 'file') (n++, (bytes += (await (h as FileSystemFileHandle).getFile()).size));
      return { bytes, files: n, root: 'this browser' };
    },
    cache_clear: async () => {
      const root = await navigator.storage.getDirectory();
      await root.removeEntry(CACHE_DIR, { recursive: true }).catch(() => {});
      localStorage.removeItem(MANIFEST);
      localStorage.removeItem(HEADERS);
      return 0;
    },
  };

  const internals = installInternals(commands, location.search.includes('debug'));
  callbacks = internals.callbacks;

  // files dropped on the page open as they do in the app (the app listens for the window's drop event)
  const over = (e: DragEvent) => e.dataTransfer?.types.includes('Files');
  window.addEventListener('dragenter', (e) => over(e) && (e.preventDefault(), internals.emit('tauri://drag-enter', { paths: [], position: { x: e.clientX, y: e.clientY } })));
  window.addEventListener('dragover', (e) => over(e) && (e.preventDefault(), internals.emit('tauri://drag-over', { position: { x: e.clientX, y: e.clientY } })));
  window.addEventListener('dragleave', (e) => over(e) && internals.emit('tauri://drag-leave', {}));
  window.addEventListener('drop', (e) => {
    if (!over(e)) return;
    e.preventDefault();
    const paths = register(files, [...(e.dataTransfer?.files ?? [])]);
    internals.emit('tauri://drag-drop', { paths, position: { x: e.clientX, y: e.clientY } });
  });
  (window as unknown as { __tlmBrowserOnly: unknown }).__tlmBrowserOnly = { add: (list: File[]) => register(files, list), capMemory };
}
