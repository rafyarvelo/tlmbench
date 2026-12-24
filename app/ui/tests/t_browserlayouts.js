// Saved layouts in browser-only mode (docs/manual/18-browser-only.md): Layouts in the rail, Save as…, the + menu, Open with
// layout ▸ and the start page's list, your layouts kept in this browser over a reload; the views a folder shares in its
// `.tlmbench/views/` listed and opened with their files, nothing written; Export file… as a download the folder could hold; a layout file
// somebody sent opened by button or drop, or refused with the reason (t_layoutfile has what it takes from one);
// Reset app forgets them. t_browserlayoutsdrive tests the page's side without a browser.
// Needs the built page (just viewer); without it the test says so and passes.
import { readFileSync } from 'node:fs';
import { runTab } from './browsertab.js';

const csv = (n) => `time,Speed [m/s],temp\n${Array.from({ length: 400 }, (_, i) => `${i / 10},${Math.sin(i / 40 + n)},${20 + i / 300}`).join('\n')}\n`;
const view = { schema: 1, name: 'Speed check', by: 'a.chen', files: [{ path: 'day 1/a.csv', slot: 1 }], view: [5, 15], panes: [{ channels: ['Speed'] }, { channels: ['temp'] }] };
const files = { 'day 1/a.csv': csv(0), 'b.csv': csv(1), '.tlmbench/views/speed.tlmview.json': JSON.stringify(view), '.tlmbench/views/bad.tlmview.json': '{ nope', '.tlmbench/views/any.tlmview.json': JSON.stringify({ schema: 1, name: 'Any file', panes: [{ channels: ['temp'] }] }) };

await runTab('browserlayouts', { files }, async ({ p, check, until, text, settings, tabs, rail, row, openFolder, open, folder, reload, imports }) => {
  /** Open file… in Layouts, with this file. */
  const choose = async (name, body) => {
    const [fc] = await Promise.all([p.waitForEvent('filechooser'), p.click('#lyFile')]);
    await fc.setFiles({ name, mimeType: 'application/json', buffer: Buffer.from(typeof body === 'string' ? body : JSON.stringify(body)) });
  };
  check('the folder lists its recordings', await openFolder());
  check("Explorer's .tlmbench row counts the shared views", await until(() => /3 shared views/.test(document.querySelector('#exShared')?.textContent ?? '')), await text('#exShared'));

  // ---------- a view the folder shares, with no file open ----------
  await rail('layouts');
  check('Layouts is in the rail, and says the layouts are this browser\'s', await until(() => /Your layouts · this browser/i.test(document.querySelector('#layoutsPanel')?.textContent ?? '')), await text('#layoutsPanel'));
  check('the folder\'s views are listed, the one that can\'t be read says so', await until(() => /by a\.chen/.test(document.querySelector('[data-lshared="speed.tlmview.json"]')?.textContent ?? '') && document.querySelector('[data-lshared="bad.tlmview.json"]')?.disabled), await text('#layoutsPanel'));
  await choose('ready.tlmview.json', { schema: 1, name: 'Ready', panes: [{ channels: ['temp'] }] });
  check('a layout file with no recording open joins yours, and the note says to open one', await until(() => /Added "Ready" to your layouts\. Open a recording to show it\./.test(document.querySelector('#wsNote')?.textContent ?? '') && !!document.querySelector('[data-lopen="Ready"]')), await text('#wsNote'));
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
  check('Save as… keeps the tab as a layout of yours', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Mine') && (await settings()).workspaces?.some((w) => w.name === 'Mine'), await tabs());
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
  await rail('layouts');
  await p.click('[data-lshared="any.tlmview.json"]');
  check('a view the folder shares for no file in particular opens on the one in front', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Any file' && /a\.csv/.test(document.querySelector('#wsTabs [aria-selected=true]')?.dataset.tip ?? '')), await tabs());
  const before = await tabs();
  await reload();
  check('a reload brings the tabs back with their layouts', await until((n) => [...document.querySelectorAll('#wsTabs .wstab .nm')].map((x) => x.textContent).join() === n, before.join()), [before, await tabs()]);
  await rail('layouts');
  check('...and your layouts', await until(() => !!document.querySelector('[data-lopen="Mine"]')), await text('#layoutsPanel'));
  check('nothing was written to the folder', JSON.stringify(await folder()) === JSON.stringify(Object.keys(files).sort()), await folder());

  // ---------- a layout file somebody sent ----------
  const front = (name, panes) => until(([n, k]) => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === n && window.__tlmApp.panes().length === k, [name, panes]);
  await choose('sent.tlmview.json', { schema: 1, name: 'Sent', files: [{ path: 'b.csv', slot: 1 }], view: [2, 4], panes: [{ channels: ['temp'] }, { channels: ['Speed'] }, { channels: ['Speed', 'temp'] }] });
  check('Open file… opens a layout with its own file from the folder', (await front('Sent', 3)) && /b\.csv/.test((await p.getAttribute('#wsTabs [aria-selected=true]', 'data-tip')) ?? ''), [await tabs(), await text('#wsNote')]);
  check('at its time range', await until(() => { const v = window.__tlmApp.view(); return Math.abs(v.t0 / 1e9 - 2) < 0.01 && Math.abs(v.t1 / 1e9 - 4) < 0.01; }), await p.evaluate(() => window.__tlmApp.view()));
  check('and it is one of yours now', await until(() => !!document.querySelector('[data-lopen="Sent"]')) && (await settings()).workspaces.some((w) => w.name === 'Sent'));
  const asked = [];
  p.on('dialog', (d) => asked.push(d.message()));
  await p.evaluate(() => document.querySelector('#stack [data-pane="0"] [data-pclose]').click());
  check('a pane closed marks its tab unsaved', await until(() => !!document.querySelector('#wsTabs [aria-selected=true] [data-dirty]')), await tabs());
  await choose('sent.tlmview.json', { schema: 1, name: 'Sent', panes: [{ channels: ['temp'], h: 'javascript:1', evil: '<img>' }] });
  check('the same name again replaces it once you say so, in the tab that shows it', await front('Sent', 1), await tabs());
  check('the question says the unsaved changes go too', asked.length === 1 && /^Replace your layout Sent\? .*haven’t saved/.test(asked[0]), asked);
  check('with only what a layout may hold', JSON.stringify((await settings()).workspaces.find((w) => w.name === 'Sent').panes) === '[{"channels":["temp"]}]', (await settings()).workspaces);
  for (const [name, body, why] of [['a.json', 'hello', /isn't a layout file/], ['b.json', { name: 'x' }, /isn't a layout/], ['c.json', { schema: 2, name: 'x', panes: [] }, /newer version/], ['d.json', { name: 'x', panes: [{ channels: ['a·4294967295'] }] }, /asks for 4294967295 files/]]) {
    await choose(name, body);
    check(`${name} doesn't open, and the note says why`, await until(([n, w]) => new RegExp(w).test(document.querySelector('#wsNote')?.textContent ?? '') && document.querySelector('#wsNote').textContent.includes(n), [name, why.source]), await text('#wsNote'));
  }
  check('nothing of them is kept', !(await settings()).workspaces.some((w) => w.name === 'x'));
  await p.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add(new File(['{ nope'], 'broken.tlmview.json'));
    dt.items.add(new File([JSON.stringify({ schema: 1, name: 'Dropped', files: [{ path: 'gone.csv', slot: 1 }], panes: [{ channels: ['temp'] }, { channels: ['temp'] }] })], 'dropped.tlmview.json'));
    window.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
  });
  check('one dropped on the page opens too, on the file in front when the folder lacks its own', await front('Dropped', 2), [await tabs(), await text('#wsNote')]);
  check('a bad one dropped with it is named, and does not stop it', await until(() => /broken\.tlmview\.json: it isn't a layout file/.test(document.querySelector('#wsNote')?.textContent ?? '')), await text('#wsNote'));

  // ---------- reset ----------
  await rail('settings');
  await p.click('#setResetApp');
  check('Reset app lists Layouts', /Layouts/.test((await text('#resetDlg')) ?? ''), await text('#resetDlg'));
  if (!(await p.isChecked('#resetDlg [data-reset="layouts"]'))) await p.click('#resetDlg [data-reset="layouts"]');
  await p.click('#resetGo');
  await rail('layouts');
  check('...and forgets them; the folder\'s views stay', await until(() => !document.querySelector('[data-lopen="Mine"]')), await text('#layoutsPanel'));
});
