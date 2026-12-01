// A chart's y axes show their channels' unit in the plot's top corners (owner, Dec 1: speed in m/s and speed_kmh in
// km/h on one pane fit an axis each and drew on top of each other, which read as a wrong fit). The left axis names
// its unit, a right axis its own; a channel with no unit leaves its axis unlabelled; a display unit (Display…) is the
// one shown; a label set in Axis and scale… wins, and clearing it brings the unit back. Settings › Show units on axes
// (on by default) turns the units off: then axes show only labels you set.
import { run } from './lib.js';

run(
  'axisunits',
  async ({ p, check, until }) => {
    const titles = (i) => p.evaluate((i) => { const a = window.__tlmApp.axes()[i]; return a ? [a.u0?.label ?? null, a.u1?.label ?? null] : null; }, i);
    const is = (i, want) => until(([i, want]) => { const a = window.__tlmApp.axes()[i]; return !!a && JSON.stringify([a.u0?.label ?? null, a.u1?.label ?? null]) === JSON.stringify(want); }, [i, want]);
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1] }, { channels: [0] }, { channels: [2] }]));

    check('speed and speed_kmh in one pane: m/s on the left axis, km/h on the right', await is(0, ['m/s', 'km/h']), await titles(0));
    check('one unit: the left axis names it, no right axis', await is(1, ['m/s', null]), await titles(1));
    check('a channel with no unit: no label', await is(2, [null, null]), await titles(2));

    // a display unit is the one shown
    await p.evaluate(() => window.__tlmSettings.set('chdisp', { speed_kmh: { unit: 'kph' } }));
    check('a display unit (Display…) is the one shown', await is(0, ['m/s', 'kph']), await titles(0));

    // a label of the pane's own wins; clearing it brings the unit back
    await p.hover('#stack [data-pane="1"] .phead');
    await p.click('#stack [data-pane="1"] [data-pmenu]');
    await p.locator('.panemenu .mi', { hasText: 'Axis and scale…' }).click();
    check('Axis and scale… offers the unit as the label', (await p.getAttribute('.axdlg [data-axis="u0"] [data-ax="label"]', 'placeholder')) === 'm/s');
    await p.fill('.axdlg [data-axis="u0"] [data-ax="label"]', 'Ground speed');
    await p.press('.axdlg [data-axis="u0"] [data-ax="label"]', 'Tab');
    check('a label set for the axis wins', await is(1, ['Ground speed', null]), await titles(1));
    await p.fill('.axdlg [data-axis="u0"] [data-ax="label"]', '');
    await p.press('.axdlg [data-axis="u0"] [data-ax="label"]', 'Tab');
    check('cleared, the unit is back', await is(1, ['m/s', null]), await titles(1));

    // Settings › Show units on axes (owner, Dec 1): on by default; off, axes show only labels you set
    await p.keyboard.press('Escape');
    check('Show units on axes is on by default', await p.evaluate(() => window.__tlmSettings.get('axisUnits') === true));
    await p.click('#b-settings');
    await p.click('#setPanel [data-sv="all"]');
    check('Settings has the switch, on, in Display', (await p.$eval('#setPanel [data-set="axisUnits"]', (i) => i.closest('label').textContent.trim().startsWith('Show units on axes') && i.closest('section').querySelector('h3').textContent === 'Display')) && (await p.isChecked('#setPanel [data-set="axisUnits"]')));
    await p.click('#setPanel label.switch:has([data-set="axisUnits"])');
    check('off: no unit on any axis', (await is(0, [null, null])) && (await is(1, [null, null])), [await titles(0), await titles(1)]);
    await p.hover('#stack [data-pane="1"] .phead');
    await p.click('#stack [data-pane="1"] [data-pmenu]');
    await p.locator('.panemenu .mi', { hasText: 'Axis and scale…' }).click();
    check('and Axis and scale… no longer offers the unit', (await p.getAttribute('.axdlg [data-axis="u0"] [data-ax="label"]', 'placeholder')) === 'none');
    await p.fill('.axdlg [data-axis="u0"] [data-ax="label"]', 'Ground speed');
    await p.press('.axdlg [data-axis="u0"] [data-ax="label"]', 'Tab');
    check('a label you set still shows', await is(1, ['Ground speed', null]), await titles(1));
    await p.reload();
    await until(() => !!window.__tlmApp && document.querySelectorAll('#stack section.pane').length > 0);
    check('the setting is saved', (await p.evaluate(() => window.__tlmSettings.get('axisUnits'))) === false);
    await p.evaluate(() => window.__tlmSettings.set('axisUnits', true));
    check('on again: the units are back', await is(0, ['m/s', 'kph']), await titles(0));
  },
  { files: { '/data/drive.tlm': { channels: ['speed', 'speed_kmh', 'mode'], units: ['m/s', 'km/h', ''] } } },
);
