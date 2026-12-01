// Explorer's selection bar for channels and categories, as the prototype's (selActions; owner, Dec 1): Add to pane N
// (primary; New chart when there is no pane), New chart and New table (as the rows' icons), Remove (from pane N, only when some of them are in it), Derive…
// (only for one or two channels of one file), and a clear button; it fits one row in the default sidebar width. One
// pane each and Remove from every pane stay in the right-click menu (t_exeach).
import { run } from './lib.js';

run(
  'exselbar',
  async ({ p, check, until, text }) => {
    const row = (ch) => `#explorer .row.chan[data-ch="${ch}"]`;
    const acts = () => p.$$eval('#selBar [data-sel]', (b) => b.map((x) => x.dataset.sel).join());
    const labels = () => p.$$eval('#selBar [data-sel]', (b) => b.map((x) => x.getAttribute('aria-label') ?? x.textContent.trim()).join('|'));
    const panes = () => p.evaluate(() => JSON.stringify(window.__tlmApp.panes()));

    // no pane: the primary is a new chart
    await p.evaluate(() => window.__tlmApp.setPanes([]));
    await p.click(`${row(0)} .nm`);
    await until(() => !!document.querySelector('#selBar'));
    check('no pane: New chart (primary), New table, Derive…', (await acts()) === 'chart,table,derive' && (await p.$eval('#selBar [data-sel="chart"]', (b) => b.classList.contains('primary'))), [await acts(), await labels()]);

    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [1] }]));
    await until(() => document.querySelectorAll('#stack section.pane').length === 1);
    check('a pane: Add to pane 1 (primary), New chart, New table, Derive…', (await labels()) === 'Add to pane 1|New chart|New table|Derive…' && (await p.$eval('#selBar [data-sel="add"]', (b) => b.classList.contains('primary'))), await labels());
    check('the chart and table icons say what they do', (await p.getAttribute('#selBar [data-sel="chart"]', 'data-tip')) === 'New chart' && (await p.getAttribute('#selBar [data-sel="table"]', 'data-tip')) === 'New table');

    // two, one of them in pane 1: Remove shows, and takes only that one out of pane 1
    await p.click(`${row(1)} .nm`, { modifiers: ['ControlOrMeta'] });
    check('two picked, one in pane 1: Remove shows, Derive… too', (await acts()) === 'add,chart,table,remove,derive', await acts());
    check('Remove says which pane', (await p.getAttribute('#selBar [data-sel="remove"]', 'data-tip')) === 'Remove from pane 1');
    check('the bar fits one row in the default sidebar width', await p.$$eval('#selBar .tbtn', (b) => new Set(b.map((x) => Math.round(x.getBoundingClientRect().top))).size === 1));
    check('…and has a clear button on the caption row', await p.$eval('#selBar [data-selclear]', (x) => x.getBoundingClientRect().bottom <= document.querySelector('#selBar .tbtn').getBoundingClientRect().top));
    check('no One pane each in the bar', !/One pane each/.test(await text('#selBar')));
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [1, 2] }, { channels: [1] }]));
    await until(() => document.querySelectorAll('#stack section.pane').length === 2);
    await p.click('#selBar [data-sel="remove"]');
    check('Remove takes them out of the selected pane only', (await panes()) === '[[2],[1]]', await panes());
    check('…then the bar has no Remove', (await acts()) === 'add,chart,table,derive', await acts());
    await p.click('#selBar [data-sel="add"]');
    check('Add to pane 1 adds both', (await panes()) === '[[2,0,1],[1]]', await panes());
    check('…then Add is greyed (all in pane 1)', await p.$eval('#selBar [data-sel="add"]', (b) => b.disabled));

    // three: no Derive…; the right-click menu keeps every action
    await p.click(`${row(3)} .nm`, { modifiers: ['ControlOrMeta'] });
    check('three picked: no Derive…', (await acts()) === 'add,chart,table,remove', await acts());
    await p.click(`${row(3)} .nm`, { button: 'right' });
    const items = await p.$$eval('.selmenu .mi', (e) => e.map((x) => x.textContent.trim()));
    check('the right-click menu keeps One pane each, Remove from pane 1 and from every pane', ['One pane each', 'Remove from pane 1', 'Remove from every pane'].every((w) => items.some((x) => x.startsWith(w))), items);
    await p.keyboard.press('Escape');

    await p.click('#selBar [data-selclear]');
    check('the clear button clears the selection', await until(() => !document.querySelector('#selBar') && !document.querySelector('#explorer .row.chan.sel')));
  },
  {
    files: { '/data/flight.tlm': { channels: ['motor_rpm', 'motor_rpm_target', 'batt_v', 'batt_a', 'pitch'] } },
    settings: { exCategories: false },
  },
);
