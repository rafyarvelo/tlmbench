// The top bar's all-panes switch: Charts, Tables or Both sets every pane's view at once (also in the ⋯ menu on a
// narrow bar); the pressed one shows when the panes share a view; a layout lock disables it.
import { run } from './lib.js';

run('allmodes', async ({ p, check, until, wait }) => {
  const modes = () => p.evaluate(() => window.__tlmApp.modes());
  await p.setViewportSize({ width: 1500, height: 900 });
  await wait(300);

  check('every pane is a chart to start with', (await modes()).every((m) => m === 'chart'), await modes());
  check('Charts shows as pressed', (await p.getAttribute('[data-allmode="chart"]', 'aria-pressed')) === 'true');
  await p.click('[data-allmode="table"]');
  check('Tables makes every pane a table', await until(() => window.__tlmApp.modes().every((m) => m === 'table')), await modes());
  check('and shows as pressed', (await p.getAttribute('[data-allmode="table"]', 'aria-pressed')) === 'true' && (await p.getAttribute('[data-allmode="chart"]', 'aria-pressed')) === 'false');
  await p.click('[data-allmode="both"]');
  check('Both makes every pane a chart with its table', await until(() => window.__tlmApp.modes().every((m) => m === 'both')), await modes());

  // one pane on its own: no button is pressed
  await p.hover('#stack [data-pane="0"] .phead');
  await p.click('#stack [data-pane="0"] [data-vmenu]');
  await p.click('.viewmenu [data-vm="chart"]');
  check('panes that differ press none', await until(() => ['chart', 'table', 'both'].every((m) => document.querySelector(`[data-allmode="${m}"]`).getAttribute('aria-pressed') === 'false')), await modes());
  await p.click('[data-allmode="chart"]');
  check('Charts puts them all back', await until(() => window.__tlmApp.modes().every((m) => m === 'chart')), await modes());

  check('no note when every pane changed', !/stay as they are/.test((await p.evaluate(() => document.querySelector('#wsNote')?.textContent)) ?? ''));

  // a Values pane keeps its view, and a note says so (Windows test plan note 7)
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [1], mode: 'values' }]));
  await until(() => document.querySelectorAll('#stack section.pane').length === 2);
  await p.click('[data-allmode="table"]');
  check('Tables leaves a Values pane as it is', await until(() => window.__tlmApp.modes().join() === 'table,values'), await modes());
  check('…and says so', await until(() => /Values panes stay as they are\./.test(document.querySelector('#wsNote')?.textContent ?? '')), await p.evaluate(() => document.querySelector('#wsNote')?.textContent));
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0], mode: 'values' }, { channels: [1], mode: 'xy' }, { channels: [2] }]));
  await until(() => document.querySelectorAll('#stack section.pane').length === 3);
  await p.click('[data-allmode="chart"]');
  check('two kinds left: the note names both', await until(() => /Values and XY panes stay as they are\./.test(document.querySelector('#wsNote')?.textContent ?? '')), await p.evaluate(() => document.querySelector('#wsNote')?.textContent));
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [1] }]));

  // a narrow bar has it in ⋯
  await p.setViewportSize({ width: 1000, height: 900 });
  await wait(300);
  check('a narrow bar hides the group', !(await p.isVisible('[data-allmode="table"]')));
  await p.click('#b-more');
  await p.click('.menu [data-allmode="table"]');
  check('⋯ has the same choices', await until(() => window.__tlmApp.modes().every((m) => m === 'table')), await modes());

  // the other views, under Every pane as ▸ in ⋯ (owner, Dec 15): every pane with channels takes it, whatever it showed;
  // XY isn't offered (it needs a pair) and a pane with no channels stays as it is
  await p.keyboard.press('Escape');
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [1], mode: 'xy' }, { channels: [] }, { channels: [2], mode: 'values' }]));
  await until(() => document.querySelectorAll('#stack section.pane').length === 4);
  await p.click('#b-more');
  check('⋯ has Every pane as ▸', await until(() => !!document.querySelector('.menu [data-more="views"]')));
  await p.click('.menu [data-more="views"]');
  const offered = await p.$$eval('.menu [data-allview]', (b) => b.map((x) => x.dataset.allview));
  check('...it lists the other views, not XY', offered.join() === 'cv,values,gauges,stats,spectrum,spectrogram,checks', offered);
  await p.click('.menu [data-allview="stats"]');
  check('Stats makes every pane with channels a Stats pane, an XY pane and a Values pane too', await until(() => window.__tlmApp.modes().join() === 'stats,stats,chart,stats'), await modes());
  await p.click('#b-more');
  await p.click('.menu [data-more="views"]');
  check('...and it shows as picked', (await p.getAttribute('.menu [data-allview="stats"]', 'aria-checked')) === 'true', await p.$$eval('.menu [data-allview]', (b) => b.map((x) => x.getAttribute('aria-checked'))));
  await p.click('.menu [data-more="views-back"]');
  check('‹ Back returns to the menu', await until(() => !!document.querySelector('.menu [data-allmode="chart"]') && !document.querySelector('.menu [data-allview]')));
  await p.click('.menu [data-allmode="chart"]');
  check('Charts afterwards turns them back into charts', await until(() => window.__tlmApp.modes().join() === 'chart,chart,chart,chart'), await modes());
  check('...and no note says Stats panes stay', !/Stats panes stay/.test((await p.evaluate(() => document.querySelector('#wsNote')?.textContent)) ?? ''));
});
