// Browser-only mode's commands, without a browser: src/browser-only.ts installed in Node over a page's bare parts (storage, a
// folder's handle, Workers as Node threads), asked as the UI asks it. Covers what the folder brings to a tab (its recipes and
// check sets), checks on an open file, and the folder's report over every way a file is read. The rest of the page is the
// t_browser*.js tests', in a real one.
// Needs the core as WASM (just viewer); without it the test says so and passes.
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import http from 'node:http';
import { registerHooks } from 'node:module';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Worker as Thread } from 'node:worker_threads';

const ROOT = fileURLToPath(new URL('../../..', import.meta.url));
const WASM = { 'tlmbench_web.wasm': join(ROOT, 'crates/web/target/wasm32-unknown-unknown/release/tlmbench_web.wasm'), 'tlmbench_parquet.wasm': join(ROOT, 'crates/web-parquet/target/wasm32-unknown-unknown/release/tlmbench_web_parquet.wasm') };
const AGREE = join(ROOT, 'crates/store/tests/agree');
if (!Object.values(WASM).every(existsSync)) {
  console.log('SKIP browserinvoke: needs the core as WASM (just viewer)');
  console.log('PASS browserinvoke: 0 ok, 0 failed (skipped)');
  process.exit(0);
}
let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)?.slice(0, 500)}`}`);
};

const server = http.createServer((q, s) => {
  const f = WASM[basename(q.url)];
  s.writeHead(f ? 200 : 404, { 'content-type': 'application/wasm' }).end(f && readFileSync(f));
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));

// ---------- a page's bare parts ----------
/** A folder of the browser's private storage, or one shared with the page, kept in memory: `{ name: bytes | {…} }`. */
function dir(name, tree) {
  const at = (n, make, options) => {
    if (!(n in tree)) {
      if (!options?.create) throw Object.assign(new Error(`${n} not found`), { name: 'NotFoundError' });
      tree[n] = make();
    }
    return handle(n, tree);
  };
  return {
    kind: 'directory',
    name,
    queryPermission: async () => 'granted',
    getDirectoryHandle: async (n, o) => at(n, () => ({}), o),
    getFileHandle: async (n, o) => at(n, () => new Uint8Array(), o),
    removeEntry: async (n) => void delete tree[n],
    async *values() {
      for (const n of Object.keys(tree)) yield handle(n, tree);
    },
  };
}
const handle = (n, tree) =>
  tree[n] instanceof Uint8Array
    ? {
        kind: 'file',
        name: n,
        getFile: async () => new File([tree[n]], n),
        createWritable: async () => ({ write: async (b) => void (tree[n] = typeof b === 'string' ? new TextEncoder().encode(b) : new Uint8Array(b).slice()), close: async () => {} }),
      }
    : dir(n, tree[n]);
/** A folder on disk as such a tree. */
const disk = (p) => Object.fromEntries(readdirSync(p).map((n) => [n, statSync(join(p, n)).isDirectory() ? disk(join(p, n)) : new Uint8Array(readFileSync(join(p, n)))]));

const store = new Map();
const opfs = {};
let picked = null;
const threads = [];
let workers = true;
/** Answers as the page's plugin Worker does, for two plugins that aren't real: a decoder of *.demo (rpm, 0 to 99) and a payload
 *  plugin whose fields are 7. The real ones need a browser's synchronous file reads: t_browserplugin and t_browserpayload. */
class PluginWorker {
  postMessage(job) {
    const decoder = new TextDecoder().decode(job.wasm) === 'decoder';
    const times = new BigInt64Array(100).map((_, i) => BigInt(i) * 100_000_000n);
    const rpm = new Float64Array(100).map((_, i) => 40 * i);
    const answer = {
      about: () => ({ kind: 'about', is: decoder ? 'decoder' : 'payload', about: decoder ? { name: 'demo', version: '1', files: ['*.demo'] } : { name: 'sevens', version: '1', files: [] } }),
      sniff: () => ({ kind: 'sniff', yes: false }),
      decode: () => ({ kind: 'decoded', meta: { samples: 100, time: { kind: 'column', name: 'time' }, index: false, channels: [{ name: 'rpm', unit: null }], format: 'demo (plugin)' }, bin: Buffer.concat([Buffer.from(times.buffer), Buffer.from(rpm.buffer)]) }),
      payload: () => ({ kind: 'values', bin: new Float64Array(job.payload.records).fill(7).buffer }),
    }[job.op]();
    setImmediate(() => this.onmessage({ data: answer }));
  }
  terminate() {}
}
class Worker {
  constructor(url) {
    if (!workers) throw new Error('no Worker here');
    if (String(url).includes('browser-plugin-worker')) return new PluginWorker();
    this.t = new Thread(new URL('./corethread.mjs', import.meta.url), { workerData: String(url) });
    this.t.on('message', (data) => this.onmessage?.({ data }));
    this.t.on('error', (e) => this.onerror?.(e));
    threads.push(this);
  }
  postMessage(m, move) {
    this.t.postMessage(m, move);
  }
  terminate() {
    this.ended = true;
    void this.t.terminate();
  }
}
const def = (k, value) => Object.defineProperty(globalThis, k, { value, configurable: true, writable: true });
def('window', globalThis);
def('document', { baseURI: `http://127.0.0.1:${server.address().port}/index.html` });
def('location', { search: '' });
def('navigator', { storage: { getDirectory: async () => dir('', opfs) } });
def('localStorage', { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => store.set(k, v), removeItem: (k) => store.delete(k) });
def('Worker', Worker);
def('addEventListener', () => {});
def('showDirectoryPicker', async () => dir(picked.name, picked.tree));

registerHooks({ resolve: (s, c, next) => (s.startsWith('./') && c.parentURL?.includes('/src/') && !/\.(ts|js|mjs)$/.test(s) ? next(`${s}.ts`, c) : next(s, c)) });
const { installBrowserOnly } = await import('../src/browser-only.ts');
await installBrowserOnly();
const invoke = (cmd, a) => globalThis.__TAURI_INTERNALS__.invoke(cmd, a);
const failure = async (cmd, a) => {
  try {
    await invoke(cmd, a);
    return null;
  } catch (e) {
    return e;
  }
};

// ---------- the folder: its recordings, recipes and check sets ----------
const { cases, env } = JSON.parse(readFileSync(join(AGREE, 'cases.json'), 'utf8'));
const expected = JSON.parse(readFileSync(join(AGREE, 'expected.json'), 'utf8'));
const files = disk(AGREE);
for (const n of ['cases.json', 'expected.json', 'README.md']) delete files[n];
// and one of each other kind of file: Parquet, a descriptor's, and one that reads as none of them
files['codecs.parquet'] = new Uint8Array(readFileSync(join(ROOT, 'crates/web-parquet/tests/fixtures/codecs-none.parquet')));
const lfs = new TextDecoder().decode(files['codecs.parquet'].subarray(0, 8)) === 'version ';
if (lfs) delete files['codecs.parquet'];
files['.tlmbench'].decoders = {
  'log.toml': new TextEncoder().encode('schema = 1\nname = "Log"\nfiles = ["*.log"]\nrecord_size = 4\n[time]\nsource = "rate"\nrate_hz = 10\n\n[[fields]]\nname = "rpm"\noffset = 0\ntype = "u32"\n'),
};
const log = new Uint8Array(400);
for (let i = 0; i < 100; i++) new DataView(log.buffer).setUint32(4 * i, 40 * i, true);
files['run.log'] = log;
picked = { name: 'agree', tree: files };

const folder = await invoke('plugin:dialog|open', { options: { directory: true } });
const tree = await invoke('list_folder', { path: folder });
check('the folder lists its recordings', tree.children.filter((c) => c.openable).length >= 4, tree.children.map((c) => c.name));
const cfg = await invoke('config_use', { folder });
check('the folder brings its recipes and check sets', cfg.recipes.length === 2, cfg.recipes);
check('and names its sets', [...cfg.checks].sort().join() === 'Bench only,Numbers,Rules,Samples', cfg.checks);
const sets = (await invoke('check_sets_list')).map((s) => s.name);
const recipes = await invoke('recipes_list');
check('they are in the lists', sets.length === 4 && recipes.length === 2, [sets, recipes]);

await invoke('set_expr_env', env);
const near = (a, b) =>
  typeof a === 'number' && typeof b === 'number'
    ? a === b || Math.abs(a - b) <= 1e-12 * Math.max(Math.abs(a), Math.abs(b))
    : a && b && typeof a === 'object' && typeof b === 'object'
      ? Object.keys(a).length === Object.keys(b).length && Object.keys(a).every((k) => k in b && near(a[k], b[k]))
      : a === b;
const agrees = (runs, want) => Array.isArray(runs) && runs.length > 0 && runs.every((r) => ['result', 'events', 't_first'].every((k) => near(r[k], want[r.set]?.[k])));
const first = {};
for (const c of cases) {
  const o = await invoke('open', { path: `local://agree/${c.file}`, adjust: c.adjust });
  first[c.file] ??= o;
  if (c.name === 'flight') check("the folder's automatic recipe is on the file, as in the app", o.derived.map((d) => d.recipe ?? d.name).length === 1, o.derived);
  const runs = await invoke('checks_run', { file: o.id, sets });
  check(`${c.name}: opened from the folder, its checks are the app's`, runs.length === Object.keys(expected[c.name]).length && agrees(runs, expected[c.name]), runs.map((r) => r.set));
  await invoke('close', { file: o.id });
}

// ---------- the folder's report ----------
const held = Object.keys(opfs['tlmbench-cache'] ?? {});
const manifest = store.get('tlmbench.local');
for (const c of cases) {
  const runs = await invoke('checks_run_path', { path: `local://agree/${c.file}`, sets, adjust: c.adjust });
  check(`${c.name}: the report's run agrees too`, agrees(runs, expected[c.name]));
  const want = Object.values(expected[c.name]).filter((w) => w.result.outcomes.some((o) => !['cant', 'off'].includes(o.verdict)));
  check(`${c.name}: and leaves out the sets with nothing to run`, runs.map((r) => r.set).sort().join() === want.map((w) => w.result.set).sort().join(), runs.map((r) => r.set));
}
// nothing kept: the same files again, read afresh
await invoke('cache_clear');
for (const c of cases) check(`${c.name}: and with nothing kept, read afresh`, agrees(await invoke('checks_run_path', { path: `local://agree/${c.file}`, sets, adjust: c.adjust }), expected[c.name]));
await new Promise((r) => setTimeout(r, 120));
check("a report leaves nothing in the browser's storage", held.length > 0 && !Object.keys(opfs['tlmbench-cache'] ?? {}).length && manifest !== undefined && !store.has('tlmbench.local'), [held, Object.keys(opfs['tlmbench-cache'] ?? {})]);
await invoke('check_set_save', { set: { schema: 1, name: 'Mine', runs_on_any_file: true, info_groups: [], check: [{ name: 'k', kind: 'check', group: 'G', expect: 'rpm < 3000', severity: 'fail', grace: 0, settle: 0, enabled: true }] }, replacing: null });
const mine = (n) => invoke('checks_run_path', { path: `local://agree/${n}`, sets: ['Mine'], adjust: [] });
const [described] = await mine('run.log');
check("a file the folder's descriptor reads", described?.result.outcomes[0].verdict === 'fail' && described.result.outcomes[0].count === 1, described?.result.outcomes);
if (!lfs) check('a Parquet file, whose channels the set does not know, is left out', (await mine('codecs.parquet')).length === 0);
else console.log('  (skipped: the Parquet fixture is not checked out here)');
workers = false;
const [here] = await mine('run.log');
check('with no Worker the page reads and checks it', near(here?.result, described?.result), here);
if (!lfs) check('a Parquet file too', (await mine('codecs.parquet')).length === 0);
check('and a CSV', agrees(await invoke('checks_run_path', { path: 'local://agree/flight.csv', sets, adjust: [] }), expected.flight));
workers = true;
files['odd.xyz'] = new TextEncoder().encode('what is this');
await invoke('list_folder', { path: folder });
const why = await failure('checks_run_path', { path: 'local://agree/odd.xyz', sets: ['Mine'], adjust: [] });
check('a file no reader knows says why, as plain text', typeof why === 'string' && why.startsWith('No descriptor or plugin reads odd.xyz'), why);
check('and one the folder does not list', /isn't open in this tab/.test(await failure('checks_run_path', { path: 'local://agree/none.csv', sets: ['Mine'], adjust: [] })));
check('every Worker is gone after it', threads.every((t) => t.ended), threads.filter((t) => !t.ended).length);

// ---------- what a tab keeps of a report ----------
{
  // 2,000 files by 20 checks, more than a site's settings have room for (about 5 million characters)
  const outcomes = Array.from({ length: 20 }, (_, i) => ({ name: `Check number ${i}`, group: 'Group', kind: 'check', verdict: 'pass', count: 0, secs: 0, first: null, detail: 'a line about what it found' }));
  const big = { folder, at: 1, files: [], rows: {} };
  for (let i = 0; i < 2000; i++) big.files.push(`${folder}/run ${i}.csv`), (big.rows[big.files[i]] = { res: { set: 'Big', outcomes } });
  const before = [...store].join();
  const odd = 'Größe / "a": b?*';
  const saved = await Promise.all([invoke('report_keep', { set: 'Big', report: { ...big, at: 0 } }), invoke('report_keep', { set: 'Big', report: big }), invoke('report_keep', { set: odd, report: { ...big, files: [], rows: {} } })]);
  check('a report of 2,000 files is kept', saved.every(Boolean) && JSON.stringify(big).length > 5e6, [saved, JSON.stringify(big).length]);
  check('and takes nothing from the room the settings have', [...store].join() === before);
  check('it comes back whole, the last one made', JSON.stringify(await invoke('report_read', { set: 'Big' })) === JSON.stringify(big));
  check('a set of any name has its own', (await invoke('report_read', { set: odd }))?.files.length === 0 && Object.keys(opfs['tlmbench-reports']).length === 2, Object.keys(opfs['tlmbench-reports']));
  check('a set with no report has none', (await invoke('report_read', { set: 'None' })) === null);
  await invoke('reset_app', { kinds: ['checks'] });
  await invoke('cache_clear');
  check('resetting other things leaves them', (await invoke('report_read', { set: 'Big' }))?.at === 1);
  await invoke('reset_app', { kinds: ['reports'] });
  check('Reset forgets them', !('tlmbench-reports' in opfs) && (await invoke('report_read', { set: 'Big' })) === null);
  const { storage } = navigator;
  navigator.storage = { getDirectory: async () => Promise.reject(new Error('QuotaExceededError')) };
  check('with no storage it says so, and nothing fails', (await invoke('report_keep', { set: 'Big', report: big })) === false && (await invoke('report_read', { set: 'Big' })) === null);
  navigator.storage = storage;
}

// ---------- a hidden tab ----------
{
  await invoke('check_set_save', { set: { schema: 1, name: 'Mine', runs_on_any_file: true, info_groups: [], check: [{ name: 'k', kind: 'check', group: 'G', expect: 'rpm < 3000', severity: 'fail', grace: 0, settle: 0, enabled: true }] }, replacing: null });
  // a browser slows its timers to one a second, then one a minute: a short timer that never ends stands for that
  const timer = globalThis.setTimeout;
  let slowed = 0;
  document.hidden = true;
  globalThis.setTimeout = (f, ms, ...a) => (ms ? timer(f, ms, ...a) : (slowed++, 0));
  const late = new Promise((r) => timer(() => r('stuck'), 20000));
  const o = await Promise.race([invoke('open', { path: 'local://agree/flight.csv', adjust: [] }), late]);
  const run = await Promise.race([invoke('checks_run', { file: o.id, sets }), late]);
  const folderRun = await Promise.race([invoke('checks_run_path', { path: 'local://agree/flight.csv', sets, adjust: [] }), late]);
  check('a tab in the background still runs checks at full speed', agrees(run, expected.flight) && agrees(folderRun, expected.flight) && !slowed, slowed);
  workers = false;
  check('and with no Worker', agrees(await Promise.race([invoke('checks_run_path', { path: 'local://agree/flight.csv', sets, adjust: [] }), late]), expected.flight) && !slowed, slowed);
  workers = true;
  globalThis.setTimeout = timer;
  document.hidden = false;
}

// ---------- a report over files plugins read ----------
{
  const bytes = (s) => new TextEncoder().encode(s);
  files['.tlmbench'].plugins = { 'demo.wasm': bytes('decoder'), 'sevens.wasm': bytes('payload') };
  files['.tlmbench'].decoders['pay.toml'] = bytes('schema = 1\nname = "Pay"\nfiles = ["*.pay"]\nrecord_size = 4\n[time]\nsource = "rate"\nrate_hz = 10\n\n[[fields]]\nname = "rpm"\noffset = 0\ntype = "f64"\nsize = 4\nplugin = "sevens"\n');
  files['bench.demo'] = bytes('any');
  files['run.pay'] = new Uint8Array(400);
  const listed = async () => (await invoke('list_folder', { path: folder })).children.filter((c) => c.openable).map((c) => c.name);
  check('files plugins read are listed to open', (await listed()).filter((n) => /\.(demo|pay)$/.test(n)).length === 2, await listed());
  const report = (n) => invoke('checks_run_path', { path: `local://agree/${n}`, sets: ['Mine'], adjust: [] }).catch((e) => e);
  check("until you trust the folder's plugins, the report says what the file waits for", /waits for your OK: trust the folder's plugins/.test(await report('bench.demo')), await report('bench.demo'));
  store.set('tlmbench.settings', JSON.stringify({ trustedPluginFolders: [`${folder}/.tlmbench/plugins`] }));
  await listed();
  const kept = Object.keys(opfs['tlmbench-cache'] ?? {}).length;
  const [demo] = await report('bench.demo');
  check('trusted, a file the folder’s plugin decodes is checked', demo?.result?.outcomes[0].verdict === 'fail' && demo.result.outcomes[0].count === 1, demo);
  const [pay] = await report('run.pay');
  check('and one whose descriptor names a payload plugin', pay?.result?.outcomes[0].verdict === 'pass', pay);
  check('neither is kept', Object.keys(opfs['tlmbench-cache'] ?? {}).length === kept);
  store.delete('tlmbench.settings');
}

// ---------- yours and the folder's ----------
await invoke('recipe_save', { recipe: { ...recipes[0], expr: '1 + 1' }, replacing: null });
check('your recipe wins the name', (await invoke('recipes_list')).find((r) => r.name === recipes[0].name).expr === '1 + 1');
await invoke('recipe_delete', { name: recipes[0].name });
check("and deleting it brings the folder's back", (await invoke('recipes_list')).find((r) => r.name === recipes[0].name).expr === recipes[0].expr);
check("the folder's own can't be deleted, and it says why", /the folder's own recipe/.test(await failure('recipe_delete', { name: recipes[0].name })));
await invoke('reset_app', { kinds: ['checks'] });
check('Reset forgets your sets, not the folder’s', (await invoke('check_sets_list')).length === 4);
await invoke('config_use', { folder: null });
check('with no folder they are gone', !(await invoke('check_sets_list')).length && !(await invoke('recipes_list')).length);

console.log(`${bad ? 'FAIL' : 'PASS'} browserinvoke: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
