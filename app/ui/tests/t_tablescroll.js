// A wide, long table scrolls without blocking the window (owner, rc.4 on Windows: 773 channels and ~9,400 rows froze the
// UI while scrolling; S4.2-17). Rows come from what is already read; a row not read yet is blank at its height while the
// core reads it, then fills. One read at a time, for where the table is when it starts (visible rows first, then a
// margin), and only the drawn columns. The charts' band of the rows in view follows once scrolling pauses. A read slower
// than half a second says "Reading the table…" under the top bar.
import { run } from './lib.js';

const N = 773;
const ROWS = 940_000;
const names = Array.from({ length: N }, (_, k) => `f${String(k).padStart(3, '0')}`);
const T = '#stack [data-table]';

run('tablescroll', async ({ p, check, until, fake, wait }) => {
  const all = Array.from({ length: N }, (_, k) => k);
  await p.evaluate((chs) => window.__tlmApp.setPanes([{ channels: chs, mode: 'table' }]), all);
  // the whole file in view
  await p.evaluate(() => { const a = window.__tlmApp; const v = a.view(); a.setView(String(BigInt(v.t0) - 10n ** 14n), String(BigInt(v.t1) + 10n ** 14n)); });
  check('a table of 773 channels shows its rows', await until((t) => /940,000 rows in view/.test(document.querySelector(`${t} [data-tstat]`)?.textContent ?? '') && document.querySelectorAll(`${t} .trw[data-t]`).length > 5, T, 15000), await p.evaluate((t) => document.querySelector(`${t} [data-tstat]`)?.textContent, T));
  const reads = await fake(() => window.__tlmFake.rowsChannels.slice(-3).map((c) => c.length));
  check('...reading only the drawn columns', reads.every((n) => n > 0 && n < 40), reads);

  // scrolling by script, 10 rows a frame then 400: no frame held up for long, and no long task over 200 ms
  await wait(1500);
  await p.evaluate(() => { window.__lt = []; try { new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__lt.push(Math.round(e.duration)); }).observe({ type: 'longtask' }); } catch { /* no long tasks here */ } });
  const scroll = (per) => p.evaluate(async ([t, per]) => {
    const sc = document.querySelector(`${t} .tscroll`);
    const iv = [];
    let prev = performance.now();
    for (let k = 0; k < 90; k++) {
      sc.scrollTop += per * 26;
      await new Promise((r) => requestAnimationFrame(r));
      const now = performance.now();
      iv.push(now - prev);
      prev = now;
    }
    return { max: Math.round(Math.max(...iv)), mean: Math.round(iv.reduce((a, b) => a + b, 0) / iv.length) };
  }, [T, per]);
  const s10 = await scroll(10);
  const s400 = await scroll(400);
  const lt = await p.evaluate(() => window.__lt);
  check('scrolling 10 rows a frame never holds a frame up for long', s10.max < 200, s10);
  check('...nor 400 rows a frame', s400.max < 200, s400);
  check('...and no long task over 200 ms while it scrolls', lt.every((d) => d < 200), lt);

  // a jump far down with a slow read: the rows there are blank at their height, then fill
  await fake(() => (window.__tlmFake.slow = { rows: 1200 }));
  await wait(1500);
  const before = await p.evaluate((t) => document.querySelector(`${t} .tinner`).scrollHeight, T);
  await p.evaluate((t) => { const sc = document.querySelector(`${t} .tscroll`); sc.scrollTop = sc.scrollHeight * 0.7; }, T);
  const far = await until((t) => { const r = [...document.querySelectorAll(`${t} [data-row]`)].map((e) => Number(e.dataset.row)).filter((n) => n > 600000); return r.length > 3 && r[2]; }, T, 3000);
  const blank = await p.evaluate(([t, r]) => { const row = document.querySelector(`${t} [data-row="${r}"]`); return { wait: row.hasAttribute('data-wait'), text: row.textContent.trim(), h: Math.round(row.getBoundingClientRect().height) }; }, [T, far]);
  check('rows not read yet are blank, at a row\'s height', !!far && blank.wait && blank.text === '' && blank.h === 26, { far, ...blank });
  check('...and the scrollbar keeps its length', (await p.evaluate((t) => document.querySelector(`${t} .tinner`).scrollHeight, T)) === before);
  check('a read slower than half a second says so under the top bar', await until(() => /Reading the table…/.test(document.querySelector('#wsBusy')?.textContent ?? ''), null, 2500), await p.$eval('#wsBusy', (e) => e.textContent).catch(() => 'none'));
  check('...then the rows fill with their values', await until(([t, r]) => { const row = document.querySelector(`${t} [data-row="${r}"]`); const c = row?.querySelectorAll('[role="gridcell"]'); return row && !row.hasAttribute('data-wait') && c && /\d/.test(c[2]?.textContent ?? '') && c[2].textContent.trim() !== '…'; }, [T, far], 6000));
  check('...and the line goes', await until(() => !document.querySelector('#wsBusy'), null, 4000));
  check('...with the sample numbers of where it was scrolled to', await p.evaluate(([t, r]) => Number(document.querySelector(`${t} [data-row="${r}"] [role="gridcell"]`).textContent.replace(/\D/g, '')) === r, [T, far]));

  // a fast scroll with slow reads: one read at a time, for where the table is when it starts (the rows passed aren't read)
  const n0 = await fake(() => window.__tlmFake.rowsAsked.length);
  await p.evaluate(async (t) => { const sc = document.querySelector(`${t} .tscroll`); for (let k = 0; k < 40; k++) { sc.scrollTop -= 2000 * 26; await new Promise((r) => requestAnimationFrame(r)); } }, T);
  await wait(3000);
  const asked = (await fake(() => window.__tlmFake.rowsAsked.length)) - n0;
  check('a fast scroll over slow reads asks for few reads, not one per position', asked >= 1 && asked <= 4, asked);
  await fake(() => (window.__tlmFake.slow = {}));
  check('...and ends with the rows where it stopped', await until((t) => { const rows = [...document.querySelectorAll(`${t} .trw`)]; return rows.length > 5 && rows.slice(1, -1).every((r) => r.hasAttribute('data-t')); }, T, 5000));

  // the charts' band of the rows in view follows once scrolling pauses
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [1, 2, 3], mode: 'table' }]));
  await until(() => window.__tlmApp.bands().length === 1, null, 5000);
  const b0 = await p.evaluate(() => window.__tlmApp.bands()[0]?.[1]);
  await p.evaluate((t) => { const sc = document.querySelectorAll(`${t} .tscroll`)[0]; sc.scrollTop += 5000; }, T);
  check('the charts\' band follows the rows in view when scrolling pauses', await until((b) => window.__tlmApp.bands()[0]?.[1] !== b, b0, 3000));
}, { files: { '/data/wide.tlm': { channels: names, samples: ROWS, rate: 100 } }, launch: '/data/wide.tlm', viewport: { width: 1400, height: 900 } });
