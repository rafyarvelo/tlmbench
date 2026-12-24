// The coverage hook (jscov.mjs) with a stand-in for the browser: which pages it measures, when it takes their coverage
// and what it writes. What a real page gives it is Playwright's.
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { measure } from './jscov.mjs';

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
check('a file per page, none for a page that crashed', files, ['t_some-1.json', 't_some-2.json', 't_some-3.json']);
const read = files.map((f) => JSON.parse(readFileSync(join(out, f), 'utf8')));
check('only the UI\'s own scripts are kept', read.map((r) => r.map((s) => s.url)), [[app.url], [app.url], [app.url]]);
check('a script\'s text is written once per test', read.map((r) => r[0].source ?? null), ['let a;', null, null]);
rmSync(out, { recursive: true, force: true });
console.log(`${bad ? 'FAIL' : 'PASS'} jscov: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
