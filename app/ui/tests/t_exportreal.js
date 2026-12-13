// Export to HTML… against the real core (the daemon, no fake): a CSV opens, the dialog shows the sizes the core computes, Export
// writes the folder (the data, export.json, and the viewer the app embeds), and that folder opens from a plain static file
// server and draws. Needs the app binary built with the viewer (just viewer, then cargo build); without it the test says so
// and passes.
import { spawn } from 'node:child_process';
import { createReadStream, existsSync, mkdirSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const DIR = fileURLToPath(new URL('.', import.meta.url));
const ROOT = join(DIR, '../../..');
const BIN = [join(ROOT, 'target/release/tlmbench-app'), join(ROOT, 'target/debug/tlmbench-app')].filter(existsSync).sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
const PACK = join(ROOT, 'app/viewer/viewer.pack');
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');
if (!BIN || !existsSync(PACK)) {
  console.log('SKIP exportreal: needs the app binary and the viewer (just viewer, then cargo build)');
  console.log('PASS exportreal: 0 ok, 0 failed (skipped)');
  process.exit(0);
}
let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)}`}`);
};

const home = mkdtempSync(join(tmpdir(), 'tlm-exportreal-'));
const csv = join(home, 'bench run.csv');
writeFileSync(csv, 'time,rpm,temp\n' + Array.from({ length: 5000 }, (_, i) => `${i / 100},${Math.sin(i / 50)},${20 + i / 300}`).join('\n') + '\n');
const dest = join(home, 'out');
mkdirSync(dest);
const daemon = spawn(BIN, ['--daemon', '--ui', join(DIR, '../dist')], { env: { ...process.env, HOME: home }, stdio: ['ignore', 'pipe', 'inherit'] });
const url = await new Promise((res, rej) => {
  daemon.stdout.once('data', (d) => res(String(d).trim()));
  daemon.once('exit', () => rej(new Error('the daemon exited')));
});
const browser = await chromium.launch();
try {
  let answer = csv;
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  let asked = 0;
  page.on('dialog', (d) => (asked++, d.accept(answer)));
  const errs = [];
  page.on('pageerror', (e) => errs.push(e.message));
  const until = async (p, fn, ms = 10000) => {
    const t = Date.now();
    while (Date.now() - t < ms) {
      if (await p.evaluate(fn).catch(() => false)) return true;
      await p.waitForTimeout(60);
    }
    return false;
  };
  await page.goto(url);
  await page.waitForSelector('#wsTabs');
  // a CSV goes through the import dialog first. A press before the page binds its shortcuts is lost (CI, Dec 13: no prompt, no
  // dialog): press again only while nothing asked for the file; once it asked, the core may just be slow, so wait longer
  for (let i = 0; i < 3 && !asked; i++) {
    await page.keyboard.press('ControlOrMeta+o');
    await until(page, () => !!document.getElementById('impGo'), 10000);
  }
  check('Open asks for the file and shows the import dialog', asked === 1 && (await until(page, () => !!document.getElementById('impGo'), 60000)), { asked });
  await page.click('#impGo');
  check('the CSV opens in the real app', await until(page, () => /bench run/.test(document.querySelector('#wsTabs .wstab')?.textContent ?? '')));
  await page.click('#b-export');
  await page.click('.exportmenu [data-xm="html"]');
  check('Export to HTML… shows the core\'s sizes for Full and Light', await until(page, () => /Full \(\d/.test(document.querySelector('#htmlMode')?.textContent ?? '') && /Light \(\d/.test(document.querySelector('#htmlMode')?.textContent ?? '')), await page.$eval('#htmlMode', (e) => e.textContent).catch(() => null));
  answer = dest;
  await page.click('#htmlGo');
  check('Export writes the folder and says so, with Show in Finder', await until(page, () => /Exported to bench run-export in .*: .* MB, Full/.test(document.querySelector('#wsNote .txt')?.textContent ?? '') && /Show in/.test(document.querySelector('#wsNote')?.textContent ?? ''), 20000), await page.$eval('#wsNote', (e) => e.textContent).catch(() => null));
  const out = join(dest, 'bench run-export');
  check('the folder has the manifest, the data and the viewer', existsSync(join(out, 'export.json')) && existsSync(join(out, 'data/f0/c1.pyr.bin')) && existsSync(join(out, 'index.html')) && existsSync(join(out, 'tlmbench_web.wasm')), existsSync(out));
  const m = existsSync(join(out, 'export.json')) ? JSON.parse(readFileSync(join(out, 'export.json'), 'utf8')) : null;
  check('the manifest holds the layout in front', m?.layout?.panes?.length > 0 && m?.files?.[0]?.samples === 5000, m?.layout);

  // Export data… against the real core (sheet F10: the reply's field names didn't match and the success message threw)
  const dataDir = join(home, 'data-out');
  mkdirSync(dataDir);
  answer = dataDir;
  await page.click('#wsNote [aria-label="Dismiss"]').catch(() => {});
  await page.click('#b-export');
  await page.click('.exportmenu [data-xm="data"]');
  await until(page, () => !!document.getElementById('exGo'));
  await page.selectOption('#exFormat', 'csv');
  await page.selectOption('#exChannels', 'all');
  await page.click('#exGo');
  // time, rpm and temp: a CSV's time column is a channel too since rc.6
  check('Export data… writes a CSV, closes and says what it wrote', await until(page, () => /Wrote 5,000 rows of 3 channels to bench run\.csv and bench run\.channels\.csv/.test(document.querySelector('#wsNote .txt')?.textContent ?? '') && !document.querySelector('#exportDlg'), 20000), await page.$eval('#wsNote', (e) => e.textContent).catch(() => page.evaluate(() => document.querySelector('#exErr')?.textContent).then((x) => [errs, x])));
  check('the CSV and its channel list are on disk', existsSync(join(dataDir, 'bench run.csv')) && existsSync(join(dataDir, 'bench run.channels.csv')), existsSync(dataDir));
  await page.click('#wsNote [aria-label="Dismiss"]').catch(() => {});

  // One file (decision 7): the core writes a single page with every raw sample, and it opens from file://
  await page.click('#b-export');
  await page.click('.exportmenu [data-xm="html"]');
  await until(page, () => !!document.getElementById('htmlGo'));
  await page.selectOption('#htmlFormat', 'file');
  check('One file shows its size from the core', await until(page, () => /One file \(\d/.test(document.querySelector('#htmlFormat')?.textContent ?? '')), await page.$eval('#htmlFormat', (e) => e.textContent));
  const one = join(home, 'one.html');
  answer = one;
  await page.click('#wsNote [aria-label="Dismiss"]').catch(() => {});
  await page.click('#htmlGo');
  check('Export writes one file, Full, and says so', await until(page, () => /Exported to one\.html in .*: .* MB, Full/.test(document.querySelector('#wsNote .txt')?.textContent ?? '') && !document.querySelector('#wsTask'), 20000), await page.$eval('#wsNote', (e) => e.textContent));
  check('a single HTML file under 25 MB, with the data inside it', existsSync(one) && statSync(one).size < 25 * 1048576 && readFileSync(one, 'utf8').includes('__tlmFiles'), existsSync(one) && statSync(one).size);
  const f = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  const ferrs = [];
  f.on('pageerror', (e) => ferrs.push(e.message));
  await f.goto('file://' + one, { waitUntil: 'domcontentloaded' });
  check('it opens from file:// and draws its first view', await until(f, () => window.__tlmFirstView != null, 15000), ferrs);
  await page.keyboard.press('Escape');
  await page.click('#b-export');
  await page.click('.exportmenu [data-xm="html"]');
  await until(page, () => !!document.getElementById('htmlGo'));
  await page.selectOption('#htmlFormat', 'folder');
  await page.keyboard.press('Escape');
  await until(page, () => !document.querySelector('#htmlDlg'));

  // a tab of two files exports both, each with its alignment (the second joins the tab through the import dialog)
  await page.keyboard.press('Escape');
  await until(page, () => !document.querySelector('#htmlDlg'));
  const csv2 = join(home, 'second run.csv');
  writeFileSync(csv2, 'time,rpm,temp\n' + Array.from({ length: 3000 }, (_, i) => `${500 + i / 100},${Math.cos(i / 50)},${30 + i / 300}`).join('\n') + '\n');
  await page.evaluate((p) => window.__tlmApp.addToTab(p), csv2);
  // each file's time column is a channel too (rc.6): three each
  check('a second file joins the tab', await until(page, () => document.querySelectorAll('#explorer .tree .row.chan').length === 6, 15000), await page.$$eval('#explorer .tree .row', (r) => r.length));
  await page.click('#b-export');
  await page.click('.exportmenu [data-xm="html"]');
  await until(page, () => !!document.getElementById('htmlGo'));
  await page.selectOption('#htmlChannels', 'all');
  const dest2 = join(home, 'out2');
  mkdirSync(dest2);
  answer = dest2;
  await page.click('#wsNote [aria-label="Dismiss"]').catch(() => {});
  await page.click('#htmlGo');
  // a tab of two files is exported under the tab's name, and its tab in the viewer reads so (owner, Nov 16)
  check('Export writes both files, named for the tab', await until(page, () => /Exported to bench run \+ second run-export/.test(document.querySelector('#wsNote .txt')?.textContent ?? '') && !document.querySelector('#wsTask'), 20000), await page.$eval('#wsNote', (e) => e.textContent).catch(() => null));
  const two = join(dest2, 'bench run + second run-export');
  const m2 = existsSync(join(two, 'export.json')) ? JSON.parse(readFileSync(join(two, 'export.json'), 'utf8')) : null;
  check('the export holds both files, the second with its map to the shared timeline', m2?.files?.length === 2 && m2.files[1].samples === 3000 && m2.group?.slots?.length === 1 && m2.group.slots[0].knots.length >= 1, [m2?.files?.map((f) => f.samples), m2?.group]);
  check('the export\'s layout is named for the tab too', m2?.layout?.name === 'bench run + second run', m2?.layout?.name);
  check('and the second file\'s channels are in the data', existsSync(join(two, 'data/f1/c0.pyr.bin')), existsSync(two));
  await page.keyboard.press('Escape');

  // that folder from a plain static server
  const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm', '.woff2': 'font/woff2' };
  const server = http.createServer((q, s) => {
    const p = join(out, decodeURIComponent(new URL(q.url, 'http://x').pathname));
    if (!p.startsWith(out) || !existsSync(p) || statSync(p).isDirectory()) return s.writeHead(404).end();
    s.writeHead(200, { 'content-type': types[extname(p)] ?? 'application/octet-stream' });
    createReadStream(p).pipe(s);
  });
  await new Promise((res) => server.listen(0, '127.0.0.1', res));
  const v = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  const verrs = [];
  v.on('pageerror', (e) => verrs.push(e.message));
  await v.goto(`http://127.0.0.1:${server.address().port}/index.html`, { waitUntil: 'domcontentloaded' });
  check('the written folder opens from a static server and draws its first view', await until(v, () => window.__tlmFirstView != null));
  // the starter layout charts rpm and temp (no shared prefix: a pane each; the time column, a channel since rc.6, is left
  // out of starter charts, owner, Dec 12), so the export carries those two
  check('with the layout\'s channels listed', await until(v, () => document.querySelectorAll('#explorer .tree .row.chan').length === 2), await v.$$eval('#explorer .tree .row.chan', (r) => r.map((x) => x.textContent.trim())).catch(() => null));
  check('and no page errors in the app or the viewer', errs.length === 0 && verrs.length === 0, [...errs, ...verrs]);
  server.close();
} catch (e) {
  bad++;
  console.log('  FAIL threw', e.message);
}
daemon.kill();
await browser.close();
console.log(`${bad ? 'FAIL' : 'PASS'} exportreal: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
