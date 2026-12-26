// JavaScript coverage for a report (docs/developers/coverage.md). `run.sh` loads this into every test when
// TLM_JS_COVERAGE names a folder: each page a test opens, in the browser of lib.js or in one of its own, is measured
// from before it loads until it closes, and its scripts go to `<folder>/<test>-<n>.json`, a file per load (a page that
// loads hundreds of times would hold every script of every load until it closes). The tests know nothing of it. Not measured: web workers (Playwright's coverage is the page's own thread) and scripts written into a page
// (the viewer of a one-file export, which is the viewer's own code again).
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const asset = (url) => /\/assets\/[^/?#]+\.js$/.test(url);

/** Measures every page of the browsers `chromium` launches from now on; `out` is the folder, `name` the test's. */
export function measure(chromium, out, name) {
  const on = new WeakMap(); // a page: whether it is being measured (a promise); a context: true once wrapped
  const loaded = new WeakSet();
  const written = new Set();
  let n = 0;
  mkdirSync(out, { recursive: true });

  const begin = (page) => on.set(page, page.coverage.startJSCoverage({ resetOnNavigation: false }).then(() => true, () => false));
  const start = (page) => {
    if (!on.has(page)) {
      begin(page);
      for (const f of ['goto', 'reload']) {
        const go = page[f].bind(page);
        page[f] = async (...a) => {
          if (loaded.has(page) && (await take(page))) await begin(page).get(page);
          loaded.add(page);
          return go(...a);
        };
      }
      const close = page.close.bind(page);
      page.close = async (...a) => (await take(page), close(...a));
    }
    return on.get(page);
  };
  const take = async (page) => {
    if (!(await on.get(page))) return false;
    on.set(page, false);
    try {
      const scripts = (await page.coverage.stopJSCoverage()).filter((s) => asset(s.url));
      // a script's text once per test: it is long, and every page of a test loads the same
      const slim = scripts.map(({ source, ...s }) => {
        if (written.has(s.url)) return s;
        written.add(s.url);
        return { ...s, source };
      });
      if (slim.length) writeFileSync(join(out, `${name}-${++n}.json`), JSON.stringify(slim));
      return true;
    } catch (e) {
      console.log(`  (no coverage of a page: ${e.message})`);
      return false;
    }
  };
  const context = (ctx) => {
    if (on.has(ctx)) return ctx;
    on.set(ctx, true);
    ctx.on('page', (p) => void start(p)); // a window the page opens itself
    const [newPage, close] = [ctx.newPage.bind(ctx), ctx.close.bind(ctx)];
    ctx.newPage = async (...a) => {
      const p = await newPage(...a);
      await start(p);
      return p;
    };
    ctx.close = async (...a) => {
      for (const p of ctx.pages()) await take(p);
      return close(...a);
    };
    return ctx;
  };

  const launch = chromium.launch.bind(chromium);
  chromium.launch = async (...a) => {
    const b = await launch(...a);
    const [newContext, newPage, close] = [b.newContext.bind(b), b.newPage.bind(b), b.close.bind(b)];
    b.newContext = async (...o) => context(await newContext(...o));
    b.newPage = async (...o) => {
      const p = await newPage(...o);
      context(p.context());
      await start(p);
      return p;
    };
    b.close = async (...o) => {
      for (const c of b.contexts()) for (const p of c.pages()) await take(p);
      return close(...o);
    };
    return b;
  };
}

const MAP = '\n//# sourceMappingURL=';
/** Whether a script's text has its source map in it. */
export const mapped = (text) => !!text?.includes(`${MAP}data:`);

/** What a run left in `raw`: its files, each script's text, and `results()`, each file's scripts for a merge. A script
 *  is its name (which has its text's hash in it), since each test serves the page from a port of its own. */
export function readRun(raw) {
  const files = readdirSync(raw).filter((f) => f.endsWith('.json'));
  const scripts = (f) => JSON.parse(readFileSync(join(raw, f), 'utf8')).map((s) => ({ ...s, url: s.url.replace(/^.*\/assets\//, 'http://ui/assets/') }));
  // the text with its source map, where a test had it: the viewer that the CLI and the app embed is the same code without
  const sources = new Map();
  for (const f of files) for (const s of scripts(f)) if (s.source && !mapped(sources.get(s.url))) sources.set(s.url, s.source);
  // a script's whole range ends with its text, map included: ended with the code, the two are the same script
  const ends = new Map([...sources].map(([url, text]) => [url, text.includes(MAP) ? text.lastIndexOf(MAP) : text.trimEnd().length]));
  const cut = (g, end) => ({ ...g, ranges: g.ranges.map((x) => ({ ...x, endOffset: Math.min(x.endOffset, end) })) });
  function* results() {
    for (const f of files) yield scripts(f).map(({ url, functions }) => ({ scriptId: '0', url, functions: functions.map((g) => cut(g, ends.get(url) ?? Infinity)) }));
  }
  return { files, sources, results };
}

/** What no test ran in a file of an Istanbul report: `lines 3, 7-9; branches 12, 20×2` (a branch by the line it starts on). */
export function missed({ statementMap, s, branchMap, b }) {
  const none = new Set();
  const run = new Set();
  for (const [i, { start, end }] of Object.entries(statementMap)) for (let l = start.line; l <= end.line; l++) (s[i] ? run : none).add(l);
  const lines = [];
  for (const l of [...none].filter((l) => !run.has(l)).sort((x, y) => x - y)) {
    if (lines.at(-1)?.[1] === l - 1) lines.at(-1)[1] = l;
    else lines.push([l, l]);
  }
  const at = new Map();
  for (const [i, { loc, locations }] of Object.entries(branchMap)) b[i].forEach((n, k) => {
    const l = (locations[k]?.start ?? loc.start).line ?? loc.start.line;
    if (!n) at.set(l, (at.get(l) ?? 0) + 1);
  });
  const branches = [...at].sort(([x], [y]) => x - y).map(([l, n]) => (n > 1 ? `${l}×${n}` : `${l}`));
  return [lines.length && `lines ${lines.map(([x, y]) => (x === y ? x : `${x}-${y}`)).join(', ')}`, branches.length && `branches ${branches.join(', ')}`].filter(Boolean).join('; ');
}

if (process.env.TLM_JS_COVERAGE) {
  const { chromium } = createRequire(fileURLToPath(new URL('../../../prototype/tests/package.json', import.meta.url)))('playwright');
  measure(chromium, process.env.TLM_JS_COVERAGE, basename(process.argv[1] ?? 'test').replace(/\.m?js$/, ''));
}
