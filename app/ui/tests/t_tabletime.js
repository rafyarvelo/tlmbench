// The table's Time filter: seconds from the file's start whatever the time format (owner, test plans 3.5: a filter on
// Time passed every row), and sample numbers for a file with no time, whose Time column shows them (owner, Dec 1).
import { run } from './lib.js';

run('tabletime', async ({ p, check, text, until, fake }) => {
  const T = '#stack [data-pane="0"] [data-table]';
  const stat = () => text(`${T} [data-tstat]`);
  const ph = () => p.getAttribute(`${T} [data-filter="t"]`, 'placeholder');
  const openTable = async () => {
    await p.hover('#stack [data-pane="0"] .phead');
    await p.click('#stack [data-pane="0"] [data-vmenu]');
    await p.click('.viewmenu [data-vm="table"]');
  };
  /** The rows the filter keeps and the rows in view, once the status says so. */
  const counts = () => until(() => { const m = /^([\d,]+) of ([\d,]+) rows/.exec(document.querySelector('[data-table] [data-tstat]').textContent); return m && [Number(m[1].replace(/,/g, '')), Number(m[2].replace(/,/g, ''))]; }, null, 6000);
  const lastQuery = () => fake(() => window.__tlmFake.queriesRun.at(-1));

  // a dated file shown as a clock from the start: the filter still takes seconds
  await openTable();
  check('the table shows every row', await until(() => /^200,000 rows in view/.test(document.querySelector('[data-table] [data-tstat]').textContent)), await stat());
  check('the Time filter says it takes seconds', /\(s\)/.test((await ph()) ?? ''), await ph());
  await p.fill(`${T} [data-filter="t"]`, '10..20');
  const [kept, all] = (await counts()) ?? [];
  check('"10..20" keeps the rows 10 to 20 s from the start (1 kHz)', kept === 10001 && all === 200000, [kept, all, await stat()]);
  const q = await lastQuery();
  check('...sent without a unit (seconds)', q.filters[0].col === 't' && q.filters[0].unit === undefined, q.filters);

  // another format: the same seconds
  await p.click('#rangeTxt');
  await p.click('.timemenu [data-tf="ms"]');
  check('in milliseconds the hint still says seconds', await until(() => /^\d+ ms/.test(document.getElementById('rangeTxt').textContent)) && /\(s\)/.test((await ph()) ?? ''), await ph());
  check('...and the rows kept are the same', (await counts())?.[0] === 10001, await stat());

  // a file with no time: its Time column shows sample numbers, and the filter takes them
  await fake((f) => window.__tlmFake.drop([f]), '/data/rows.csv');
  await until(() => document.querySelector('#wsTabs [aria-selected=true]')?.dataset.tip === '/data/rows.csv');
  if (!(await p.$(T))) await openTable();
  check('a file with no time: the hint says samples', await until(() => /\(samples\)/.test(document.querySelector('[data-table] [data-filter="t"]')?.placeholder ?? '')), await ph().catch(() => null));
  // the new file's rows arrive after its tab and the hint do: wait for them
  check('...and its Time column shows sample numbers', await until((sel) => /^\d+$/.test(document.querySelector(sel)?.textContent.trim() ?? ''), `${T} [data-row="7"] span:nth-child(2)`), await text(`${T} [data-row="7"] span:nth-child(2)`));
  await p.fill(`${T} [data-filter="t"]`, '> 500');
  const [k2, all2] = (await counts()) ?? [];
  check('"> 500" keeps the rows after sample 500', all2 > 501 && k2 === all2 - 501, [k2, all2, await stat()]);
  const q2 = await lastQuery();
  check('...sent with the unit "samples"', q2.filters[0].col === 't' && q2.filters[0].unit === 'samples', q2.filters);
  check('...and the first row shown is sample 501', await until(() => document.querySelector('[data-table] [data-row="0"] span:nth-child(1)')?.textContent.replace(/\D/g, '') === '501'), await text(`${T} [data-row="0"] span:nth-child(1)`));
  await p.fill(`${T} [data-filter="t"]`, '< 100');
  check('"< 100" keeps the first hundred', (await until(() => /^100 of /.test(document.querySelector('[data-table] [data-tstat]').textContent))) === true, await stat());
}, { settings: { timeFormat: 'clock' }, files: { '/data/flight.tlm': {}, '/data/rows.csv': { time: 'index', samples: 5000 } }, launch: '/data/flight.tlm' });
