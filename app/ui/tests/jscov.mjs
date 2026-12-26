// JavaScript coverage for a report (docs/developers/coverage.md). `run.sh` loads this into every test when
// TLM_JS_COVERAGE names a folder: each page a test opens, in the browser of lib.js or in one of its own, is measured
// from before it loads until it closes, and its scripts go to `<folder>/<test>-<n>.json`, a file per load (a page that
// loads hundreds of times would hold every script of every load until it closes). The tests know nothing of it. Not measured there: web workers (Playwright's coverage is the page's own thread) and scripts written into a page
// (the viewer of a one-file export, which is the viewer's own code again). The tests without a browser, which run the
// page's sources and its workers' in Node, are measured by Node itself (readNode).
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire, stripTypeScriptTypes } from 'node:module';
import { basename, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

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

/** A source map that says each word of `text` is where it is in `source`, the file `name`: Node runs the page's TypeScript
 *  with its types blanked out, so nothing in it has moved. */
function inPlace(name, source, text) {
  const digits = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  const vlq = (n) => {
    let v = n < 0 ? (-n << 1) | 1 : n << 1;
    let out = '';
    do {
      out += digits[(v & 31) | (v > 31 ? 32 : 0)];
      v >>>= 5;
    } while (v);
    return out;
  };
  let [row, col] = [0, 0];
  const mappings = text.split('\n').map((line, r) => {
    let at = 0;
    return [...line.matchAll(/\w+|[^\w\s]/g)].map(({ index: c }) => {
      const seg = vlq(c - at) + vlq(0) + vlq(r - row) + vlq(c - col);
      [at, row, col] = [c, r, c];
      return seg;
    }).join(',');
  }).join(';');
  const map = { version: 3, sources: [`../../src/${name}`], sourcesContent: [source], names: [], mappings };
  return `${text}${MAP}data:application/json;charset=utf-8;base64,${Buffer.from(JSON.stringify(map)).toString('base64')}`;
}

/** What the tests that need no page ran of the page's sources: V8's own coverage of Node (`NODE_V8_COVERAGE`, its Workers'
 *  threads too), which run.sh leaves in `<folder>/node`. As [readRun]'s: each script's text, and its results. A source that
 *  a test compiles first (a `.svelte.ts`, what Vite loads) is another text, and left out. */
export function readNode(raw, src) {
  const dir = join(raw, 'node');
  const files = existsSync(dir) ? readdirSync(dir).filter((f) => f.endsWith('.json')) : [];
  const sources = new Map();
  const texts = new Map();
  const at = pathToFileURL(src).href.replace(/\/?$/, '/');
  const url = (name) => `http://ui/node/${name}`;
  const own = (s) => {
    const name = s.url.startsWith(at) ? s.url.slice(at.length).replace(/\?.*$/, '') : '';
    if (!/\.ts$/.test(name)) return null;
    if (!texts.has(name)) {
      const source = readFileSync(join(src, name), 'utf8');
      texts.set(name, stripTypeScriptTypes(source, { mode: 'strip' }));
      sources.set(url(name), inPlace(name, source, texts.get(name)));
    }
    // Node adds a line with the script's address
    const end = texts.get(name).length;
    const whole = s.functions[0]?.ranges[0]?.endOffset - end;
    return whole >= 0 && whole <= s.url.length + 20 ? { name, end } : null;
  };
  function* results() {
    for (const f of files) {
      yield JSON.parse(readFileSync(join(dir, f), 'utf8')).result.flatMap((s) => {
        const o = own(s);
        return o ? [{ scriptId: '0', url: url(o.name), functions: s.functions.map((g) => ({ ...g, ranges: g.ranges.map((x) => ({ ...x, endOffset: Math.min(x.endOffset, o.end) })) })) }] : [];
      });
    }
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
