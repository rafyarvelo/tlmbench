// The shell: the rail and the left sidebar, Settings (Basic/All, search, apply and save, reset, the cache), the top bar's
// mouse modes and ⋯ menu, Measure docking by hand and by itself, the status bar, and the note for errors.
import { readFileSync } from 'node:fs';
import { run } from './lib.js';

run('shell', async ({ p, check, text, visible, fake, plotAt, settingsLS, until, wait }) => {
  const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
  const rows = () => p.evaluate(() => [...document.querySelectorAll('#setPanel .row, #setPanel label.switch')].filter((r) => r.offsetParent).map((r) => r.querySelector('span').childNodes[0].textContent.trim()));
  const bg = () => p.evaluate(() => getComputedStyle(document.body).backgroundColor);

  // rail: Explorer is open; its icon (or Ctrl+B) hides and shows the sidebar
  check('Explorer open at first', (await visible('#chans')) && (await p.getAttribute('[data-rail="explorer"]', 'aria-pressed')) === 'true');
  check('the open file in Explorer', (await text('#explorer .row.file.open .nm')) === 'flight.tlm', await text('#explorer'));
  const w0 = await p.evaluate(() => document.getElementById('center').clientWidth);
  await p.click('[data-rail="explorer"]');
  check('Explorer icon hides the sidebar', !(await visible('#side')) && (await p.evaluate(() => document.getElementById('center').clientWidth)) > w0);
  await p.keyboard.press('ControlOrMeta+b');
  check('Ctrl+B brings it back', await visible('#chans'));

  // Settings in the sidebar: Basic, All, search
  await p.click('#b-settings');
  check('Settings replaces Explorer', (await visible('#setPanel')) && !(await visible('#chans')));
  const basic = await rows();
  check('Basic: the prototype\'s everyday settings', basic.length === 11 && ['Mouse mode', 'Theme', 'Group channels into categories', 'Tooltips', 'When a file opens', 'Files opened for the first time', 'Clicking a row', 'Left sidebar', 'Right sidebar', 'Quiet interface', 'Time format'].every((r) => basic.includes(r)), basic);
  // R3.4 audit: a long label doesn't squeeze its choice to "…" (it goes under the label instead)
  const narrow = await p.$$eval('#setPanel select[data-set]', (s) => s.filter((x) => x.offsetParent && x.getBoundingClientRect().width < 120).map((x) => x.dataset.set));
  check('every choice is wide enough to read', narrow.length === 0, narrow);
  await p.click('#setPanel [data-sv="all"]');
  check('All settings shows more', (await rows()).length === 35, await rows()); // 30, Run code widgets (D-gauge-03), Default line width and style (decision 4), Show units on axes (Dec 1), One pane each (rc.8 test)
  await p.click('#setPanel [data-sv="basic"]');
  await p.fill('#setPanel input[type=search]', 'wheel');
  check('search finds an All-only setting by its explanation', (await rows()).join() === 'Zoom speed,Scroll wheel zooms the charts', await rows());
  await p.fill('#setPanel input[type=search]', 'cursors');
  check('search finds choices too', (await rows()).join() === 'Mouse mode,Cursors still work while locked,Right sidebar,Time format,Open Measure when both cursors are placed', await rows());
  // 1.0.0 pass: "cache" said no setting matches though Settings has a Cache section; a search covers every section
  const shown = () => p.$$eval('#setPanel section:not([data-rows])', (s) => s.filter((x) => x.offsetParent).map((x) => x.querySelector('h3')?.textContent));
  await p.fill('#setPanel input[type=search]', 'cache');
  check('search finds the Cache section', !(await visible('.setnone')) && (await shown()).includes('Cache') && !(await shown()).includes('Event categories'), await shown());
  await p.fill('#setPanel input[type=search]', 'forget layouts');
  check('…and a button in another section', (await shown()).join() === 'Layout' && (await rows()).length === 0, await shown());
  await p.fill('#setPanel input[type=search]', 'xyzzy');
  check('no match message', await visible('.setnone'));
  check('…and no other section under it', (await shown()).length === 0, await shown());
  await p.fill('#setPanel input[type=search]', '');
  check('clearing restores Basic', (await rows()).length === basic.length);
  check('…and every section', (await shown()).includes('Cache') && (await shown()).includes('Layout'), await shown());
  await p.click('#setPanel .info >> nth=0');
  check('ⓘ shows the explanation', /dragging across a chart/.test(await text('#setPanel .hint')), await text('#setPanel .hint'));

  // changes apply and save
  const dark = await bg();
  await p.selectOption('#setPanel [data-set="theme"]', 'light');
  check('theme applies', (await bg()) !== dark && (await p.getAttribute('html', 'data-theme')) === 'light', await bg());
  check('theme saves', (await settingsLS()).theme === 'light');
  await p.selectOption('#setPanel [data-set="mode"]', 'pan');
  check('mouse mode from Settings', (await app('mode')) === 'pan' && (await p.getAttribute('#m-pan', 'aria-pressed')) === 'true');
  await p.click('#m-cursor');
  check('mouse mode from the top bar shows in Settings', (await p.inputValue('#setPanel [data-set="mode"]')) === 'cursor');
  await p.click('#setPanel [data-sv="all"]');
  await p.click('#setPanel label.switch:has([data-set="overviewTop"])');
  check('overview above the panes', await until(() => !!document.querySelector('#ovTop .overview')) && (await settingsLS()).overviewTop === true);

  // ⋯ menu: performance details, Esc closes
  await p.click('#b-more');
  check('⋯ lists the rest', /Open recording….*Overview above the panes.*Show performance details.*Settings…/s.test(await text('.moremenu')), await text('.moremenu'));
  check('a ticked setting shows its tick', (await p.getAttribute('.moremenu [role=menuitemcheckbox]:has-text("Overview above")', 'aria-checked')) === 'true');
  await p.click('.moremenu >> text=Show performance details');
  check('status bar with the last view', await until(() => /points · (M4|raw) · \d+ ms/.test(document.getElementById('status')?.textContent ?? '')), await text('#status'));
  check('...the core\'s memory and the chunk cache\'s share', await until(() => document.getElementById('stMem')?.textContent === 'Memory 412 MB · chunks 96 MB'), await text('#stMem'));
  check('...and its CPU load, about once a second', await until(() => /^Load (2[0-9]|30)%$/.test(document.getElementById('stLoad')?.textContent ?? ''), null, 4000), await text('#stLoad'));
  await p.click('#b-more');
  await p.keyboard.press('Escape');
  check('Esc closes ⋯', !(await visible('.moremenu')));

  // Reset app… with only Settings ticked (the old Reset to defaults, sheet R3): settings go, the file's panes and the sidebars stay
  await p.click('#addPane');
  check('Reset to defaults is gone, Reset app… does it', !(await p.$('#setReset')));
  // the build says which it is (owner, Nov 26: a page on a static host shows no version): the workspace's version
  const want = /^\[workspace\.package\][^[]*?^version\s*=\s*"([^"]+)"/m.exec(readFileSync(new URL('../../../Cargo.toml', import.meta.url), 'utf8'))[1];
  check('Settings says the version', (await text('[data-version]')) === `TelemetryBench ${want}`, [await text('[data-version]'), want]);
  await p.click('#setResetApp');
  for (const b of await p.$$('#resetDlg [data-reset]:not([data-reset="settings"])')) await b.uncheck();
  await p.click('#resetGo');
  await until(() => !document.querySelector('#resetDlg'));
  const s = await settingsLS();
  check('reset to defaults', s.theme === 'system' && s.mode === 'box' && !s.overviewTop && !s.showPerf && s.layouts['/data/flight.tlm'], s);
  check('reset applies', (await p.getAttribute('html', 'data-theme')) === null && !(await visible('#statusBar')));
  check('Settings stays open', await visible('#setPanel'));
  // the cache: where it is, how big against its cap, Clear cache keeping the open files'
  check('Settings shows the cache folder', /Caches\/tlmbench$/.test(await text('#cachePath')), await text('#cachePath'));
  check('...and its size against the cap', (await text('#cacheSize')) === '1.2 GB of 20.0 GB', await text('#cacheSize'));
  await p.click('#cacheOpen');
  check('Open folder asks the core to reveal the cache', await until(() => window.__tlmFake?.revealed === 1), null);
  await p.click('#cacheClear');
  check('Clear cache removes what is not in use', await until(() => document.getElementById('cacheSize')?.textContent === '64 MB of 20.0 GB') && (await text('#cacheNote')) === "Cleared 1.2 GB. Kept 1 open file's cache.", [await text('#cacheSize'), await text('#cacheNote')]);

  // Measure: by hand from the rail (a hint without cursors), by itself with both cursors
  await p.click('[data-rail="measure"]');
  check('Measure by hand shows how to place cursors', (await visible('#measure')) && /press C/.test(await text('#measure')), await text('#measure'));
  await p.click('[data-rail="measure"]');
  check('and closes again', !(await visible('#measure')));
  await p.keyboard.press('c');
  for (const fx of [0.2, 0.5]) {
    const pt = await plotAt(0, fx);
    await p.mouse.click(pt.x, pt.y);
  }
  check('both cursors open it', await until(() => !document.getElementById('measure').hidden));
  await p.click('[data-rail="measure"]');
  check('closed by hand, it stays closed', !(await visible('#measure')));
  const pt = await plotAt(0, 0.7);
  await p.mouse.move(pt.x, pt.y);
  await until(() => window.__tlmApp.hoverT() !== null);
  await p.keyboard.press('b');
  await wait(200);
  check('…while the cursors move', !(await visible('#measure')));
  await p.click('#b-clear');
  check('Clear removes the cursors and its button', (await app('cursors')).A === null && (await p.evaluate(() => document.getElementById('b-clear').disabled)));
  await p.click('#setPanel label.switch:has([data-set="measureAuto"])');
  await p.click('[data-rail="explorer"]');
  for (const fx of [0.2, 0.5]) {
    const q = await plotAt(0, fx);
    await p.mouse.click(q.x, q.y);
  }
  check('with the setting off, Measure waits to be opened', (await app('cursors')).B !== null && !(await visible('#measure')));

  // a file that can't be opened: a note, dismissed with ×
  await fake(() => window.__tlmFake.drop(['/data/missing.tlm']));
  check('a note says why', await until(() => /Couldn't open missing\.tlm/.test(document.getElementById('wsNote')?.textContent ?? '')), await text('#wsNote'));
  check('the file open stays open', (await text('#wsTabs [aria-selected=true] .nm')) === 'flight.tlm' && (await until(() => window.__tlmFake.open.size === 1)));
  await p.click('#wsNote button');
  check('× dismisses it', !(await visible('#wsNote')));

  // shared look: sizes and tokens from the prototype
  const css = await p.evaluate(() => {
    const g = (sel, prop) => getComputedStyle(document.querySelector(sel))[prop];
    return {
      side: g('#side', 'width'), measure: g('#measure', 'width'), btnFont: g('.tb', 'fontFamily') === g('body', 'fontFamily'),
      head: g('.phead', 'height'), plot: g('.plot', 'height'), plotFill: getComputedStyle(document.querySelector('.plot'), '::before').content,
      danger: getComputedStyle(document.documentElement).getPropertyValue('--danger').trim(),
    };
  });
  check('left sidebar is 300 px wide', css.side === '300px', css.side);
  check('buttons use the UI font', css.btnFont);
  check('pane header 32 px, plot a fixed height (125 px for 4 rows), no plot fill', css.head === '32px' && css.plot === '125px' && css.plotFill === 'none', css);
  check('the window does not scroll or bounce past its content', await p.evaluate(() => getComputedStyle(document.documentElement).overflow === 'hidden' && getComputedStyle(document.body).overscrollBehaviorY === 'none'));
  check('--danger is a token', css.danger !== '', css.danger);
  await p.keyboard.press('Tab');
  check('a focused control shows the accent ring', await p.evaluate(() => getComputedStyle(document.activeElement).outlineStyle === 'solid'));

  // the sidebar and settings come back after a reload
  await p.click('[data-rail="explorer"]');
  await p.reload();
  await wait(800);
  check('sidebar state comes back', !(await visible('#side')) && (await settingsLS()).measureAuto === false);
});
