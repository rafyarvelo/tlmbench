// Explorer: several channels each in a pane of its own (Windows test plan note 2): "One pane each" in the right-click
// menu of a picked channel (not in the selection bar since Dec 1: the bar is the prototype's, t_exselbar); a chart pane per channel below the selected pane, in
// Explorer's order (not the order they were picked), the last selected, one step of Undo; refused while locked. A file
// row's menu has One pane each ▸ for all of the file's channels.
import { run } from './lib.js';

run(
  'exeach',
  async ({ p, check, until, text }) => {
    const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
    const row = (ch) => `#explorer .row.chan[data-ch="${ch}"]`;
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [1] }]));
    await until(() => document.querySelectorAll('#stack section.pane').length === 2);

    await p.click(`${row(4)} .nm`);

    // picked out of order: 4, then 2, then 3
    await p.click(`${row(2)} .nm`, { modifiers: ['ControlOrMeta'] });
    await p.click(`${row(3)} .nm`, { modifiers: ['ControlOrMeta'] });
    check('three picked: the bar has no One pane each', !!(await p.$('#selBar')) && !/One pane each/.test(await text('#selBar')), await text('#selBar'));
    await p.click(`${row(3)} .nm`, { button: 'right' });
    await p.click('.selmenu [data-sm="each"]');
    check('a chart pane each, below the selected pane, in Explorer\'s order', await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[0],[2],[3],[4],[1]]'), await app('panes'));
    check('as charts', (await app('modes')).join() === 'chart,chart,chart,chart,chart', await app('modes'));
    check('the last one selected', (await app('sel')) === 3, await app('sel'));
    check('a note says so, with Undo', /Added 3 panes, one per channel/.test(await text('#wsNote')), await text('#wsNote'));
    await p.click('#stack');
    await p.keyboard.press('ControlOrMeta+z');
    check('⌘Z takes all three back in one step', await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[0],[1]]'), await app('panes'));

    // the right-click menu of a picked channel
    await p.click(`${row(2)} .nm`);
    await p.click(`${row(4)} .nm`, { modifiers: ['Shift'] });
    await p.click(`${row(3)} .nm`, { button: 'right' });
    const items = await p.$$eval('.selmenu .mi', (e) => e.map((x) => x.textContent.trim()));
    check('right-click on a picked channel: a menu for all of them', items.some((x) => /^One pane each/.test(x)) && items.some((x) => /^Add to pane/.test(x)), items);
    check('…not the one channel\'s menu', !(await p.$('.chanmenu')));
    await p.click('.selmenu [data-sm="each"]');
    check('One pane each from the menu', await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[0],[2],[3],[4],[1]]'), await app('panes'));
    await p.click(`${row(0)} .nm`);
    await p.click(`${row(0)} .nm`, { button: 'right' });
    check('right-click on a channel alone still opens its own menu', await until(() => !!document.querySelector('.chanmenu')) && !(await p.$('.selmenu')));
    await p.keyboard.press('Escape');

    // in a row and in a grid (owner, Dec 3): side by side, at most four a row, wrapping evenly; a grid about √N across
    const arrange = async (sm, chs) => {
      await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }]));
      await p.click(`${row(chs[0])} .nm`);
      for (const c of chs.slice(1)) await p.click(`${row(c)} .nm`, { modifiers: ['ControlOrMeta'] });
      await p.click(`${row(chs.at(-1))} .nm`, { button: 'right' });
      await p.click(`.selmenu [data-sm="${sm}"]`);
      await until(() => window.__tlmApp.panes().length > 1);
      return app('rows');
    };
    check('in a row: three side by side', JSON.stringify(await arrange('eachrow', [1, 2, 3])) === '[[0],[1,2,3]]', await app('rows'));
    check('in a row: five wrap evenly, 3 + 2', JSON.stringify(await arrange('eachrow', [0, 1, 2, 3, 4])) === '[[0],[1,2,3],[4,5]]', await app('rows'));
    check('in a grid: four are 2 across', JSON.stringify(await arrange('eachgrid', [1, 2, 3, 4])) === '[[0],[1,2],[3,4]]', await app('rows'));
    check('the grid\'s note offers another width', /2 across/.test(await text('#wsNote')) && /3 across/.test(await p.$eval('#wsNote button.tbtn', (b) => b.textContent).catch(() => '')), await text('#wsNote'));
    await p.click('#wsNote button.tbtn');
    check('...which lays them out again, 3 across, and is remembered', await until(() => JSON.stringify(window.__tlmApp.rows()) === '[[0],[1,2,3],[4]]') && (await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').eachAcross)) === 3, await app('rows'));
    await p.keyboard.press('ControlOrMeta+z');

    // a file row's right-click: One pane each ▸ for all its channels, no picking first (owner, rc.7 14.10)
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }]));
    await p.click('#explorer .row.file[data-path="/data/flight.tlm"]', { button: 'right' });
    await p.click('.filemenu [data-fm="each"]');
    check('the file menu offers One pane each ▸ stacked, in a row, in a grid', (await p.$$eval('.filemenu .mi', (e) => e.map((x) => x.dataset.fm))).join() === 'each-back,each-stacked,each-row,each-grid', await p.$$eval('.filemenu .mi', (e) => e.map((x) => x.dataset.fm)));
    await p.click('.filemenu [data-fm="each-row"]');
    check("in a row: every channel of the file, in Explorer's order", await until(() => JSON.stringify(window.__tlmApp.rows()) === '[[0],[1,2,3],[4,5]]'), await app('rows'));
    check('...each its own channel', JSON.stringify(await app('panes')) === '[[0],[0],[1],[2],[3],[4]]', await app('panes'));
    await p.keyboard.press('ControlOrMeta+z');

    // locked: refused, as other pane edits are
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }]));
    await p.click(`${row(1)} .nm`);
    await p.click(`${row(2)} .nm`, { modifiers: ['Shift'] });
    await p.click('#b-lock');
    check('the layout locks', (await p.getAttribute('#b-lock', 'aria-pressed')) === 'true');
    await p.click(`${row(2)} .nm`, { button: 'right' });
    await p.click('.selmenu [data-sm="each"]');
    check('locked: nothing added, the note says it is locked', (await app('panes')).length === 1 && /locked/i.test(await text('#wsNote')), [await app('panes'), await text('#wsNote')]);
  },
  {
    files: { '/data/flight.tlm': { channels: ['motor_rpm', 'motor_rpm_target', 'batt_v', 'batt_a', 'pitch'] } },
    settings: { exCategories: false },
  },
);
