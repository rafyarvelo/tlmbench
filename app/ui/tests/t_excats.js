// Explorer categories as a selection (Windows test plan note 3, as the prototype's): a click on a category opens or
// folds it and selects it; the selection bar then acts on its channels (Add to pane N, Chart, Table, One pane each, Remove from pane
// N when some are in it; the prototype's, no Derive… for a category), and the right-click menu (with One pane each); a channel's click selects the channel instead; Esc clears it.
import { run } from './lib.js';

run(
  'excats',
  async ({ p, check, until, text }) => {
    const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
    const cat = (n) => `#explorer .row.cat[data-cat="${n}"]`;
    const panes = () => p.evaluate(() => JSON.stringify(window.__tlmApp.panes()));
    await until(() => !!document.querySelector('#explorer .row.cat[data-cat="motor"]'));
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [4] }]));
    await until(() => document.querySelectorAll('#stack section.pane').length === 1);

    const shut0 = await p.getAttribute(cat('motor'), 'aria-expanded');
    await p.click(cat('motor'), { position: { x: 60, y: 8 } });
    check('a click on a category folds or opens it', (await p.getAttribute(cat('motor'), 'aria-expanded')) !== shut0);
    check('…and selects it', (await p.getAttribute(cat('motor'), 'aria-selected')) === 'true');
    check('its channels are not marked one by one', !(await p.$('#explorer .row.chan[aria-selected="true"]')));
    check('the selection bar names it and its channels', /motor · 2 channels/i.test(await text('#selBar')), await text('#selBar'));
    const acts = () => p.$$eval('#selBar [data-sel]', (b) => b.map((x) => x.dataset.sel).join());
    check('…with Add to pane, Chart, Table and One pane each (none of them in pane 1: no Remove; no Derive… for a category)', (await acts()) === 'add,chart,table,each', await acts());
    check("the category's own row actions still show on hover", await (async () => {
      await p.hover(cat('motor'));
      return p.$eval(`${cat('motor')} > .hov`, (e) => getComputedStyle(e).display !== 'none');
    })());

    await p.click('#selBar [data-sel="add"]');
    check('Add to pane 1 adds the category', (await panes()) === '[[4,0,1]]', await panes());
    check('…then Add is greyed and Remove (from pane 1) shows', (await acts()) === 'add,chart,table,each,remove' && (await p.$eval('#selBar [data-sel="add"]', (b) => b.disabled)), await acts());
    await p.click('#selBar [data-sel="table"]');
    check('Table opens them in a new table', (await panes()) === '[[4,0,1],[0,1]]' && (await app('modes'))[1] === 'table', [await panes(), await app('modes')]);
    await p.click('#selBar [data-sel="chart"]');
    check('Chart opens them in a new chart', (await panes()) === '[[4,0,1],[0,1],[0,1]]' && (await app('modes'))[2] === 'chart', [await panes(), await app('modes')]);
    await p.click('#selBar [data-sel="remove"]');
    check('Remove takes them out of the selected pane (pane 3) only', (await panes()) === '[[4,0,1],[0,1],[]]', await panes());
    check('One pane each is in the bar for a category of two or more (owner, Dec 13)', !!(await p.$('#selBar [data-sel="each"]')));

    // right-click on a category: the same actions in a menu
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [4] }]));
    await p.click(cat('batt'), { button: 'right', position: { x: 60, y: 8 } });
    check('right-click selects the category', (await p.getAttribute(cat('batt'), 'aria-selected')) === 'true' && (await p.getAttribute(cat('motor'), 'aria-selected')) !== 'true');
    const items = await p.$$eval('.selmenu .mi', (e) => e.map((x) => x.textContent.trim()));
    check('…and offers its channels\' actions', items.some((x) => /^One pane each/.test(x)) && items.some((x) => /^Open in a new table/.test(x)), items);
    await p.click('.selmenu [data-sm="each"]');
    check('One pane each from the menu', await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[4],[2],[3]]'), await panes());

    // a channel's click selects the channel instead; Esc clears a category
    await p.click('#explorer .row.chan[data-ch="4"] .nm');
    check('a channel click leaves the category', (await p.getAttribute(cat('batt'), 'aria-selected')) !== 'true' && /pitch/i.test(await text('#selBar')), await text('#selBar'));
    await p.click(cat('batt'), { position: { x: 60, y: 8 } });
    await p.focus(cat('batt'));
    await p.keyboard.press('Escape');
    check('Esc clears it', (await p.getAttribute(cat('batt'), 'aria-selected')) !== 'true' && !(await p.$('#selBar')));
  },
  {
    files: { '/data/flight.tlm': { channels: ['motor_rpm', 'motor_rpm_target', 'batt_v', 'batt_a', 'pitch'] } },
  },
);
