// Browser-only mode in a browser with no folder picker (Safari, Firefox, an embedded browser): the start page says so
// once and offers no Open folder…; the rail has no Live or Layouts, and Rules & checks no Run on folder… (rc.4 browser plan A1.1: the owner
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
  check('the rail has no Live or Layouts', !(await page.$('[data-rail="live"]')) && !(await page.$('[data-rail="layouts"]')), await page.$$eval('[data-rail]', (e) => e.map((x) => x.dataset.rail)));
  await page.evaluate(() => document.querySelector('[data-rail="checks"]').click());
  check('Rules & checks makes sets, and offers no Run on folder… (this browser opens none)', await page.waitForSelector('#checksBody [data-cnew]', { timeout: 8000 }).then(() => true, () => false) && !(await page.$('#checksBody [data-cfolder]')), await page.$eval('#checksBody', (b) => b.innerText).catch(() => null));
  check('with no script error', errs.length === 0, errs);

  // a browser that has the picker but refuses it (a managed Edge: NotAllowedError, Windows test plan note 6): Open
  // folder says so plainly, then the page offers what a browser with no picker does; a cancel stays a cancel
  const refused = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage();
  const errs2 = [];
  refused.on('pageerror', (e) => errs2.push(e.message));
  await refused.addInitScript(() => {
    window.__pickerAnswer = 'abort';
    window.showDirectoryPicker = () => Promise.reject(new DOMException(window.__pickerAnswer === 'abort' ? 'The user aborted a request.' : 'The request is not allowed by the user agent or the platform in the current context.', window.__pickerAnswer === 'abort' ? 'AbortError' : 'NotAllowedError'));
  });
  await refused.goto(url);
  await refused.waitForFunction(() => !!window.__tlmApp, null, { timeout: 30000 });
  const openFolder = () => refused.evaluate(() => { const b = [...document.querySelectorAll('button')].find((x) => /^Open folder/.test(x.textContent.trim())); b?.click(); return b ? 'clicked' : 'none'; });
  check('the picker is there, so the start page offers Open folder…', (await openFolder()) !== 'none' && !(await refused.$('#noFolders')));
  await refused.waitForTimeout(400);
  check('a cancel says nothing and changes nothing', !/allow opening folders/.test(await refused.$eval('body', (b) => b.innerText)) && !(await refused.$('#noFolders')));
  await refused.evaluate(() => (window.__pickerAnswer = 'refuse'));
  await openFolder();
  check('a refusal says so plainly', await refused.waitForFunction(() => /This browser doesn't allow opening folders here \(a browser setting or your organization's policy\)\. Open files instead, or drop them on the page\./.test(document.body.innerText), null, { timeout: 8000 }).then(() => true, () => false), await refused.$eval('body', (b) => b.innerText.slice(0, 400)));
  check('...and from then on the start page says this browser can\'t open folders, with no Open folder…', await refused.waitForSelector('#noFolders', { timeout: 8000 }).then(() => true, () => false) && (await openFolder()) === 'none');
  check('Explorer says the same', await refused.evaluate(() => /This browser/.test(document.querySelector('#explorer')?.innerText ?? '')), await refused.evaluate(() => document.querySelector('#explorer')?.innerText.slice(0, 200)));
  check('with no script error', errs2.length === 0, errs2);
} finally {
  await browser.close();
  server.close();
}
console.log(`${bad ? 'FAIL' : 'PASS'} browsernofolder: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
