// Explorer's selection bar for channels and categories, as the prototype's (selActions; owner, Dec 1): Add to pane N
// (primary; New chart when there is no pane), New chart and New table (as the rows' icons), Remove (an icon since Dec 13: from pane N, only when some of them are in it), Derive…
// (only for one or two channels of one file), One pane each (two or more; in a grid, a row or stacked as Settings › Files
// picks: owner, testing rc.8), and a clear button; it fits one row in the default sidebar width. Remove from every pane,
// and every way of One pane each, stay in the right-click menu (t_exeach).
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
    check('two picked, one in pane 1: One pane each, Remove and Derive… show', (await acts()) === 'add,chart,table,each,remove,derive', await acts());
    check('Derive… is the ƒ of Explorer’s header, its tip saying what it makes (owner, Dec 14)', (await p.textContent('#selBar [data-sel="derive"]')) === 'ƒ' && (await p.getAttribute('#selBar [data-sel="derive"]', 'data-tip')) === 'Derive: a new channel computed from these two');
    check('Remove is an icon that says which pane', (await p.getAttribute('#selBar [data-sel="remove"]', 'data-tip')) === 'Remove from pane 1' && (await p.getAttribute('#selBar [data-sel="remove"]', 'aria-label')) === 'Remove from pane 1' && !!(await p.$('#selBar [data-sel="remove"] svg')));
    check('the bar fits one row in the default sidebar width', await p.$$eval('#selBar .tbtn', (b) => new Set(b.map((x) => Math.round(x.getBoundingClientRect().top))).size === 1));
    check('…and has a clear button on the caption row', await p.$eval('#selBar [data-selclear]', (x) => x.getBoundingClientRect().bottom <= document.querySelector('#selBar .tbtn').getBoundingClientRect().top));
    check('One pane each, in a grid to start with: its icon says so', (await p.getAttribute('#selBar [data-sel="each"]', 'data-tip')) === 'One pane each, in a grid' && /<rect x="13" y="13"/.test(await p.$eval('#selBar [data-sel="each"]', (b) => b.innerHTML)));
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [1, 2] }, { channels: [1] }]));
    await until(() => document.querySelectorAll('#stack section.pane').length === 2);
    await p.click('#selBar [data-sel="remove"]');
    check('Remove takes them out of the selected pane only', (await panes()) === '[[2],[1]]', await panes());
    check('…then the bar has no Remove', (await acts()) === 'add,chart,table,each,derive', await acts());
    await p.click('#selBar [data-sel="add"]');
    check('Add to pane 1 adds both', (await panes()) === '[[2,0,1],[1]]', await panes());
    check('…then Add is greyed (all in pane 1)', await p.$eval('#selBar [data-sel="add"]', (b) => b.disabled));

    // three: no Derive…; the right-click menu keeps every action
    await p.click(`${row(3)} .nm`, { modifiers: ['ControlOrMeta'] });
    check('three picked: no Derive…', (await acts()) === 'add,chart,table,each,remove', await acts());
    await p.click(`${row(3)} .nm`, { button: 'right' });
    const items = await p.$$eval('.selmenu .mi', (e) => e.map((x) => x.textContent.trim()));
    check('the right-click menu keeps One pane each, Remove from pane 1 and from every pane', ['One pane each', 'Remove from pane 1', 'Remove from every pane'].every((w) => items.some((x) => x.startsWith(w))), items);
    await p.keyboard.press('Escape');

    // One pane each: four in a grid (two rows of two at this width), and as Settings › Files picks
    const rows = () => p.$$eval('#stack .prow', (r) => r.map((x) => x.querySelectorAll(':scope > .pcol').length).join());
    await p.click(`${row(4)} .nm`, { modifiers: ['ControlOrMeta'] });
    await p.evaluate(() => window.__tlmApp.setPanes([]));
    await p.click('#selBar [data-sel="each"]');
    check('One pane each makes a chart for each, in a grid', await until(() => document.querySelectorAll('#stack section.pane').length === 4) && (await rows()) === '2,2', [await panes(), await rows()]);
    await p.click('[data-rail="settings"]');
    await p.click('[data-sv="all"]');
    check('Settings › Files has One pane each: In a grid, In a row, Stacked', (await p.$$eval('[data-set="eachArrange"] option', (o) => o.map((x) => x.textContent).join())) === 'In a grid,In a row,Stacked' && (await p.inputValue('[data-set="eachArrange"]')) === 'grid');
    await p.selectOption('[data-set="eachArrange"]', 'stacked');
    await p.click('[data-rail="explorer"]');
    await until(() => !!document.querySelector('#selBar [data-sel="each"]'));
    check('the button follows: stacked', (await p.getAttribute('#selBar [data-sel="each"]', 'data-tip')) === 'One pane each, stacked');
    await p.evaluate(() => window.__tlmApp.setPanes([]));
    await p.click('#selBar [data-sel="each"]');
    check('…and makes them one under another', await until(() => document.querySelectorAll('#stack section.pane').length === 4) && (await rows()) === '1,1,1,1', await rows());
    await p.click('[data-rail="settings"]');
    await p.selectOption('[data-set="eachArrange"]', 'row');
    await p.click('[data-rail="explorer"]');
    await until(() => document.querySelector('#selBar [data-sel="each"]')?.dataset.tip === 'One pane each, in a row');
    await p.evaluate(() => window.__tlmApp.setPanes([]));
    await p.click('#selBar [data-sel="each"]');
    check('in a row: side by side', await until(() => document.querySelectorAll('#stack section.pane').length === 4) && (await rows()) === '4', await rows());
    check('the choice is kept in settings', (await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').eachArrange)) === 'row');
    // one channel: nothing to make one each of
    await p.click(`${row(0)} .nm`);
    check('one channel picked: no One pane each', await until(() => document.querySelector('#selBar') && !document.querySelector('#selBar [data-sel="each"]')), await acts());

    await p.click('#selBar [data-selclear]');
    check('the clear button clears the selection', await until(() => !document.querySelector('#selBar') && !document.querySelector('#explorer .row.chan.sel')));
  },
  {
    files: { '/data/flight.tlm': { channels: ['motor_rpm', 'motor_rpm_target', 'batt_v', 'batt_a', 'pitch'] } },
    settings: { exCategories: false },
    viewport: { width: 1400, height: 900 },
  },
);
