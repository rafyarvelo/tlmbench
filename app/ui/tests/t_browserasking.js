// Browser-only mode lends a plugin the files and settings it asks for, as the app does: a decoder that asks (the test
// plugin plugins/test-asking) finds its definition in the opened folder, a file it only takes from Settings is chosen
// there, a setting changes the values, a changed definition decodes again, and without its definition the recording
// doesn't open and says what is missing. Needs the built page (just viewer) and the plugin built for wasm32-wasip2
// (just plugin-template).
import { createReadStream, existsSync, readFileSync, statSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const DIR = fileURLToPath(new URL('.', import.meta.url));
const ROOT = join(DIR, '../../..');
const SITE = join(ROOT, 'app/browser/dist');
const PLUGIN = join(ROOT, 'plugins/test-asking/target/wasm32-wasip2/release/asking.wasm');
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');
if (!existsSync(join(SITE, 'index.html')) || !existsSync(PLUGIN)) {
  console.log('SKIP browserasking: needs the page (just viewer) and the test plugin (just plugin-template)');
  console.log('PASS browserasking: 0 ok, 0 failed (skipped)');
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
// ASK1, then i16 samples at 1 kHz
const REC = [...Buffer.concat([Buffer.from('ASK1'), Buffer.from(new Int16Array([10, 20, -30]).buffer)])];

const browser = await chromium.launch();
try {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await ctx.addInitScript(() => (window.__tlmPluginLimits = { cpuMs: 20000, maxPages: 4096 }));
  // a folder in private storage stands in for the native picker's
  await ctx.addInitScript((rec) => {
    window.__put = async (name, data) => {
      const dir = await (await navigator.storage.getDirectory()).getDirectoryHandle('runs', { create: true });
      const w = await (await dir.getFileHandle(name, { create: true })).createWritable();
      await w.write(typeof data === 'string' ? data : new Uint8Array(data));
      await w.close();
    };
    window.__putIn = async (dirs, name, text) => {
      let dir = await (await navigator.storage.getDirectory()).getDirectoryHandle('runs', { create: true });
      for (const d of dirs) dir = await dir.getDirectoryHandle(d, { create: true });
      const w = await (await dir.getFileHandle(name, { create: true })).createWritable();
      await w.write(text);
      await w.close();
    };
    window.showDirectoryPicker = async () => {
      await window.__put('run.ask', rec);
      return (await navigator.storage.getDirectory()).getDirectoryHandle('runs', { create: true });
    };
  }, REC);
  const p = await ctx.newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  const until = async (fn, arg, ms = 30000) => {
    const t = Date.now();
    while (Date.now() - t < ms) {
      if (await p.evaluate(fn, arg).catch(() => false)) return true;
      await p.waitForTimeout(80);
    }
    return false;
  };
  const note = () => p.evaluate(() => document.querySelector('#wsNote')?.textContent ?? '');
  await p.goto(url, { waitUntil: 'domcontentloaded' });
  check('the page and its core start', await until(() => !!window.__tlmApp?.dropReady?.() && !!document.querySelector('#startPage [data-start="folder"]'), null, 90000));
  // a rail button hides its panel when it already shows, and a reload brings back the one left open
  const rail = async (name) => {
    await p.waitForSelector(`[data-rail="${name}"]`);
    if ((await p.getAttribute(`[data-rail="${name}"]`, 'aria-pressed')) !== 'true') await p.click(`[data-rail="${name}"]`);
  };
  await p.click('#startPage [data-start="folder"]');
  const row = '#explorer .row.file[data-path="local://runs/run.ask"]';

  await rail('settings');
  await until(() => !!document.querySelector('#pluginSet #pluginsAdd'));
  let chooser = p.waitForEvent('filechooser');
  await p.click('#pluginsAdd');
  await (await chooser).setFiles({ name: 'asking.wasm', mimeType: 'application/wasm', buffer: readFileSync(PLUGIN) });
  const ask = '#pluginSet [data-plugask="asking.wasm"]';
  check('Settings shows the files and settings it asks for', (await until((a) => document.querySelectorAll(`${a} [data-plugfile]`).length === 2, ask, 60000)) && (await p.$$(`${ask} [data-plugset]`)).length === 4, await p.$eval('#pluginSet', (e) => e.textContent));

  // each open starts from a list read again, with no tab for the file left
  const open = async () => {
    await rail('explorer');
    await p.keyboard.press('Escape');
    await p.click('#exFolder');
    await p.click('.exmenu [data-ex="refresh"]');
    await until((r) => !!document.querySelector(r), row);
    await p.dblclick(row);
  };
  // what the page's core answers for the newest recording at the second sample
  const value = () =>
    p.evaluate(async () => {
      for (let id = 20; id >= 0; id--) {
        const v = await window.__TAURI_INTERNALS__.invoke('values_at', { file: id, channels: [0], t: '1000000' }).catch(() => null);
        if (Array.isArray(v) && v.length) return v[0].value;
      }
      return null;
    });
  const reads = async (want) => {
    const t = Date.now();
    let got = null;
    while (Date.now() - t < 60000 && got !== want) {
      await p.waitForTimeout(100);
      got = await value();
    }
    return got;
  };
  // a tab reads its file once, when it opens: a reload opens it again
  const again = async () => {
    await p.reload({ waitUntil: 'domcontentloaded' });
    await until(() => !!window.__tlmApp?.dropReady?.(), null, 90000);
  };
  await open();
  check('without its definition it says which file it needs', await until(() => /it needs the companion file "\*\.askdef"/.test(document.querySelector('#wsNote')?.textContent ?? ''), null, 60000), await note());

  await p.evaluate(() => window.__put('run.askdef', 'volts 0.5'));
  await open();
  let got = await reads(10);
  check('with the definition beside it, it opens as the definition says (20 × 0.5)', got === 10, [got, await note()]);
  await p.evaluate(() => window.__put('run.askdef', 'volts 2'));
  await again();
  got = await reads(40);
  check('a changed definition decodes again (20 × 2)', got === 40, [got, await note()]);

  await rail('settings');
  await until((a) => !!document.querySelector(a), ask, 60000);
  await p.fill(`${ask} [data-plugset="gain"] input`, '3');
  await p.press(`${ask} [data-plugset="gain"] input`, 'Tab');
  check('a setting says when it counts', await until((a) => /from now on/.test(document.querySelector(`${a} [data-plugasknote]`)?.textContent ?? ''), ask));
  chooser = p.waitForEvent('filechooser');
  await p.click(`${ask} [data-plugpick="table"]`);
  await (await chooser).setFiles({ name: 'offset.bin', mimeType: 'application/octet-stream', buffer: Buffer.from(new Float64Array([1000]).buffer) });
  check('a file chosen in Settings shows its name', await until((a) => /offset\.bin/.test(document.querySelector(`${a} [data-plugfile="table"]`)?.textContent ?? ''), ask), await p.$eval(ask, (e) => e.textContent));
  await again();
  got = await reads(1120);
  check('the setting and the chosen file count, and are kept after a reload (20 × 2 × 3 + 1000)', got === 1120, [got, await note()]);
  await rail('settings');
  check('Settings shows both', await until((a) => document.querySelector(`${a} [data-plugset="gain"] input`)?.value === '3' && /offset\.bin/.test(document.querySelector(`${a} [data-plugfile="table"]`)?.textContent ?? ''), ask, 60000), await p.$eval('#pluginSet', (e) => e.textContent));
  await p.click(`${ask} [data-plugclear="table"]`);
  check('Clear forgets the file', await until((a) => !/offset\.bin/.test(document.querySelector(`${a} [data-plugfile="table"]`)?.textContent ?? ''), ask));
  // what the folder shares for the plugin comes before yours, until you set it aside
  await p.evaluate(() => window.__putIn(['.tlmbench', 'plugin-settings'], 'asking.toml', 'schema = 1\nplugin = "asking"\nsettings = { gain = 5 }\n'));
  await again();
  got = await reads(200);
  check("a folder's shared setting comes before yours (20 × 2 × 5)", got === 200, [got, await note()]);
  await rail('settings');
  check('Settings shows it greyed, with no Share in a tab', await until((a) => document.querySelector(`${a} [data-plugset="gain"] input:disabled`)?.value === '5' && !document.querySelector(`${a} [data-plugshare]`), ask, 60000), await p.$eval('#pluginSet', (e) => e.textContent));
  await p.click(`${ask} [data-plugmine]`);
  await until((a) => document.querySelector(`${a} [data-plugset="gain"] input:not(:disabled)`)?.value === '3', ask);
  await again();
  got = await reads(120);
  check('Use mine instead brings yours back, and is kept after a reload (20 × 2 × 3)', got === 120, [got, await note()]);
  check('no page errors', errs.length === 0, errs);
} catch (e) {
  bad++;
  console.log('  FAIL threw', e.message);
}
await browser.close();
server.close();
console.log(`${bad ? 'FAIL' : 'PASS'} browserasking: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
