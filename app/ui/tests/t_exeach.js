// Explorer: several channels each in a pane of its own (Windows test plan note 2): the selection bar's "One pane each"
// and the same in the right-click menu of a picked channel; a chart pane per channel below the selected pane, in
// Explorer's order (not the order they were picked), the last selected, one step of Undo; refused while locked.
import { run } from './lib.js';

run(
  'exeach',
  async ({ p, check, until, text }) => {
    const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
    const row = (ch) => `#explorer .row.chan[data-ch="${ch}"]`;
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [1] }]));
    await until(() => document.querySelectorAll('#stack section.pane').length === 2);

    // one channel: no "One pane each"
    await p.click(`${row(4)} .nm`);
    check('one channel selected: the bar has no One pane each', !!(await p.$('#selBar')) && !(await p.$('#selBar [data-sel="each"]')), await text('#selBar'));

    // picked out of order: 4, then 2, then 3
    await p.click(`${row(2)} .nm`, { modifiers: ['ControlOrMeta'] });
    await p.click(`${row(3)} .nm`, { modifiers: ['ControlOrMeta'] });
    check('three picked: the bar offers One pane each', /One pane each/.test(await text('#selBar')), await text('#selBar'));
    await p.click('#selBar [data-sel="each"]');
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

    // locked: refused, as other pane edits are
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }]));
    await p.click(`${row(1)} .nm`);
    await p.click(`${row(2)} .nm`, { modifiers: ['Shift'] });
    await p.click('#b-lock');
    check('the layout locks', (await p.getAttribute('#b-lock', 'aria-pressed')) === 'true');
    await p.click('#selBar [data-sel="each"]');
    check('locked: nothing added, the note says it is locked', (await app('panes')).length === 1 && /locked/i.test(await text('#wsNote')), [await app('panes'), await text('#wsNote')]);
  },
  {
    files: { '/data/flight.tlm': { channels: ['motor_rpm', 'motor_rpm_target', 'batt_v', 'batt_a', 'pitch'] } },
    settings: { exCategories: false },
  },
);
