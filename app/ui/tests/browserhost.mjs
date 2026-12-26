// Browser-only mode's page without a browser: src/browser-only.ts itself, with the real WASM core, over just enough of a
// browser for it (storage, a folder's handle, the drop event), so what the app asks the page (`invoke`) is tested in Node.
// The interface over it needs a browser: the t_browser*.js tests.
import { existsSync, readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Worker as Thread } from 'node:worker_threads';

const ROOT = fileURLToPath(new URL('../../..', import.meta.url));
const TARGET = 'target/wasm32-unknown-unknown/release';
const WASM = { 'tlmbench_web.wasm': join(ROOT, 'crates/web', TARGET, 'tlmbench_web.wasm'), 'tlmbench_parquet.wasm': join(ROOT, 'crates/web-parquet', TARGET, 'tlmbench_web_parquet.wasm') };

/** Ends the test as skipped when the core isn't built. */
export function needsCore(test) {
  if (existsSync(WASM['tlmbench_web.wasm'])) return;
  console.log(`SKIP ${test}: needs the core as WASM (just viewer)`);
  console.log(`PASS ${test}: 0 ok, 0 failed (skipped)`);
  process.exit(0);
}

/** A folder as the browser's handles give one, from `{ 'day 1': { 'a.csv': 'text' } }`. */
export class Dir {
  kind = 'directory';
  constructor(name, tree = {}) {
    this.name = name;
    this.all = new Map(Object.entries(tree).map(([n, v]) => [n, v?.constructor === Object ? new Dir(n, v) : new Leaf(n, v)]));
  }
  #get(name, kind, make) {
    const h = this.all.get(name);
    if (h?.kind === kind) return h;
    if (!make) throw new DOMException(`${name} isn't here`, 'NotFoundError');
    this.all.set(name, make());
    return this.all.get(name);
  }
  getDirectoryHandle = async (n, o) => this.#get(n, 'directory', o?.create && (() => new Dir(n)));
  getFileHandle = async (n, o) => this.#get(n, 'file', o?.create && (() => new Leaf(n, '')));
  removeEntry = async (n) => void this.all.delete(n);
  queryPermission = async () => 'granted';
  async *values() {
    yield* this.all.values();
  }
  async *entries() {
    yield* this.all.entries();
  }
}
class Leaf {
  kind = 'file';
  constructor(name, data) {
    this.name = name;
    this.data = data;
  }
  getFile = async () => new File([this.data], this.name);
  createWritable = async () => {
    const parts = [];
    return { write: async (b) => void parts.push(b), close: async () => void (this.data = await new Blob(parts).arrayBuffer()) };
  };
}

/** A plugin's Worker, as a Node thread. The page's other Workers aren't here: it reads files and checks them on its own thread. */
class PluginWorker {
  constructor(url) {
    if (!String(url).includes('browser-plugin-worker')) throw new Error('no Worker here');
    this.thread = new Thread(new URL('./pluginthread.mjs', import.meta.url));
    this.thread.on('message', (data) => this.onmessage({ data }));
    this.thread.on('error', (e) => this.onerror({ message: e.message }));
  }
  postMessage = (m, move) => this.thread.postMessage(m, move);
  terminate = () => void this.thread.terminate();
}

/** Starts the page; `folder` (a Dir) is what its folder picker gives. What it keeps (`store`, `opfs`) outlives it, so a
 *  second `boot` on the same ones is a reload, in a module of its own. */
// the page's sources name each other without `.ts`, as Vite resolves them; each boot has its own copy of them
registerHooks({ resolve: (s, c, next) => (s.startsWith('./') && !/\.\w+$/.test(s) ? next(`${s}.ts${c.parentURL?.match(/\?boot=\d+$/)?.[0] ?? ''}`, c) : next(s, c)) });
let boots = 0;
export async function boot({ store = new Map(), opfs = new Dir(''), folder = null } = {}) {
  const g = globalThis;
  g.window = g;
  g.addEventListener = () => {};
  g.document = { baseURI: 'http://page.test/', title: '' };
  g.location = { search: '', protocol: 'http:' };
  g.localStorage = { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => void store.set(k, String(v)), removeItem: (k) => void store.delete(k) };
  Object.defineProperty(g, 'navigator', { value: { storage: { getDirectory: async () => opfs }, platform: 'Linux' }, configurable: true });
  g.showDirectoryPicker = async () => folder;
  g.confirm = () => true;
  g.Worker = PluginWorker;
  g.fetch = async (u) => new Response(readFileSync(WASM[String(u).split('/').pop()]), { headers: { 'content-type': 'application/wasm' } });
  const { installBrowserOnly } = await import(`../src/browser-only.ts?boot=${++boots}`);
  await installBrowserOnly();
  const invoke = g.__TAURI_INTERNALS__.invoke;
  return {
    invoke,
    store,
    opfs,
    /** Files chosen on the page: their paths. */
    add: (files) => g.__tlmBrowserOnly.add(Object.entries(files).map(([n, data]) => new File([data], n))),
    /** Opens a file as the app does, with no recipes or adjustments unless given. */
    open: (path, more = {}) => invoke('open', { path, part: null, recipes: [], exclude: [], adjust: [], progress: null, ...more }),
    /** Chooses the folder and lists it, as Open folder… does. */
    async openFolder() {
      const path = await invoke('plugin:dialog|open', { options: { directory: true } });
      return { path, tree: await invoke('list_folder', { path }), config: await invoke('config_use', { folder: path }) };
    },
    /** Lets what is kept once the page is idle be written. */
    idle: () => new Promise((r) => setTimeout(r, 120)),
  };
}

/** Checks by name, printed as the other tests print them. */
export function checker(test) {
  let ok = 0;
  let bad = 0;
  return {
    check(name, cond, got) {
      if (cond) ok++;
      else bad++;
      console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)?.slice(0, 500)}`}`);
    },
    /** What `f` failed with, as text (null: it didn't). */
    async failure(f) {
      try {
        await f();
        return null;
      } catch (e) {
        return String(e?.message ?? e);
      }
    },
    done() {
      console.log(`${bad ? 'FAIL' : 'PASS'} ${test}: ${ok} ok, ${bad} failed`);
      process.exit(bad ? 1 : 0);
    },
  };
}
