// The automatic colours are kept with the layout: a file's tab reopens with the colours its channels had (they are given
// as channels are added, so a restart gave others: 1.0.0's pass), a layout keeps the ones it was saved with, on any
// recording, and one saved without them (1.0.1's) still opens.
import { run } from './lib.js';

const A = '/data/flight.tlm';
const B = '/data/other.tlm';
const names = ['accel_x', 'accel_y', 'accel_z', 'roll', 'pitch', 'yaw'];

run('layoutcolors', async ({ p, check, until, fake, settingsLS }) => {
  /** The palette slots (1 to 8) of the channels in front, by name. */
  const slots = () => p.evaluate((names) => Object.fromEntries([...document.querySelectorAll('#stack .chip[data-ch]')].map((c) => [names[Number(c.dataset.ch)], Number(/--trace-(\d)/.exec(c.getAttribute('style'))?.[1])])), names);
  const is = async (want) => JSON.stringify(Object.entries(await slots()).sort()) === JSON.stringify(Object.entries(want).sort());
  const front = (name) => until((n) => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === n && document.querySelectorAll('#stack .chip[data-ch]').length > 0, name);
  const openLayout = async (name) => {
    await p.click('#wsTabNew');
    await p.click(`.menu [role="menuitem"]:has-text("${name}")`);
    return front(name);
  };

  // three channels in turn, and the first taken out: the two left keep the second and third colours
  await p.click('#explorer .row.chan[data-ch="0"] .box');
  await p.click('#explorer .row.chan[data-ch="1"] .box');
  await p.click('#explorer .row.chan[data-ch="2"] .box');
  const left = { accel_x: 2, accel_y: 3 };
  check('two channels are left with the second and third colours', await is(left), await slots());
  check('the file\'s panes are kept with them', JSON.stringify((await settingsLS()).layouts[A].flatMap((x) => Object.entries(x.colors ?? {}))) === JSON.stringify([['0', 2], ['1', 3]]), (await settingsLS()).layouts[A]);
  await p.reload();
  await front('flight.tlm');
  check('the file reopens with the same colours', await is(left), await slots());

  // a layout keeps them, and shows them on another recording
  await p.evaluate(() => window.__tlmApp.saveAs('Review'));
  await front('Review');
  const saved = (await settingsLS()).workspaces.find((w) => w.name === 'Review');
  check('a layout is saved with them, by channel name', JSON.stringify(Object.assign({}, ...saved.panes.map((x) => x.colors))) === JSON.stringify(left), saved.panes);
  const view = await p.evaluate(() => window.__tlmApp.sharedView('Review'));
  check('a shared one too', typeof view !== 'string' && JSON.stringify(Object.assign({}, ...view.panes.map((x) => x.colors))) === JSON.stringify(left), view);
  await fake((d) => (window.__tlmFake.pick = d), B);
  await p.click('#b-more');
  await p.click('.moremenu .mi:has-text("Open recording")');
  await front('other.tlm');
  const own = { yaw: 1, accel_x: 2 };
  check('another recording has colours of its own', await is(own), await slots());
  await openLayout('Review');
  check('the layout opens there in the colours it was saved with', await is(left), await slots());
  await p.click('#wsTabs .wstab:has-text("other.tlm") .nm');
  await front('other.tlm');
  check('and the recording\'s own tab keeps its colours', await is(own), await slots());

  // changed colours go back with Revert
  await openLayout('Review');
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [5] }]));
  await p.click('#wsTabs .wstab[aria-selected=true] .tm');
  await p.click('.tabmenu [data-ws="revert"]');
  check('Revert brings the layout\'s colours back', await until(() => document.querySelectorAll('#stack .chip[data-ch]').length === 2) && await is(left), await slots());

  // layouts from before 1.1.0, and a file someone edited
  await p.click('#wsTabs .wstab:has-text("other.tlm") .nm');
  await front('other.tlm');
  await openLayout('Old');
  check('a layout saved without colours opens, its channels in the file\'s', await is({ accel_x: 2, roll: 1 }), await slots());
  await p.click('#wsTabs .wstab:has-text("other.tlm") .nm');
  await front('other.tlm');
  await openLayout('Odd');
  const odd = await slots();
  check('a colour that isn\'t one of the eight is left out', odd.accel_x === 5 && odd.roll >= 1 && odd.roll <= 8 && odd.roll !== 5 && odd.yaw >= 1, odd);

  // another file in the tab, made its first: the channels' numbers change, and each keeps its colour, in the file's
  // layout tab in the background too
  await p.click('#wsTabs .wstab:has-text("other.tlm") .nm');
  await front('other.tlm');
  await p.evaluate((a) => window.__tlmApp.addToTab(a), A);
  await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
  const moved = () => p.evaluate(() => Object.fromEntries([...document.querySelectorAll('#stack .chip[data-ch]')].map((c) => [c.dataset.ch, Number(/--trace-(\d)/.exec(c.getAttribute('style'))?.[1])])));
  check('a file added to the tab leaves its colours as they are', JSON.stringify(await moved()) === JSON.stringify({ 0: 2, 5: 1 }), await moved());
  await p.click('#explorer .row.slot[data-slot="2"]', { button: 'right' });
  await p.click('.filemenu [data-fm="primary"]');
  await until(() => !!document.querySelector('#stack .chip[data-ch="6"]'));
  check('made the second file, its channels have new numbers and the same colours', JSON.stringify(await moved()) === JSON.stringify({ 6: 2, 11: 1 }), await moved());
  await (await p.$$('#wsTabs .wstab')).at(-1).click();
  await until(() => !!document.querySelector('#stack .chip[data-ch="9"]'));
  check('...in the layout\'s tab too', JSON.stringify(await moved()) === JSON.stringify({ 6: odd.accel_x, 9: odd.roll, 11: odd.yaw }), [await moved(), odd]);
}, {
  files: { [A]: { channels: names }, [B]: { channels: names } },
  launch: A,
  settings: {
    folder: '/data',
    layouts: { [A]: [{ channels: [2] }], [B]: [{ channels: [5, 0] }] },
    workspaces: [
      { schema: 1, name: 'Old', panes: [{ channels: ['accel_x', 'roll'] }] },
      { schema: 1, name: 'Odd', panes: [{ channels: ['accel_x', 'roll', 'yaw'], colors: { accel_x: 5, roll: 12, yaw: 'red', gone: 3 } }] },
    ],
  },
});
