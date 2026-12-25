// Rules and checks in browser-only mode, without a browser: src/browser-checks.ts drives the real WASM core, its Worker a
// thread of Node's running src/browser-checks-worker.ts. The verdicts, violations and events are the app's own
// (crates/store/tests/agree/expected.json, which the store writes and the core's tests hold too); then what is handed to the
// Worker, what is kept, and what happens when a file is adjusted or closed, or the Worker stops, half way.
// Needs the core as WASM (just viewer); without it the test says so and passes.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Worker as Thread } from 'node:worker_threads';

const ROOT = fileURLToPath(new URL('../../..', import.meta.url));
const WASM = join(ROOT, 'crates/web/target/wasm32-unknown-unknown/release/tlmbench_web.wasm');
const AGREE = join(ROOT, 'crates/store/tests/agree');
if (!existsSync(WASM)) {
  console.log('SKIP browserchecksdrive: needs the core as WASM (just viewer)');
  console.log('PASS browserchecksdrive: 0 ok, 0 failed (skipped)');
  process.exit(0);
}
const { browserChecks, farCore, forgetSets } = await import('../src/browser-checks.ts');
const { loadCore, nextTask } = await import('../src/wasmcore.ts');
const { capMemory } = await import('../src/wasmcap.ts');

let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)?.slice(0, 400)}`}`);
};
const failure = async (f) => {
  try {
    await f();
    return null;
  } catch (e) {
    return e;
  }
};
const until = async (cond) => {
  for (const t = Date.now(); Date.now() - t < 15000 && !cond(); ) await new Promise((r) => setTimeout(r, 5));
  return cond();
};

const store = new Map();
let full = false;
globalThis.document = { hidden: false };
globalThis.localStorage = {
  getItem: (k) => store.get(k) ?? null,
  setItem: (k, v) => {
    if (full) throw new Error('QuotaExceededError');
    store.set(k, v);
  },
  removeItem: (k) => store.delete(k),
};

const wasm = new Uint8Array(readFileSync(WASM));
const threads = [];
/** A Worker over a Node thread, with what the page asked it (`said`). */
function thread() {
  const t = new Thread(new URL('./corethread.mjs', import.meta.url));
  const w = { said: [], ended: false, onmessage: null, onerror: null, postMessage: (m, move) => (w.said.push(m), t.postMessage(m, move)), terminate: () => ((w.ended = true), void t.terminate()) };
  t.on('message', (data) => w.onmessage?.({ data }));
  t.on('error', (e) => w.onerror?.(e));
  threads.push(w);
  return w;
}
const asked = (w, cmd) => w.said.filter((m) => m.cmd === cmd);

/** A page: its core, the files it holds, and the checks. */
async function page(over = {}) {
  const core = await loadCore(wasm);
  const adjusted = new Map();
  const p = { core, library: [], env: { labels: [], limits: [] }, adjusted, slot: 100, code: wasm, spawn: thread, far: 0 };
  p.checks = browserChecks({
    core: (...a) => core(...a),
    far: () => (p.far++, farCore(p.spawn, p.code)),
    library: () => p.library,
    env: () => p.env,
    adjustments: (f) => adjusted.get(f) ?? [],
    read: async (path, into) => {
      const f = p.slot++;
      core('import_file', { file: f, path }, new Uint8Array(readFileSync(path.startsWith('/') ? path : join(AGREE, path))));
      const dump = core('dump', { file: f });
      core('close', { file: f });
      return into(dump);
    },
    size: async () => 1000,
    slot: () => p.slot++,
    pause: nextTask,
    ...over,
  });
  p.open = (file, bytes, path) => core('import_file', { file, path }, typeof bytes === 'string' ? new TextEncoder().encode(bytes) : bytes);
  p.adjust = (file, adjust) => (adjusted.set(file, adjust), core('apply', { file, adjust, library: p.library, env: p.env }));
  p.ask = async (cmd, a = {}) => p.checks.commands[cmd](a);
  return p;
}

/** Alike as the core's own test has it: text and whole numbers exactly, others to 1e-12. */
const alike = (a, b) =>
  typeof a === 'number' && typeof b === 'number'
    ? a === b || Math.abs(a - b) <= 1e-12 * Math.max(Math.abs(a), Math.abs(b))
    : a && b && typeof a === 'object' && typeof b === 'object'
      ? Object.keys(a).length === Object.keys(b).length && Object.keys(a).every((k) => k in b && alike(a[k], b[k]))
      : a === b;

const json = (rel) => JSON.parse(readFileSync(join(AGREE, rel), 'utf8'));
const { cases, env } = json('cases.json');
const expected = json('expected.json');
const texts = Object.fromEntries(['checks', 'recipes'].flatMap((d) => readdirSync(join(AGREE, '.tlmbench', d)).map((n) => [`${d}/${n}`, readFileSync(join(AGREE, '.tlmbench', d, n), 'utf8')])));

// ---------- the app's verdicts, in a Worker, on the page's own core, and in a folder run ----------
for (const [how, spawn] of [
  ['in a Worker', thread],
  ['with no Worker', () => { throw new Error('no Worker'); }],
]) {
  const p = await page();
  p.spawn = spawn;
  const shared = p.core('config_of', { files: texts });
  p.library = shared.recipes;
  p.env = env;
  p.checks.setFolder(shared.checks);
  const names = (await p.ask('check_sets_list')).map((s) => s.name);
  check(`${how}: the folder's four sets, by name`, names.join() === 'Bench only,Numbers,Rules,Samples', names);
  for (const [i, c] of cases.entries()) {
    p.open(i, new Uint8Array(readFileSync(join(AGREE, c.file))), `local://agree/${c.file}`);
    p.adjust(i, c.adjust);
    const runs = await p.ask('checks_run', { file: i, sets: names });
    const want = expected[c.name];
    const off = runs.filter((r) => !['result', 'events', 't_first'].every((k) => alike(r[k], want[r.set]?.[k])));
    check(`${how}: ${c.name}: every set's verdicts, violations and events are the app's`, runs.length === Object.keys(want).length && !off.length, off[0] ?? runs.map((r) => r.set));
    const there = await p.ask('checks_run_path', { path: c.file, sets: names, adjust: c.adjust });
    const wrong = there.filter((r) => !['result', 'events', 't_first'].every((k) => alike(r[k], want[r.set]?.[k])));
    check(`${how}: ${c.name}: a folder run gives the same`, there.length > 0 && !wrong.length, wrong[0] ?? there.map((r) => r.set));
  }
  if (how === 'with no Worker') check('no Worker: it is asked for once for the open files, and once for each file of a folder', p.far === 1 + cases.length, p.far);
  for (const i of cases.keys()) p.checks.close(i);
}

// ---------- what the Worker is given, and what is kept ----------
const rows = 1000;
const csv = ['time,a,b,c', ...Array.from({ length: rows }, (_, i) => `${i / 10},${i % 100},${i},${i % 7}`)].join('\n') + '\n';
const set = (name, expect, more = {}) => ({ schema: 1, name, runs_on_any_file: true, info_groups: [], check: [{ name: 'k', kind: 'check', group: 'G', expect, severity: 'fail', grace: 0, settle: 0, enabled: true, ...more }] });
{
  threads.length = 0;
  const p = await page({ idleMs: 1000 });
  p.open(0, csv, 'local://x.csv');
  await p.ask('check_set_save', { set: set('A', 'a < 50'), replacing: null });
  await p.ask('check_set_save', { set: set('B', 'b < 5000 && a >= 0'), replacing: null });
  const run = (names) => p.ask('checks_run', { file: 0, sets: names });
  const [first] = await run(['A']);
  const w = threads[0];
  check('a run gives its verdict', first.result.outcomes[0].verdict === 'fail' && first.result.outcomes[0].count === 10, first.result.outcomes[0]);
  check('only the channel it reads is handed over', asked(w, 'put_raw').length === 1 && asked(w, 'put_times').length === 1, w.said.map((m) => m.cmd));
  await run(['A']);
  check('the same set again reads its kept result', asked(w, 'checks_run').length === 1);
  const both = await run(['A', 'B', 'Nobody']);
  check('another set runs alone, given only the channel the Worker lacks', both.map((r) => r.set).join() === 'A,B' && asked(w, 'checks_run').length === 2 && asked(w, 'put_raw').length === 2, w.said.map((m) => m.cmd));
  const twice = await Promise.all([p.ask('check_preview', { file: 0, check: set('x', 'c < 6').check[0] }), run(['A', 'B'])]);
  check('a preview gives one outcome and is not kept', twice[0].verdict === 'fail' && twice[0].count === 142 && asked(w, 'check_preview').length === 1, twice[0]);
  p.adjust(0, [{ channel: 'a', scale: 0.1 }]);
  const [scaled] = await run(['A']);
  check('an adjusted channel is handed over again and checked as adjusted', scaled.result.outcomes[0].verdict === 'pass' && asked(w, 'open_export').length === 2, scaled.result.outcomes[0]);
  p.env = { labels: [], limits: [{ channel: 'a', alarm: true, lo: null, hi: 5 }] };
  await p.ask('check_set_save', { set: set('L', '!past_alarm(a)'), replacing: null });
  const [limits] = await run(['L']);
  check('a limit changed is a new run', limits.result.outcomes[0].verdict === 'fail', limits.result.outcomes[0]);
  p.env = { labels: [], limits: [] };
  check('and with no limits it says why it cannot run', (await run(['L']))[0].result.outcomes[0].verdict !== 'fail');
  check('one Worker did it all', threads.length === 1 && !w.ended);
  check('left idle, it goes', await until(() => w.ended));
  await run(['B']);
  check('and the next check starts another', threads.length === 2 && !threads[1].ended);
  p.checks.close(0);
  check('closing the file lets its samples go', await until(() => threads[1].ended));
  check('a closed file has no results, and no error', (p.core('close', { file: 0 }), (await run(['A'])).length === 0));
  check('a file that never opened is an error, in plain text', (await failure(() => p.ask('checks_run', { file: 9, sets: ['A'] }))) === 'that file is not open');
  // more results than are kept: the oldest go, the ones asked for stay
  p.open(1, csv, 'local://y.csv');
  const many = Array.from({ length: 70 }, (_, i) => `S${i}`);
  for (const n of many) await p.ask('check_set_save', { set: set(n, `a < ${n.slice(1)}`), replacing: null });
  check('a file with more sets than are kept still gets them all', (await p.ask('checks_run', { file: 1, sets: many })).length === 70);
  await p.ask('checks_run', { file: 1, sets: ['A'] });
  p.checks.close(1);
  forgetSets();
}

// ---------- a change or a close half way, and a Worker that stops ----------
{
  threads.length = 0;
  const p = await page();
  const big = ['time,a', ...Array.from({ length: 600_000 }, (_, i) => `${i},${i % 100}`)].join('\n') + '\n';
  p.open(0, big, 'local://x.csv');
  await p.ask('check_set_save', { set: set('A', 'a < 50'), replacing: null });
  // adjusted while the Worker is being given the file
  const going = p.ask('checks_run', { file: 0, sets: ['A'] });
  await until(() => threads[0] && asked(threads[0], 'put_times').length);
  p.adjust(0, [{ channel: 'a', scale: 0.1 }]);
  const [r] = await going;
  check('a file adjusted half way is checked as it is now', r.result.outcomes[0].verdict === 'pass' && threads.length === 2, [r.result.outcomes[0], threads.length]);
  // closed while it is checked
  p.adjust(0, []);
  const cut = p.ask('checks_run', { file: 0, sets: ['A'] });
  await until(() => asked(threads[1], 'open_export').length === 2);
  p.core('close', { file: 0 });
  p.adjusted.delete(0);
  p.checks.close(0);
  check('a file closed half way ends without an error', (await cut).length === 0 && !asked(threads[1], 'checks_run').some((m, i) => i > 0));
  // out of memory: a core allowed 8 MB, and a file whose columns need more
  p.open(1, big, 'local://big.csv');
  p.code = capMemory(wasm, { left: 128 });
  const why = await failure(() => p.ask('checks_run', { file: 1, sets: ['A'] }));
  check('a Worker out of memory says so in plain words', /ran out of memory\. The app can check a file this big/.test(why), why);
  p.code = wasm;
  check('and the next check starts over and works', (await p.ask('checks_run', { file: 1, sets: ['A'] }))[0].result.outcomes[0].verdict === 'fail');
  p.checks.close(1);
}
{
  // a Worker whose core doesn't load, and one that fails as it starts: the page's core takes over
  for (const [what, make] of [
    ['whose core does not load', (p) => (p.code = new Uint8Array(4))],
    ['that fails as it starts', (p) => (p.spawn = () => {
      const w = { onmessage: null, onerror: null, terminate() {}, postMessage: () => setTimeout(() => w.onerror({}), 0) };
      return w;
    })],
  ]) {
    const p = await page();
    make(p);
    p.open(0, csv, 'local://x.csv');
    const [r] = await p.ask('checks_run', { file: 0, sets: ['A'] });
    check(`a Worker ${what}: the page's core runs the check`, r.result.outcomes[0].count === 10, r);
  }
  // asked after it ended
  const far = await farCore(thread, wasm);
  const mid = failure(() => far.call('hash', null, new ArrayBuffer(8)));
  far.end();
  check('a core ended while it works, and after, says it stopped', /stopped/.test((await mid)?.message) && /stopped/.test((await failure(() => far.call('hash', null)))?.message));
  const plain = await farCore(thread, wasm);
  check("the core's own errors come through as they are", (await failure(() => plain.call('nothing', null)))?.message.includes('nothing') && (await plain.call('hash', null, new ArrayBuffer(8))).length === 64);
  check('bytes come back as bytes', (plain.call('import_file', { file: 0, path: 'x.csv' }, new TextEncoder().encode(csv).buffer), (await plain.call('dump', { file: 0 })) instanceof ArrayBuffer));
  plain.end();
}

// ---------- a folder run ----------
{
  threads.length = 0;
  let going = 0;
  let most = 0;
  /** How many files a read waits for before it goes on (their Workers start in their own time). */
  let beside = 3;
  const p = await page({
    size: async (path) => Number(path.split('/')[1]) * 2 ** 20,
    read: async (path, into) => {
      most = Math.max(most, ++going);
      if (beside > 1) await until(() => most >= beside);
      else await new Promise((r) => setTimeout(r, 30));
      going--;
      if (path.startsWith('bad')) throw new Error('not a recording');
      p.open(50, csv, path);
      return into(p.core('dump', { file: 50 }));
    },
  });
  await p.ask('check_set_save', { set: { ...set('A', 'a < 50'), files: ['*/1*'] }, replacing: null });
  await p.ask('check_set_save', { set: set('No', 'zz < 1'), replacing: null });
  const one = (path) => p.ask('checks_run_path', { path, sets: ['A', 'No'], adjust: null });
  const small = await Promise.all([one('x/10'), one('y/10'), one('z/10')]);
  check('small files are read together', most === 3, most);
  check('a set for other files, or with nothing to run, is left out', small.every((r) => r.map((x) => x.set).join() === 'A'), small);
  [most, beside] = [0, 1];
  await Promise.all([one('x/200'), one('y/200'), one('z/200')]);
  check('big files are read one at a time', most === 1, most);
  check('a file that does not read says why, in plain text', (await failure(() => one('bad/1'))) === 'not a recording');
  check('and holds up none after it', (await one('x/12')).length === 1);
  check("every file's Worker is gone after it", threads.length === 8 && threads.every((t) => t.ended), threads.length);
  forgetSets();
}

// ---------- your sets and the folder's ----------
{
  const p = await page();
  const names = async () => (await p.ask('check_sets_list')).map((s) => s.name).join();
  store.set('tlmbench.checkSets', '{');
  check('a list that does not read is none', (await names()) === '');
  store.set('tlmbench.checkSets', '{}');
  check('nor is one of another shape', (await names()) === '');
  p.checks.setFolder([set('Shared', 'a < 1'), set('mine', 'a < 2')]);
  await p.ask('check_set_save', { set: set('mine', 'a < 3'), replacing: null });
  await p.ask('check_set_save', { set: set('Again', 'a < 4'), replacing: null });
  const l = await p.ask('check_sets_list');
  check("yours win a name over the folder's", (await names()) === 'Again,mine,Shared' && l[1].check[0].expect === 'a < 3', l);
  check("the folder's are named, for its label", p.checks.folderNames().join() === 'Shared,mine');
  await p.ask('check_set_save', { set: set('Once more', 'a < 4'), replacing: 'Again' });
  check('a renamed set leaves its old name', (await names()) === 'mine,Once more,Shared', await names());
  check("the folder's own can't be deleted, and it says why", /Shared is the folder's own set/.test(await failure(() => p.ask('check_set_delete', { name: 'Shared' }))));
  await p.ask('check_set_delete', { name: 'mine' });
  check("deleting yours brings the folder's back", (await p.ask('check_sets_list'))[0].check[0].expect === 'a < 2');
  const text = await p.ask('check_set_text', { name: 'Once more' });
  const back = await p.ask('check_set_read', { text });
  check('a set goes to a file and back', text.includes('schema = 1') && back.name === 'Once more' && back.check[0].expect === 'a < 4', back);
  check('a set needs a name', (await failure(() => p.ask('check_set_save', { set: set(' ', 'a'), replacing: null })))?.message === 'A check set needs a name');
  full = true;
  check('no room in storage says so', /couldn't keep the set/.test(await failure(() => p.ask('check_set_save', { set: set('Z', 'a'), replacing: null }))));
  full = false;
  forgetSets();
  p.checks.setFolder([]);
  check('Reset forgets them', (await names()) === '');
}

console.log(`${bad ? 'FAIL' : 'PASS'} browserchecksdrive: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
