// Limits: the channel editor's Limits tab sets warn and alarm limits by channel name (kept in settings); value tiles
// are green inside them, yellow past warn and red past alarm, show them as text, and open the Limits tab on a click;
// a channel has none until you or its folder give it some (none are guessed from its name, owner Dec 21).
import { run } from './lib.js';

run(
  'limits',
  async ({ p, check, until, settingsLS }) => {
    await p.click('#stack section.pane [data-vmenu]');
    await p.click('.menu [data-vm="values"]');
    check('a values pane', await until(() => !!document.querySelector('#stack [data-tiles] [data-tile]')));
    const tile = (ch) => `#stack [data-tile="${ch}"]`;
    const level = (ch) => p.$eval(tile(ch), (e) => e.dataset.level);
    const chans = await p.$$eval('#stack [data-tile]', (e) => e.map((x) => x.dataset.tile));
    check('without limits a tile has no colour', await until(() => document.querySelector('#stack [data-tile="0"]').dataset.level === ''), await level(chans[0]));
    // the hint shows only on the tile under the pointer in the selected pane (Windows test plan note 4)
    const hint = (ch) => p.$eval(`${tile(ch)} [data-limhint]`, (e) => getComputedStyle(e).visibility).catch(() => 'none');
    await p.mouse.move(5, 5);
    check('no hint on tiles not pointed at', (await hint(chans[0])) === 'hidden' && (await hint(chans[1])) === 'hidden', [await hint(chans[0]), await hint(chans[1])]);
    await p.hover(tile(chans[0]));
    check('pointing at a tile of the selected pane says how to set them', (await hint(chans[0])) === 'visible' && (await hint(chans[1])) === 'hidden' && /set limits/i.test(await p.$eval(tile(chans[0]), (e) => e.textContent)), [await hint(chans[0]), await hint(chans[1])]);

    await p.click(tile(chans[0]));
    check('a click on a tile opens the editor on Limits', await until(() => document.querySelector('#chEditor [data-tab="limits"]')?.getAttribute('aria-selected') === 'true'));
    await p.fill('#chEditor [data-lim="ah"]', '1000');
    await p.fill('#chEditor [data-lim="wh"]', '900');
    check('limits are kept by channel name', await until(() => true) && (await settingsLS()).limits?.accel_x?.ah === 1000, JSON.stringify((await settingsLS()).limits));
    check('inside its limits the tile is green', await until((c) => document.querySelector(`#stack [data-tile="${c}"]`).dataset.level === 'ok', chans[0]), await level(chans[0]));
    check('the tile lists its limits', /alarm ≥ 1000/.test(await p.$eval(tile(chans[0]), (e) => e.textContent)));

    await p.fill('#chEditor [data-lim="wh"]', '-1000');
    check('past warn it turns yellow', await until((c) => document.querySelector(`#stack [data-tile="${c}"]`).dataset.level === 'warn', chans[0]), await level(chans[0]));
    await p.fill('#chEditor [data-lim="ah"]', '-2000');
    check('past alarm it turns red', await until((c) => document.querySelector(`#stack [data-tile="${c}"]`).dataset.level === 'alarm', chans[0]), await level(chans[0]));

    await p.click('#chEditor [data-clear]');
    check('No limits empties them and stays empty', await until((c) => document.querySelector(`#stack [data-tile="${c}"]`).dataset.level === '', chans[0]) && JSON.stringify((await settingsLS()).limits?.accel_x) === '{}');

    // no limits are guessed from a channel's name (owner, Dec 21: battery_v's 6-cell guess painted 4-cell data red): roll
    // has none until it is given some
    const roll = await p.$$eval('#stack [data-tile]', (e) => e.find((x) => /roll/.test(x.textContent))?.dataset.tile);
    check('a channel starts with no limits, whatever its name', roll == null || (await until((c) => document.querySelector(`#stack [data-tile="${c}"]`).dataset.level === '', roll)), roll == null ? null : await level(roll));
    await p.evaluate(() => window.__tlmSettings.set('limits', { ...window.__tlmSettings.get('limits'), roll: { wl: -20, wh: 20, al: -35, ah: 35 } }));
    check('given some, its tile is inside them', roll == null || (await until((c) => document.querySelector(`#stack [data-tile="${c}"]`).dataset.level === 'ok', roll)), roll == null ? null : await level(roll));

    await p.click('#chEditor [data-done], #chEditor button:has-text("Done")').catch(() => p.keyboard.press('Escape'));
    const rollCh = await p.$$eval('#explorer .row.chan', (r) => r.find((x) => x.querySelector('.nm')?.textContent === 'roll')?.dataset.ch);
    await p.evaluate((r) => window.__tlmApp.setPanes([{ channels: [0, 1, ...(r == null ? [] : [+r])], mode: 'values' }, { channels: [2] }]), rollCh);
    await p.click('#stack section.pane[data-pane="1"] .phead');
    await p.hover(tile(0));
    check('not in a pane that isn\'t selected', (await hint(0)) === 'hidden', await hint(0));
    await p.click('#stack section.pane[data-pane="0"] .phead');
    await p.hover(tile(0));
    check('selected again, it shows', (await hint(0)) === 'visible', await hint(0));
    check('a limit\'s text stays on a tile not pointed at', await (async () => {
      await p.mouse.move(5, 5);
      return rollCh == null || (await p.$eval(`${tile(rollCh)} .tlim`, (e) => getComputedStyle(e).visibility === 'visible' && /alarm|warn/.test(e.textContent)).catch(() => false));
    })(), rollCh);
  },
  { files: { '/data/flight.tlm': {} }, launch: '/data/flight.tlm' },
);
