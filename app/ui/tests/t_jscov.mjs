// The coverage hook (jscov.mjs) with a stand-in for the browser: which pages it measures, when it takes their coverage
// and what it writes. What a real page gives it is Playwright's.
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { measure, missed, readRun } from './jscov.mjs';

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

// what no test ran, from a report's file: a line that also has something that ran isn't one, a branch is by its line
const at = (a, z = a) => ({ start: { line: a, column: 0 }, end: { line: z, column: 9 } });
const file = { statementMap: { 0: at(1, 2), 1: at(2), 2: at(4, 5), 3: at(9) }, s: { 0: 3, 1: 0, 2: 0, 3: 0 }, branchMap: { 0: { loc: at(6), locations: [at(6), at(6)] }, 1: { loc: at(7), locations: [at(7), at(8)] } }, b: { 0: [0, 0], 1: [2, 0] } };
check('the lines and branches no test ran', missed(file), 'lines 4-5, 9; branches 6×2, 8');
check('nothing to say of a file that ran whole', missed({ ...file, s: [1, 1, 1, 1], b: [[1, 1], [1, 1]] }), '');
console.log(`${bad ? 'FAIL' : 'PASS'} jscov: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
