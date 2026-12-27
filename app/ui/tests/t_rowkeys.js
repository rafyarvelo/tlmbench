// Explorer's rows, value tiles, gauges, check tiles and the rows of Rules & checks from the keyboard alone: Enter and
// Space do what a click on the row does, and on a button inside the row they press that button, not the row.
import { run } from './lib.js';

const DIR = '/data';
const A = '/data/runs/a.tlm';
const B = '/data/runs/b.tlm';
const C = '/data/runs/c.tlm';
const SET = {
  name: 'Limits', runs_on_any_file: true, info_groups: [], check: [
    { name: 'RPM below 7500', kind: 'check', group: 'Motor', expect: 'motor_rpm < 7500', severity: 'fail', grace: 0, settle: 0, enabled: true },
    { name: 'Battery above 21', kind: 'check', group: 'Power', expect: 'battery_v > 21', severity: 'fail', grace: 0, settle: 0, enabled: true },
  ],
};
const VIEW = { schema: 1, name: 'Bench review', by: 'a.chen', files: [{ path: 'runs/a.tlm', slot: 1 }], panes: [{ channels: ['battery_v'] }] };

run(
  'rowkeys',
  async ({ p, check, fake, until, text }) => {
    const app = (f, ...a) => p.evaluate(([f, a]) => window.__tlmApp[f](...a), [f, a]);
    const press = async (sel, key) => { await p.focus(sel); await p.keyboard.press(key); };
    const expanded = (sel) => p.getAttribute(sel, 'aria-expanded');
    const becomes = (sel, v) => until(([s, v]) => document.querySelector(s)?.getAttribute('aria-expanded') === v, [sel, v]);

    // ----- folders and shared layouts -----
    const dir = '#explorer .row.dir[data-path="/data/runs"]';
    await until((s) => !!document.querySelector(s), dir);
    const was = await expanded(dir);
    await press(dir, 'Space');
    check('Space opens or closes a folder', await becomes(dir, was === 'true' ? 'false' : 'true'), [was, await expanded(dir)]);
    await press(dir, 'Enter');
    check('...and so does Enter', await becomes(dir, was), await expanded(dir));
    if (was !== 'true') await press(dir, 'Enter');
    await until(() => !!document.querySelector('#exShared'));
    if ((await expanded('#exShared')) !== 'true') await press('#exShared', 'Enter');
    check('Enter opens the layouts shared in the folder', await until(() => !!document.querySelector('#explorer .row.file.shared')), await text('#explorer .tree'));
    await press('#explorer .row.file.shared', 'Enter');
    check('Enter on a shared layout opens it', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent.startsWith('Bench review')), await text('#wsTabs'));

    // ----- a file and its channels -----
    await p.evaluate((a) => window.__tlmApp.openPaths([a]), A);
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'a.tlm');
    const cat = '#explorer .row.cat[data-cat]';
    await until((s) => document.querySelectorAll(s).length > 1, cat);
    const first = `#explorer .row.cat[data-cat="${await p.getAttribute(cat, 'data-cat')}"]`;
    const open = await expanded(first);
    await press(first, 'Space');
    check('Space folds a group of channels', await becomes(first, open === 'true' ? 'false' : 'true'), await expanded(first));
    await press(first, 'Enter');
    check('...and Enter unfolds it', await becomes(first, open), await expanded(first));
    // the buttons on the group's row, reached with Tab
    const panes = (await app('panes')).length;
    await p.hover(first);
    await p.focus(`${first} [data-cat-act="chart"]`);
    await p.keyboard.press('Enter');
    check('Enter on the group\'s own button does what the button says', await until((n) => window.__tlmApp.panes().length === n + 1, panes), [panes, await app('panes')]);
    check('...and leaves the group as it was', (await expanded(first)) === open, await expanded(first));
    // a channel's row
    await app('setPanes', [{ channels: [0] }]);
    const ch = '#explorer .row.chan[data-ch="1"]';
    await until((s) => !!document.querySelector(s), ch);
    await press(ch, 'Space');
    check('Space on a channel plots it', await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[0,1]]'), await app('panes'));
    await press(`${ch} .box`, 'Space');
    check('...and on its checkbox takes it out, once', await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[0]]'), await app('panes'));

    // ----- several files in the tab -----
    await app('addToTab', B);
    const two = '#explorer .row.slot[data-slot="2"]';
    await until((s) => !!document.querySelector(s), two);
    await press(two, 'Enter');
    check('Enter on the second file opens its alignment', await until(() => !!document.querySelector('[data-align="2"]')));
    await press(two, 'Space');
    check('...and Space closes it', await until(() => !document.querySelector('[data-align="2"]')));
    await press(`${two} [data-makeprimary]`, 'Enter');
    check('Enter on its Make primary makes it the first file', await until(() => /^\s*1\s*b\s*primary/.test(document.querySelector('#explorer .row.slot[data-slot="1"]')?.textContent ?? '')), await text('#explorer .row.slot[data-slot="1"]'));
    check('...without opening the alignment', !(await p.$('[data-align]')));

    // ----- values, gauges, check tiles -----
    await app('setPanes', [{ channels: [0], mode: 'values' }, { channels: [0, 1], mode: 'gauges', checkTiles: [{ set: 'Limits', check: 'RPM below 7500' }, { set: 'Limits', check: 'Battery above 21' }] }]);
    const tile = '#stack [data-tile="0"]';
    await until((s) => !!document.querySelector(s), tile);
    for (const [what, sel, key] of [['a value tile', tile, 'Enter'], ['a gauge', '#stack [data-gch="1"]', 'Space']]) {
      await until((s) => !!document.querySelector(s), sel);
      await press(sel, key);
      check(`${key} on ${what} opens the channel's limits`, await until(() => !!document.querySelector('#chEditor')));
      await p.keyboard.press('Escape');
      await until(() => !document.querySelector('#chEditor'));
    }
    const viol = '#stack [data-cktile="Limits/RPM below 7500"]';
    await until((s) => document.querySelector(s)?.getAttribute('data-verdict') === 'fail', viol);
    const v0 = await app('view');
    await press(viol, 'Enter');
    check('Enter on a failed check\'s tile goes to its first violation', await until((t) => window.__tlmApp.view().t0 !== t, v0.t0), [v0, await app('view')]);
    // the view glides there: wait until it rests
    let v1 = await app('view');
    for (let last = null; last !== v1.t0; ) {
      last = v1.t0;
      await p.waitForTimeout(400);
      v1 = await app('view');
    }
    await press('#stack [data-cktile="Limits/Battery above 21"]', 'Enter');
    await p.waitForTimeout(500);
    check('...one that passed has nowhere to go', (await app('view')).t0 === v1.t0, [v1, await app('view')]);
    await press(`${viol} [data-ckmore]`, 'Enter');
    check('Enter on a tile\'s × takes it out', await until((s) => !document.querySelector(s), viol));

    // a gauge that shows a statistic: a press puts cursor A where the maximum is, as a click does
    await p.evaluate((c) => window.__tlmApp.openPaths([c]), C);
    // until it says where the maximum is: before that Enter opens the limits, as on any gauge (52057780817)
    await until(() => /Max · in view at .+/.test(document.querySelector('#stack [data-gch="0"] [data-gstat]')?.textContent ?? ''));
    await press('#stack [data-gch="0"]', 'Enter');
    check('Enter on a gauge showing the maximum puts cursor A there', await until(() => window.__tlmApp.cursors().A != null), await app('cursors'));
    check('...and opens no editor', !(await p.$('#chEditor')));
    await p.evaluate((a) => window.__tlmApp.openPaths([a]), A);

    // ----- the panel -----
    await p.click('[data-rail="checks"]').catch(() => {});
    await until(() => !!document.querySelector('#checksBody .crow'));
    const crow = '#checksBody .crow.v-fail';
    await press(crow, 'Enter');
    check('Enter on a check in the panel selects it', await until((s) => document.querySelector(s)?.getAttribute('aria-pressed') === 'true', crow), await p.getAttribute(crow, 'aria-pressed'));
  },
  {
    files: { [A]: { channels: ['motor_rpm', 'battery_v', 'accel_x', 'accel_y'] }, [B]: { channels: ['motor_rpm', 'battery_v', 'accel_x', 'accel_y'] }, [C]: { channels: ['motor_rpm'] } },
    launch: null,
    settings: { folder: DIR, exExpanded: [], layouts: { [A]: [{ channels: [0] }], [C]: [{ channels: [0], mode: 'gauges', tileStat: { 0: { show: 'max' } } }] }, exCategories: true },
    setupArg: [SET, VIEW, DIR],
    setup: (fake, [SET, VIEW, DIR]) => {
      fake.checkSets = [SET];
      fake.checkOutcomes = { 'RPM below 7500': { verdict: 'fail', runs: [[3, 4.5]], worst: 7995 }, 'Battery above 21': { verdict: 'pass' } };
      fake.views[DIR] = { 'bench.tlmview.json': VIEW };
    },
  },
);
