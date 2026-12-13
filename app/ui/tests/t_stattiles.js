// Stat tiles (owner, Dec 12; D-ui-90): a Values or Gauges tile shows one statistic instead of the value. The tile's ⋯
// (or right-click) › Show: Value, Min, Max, Mean, Std, Count, Missing, At A, At B, A–B change; Over: Whole file, In view,
// A–B. The numbers are the Stats pane's (one query); a min or max says where and a click puts cursor A there; kept with
// the layout and in a saved layout's file (by channel name).
import { run } from './lib.js';

run('stattiles', async ({ p, check, until, text }) => {
  // a Values pane, and a Stats pane over the whole file to compare with
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1], mode: 'values' }, { channels: [0, 1], mode: 'stats' }]));
  await until(() => !!document.querySelector('#stack [data-tile="0"]') && !!document.querySelector('#stack [data-stats="1"] [data-strow="0"]'));
  await p.click('#stack [data-stats="1"] [data-over="file"]');
  await until(() => /^Whole file/.test(document.querySelector('#stack [data-stats="1"] [data-stfoot]')?.textContent ?? ''));
  const fileMin = await text('#stack [data-stats="1"] [data-strow="0"] [data-c="min"]');

  // the ⋯ shows on hover and opens Show and Over
  const tile = '#stack [data-tile="0"]';
  await p.hover(tile);
  check('the tile offers its ⋯ on hover', await p.isVisible(`${tile} [data-tmore]`));
  await p.click(`${tile} [data-tmore]`);
  check('the menu lists what a tile can show', (await p.$$eval('.tilemenu [data-tshow]', (e) => e.map((x) => x.textContent.trim()))).join('|') === 'Value|Min|Max|Mean|Std|Count|Missing|At A|At B|A–B change', await p.$$eval('.tilemenu [data-tshow]', (e) => e.map((x) => x.textContent.trim())));
  check('Over is greyed while it shows the value', await p.isDisabled('.tilemenu [data-tover="file"]'));
  await p.click('.tilemenu [data-tshow="min"]');
  check('Min over the view: the tile says so', await until(() => /Min · in view/.test(document.querySelector('#stack [data-tile="0"] [data-tstatword]')?.textContent ?? '')), await text(`${tile} .tname`));
  await p.click(tile, { button: 'right' });
  await p.click('.tilemenu [data-tover="file"]');
  check('over the whole file, it is the Stats pane\'s min', await until((m) => document.querySelector('#stack [data-tile="0"] .tval')?.textContent === m, fileMin), [await text(`${tile} .tval`), fileMin]);
  check('and says where it is', /^at .+/.test(await text(`${tile} [data-tat]`)), await text(`${tile} [data-tat]`));
  await p.click(`${tile} .tval`);
  check('a click puts cursor A there', await until(() => window.__tlmApp.cursors().A != null));

  // At A, and A–B change once B is placed
  await p.click(`#stack [data-tile="1"]`, { button: 'right' });
  await p.click('.tilemenu [data-tshow="delta"]');
  const A = BigInt((await p.evaluate(() => window.__tlmApp.cursors())).A);
  await p.evaluate((t) => window.__tlmApp.setCursor('B', t), String(A + 1_000_000_000n));
  check('A–B change reads a number once both cursors are there', await until(() => /\d/.test(document.querySelector('#stack [data-tile="1"] .tval')?.textContent ?? '')), await text('#stack [data-tile="1"] .tval'));

  // kept in a saved layout, by channel name
  await p.evaluate(() => window.__tlmApp.saveAs('Tiles'));
  const ws = await p.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').workspaces ?? {}).find((w) => w.name === 'Tiles'));
  const names = await p.evaluate(() => [0, 1].map((c) => document.querySelector(`#stack [data-tile="${c}"] .tname`).firstChild.textContent));
  check('a saved layout keeps each tile\'s statistic by channel name', ws?.panes?.[0]?.tileStat?.[names[0]]?.show === 'min' && ws.panes[0].tileStat[names[0]].over === 'file' && ws.panes[0].tileStat[names[1]]?.show === 'delta', ws?.panes?.[0]);
  // Value again: the tile is a plain value tile
  await p.click(tile, { button: 'right' });
  await p.click('.tilemenu [data-tshow="value"]');
  check('Value puts it back', await until(() => !document.querySelector('#stack [data-tile="0"] [data-tstatword]')));

  // a Gauges card shows a statistic too
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0], mode: 'gauges' }]));
  await until(() => !!document.querySelector('#stack [data-gch="0"] [data-gwt]'));
  await p.click('#stack [data-gch="0"] [data-gwt]');
  check('the card menu has Show and Over', await until(() => !!document.querySelector('[data-tshow="max"]') && !!document.querySelector('[data-tover="file"]')));
  await p.click('[data-tshow="max"]');
  check('the card says it shows the max, and where', await until(() => /Max · in view at .+/.test(document.querySelector('#stack [data-gch="0"] [data-gstat]')?.textContent ?? '')), await text('#stack [data-gch="0"] .gwh'));
});
