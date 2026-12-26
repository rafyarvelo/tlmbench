// The coverage hook (jscov.mjs) with a stand-in for the browser: which pages it measures, when it takes their coverage
// and what it writes. What a real page gives it is Playwright's.
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { mapped, measure, missed, readNode, readRun } from './jscov.mjs';

let ok = 0;
let bad = 0;
const check = (name, got, want) => {
  const same = JSON.stringify(got) === JSON.stringify(want);
  if (same) ok++;
  else bad++;
  console.log(`  ${same ? 'ok  ' : 'FAIL'} ${name}${same ? '' : `: got ${JSON.stringify(got)}`}`);
};

const log = [];
const app = { url: 'http://127.0.0.1:4100/assets/app-1a.js', scriptId: '7', source: 'let a;', functions: [] };
const other = { url: 'http://127.0.0.1:4100/index.html', scriptId: '8', source: 'let b;', functions: [] };
let pages = 0;
const newPage = (ctx, broken) => {
  const id = ++pages;
  const p = {
    coverage: {
      startJSCoverage: async (o) => (log.push(`start ${id} ${o.resetOnNavigation}`), broken ? Promise.reject(new Error('no')) : undefined),
      stopJSCoverage: async () => (log.push(`stop ${id}`), id === 5 ? Promise.reject(new Error('crashed')) : [app, other]),
    },
    goto: async (url) => (log.push(`goto ${id} ${url}`), 'loaded'),
    reload: async () => log.push(`reload ${id}`),
    close: async () => (log.push(`close ${id}`), ctx.list.splice(ctx.list.indexOf(p), 1)),
    context: () => ctx,
  };
  ctx.list.push(p);
  ctx.heard.forEach((f) => f(p));
  return p;
};
const newContext = () => {
  const ctx = { list: [], heard: [], on: (_, f) => ctx.heard.push(f), pages: () => [...ctx.list], newPage: async (b) => newPage(ctx, b), close: async () => log.push('close context') };
  return ctx;
};
const chromium = {
  launch: async (o) => {
    const all = [];
    const add = () => (all.push(newContext()), all.at(-1));
    return { options: o, contexts: () => all, newContext: async () => add(), newPage: async () => newPage(add()), close: async () => log.push('close browser') };
  },
};
const out = mkdtempSync(join(tmpdir(), 'tlm-jscov-'));
const took = () => log.splice(0);
measure(chromium, out, 't_some');

const b = await chromium.launch({ args: ['--x'] });
check('the browser starts as the test asked', b.options, { args: ['--x'] });
const ctx = await b.newContext();
const one = await ctx.newPage();
check('a page is measured once, from before it loads', took(), ['start 1 false']);
check('it loads as asked, with nothing taken the first time', [await one.goto('a'), ...took()], ['loaded', 'goto 1 a']);
await one.goto('b');
await one.reload();
check('each load after it is a measure of its own', took(), ['stop 1', 'start 1 false', 'goto 1 b', 'stop 1', 'start 1 false', 'reload 1']);
newPage(ctx); // a window the page opened
await one.close();
check('its coverage is taken before it closes', took(), ['start 2 false', 'stop 1', 'close 1']);
await ctx.close();
check('and before its context closes', took(), ['stop 2', 'close context']);
await b.newPage();
await ctx.newPage(true);
const last = await b.newContext();
await last.newPage();
await b.close();
check('and before the browser does, each page once; one that couldn\'t start is left alone', took(), ['start 3 false', 'start 4 false', 'start 5 false', 'stop 3', 'stop 5', 'close browser']);
const files = readdirSync(out).sort();
check('a file per load, none for a page that crashed', files, ['t_some-1.json', 't_some-2.json', 't_some-3.json', 't_some-4.json', 't_some-5.json']);
const read = files.map((f) => JSON.parse(readFileSync(join(out, f), 'utf8')));
check('only the UI\'s own scripts are kept', read.map((r) => r.map((s) => s.url)), files.map(() => [app.url]));
check('a script\'s text is written once per test', read.map((r) => r[0].source ?? null), ['let a;', null, null, null, null]);
rmSync(out, { recursive: true, force: true });

// the viewer runs from two builds: the one with source maps, and the one the CLI and the app embed, without
const run = mkdtempSync(join(tmpdir(), 'tlm-jscov-'));
const whole = (n) => [{ functionName: '', ranges: [{ startOffset: 0, endOffset: n, count: 1 }] }];
const [bare, withMap] = ['let a;\n', 'let a;\n//# sourceMappingURL=data:x\n'];
writeFileSync(join(run, 'a.json'), JSON.stringify([{ url: 'http://127.0.0.1:1/assets/v-1.js', source: bare, functions: whole(bare.length) }]));
writeFileSync(join(run, 'b.json'), JSON.stringify([{ url: 'http://127.0.0.1:2/x/assets/v-1.js', source: withMap, functions: whole(withMap.length) }]));
const { sources, results } = readRun(run);
check('a script two tests loaded is one, with the text that has its source map', [...sources], [['http://ui/assets/v-1.js', withMap]]);
check('and its range ends with the code in both', [...results()].map((r) => r[0].functions[0].ranges[0].endOffset), [6, 6]);
rmSync(run, { recursive: true, force: true });

// what the tests without a page ran: Node's own files, of the page's sources as Node reads them (types blanked out)
const folder = mkdtempSync(join(tmpdir(), 'tlm-jscov-'));
const text = 'export const twice = (n: number): number => 2 * n;\n';
mkdirSync(join(folder, 'src/deep'), { recursive: true });
mkdirSync(join(folder, 'node'));
writeFileSync(join(folder, 'src/deep/a.ts'), text);
writeFileSync(join(folder, 'src/deep/b.svelte.ts'), text);
const src = pathToFileURL(join(folder, 'src')).href;
const entry = (url, end) => ({ scriptId: '3', url, functions: [{ functionName: '', ranges: [{ startOffset: 0, endOffset: end, count: 1 }] }] });
const suffix = '\n\n//# sourceURL='.length;
writeFileSync(join(folder, 'node/one.json'), JSON.stringify({ result: [entry(`${src}/deep/a.ts?boot=2`, text.length + suffix + src.length + 10), entry(`${src}/deep/b.svelte.ts`, 900), entry('node:fs', 50), entry('file:///elsewhere/a.ts', text.length)] }));
const n = readNode(folder, join(folder, 'src'));
const [first] = [...n.results()];
check('a source a test ran in Node is one, by its name; what was compiled first or is elsewhere is not', first.map((s) => s.url), ['http://ui/node/deep/a.ts']);
check('its range ends with its text', first[0].functions[0].ranges[0].endOffset, text.length);
const [js, map] = n.sources.get('http://ui/node/deep/a.ts').split('\n//# sourceMappingURL=data:application/json;charset=utf-8;base64,');
const m = JSON.parse(Buffer.from(map, 'base64').toString());
check('its text has the types blanked out, and a map to the source as written', [js.length, js.includes('number'), mapped(n.sources.get('http://ui/node/deep/a.ts')), m.sources, m.sourcesContent[0] === text], [text.length, false, true, ['../../src/deep/a.ts'], true]);
check('with each word where it was', m.mappings.split(',').slice(0, 3), ['AAAA', 'OAAO', 'MAAM']);
check('a run without such tests has none', readNode(join(folder, 'src'), folder).files, []);
rmSync(folder, { recursive: true, force: true });

// what no test ran, from a report's file: a line that also has something that ran isn't one, a branch is by its line
const at = (a, z = a) => ({ start: { line: a, column: 0 }, end: { line: z, column: 9 } });
const file = { statementMap: { 0: at(1, 2), 1: at(2), 2: at(4, 5), 3: at(9) }, s: { 0: 3, 1: 0, 2: 0, 3: 0 }, branchMap: { 0: { loc: at(6), locations: [at(6), at(6)] }, 1: { loc: at(7), locations: [at(7), at(8)] } }, b: { 0: [0, 0], 1: [2, 0] } };
check('the lines and branches no test ran', missed(file), 'lines 4-5, 9; branches 6×2, 8');
check('nothing to say of a file that ran whole', missed({ ...file, s: [1, 1, 1, 1], b: [[1, 1], [1, 1]] }), '');
console.log(`${bad ? 'FAIL' : 'PASS'} jscov: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
