// Channel colours (the least-used palette colour, not one already in the pane) and moving a channel to a category.
import { run } from './lib.js';

run('colors', async ({ p, check, text, wait, until, settingsLS }) => {
  const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
  const col = (ch) => p.evaluate((ch) => document.querySelector(`#stack .chip[data-ch="${ch}"]`)?.getAttribute('style') ?? '', ch);
  check('a lone channel takes the first colour, not its number\'s', /--trace-1\)/.test(await col(2)), await col(2));
  await p.click('#explorer .row.chan[data-ch="0"] .box');
  await p.click('#explorer .row.chan[data-ch="1"] .box');
  check('the next ones take the least-used', /--trace-2\)/.test(await col(0)) && /--trace-3\)/.test(await col(1)), [await col(0), await col(1)]);
  check('the explorer swatch uses it too', (await p.$eval('#explorer .row.chan[data-ch="2"]', (e) => e.getAttribute('style'))).includes('--trace-1)'));

  // a category of your own
  await p.click('#explorer .row.chan[data-ch="4"]', { button: 'right' });
  await p.click('.menu [data-cat]');
  await p.fill('[data-cat-input]', 'ctl');
  await p.click('.dlg [data-apply]');
  check('Move to a category… makes it', (await p.$$eval('#explorer .row.cat .nm', (e) => e.map((x) => x.textContent))).includes('ctl') && Object.values((await settingsLS()).catOverride).join() === 'ctl', await p.$$eval('#explorer .row.cat .nm', (e) => e.map((x) => x.textContent)));
  await p.click('#explorer .row.chan[data-ch="4"]', { button: 'right' });
  await p.click('.menu [data-cat]');
  await p.click('.dlg [data-reset]');
  check('Use the default puts it back', !(await p.$$eval('#explorer .row.cat .nm', (e) => e.map((x) => x.textContent))).includes('ctl'));

  // several channels picked: Move to a category… in their menu moves them all, as one Undo step (owner, rc.4: it moved
  // only the first)
  await p.click('#explorer .row.chan[data-ch="3"] .nm');
  await p.click('#explorer .row.chan[data-ch="4"] .nm', { modifiers: ['ControlOrMeta'] });
  await p.click('#explorer .row.chan[data-ch="4"] .nm', { button: 'right' });
  check('the menu of several channels offers Move to a category…', await p.isVisible('.selmenu [data-sm="cat"]'));
  await p.click('.selmenu [data-sm="cat"]');
  check('...naming how many', /2 channels/.test(await text('.dlg .dsub')), await text('.dlg .dsub'));
  await p.fill('[data-cat-input]', 'grp');
  await p.click('.dlg [data-apply]');
  const ov = async () => Object.values((await settingsLS()).catOverride ?? {});
  await wait(100);
  check('...and moves every one of them', (await ov()).filter((v) => v === 'grp').length === 2, await ov());
  await p.keyboard.press('ControlOrMeta+z');
  await wait(100);
  check('one Undo puts both back', !(await ov()).includes('grp'), await ov());
}, { settings: { layouts: { '/data/flight.tlm': [{ channels: [2] }] } } });
