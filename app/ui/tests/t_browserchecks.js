// Rules and checks in a browser tab (docs/manual/18-browser-only.md): a folder's check sets and recipes are read with it and
// run in the page, with the verdicts, violations and events the app gives (crates/store/tests/agree/expected.json, which the
// store writes); the panel, the editor, Mark when…, event marks, the Checks view and check tiles; sets of your own kept in the
// browser, out and in as files; the folder's report and its CSV; and a big file checked while the page keeps drawing.
// The folder is a real directory handle (the browser's private storage) in place of the native picker. t_browserchecksdrive
// and t_browserinvoke test the same code without a browser.
// BIG_ROWS=5000000 checks a bigger file (1.5 million rows by default); the times are printed.
// Needs the built page (just viewer); without it the test says so and passes.
import { createReadStream, existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const DIR = fileURLToPath(new URL('.', import.meta.url));
const ROOT = join(DIR, '../../..');
const SITE = join(ROOT, 'app/browser/dist');
const AGREE = join(ROOT, 'crates/store/tests/agree');
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');

if (!existsSync(join(SITE, 'index.html')) || !existsSync(join(SITE, 'tlmbench_web.wasm'))) {
  console.log('SKIP browserchecks: needs the page (just viewer)');
  console.log('PASS browserchecks: 0 ok, 0 failed (skipped)');
  process.exit(0);
}
let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)?.slice(0, 600)}`}`);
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

// ---------- the folder both the app's results and this page read ----------
const expected = JSON.parse(readFileSync(join(AGREE, 'expected.json'), 'utf8'));
const files = {};
const add = (rel) => {
  for (const n of readdirSync(join(AGREE, rel)))
    if (statSync(join(AGREE, rel, n)).isDirectory()) add(join(rel, n));
    else if (!/^(cases|expected)\.json$|^README/.test(n)) files[join(rel, n)] = readFileSync(join(AGREE, rel, n)).toString('base64');
};
add('');
// a file the template decoder reads, when it is built: a report runs plugins too
const PLUGIN = join(ROOT, 'plugins/template-decoder/target/wasm32-wasip2/release/my_decoder.wasm');
if (existsSync(PLUGIN)) {
  const b = Buffer.alloc(8 + 14 * 50);
  b.write('DEMO', 0);
  b.writeUInt32LE(50, 4);
  for (let i = 0; i < 50; i++) (b.writeBigUInt64LE(BigInt(i * 1000), 8 + 14 * i), b.writeFloatLE(i, 16 + 14 * i));
  files['bench.demo'] = b.toString('base64');
  files['.tlmbench/plugins/my_decoder.wasm'] = readFileSync(PLUGIN).toString('base64');
}

/** Alike as the core's own test has it: text and whole numbers exactly, others to 1e-12. */
const alike = (a, b) =>
  typeof a === 'number' && typeof b === 'number'
    ? a === b || Math.abs(a - b) <= 1e-12 * Math.max(Math.abs(a), Math.abs(b))
    : a && b && typeof a === 'object' && typeof b === 'object'
      ? Object.keys(a).length === Object.keys(b).length && Object.keys(a).every((k) => k in b && alike(a[k], b[k]))
      : a === b;

const browser = await chromium.launch();
/** A page of the site, with the folder behind its picker. */
async function tab(ctx, errs) {
  const p = await ctx.newPage();
  p.setDefaultTimeout(15000);
  p.on('pageerror', (e) => errs.push(e.message));
  p.on('dialog', (d) => d.accept());
  await p.addInitScript(() => {
    window.showDirectoryPicker = async () => {
      const root = await (await navigator.storage.getDirectory()).getDirectoryHandle('agree', { create: true });
      for (const [path, b64] of Object.entries(window.__files)) {
        const at = path.split('/');
        let d = root;
        for (const n of at.slice(0, -1)) d = await d.getDirectoryHandle(n, { create: true });
        const w = await (await d.getFileHandle(at.at(-1), { create: true })).createWritable();
        await w.write(Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)));
        await w.close();
      }
      return root;
    };
  });
  const until = async (fn, arg, ms = 15000) => {
    const t = Date.now();
    while (Date.now() - t < ms) {
      const r = await p.evaluate(fn, arg).catch(() => null);
      if (r) return r;
      await p.waitForTimeout(50);
    }
    return null;
  };
  const text = (sel) => p.$eval(sel, (e) => e.innerText).catch(() => null);
  const rail = async (which) => {
    if (await p.$(`[data-panel="${which}"]:not([hidden])`)) return;
    await p.click(`[data-rail="${which}"]`);
  };
  return { p, until, text, rail };
}
const row = (path) => `#explorer .row.file[data-path="${path}"]`;

try {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, acceptDownloads: true });
  const errs = [];
  const { p, until, text, rail } = await tab(ctx, errs);
  await p.goto(url, { waitUntil: 'domcontentloaded' });
  await p.evaluate((f) => (window.__files = f), files);
  await p.click('#startPage [data-start="folder"]');
  check('the folder lists its recordings', await until((s) => !!document.querySelector(s), row('local://agree/flight.csv')));

  /** Opens a file of the folder and waits for its checks. */
  const open = async (name) => {
    await rail('explorer');
    await p.dblclick(row(`local://agree/${name}`));
    await until((n) => !!document.getElementById('impGo') || [...document.querySelectorAll('#wsTabs .wstab .nm')].some((x) => x.textContent === n), name);
    if (await p.$('#impGo')) await p.click('#impGo');
    return until((n) => window.__tlmApp.checkRuns()[`local://agree/${n}`], name, 30000);
  };
  // ---------- the app's verdicts ----------
  for (const [name, file] of [['steps', 'steps.csv'], ['bench', 'bench.tlm'], ['flight', 'flight.csv']]) {
    const runs = (await open(file)) ?? {};
    const want = expected[name];
    check(`${name}: every set for it ran`, Object.keys(runs).sort().join() === Object.keys(want).sort().join(), Object.keys(runs));
    const off = Object.keys(want).filter((s) => !alike(runs[s], want[s].result));
    check(`${name}: every verdict, count, violation and value is the app's`, !off.length, off.map((s) => [runs[s]?.outcomes.find((o, i) => !alike(o, want[s].result.outcomes[i])), s]));
    const list = await p.evaluate(() => window.__tlmApp.eventList());
    const evs = Object.values(want).flatMap((w) => w.events);
    check(`${name}: and the events they mark`, list.filter((e) => e.source === 'rule' || e.source === 'check').length === evs.length, [list.length, evs.length]);
  }

  // ---------- the panel ----------
  await rail('checks');
  check("the panel lists the folder's sets with their verdicts", await until(() => ['Numbers', 'Rules', 'Samples'].every((s) => !!document.querySelector(`#checksBody [data-cset="${s}"] [data-cv]`))), await text('#checksBody'));
  check('and a set for other files apart', /For other files/.test((await text('#checksBody [data-cother="Bench only"]')) ?? ''), await text('#checksBody [data-cother="Bench only"]'));
  check('the file has its badge in Explorer or the tab', !!(await p.$('[data-chkfile]')));
  const v0 = await p.evaluate(() => window.__tlmApp.view().t0);
  await p.click('#checksBody [data-cset="Samples"] .crow.v-fail');
  check('a click on a failed check goes to its first violation', await until((t) => window.__tlmApp.view().t0 !== t, v0), v0);

  // ---------- marks on the charts, and from a table to what made them ----------
  check('the bar has Event markers, on', (await p.getAttribute('#b-events', 'aria-pressed')) === 'true');
  await p.click('#b-events');
  check('and it turns them off', await until(() => window.__tlmSettings.get('eventsOn') === false));
  await p.click('#b-events');
  await rail('explorer');
  await p.evaluate(() => {
    // one that starts inside no other event: a row has the tag of the first event it is in
    const end = (x) => BigInt(x.start) + BigInt(x.duration);
    const all = window.__tlmApp.eventList();
    const e = all.find((x) => x.source === 'rule' && !all.some((o) => o !== x && BigInt(o.start) <= BigInt(x.start) && end(o) >= BigInt(x.start)));
    window.__tlmApp.setPanes([{ channels: [1], mode: 'table' }, { channels: [1] }]);
    window.__tlmApp.setView(e.start, String(BigInt(e.start) + 1000000000n));
  });
  check('a table tags the rows a rule marked', await until(() => !!document.querySelector('#stack [data-evtag]')));
  await p.evaluate(() => document.querySelector('#stack [data-evtag]')?.click());
  check('a click on the tag shows the event in the Events panel', await until(() => !!document.querySelector('[data-panel="events"]:not([hidden]) .ev.revealed')));
  // a table's summary offers Check this… in a tab too, now that checks run here
  await p.click('#stack [data-pane="0"] [data-summary]');
  await p.click('[data-ts="on"]');
  await p.keyboard.press('Escape');
  await until(() => !!document.querySelector('#stack [data-sumcell="max:1"] button'));
  await p.click('#stack [data-sumcell="max:1"] button');
  await until(() => !!document.querySelector('.summenu'));
  await p.click('.summenu [data-sm="check"]', { timeout: 3000 }).catch(() => {});
  check("Check this… on a table's max opens the set editor with it", await until(() => [...document.querySelectorAll('#recDlg .ckrow.focus input')].some((e) => e.value === 'rpm max')), await p.$$eval('#recDlg .ckrow input', (e) => e.map((x) => x.value)).catch(() => null));
  await p.keyboard.press('Escape');
  await until(() => !document.querySelector('#recDlg'));

  // ---------- the Checks view and a check tile ----------
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [], mode: 'checks' }, { channels: [1], mode: 'gauges' }]));
  check('a Checks pane shows the sets', await until(() => /Rpm under 3400/.test(document.querySelector('#stack [data-pane="0"] [data-fchecks]')?.innerText ?? '')), await text('#stack [data-pane="0"]'));
  await p.hover('#stack [data-pane="1"] .phead');
  await p.click('#stack [data-pane="1"] [data-pmenu]');
  await p.click('.panemenu [data-pm="checktile"]');
  await p.click('.panemenu [data-ckadd="Numbers/Peak rpm"]');
  check('a check tile shows its verdict', await until(() => document.querySelector('#stack [data-cktile="Numbers/Peak rpm"]')?.getAttribute('data-verdict')) === expected.flight.Numbers.result.outcomes[0].verdict, await text('#stack [data-pane="1"]'));
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [1] }]));

  // ---------- a set of your own ----------
  await rail('checks');
  await p.click('#checksBody [data-cnew]');
  await p.fill('#recDlg [data-sname]', 'Mine');
  await p.click('#recDlg [data-kadd]');
  check('the editor has no Light export field (a tab makes no exports)', !(await p.$('#recDlg [data-sdetail]')));
  const r0 = '#recDlg .ckrow[data-k="0"]';
  await p.fill(`${r0} [data-kf="name"]`, 'Rpm low');
  await p.click(`${r0} [data-xm="expect"]`);
  await p.fill(`${r0} [data-xt="expect"]`, 'rpm < 3000');
  check('a row previews on the open file as it is typed', await until((s) => /^On flight\.csv: fails · /.test(document.querySelector(`${s} [data-kp]`)?.textContent ?? ''), r0), await text(`${r0} [data-kp]`));
  await p.fill(`${r0} [data-xt="expect"]`, 'rpm < ');
  check('and says what is wrong with a mistake', await until((s) => { const t = document.querySelector(`${s} [data-kp]`)?.textContent ?? ''; return /^On flight\.csv: (?!fails|passes)./.test(t); }, r0), await text(`${r0} [data-kp]`));
  await p.fill(`${r0} [data-xt="expect"]`, 'rpm < 3000');
  await p.click('#recDlg [data-ssave]');
  check('saved, it runs on this file', await until(() => window.__tlmApp.checkRuns()['local://agree/flight.csv']?.Mine?.outcomes[0].verdict === 'fail'), await p.evaluate(() => window.__tlmApp.checkRuns()['local://agree/flight.csv']?.Mine));
  check('and is kept in this browser', await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.checkSets')).map((s) => s.name).join()) === 'Mine');

  // Mark when… on a channel
  await rail('explorer');
  await p.click('#explorer .row.chan[data-ch="1"] .nm', { button: 'right' });
  await p.click('.chanmenu [data-cm="mark"]');
  check('Mark when… adds a rule to Event rules', await until(() => document.querySelector('#recDlg [data-sname]')?.value === 'Event rules'));
  const events0 = await p.evaluate(() => window.__tlmApp.eventList().length);
  await p.click('#recDlg [data-ssave]');
  check('saved, it marks its events', await until((n) => window.__tlmApp.eventList().length > n, events0), events0);
  await p.click('#explorer .row.chan[data-ch="1"] .nm', { button: 'right' });
  await p.click('.chanmenu [data-cm="check"]');
  check('Add check… opens a set for the channel', await until(() => /checks$/.test(document.querySelector('#recDlg [data-sname]')?.value ?? '')));
  await p.click('#recDlg [data-x]');

  // ---------- out as a file, and back ----------
  const setMenu = async (cm) => {
    await rail('checks');
    await p.click('#checksPanel [data-cmore]');
    if (cm) await p.click(`[role="menu"] [data-cm="${cm}"]`);
  };
  await setMenu('export');
  const [dl] = await Promise.all([p.waitForEvent('download'), p.click('[role="menu"] [data-ckout="Mine"]')]);
  const toml = readFileSync(await dl.path(), 'utf8');
  check('Export a set saves the file a folder holds', dl.suggestedFilename() === 'mine.toml' && /name = "Mine"/.test(toml) && /expect = "rpm < 3000"/.test(toml), [dl.suggestedFilename(), toml]);
  const give = async (list) => {
    const [fc] = await Promise.all([p.waitForEvent('filechooser'), setMenu('import')]);
    await fc.setFiles(list.map(([name, t]) => ({ name, mimeType: 'application/toml', buffer: Buffer.from(t) })));
  };
  await give([['mine.toml', toml.replace('3000', '9000')], ['other.toml', toml.replace('"Mine"', '"Another"')]]);
  check('Import sets… takes several, replacing yours once you say so', await until(() => { const l = JSON.parse(localStorage.getItem('tlmbench.checkSets')); return l.some((s) => s.name === 'Another') && l.find((s) => s.name === 'Mine')?.check[0].expect === 'rpm < 9000'; }), await p.evaluate(() => localStorage.getItem('tlmbench.checkSets')));
  check('the replaced set still runs here, and now passes', await until(() => window.__tlmApp.checkRuns()['local://agree/flight.csv']?.Mine?.outcomes[0].verdict === 'pass'));
  await give([['later.toml', 'schema = 9\nname = "Later"\n']]);
  check('a file that is no set of this version says so', await until(() => /Couldn't import later\.toml: /.test(document.querySelector('#wsNote')?.textContent ?? '')), await text('#wsNote'));

  // the folder's set edited is yours, by the same name; deleted, the folder's is back, and that one stays
  const editSet = async (name) => {
    await rail('checks');
    await p.$eval(`#checksBody [data-cedit="${name}"]`, (e) => e.click());
    await until((n) => document.querySelector('#recDlg [data-sname]')?.value === n, name);
  };
  await editSet('Numbers');
  await p.fill('#recDlg .ckrow[data-k="0"] [data-kf="name"]', 'Peak rpm, mine');
  await p.click('#recDlg [data-ssave]');
  check("the folder's set edited is kept as yours", await until(() => /Peak rpm, mine/.test(document.querySelector('#checksBody')?.innerText ?? '')), await text('#checksBody'));
  for (const [what, want] of [['deleting yours brings the folder’s back', () => !/Peak rpm, mine/.test(document.querySelector('#checksBody')?.innerText ?? '') && !!document.querySelector('#checksBody [data-cset="Numbers"]')], ["the folder's own can't be deleted, and it says why", () => /the folder's own set/.test(document.querySelector('#wsNote')?.textContent ?? '')]]) {
    await editSet('Numbers');
    await p.click('#recDlg [data-sdel]');
    check(what, await until(want), await text('#wsNote'));
  }

  // ---------- the folder's report ----------
  if (files['bench.demo']) await p.evaluate(() => window.__tlmSettings.set('trustedPluginFolders', ['local-folder://agree/.tlmbench/plugins']));
  await rail('explorer');
  await p.click('#exFolder');
  await p.click('.exmenu [data-ex="refresh"]');
  await rail('checks');
  await p.click('#checksBody [data-cfolder]');
  await until(() => !!document.querySelector('#reportTab'));
  await p.click('#reportTab [data-ffold-set]');
  for (const s of ['Bench only', 'Numbers', 'Rules', 'Samples']) if ((await p.getAttribute(`.setpickmenu [data-fset="${s}"]`, 'aria-checked')) !== 'true') await p.click(`.setpickmenu [data-fset="${s}"]`);
  await p.keyboard.press('Escape');
  await p.click('#reportTab [data-frun]');
  check('Run checks every recording in the folder', await until(() => document.querySelector('#reportTab [data-frun]')?.textContent === 'Run again', null, 120000), await text('#reportTab .frow'));
  const kept = await p.evaluate((l) => Object.fromEntries(l.map((s) => [s, window.__tlmApp.folderReport(s)])), ['Bench only', 'Numbers', 'Rules', 'Samples']);
  check('the settings hold none of it', await p.evaluate(() => !/folderReports":\{"/.test(localStorage.getItem('tlmbench.settings')) && !Object.keys(window.__tlmSettings.get('folderReports')).length));
  const wrong = [];
  for (const [name, file] of [['steps', 'steps.csv'], ['bench', 'bench.tlm'], ['flight', 'flight.csv']])
    for (const s of ['Bench only', 'Numbers', 'Rules', 'Samples']) {
      const got = kept[s]?.rows[`local://agree/${file}`];
      const want = expected[name][s]?.result.outcomes.map((o) => o.verdict).join();
      // a set for other files, or for any file with nothing that runs here, isn't for this file
      const counts = want && expected[name][s].result.outcomes.some((o) => !['cant', 'off'].includes(o.verdict));
      if (counts ? got?.res?.outcomes.map((o) => o.verdict).join() !== want : !got?.not) wrong.push([file, s, got]);
    }
  check("the report's verdicts are the app's, file by file", !wrong.length, wrong[0]);
  if (files['bench.demo']) check('a file a plugin reads is in it', !!kept.Numbers.rows['local://agree/bench.demo'] && !kept.Numbers.rows['local://agree/bench.demo'].error, kept.Numbers.rows['local://agree/bench.demo']);
  else console.log("  (skipped the folder's plugin: just plugin-template builds the template)");
  check('...with Results as CSV, and no Save report… (a PDF or HTML report needs the app)', (await p.locator('#reportTab [data-fcsv]').count()) === 1 && (await p.locator('#reportTab [data-freport]').count()) === 0);
  const [csv] = await Promise.all([p.waitForEvent('download'), p.click('#reportTab [data-fcsv]')]);
  const lines = readFileSync(await csv.path(), 'utf8').trim().split('\n');
  check('Results as CSV… is a download', csv.suggestedFilename() === 'check-results.csv' && lines[0] === 'file,set,group,check,kind,verdict,count,seconds' && lines.some((l) => /flight\.csv,Numbers,Motor,Peak rpm,check,/.test(l)), [csv.suggestedFilename(), lines.slice(0, 3)]);
  await p.click('#reportTab [data-ftab="report"]');
  check('pass rates and trends are there', await until(() => document.querySelectorAll('#reportTab .creport tbody tr').length > 10));
  check('the browser keeps nothing of the files a report only read', await p.evaluate(() => !/bench\.demo/.test(localStorage.getItem('tlmbench.local') ?? '')));
  check('nothing was written into the folder', await p.evaluate(async (want) => {
    const names = [];
    const walk = async (d, rel) => {
      for await (const [n, h] of d.entries()) if (h.kind === 'directory') await walk(h, `${rel}${n}/`);
      else names.push(rel + n);
    };
    await walk(await (await navigator.storage.getDirectory()).getDirectoryHandle('agree'), '');
    return names.sort().join() === want;
  }, Object.keys(files).sort().join()));

  // a browser with no room left for the page: the settings say so once, and still work
  await p.evaluate(() => {
    window.__put = Storage.prototype.setItem;
    Storage.prototype.setItem = () => {
      throw new DOMException('full', 'QuotaExceededError');
    };
    window.__tlmSettings.set('lineWidth', '2');
  });
  check('settings this browser can’t keep are said, not lost silently', await until(() => /didn’t keep your settings/.test(document.querySelector('#wsNote')?.textContent ?? '')), await text('#wsNote'));
  await p.evaluate(() => {
    Storage.prototype.setItem = window.__put;
    window.__tlmSettings.set('lineWidth', '0');
  });

  // ---------- after a reload ----------
  await p.reload({ waitUntil: 'domcontentloaded' });
  check('a reload brings back your sets, and they run on the files that are back', await until(() => window.__tlmApp?.checkRuns()['local://agree/flight.csv']?.Mine?.outcomes[0].verdict === 'pass' || JSON.parse(localStorage.getItem('tlmbench.checkSets') ?? '[]').some((s) => s.name === 'Mine') && !!document.querySelector('#wsTabs .wstab'), null, 30000));
  const front = () => p.evaluate(() => [document.querySelector('#wsTabs [aria-selected="true"]')?.innerText, document.querySelector('#reportTab .cgrid')?.innerText, document.querySelector('#wsNote')?.textContent]);
  check("the Report tab is back in front, with the folder's sets", await until(() => /Report · .*Bench only.*Numbers.*Rules.*Samples/s.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 60000), await front());
  check('and its last results, not run again', await until(() => window.__tlmApp.folderReport('Numbers') && document.querySelector('#reportTab [data-frun]')?.textContent === 'Run again' && /flight\.csv/.test(document.querySelector('#reportTab .cgrid')?.innerText ?? '')), await front());
  // Reset app… forgets them
  if (await p.$('#startPage.overlay')) await p.click('#startPage.overlay [aria-label="Close the start page"]');
  await rail('settings');
  await p.click('#setResetApp');
  check('Reset app… has Rules and checks', !!(await p.$('#resetDlg [data-reset="checks"]')));
  for (const k of ['settings', 'cache']) await p.click(`#resetDlg [data-reset="${k}"]`);
  await p.click('#resetGo');
  check('and forgets your sets', await until(() => !localStorage.getItem('tlmbench.checkSets')));
  check('no page errors', errs.length === 0, errs);
  await ctx.close();

  // ---------- a big file, while the page keeps drawing ----------
  {
    const ROWS = Number(process.env.BIG_ROWS ?? 1_500_000);
    const ctx2 = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const errs2 = [];
    const { p, until, rail } = await tab(ctx2, errs2);
    p.setDefaultTimeout(60000);
    const k = (name, expect, more = {}) => ({ name, kind: 'check', group: 'G', expect, severity: 'fail', grace: 0, settle: 0, enabled: true, ...more });
    const big = { schema: 1, name: 'Big', runs_on_any_file: false, info_groups: [], check: [k('a in range', 'a < 99'), k('b peak', 'max(b) < 5'), k('smooth', 'movavg(a, 2s) < 90'), k('b while c', 'b > -0.9', { when: 'c == 1', grace: 0.01 }), k('high', 'b > 0.99', { kind: 'rule', category: 'alarm' })] };
    await p.addInitScript((s) => localStorage.setItem('tlmbench.checkSets', JSON.stringify([s])), big);
    await p.goto(url, { waitUntil: 'domcontentloaded' });
    await until(() => window.__tlmApp?.dropReady());
    await p.evaluate((n) => {
      const parts = ['time,a,b,c\n'];
      let s = '';
      for (let i = 0; i < n; i++) {
        s += `${i / 1000},${i % 100},${Math.sin(i / 5000).toFixed(4)},${Math.floor(i / 1000) % 2}\n`;
        if (s.length > 1 << 20) (parts.push(s), (s = ''));
      }
      const dt = new DataTransfer();
      dt.items.add(new File([...parts, s], 'big.csv', { type: 'text/csv' }));
      window.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
    }, ROWS);
    await until(() => !!document.getElementById('impGo'), null, 60000);
    await p.click('#impGo');
    await until(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((t) => t.textContent === 'big.csv') && !window.__tlmApp.building(), null, 120000);
    await rail('checks');
    await p.waitForTimeout(1500);
    const cdp = await ctx2.newCDPSession(p);
    await cdp.send('Profiler.enable');
    await cdp.send('Profiler.setSamplingInterval', { interval: 500 });
    await cdp.send('Profiler.start');
    // from the click on Run here to the results, and the longest the page went without a frame
    const run = await p.evaluate(async () => {
      const t0 = performance.now();
      let last = t0;
      let longest = 0;
      let at = 0;
      let frames = 0;
      // what the long frames did, named when one is too long: the script's place in the build and its ms, then style and layout
      const slow = [];
      const note = (l) => l.getEntries().forEach((f) => slow.push([Math.round(f.startTime - t0), Math.round(f.duration), f.scripts.map((s) => `${s.invoker} ${s.sourceURL.split('/').pop()}:${s.sourceCharPosition} ${Math.round(s.duration)}`), Math.round(f.startTime + f.duration - f.styleAndLayoutStart)]));
      const seen = new PerformanceObserver(note);
      seen.observe({ type: 'long-animation-frame' });
      document.querySelector('#checksBody [data-cattach="Big"]').click();
      while (performance.now() - t0 < 120000) {
        const t = await new Promise((r) => requestAnimationFrame(() => r(performance.now())));
        if (t - last > longest) [longest, at] = [t - last, Math.round(last - t0)];
        last = t;
        frames++;
        const r = Object.values(window.__tlmApp.checkRuns())[0]?.Big;
        if (r) {
          await new Promise((r) => setTimeout(r, 300));
          return { ms: Math.round(t - t0), longest: Math.round(longest), at, frames, verdicts: r.outcomes.map((o) => o.verdict).join(), slow, passes: window.__tlmApp.checkPasses.slice(-3), ev: window.__tlmApp.eventList().length };
        }
      }
      return null;
    });
    {
      const { profile } = await cdp.send('Profiler.stop');
      const by = new Map(profile.nodes.map((n) => [n.id, n]));
      const up = new Map(profile.nodes.flatMap((n) => (n.children ?? []).map((c) => [c, n.id])));
      const name = (n) => `${n.callFrame.functionName || '?'}@${n.callFrame.url.split('/').pop()}:${n.callFrame.lineNumber}:${n.callFrame.columnNumber}`;
      const buckets = {};
      let t = 0;
      profile.samples.forEach((s, i) => {
        t += profile.timeDeltas[i];
        const b = Math.floor(t / 100000);
        const n = by.get(s);
        const stack = [];
        for (let x = s; x != null; x = up.get(x)) stack.push(by.get(x));
        ((buckets[b] ??= {})[name(n)] ??= [0, ''])[0]++;
        buckets[b][name(n)][1] = stack.slice(1, 7).map(name).join(' < ');
      });
      for (const [b, m] of Object.entries(buckets)) console.log(`  FAIL prof ${b}: ${Object.entries(m).sort((x, y) => y[1][0] - x[1][0]).slice(0, 5).map(([k, v]) => `${v[0]} ${k} [${v[1]}]`).join(' | ').slice(0, 1500)}`);
    }
    console.log(`  time  ${ROWS.toLocaleString('en-US')} rows, 5 rows of checks: ${run?.ms} ms from the click to the results, longest gap between frames ${run?.longest} ms (${run?.frames} frames)`);
    check('a big file is checked', run?.verdicts === 'fail,pass,pass,fail,mark', run);
    check('and the page kept drawing while it was', !!run && run.longest < 250, run);
    check('with no page error', errs2.length === 0, errs2);
    await ctx2.close();
  }
} catch (e) {
  // a step that never came (a click on something hidden): say which, as the rest didn't run
  check(`every step ran: stopped at line ${/t_browserchecks\.js:(\d+)/.exec(e.stack)?.[1]}`, false, e.message);
} finally {
  await browser.close();
  server.close();
}
console.log(`${bad ? 'FAIL' : 'PASS'} browserchecks: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
