// Browser-only mode: derived channels and a channel's scale, offset and missing values (owner, Dec 14: in v1). The core in
// the page makes them as the app does: Derive… checks the expression against the file and adds the channel; the channel
// editor's scale, offset, missing values and "missing when" change the values, and the recipes read the changed ones; the
// recipe is kept in this browser and reaches the next file with those channels. Needs the built page (just viewer).
import { createReadStream, existsSync, statSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const DIR = fileURLToPath(new URL('.', import.meta.url));
const ROOT = join(DIR, '../../..');
const SITE = join(ROOT, 'app/browser/dist');
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');

if (!existsSync(join(SITE, 'index.html')) || !existsSync(join(SITE, 'tlmbench_web.wasm'))) {
  console.log('SKIP browserderive: needs the page (just viewer)');
  console.log('PASS browserderive: 0 ok, 0 failed (skipped)');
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

// 200 rows at 10 Hz: v counts up, with a logger's -9999 at row 50; gps drops below 3 for rows 100 to 109
const csvOf = (name, k = 1) => {
  const rows = ['time,v,gps'];
  for (let i = 0; i < 200; i++) rows.push(`${i / 10},${i === 50 ? -9999 : i * k},${i >= 100 && i < 110 ? 1 : 3}`);
  return { name, mimeType: 'text/csv', buffer: Buffer.from(rows.join('\n') + '\n') };
};

const browser = await chromium.launch();
try {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const p = await ctx.newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  const until = async (fn, arg, ms = 10000) => {
    const t = Date.now();
    while (Date.now() - t < ms) {
      if (await p.evaluate(fn, arg).catch(() => false)) return true;
      await p.waitForTimeout(60);
    }
    return false;
  };
  const text = (sel) => p.$eval(sel, (e) => e.textContent ?? '').catch(() => '');
  const rows = () => p.$$eval('#explorer .row.chan', (e) => e.map((x) => x.querySelector('.nm')?.textContent?.trim()));
  /** Channel `ch`'s value at row `i` (10 Hz from 0), as the page's core answers the app's values_at. */
  const valueAt = (file, ch, i) => p.evaluate(([file, ch, i]) => window.__TAURI_INTERNALS__.invoke('values_at', { file, channels: [ch], t: String(i * 100_000_000) }).then((r) => r[0]?.value ?? null), [file, ch, i]);
  const open = async (f) => {
    const chooser = p.waitForEvent('filechooser');
    await p.click('#explorer .exnone button:last-of-type');
    await (await chooser).setFiles(f);
  };
  /** Drops a file on the page. */
  const drop = (f) =>
    p.evaluate(([name, text]) => {
      const dt = new DataTransfer();
      dt.items.add(new File([text], name, { type: 'text/csv' }));
      window.dispatchEvent(new DragEvent('dragenter', { dataTransfer: dt, bubbles: true, cancelable: true }));
      window.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
    }, [f.name, f.buffer.toString()]);

  await p.goto(url, { waitUntil: 'domcontentloaded' });
  await until(() => /No recording open/.test(document.body.textContent ?? ''));
  await open(csvOf('run one.csv'));
  check('the import dialog asks first', await until(() => !!document.getElementById('impGo')));
  await p.click('#impGo');
  check('the file opens with its three channels', await until(() => document.querySelectorAll('#explorer .row.chan').length === 3), await rows());
  check('its values as the file has them', (await valueAt(0, 1, 50)) === -9999 && (await valueAt(0, 1, 10)) === 10, [await valueAt(0, 1, 50), await valueAt(0, 1, 10)]);

  // ---- Derive…: the ƒ of Explorer's header, the check, Add and plot
  check('Explorer offers a new derived channel (ƒ)', !!(await p.$('#exDerive')) && !(await p.$eval('#exDerive', (b) => b.disabled)));
  await p.click('#exDerive');
  check('the Derive dialog opens', await until(() => !!document.querySelector('#deriveDlg')));
  await p.fill('#deriveDlg [data-r="expr"]', 'v * (');
  check('the check names a mistake at its character', await until(() => /The expression ends too soon/.test(document.querySelector('#recStat')?.textContent ?? '')), await text('#recStat'));
  await p.fill('#deriveDlg [data-r="expr"]', 'nope + 1');
  check('and a channel the file lacks', await until(() => /There's no channel called nope/.test(document.querySelector('#recStat')?.textContent ?? '')), await text('#recStat'));
  await p.fill('#deriveDlg [data-r="expr"]', 'gps * 2');
  check('a good one previews over the file', await until(() => /200 samples · from 2 to 6/.test(document.querySelector('#recStat')?.textContent ?? '')), await text('#recStat'));
  await p.fill('#deriveDlg [data-r="expr"]', 'v * 2');
  await p.fill('#deriveDlg [data-r="name"]', 'Double');
  await p.fill('#deriveDlg [data-r="unit"]', 'u');
  await p.check('#deriveDlg input[name="rsc"][value="auto"]');
  await until(() => !document.querySelector('#deriveDlg [data-ok]').disabled);
  await p.click('#deriveDlg [data-ok]');
  check('Add and plot adds the channel after the file\'s own', await until(() => document.querySelectorAll('#explorer .row.chan').length === 4), await rows());
  check('named as chosen, listed first as Explorer lists derived channels', (await text('#explorer .row.chan[data-ch="3"] .nm')).trim() === 'Double', await rows());
  check('computed by the page\'s core', (await valueAt(0, 3, 10)) === 20, await valueAt(0, 3, 10));
  check('the recipe is kept in this browser', await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.recipes') ?? '[]').some((r) => r.name === 'Double' && r.expr === 'v * 2' && r.automatic)), await p.evaluate(() => localStorage.getItem('tlmbench.recipes')));

  // ---- scale, offset and missing values in the channel editor
  await p.click('#explorer .row.chan[data-ch="1"] .nm', { button: 'right' });
  await p.click('.menu [data-cm="display"]');
  check('the channel editor offers scale, offset and missing values', await until(() => !!document.querySelector('#chEditor [data-d="scale"]') && !!document.querySelector('#chEditor [data-m="when"]')), await text('#chEditor'));
  const edit = async (sel, v) => {
    await p.fill(`#chEditor ${sel}`, v);
    await p.dispatchEvent(`#chEditor ${sel}`, 'change');
  };
  await edit('[data-d="scale"]', '2');
  await edit('[data-d="offset"]', '1');
  check('a scale and offset change the values', await until(() => window.__TAURI_INTERNALS__.invoke('values_at', { file: 0, channels: [1], t: '1000000000' }).then((r) => r[0]?.value === 21)), await valueAt(0, 1, 10));
  check('...and the derived channel reads the changed ones', (await valueAt(0, 3, 10)) === 42, await valueAt(0, 3, 10));
  await edit('[data-m="vals"]', '-9999');
  await edit('[data-m="when"]', 'bad > 1');
  check('a condition the core can\'t read is named in the editor', await until(() => /There's no channel called bad/.test(document.getElementById('chErr')?.textContent ?? '')), await text('#chEditor'));
  await edit('[data-m="when"]', 'gps < 3');
  check('the editor says how many are missing', await until(() => /11 are missing/.test(document.getElementById('chEditor')?.textContent ?? '')), await text('#chEditor'));
  check('the sentinel and the condition\'s rows are gaps', (await valueAt(0, 1, 50)) === null && (await valueAt(0, 1, 105)) === null && (await valueAt(0, 1, 110)) === 221, [await valueAt(0, 1, 50), await valueAt(0, 1, 105), await valueAt(0, 1, 110)]);
  check('...in the derived channel too', (await valueAt(0, 3, 105)) === null, await valueAt(0, 3, 105));
  check('Explorer\'s row shows the count', await until(() => /11/.test(document.querySelector('#explorer .row.chan[data-ch="1"] [data-miss]')?.textContent ?? '')), await p.$$eval('#explorer [data-miss]', (e) => e.map((x) => x.textContent)));
  await p.click('#chEditor [data-close]');

  // ---- the next file with these channels gets the recipe and the adjustments (both are by channel name)
  await drop(csvOf('run two.csv', 3));
  check('a second file with the same columns opens without asking', await until(() => document.querySelectorAll('#wsTabs .wstab').length === 2 && !document.getElementById('impGo')), await p.$$eval('#wsTabs .wstab', (t) => t.map((x) => x.textContent)));
  check('it gets the automatic recipe', await until(() => document.querySelectorAll('#explorer .row.chan').length === 4), await rows());
  check('over its own values, adjusted', (await valueAt(1, 3, 10)) === (30 * 2 + 1) * 2 && (await valueAt(1, 1, 50)) === null, [await valueAt(1, 3, 10), await valueAt(1, 1, 50)]);

  // ---- the recipe library: Recipes and profiles… lists it, Export gives a recipe file
  await p.click('#exMore');
  await p.click('.exmenu [data-ex="recipes"]');
  check('Recipes and profiles… lists the recipe', await until(() => !!document.querySelector('#recipesDlg [data-recipe="Double"]')), await text('#recipesDlg'));
  await p.click('#recExport');
  check('Export gives it as a recipe file', await until(() => /\[\[recipe\]\][\s\S]*name = "Double"[\s\S]*expr = "v \* 2"/.test(document.getElementById('recText')?.value ?? '')), await p.inputValue('#recText').catch(() => ''));
  check('no page errors', !errs.length, errs);
} finally {
  await browser.close();
  server.close();
}
console.log(`${bad ? 'FAIL' : 'PASS'} browserderive: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
