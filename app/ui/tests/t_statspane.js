// The Stats pane view (owner, Dec 12; D-ui-89): the pane's channels with Count, Min, Max, Mean, Std and Missing, exact
// from the core's stats query, over the view (by default), the whole file or A–B (greyed until both cursors), kept with
// the layout; a min or max says where and a click puts cursor A there; the footer says the span; Pane view menu offers it.
import { run } from './lib.js';

run('statspane', async ({ p, check, until, text, wait }) => {
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1], mode: 'stats' }]));
  const pane = '#stack [data-stats="0"]';
  check('the pane shows a row per channel', await until(() => document.querySelectorAll('#stack [data-stats="0"] [data-strow]').length === 2));
  check('with Count, Min, Max, Mean, Std and Missing', (await p.$$eval(`${pane} thead th[data-col]`, (e) => e.map((x) => x.textContent))).join() === 'Count,Min,Max,Mean,Std,Missing');
  const cell = (ch, c) => text(`${pane} [data-strow="${ch}"] [data-c="${c}"]`);
  check('numbers come from the core', await until(() => /^\d[\d,]*$/.test(document.querySelector('#stack [data-stats="0"] [data-strow="0"] [data-c="count"]')?.textContent.trim() ?? '')), await cell(0, 'count'));
  check('In view is the default', (await p.getAttribute(`${pane} [data-over="view"]`, 'aria-checked')) === 'true');
  check('the footer says the span', /^In view · /.test(await text(`${pane} [data-stfoot]`)), await text(`${pane} [data-stfoot]`));
  check('A–B is greyed with no cursors', await p.isDisabled(`${pane} [data-over="ab"]`));

  // the view narrows: fewer samples in view; the whole file has them all
  const v = await p.evaluate(() => window.__tlmApp.view());
  const mid = (BigInt(v.t0) + BigInt(v.t1)) / 2n;
  await p.evaluate(([a, b]) => window.__tlmApp.setView(a, b), [String(BigInt(v.t0)), String(mid)]);
  const num = async (ch, c) => Number((await cell(ch, c)).replace(/,/g, ''));
  await wait(400);
  const inView = await num(0, 'count');
  await p.click(`${pane} [data-over="file"]`);
  check('Whole file counts every sample', await until((n) => Number(document.querySelector('#stack [data-stats="0"] [data-strow="0"] [data-c="count"]').textContent.replace(/,/g, '')) > n, inView), [inView, await cell(0, 'count')]);
  check('and is kept with the layout', await until(() => window.__tlmApp.panes && JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').layouts && Object.values(JSON.parse(localStorage.getItem('tlmbench.settings')).layouts).some((l) => l.some((q) => q.over === 'file'))));

  // a saved layout carries the span, by the layout file's format (by channel name; HTML exports use the same)
  await p.evaluate(() => window.__tlmApp.saveAs('Stats over the file'));
  const ws = await p.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').workspaces ?? {}).find((w) => w.name === 'Stats over the file'));
  check('a saved layout keeps the view and its span', ws?.panes?.[0]?.view === 'stats' && ws.panes[0].over === 'file', ws?.panes);

  // where the max is: a tip, and a click puts A there
  const tip = await p.getAttribute(`${pane} [data-strow="0"] [data-at="max"]`, 'data-tip');
  check('the max says where it occurred', /^At .+ · click to put cursor A there$/.test(tip ?? ''), tip);
  await p.click(`${pane} [data-strow="0"] [data-at="max"]`);
  check('a click puts cursor A there', await until(() => window.__tlmApp.cursors().A != null));

  // A–B once both cursors are placed
  const A = BigInt((await p.evaluate(() => window.__tlmApp.cursors())).A);
  await p.evaluate((t) => window.__tlmApp.setCursor('B', t), String(A + 2_000_000_000n));
  check('A–B is offered once both cursors are there', await until(() => !document.querySelector('#stack [data-stats="0"] [data-over="ab"]').disabled));
  await p.click(`${pane} [data-over="ab"]`);
  check('and counts what is between them', await until(() => /^A–B · /.test(document.querySelector('#stack [data-stats="0"] [data-stfoot]')?.textContent ?? '') && Number(document.querySelector('#stack [data-stats="0"] [data-strow="0"] [data-c="count"]').textContent.replace(/,/g, '')) > 0), [await text(`${pane} [data-stfoot]`), await cell(0, 'count')]);

  // the pane's view menu offers it
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }]));
  await until(() => !document.querySelector('#stack [data-stats]'));
  await p.click('#stack section.pane [data-vmenu]');
  check('the pane view menu lists Stats', await until(() => !!document.querySelector('.viewmenu [data-vm="stats"]')));
  await p.click('.viewmenu [data-vm="stats"]');
  check('choosing it shows the statistics', await until(() => !!document.querySelector('#stack [data-stats="0"] [data-strow="0"]')));
});
