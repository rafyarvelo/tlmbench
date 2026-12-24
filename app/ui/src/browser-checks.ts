// Rules and checks in browser-only mode. The page's core (crates/web) runs the app's own code over the file's samples, so a set
// gives here the verdicts it gives in the app. It runs in a Worker with a core of its own, which is given only the channels a
// set reads, a stretch at a time, so the page keeps drawing while a big file is checked; where the browser has no Worker the
// page's core runs them. Your sets are kept in this browser, a folder's own are read with it and never written, and results
// last as long as the tab does (the app keeps its own in the cache).
//
// Imports only types, so a test runs it without a browser (tests/t_browserchecksdrive.mjs).
import type { CheckSet, Check, Outcome, SetResult } from './checks.svelte';
import type { Commands, Core } from './wasmcore';

const SETS = 'tlmbench.checkSets';
/** Samples handed to the Worker at a time: 2 MB of a channel, a few milliseconds of the page. */
const STEP = 1 << 18;
/** The Worker and the samples it holds go after this long without a check. */
const IDLE_MS = 60_000;
/** Sets' results kept for files looked at again. */
const KEEP = 64;
/** A folder run reads files together only up to this much of them; a bigger one goes alone. */
const TOGETHER = 256 << 20;
const STOPPED = 'the check stopped, most likely because the tab ran out of memory. The app can check a file this big.';

export type CheckRun = { set: string; result: SetResult; events: unknown[]; t_first: string };
type Call = (cmd: string, args: unknown, bin?: ArrayBuffer) => Promise<unknown>;

/** What a Worker is to this file (a test gives its own). */
export interface WorkerLike {
  postMessage(m: unknown, move?: Transferable[]): void;
  terminate(): void;
  onmessage: ((e: MessageEvent) => void) | null;
  onerror: ((e: ErrorEvent) => void) | null;
}

/** A core in a Worker. */
export interface FarCore {
  call: Call;
  end(): void;
}

/** Starts a core in a Worker; null where the browser gives none, or it can't load. */
export function farCore(spawn: () => WorkerLike, wasm: string): Promise<FarCore | null> {
  let w: WorkerLike;
  try {
    w = spawn();
  } catch {
    return Promise.resolve(null);
  }
  const waiting = new Map<number, { done(v: unknown): void; fail(e: Error): void }>();
  let next = 0;
  let over = false;
  const end = () => {
    over = true;
    w.terminate();
    for (const p of waiting.values()) p.fail(new Error(STOPPED));
    waiting.clear();
  };
  const call: Call = (cmd, args, bin) =>
    new Promise((done, fail) => {
      if (over) return fail(new Error(STOPPED));
      const id = next++;
      waiting.set(id, { done, fail });
      w.postMessage({ id, cmd, args, bin }, bin ? [bin] : []);
    });
  return new Promise((done) => {
    const none = () => (end(), done(null));
    w.onerror = none;
    w.onmessage = (e: MessageEvent<{ ready?: boolean; id: number; value?: unknown; error?: string; stopped?: boolean }>) => {
      const m = e.data;
      if (m.ready !== undefined) return m.ready ? done({ call, end }) : none();
      const p = waiting.get(m.id);
      waiting.delete(m.id);
      if (m.error === undefined) p?.done(m.value);
      else p?.fail(new Error(m.stopped ? STOPPED : m.error));
      if (m.stopped) end();
    };
    w.postMessage({ wasm });
  });
}

/** What the page gives the checks. */
export interface Page {
  core: Core;
  /** A core in a Worker, or null where there is none. */
  far(): Promise<FarCore | null>;
  /** The recipes checks may name, and the labels and limits. */
  library(): unknown[];
  env(): unknown;
  /** An open file's adjustments (scale, offset, missing values), as they are now. */
  adjustments(file: number): unknown[];
  /** Reads a file as an open does, and gives `into` what the core keeps of it. */
  read(path: string, into: (dump: ArrayBuffer) => Promise<unknown>): Promise<unknown>;
  /** A listed file's size in bytes. */
  size(path: string): Promise<number>;
  /** An id for a file the page's core opens for a moment. */
  slot(): number;
  idleMs?: number;
}

function kept(): CheckSet[] {
  try {
    const l = JSON.parse(localStorage.getItem(SETS) ?? '[]');
    return Array.isArray(l) ? l : [];
  } catch {
    return [];
  }
}

function keep(l: CheckSet[]): void {
  try {
    localStorage.setItem(SETS, JSON.stringify(l));
  } catch {
    throw "This browser couldn't keep the set: its storage for this page is full or turned off.";
  }
}

export const forgetSets = (): void => localStorage.removeItem(SETS);

const breath = () => new Promise<void>((r) => setTimeout(r, 0));
/** An error as the app's commands give one: its text. */
const said = (e: unknown): string => String((e as Error)?.message ?? e);

export function browserChecks(page: Page) {
  const { core } = page;
  let folder: CheckSet[] = [];
  /** The files closed: a check that was still going has nothing to say about them. */
  const closed = new Set<number>();
  const results = new Map<string, CheckRun[]>();

  /** Every set, by name: yours, and the open folder's that yours don't replace. */
  function sets(): CheckSet[] {
    const own = kept();
    const all = [...own, ...folder.filter((s) => !own.some((o) => o.name === s.name))];
    const key = (s: CheckSet) => s.name.toLowerCase();
    return all.sort((a, b) => (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0));
  }
  const named = (names: string[]) => names.flatMap((n) => sets().filter((s) => s.name === n));

  // ---------- the Worker, and the file it holds ----------

  /** `at` is the open file and its adjustments whose samples the Worker has, `has` the channels given so far. */
  let held: { far: FarCore; at: string; has: Set<number> } | null = null;
  /** No Worker came: the page's core runs the checks from then on. */
  let none = false;
  let idle: ReturnType<typeof setTimeout> | undefined;
  function drop(): void {
    held?.far.end();
    held = null;
  }

  /** One check at a time: they share the Worker and what it holds. */
  let last: Promise<unknown> = Promise.resolve();
  function turn<T>(job: () => Promise<T>): Promise<T> {
    const r = last.then(async () => {
      clearTimeout(idle);
      try {
        return await job();
      } catch (e) {
        // what the Worker holds is unsure now: the next check starts over
        drop();
        throw said(e);
      } finally {
        clearTimeout(idle);
        if (held) idle = setTimeout(drop, page.idleMs ?? IDLE_MS);
      }
    });
    last = r.catch(() => {});
    return r;
  }

  /** What to ask about open file `file`: the Worker once it holds the channels `rows` read, else the page's core. */
  async function ready(file: number, rows: Check[]): Promise<{ call: Call; file: number }> {
    const here = { call: async (cmd: string, args: unknown) => (await breath(), core(cmd, args)), file };
    if (!held && !none) {
      const far = await page.far();
      if (far) held = { far, at: '', has: new Set() };
      else none = true;
    }
    if (!held) return here;
    const h = held;
    const src = core('checks_source', { file, rows, library: page.library() }) as { file: { samples: number; time: { kind: string } }; reads: number[] };
    const at = `${file} ${JSON.stringify(page.adjustments(file))}`;
    const give = async (channel: number | null) => {
      for (let from = 0; from < src.file.samples; from += STEP) {
        const bin = core('column', { file, channel, from, to: from + STEP }) as ArrayBuffer;
        await h.far.call(channel == null ? 'put_times' : 'put_raw', { file: 0, chan: channel }, bin);
        // a timer's turn, so what the page has to draw or answer goes first
        await breath();
      }
    };
    if (h.at !== at) {
      await h.far.call('open_export', { file: src.file });
      h.has.clear();
      if (src.file.time.kind === 'column') await give(null);
      h.at = at;
    }
    for (const c of src.reads) {
      if (h.has.has(c)) continue;
      await give(c);
      h.has.add(c);
    }
    return { call: h.far.call, file: 0 };
  }

  // ---------- running ----------

  /** The sets named, on an open file: kept results where nothing they rest on has changed. */
  async function run(file: number, names: string[]): Promise<CheckRun[]> {
    const now = () => {
      const [library, env] = [page.library(), page.env()];
      const base = JSON.stringify([file, page.adjustments(file), library, env]);
      const wanted = named(names).map((set) => ({ set, key: base + JSON.stringify(set) }));
      return { library, env, base, wanted, todo: wanted.filter((w) => !results.has(w.key)) };
    };
    for (;;) {
      if (closed.has(file)) return [];
      const { wanted, todo } = now();
      if (!todo.length) {
        const out = wanted.flatMap((w) => results.get(w.key)!);
        for (const k of [...results.keys()].slice(0, Math.max(0, results.size - Math.max(KEEP, wanted.length)))) results.delete(k);
        return out;
      }
      try {
        await turn(async () => {
          const { library, env, base, todo } = now();
          const to = await ready(file, todo.flatMap((w) => w.set.check));
          for (const w of todo) {
            const r = (await to.call('checks_run', { file: to.file, sets: [w.set], library, env })) as CheckRun[];
            // the file was adjusted while it was read (a scale, a recipe): this is of neither, so it runs again
            if (now().base !== base || closed.has(file)) return drop();
            results.set(w.key, r);
          }
        });
      } catch (e) {
        if (!closed.has(file)) throw e;
      }
    }
  }

  /** One row on an open file: the editor's preview. */
  const one = (file: number, check: Check): Promise<Outcome> =>
    turn(async () => {
      const [library, env] = [page.library(), page.env()];
      const to = await ready(file, [check]);
      return (await to.call('check_preview', { file: to.file, check, library, env })) as Outcome;
    });

  /** Bytes of the files a folder run is reading now, and the files waiting for them. */
  let reading = 0;
  const waiting: (() => void)[] = [];
  async function room(bytes: number): Promise<() => void> {
    while (reading > 0 && reading + bytes > TOGETHER) await new Promise<void>((r) => waiting.push(r));
    reading += bytes;
    return () => {
      reading -= bytes;
      for (const r of waiting.splice(0)) r();
    };
  }

  /** Sets on a folder's file that isn't open, read for this and let go. */
  async function runPath(path: string, names: string[], adjust: unknown[]): Promise<CheckRun[]> {
    const [library, env] = [page.library(), page.env()];
    const done = await room(await page.size(path));
    const far = await page.far();
    const file = far ? 0 : page.slot();
    const call: Call = far?.call ?? (async (cmd, args, bin) => (await breath(), core(cmd, args, bin && new Uint8Array(bin))));
    try {
      await page.read(path, (dump) => call('load', { file, path }, dump));
      if (adjust.length) await call('apply', { file, adjust, library: [], recipes: [], exclude: [], env });
      return (await call('checks_run', { file, sets: named(names), library, env, counted: true })) as CheckRun[];
    } catch (e) {
      throw said(e);
    } finally {
      if (far) far.end();
      else core('close', { file });
      done();
    }
  }

  const commands: Commands = {
    check_sets_list: sets,
    check_set_save: (a) => {
      const set = core('check_set_keep', { set: a.set }) as CheckSet;
      keep([...kept().filter((s) => s.name !== set.name && s.name !== a.replacing), set]);
      return null;
    },
    check_set_delete: (a) => {
      const own = kept();
      if (!own.some((s) => s.name === a.name) && folder.some((s) => s.name === a.name)) throw `${a.name} is the folder's own set, and a browser tab never changes the folder.`;
      keep(own.filter((s) => s.name !== a.name));
      return null;
    },
    // a set as the text of a file in .tlmbench/checks/, and back
    check_set_text: (a) => core('check_set_to_toml', { set: named([String(a.name)])[0] }),
    check_set_read: (a) => core('check_set_from_toml', { text: a.text }),
    checks_run: (a) => run(Number(a.file), a.sets as string[]),
    checks_run_path: (a) => runPath(String(a.path), a.sets as string[], (a.adjust as unknown[] | null) ?? []),
    check_preview: (a) => one(Number(a.file), a.check as Check),
  };

  return {
    commands,
    /** The open folder's own sets, read with it. */
    setFolder(list: CheckSet[]): void {
      folder = list;
    },
    folderNames: (): string[] => folder.map((s) => s.name),
    /** A file closed: its results go, and its samples once a check that reads them is over. */
    close(file: number): void {
      closed.add(file);
      for (const k of results.keys()) if (k.startsWith(`[${file},`)) results.delete(k);
      void last.then(() => {
        if (held?.at.startsWith(`${file} `)) drop();
      });
    },
  };
}
