// Browser-only mode: the UI in a tab with the core compiled to WASM in the page and no app behind it. A CSV chosen with the
// picker or dropped on the page opens and draws (the decoder's own CSV reader, so a name's unit, the time column and time that
// goes backwards are read as in the app); what was read is kept in the browser's private storage, and the same file opens
// from it next time. Needs the built page (just viewer); without it the test says so and passes.
import { createReadStream, existsSync, readFileSync, statSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const DIR = fileURLToPath(new URL('.', import.meta.url));
const ROOT = join(DIR, '../../..');
const SITE = join(ROOT, 'app/browser/dist');
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');

if (!existsSync(join(SITE, 'index.html')) || !existsSync(join(SITE, 'tlmbench_web.wasm'))) {
  console.log('SKIP browseronly: needs the page (just viewer)');
  console.log('PASS browseronly: 0 ok, 0 failed (skipped)');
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

// a CSV with a unit in a header, and a time that goes back once
const rows = ['time,Speed [m/s],temp'];
for (let i = 0; i < 3000; i++) rows.push(`${i === 1500 ? 149.5 : i / 10},${Math.sin(i / 40)},${20 + i / 300}`);
const csv = { name: 'bench run.csv', mimeType: 'text/csv', buffer: Buffer.from(rows.join('\n') + '\n') };

// a tlmbench reference file (.tlm): the header holds the descriptor; 8-byte records: u32 time in us, i16 in mV, u8 flag, a pad
function makeTlm(n) {
  const toml = `schema = 1
name = "bench"
record_size = 8
[time]
source = "field"
field = "t"
unit = "us"
[[fields]]
name = "t"
type = "u32"
offset = 0
[[fields]]
name = "volts"
type = "i16"
offset = 4
unit = "V"
scale = 0.001
[[fields]]
name = "armed"
type = "u8"
offset = 6
`;
  const headerLen = Math.ceil((24 + Buffer.byteLength(toml)) / 64) * 64;
  const b = Buffer.alloc(headerLen + n * 8);
  b.write('TLMBENCH', 0);
  b.writeUInt16LE(1, 8);
  b.writeUInt32LE(headerLen, 12);
  b.writeUInt32LE(Buffer.byteLength(toml), 16);
  b.write(toml, 24);
  for (let i = 0; i < n; i++) {
    const o = headerLen + i * 8;
    b.writeUInt32LE(i * 1000, o);
    b.writeInt16LE(Math.round(Math.sin(i / 50) * 3000), o + 4);
    b.writeUInt8(i % 200 < 100 ? 1 : 0, o + 6);
  }
  return b;
}
const tlm = { name: 'flight.tlm', mimeType: 'application/octet-stream', buffer: makeTlm(4000) };

const browser = await chromium.launch();
try {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const p = await ctx.newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  const fetched = [];
  p.on('request', (r) => fetched.push(new URL(r.url()).pathname.split('/').pop()));
  const until = async (fn, arg, ms = 10000) => {
    const t = Date.now();
    while (Date.now() - t < ms) {
      if (await p.evaluate(fn, arg).catch(() => false)) return true;
      await p.waitForTimeout(60);
    }
    return false;
  };
  await p.goto(url, { waitUntil: 'domcontentloaded' });
  check('the page starts with no file, as the app does', await until(() => /No recording open/.test(document.body.textContent ?? '')));
  check('it offers no live source, and a folder only where the browser has the picker (audit, R2.2; D-brow-10)', (!(await p.$('#startPage [data-start="folder"]')) === !(await p.evaluate(() => typeof window.showDirectoryPicker === 'function'))) && !(await p.$('#startPage [data-start="live"]')) && !!(await p.$('#startPage [data-start="open"]')) && !/Open a folder/.test(await p.$eval('#explorer', (e) => e.textContent ?? '')));

  // the picker
  const chooser = p.waitForEvent('filechooser');
  await p.click('#explorer .exnone button:last-of-type');
  await (await chooser).setFiles(csv);
  // the import dialog, as in the app (owner, Dec 14: D-brow-12): its columns from the core in the page; a name and a unit
  // chosen there are the channel's
  check('a CSV asks how to import it first, as in the app (D-brow-12)', await until(() => !!document.getElementById('impGo') && /Speed/.test(document.getElementById('impCols')?.textContent ?? '')), await p.evaluate(() => document.getElementById('importDlg')?.textContent?.slice(0, 200)));
  await p.fill('[data-h=temp] .impnm', 'bench temp');
  await p.fill('[data-h=temp] .impun', 'degC');
  await p.click('#impGo');
  check('the file opens in a tab, named as the file', await until(() => /bench run\.csv/.test(document.querySelector('#wsTabs .wstab')?.textContent ?? '')), await p.$$eval('#wsTabs .wstab', (t) => t.map((x) => x.textContent)));
  check('its channels list with the unit read from the header, its time column too', await until(() => document.querySelectorAll('#explorer .tree .row.chan').length === 3 && /Speed/.test(document.querySelector('#explorer .tree')?.textContent ?? '')), await p.$$eval('#explorer .tree .row.chan', (r) => r.map((x) => x.textContent)));
  check('with the name and unit chosen in the dialog', await until(() => [...document.querySelectorAll('#explorer .tree .row.chan')].some((r) => /^bench temp/.test(r.textContent.trim()) && /degC/.test(r.textContent))), await p.$$eval('#explorer .tree .row.chan', (r) => r.map((x) => x.textContent.trim())));
  check('the choices are kept in this browser, by the header', await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.importProfiles') ?? '[]').some((x) => x.header.join() === 'time,Speed,temp')), await p.evaluate(() => localStorage.getItem('tlmbench.importProfiles')));
  check('the first open parses the file', (await p.evaluate(() => window.__tlmCache)) === 'miss');
  check('in a Worker, not on the page\'s thread (R2.2)', (await p.evaluate(() => window.__tlmParse)) === 'worker', await p.evaluate(() => window.__tlmParse));
  check('time that goes backwards is flagged on opening, not reordered', await until(() => /Time goes backwards in 1 row \(first at data row 1501/.test(document.body.textContent ?? '')), await p.evaluate(() => document.querySelector('#note, .note')?.textContent ?? ''));
  check('and the chart is drawn', await until(() => {
    const c = document.getElementById('gl');
    const g = c?.getContext('webgl2') ?? null;
    return !!c && c.width > 0;
  }));
  // the pane views the core answers (owner, on a phone, Nov 26: Gauges stayed at "reading…", the page had no
  // widgets_frame): each draws what the core gives
  const errsBefore = errs.length;
  const view = async (vm, i = 0) => {
    await p.hover(`#stack [data-pane="${i}"] .phead`);
    await p.click(`#stack [data-pane="${i}"] [data-vmenu]`);
    await p.click(`.menu [data-vm="${vm}"]`);
  };
  await view('gauges');
  check('Gauges read their values (no "reading…")', await until(() => document.querySelectorAll('#stack [data-pane="0"] [data-gw]').length > 0 && !document.querySelector('#stack [data-pane="0"] .gpend')), await p.$eval('#stack [data-pane="0"]', (e) => e.textContent.replace(/\s+/g, ' ').slice(0, 200)));
  await view('spectrum');
  check('Spectrum names a peak', await until(() => /peak/.test(document.querySelector('#stack [data-pane="0"] .specinfo')?.textContent ?? '')), await p.$eval('#stack [data-pane="0"]', (e) => e.textContent.replace(/\s+/g, ' ').slice(0, 200)));
  await view('spectrogram');
  check('Spectrogram is drawn, and names the strongest frequency', await until(() => /strongest .*Hz/.test(document.querySelector('#stack [data-pane="0"] [data-specline]')?.textContent ?? '')), await p.$eval('#stack [data-pane="0"]', (e) => e.textContent.replace(/\s+/g, ' ').slice(0, 300)));
  // XY keeps quiet when the core doesn't answer (it draws empty axes): watch what xy_points gives
  await p.evaluate(() => {
    const i = window.__TAURI_INTERNALS__;
    const inv = i.invoke;
    window.__xy = [];
    i.invoke = (c, a) => {
      const r = inv(c, a);
      if (c === 'xy_points') Promise.resolve(r).then((x) => window.__xy.push(x?.byteLength > 0 ? 'ok' : 'empty'), (e) => window.__xy.push(String(e?.message ?? e)));
      return r;
    };
  });
  // XY needs two channels: both, in a pane of their own
  await view('chart');
  await p.click('#explorer .tree .row.chan');
  await p.keyboard.press('ControlOrMeta+a');
  await p.click('#selBar [data-sel="chart"]');
  const both = await p.evaluate(() => window.__tlmApp.sel());
  await view('xy', both);
  check('XY gets its points from the core', await until(() => window.__xy.includes('ok')), await p.evaluate(() => window.__xy));
  check('...with no "not available here"', !errs.slice(errsBefore).some((e) => /not available here/.test(e)), errs.slice(errsBefore));
  // a table sorts and filters, and ▲ ▼ step through the matches: the page's core runs the query (the commands were
  // missing, so sort and filter did nothing, Nov 26; D-ui-62)
  await view('table', both);
  const T = `#stack [data-pane="${both}"] [data-table]`;
  /** Column `col`'s cells of the rows on screen, as numbers. */
  const colVals = (col) => p.$eval(T, (t, col) => {
    const at = [...t.querySelectorAll('.thead [data-col]')].findIndex((h) => h.getAttribute('data-col') === col);
    return [...t.querySelectorAll('[data-row]')].map((r) => parseFloat(r.children[at]?.textContent ?? '')).filter((v) => !Number.isNaN(v));
  }, col);
  /** Polls until the rows on screen of `col` pass `ok`. */
  const rowsAre = async (col, ok) => {
    for (let k = 0; k < 150; k++) {
      const v = await colVals(col);
      if (v.length > 3 && ok(v)) return true;
      await p.waitForTimeout(60);
    }
    return false;
  };
  const tstat = () => p.$eval(`${T} [data-tstat]`, (e) => e.textContent ?? '').catch(() => '');
  check('the table shows the rows', await until((t) => /3,000 rows/.test(document.querySelector(`${t} [data-tstat]`)?.textContent ?? ''), T), await tstat());
  await p.hover(`${T} [data-col="c1"]`);
  await p.click(`${T} [data-colmenu="c1"]`);
  await p.click('.menu [data-hm="desc"]');
  const speed = Array.from({ length: 3000 }, (_, i) => Math.sin(i / 40));
  const top = Math.max(...speed);
  check('Sort descending puts the largest Speed first', (await p.getAttribute(`${T} [data-col="c1"]`, 'aria-sort')) === 'descending' && (await rowsAre('c1', (v) => Math.abs(v[0] - top) < 0.001 && v.every((x, j) => j === 0 || x <= v[j - 1]))), await colVals('c1'));
  await p.hover(`${T} [data-col="c1"]`);
  await p.click(`${T} [data-colmenu="c1"]`);
  await p.click('.menu [data-hm="asc"]');
  check('and ascending the smallest', await rowsAre('c1', (v) => Math.abs(v[0] - Math.min(...speed)) < 0.001 && v.every((x, j) => j === 0 || x >= v[j - 1])), await colVals('c1'));
  await p.hover(`${T} [data-col="c1"]`);
  await p.click(`${T} [data-colmenu="c1"]`);
  await p.click('.menu [data-hm="clear"]');
  await p.fill(`${T} [data-filter="c1"]`, '> 0.9');
  const over = speed.filter((v) => v > 0.9).length;
  const runs = speed.reduce((n, v, i) => n + (v > 0.9 && !(i > 0 && speed[i - 1] > 0.9) ? 1 : 0), 0);
  check('a filter leaves the rows that pass, counted of the rows in view', await until((n) => new RegExp(`^${n} of 3,000 rows`).test(document.querySelector('[data-table] [data-tstat]')?.textContent ?? ''), over.toLocaleString()), [await tstat(), over]);
  check('every row shown passes', await rowsAre('c1', (v) => v.every((x) => x > 0.899)), await colVals('c1'));
  check('it counts the matches (runs)', await until((n) => document.querySelector('[data-table] [data-fpos]')?.textContent === n, `${runs} matches`), await p.$eval(`${T} [data-fpos]`, (e) => e.textContent).catch(() => null));
  await p.click(`${T} [data-fstep="1"]`);
  check('▼ goes to the first match, cursor A on it', await until((n) => document.querySelector('[data-table] [data-fpos]')?.textContent === n && window.__tlmApp.cursors().A != null, `1 of ${runs}`), [await p.$eval(`${T} [data-fpos]`, (e) => e.textContent), await p.evaluate(() => window.__tlmApp.cursors())]);
  const firstMatch = speed.findIndex((v) => v > 0.9);
  check('...the first row that passes', (await p.evaluate(() => window.__tlmApp.cursors().A)) === String(firstMatch * 100_000_000), [await p.evaluate(() => window.__tlmApp.cursors().A), firstMatch]);
  await p.click(`${T} [data-fstep="-1"]`);
  check('▲ steps back, wrapping to the last', await until((n) => document.querySelector('[data-table] [data-fpos]')?.textContent === n, `${runs} of ${runs}`), await p.$eval(`${T} [data-fpos]`, (e) => e.textContent));
  await p.fill(`${T} [data-filter="c1"]`, '');
  check('no filter: every row again', await until((t) => /^3,000 rows/.test(document.querySelector(`${t} [data-tstat]`)?.textContent ?? ''), T), await tstat());
  // a column header dragged onto another pane (the browser's own drag here): its column leaves the table with the header the
  // drag started on, so the drag's end never reached the page and "Drop here for a new pane" stayed (rc.3 test plan 11.3)
  {
    const box = async (sel) => {
      const b = await p.locator(sel).first().boundingBox();
      return { x: b.x + b.width / 2, y: b.y + Math.min(12, b.height / 2) };
    };
    const a = await box(`${T} .tth[data-col="c1"] .tlab`);
    await p.mouse.move(a.x, a.y);
    await p.mouse.down();
    await p.mouse.move(a.x + 20, a.y + 20, { steps: 4 });
    await until(() => document.querySelectorAll('#stack [data-dropgap]').length > 0, null, 2000);
    const b = await box('#stack [data-pane="0"] .plot');
    await p.mouse.move(b.x, b.y, { steps: 8 });
    await p.mouse.up();
    check('a table\'s column dragged onto another pane moves there', await until((k) => { const ps = window.__tlmApp.panes(); return ps[0].includes(1) && !ps[k].includes(1); }, both), await p.evaluate(() => window.__tlmApp.panes()));
    check('...and "Drop here for a new pane" goes away after the drop', await until(() => document.querySelectorAll('#stack [data-dropgap]').length === 0), await p.$$eval('#stack [data-dropgap]', (g) => g.length));
  }
  await view('chart', both);

  // kept in the browser's private storage: after a reload the same file opens from it
  await p.waitForTimeout(800);
  const stored = await p.evaluate(async () => {
    const dir = await (await navigator.storage.getDirectory()).getDirectoryHandle('tlmbench-cache');
    const names = [];
    for await (const [n] of dir.entries()) names.push(n);
    return names;
  });
  check('what was read is kept in private storage', stored.length === 1 && stored[0].endsWith('.bin'), stored);
  await p.reload({ waitUntil: 'domcontentloaded' });
  await p.waitForSelector('#explorer');
  check('the file is back after the reload, with no picker (R2.2)', await until(() => /bench run\.csv/.test(document.querySelector('#wsTabs .wstab')?.textContent ?? ''), null, 15000), await p.$$eval('#wsTabs .wstab', (t) => t.map((x) => x.textContent)));
  const how = await p.evaluate(() => window.__tlmCache);
  check('from the stored columns, with no parse', how === 'restored', how);
  check('with its channels listed again', await until(() => document.querySelectorAll('#explorer .tree .row.chan').length === 3 && /Speed/.test(document.querySelector('#explorer .tree')?.textContent ?? '')));

  // what a tab doesn't have is hidden, not greyed (D-brow-05): live sources, Share, more windows (rules and checks, layouts,
  // several files and events came to it after 1.0.1: t_browserchecks, t_browserlayouts, t_browsertogether, t_browserevents)
  const none = async (sel) => (await p.$$(sel)).length === 0;
  // the start page shows over the restored tabs at launch
  if (await p.$('#startPage.overlay')) await p.click('#startPage.overlay [aria-label="Close the start page"]');
  await until(() => !document.querySelector('#startPage.overlay'));
  // a channel's display settings have Scale, Offset and missing values: the page's core makes them (owner, Dec 14; they
  // were left out until then, as the core said "adjust_apply is not available here"); t_browserderive uses them
  await p.click('#stack [data-pane="0"] .chip');
  check('a channel\'s settings offer Scale, Offset and Treat as missing (owner, Dec 14)', await until(() => !!document.querySelector('#chEditor [data-d="unit"]')) && !!(await p.$('#chEditor [data-d="scale"]')) && !!(await p.$('#chEditor [data-m="vals"]')) && !!(await p.$('#chEditor [data-m="when"]')));
  await p.keyboard.press('Escape');
  check('the rail has Rules & checks, Layouts and Events, and no Live', !(await none('[data-rail="layouts"]')) && !(await none('[data-rail="checks"]')) && (await none('[data-rail="live"]')) && !(await none('[data-rail="events"]')) && !!(await p.$('[data-rail="explorer"]')) && !!(await p.$('[data-rail="measure"]')) && !!(await p.$('[data-rail="settings"]')), await p.$$eval('[data-rail]', (e) => e.map((x) => x.dataset.rail)));
  check('Explorer has the Derive button (ƒ)', !(await none('#exDerive')));
  await p.click('#explorer .tree .row.chan');
  check('a channel selected offers Add, Chart, Table, Remove and Derive', !!(await p.$('#selBar [data-sel="add"]')) && !(await none('#selBar [data-sel="derive"]')));
  await p.click('#explorer .tree .row.chan', { button: 'right' });
  const cm = await p.$$eval('.chanmenu .mi', (e) => e.map((x) => x.textContent ?? ''));
  check('a channel\'s right-click menu has Derive, Mark when and Add check', cm.some((t) => /^Mark when/.test(t)) && cm.some((t) => /^Add check/.test(t)) && cm.some((t) => /^Derive/.test(t)), cm);
  await p.keyboard.press('Escape');
  await p.click('#explorer .row.file', { button: 'right' });
  const fm = await p.$$eval('.filemenu .mi', (e) => e.map((x) => x.textContent ?? ''));
  check('a file\'s menu has Open with layout ▸, Compare, Add to this tab, Make primary and Alignment, and not Show in Finder', ['Open with layout', 'Compare', 'Add to this tab', 'Make primary', 'Alignment'].every((n) => fm.some((t) => t.startsWith(n))) && !fm.some((t) => /Finder|Explorer|file manager/.test(t)) && fm.some((t) => /Close this file/.test(t)), fm);
  await p.keyboard.press('Escape');
  await p.click('#exMore');
  check('Explorer\'s ⋯ has Recipes and profiles…', (await p.$$eval('.exmenu .mi', (e) => e.map((x) => x.textContent ?? ''))).some((t) => /Recipes and profiles/.test(t)));
  await p.keyboard.press('Escape');
  await p.evaluate(() => window.__tlmSettings.set('leftPanel', 'events'));
  check('a saved Events panel opens (it was Explorer while a tab had none)', await until(() => !!document.querySelector('[data-panel="events"]:not([hidden]) #evMarker')), await p.evaluate(() => window.__tlmSettings?.get?.('leftPanel')));
  await p.click('[data-rail="explorer"]');
  check('the bar has Event markers and + for layouts', !(await none('#wsTabNew')) && !(await none('#b-events')));
  await p.click('#wsTabs .wstab .tm');
  const tm = await p.$$eval('.tabmenu .mi', (e) => e.map((x) => x.textContent ?? ''));
  check('the tab menu saves and exports the tab as a layout, with no Share or new window', ['Save layout', 'Save as', 'Export file', 'Close'].every((n) => tm.some((t) => t.startsWith(n))) && !tm.some((t) => /Share|window/.test(t)), tm);
  await p.keyboard.press('Escape');
  await p.click('#b-more');
  const mm = await p.$$eval('.moremenu .mi', (e) => e.map((x) => x.textContent ?? ''));
  check('⋯ has no Link views (a tab has one window)', mm.length > 0 && !mm.some((t) => /Link/.test(t)), mm);
  await p.keyboard.press('Escape');
  // Export: the page's core has no export commands (they offered Export to HTML and Export data and failed); the image is
  // the page's own, saved as a download
  await p.click('#b-export');
  const xm = await p.$$eval('.exportmenu .mi', (e) => e.map((x) => x.dataset.xm));
  check('Export offers only Save the view as an image (Export to HTML and Export data need the app)', xm.join() === 'image', xm);
  await p.click('.exportmenu [data-xm="image"]');
  await until(() => !!document.querySelector('#imageDlg'));
  const errsAt = errs.length;
  const [dl] = await Promise.all([p.waitForEvent('download', { timeout: 8000 }).catch(() => null), p.click('#imGo')]);
  check('Save downloads the image (a PNG named for the file)', !!dl && /\.png$/.test(dl.suggestedFilename()), dl?.suggestedFilename());
  check('...and says so, with no error', await until(() => !document.querySelector('#imageDlg') && /Saved .*\.png/.test(document.querySelector('#wsNote')?.textContent ?? '')) && errs.length === errsAt, [await p.$eval('#wsNote', (e) => e.textContent).catch(() => null), errs.slice(errsAt)]);
  await p.click('#stack [data-vmenu]');
  const vm = await p.$$eval('.viewmenu .mi', (e) => e.map((x) => x.textContent ?? ''));
  check('a pane\'s view menu has Checks', vm.some((t) => /^Checks/.test(t)) && vm.some((t) => /Chart/.test(t)), vm);
  await p.keyboard.press('Escape');
  await p.click('[data-rail="settings"]');
  await p.click('#setResetApp');
  const rs = await p.$$eval('.rrow', (e) => e.map((x) => x.textContent ?? ''));
  check('Reset app lists what this browser keeps: events, import profiles, recipes, sets, layouts and alignments (D-brow-12, owner Dec 14)', ['Your events', 'Import profiles', 'Recipes', 'Rules and checks', 'Layouts', 'Alignments'].every((n) => rs.some((t) => t.startsWith(n))), rs);
  // what it starts with ticked resets with no error (rc.4 browser plan A1.2: "reset_app is not available here"); settings and
  // the cache left as they are for the rest of this test
  await p.click('#resetDlg [data-reset="settings"]');
  await p.click('#resetDlg [data-reset="cache"]');
  await p.click('#resetGo');
  check('...and forgets the import profiles this browser keeps (D-brow-12)', await until(() => (localStorage.getItem('tlmbench.importProfiles') ?? '[]') === '[]' || localStorage.getItem('tlmbench.importProfiles') === null), await p.evaluate(() => localStorage.getItem('tlmbench.importProfiles')));
  check('...and Reset goes through with what it starts with ticked', await until(() => /^Reset:/.test(document.querySelector('#wsNote')?.textContent ?? '')), await p.$eval('#wsNote', (e) => e.textContent).catch(() => null));

  // a pane dragged in the browser shows a label of its own, not the browser's snapshot of the page (Chromium drew a
  // pane's outline wrong over the charts' WebGL canvas; rc.4 browser plan A2.1)
  await p.click('[data-rail="explorer"]');
  await p.evaluate(() => {
    window.__dragImages = [];
    const o = DataTransfer.prototype.setDragImage;
    DataTransfer.prototype.setDragImage = function (el, x, y) {
      window.__dragImages.push(el.textContent);
      return o.call(this, el, x, y);
    };
  });
  await p.locator('#stack [data-pane="0"] .pnum').dragTo(p.locator('#stack'), { targetPosition: { x: 40, y: 8 } });
  check('a pane dragged in the browser shows a label of its own', (await p.evaluate(() => window.__dragImages)).some((t) => /^Pane 1$/.test(t)), await p.evaluate(() => window.__dragImages));
  check('...which goes once the drag has its picture', await until(() => !document.querySelector('[data-draglabel]')));
  await p.click('[data-rail="explorer"]');

  // a big file: the page keeps answering while it is read (frames keep coming), and it opens
  await p.evaluate(() => {
    window.__frames = 0;
    const tick = () => ((window.__frames += 1), requestAnimationFrame(tick));
    requestAnimationFrame(tick);
    const rows = ['time,a,b,c'];
    for (let i = 0; i < 600000; i++) rows.push(`${i / 1000},${Math.sin(i / 500)},${i % 97},${(i * 7) % 1000}`);
    const dt = new DataTransfer();
    dt.items.add(new File([rows.join('\n') + '\n'], 'big.csv', { type: 'text/csv' }));
    window.dispatchEvent(new DragEvent('dragenter', { dataTransfer: dt, bubbles: true, cancelable: true }));
    window.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
  });
  const f0 = await p.evaluate(() => window.__frames);
  await until(() => !!document.getElementById('impGo'), null, 30000);
  await p.click('#impGo');
  check('a big CSV opens', await until(() => [...document.querySelectorAll('#wsTabs .wstab')].some((t) => /big\.csv/.test(t.textContent ?? '')), null, 60000));
  const f1 = await p.evaluate(() => window.__frames);
  check('and the page kept drawing frames while it was parsed', f1 - f0 >= 5, [f0, f1]);

  // a drop
  await p.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add(new File(['t,v,mode\n0,1,Idle\n1,2,Mission\n2,3,Idle\n'], 'dropped.csv', { type: 'text/csv' }));
    window.dispatchEvent(new DragEvent('dragenter', { dataTransfer: dt, bubbles: true, cancelable: true }));
    window.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
  });
  await until(() => !!document.getElementById('impGo'), null, 30000);
  await p.click('#impGo');
  check('a file dropped on the page opens too', await until(() => [...document.querySelectorAll('#wsTabs .wstab')].some((t) => /dropped\.csv/.test(t.textContent ?? ''))), await p.$$eval('#wsTabs .wstab', (t) => t.map((x) => x.textContent)));
  await p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /dropped\.csv/.test(t.textContent ?? ''))?.click());
  // the tab can still be rendering when it is first clicked (CI, Dec 7: big.csv stayed in front): click until it is
  check('its text column is a labelled channel in the page too (D-ingest-12)', await until(() => {
    const tab = [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /dropped\.csv/.test(t.textContent ?? ''));
    if (tab && tab.getAttribute('aria-selected') !== 'true') tab.click();
    return window.__tlmApp.fmt(2, 1) === 'Mission' && window.__tlmApp.fmt(2, 0) === 'Idle';
  }), await p.evaluate(() => [window.__tlmApp.fmt(2, 0), window.__tlmApp.fmt(2, 1), document.querySelector('#wsTabs [aria-selected=true]')?.textContent, [...document.querySelectorAll('#explorer .row.chan')].map((r) => r.textContent.trim())]));

  // a file with a header that has choices opens with them, without asking
  await p.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add(new File(['t,v,mode\n0,4,Idle\n1,5,Idle\n'], 'dropped again.csv', { type: 'text/csv' }));
    window.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
  });
  check('a second file with the same header opens without asking', (await until(() => [...document.querySelectorAll('#wsTabs .wstab')].some((t) => /dropped again\.csv/.test(t.textContent ?? '')))) && !(await p.$('#impGo')), await p.$$eval('#wsTabs .wstab', (t) => t.map((x) => x.textContent)));

  // a .tlm: the decoder's own header and descriptor reader, in the page
  {
    const chooser2 = p.waitForEvent('filechooser');
    await p.evaluate(() => document.querySelector('#b-more')?.click());
    await p.click('.moremenu .mi:has-text("Open recording")');
    await (await chooser2).setFiles(tlm);
    check('a .tlm opens in a tab', await until(() => [...document.querySelectorAll('#wsTabs .wstab')].some((t) => /flight\.tlm/.test(t.textContent ?? ''))), await p.$$eval('#wsTabs .wstab', (t) => t.map((x) => x.textContent)));
    check('its fields list as channels, the time field too (on by default), with the unit from its descriptor', await until(() => { const r = [...document.querySelectorAll('#explorer .tree .row.chan')].map((x) => x.textContent ?? ''); return r.length === 3 && /volts/.test(r[1]) && /armed/.test(r[2]); }), await p.$$eval('#explorer .tree .row.chan', (r) => r.map((x) => x.textContent)));
    check('read in the Worker', (await p.evaluate(() => window.__tlmParse)) === 'worker');
    const w = await until(() => window.__tlmApp.view().t0 !== window.__tlmApp.view().t1) && (await p.evaluate(() => window.__tlmApp.view()));
    check('its time field gives the times: 4,000 records a millisecond apart (the view ends 1 ns after the last)', w && w.t0 === '0' && w.t1 === '3999000001', w);
  }

  // Parquet: its reader is a module of its own, fetched only now; every codec reads the same file (files from tools/testdata/parquet_codecs.py)
  {
    check('the Parquet module was not fetched before a Parquet file was opened', !fetched.includes('tlmbench_parquet.wasm'), fetched);
    for (const codec of ['snappy', 'zstd', 'brotli', 'gzip', 'lz4', 'none']) {
      const name = `codecs-${codec}.parquet`;
      const buffer = readFileSync(join(ROOT, 'crates/web-parquet/tests/fixtures', name));
      await p.evaluate(([name, bytes]) => {
        const dt = new DataTransfer();
        dt.items.add(new File([new Uint8Array(bytes)], name));
        window.dispatchEvent(new DragEvent('dragenter', { dataTransfer: dt, bubbles: true, cancelable: true }));
        window.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
      }, [name, [...buffer]]);
      check(`a ${codec}-compressed Parquet file opens`, await until((n) => [...document.querySelectorAll('#wsTabs .wstab')].some((t) => t.textContent?.includes(n)), name), await p.$$eval('#wsTabs .wstab', (t) => t.map((x) => x.textContent)));
      if (codec === 'snappy') {
        check('its numeric columns are channels, the time column and the text column left out, units from the field and the name', await until(() => { const r = [...document.querySelectorAll('#explorer .tree .row.chan')].map((x) => x.textContent ?? ''); return r.length === 3 && /speed/.test(r[0]) && /Temp/.test(r[1]) && /armed/.test(r[2]); }), await p.$$eval('#explorer .tree .row.chan', (r) => r.map((x) => x.textContent)));
        check('read in the Worker', (await p.evaluate(() => window.__tlmParse)) === 'worker');
        const v = await until(() => window.__tlmApp.view().t0 !== window.__tlmApp.view().t1) && (await p.evaluate(() => window.__tlmApp.view()));
        check('its time runs from the first row to the last one that has a time (1,999 ms: the microsecond column read right)', v && v.t0 === '0' && v.t1 === '1999000001', v);
      }
    }
    check('the Parquet module was fetched when one was opened', fetched.includes('tlmbench_parquet.wasm'), fetched);
  }

  // a file the page can't read says so (a binary one opens the descriptor form instead: t_browserdesc)
  await p.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add(new File(['a log, not data\n'], 'notes.log'));
    window.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
  });
  check('a text file it can’t read says what browser-only mode reads', await until(() => /browser-only mode reads CSV, Parquet, MAT \(v5 and v7\) and \.tlm files, binary files a descriptor describes, and files a WASM plugin decodes/.test(document.body.textContent ?? '')), await p.evaluate(() => document.querySelector('#wsNote')?.textContent));
  // the viewer's rule (sheet R12) holds here too: what a tab can't do is left out, not a button that does nothing
  check('no Live in the rail (a tab has no live sources)', !(await p.$('[data-rail="live"]')));
  await p.click('[data-rail="settings"]');
  check('Settings leaves out what needs the app: browser access, live recording, shared configuration', await p.evaluate(() => !document.querySelector('#browserSet, #liveSet, #sharedSet')));
  check('and its Plugins take WASM plugins only, added to this browser (no plugins folder to open; t_browserplugin)', await p.evaluate(() => !!document.querySelector('#pluginSet #pluginsAdd') && !document.querySelector('#pluginsOpen')));
  check('and keeps the cache, which a tab has, with no cache folder to show', await p.evaluate(() => !!document.querySelector('#settings .cache, .cache') && !document.querySelector('#cacheOpen')));
  await p.$eval('#profileSet', (e) => e.scrollIntoView());
  check('Settings › Import profiles lists the choices this browser keeps, one a header (those since Reset app)', await until(() => [...document.querySelectorAll('#profileSet [data-profile]')].map((e) => e.dataset.profile).join('|') === 't,v,mode|time,a,b,c'), await p.evaluate(() => [document.querySelector('#profileSet')?.textContent?.slice(0, 200), localStorage.getItem('tlmbench.importProfiles')?.slice(0, 300)]));
  check('no page errors', errs.length === 0, errs);
} catch (e) {
  bad++;
  console.log('  FAIL threw', e.message);
}
await browser.close();
server.close();
console.log(`${bad ? 'FAIL' : 'PASS'} browseronly: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
