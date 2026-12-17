// Explorer's channels: the swatch checkbox (check in the selected pane, colour wherever it's plotted, "pane N" for
// other panes), multi-select (Ctrl/Cmd-click, Shift-click, Ctrl+A, Esc) and the selection bar (Add to pane N, Chart,
// Table, Remove), dragging channels onto a pane or onto empty space, the file right-click menu, Show only these (the header
// icon; with nothing open it says so, with Show all), and
// Undo on Close all files.
import { run } from './lib.js';

const DIR = '/data/flights';
const files = { [`${DIR}/flight.tlm`]: {}, [`${DIR}/hover.csv`]: { channels: ['volts', 'amps'], units: ['V', 'A'] } };

run('channels', async ({ p, check, text, visible, fake, paneCount, until, wait }) => {
  const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
  const ch = (n) => `#explorer .row.chan[data-ch="${n}"]`;
  await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
  await p.click('#exFolder');
  await p.dblclick(`#explorer .row.file[data-path$="flight.tlm"]`);
  check('flight.tlm opens with three panes', await until(() => document.querySelectorAll('#explorer .row.chan').length === 6) && (await paneCount()) === 3);

  // categories: channels grouped by the start of their names, with counts and hover actions
  check('channels are grouped by name prefix', (await p.$$eval('#explorer .row.cat .nm', (e) => e.map((x) => x.textContent))).join() === 'accel,motor,other');
  check('a category counts what is plotted', (await p.$$eval('#explorer .row.cat [data-count]', (e) => e.map((x) => x.textContent.trim()))).join() === '2 / 2,2 / 2,2 / 2', await p.$$eval('#explorer .row.cat [data-count]', (e) => e.map((x) => x.textContent)));
  await p.click('#explorer .row.cat[data-cat="motor"] .nm');
  check('clicking a category folds it, saved', (await p.$$('#explorer .row.chan')).length === 4 && (await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.settings')).exCatClosed)).join() === 'motor');
  await p.click('#explorer .row.cat[data-cat="motor"] .nm');
  await p.hover('#explorer .row.cat[data-cat="other"]');
  const np = await paneCount();
  const s0 = await app('sel');
  await p.click('#explorer .row.cat[data-cat="other"] [data-cat-act="chart"]');
  check('a category\'s chart icon opens the group in a new pane below the selected one', (await paneCount()) === np + 1 && (await app('sel')) === s0 + 1 && (await app('panes'))[s0 + 1].join() === '2,3', [await app('sel'), await app('panes')]);
  await p.hover(`#stack [data-pane="${s0 + 1}"] .phead`);
  await p.click(`#stack [data-pane="${s0 + 1}"] [data-pmenu]`);
  await p.locator('.panemenu .mi', { hasText: /^Close pane$/ }).click();
  check('back to three panes', (await paneCount()) === 3);

  // swatches
  check('a channel in the selected pane has a check', await p.isVisible(`${ch(0)} .box svg`));
  await p.click('#stack [data-pane="1"] .phead');
  check('one in another pane keeps its colour and says where', !(await p.isVisible(`${ch(0)} .box svg`)) && (await p.evaluate((s) => getComputedStyle(document.querySelector(s)).backgroundColor !== 'rgba(0, 0, 0, 0)', `${ch(0)} .box`)) && /pane 1/.test(await text(`${ch(0)} [data-where]`)), await text(ch(0)));

  // drag a channel onto a pane, and onto empty space for a new one
  await p.click('#explorer .row.chan[data-ch="4"] .nm');
  await p.dragAndDrop(`${ch(4)}`, '#stack [data-pane="0"] .plot');
  check('dropping a channel on a pane adds it there', (await app('panes'))[0].includes(4), await app('panes'));
  await p.click('#explorer .row.chan[data-ch="1"] .nm');
  const before = await paneCount();
  await p.dragAndDrop(`${ch(1)}`, '#stack', { targetPosition: { x: 400, y: await p.evaluate(() => document.getElementById('stack').getBoundingClientRect().height - 4) } });
  check('dropping on empty space makes a new pane', (await paneCount()) === before + 1, [before, await paneCount()]);

  // a selected channel gets the bar; Remove takes it out of the selected pane (the prototype's)
  await p.click(`${ch(0)} .nm`);
  check('one channel selected shows its actions', await visible('#selBar') && /accel_x/i.test(await text('#selBar')));
  await p.click('#selBar [data-sel="add"]');
  check('Add to pane N plots it in the selected pane', (await app('panes'))[await app('sel')].includes(0), await app('panes'));
  const at = await app('sel');
  const others = (await app('panes')).filter((c, i) => i !== at && c.includes(0)).length;
  await p.click('#selBar [data-sel="remove"]');
  check('Remove takes it out of the selected pane only', !(await app('panes'))[at].includes(0) && (await app('panes')).filter((c) => c.includes(0)).length === others, await app('panes'));

  // multi-select
  await p.click(`${ch(1)} .nm`);
  await p.click(`${ch(3)} .nm`, { modifiers: ['ControlOrMeta'] });
  check('Ctrl/Cmd-click adds', /2 selected/i.test(await text('#selBar')) && (await p.$$('#explorer .row.chan.sel')).length === 2, await text('#selBar'));
  await p.click(`${ch(5)} .nm`, { modifiers: ['Shift'] });
  check('Shift-click selects the range from the last click', /[345] selected/i.test(await text('#selBar')), await text('#selBar'));
  await p.keyboard.press('Escape');
  check('Esc clears the picked channels', !/selected/i.test(await text('#selBar').catch(() => '') ?? ''));
  // with nothing to start from, a Shift-click selects that row, and the next Shift-click's range starts there (owner, Windows, Dec 17)
  await p.click(`${ch(2)} .nm`, { modifiers: ['Shift'] });
  check('Shift-click with nothing selected selects that row', (await p.$$('#explorer .row.chan.sel')).length === 1 && (await p.$(`${ch(2)}.sel`)) !== null, await text('#selBar'));
  await p.click(`${ch(4)} .nm`, { modifiers: ['Shift'] });
  check('the next Shift-click picks the range from it', /\d selected/i.test(await text('#selBar')) && (await p.$(`${ch(2)}.sel`)) !== null && (await p.$(`${ch(4)}.sel`)) !== null, await text('#selBar'));
  await p.keyboard.press('Escape');
  // a channel's box plots it, and a Shift-click's range starts there too
  const plotted0 = (await app('panes'))[await app('sel')].includes(1);
  await p.click(`${ch(1)} .box`);
  await p.click(`${ch(3)} .nm`, { modifiers: ['Shift'] });
  check('Shift-click picks the range from the box last ticked', /\d selected/i.test(await text('#selBar')) && (await p.$(`${ch(1)}.sel`)) !== null && (await p.$(`${ch(3)}.sel`)) !== null, await text('#selBar'));
  await p.keyboard.press('Escape');
  await p.click(`${ch(1)} .box`);
  check('the box toggles back', (await app('panes'))[await app('sel')].includes(1) === plotted0, await app('panes'));
  // a filter that matches the file's name shows every channel: Shift-click ranges over the rows shown (owner, Windows, Dec 17)
  await p.fill('#explorer input[type="search"]', 'flight');
  await until(() => document.querySelectorAll('#explorer .row.chan').length === 6);
  await p.click(`${ch(1)} .nm`);
  await p.click(`${ch(3)} .nm`, { modifiers: ['Shift'] });
  check('Shift-click picks a range under a filter', /\d selected/i.test(await text('#selBar')) && (await p.$(`${ch(1)}.sel`)) !== null && (await p.$(`${ch(3)}.sel`)) !== null, await text('#selBar'));
  await p.keyboard.press('Escape');
  await p.fill('#explorer input[type="search"]', 'motor');
  await until(() => document.querySelectorAll('#explorer .row.chan').length === 2);
  const [m0, m1] = await p.$$eval('#explorer .row.chan', (r) => r.map((x) => x.dataset.ch));
  await p.click(`${ch(m0)} .nm`);
  await p.click(`${ch(m1)} .nm`, { modifiers: ['Shift'] });
  check('and under a filter on channel names', /2 selected/i.test(await text('#selBar')), await text('#selBar'));
  await p.keyboard.press('Escape');
  await p.fill('#explorer input[type="search"]', '');
  await p.focus(ch(2));
  await p.keyboard.press('ControlOrMeta+a');
  check('Ctrl+A picks every channel', /6 selected/i.test(await text('#selBar')), await text('#selBar'));
  const n0 = await paneCount();
  const s1 = await app('sel');
  await p.click('#selBar [data-sel="chart"]');
  check('Chart opens them in a new pane below the selected one', (await paneCount()) === n0 + 1 && (await app('sel')) === s1 + 1 && (await app('panes'))[s1 + 1].length === 6, [await app('sel'), await app('panes')]);
  await p.click('#selBar [data-sel="table"]');
  check('Table opens them in a new table pane', (await paneCount()) === n0 + 2 && (await p.$$('#stack [data-table]')).length >= 1);
  await p.keyboard.press('Escape');

  // a row's actions, as the prototype's (owner, rc.1 test plan 3.5): on the selected row while you point at it, over
  // its right end so the name stays whole; add, a new chart or table below the selected pane, and out of every pane
  {
    const shown = (sel) => p.$eval(sel, (e) => getComputedStyle(e).display !== 'none').catch(() => false);
    await p.click(`${ch(4)} .nm`);
    await p.mouse.move(0, 0);
    check('a selected channel row shows no actions until you point at it', !(await shown(`${ch(4)} [data-hov]`)));
    const w0 = await p.$eval(`${ch(4)} .nm`, (e) => e.getBoundingClientRect().width);
    await p.hover(`${ch(4)} .nm`);
    check('pointed at, the selected row shows add, chart and table', (await shown(`${ch(4)} [data-hov]`)) && !!(await p.$(`${ch(4)} [data-hadd]`)) && !!(await p.$(`${ch(4)} [data-hnew="chart"]`)) && !!(await p.$(`${ch(4)} [data-hnew="table"]`)));
    check('...over the row\'s end: the name keeps its width', (await p.$eval(`${ch(4)} .nm`, (e) => e.getBoundingClientRect().width)) === w0);
    await p.hover(`${ch(5)} .nm`);
    check('a row that is not selected shows none under the pointer', !(await shown(`${ch(5)} [data-hov]`)));
    await p.hover(`${ch(4)} .nm`);
    const s2 = await app('sel');
    const n2 = await paneCount();
    await p.click(`${ch(4)} [data-hnew="chart"]`);
    check('its chart icon opens the channel in a new chart below the selected pane', (await paneCount()) === n2 + 1 && (await app('sel')) === s2 + 1 && (await app('panes'))[s2 + 1].join() === '4', [await app('sel'), await app('panes')]);
    await p.hover(`${ch(4)} .nm`);
    await p.click(`${ch(4)} [data-hnew="table"]`);
    check('its table icon, a table below that', (await paneCount()) === n2 + 2 && (await app('sel')) === s2 + 2 && (await app('panes'))[s2 + 2].join() === '4' && (await app('modes'))[s2 + 2] === 'table', [await app('sel'), await app('modes')]);
    await p.hover(`${ch(4)} .nm`);
    check('a plotted channel also offers Remove from every pane', !!(await p.$(`${ch(4)} [data-rmall]`)));
    await p.click(`${ch(4)} [data-rmall]`);
    check('...which takes it out of every pane', await until(() => !window.__tlmApp.panes().some((c) => c.includes(4))), await app('panes'));
    // the open file's row: every channel the filter shows
    await p.click(`#explorer .row.file[data-path$="flight.tlm"] .nm`);
    await p.hover(`#explorer .row.file[data-path$="flight.tlm"] .nm`);
    const s3 = await app('sel');
    await p.click(`#explorer .row.file[data-path$="flight.tlm"] [data-hnew="chart"]`);
    check('the open file\'s chart icon opens all its channels in a new chart below the selected pane', (await app('sel')) === s3 + 1 && (await app('panes'))[s3 + 1].length === 6, [await app('sel'), await app('panes')]);
  }

  // files: right-click, Show only these, Close all with Undo
  await p.click('#explorer .row.file[data-path$="hover.csv"]', { button: 'right' });
  const fm = (await p.$$eval('.filemenu .mi', (e) => e.map((x) => x.textContent))).join().replace(/Show in File Explorer|Open in file manager/, 'Show in Finder');
  check('a file has a right-click menu', fm === 'Open,Open with layout ▸,Open only this,Import settings…,Format descriptor…,Compare with flight.tlm,Add to this tab,Make primary,Alignment and channel prefix…,Open with its default app,Show in Finder,Close this file,Close all files', fm);
  await p.click('.filemenu [data-fm="open"]');
  check('Open opens it', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'hover.csv'));
  check('Show only these is an icon in the Explorer header, there with or without a file open (sheet A2)', await p.isVisible('.phd #onlyOpen'));
  await p.click('#onlyOpen');
  check('Show only these lists only the open files', (await p.$$('#explorer .row.file')).length === 2 && (await p.getAttribute('#onlyOpen', 'aria-pressed')) === 'true');
  await p.click('#explorer .row.file[data-path$="hover.csv"]', { button: 'right' });
  await p.click('.filemenu [data-fm="closeall"]');
  check('Close all files closes every tab and says so', await until(() => document.querySelectorAll('#wsTabs .wstab').length === 0) && /Closed 2 files/.test(await text('#wsNote')), await text('#wsNote'));
  check('with nothing open, Explorer says it shows only open files instead of an empty list', await until(() => /Showing only open files/.test(document.querySelector('#exOnlyNote')?.textContent ?? '')));
  await p.click('#exShowAll');
  check('Show all lists every file again', await until(() => document.querySelectorAll('#explorer .row.file').length === 2 && !document.querySelector('#exOnlyNote')) && (await p.getAttribute('#onlyOpen', 'aria-pressed')) === 'false');
  await p.click('#wsNote button:has-text("Undo")');
  check('Undo reopens them', await until(() => document.querySelectorAll('#wsTabs .wstab').length === 2), await text('#wsTabs'));
}, { files, launch: null });
