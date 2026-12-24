// A layout file read as untrusted text (src/layoutfile.ts): what the app writes comes back as it was, every field that holds
// something else is left out, and a file that can't be a layout says why. No browser and no core.
import { checker } from './browserhost.mjs';

const { check, failure, done } = checker('layoutfile');
const { layoutOf, readLayout, LAYOUT_FILE } = await import('../src/layoutfile.ts');
const { slotsUsed, fromWorkspace, toWorkspace } = await import('../src/workspaces.ts');
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const sorted = (v) => (Array.isArray(v) ? v.map(sorted) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sorted(v[k])])) : v);

// ---------- every field a layout has ----------
const full = {
  schema: 1,
  name: 'Flight review',
  by: 'a.chen',
  files: [
    { path: 'day 1/a.csv', slot: 1 },
    { path: 'day 1/b.csv', slot: 2, align: { method: 'plugin', seconds: 1.5, channel: 'temp', plugin: 'peak', params: '{"n": 2}', locked: true, knots: [['1790000000000000000', '1790000001500000000'], ['1790000009000000000', '1790000010500000001']], pairs: [[1, 2.5]] } },
  ],
  view: [-1, 12.25],
  recipes: [{ name: 'power', expr: 'volts * amps', unit: 'W', category: 'Energy', decimals: 2 }],
  events: { hidden: ['alarm', ''], follow: false },
  panes: [
    { channels: ['volts', 'temp·2'], name: 'Power', axis: { u0: { range: 'fixed', min: 0, max: 30, dec: 1, label: 'Bus', log: false }, u1: { range: 'robust' } }, h: 200, grow: 1.5 },
    { channels: ['volts'], beside: true, view: 'both', widths: { n: 60, 'c:volts': 120 }, tableH: 180, sort: [{ col: 't', desc: true }, { col: 'c:volts', desc: false }], filters: { 'c:volts': '> 1.5 and < 9' }, tfilt: { scope: 'file', apply: true }, hide: ['temp·2'] },
    { channels: ['lat', 'lon'], under: true, view: 'xy', x: 'lon', xyEqual: true, xyView: [0, 1, -2, 2] },
    { channels: ['volts'], view: 'gauges', widgets: { volts: { type: 'arc', min: 0, max: 30, size: '2x2', hold: false, tol: 5, trail: 10, inputs: { a: 'volts' }, params: { color: 'red' } } }, tileStat: { volts: { show: 'max', over: 'file' } }, checkTiles: [{ set: 'Limits', check: 'Volts' }] },
    { channels: [], view: 'stats', over: 'ab' },
  ],
};
check('all of it comes back as it was written', same(sorted(readLayout(JSON.stringify(full))), sorted(full)), readLayout(JSON.stringify(full)));
const names = ['volts', 'temp', 'lat', 'lon'];
const mine = { panes: fromWorkspace(full, names).panes };
check('and what the app saves of its panes reads back the same', same(sorted(layoutOf(toWorkspace('x', mine.panes, names))), sorted(toWorkspace('x', mine.panes, names))));

// ---------- fields that hold something else ----------
const only = (p, more = {}) => layoutOf({ name: 'x', panes: [{ channels: ['a'], ...p }], ...more });
const junk = [null, 'x', -1, 1e999, true, [], {}, [[]], { a: 1 }, '<img src=x onerror=alert(1)>'];
/** Every place in `v`, replaced by junk in turn: it reads, or it says why it doesn't, and it never holds a wrong kind. */
const kinds = (v) => (v === null ? 'null' : Array.isArray(v) ? 'list' : typeof v);
let tried = 0;
const broken = [];
const walk = (at) => {
  const here = at.reduce((o, k) => o[k], full);
  if (at.length)
    for (const j of junk) {
      const copy = structuredClone(full);
      at.slice(0, -1).reduce((o, k) => o[k], copy)[at.at(-1)] = j;
      tried++;
      let got;
      try {
        got = layoutOf(copy);
      } catch (e) {
        if (!/^(it isn't a layout|it has no name|it was made by)/.test(e.message)) broken.push([at.join('.'), j, e.message]);
        continue;
      }
      // what stands there now, if anything, is of the kind the field has
      const now = at.reduce((o, k) => o?.[k], got);
      if (now !== undefined && kinds(now) !== kinds(here) && !Array.isArray(at.slice(0, -1).reduce((o, k) => o?.[k], full))) broken.push([at.join('.'), j, now]);
      fromWorkspace(got, names);
      slotsUsed(got);
    }
  if (here && typeof here === 'object') for (const k of Object.keys(here)) walk([...at, Array.isArray(here) ? Number(k) : k]);
};
walk([]);
check(`junk in any of ${tried / junk.length} places is left out, and what is left still opens`, tried > 500 && !broken.length, broken.slice(0, 5));
check('a field a layout does not have is left behind', same(sorted(only({ onclick: 'x', html: '<b>' }, { extra: { deep: 1 } })), {  name: 'x', panes: [{ channels: ['a'] }], schema: 1 }), only({ onclick: 'x' }));
const proto = readLayout('{"name":"x","__proto__":{"polluted":1},"panes":[{"channels":[],"__proto__":{"polluted":1},"widgets":{"__proto__":{"type":"arc"},"a":{"type":"arc"}},"constructor":{"prototype":{"polluted":1}}}]}');
check('no name reaches the prototype of anything', {}.polluted === undefined && proto.polluted === undefined && proto.panes[0].polluted === undefined && same(Object.keys(proto.panes[0].widgets), ['a']), proto);
check('a mode, a size and a statistic it does not know are the defaults', same(only({ view: 'iframe', tileStat: { a: { show: 'evil' } }, widgets: { a: { size: 'XXL' } } }).panes[0], { channels: ['a'], widgets: { a: {} }, tileStat: {} }), only({ view: 'iframe', tileStat: { a: { show: 'evil' } }, widgets: { a: { size: 'XXL' } } }).panes[0]);
check('numbers no pane can have are left out', same(only({ h: -5, grow: 1e9, tableH: 1e300, xyView: [1, 0, 0, 1], widths: { n: 0, t: 1e6, 'c:a': 90 } }).panes[0], { channels: ['a'], widths: { 'c:a': 90 } }));
check('a span that runs backwards, or for centuries, is none', only({}, { view: [5, 1] }).view === undefined && only({}, { view: [0, 1e300] }).view === undefined);
check('a name keeps to one line of 60, with nothing that turns its text around', only({}, { name: ` a\u202Eb\u0000\n${'c'.repeat(99)}` }).name === `ab${'c'.repeat(58)}`);

// ---------- its files and their alignment ----------
const paths = ['../secret.csv', '/etc/passwd', 'a/../../b.csv', 'C:\\x.csv', 'file:///x', 'a//b.csv', './a.csv', '', 'a\u0000.csv'];
check('a path that leaves the folder is left out', only({}, { files: paths.map((path) => ({ path, slot: 1 })) }).files.length === 0, only({}, { files: paths.map((path) => ({ path, slot: 1 })) }).files);
check('any other name a file may have is kept', same(only({}, { files: ['día 1/run 12:30 (2).csv', '..a.csv'].map((path) => ({ path, slot: 1 })) }).files.map((f) => f.path), ['día 1/run 12:30 (2).csv', '..a.csv']));
const knots = (k) => only({}, { files: [{ path: 'b.csv', slot: 2, align: { method: 'manual', seconds: 1, knots: k } }] }).files[0].align;
check('an alignment keeps its map, unlocked unless it says so', same(knots([['0', '5']]), { method: 'manual', seconds: 1, knots: [['0', '5']], locked: false, pairs: [] }), knots([['0', '5']]));
check('a map that is not times going up is none', [[['0', '5'], ['0', '9']], [['0', '5'], ['3', '5']], [['1e9', '2']], [[0, 5]], [['0']], [['9223372036854775808', '0']], ['x']].every((k) => knots(k) === undefined));
check('files a tab could not hold are refused before anything counts them', /asks for 4294967295 files/.test(await failure(() => only({ channels: ['x·4294967295'] }))));

// ---------- not a layout ----------
const why = (t) => failure(() => readLayout(t));
check('what is not JSON', /isn't a layout file/.test(await why('hello')) && /isn't a layout file/.test(await why('')));
check('JSON that is something else', (await Promise.all(['null', '[]', '3', '{}', '{"name":"x"}', '{"name":"x","panes":{}}', '{"name":"x","panes":[1]}', '{"name":"x","panes":[{"channels":[1]}]}'].map(why))).every((w) => w === "it isn't a layout"));
check('one with no name', (await why('{"panes":[]}')) === 'it has no name' && (await why('{"panes":[],"name":" \\u202e "}')) === 'it has no name');
check('one of a newer version', /newer version/.test(await why('{"schema":2,"name":"x","panes":[]}')));
check('one with too many panes', /more than 2000 panes/.test(await failure(() => layoutOf({ name: 'x', panes: Array(2001).fill({ channels: [] }) }))));
check('its files are known by their names', LAYOUT_FILE.test('Climb.TLMVIEW.json') && !LAYOUT_FILE.test('climb.json') && !LAYOUT_FILE.test('a.tlmview.json.csv'));
done();
