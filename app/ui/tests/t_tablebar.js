// The bar above a table in a narrow pane: with two files, both cursors and both sidebars open it wraps, its status cut
// short on one line, and the rows stay in the pane (1.0.0's release test: the status ran a word a line and hid them).
import { run } from './lib.js';

const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;

run(
  'tablebar',
  async ({ p, check, fake, until }) => {
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm');
    await p.evaluate((b) => window.__tlmApp.addToTab(b), B);
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
    const last = await p.$$eval('#explorer .row.chan', (e) => Math.max(...e.map((x) => +x.dataset.ch)));
    await p.evaluate((c) => window.__tlmApp.setPanes([{ channels: [0, c], mode: 'table' }, { channels: [1] }, { channels: [2] }]), last);
    await until(() => /held between/.test(document.querySelector('[data-table] [data-tstat]')?.textContent ?? ''));
    await p.evaluate(() => window.__tlmPlay.cursors(20, 80));
    await until(() => !!document.querySelector('[data-table] [data-tcur]'));
    if (!(await p.$('#stack [data-pane="0"] [data-table]'))) return check('the table is there', false);
    const m = await p.evaluate(() => {
      const r = (q) => document.querySelector(`#stack [data-pane="0"] ${q}`).getBoundingClientRect();
      const bar = r('.tbar');
      const go = r('[data-go="B"]');
      return { pane: r('[data-table]').width, bar: bar.height, stat: r('[data-tstat]').height, rows: r('.twrap').height, over: go.right - bar.right };
    });
    check('the pane is narrow, as in the default window with both sidebars', m.pane < 620, m);
    check('the status is one line', m.stat < 24, m);
    check('the bar is at most three lines', m.bar < 100, m);
    check('the rows show under it', m.rows > 80, m);
    check('Go to B is inside the bar', m.over <= 0, m);
  },
  { files: { [A]: {}, [B]: { channels: ['lat', 'lon'], units: ['deg', 'deg'], samples: 20000, rate: 100 } }, launch: null, viewport: { width: 1200, height: 730 }, settings: { showStart: false, measureOpen: true } },
);
