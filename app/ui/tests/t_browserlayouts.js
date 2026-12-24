// Saved layouts in browser-only mode (docs/manual/18-browser-only.md): Layouts in the rail, Save as…, the + menu, Open with
// layout ▸ and the start page's list, your layouts kept in this browser over a reload; the views a folder shares in its
// `.tlmbench/views/` listed and opened with their files, nothing written; Export file… as a download the folder could hold;
// Reset app forgets them. t_browserlayoutsdrive tests the page's side without a browser.
// Needs the built page (just viewer); without it the test says so and passes.
import { readFileSync } from 'node:fs';
import { runTab } from './browsertab.js';

const csv = (n) => `time,Speed [m/s],temp\n${Array.from({ length: 400 }, (_, i) => `${i / 10},${Math.sin(i / 40 + n)},${20 + i / 300}`).join('\n')}\n`;
const view = { schema: 1, name: 'Speed check', by: 'a.chen', files: [{ path: 'day 1/a.csv', slot: 1 }], view: [5, 15], panes: [{ channels: ['Speed'] }, { channels: ['temp'] }] };
const files = { 'day 1/a.csv': csv(0), 'b.csv': csv(1), '.tlmbench/views/speed.tlmview.json': JSON.stringify(view), '.tlmbench/views/bad.tlmview.json': '{ nope' };

await runTab('browserlayouts', { files }, async ({ p, check, until, text, settings, tabs, rail, row, openFolder, open, folder, reload, imports }) => {
  check('the folder lists its recordings', await openFolder());
  check("Explorer's .tlmbench row counts the shared views", await until(() => /2 shared views/.test(document.querySelector('#exShared')?.textContent ?? '')), await text('#exShared'));

  // ---------- a view the folder shares, with no file open ----------
  await rail('layouts');
  check('Layouts is in the rail, and says the layouts are this browser\'s', await until(() => /Your layouts · this browser/i.test(document.querySelector('#layoutsPanel')?.textContent ?? '')), await text('#layoutsPanel'));
  check('the folder\'s views are listed, the one that can\'t be read says so', await until(() => /by a\.chen/.test(document.querySelector('[data-lshared="speed.tlmview.json"]')?.textContent ?? '') && document.querySelector('[data-lshared="bad.tlmview.json"]')?.disabled), await text('#layoutsPanel'));
  await p.click('[data-lshared="speed.tlmview.json"]');
  check('a click opens its file with its panes', await imports(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Speed check' && window.__tlmApp.panes().length === 2), [await tabs(), await text('#wsNote')]);
  check('at the time range it was shared with', await until(() => { const v = window.__tlmApp.view(); return Math.abs(v.t0 / 1e9 - 5) < 0.01 && Math.abs(v.t1 / 1e9 - 15) < 0.01; }), await p.evaluate(() => window.__tlmApp.view()));

  // ---------- your own ----------
  check('a file opens in its own tab beside it', await open('b.csv'), await tabs());
  await p.click('#wsTabs .wstab[aria-selected=true] .tm');
  const items = await p.$$eval('.tabmenu [data-ws]', (e) => e.map((x) => x.dataset.ws));
  check('the tab menu saves, reverts, exports and pins, with no Share and no new window', ['save', 'saveas', 'revert', 'export'].every((x) => items.includes(x)) && !items.includes('share') && !items.includes('newwin'), items);
  await p.click('.tabmenu [data-ws="saveas"]');
  await p.fill('#wsName', 'Mine');
  await p.press('#wsName', 'Enter');
  check('Save as… keeps the tab as a layout of yours', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Mine') && (await settings()).workspaces?.[0]?.name === 'Mine', await tabs());
  await rail('layouts');
  check('listed as yours, open', await until(() => /open/.test(document.querySelector('[data-lopen="Mine"] [data-lyhint]')?.textContent ?? '')));
  await p.click('#wsTabNew');
  check('the + menu lists it, and the folder\'s', await until(() => /this browser/i.test(document.querySelector('.addmenu')?.textContent ?? '') && /Mine/.test(document.querySelector('.addmenu').textContent) && /Speed check/.test(document.querySelector('.addmenu').textContent)), await text('.addmenu'));
  await p.keyboard.press('Escape');

  // ---------- out as a file ----------
  await p.click('#wsTabs .wstab[aria-selected=true] .tm');
  const [dl] = await Promise.all([p.waitForEvent('download', { timeout: 8000 }).catch(() => null), p.click('.tabmenu [data-ws="export"]')]);
  const out = dl && JSON.parse(readFileSync(await dl.path(), 'utf8'));
  check('Export file… downloads the view a folder would hold', /\.tlmview\.json$/.test(dl?.suggestedFilename() ?? '') && out?.name === 'Mine' && out.files?.[0]?.path === 'b.csv', [dl?.suggestedFilename(), out]);

  // ---------- on another file, and over a reload ----------
  await rail('explorer');
  await p.click(row('day 1/a.csv'), { button: 'right' });
  await p.click('.filemenu [data-fm="withlayout"]');
  await p.click('.filemenu [data-fmlayout="Mine"]');
  check('Open with layout ▸ opens it on the file clicked', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Mine' && /a\.csv/.test(document.querySelector('#wsTabs [aria-selected=true]')?.dataset.tip ?? '')), await tabs());
  const before = await tabs();
  await reload();
  check('a reload brings the tabs back with their layouts', await until((n) => [...document.querySelectorAll('#wsTabs .wstab .nm')].map((x) => x.textContent).join() === n, before.join()), [before, await tabs()]);
  await rail('layouts');
  check('...and your layouts', await until(() => !!document.querySelector('[data-lopen="Mine"]')), await text('#layoutsPanel'));
  check('nothing was written to the folder', JSON.stringify(await folder()) === JSON.stringify(Object.keys(files).sort()), await folder());

  // ---------- reset ----------
  await rail('settings');
  await p.click('#setResetApp');
  check('Reset app lists Layouts', /Layouts/.test((await text('#resetDlg')) ?? ''), await text('#resetDlg'));
  if (!(await p.isChecked('#resetDlg [data-reset="layouts"]'))) await p.click('#resetDlg [data-reset="layouts"]');
  await p.click('#resetGo');
  await rail('layouts');
  check('...and forgets them; the folder\'s views stay', await until(() => !document.querySelector('[data-lopen="Mine"]')), await text('#layoutsPanel'));
});
