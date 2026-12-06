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
