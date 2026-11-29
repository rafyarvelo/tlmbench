// Browser-only mode in a browser with no folder picker (Safari, Firefox, an embedded browser): the start page says so
// once and offers no Open folder…; the rail has no Live, Layouts or Rules & checks (rc.4 browser plan A1.1: the owner
// saw it work in Chrome but not in Safari). Chromium with `showDirectoryPicker` taken away stands in for them.
// Needs the built page (just viewer); without it the test says so and passes.
import { createReadStream, existsSync, statSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const DIR = fileURLToPath(new URL('.', import.meta.url));
const ROOT = join(DIR, '../../..');
const SITE = join(ROOT, 'app/browser/dist');
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');

if (!existsSync(join(SITE, 'index.html'))) {
  console.log('SKIP browsernofolder: needs the page (just viewer)');
  console.log('PASS browsernofolder: 0 ok, 0 failed (skipped)');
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
  const p = join(SITE, decodeURIComponent(new URL(q.url, 'http://x').pathname));
  if (!p.startsWith(SITE) || !existsSync(p) || statSync(p).isDirectory()) return s.writeHead(404).end();
  s.writeHead(200, { 'content-type': types[extname(p)] ?? 'application/octet-stream' });
  createReadStream(p).pipe(s);
});
await new Promise((res) => server.listen(0, '127.0.0.1', res));
const url = `http://127.0.0.1:${server.address().port}/index.html`;

const browser = await chromium.launch();
try {
  const page = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage();
  const errs = [];
  page.on('pageerror', (e) => errs.push(e.message));
  await page.addInitScript(() => { delete window.showDirectoryPicker; delete Window.prototype.showDirectoryPicker; });
  await page.goto(url);
  await page.waitForFunction(() => !!window.__tlmApp, null, { timeout: 30000 });
  check('(no folder picker in this page)', await page.evaluate(() => typeof window.showDirectoryPicker === 'undefined'));
  check('the start page says this browser can\'t open folders', await page.waitForSelector('#noFolders', { timeout: 8000 }).then(() => true, () => false), await page.$eval('body', (b) => b.innerText.slice(0, 300)));
  check('...and offers Open recording… but no Open folder…', await page.evaluate(() => { const t = document.body.innerText; return /Open recording/.test(t) && !/Open folder/.test(t); }), await page.$eval('body', (b) => b.innerText.slice(0, 300)));
  check('the rail has no Live, Layouts or Rules & checks', !(await page.$('[data-rail="live"]')) && !(await page.$('[data-rail="layouts"]')) && !(await page.$('[data-rail="checks"]')), await page.$$eval('[data-rail]', (e) => e.map((x) => x.dataset.rail)));
  check('with no script error', errs.length === 0, errs);
} finally {
  await browser.close();
  server.close();
}
console.log(`${bad ? 'FAIL' : 'PASS'} browsernofolder: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
