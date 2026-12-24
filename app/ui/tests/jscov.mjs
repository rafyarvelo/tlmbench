// JavaScript coverage for a report (docs/developers/coverage.md). `run.sh` loads this into every test when
// TLM_JS_COVERAGE names a folder: each page a test opens, in the browser of lib.js or in one of its own, is measured
// from before it loads until it closes, and its scripts go to `<folder>/<test>-<page>.json`. The tests know nothing of
// it. Not measured: web workers (Playwright's coverage is the page's own thread) and scripts written into a page
// (the viewer of a one-file export, which is the viewer's own code again).
import { mkdirSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const asset = (url) => /\/assets\/[^/?#]+\.js$/.test(url);

/** Measures every page of the browsers `chromium` launches from now on; `out` is the folder, `name` the test's. */
export function measure(chromium, out, name) {
  const started = new WeakMap();
  const done = new WeakSet();
  const written = new Set();
  let n = 0;
  mkdirSync(out, { recursive: true });

  const start = (page) => {
    if (!started.has(page)) {
      started.set(page, page.coverage.startJSCoverage({ resetOnNavigation: false }).then(() => true, () => false));
      const close = page.close.bind(page);
      page.close = async (...a) => (await take(page), close(...a));
    }
    return started.get(page);
  };
  const take = async (page) => {
    if (done.has(page) || !(await started.get(page))) return;
    done.add(page);
    try {
      const scripts = (await page.coverage.stopJSCoverage()).filter((s) => asset(s.url));
      // a script's text once per test: it is long, and every page of a test loads the same
      const slim = scripts.map(({ source, ...s }) => {
        if (written.has(s.url)) return s;
        written.add(s.url);
        return { ...s, source };
      });
      if (slim.length) writeFileSync(join(out, `${name}-${++n}.json`), JSON.stringify(slim));
    } catch (e) {
      console.log(`  (no coverage of a page: ${e.message})`);
    }
  };
  const context = (ctx) => {
    if (started.has(ctx)) return ctx;
    started.set(ctx, true);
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

if (process.env.TLM_JS_COVERAGE) {
  const { chromium } = createRequire(fileURLToPath(new URL('../../../prototype/tests/package.json', import.meta.url)))('playwright');
  measure(chromium, process.env.TLM_JS_COVERAGE, basename(process.argv[1] ?? 'test').replace(/\.m?js$/, ''));
}
