// The check tile (owner, Dec 12; D-ui-91): a Gauges pane's ⋯ › Add check tile ▸ lists the checks that ran on the file
// (rules left out), or a check dragged from Rules & checks; a tile shows the check's name, verdict (its border in the verdict's colour), key number and
// violations, and a click goes to the first violation; × takes it out; kept in a saved layout; an HTML export gets a
// snapshot of each tile's result (owner: no checks run in the page).
import { run } from './lib.js';

const SET = {
  schema: 1,
  name: 'Flight acceptance',
  runs_on_any_file: true,
  info_groups: [],
  check: [
    { name: 'RPM below 7500', kind: 'check', group: 'Propulsion', expect: 'motor_rpm < 7500', severity: 'fail', grace: 0, settle: 0, enabled: true },
    { name: 'Battery above 21 V', kind: 'check', group: 'Power', expect: 'battery_v > 21', severity: 'fail', grace: 0, settle: 0, enabled: true },
    { name: 'Spread under 9000', kind: 'check', group: 'Power', expect: 'max(motor_rpm) - min(motor_rpm) < 9000', severity: 'warn', grace: 0, settle: 0, enabled: true },
    { name: 'Shock', kind: 'rule', group: 'Alarm', expect: 'abs(motor_rpm) > 1.6', category: 'alarm', severity: 'fail', grace: 0, settle: 0, enabled: true },
  ],
};

run(
  'checktile',
  async ({ p, check, text, until, fake }) => {
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0], mode: 'gauges' }]));
    await until(() => (window.__tlmApp.checkRuns?.() ?? []).length > 0 || !!document.querySelector('#stack [data-gch="0"]'));
    await p.click('#stack section.pane [data-pmenu]');
    check('a Gauges pane offers Add check tile', await until(() => !!document.querySelector('.panemenu [data-pm="checktile"]:not([disabled])')));
    await p.click('.panemenu [data-pm="checktile"]');
    const listed = await p.$$eval('.panemenu [data-ckadd]', (e) => e.map((x) => x.dataset.ckadd));
    check('it lists the checks that ran, not the rules', listed.join('|') === 'Flight acceptance/RPM below 7500|Flight acceptance/Battery above 21 V|Flight acceptance/Spread under 9000', listed);
    await p.click('.panemenu [data-ckadd="Flight acceptance/RPM below 7500"]');
    const tile = '#stack [data-cktile="Flight acceptance/RPM below 7500"]';
    check('the tile shows the check', await until((t) => !!document.querySelector(t), tile));
    check('its verdict, with the border in its colour', (await p.getAttribute(tile, 'data-verdict')) === 'fail' && (await text(`${tile} [data-ckword]`)) === 'Fail' && (await p.$eval(tile, (e) => getComputedStyle(e).borderTopColor)) === (await p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--danger').trim())).replace(/^#(..)(..)(..)$/, (_, r, g, b) => `rgb(${parseInt(r, 16)}, ${parseInt(g, 16)}, ${parseInt(b, 16)})`), [await p.getAttribute(tile, 'data-verdict'), await p.$eval(tile, (e) => getComputedStyle(e).borderTopColor)]);
    check('its violations and when the first was', /^2 violations · .+ · first at .+/.test(await text(`${tile} [data-ckcount]`)), await text(`${tile} [data-ckcount]`));
    const before = await p.evaluate(() => window.__tlmApp.view().t0);
    await p.click(`${tile} [data-ckword]`);
    check('a click goes to the first violation', await until((b) => window.__tlmApp.view().t0 !== b, before), before);

    // owner's 15.12/15.13 (Dec 14): a name the tile cuts short had no tooltip
    const tip = () => p.evaluate(() => { const t = document.querySelector('.tip'); return t && !t.hidden ? t.textContent : null; });
    await p.$eval(`${tile} .gwn`, (e) => (e.style.maxWidth = '40px'));
    await p.mouse.move(0, 0);
    await p.hover(`${tile} .gwn`);
    check("a name cut short shows in full in a tooltip", await until(() => document.querySelector('.tip:not([hidden])')?.textContent === 'RPM below 7500', null, 3000), await tip());
    await p.$eval(`${tile} .gwn`, (e) => (e.style.maxWidth = ''));
    await p.mouse.move(0, 0);
    await p.hover(`${tile} .gwn`);
    check("...and one that fits shows the tile's own tip", await until(() => /first violation/.test(document.querySelector('.tip:not([hidden])')?.textContent ?? ''), null, 3000), await tip());
    await p.mouse.move(0, 0);

    // a warn with a key number
    await p.click('#stack section.pane [data-pmenu]');
    await p.click('.panemenu [data-pm="checktile"]');
    await p.click('.panemenu [data-ckadd="Flight acceptance/Spread under 9000"]');
    const warn = '#stack [data-cktile="Flight acceptance/Spread under 9000"]';
    check('a tile gives the key number against its limit', await until((t) => document.querySelector(`${t} [data-ckkey]`)?.textContent === 'max 9500 · limit 9000', warn), await text(`${warn} [data-ckkey]`));

    // kept in a saved layout; the export takes a snapshot of each result
    await p.evaluate(() => window.__tlmApp.saveAs('Checks at a glance'));
    const ws = await p.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').workspaces ?? {}).find((w) => w.name === 'Checks at a glance'));
    check('a saved layout keeps the tiles, without results', ws?.panes?.[0]?.checkTiles?.length === 2 && !ws.panes[0].checkTiles[0].snap, ws?.panes?.[0]?.checkTiles);
    await fake(() => ((window.__tlmFake.pickFolder = '/out'), (window.__tlmFake.pick = '/out'), (window.__tlmFake.savePick = '/out/glance.html')));
    await p.click('#b-export');
    await p.click('.exportmenu [data-xm="html"]');
    await until(() => !!document.querySelector('#htmlDlg'));
    await p.click('#htmlGo');
    const sent = await until(() => (window.__tlmFake.htmlExports ?? []).length > 0) && (await fake(() => window.__tlmFake.htmlExports.at(-1).layout.panes[0].checkTiles));
    check('an HTML export carries a snapshot of each tile\'s result', sent?.[0]?.snap?.verdict === 'fail' && sent[0].snap.count === 2 && sent[0].snap.first?.length === 2 && sent[1]?.snap?.key === 'max 9500 · limit 9000', sent);

    // a check dragged from Rules & checks onto the pane becomes a tile
    await p.click('[data-rail="checks"]');
    await until(() => [...document.querySelectorAll('#checksBody .crow')].some((r) => /Battery above 21 V/.test(r.textContent)));
    await p.locator('#checksBody .crow', { hasText: 'Battery above 21 V' }).dragTo(p.locator('#stack section.pane').first());
    check('a check dragged onto the pane becomes a tile', await until(() => !!document.querySelector('#stack [data-cktile="Flight acceptance/Battery above 21 V"]')));

    // × takes a tile out
    await p.hover(tile);
    await p.click(`${tile} [data-ckmore]`);
    check('× takes the tile out', await until((t) => !document.querySelector(t), tile));

    // owner's 15.12 (Dec 14): a pane of check tiles and no channel said "Empty pane"
    check('a pane with a channel has no empty note', !(await p.$('#stack [data-empty-pane]')));
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [], mode: 'gauges', checkTiles: [{ set: 'Flight acceptance', check: 'Battery above 21 V' }] }]));
    check('a pane of check tiles only is not called empty; it says a channel adds a gauge', await until(() => !document.querySelector('#stack [data-empty-pane]') && /Drag a channel here to add its gauge/.test(document.querySelector('#stack [data-tiles-only]')?.textContent ?? '')) && !!(await p.$('#stack [data-cktile]')), await text('#stack section.pane'));
  },
  {
    files: { '/data/flight.tlm': { channels: ['motor_rpm', 'battery_v', 'flight_mode', 'accel_x', 'gps_sats'] } },
    settings: { layouts: { '/data/flight.tlm': [{ channels: [0, 1] }] } },
    setupArg: [SET],
    setup: (fake, [SET]) => {
      fake.checkSets = [SET];
      fake.checkOutcomes = {
        'RPM below 7500': { verdict: 'fail', runs: [[3, 4.5], [10, 11]], worst: 7995 },
        'Battery above 21 V': { verdict: 'pass' },
        'Spread under 9000': { verdict: 'warn', value: 9500, function: 'max', limit: 9000, runs: [] },
        Shock: { verdict: 'mark', runs: [[5, 5]] },
      };
    },
  },
);
