// The viewer: the UI over an export folder instead of the app's core. The app's commands are answered by the core
// compiled to WASM (crates/web) over the data the export holds, fetched as static files: `export.json`, then each
// file's times, pyramids and raw chunks (design: Export to HTML). Installed before anything calls `invoke`.
//
// A viewer opens its files itself (the export names them), shows the layout it was exported with, and can't import,
// edit layouts, rules or checks, or make derived channels.

import { type Commands, installInternals, loadCore, stubs, TABLE_COMMANDS, tableChannels } from './wasmcore';

type Handler = (data: unknown) => void;

interface ExportChannel {
  index: number;
  name: string;
  raw: boolean;
  /** `[first sample, samples]` per file `c<n>.<j>.bin`: every sample (Full), or the windows (Light). */
  raw_chunks: [number, number][];
  pyramid: { first_level: number; levels: number[] };
}
interface ExportFile {
  k: number;
  name: string;
  path: string;
  samples: number;
  chunk: number;
  time: { kind: 'rate' | 'column'; chunks?: number };
  t_first: string | null;
  t_last: string | null;
  channels: ExportChannel[];
}
export interface Manifest {
  format: string;
  version: number;
  report: { mode: 'full' | 'light'; trimmed: boolean; bytes: number; budget: number };
  files: ExportFile[];
  layout: unknown;
  events: { file: number; events: unknown[] }[];
  checks: { file: number; set: { name: string }; result: unknown; events: unknown[]; t_first: string }[];
  widgets?: unknown[];
  /** How the viewer draws, as it was exported: gaps broken or connected, the channels' limits, looks and value labels by
   * name, and whether it opens locked (it does unless this says false). */
  display?: { locked?: boolean; gap_lines?: 'break' | 'connect'; limits?: Record<string, unknown>; channels?: Record<string, unknown>; labels?: Record<string, unknown> } | null;
  /** Several files: each file after the first with the map from its clock to the shared timeline. */
  group?: { slots: { file: number; method: string; seconds: number; channel: string; plugin: string; params: string; locked: boolean; knots: [string, string][]; pairs: [number, number][] }[] } | null;
  /** BLAKE3 (hex) of every data file, by its path in the export. */
  checksums: Record<string, string>;
}

/** What the page knows of the export, for the shell (title, the checks summary, the mode label). */
export const viewer = { manifest: null as Manifest | null };

export const EXPORT_PREFIX = 'export://f';

/** The files of a one-file export: base64 by path, put in the page by `tlmbench export html --single-file`. A page opened
 * from `file://` can't fetch the core or the data, so it carries them. */
const embedded = (): Record<string, string> | undefined => (window as unknown as { __tlmFiles?: Record<string, string> }).__tlmFiles;

function unbase64(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** What the page says when it can't load its export. A folder export opened from `file://` can't: the browser refuses to
 * fetch the core and the data from there, so it needs a web server (any static host, or `python3 -m http.server` in the
 * folder), or a one-file export. */
export function explainLoadFailure(e: unknown): string {
  if (location.protocol === 'file:')
    return 'This export needs a web server: a browser won\u2019t load the data beside a page opened from a file. Run python3 -m http.server --directory with this folder and open http://localhost:8000, or export it as One file (tlmbench export html --single-file), which opens from anywhere.';
  return `This export couldn\u2019t be loaded: ${e instanceof Error ? e.message : String(e)}`;
}

export async function installViewerCore(): Promise<void> {
  const files = embedded();
  // a one-file export asks for nothing, and in a notebook's frame (Python's show()) the page may have no address of its own
  const base = files ? '' : new URL('.', document.baseURI).href;
  const get = async (path: string): Promise<{ json(): Promise<unknown>; arrayBuffer(): Promise<ArrayBuffer> }> => {
    if (files) {
      const b64 = files[path];
      if (b64 === undefined) throw new Error(`${path}: not in this file`);
      const bytes = unbase64(b64);
      return { json: async () => JSON.parse(new TextDecoder().decode(bytes)), arrayBuffer: async () => bytes.buffer as ArrayBuffer };
    }
    const r = await fetch(new URL(path, base));
    if (!r.ok) throw new Error(`${path}: ${r.status}`);
    return r;
  };
  const manifest = (await (await get('export.json')).json()) as Manifest;
  viewer.manifest = manifest;
  // the header's "Read-only view" with where it came from (owner decision 6): the files, when, which version
  const m = manifest as Manifest & { provenance?: { created?: number; core_version?: string }; tool?: { name?: string; version?: string } };
  (globalThis as { __tlmViewerInfo?: unknown }).__tlmViewerInfo = { files: manifest.files.map((f) => f.name), created: m.provenance?.created ?? null, version: m.tool?.version ?? m.provenance?.core_version ?? '' };
  const core = await loadCore(files ? unbase64(files['tlmbench_web.wasm'] ?? '') : new URL('tlmbench_web.wasm', base).href);
  const fetched = async (path: string) => new Uint8Array(await (await get(path)).arrayBuffer());
  /** A data file, checked against the export's checksum before anything uses it: a truncated upload or a stale cached
   * chunk shows an error, never data. */
  const bytes = async (path: string) => {
    const b = await fetched(path);
    const want = manifest.checksums?.[path];
    if (!want) throw new Error(`${path}: the export has no checksum for it`);
    const got = core('hash', {}, b) as string;
    if (got !== want) throw new Error(`${path}: doesn't match the export (the file is damaged or from another export)`);
    return b;
  };

  // the internals are installed below; the channel callbacks `open` reports progress through live there
  let callbacks: Map<number, (d: unknown) => void> = new Map();

  /** Per file, per channel: resolves once its raw samples are in the core (at once for a channel that keeps none). */
  const rawReady = new Map<number, Promise<void>[]>();
  const waitRaw = async (file: unknown, channels: unknown) => {
    const want = channels as number[];
    const direct = rawReady.get(Number(file));
    if (direct) return void (await Promise.all(want.map((c) => direct[c])));
    // a tab of several files: each channel waits for its own file's raw samples
    let slots: { file: number; first: number; count: number }[] = [];
    try {
      slots = ((core('group_state', { group: file }) as { slots?: typeof slots }).slots ?? []) as typeof slots;
    } catch {
      return;
    }
    await Promise.all(want.map((c) => { const s = slots.find((x) => c >= x.first && c < x.first + x.count); return s ? rawReady.get(s.file)?.[c - s.first] : undefined; }));
  };

  /** The sample the last view was centred on (file k's), so the raw windows nearest it load first. */
  const looked = new Map<number, { t0: string; t1: string }>();
  const viewMid = (f: ExportFile) => {
    const v = looked.get(f.k);
    if (!v || !f.t_first || !f.t_last) return 0;
    // times are nanoseconds past 2^53: take the differences as BigInts first
    const span = Number(BigInt(f.t_last) - BigInt(f.t_first));
    if (!(span > 0)) return 0;
    const mid = Number((BigInt(v.t0) + BigInt(v.t1)) / 2n - BigInt(f.t_first));
    return Math.max(0, Math.min(f.samples, ((mid / span) * f.samples) | 0));
  };

  /** Loads file k: times and pyramids first (the view opens on them), then the raw chunks, reporting progress. */
  async function openFile(k: number, progress: Handler | null) {
    const f = manifest.files[k];
    if (!f) throw new Error('that file is not in this export');
    const opened0 = core('open_export', { file: f }) as { status: unknown };
    void opened0;
    const dir = `data/f${k}/`;
    if (f.time.kind === 'column') {
      const parts = await Promise.all(Array.from({ length: f.time.chunks ?? 0 }, (_, j) => bytes(`${dir}t.${j}.bin`)));
      for (const p of parts) core('put_times', { file: k }, p);
    }
    await Promise.all(
      f.channels.map(async (c, i) => {
        const pyr = await bytes(`${dir}c${c.index}.pyr.bin`);
        core('put_pyr', { file: k, chan: i, levels: c.pyramid.levels, first_level: c.pyramid.first_level }, pyr);
      }),
    );
    const opened = core('opened', { file: k }) as Record<string, unknown>;
    // what reads a channel's raw samples (a table, a value at a cursor, exact stats) waits for them: a missing sample is never
    // shown for one that is merely not here yet
    const gates = f.channels.map(() => {
      let ok!: () => void;
      let no!: (e: unknown) => void;
      const p = new Promise<void>((res, rej) => ((ok = res), (no = rej)));
      p.catch(() => {});
      return { p, ok, no };
    });
    rawReady.set(k, gates.map((g, i) => (f.channels[i].raw ? g.p : Promise.resolve())));
    const wanted = f.channels.flatMap((c, i) => (c.raw_chunks ?? []).map(([start, len], j) => ({ i, j, c, start, len })));
    const total = wanted.reduce((n, w) => n + w.len, 0);
    if (!wanted.length) return opened;
    // the raw chunks arrive in the background; the view draws from the pyramid until a channel is whole
    const send = (done: number, error: string | null = null) => (location.search.includes('debug') && console.log('progress', done, total, error), progress?.({ message: { done, total, builtUntil: null, error }, index: sent++ }));
    let sent = 0;
    // after the reply has been taken: a progress message that comes first would be overwritten by it
    setTimeout(() => void (async () => {
      let done = 0;
      try {
        // nearest the view first, then outward, a few at a time; a channel's gate opens when all its chunks are in
        const left = wanted.map((w) => ({ ...w, got: false }));
        const remaining = f.channels.map((c) => (c.raw_chunks ?? []).length);
        f.channels.forEach((_c, i) => remaining[i] === 0 && gates[i].ok());
        const next = () => {
          const mid = viewMid(f);
          let best = -1;
          let bestD = Infinity;
          left.forEach((w, n) => {
            if (w.got) return;
            const d = Math.abs(w.start + w.len / 2 - mid);
            if (d < bestD) [best, bestD] = [n, d];
          });
          if (best >= 0) left[best].got = true;
          return best >= 0 ? left[best] : null;
        };
        const worker = async () => {
          for (let w = next(); w; w = next()) {
            const b = await bytes(`${dir}c${w.c.index}.${w.j}.bin`);
            core('put_raw', { file: k, chan: w.i, start: w.start }, b);
            done += b.length / 8;
            send(done);
            if (--remaining[w.i] === 0) gates[w.i].ok();
          }
        };
        await Promise.all([worker(), worker(), worker()]);
        send(total);
        (window as unknown as { __tlmViewerLoaded?: boolean }).__tlmViewerLoaded = true;
      } catch (e) {
        gates.forEach((g) => g.no(e));
        send(0, String(e));
      }
    })(), 30);
    return { ...opened, status: { state: 'building', done: 0, total } };
  }

  const commands: Commands = {
    ...stubs,
    launch: () => ({ file: null, gate: null, gateMode: null, gateSeconds: null, gateStamp: null }),
    // what the page does on its own once the app is up (see app.ts, `viewerBoot`)
    viewer_boot: () => ({ files: manifest.files.map((f) => `${EXPORT_PREFIX}${f.k}`), layout: manifest.layout, events: manifest.events, checks: manifest.checks, report: manifest.report, widgets: manifest.widgets ?? [], display: manifest.display ?? null }),
    open: (a) => {
      const path = String(a.path);
      if (!path.startsWith(EXPORT_PREFIX)) throw new Error('A viewer opens only what its export holds.');
      const ch = a.progress as { id?: number } | string | undefined;
      const id = typeof ch === 'string' ? Number(ch.replace('__CHANNEL__:', '')) : ch?.id;
      return openFile(Number(path.slice(EXPORT_PREFIX.length)), id != null ? (callbacks.get(id) ?? null) : null);
    },
    close: (a) => core('close', { file: a.file }),
    view: (a) => {
      const es = (a.entries as { t0: string; t1: string }[] | undefined) ?? [];
      if (es.length) looked.set(Number(a.file), { t0: es[0].t0, t1: es[0].t1 });
      const r = core('view', a);
      // Gate 5 measures the open from the navigation to the first chart view
      (window as unknown as { __tlmFirstView?: number }).__tlmFirstView ??= performance.now();
      return r;
    },
    values_at: async (a) => (await waitRaw(a.file, a.channels), core('values_at', a)),
    stats: async (a) => (await waitRaw(a.file, a.channels), core('stats', a)),
    // the alignment each file after the first was exported with, as the app reads a saved one
    timemap_find: (a) => manifest.group?.slots.find((s) => s.file === Number(a.file)) ?? null,
    timemap_save: () => null,
    group_set: (a) => core('group_set', a),
    group_state: (a) => core('group_state', a),
    group_map: (a) => core('group_map', a),
    rows: async (a) => (await waitRaw(a.file, a.channels), core('rows', a)),
    // table sort and filter, while locked too (D-ui-62): they were missing, so a table's sort and filter did nothing
    ...Object.fromEntries(TABLE_COMMANDS.map((c) => [c, (a: Record<string, unknown>) => core(c, a)])),
    table_query: async (a) => (await waitRaw(a.file, tableChannels(a)), core('table_query', a)),
    table_summary: async (a) => (await waitRaw(a.file, [a.channel]), core('table_summary', a)),
    table_mask: async (a) => (await waitRaw(a.file, tableChannels(a)), core('table_mask', a)),
    xy_points: async (a) => (await waitRaw(a.file, [(a.ask as { x: number }).x, ...(a.ask as { ys: number[] }).ys]), core('xy_points', a)),
    spectrum: async (a) => (await waitRaw(a.file, a.channels), core('spectrum', a)),
    spectrogram: async (a) => (await waitRaw(a.file, [a.channel]), core('spectrogram', a)),
    widgets_frame: async (a) => (await waitRaw(a.file, (a.widgets as { channel: number }[]).map((w) => w.channel)), core('widgets_frame', a)),
    events_list: (a) => (manifest.events.find((e) => e.file === Number(a.file) - 0)?.events ?? []),
    // the check sets the export ran, and their results as the app's Checks pane reads them
    check_sets_list: () => [...new Map(manifest.checks.map((c) => [c.set.name, { ...c.set, runs_on_any_file: true }])).values()],
    checks_run: (a) => manifest.checks.filter((c) => c.file === Number(a.file) && (a.sets as string[]).includes(c.set.name)).map((c) => ({ set: c.set.name, result: c.result, events: c.events, t_first: c.t_first })),
  };

  callbacks = installInternals(commands, location.search.includes('debug')).callbacks;
  (window as unknown as Record<string, unknown>).__tlmViewer = true;
}
