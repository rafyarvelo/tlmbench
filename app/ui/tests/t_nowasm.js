// A browser with WebAssembly turned off (Chrome's "Don't allow sites to use the V8 optimizer", Safari's Lockdown Mode):
// browser-only mode and an HTML export say so, with what to change, in place of a blank page and "ReferenceError:
// WebAssembly is not defined" (owner, Nov 30, Chrome). Chromium with `WebAssembly` taken away stands in for it; the same
// pages with it still load. Needs the built pages (just viewer); without them the test says so and passes.
import { createReadStream, existsSync, statSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const DIR = fileURLToPath(new URL('.', import.meta.url));
const ROOT = join(DIR, '../../..');
const SITES = { browser: join(ROOT, 'app/browser/dist'), viewer: join(ROOT, 'app/viewer/dist') };
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');

if (!existsSync(join(SITES.browser, 'index.html')) || !existsSync(join(SITES.viewer, 'index.html'))) {
  console.log('SKIP nowasm: needs the pages (just viewer)');
  console.log('PASS nowasm: 0 ok, 0 failed (skipped)');
  process.exit(0);
}
let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)}`}`);
};
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.woff2': 'font/woff2' };
const server = http.createServer((q, s) => {
  const [, site, ...rest] = decodeURIComponent(new URL(q.url, 'http://x').pathname).split('/');
  const root = SITES[site];
  const p = root && join(root, rest.join('/'));
  if (!p || !p.startsWith(root) || !existsSync(p) || statSync(p).isDirectory()) return s.writeHead(404).end();
  s.writeHead(200, { 'content-type': types[extname(p)] ?? 'application/octet-stream' });
  createReadStream(p).pipe(s);
});
await new Promise((res) => server.listen(0, '127.0.0.1', res));
const base = `http://127.0.0.1:${server.address().port}`;

const browser = await chromium.launch();
try {
  for (const site of ['browser', 'viewer']) {
    const page = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage();
    const errs = [];
    page.on('pageerror', (e) => errs.push(e.message));
    await page.addInitScript(() => { delete globalThis.WebAssembly; });
    await page.goto(`${base}/${site}/index.html`);
    const said = await page.waitForSelector('#noWasm', { timeout: 15000 }).then(() => true, () => false);
    const text = await page.$eval('body', (b) => b.innerText.slice(0, 400));
    check(`${site}: (no WebAssembly in this page)`, await page.evaluate(() => typeof WebAssembly === 'undefined'));
    check(`${site}: the page says it needs WebAssembly`, said && /needs WebAssembly/.test(text), text);
    check(`${site}: ...and where Chrome turns it back on`, /Manage V8 security/.test(text), text);
    check(`${site}: no ReferenceError`, !errs.some((e) => /WebAssembly is not defined/.test(e)), errs);
    check(`${site}: no app behind it`, await page.evaluate(() => !window.__tlmApp));
  }
  // with WebAssembly, browser-only mode starts as before
  const page = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage();
  await page.goto(`${base}/browser/index.html`);
  check('browser: with WebAssembly the app starts', await page.waitForFunction(() => !!window.__tlmApp, null, { timeout: 30000 }).then(() => true, () => false));
  check('browser: ...and says nothing about it', !(await page.$('#noWasm')));
} finally {
  await browser.close();
  server.close();
}
console.log(`${bad ? 'FAIL' : 'PASS'} nowasm: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
