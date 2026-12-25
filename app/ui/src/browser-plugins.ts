// Browser-only mode's plugins (ledger D-brow-09): WASM decoders, payload decoders and alignment estimators you add to this browser (kept in its private storage)
// and the open folder's `.tlmbench/plugins/` (they load once you trust the folder, as in the app). Each call runs in a Worker
// of its own (browser-plugin-worker.ts) with the app's limits: no files or network, 1 GiB of memory, 30 s for a call (an estimator: 256 MB and 2 s); a
// Worker that runs past it is ended. Native plugins can't run in a browser: they are listed as needing the app.

import type { EstimateReply, Lent, PayloadWork, PluginJob, PluginKind, PluginReply } from './browser-plugin-worker';
import type { PluginChoice, PluginField, PluginNeeds, PluginRow } from './plugins.svelte';

const STORE = 'tlmbench.plugins';
const DIR = 'tlmbench-plugins';
/** The app's decoder limits (crates/plugin/src/wasm.rs `Limits::DECODER`). */
const LIMITS = { cpuMs: 30_000, maxPages: (1 << 30) / 65536 };
/** An alignment estimator's (`Limits::ESTIMATOR`): its clock starts once the plugin is loaded, which may take longer. */
const ESTIMATOR = { cpuMs: 2_000, maxPages: (256 << 20) / 65536 };
const limits = (job: string) => ({ ...LIMITS, ...(job === 'needs' || job === 'estimate' ? ESTIMATOR : {}), ...((globalThis as { __tlmPluginLimits?: Partial<typeof LIMITS> }).__tlmPluginLimits ?? {}) });
export const NATIVE = /\.(dylib|so|dll)$/i;

interface About {
  name: string;
  version: string;
  description?: string;
  files: string[];
  /** Files and settings it asks for besides the recording. */
  needs?: PluginNeeds;
}
/** A plugin this page can run: added to this browser, or from the open folder (`folder`). */
export interface WasmPlugin {
  id: string;
  file: string;
  about: About;
  is: PluginKind;
  folder: string | null;
  bytes: () => Promise<ArrayBuffer>;
}

const digest = async (b: ArrayBuffer) => [...new Uint8Array(await crypto.subtle.digest('SHA-256', b))].slice(0, 16).map((x) => x.toString(16).padStart(2, '0')).join('');

/** Runs one job in a Worker of its own, ended when a call runs past the CPU limit (each chunk restarts the clock). */
function run(job: Omit<PluginJob, 'maxPages'>, onProgress?: (rows: number) => void): Promise<PluginReply> {
  const lim = limits(job.op);
  return new Promise((done) => {
    const w = new Worker(new URL('./browser-plugin-worker.ts', import.meta.url), { type: 'module' });
    let timer = 0;
    const arm = (ms = lim.cpuMs) => {
      clearTimeout(timer);
      timer = window.setTimeout(() => {
        w.terminate();
        done({ kind: 'error', error: `it ran for more than ${Math.round(lim.cpuMs / 1000)} s and was stopped` });
      }, ms);
    };
    w.onmessage = (e: MessageEvent<PluginReply>) => {
      if (e.data.kind === 'progress') return (arm(), onProgress?.(e.data.rows));
      clearTimeout(timer);
      w.terminate();
      done(e.data);
    };
    w.onerror = (e) => {
      clearTimeout(timer);
      w.terminate();
      done({ kind: 'error', error: e.message || 'the plugin failed' });
    };
    arm(Math.max(lim.cpuMs, LIMITS.cpuMs));
    w.postMessage({ ...job, maxPages: lim.maxPages });
  });
}

// ---------- the plugins added to this browser ----------

interface Kept {
  id: string;
  file: string;
  about: About;
  /** What it is (one added before alignment plugins were: a decoder or payload plugin, tried as either). */
  is?: PluginKind;
}
const kept = (): Kept[] => {
  try {
    return JSON.parse(localStorage.getItem(STORE) ?? '[]') as Kept[];
  } catch {
    return [];
  }
};
async function dir(): Promise<FileSystemDirectoryHandle> {
  return (await navigator.storage.getDirectory()).getDirectoryHandle(DIR, { create: true });
}
const own = (): WasmPlugin[] =>
  kept().map((k) => ({ ...k, is: k.is ?? 'decoder', folder: null, bytes: async () => (await (await (await dir()).getFileHandle(`${k.id}.wasm`)).getFile()).arrayBuffer() }));

/** Add plugin…: asks the plugin for its name and file patterns (in the sandbox), then keeps it in this browser. */
export async function addPlugin(f: File): Promise<string> {
  if (NATIVE.test(f.name)) throw new Error('Native plugins need the app: a browser tab runs WASM plugins only.');
  const bytes = await f.arrayBuffer();
  const id = await digest(bytes);
  const r = await run({ op: 'about', wasm: bytes, id });
  if (r.kind !== 'about') throw new Error(`${f.name} isn't a plugin this page can run: ${r.kind === 'error' ? r.error : 'no answer'}`);
  const w = await (await (await dir()).getFileHandle(`${id}.wasm`, { create: true })).createWritable();
  await w.write(bytes);
  await w.close();
  localStorage.setItem(STORE, JSON.stringify([...kept().filter((k) => k.id !== id && k.file !== f.name), { id, file: f.name, about: r.about, is: r.is }]));
  return r.about.name;
}

export async function removePlugin(file: string): Promise<void> {
  const k = kept().find((x) => x.file === file);
  if (!k) return;
  localStorage.setItem(STORE, JSON.stringify(kept().filter((x) => x.file !== file)));
  await (await dir()).removeEntry(`${k.id}.wasm`).catch(() => {});
}

// ---------- what a plugin asks for: files and settings (the app's crates/decode/src/companion.rs) ----------

const CHOICES = 'tlmbench.pluginChoices';
/** The largest companion file read, as the app's. */
const MAX_FILE = 64 << 20;
/** What was chosen, by plugin: a setting's value by key, a file's name by id (its bytes are in the private storage). */
const choices = (): Record<string, PluginChoice> => {
  try {
    return JSON.parse(localStorage.getItem(CHOICES) ?? '{}') as Record<string, PluginChoice>;
  } catch {
    return {};
  }
};
/** A folder's plugin has choices of its own, never those made for yours of the same name. */
const choiceKey = (name: string, folder: string | null) => (folder ? `${name}@${folder}` : name);
const chosenName = async (key: string, id: string) => `file-${await digest(new TextEncoder().encode(`${key}\u0000${id}`).buffer as ArrayBuffer)}`;

/** Keeps what was chosen; `fileOf` gives the file picked at a path (one kept already is named by its name alone). */
export async function choose(key: string, choice: PluginChoice, fileOf: (path: string) => File | undefined): Promise<void> {
  const was = choices()[key]?.files ?? {};
  const now: Record<string, string> = {};
  for (const [id, path] of Object.entries(choice.files ?? {})) {
    const f = fileOf(path);
    if (f) {
      if (f.size > MAX_FILE) throw new Error(`${f.name} is over 64 MB: a plugin's file can't be that big`);
      const w = await (await (await dir()).getFileHandle(await chosenName(key, id), { create: true })).createWritable();
      await w.write(f);
      await w.close();
      now[id] = f.name;
    } else if (was[id] === path) now[id] = path;
  }
  for (const id of Object.keys(was)) if (!(id in now)) await (await dir()).removeEntry(await chosenName(key, id)).catch(() => {});
  const mine = choice.mine ?? [];
  const all = { ...choices(), [key]: { settings: choice.settings ?? {}, files: now, ...(mine.length ? { mine } : {}) } };
  if (!Object.keys(all[key].settings!).length && !Object.keys(now).length && !mine.length) delete all[key];
  localStorage.setItem(CHOICES, JSON.stringify(all));
}

function checkValue(f: PluginField, v: string, where: string): void {
  const ok = f.kind === 'number' ? v.trim() !== '' && Number.isFinite(Number(v)) : f.kind === 'toggle' ? v === 'true' || v === 'false' : f.kind === 'choice' ? !!f.choices?.includes(v) : true;
  if (!ok) throw new Error(`its setting ${f.label} can't be "${v}" (${where})`);
}

/** Finds a file by its name or pattern beside the recording and in the folder's `.tlmbench/decoders/`. */
export type Beside = (name: string) => Promise<File | null>;
/** What there is around a recording: its files, and the settings its folder's `.tlmbench/` (`dir`) shares, by plugin. */
export interface Around {
  beside: Beside;
  dir?: string;
  settings?: Record<string, Record<string, string>>;
}

/** What a plugin is lent for one recording: its files (the folder's first, then the one chosen in Settings) and settings.
 *  `named` is the companion file a descriptor names. */
async function lend(p: WasmPlugin, named: string | null, { beside, dir: tlm, settings: theirs }: Around): Promise<Lent> {
  const needs = p.about.needs ?? { files: [], settings: [] };
  const key = choiceKey(p.about.name, p.folder);
  const chosen = choices()[key] ?? {};
  const wanted = [...(named ? [{ id: 'companion', name: named, label: '', required: true }] : []), ...needs.files.filter((f) => !named || f.id !== 'companion')];
  const out: Lent = { files: [], settings: {} };
  for (const w of wanted) {
    let f = w.name ? await beside(w.name) : null;
    let name = f?.name;
    if (!f && chosen.files?.[w.id]) {
      f = await (await (await dir()).getFileHandle(await chosenName(key, w.id))).getFile().catch(() => null);
      name = chosen.files[w.id];
    }
    if (f && f.size > MAX_FILE) throw new Error(`${p.about.name}: the companion file ${name} is over 64 MB`);
    if (f) out.files.push({ id: w.id, name: name!, bytes: await f.arrayBuffer() });
    else if (w.required) throw new Error(`${p.about.name}: it needs ${w.name ? `the companion file "${w.name}": open the folder that holds it beside the recording, or choose it` : `a file you choose: ${w.label}`} in Settings › Plugins`);
  }
  for (const s of needs.settings) {
    // the folder's come first, as in the app, unless you set them aside; never a personal one
    const f = theirs?.[p.about.name];
    const shared = !s.personal && f && Object.hasOwn(f, s.key) && !chosen.mine?.includes(tlm ?? '') ? f[s.key] : undefined;
    const v = shared ?? chosen.settings?.[s.key] ?? s.default;
    checkValue(s, v, shared != null ? "the folder's .tlmbench/plugin-settings/" : 'Settings › Plugins');
    out.settings[s.key] = v;
  }
  return out;
}

/** What it adds to a decode's key in the page's storage ('' when it was lent nothing), and the notes it leaves. */
async function lentKey(l: Lent): Promise<string> {
  if (!l.files.length && !Object.keys(l.settings).length) return '';
  const parts = await Promise.all(l.files.map(async (f) => [f.id, f.name, await digest(f.bytes)]));
  return digest(new TextEncoder().encode(JSON.stringify([parts, Object.entries(l.settings).sort()])).buffer as ArrayBuffer);
}

/** A plugin ready for one recording: what it was lent, and that as part of the decode's key. */
export interface Ready {
  plugin: WasmPlugin;
  lent: Lent;
  key: string;
}
export async function ready(p: WasmPlugin, named: string | null, around: Around): Promise<Ready> {
  const lent = await lend(p, named, around);
  return { plugin: p, lent, key: await lentKey(lent) };
}

/** A descriptor's payload plugin by its name (yours, or the open folder's once trusted), ready for one recording. */
export async function payloadReady(name: string, named: string | null, trusted: string[], around: Around): Promise<Ready> {
  const p = (await runnable(trusted)).find((x) => x.about.name === name);
  if (!p) throw new Error(`its descriptor names the payload plugin "${name}": add it in Settings › Plugins`);
  return ready(p, named, around);
}

// ---------- the open folder's .tlmbench/plugins/ ----------

let shared: { folder: string; wasm: { file: string; bytes: ArrayBuffer }[]; native: string[] } = { folder: '', wasm: [], native: [] };
const sharedAbout = new Map<string, { about: About; is: PluginKind } | { error: string }>();
/** The open folder's plugins as described, for finding the files they name without waiting. */
let sharedKnown: About[] = [];

/** The open folder's plugins (read through its handle), described in the sandbox once each. */
export async function setShared(folder: string, wasm: { file: string; bytes: ArrayBuffer }[], native: string[]): Promise<void> {
  shared = { folder, wasm, native };
  for (const p of wasm) {
    const id = await digest(p.bytes);
    if (sharedAbout.has(id)) continue;
    const r = await run({ op: 'about', wasm: p.bytes, id });
    sharedAbout.set(id, r.kind === 'about' ? { about: r.about, is: r.is } : { error: r.kind === 'error' ? r.error : 'no answer' });
  }
  const abouts = await Promise.all(wasm.map(async (p) => sharedAbout.get(await digest(p.bytes))));
  sharedKnown = abouts.flatMap((a) => (a && 'about' in a ? [a.about] : []));
}

/** Every WASM plugin that may run: yours, then the folder's when it is trusted. */
async function runnable(trusted: string[]): Promise<WasmPlugin[]> {
  const out = own();
  const pluginsDir = `${shared.folder}/.tlmbench/plugins`;
  if (shared.folder && trusted.includes(pluginsDir)) {
    for (const p of shared.wasm) {
      const id = await digest(p.bytes);
      const a = sharedAbout.get(id);
      if (a && 'about' in a) out.push({ id, file: p.file, ...a, folder: pluginsDir, bytes: async () => p.bytes });
    }
  }
  return out;
}

/** What a row says of a plugin's files and settings (nothing for one that asks for none). */
const asks = (a: About, folder: string | null): Partial<PluginRow> => {
  const key = choiceKey(a.name, folder);
  return a.needs ? { needs: a.needs, choice: choices()[key] ?? {}, choice_key: key } : {};
};

/** What Settings › Plugins lists, as the app's `plugins_list` gives it. */
export async function rows(trusted: string[]): Promise<PluginRow[]> {
  const out: PluginRow[] = own().map((p) => ({ file: p.file, path: `browser://plugins/${p.file}`, tier: 'wasm', kind: p.is, name: p.about.name, version: p.about.version, description: p.about.description ?? null, shared: false, folder: null, status: { state: 'loaded' }, ...asks(p.about, null) }));
  const pluginsDir = `${shared.folder}/.tlmbench/plugins`;
  for (const p of shared.wasm) {
    const a = sharedAbout.get(await digest(p.bytes));
    const ok = a && 'about' in a ? a : null;
    out.push({
      file: p.file,
      path: `${pluginsDir}/${p.file}`,
      tier: 'wasm',
      kind: ok?.is ?? 'decoder',
      name: ok?.about.name ?? p.file,
      version: ok?.about.version ?? null,
      description: ok?.about.description ?? null,
      shared: true,
      folder: pluginsDir,
      ...(ok && trusted.includes(pluginsDir) ? asks(ok.about, pluginsDir) : {}),
      status: !ok ? { state: 'failed', why: a && 'error' in a ? a.error : 'not read yet' } : trusted.includes(pluginsDir) ? { state: 'loaded' } : { state: 'untrusted' },
    });
  }
  // a native plugin can't run in a tab: listed, saying so
  for (const n of shared.native) out.push({ file: n, path: `${pluginsDir}/${n}`, tier: 'native', kind: 'decoder', name: n, version: null, description: null, shared: true, folder: pluginsDir, status: { state: 'failed', why: 'Native plugins need the app: a browser tab runs WASM plugins only.' } });
  return out;
}

const named = (p: WasmPlugin, name: string) => p.about.files.some((g) => matches(g, name));
function matches(pattern: string, name: string): boolean {
  const re = new RegExp(`^${pattern.split('*').map((s) => s.replace(/[.+?^${}()|[\]\\]/g, '\\$&')).join('.*')}$`);
  return re.test(name);
}

/** Whether a plugin's file patterns name this file (Explorer lists such a file as openable): yours, or the open folder's
 *  once it is trusted. */
export const namesFile = (name: string, trusted: string[]): boolean =>
  own().some((p) => named(p, name)) || (!!shared.folder && trusted.includes(`${shared.folder}/.tlmbench/plugins`) && sharedKnown.some((a) => a.files.some((g) => matches(g, name))));

/** The open folder's plugin whose patterns name a file, trusted or not (opening one that waits for trust says so). */
export const folderPluginNaming = (name: string): string | null => sharedKnown.find((a) => a.files.some((g) => matches(g, name)))?.name ?? null;

/** The first plugin that claims a file, as the app asks them: its patterns, then its own sniff of the first bytes. */
export async function claim(f: File, trusted: string[]): Promise<WasmPlugin | null> {
  const list = (await runnable(trusted)).filter((p) => p.is === 'decoder');
  if (!list.length) return null;
  const byName = list.find((p) => named(p, f.name));
  if (byName) return byName;
  const head = new Uint8Array(await f.slice(0, 4096).arrayBuffer());
  for (const p of list) {
    const r = await run({ op: 'sniff', wasm: await p.bytes(), id: p.id, head, name: f.name });
    if (r.kind === 'sniff' && r.yes) return p;
  }
  return null;
}

/** Runs a descriptor's payload plugin on what the page's core
 *  listed (`payload_requests`, D-ingest-09): a packet type's rows, or the plugin fields' values. */
export async function payloadRun({ plugin: p, lent }: Ready, work: PayloadWork, onProgress?: (rows: number) => void): Promise<PluginReply> {
  const r = await run({ op: 'payload', wasm: await p.bytes(), id: p.id, payload: work, lent }, onProgress);
  if (r.kind === 'error') throw new Error(`${p.about.name}: ${r.error}`);
  return r;
}

/** An alignment estimator plugin by its name: the channels it asks for with these parameters. */
export async function estimatorNeeds(name: string, params: string, trusted: string[]): Promise<string[]> {
  const r = await estimator(name, { op: 'needs', params }, trusted);
  return r.kind === 'needs' ? r.channels : [];
}

/** Runs an alignment estimator plugin on what the page's core listed for it (`align_plugin_input`). */
export async function estimatorRun(name: string, params: string, series: ArrayBuffer, trusted: string[]): Promise<EstimateReply> {
  const r = await estimator(name, { op: 'estimate', params, series }, trusted);
  if (r.kind !== 'estimate') throw new Error(`${name}: no answer`);
  return r.estimate;
}

async function estimator(name: string, job: Pick<PluginJob, 'op' | 'params' | 'series'>, trusted: string[]): Promise<PluginReply> {
  const p = (await runnable(trusted)).find((x) => x.is === 'estimator' && x.about.name === name);
  if (!p) throw new Error(`No alignment plugin named ${name} (Settings › Plugins lists them)`);
  const r = await run({ ...job, wasm: await p.bytes(), id: p.id });
  if (r.kind === 'error') throw new Error(`${name}: ${r.error}`);
  return r;
}

/** Decodes a file through a plugin: what the page's core loads (`import_columns`). */
export async function decode({ plugin: p, lent }: Ready, f: File, onProgress?: (rows: number) => void): Promise<{ meta: Record<string, unknown>; bin: ArrayBuffer }> {
  const r = await run({ op: 'decode', wasm: await p.bytes(), id: p.id, file: f, name: f.name, lent }, onProgress);
  if (r.kind === 'decoded') return { meta: r.meta, bin: r.bin };
  throw new Error(`${p.about.name}: ${r.kind === 'error' ? r.error : 'no answer'}`);
}
