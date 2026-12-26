// Several files in one browser tab, without a browser: the page itself over the real WASM core (browserhost.mjs). Files join one
// timeline and close up again, every alignment method finds the map the app's does, an estimator plugin runs in the page's
// sandbox, a recipe reads two files, and how a pair was left is kept in this browser by what the files hold, else read from
// the folder's `.tlmbench/timemaps/`. The interface's side is in t_browsertogether.js.
// Needs the core as WASM (just viewer); without it the test says so and passes. The plugin's part needs the template built.
import { existsSync, readFileSync } from 'node:fs';
import { boot, checker, Dir, needsCore } from './browserhost.mjs';

needsCore('browsertogetherdrive');
const { check, failure, done } = checker('browsertogetherdrive');
const { identityOf } = await import('../src/browser-kept.ts');

// ---------- what a file is, whatever it is called ----------
const H = '0123456789abcdef';
const D = 'aaaabbbbcccc';
for (const [entry, id] of [
  [`a.csv-120-${H}`, `120-${H}`],
  [`b_2.csv-120-${H}`, `120-${H}`],
  [`a.csv-120-${H}-i${D}`, `120-${H}-i${D}`],
  [`x.pkt-9-${H}-${D}`, `9-${H}`],
  [`x.pkt-9-${H}-${D}-gps`, `9-${H}-gps`],
  [`x.pkt-9-${H}-${D}-gps-2_x`, `9-${H}-gps-2_x`],
  [`x.demo-9-${H}-p${D}`, `9-${H}`],
  [`x.demo-9-${H}-p${D}-a${H}`, `9-${H}`],
  [`x.pkt-9-${H}-${D}-a${H}`, `9-${H}`],
  [`x.pkt-9-${H}-${D}-gps-a${H}`, `9-${H}-gps`],
  [`x.pkt-9-${H}-${D}-p${D}-a${H}`, `9-${H}`],
  ['odd', 'odd'],
]) check(`${entry} is ${id}`, identityOf(entry) === id, identityOf(entry));

// ---------- two runs of one signal, the second 0.4 s into the first ----------
const wave = (t) => Math.sin(t * 3.1) + Math.cos(t * 7.7) + 0.3 * Math.sin(t * 23);
const csv = (n, at, more = '') => `t,sig,tow\n${Array.from({ length: n }, (_, i) => `${i / 100},${wave(at + i / 100)},${100 + at + i / 100}`).join('\n')}\n${more}`;
const files = { 'a.csv': csv(1200, 0), 'day 2': { 'b.csv': csv(900, 0.4) } };
const kept = 'schema = 1\nprimary = "day 2/b.csv"\nfile = "a.csv"\nmethod = "manual"\nseconds = 1.5\nlocked = true\nknots = [[0, 1500000001]]\n';
const folder = new Dir('runs', { ...files, '.tlmbench': { timemaps: { 'b--a.toml': kept, 'bad.toml': 'schema = 9' }, recipes: { 'loud.toml': 'schema = 1\n\n[[recipe]]\nname = "loud"\nexpr = "sig * 10"\nautomatic = false\n' } } });
const p = await boot({ folder });
const { path } = await p.openFolder();
const [A, B] = ['local://runs/a.csv', 'local://runs/day 2/b.csv'];
const [a, b] = [await p.open(A), await p.open(B)];
const set = (ids, group = null) => p.invoke('group_set', { group, members: ids.map((file) => ({ file, knots: [] })), progress: null });
let g = await set([a.id, b.id]);
check('two files are one tab: channels numbered on, the second named ·2', g.info.channels.map((c) => c.name).join() === 't,sig,tow,t·2,sig·2,tow·2' && g.slots[1].first === 3, g.slots);
check('with an id no file has', ![a.id, b.id].includes(g.id) && (await p.open(A)).id !== g.id, g.id);
check('...the same when a file joins or goes', (await set([b.id, a.id], g.id)).id === g.id);
g = await set([a.id, b.id], g.id);
check('its state as it is now', (await p.invoke('group_state', { group: g.id })).slots.length === 2);

// ---------- the alignment methods ----------
const est = (method, group = g.id) => p.invoke('align_estimate', { group, slot: 1, method });
const start = (r) => Number(r.knots.length === 1 ? BigInt(r.knots[0][1]) - BigInt(r.knots[0][0]) : BigInt(r.knots[0][1]) - ((BigInt(r.knots[1][1]) - BigInt(r.knots[0][1])) * BigInt(r.knots[0][0])) / (BigInt(r.knots[1][0]) - BigInt(r.knots[0][0]))) / 1e9;
const near = (x, y, tol) => Math.abs(x - y) < tol;
check('Align starts and Same clock', start(await est({ method: 'starts' })) === 0 && (await est({ method: 'clock' })).knots.every(([x, y]) => x === y));
check('Offset', near(start(await est({ method: 'manual', seconds: -0.25 })), -0.25, 1e-9));
const x = await est({ method: 'xcorr', channel: 'sig', windows: null });
check('Cross-correlation finds the shift, with how well it fits', near(start(x), 0.4, 0.002) && x.quality > 0.95 && x.channel === 'sig' && /^Matched on sig/.test(x.note), x);
check('Time channel', near(start(await est({ method: 'timesource', channel: 'tow', in_target: null })), 0.4, 1e-6));
check('Sync points', near(start(await est({ method: 'sync', pairs: [['1000000000', '1400000000']] })), 0.4, 1e-9));
check('a channel only one file has says so', /Both files need a channel named nope/.test(await failure(() => est({ method: 'xcorr', channel: 'nope' }))));
const moved = await p.invoke('group_map', { group: g.id, slot: 1, knots: x.knots });
check('the map found moves the file: the tab spans both', near(Number(moved.slots[1].knots[0][1]) / 1e9, Number(x.knots[0][1]) / 1e9, 1e-9) && moved.range[0] === '0', moved.range);
const at = await p.invoke('values_at', { file: g.id, tab: 1, channels: [1, 4], t: '5000000000' });
check('one moment reads the same in both', near(at[0].value, at[1].value, 0.05), at);

// ---------- a recipe that reads both ----------
await p.invoke('recipe_save', { recipe: { name: 'gap', expr: 'sig - `b sig`', automatic: false }, replacing: null });
const chk = await p.invoke('derive_check', { file: g.id, expr: 'sig - "sig·2"', prefixes: ['a', 'b'] });
check('the Derive dialog previews it', chk.error === null && chk.preview.values === 1200, chk);
const r = await p.invoke('derive_apply', { file: a.id, recipes: ['gap'], exclude: [], group: g.id, prefixes: ['a', 'b'] });
check('and the primary gets the channel', r.derived.map((d) => d.name).join() === 'gap' && !r.skipped.length, r.skipped);
const gap = await p.invoke('values_at', { file: a.id, tab: 1, channels: [3], t: '5000000000' });
check('...the two runs apart, as lined up', near(gap[0].value, 0, 0.2), gap);
const alone = await p.invoke('derive_apply', { file: a.id, recipes: ['gap'], exclude: [], group: null });
check('alone, the file says what it lacks', alone.skipped[0]?.name === 'gap' && /no channel called b sig/.test(alone.skipped[0].why), alone.skipped);

// ---------- a table's summary, and checks, once the values change ----------
const all = { t0: '0', t1: '13000000000' };
const sum = (query = null) => p.invoke('table_summary', { file: g.id, channel: 5, span: all, query, percentiles: [0.5], token: 71 });
const scale = (file, by) => p.invoke('adjust_apply', { file, adjust: by === 1 ? [] : [{ channel: 'tow', scale: by }], recipes: [], exclude: [], progress: null });
const own900 = await sum();
check("a table's summary reads the second file's own samples", own900.count === 900 && near(own900.min, 100.4, 1e-6) && near(own900.percentiles[0], 104.895, 1e-6), own900);
await p.invoke('table_query', { file: g.id, span: all, filters: [{ col: 'c2', expr: '>= 105' }], sort: [], token: 70, dropToken: null });
const filtered = await sum(70);
check("...and its values at the first file's rows, once a filter keeps some", filtered.count === 700 && near(filtered.min, 105, 0.02), filtered);
await scale(b.id, 10);
check('a scale on the second file: both have the new values', near((await sum()).min, 1004, 1e-6) && near((await sum(70)).min, 1050, 0.2), [await sum(), await sum(70)]);
const inner = (expr) => p.invoke('recipe_save', { recipe: { name: 'inner', expr, automatic: false }, replacing: null });
await inner('tow');
await p.invoke('recipe_save', { recipe: { name: 'outer', expr: 'inner + 0', automatic: false }, replacing: null });
await p.invoke('check_set_save', { set: { schema: 1, name: 'Limits', runs_on_any_file: true, info_groups: [], check: [{ name: 'Outer', kind: 'check', group: 'Limits', expect: 'max(outer) < 200', severity: 'fail', grace: 0, settle: 0, enabled: true }] }, replacing: null });
const verdict = async (file) => (await p.invoke('checks_run', { file, sets: ['Limits'] }))[0].result.outcomes[0].verdict;
check('each file of the tab has its own verdict, on the values as scaled', (await verdict(a.id)) === 'pass' && (await verdict(b.id)) === 'fail', [await verdict(a.id), await verdict(b.id)]);
await scale(b.id, 1);
check('the scale undone, the second passes', (await verdict(b.id)) === 'pass');
await inner('tow * 100');
check('a recipe inside the one a check names is edited: both fail', (await verdict(a.id)) === 'fail' && (await verdict(b.id)) === 'fail');
for (const name of ['outer', 'inner']) await p.invoke('recipe_delete', { name });
await p.invoke('check_set_delete', { name: 'Limits' });
await p.invoke('table_query', { file: g.id, span: all, filters: [], sort: [], token: 72, dropToken: 70 });

// ---------- how a pair was left ----------
const find = (primary, file, f = path) => p.invoke('timemap_find', { folder: f, primary, file });
check('a pair nobody aligned has nothing', (await find(a.id, b.id)) === null);
const shared = await find(b.id, a.id);
check("the folder's alignment is found by the files' names in it, to the nanosecond", shared?.method === 'manual' && shared.locked && shared.knots[0][1] === '1500000001', shared);
check('what its file leaves out is empty, as the app reads it', JSON.stringify(['pairs', 'channel', 'in_target', 'plugin', 'params'].map((k) => shared[k])) === '[[],"","","",""]', shared);
const map = { folder: path, primary: a.id, file: b.id, method: 'timesrc', seconds: 0, channel: 'tow', inTarget: '', plugin: '', params: '', locked: true, knots: [['0', '400000003']], pairs: [] };
await p.invoke('timemap_save', { map });
await p.invoke('timemap_save', { map: { ...map, primary: b.id, file: a.id, locked: false } });
check('yours is kept, and wins over the folder’s', (await find(a.id, b.id)).channel === 'tow' && (await find(b.id, a.id)).method === 'timesrc' && JSON.parse(p.store.get('tlmbench.timemaps')).length === 2);
await p.invoke('timemap_save', { map: { ...map, knots: [['0', '5']] } });
check('saved again, a pair is kept once', JSON.parse(p.store.get('tlmbench.timemaps')).length === 2 && (await find(a.id, b.id)).knots[0][1] === '5');
const [renamed] = p.add({ 'renamed.csv': files['a.csv'] });
check('a copy under another name is the same file', (await find((await p.open(renamed)).id, b.id, ''))?.channel === 'tow');
check('nothing was written to the folder', folder.all.get('.tlmbench').all.get('timemaps').all.size === 2 && folder.all.size === 3);
// tabs that come back open their files while the folder is still being read, as a reload does (a slow folder here)
const dirOf = folder.getDirectoryHandle.bind(folder);
folder.getDirectoryHandle = async (...x) => (await new Promise((r) => setTimeout(r, 400)), dirOf(...x));
await p.invoke('config_use', { folder: null });
const [, early, lib] = await Promise.all([p.invoke('list_folder', { path }), p.open(A, { recipes: ['loud'] }), p.invoke('recipes_list')]);
check("a file that opens while the folder is read has the folder's recipe", early.derived.map((d) => d.name).join() === 'loud' && !early.skipped.length, early.skipped);
check('...and the list waits for it too', lib.map((r) => r.name).sort().join() === 'gap,loud', lib);
folder.getDirectoryHandle = () => new Promise(() => {});
void p.invoke('list_folder', { path });
check("a folder that never answers doesn't hold a file up", (await Promise.race([p.open(A), new Promise((r) => setTimeout(() => r(null), 8000))]))?.info.channels.length === 3);
folder.getDirectoryHandle = dirOf;
await p.idle();

// ---------- a reload ----------
const q = await boot({ store: p.store, opfs: p.opfs });
const [a2, b2] = [await q.open(A), await q.open(B)];
check('after a reload the files come back from the browser, with how they were lined up', globalThis.__tlmCache === 'restored' && (await q.invoke('timemap_find', { folder: path, primary: a2.id, file: b2.id }))?.knots[0][1] === '5');
await q.invoke('close', { file: b2.id });
check('a file that is closed has none', /not open/.test(await failure(() => q.invoke('timemap_find', { folder: path, primary: a2.id, file: b2.id }))));
await q.invoke('reset_app', { kinds: ['alignments'] });
check('Reset app forgets them', !q.store.has('tlmbench.timemaps'));
const { setItem } = localStorage;
localStorage.setItem = () => {
  throw new Error('QuotaExceededError');
};
const b3 = await q.open(B);
check("a browser with no room left says how they line up isn't kept", /storage for the page is full, so how these files line up isn't kept/.test(await failure(() => q.invoke('timemap_save', { map: { ...map, primary: a2.id, file: b3.id } }))));
localStorage.setItem = setItem;

// ---------- a packet file: a type is a file of its own, to be put in one tab ----------
const DESC = { schema: 1, name: 'Two types', files: ['*.pkt'], endian: 'little', header_size: 0, packets: { sync: 'EB90', header_size: 6, length: { offset: 2, type: 'u16' }, id: { offset: 4, type: 'u8' } }, packet_types: [{ id: 1, name: 'gps', record_size: 4, time: { source: 'field', field: 't', unit: 'ms' }, fields: [{ name: 't', type: 'u16', offset: 6 }, { name: 'alt', type: 'i16', offset: 8 }] }, { id: 2, name: 'imu', record_size: 2, time: { source: 'index' }, fields: [{ name: 'ax', type: 'i16', offset: 6 }] }] };
const packet = (kind, ...payload) => [0xeb, 0x90, payload.length, 0, kind, 0, ...payload];
const packets = new Uint8Array([...packet(1, 0, 0, 5, 0), ...packet(2, 7, 0, 8, 0), ...packet(1, 100, 0, 6, 0)]);
const s = await boot({ store: new Map([['tlmbench.descriptors', JSON.stringify([{ id: 'two', descriptor: DESC }])]]), folder: new Dir('logs', { 'run.pkt': packets }) });
await s.openFolder();
const P = 'local://logs/run.pkt';
const parts = await s.invoke('packet_parts', { path: P });
check('a packet file names its types', parts.join() === 'gps,imu', parts);
check('and opened whole says to open them each', /2 packet types/.test(await failure(() => s.open(P))));
const types = [await s.open(P, { part: 'gps' }), await s.open(P, { part: 'imu' })];
const pg = await s.invoke('group_set', { group: null, members: types.map((t) => ({ file: t.id, knots: [] })) });
check('its types share a tab', pg.info.channels.map((c) => c.name).join() === 't,alt,ax·2', pg.info.channels);

// ---------- an estimator plugin, in the page's sandbox ----------
const PLUGIN = new URL('../../../plugins/template-estimator/target/wasm32-wasip2/release/my_estimator.wasm', import.meta.url);
if (!existsSync(PLUGIN)) console.log('  (skipped: the template estimator is not built)');
else {
  const plugin = readFileSync(PLUGIN);
  const peak = (at, n = 1000) => `t,x\n${Array.from({ length: n }, (_, i) => `${i / 100},${Math.max(0, 5 - Math.abs(i / 100 - at))}`).join('\n')}\n`;
  const store = new Map([['tlmbench.settings', JSON.stringify({ trustedPluginFolders: ['local-folder://peaks/.tlmbench/plugins'] })]]);
  const e = await boot({ store, folder: new Dir('peaks', { 'p.csv': peak(4), 'q.csv': peak(2.5), 'r.csv': 't,y\n0,1\n1,2\n', 'long.csv': peak(9, 200_000), '.tlmbench': { plugins: { 'peak.wasm': plugin } } }) });
  await e.openFolder();
  const rows = await e.invoke('plugins_list');
  check('the folder’s plugin is listed as an alignment method', rows.length === 1 && rows[0].kind === 'estimator' && rows[0].name === 'peak' && rows[0].status.state === 'loaded', rows);
  const ids = [];
  for (const n of ['p', 'q', 'r', 'long']) ids.push((await e.open(`local://peaks/${n}.csv`)).id);
  const eg = await e.invoke('group_set', { group: null, members: ids.map((file) => ({ file, knots: [] })) });
  const run = (params, slot = 1, name = 'peak') => e.invoke('align_estimate', { group: eg.id, slot, method: { method: 'plugin', name, params } });
  const found = await run('{"channel":"x"}');
  check('it lines the file up on the channel it asked for', start(found) === 1.5 && found.note === 'Peaks of x matched' && found.quality === 1, found);
  check('its own mistakes are passed on', /^Error: peak: give the channel to match on|^peak: give the channel to match on/.test(await failure(() => run(''))), await failure(() => run('')));
  check('a file without that channel says so', /Both files need a channel named x/.test(await failure(() => run('{"channel":"x"}', 2))));
  check('a plugin that is not there says where they are', /No alignment plugin named other/.test(await failure(() => run('', 1, 'other'))));
  globalThis.__tlmPluginLimits = { cpuMs: 1 };
  check('one that runs too long is stopped', /ran for more than/.test((await failure(() => run('{"channel":"x"}', 3))) ?? ''));
  delete globalThis.__tlmPluginLimits;
}
done();
