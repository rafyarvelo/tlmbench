// A table on a file still being read (D-load-04, design Loading: "Rows and the scrollbar show at once; cells not read
// yet show …"; sort and filter "stays usable"). The app's table reads raw samples, which don't wait for the file's
// summary build, so its values and its sort and filter work while the file builds; a cell whose column the core
// hasn't answered yet shows … until it has, and a row not read yet is blank (owner, Dec 1). `fake.slow` makes the rows read slow.
import { run } from './lib.js';

const T = '#stack [data-table]';
run('tableload', async ({ p, check, until, fake, text }) => {
  check('(the file is still being read)', await until(() => window.__tlmApp.building() != null, null, 4000), await p.evaluate(() => window.__tlmApp.building()));
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1], mode: 'table' }]));
  const cell = (r, c) => p.evaluate(([t, r, c]) => document.querySelector(`${t} [data-row="${r}"] span:nth-child(${c})`)?.textContent.trim() ?? null, [T, r, c]);
  check('while it builds, the table shows its rows and values', await until(([t]) => { const v = document.querySelector(`${t} [data-row="2"] span:nth-child(3)`)?.textContent.trim(); return v && v !== '…' && /\d/.test(v); }, [T], 4000), await cell(2, 3));
  check('...with the row count and the scrollbar at once', /rows in view/.test(await text(`${T} [data-tstat]`)) && (await p.evaluate((t) => document.querySelector(`${t} .tinner`).scrollHeight > document.querySelector(`${t} .tscroll`).clientHeight * 5, T)));
  check('...still building', (await p.evaluate(() => window.__tlmApp.building())) != null);

  // a filter while it builds: the table stays usable and the filter runs
  await p.fill(`${T} [data-filter="c0"]`, '> 0');
  check('a filter runs while the file builds', await until(([t]) => /of [\d,]+ rows in view/.test(document.querySelector(`${t} [data-tstat]`)?.textContent ?? ''), [T], 6000), await text(`${T} [data-tstat]`));
  await p.fill(`${T} [data-filter="c0"]`, '');

  // rows not read yet are blank: a jump far down with a slow read
  await fake(() => (window.__tlmFake.slow = { rows: 1200 }));
  await p.evaluate((t) => { const sc = document.querySelector(`${t} .tscroll`); sc.scrollTop = sc.scrollHeight / 2; sc.dispatchEvent(new Event('scroll')); }, T);
  const far = await until(([t]) => { const r = [...document.querySelectorAll(`${t} [data-row]`)].map((e) => Number(e.dataset.row)).filter((n) => n > 1000); return r.length && r[2]; }, [T], 3000);
  check('rows not read yet are blank (the owner, rc.4: blank while they load)', far && (await p.evaluate(([t, r]) => [...document.querySelector(`${t} [data-row="${r}"]`).querySelectorAll('[role="gridcell"]')].every((c) => c.textContent.trim() === ''), [T, far])), far);
  check('...then their values when the read comes', await until(([t, r]) => { const v = document.querySelector(`${t} [data-row="${r}"] span:nth-child(3)`)?.textContent.trim(); return v && v !== '…'; }, [T, far], 5000));
  await fake(() => (window.__tlmFake.slow = {}));
}, { files: { '/data/big.tlm': { built: false } }, launch: '/data/big.tlm' });
