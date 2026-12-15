// The charts' band of a table's rows in view (owner, Dec 3): one band, from one table (the selected table pane, else the
// one last scrolled), and it goes with its table: a pane closed above it moves it without leaving one at the old number,
// a table turned into a chart, scrolled out of the stack's view, or in another tab draws none.
import { run } from './lib.js';

const names = Array.from({ length: 6 }, (_, k) => `c${k}`);
run('tableband', async ({ p, check, until }) => {
  const app = (f, a) => p.evaluate(([f, a]) => window.__tlmApp[f](...(a ?? [])), [f, a]);
  const keys = () => p.evaluate(() => window.__tlmApp.bands().map((b) => b[0]));
  await app('setPanes', [[{ channels: [0] }, { channels: [1, 2], mode: 'table' }, { channels: [3, 4], mode: 'table' }]]);
  check('each table keeps its rows', await until(() => window.__tlmApp.bands().length === 2, null, 5000), await keys());
  check('one band is drawn, not two', (await app('bandOwner')) != null);
  // the table scrolled last owns it
  await p.evaluate(() => { document.querySelectorAll('#stack [data-pane="2"] .tscroll')[0].scrollTop += 3000; });
  check('the table scrolled last owns the band', await until(() => window.__tlmApp.bandOwner() === 2, null, 3000), await app('bandOwner'));
  // a selected table pane owns it
  await p.click('#stack [data-pane="1"] .pnum');
  check('the selected table pane owns the band', await until(() => window.__tlmApp.bandOwner() === 1, null, 3000), await app('bandOwner'));
  // the tag: only while pointing at the band, on a chart; it outlines its table and a click selects it
  await p.click('#stack [data-pane="2"] .pnum');
  await until(() => window.__tlmApp.bandOwner() === 2, null, 3000);
  const own = await p.evaluate(() => window.__tlmApp.bands().find((b) => b[0] === 2));
  await app('setView', [own[1], own[2]]);
  // setView makes both tables follow the view, which moves the band again; the tag follows the pointer, not the band,
  // so point only once table 2's band has settled over the view's middle (Linux CI on acf5c42: the band moved in under
  // a pointer that had already stopped)
  const mid = (BigInt(own[1]) + BigInt(own[2])) / 2n;
  let last = null;
  for (let k = 0; k < 30; k++) {
    await p.waitForTimeout(100);
    const b = await p.evaluate(() => JSON.stringify(window.__tlmApp.bands().find((x) => x[0] === 2) ?? null));
    const v = JSON.parse(b);
    if (b === last && v && BigInt(v[1]) <= mid && mid <= BigInt(v[2])) break;
    last = b;
  }
  check('no tag while the pointer is elsewhere', !(await p.$('[data-bandtag]')));
  const plot = await p.evaluate(() => { const r = document.querySelectorAll('#stack .plot')[0].getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; });
  await p.mouse.move(plot.x, plot.y);
  await p.mouse.move(plot.x + 5, plot.y);
  check('over the band a tag names its table', await until(() => document.querySelector('[data-bandtag]')?.textContent === 'Pane 3 · rows', null, 3000), await p.evaluate(() => document.querySelector('[data-bandtag]')?.textContent ?? null));
  check('...and outlines that table pane', await p.$eval('#stack [data-pane="2"]', (e) => e.classList.contains('bandhover')));
  // with a chart selected, the table scrolled last owns the band: its tag selects it. setView above scrolls both
  // tables to follow the view, in no set order (CI, Dec 7: table 1 came last there), so scroll table 2 last here
  await p.click('#stack [data-pane="0"] .pnum');
  await p.evaluate(() => { document.querySelectorAll('#stack [data-pane="2"] .tscroll')[0].scrollTop += 26; });
  await until(() => window.__tlmApp.bandOwner() === 2, null, 5000);
  await p.mouse.move(plot.x, plot.y);
  await p.mouse.move(plot.x + 5, plot.y);
  // the band passes to the table scrolled last once the chart is selected: wait for its tag (CI, Dec 7: read too soon)
  await until(() => document.querySelector('[data-bandtag]')?.dataset.bandtag === '2', null, 8000);
  const tagPane = await p.$eval('[data-bandtag]', (e) => +e.dataset.bandtag);
  await p.click('[data-bandtag]');
  check('a click on the tag selects its table pane', tagPane === 2 && (await until((k) => document.querySelector(`#stack [data-pane="${k}"]`)?.classList.contains('sel'), tagPane, 3000)), tagPane);
  await p.mouse.move(5, 5);
  check('leaving the charts takes the tag away', await until(() => !document.querySelector('[data-bandtag]'), null, 3000));

  // the table scrolled last owns the band however late another's rows come in: a view both follow, then table 2
  // scrolled, with table 1's rows read slowly (CI, Dec 13: rows that came after the scroll took the band to table 1)
  await p.click('#stack [data-pane="0"] .pnum');
  const before = await p.evaluate(() => window.__tlmFake.calls.filter((c) => c === 'rows').length);
  await p.evaluate(() => (window.__tlmFake.slowIf = (cmd, a) => (cmd === 'rows' && a.channels?.includes(1) ? 1500 : 0)));
  const v = await app('view');
  const span = BigInt(v.t1) - BigInt(v.t0);
  await app('setView', [String(BigInt(v.t0) + span / 3n), String(BigInt(v.t1) + span / 3n)]);
  await p.evaluate(() => { document.querySelectorAll('#stack [data-pane="2"] .tscroll')[0].scrollTop += 26; });
  await until(() => window.__tlmApp.bandOwner() === 2, null, 3000);
  // table 1's slow rows have come in and its band has moved
  const b1 = await p.evaluate(() => JSON.stringify(window.__tlmApp.bands().find((b) => b[0] === 1)));
  await until((b) => JSON.stringify(window.__tlmApp.bands().find((x) => x[0] === 1)) !== b, b1, 5000);
  await p.waitForTimeout(400);
  check('rows that come in late leave the band with the table scrolled last', (await app('bandOwner')) === 2, { owner: await app('bandOwner'), rowsAsked: (await p.evaluate(() => window.__tlmFake.calls.filter((c) => c === 'rows').length)) - before });
  await p.evaluate(() => (window.__tlmFake.slowIf = null));

  // a pane closed above: the bands move with their tables, none left at the old numbers
  await p.hover('#stack [data-pane="0"] .phead');
  await p.click('#stack [data-pane="0"] [data-pclose]');
  check('closing the chart above moves the bands, none left behind', await until(() => JSON.stringify(window.__tlmApp.bands().map((b) => b[0]).sort()) === '[0,1]', null, 3000), await keys());
  // a table turned into a chart
  await p.hover('#stack [data-pane="1"] .phead');
  await p.click('#stack [data-pane="1"] [data-vmenu]');
  await p.click('.viewmenu [data-vm="chart"]');
  check('a table turned into a chart takes its band away', await until(() => JSON.stringify(window.__tlmApp.bands().map((b) => b[0])) === '[0]', null, 3000), await keys());
  // scrolled out of the stack's view
  await app('setPanes', [[{ channels: [1, 2], mode: 'table' }, ...Array.from({ length: 8 }, (_, k) => ({ channels: [k % 6] }))]]);
  await until(() => window.__tlmApp.bands().length === 1, null, 5000);
  await p.evaluate(() => { const s = document.querySelector('#stack'); s.scrollTop = s.scrollHeight; });
  check('a table scrolled out of view draws no band', await until(() => window.__tlmApp.bands().length === 0 && window.__tlmApp.bandOwner() == null, null, 3000), await keys());
  await p.evaluate(() => { document.querySelector('#stack').scrollTop = 0; });
  check('...and back in view it does again', await until(() => window.__tlmApp.bands().length === 1, null, 3000), await keys());
  // no table at all
  await app('setPanes', [[{ channels: [0] }, { channels: [1] }]]);
  check('with no table open there is no band', await until(() => window.__tlmApp.bands().length === 0 && window.__tlmApp.bandOwner() == null, null, 3000), await keys());
}, { files: { '/data/wide.tlm': { channels: names, samples: 200000, rate: 100 } }, launch: '/data/wide.tlm', viewport: { width: 1400, height: 900 } });
