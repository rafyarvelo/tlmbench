// A table shows a file's values as they are now (review for 1.1.0): a scale, a derived channel removed or a file nudged
// changes them under the same file and view, and the rows, the summary, a filter's rows and what Apply to charts leaves
// out are read again, with the view where it was. Rows were kept by file and view alone: the old values stayed until the
// view moved, and a summary over the whole file kept its old numbers.
import { run } from './lib.js';

const T0 = 1767225600000000000n;
const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;
const N = 200000;
const RATE = 1000;
const FROM = 20 * RATE;

run('tablevalues', async ({ p, check, text, until, fake }) => {
  const T = '#stack [data-pane="1"] [data-table]';
  // the fake core's waves: channel k at sample i of a file of `rate`
  const v = (k, i, rate = RATE) => Math.fround((k + 1) * Math.sin((i / rate) * (0.05 + 0.031 * k)) + 0.3 * Math.sin((i / rate) * (1.7 + k)));
  const all = (k, f = (x) => x) => Array.from({ length: N }, (_, i) => f(v(k, i)));
  const max = (xs) => xs.reduce((a, x) => Math.max(a, x), -Infinity);
  const median = (xs) => { const s = [...xs].sort((a, b) => a - b); const q = (s.length - 1) / 2; return (s[Math.floor(q)] + s[Math.ceil(q)]) / 2; };
  const num = (sel) => p.evaluate((s) => parseFloat(document.querySelector(s)?.textContent.replace('−', '-')), sel);
  const near = (sel, want) => until(([s, w]) => Math.abs(parseFloat(document.querySelector(s)?.textContent.replace('−', '-')) - w) <= 0.011, [sel, want]);
  /** Column `c`'s cell (0: the first channel) in the table's row `r`, and a number of its summary. */
  const cell = (r, c) => `${T} [data-row="${r}"] span:nth-child(${c + 3})`;
  const sum = (id) => `${T} [data-sumcell="${id}"]`;
  const heads = () => p.$$eval(`${T} .tth[data-col]`, (e) => e.map((x) => x.dataset.col).join());
  const view = () => p.evaluate(() => { const { t0, t1 } = window.__tlmApp.view(); return `${t0}-${t1}`; });
  const masked = () => fake(() => [...window.__tlmFake.masks.values()].join());
  const display = async (k, val) => {
    await p.fill(`#chEditor [data-d="${k}"]`, val);
    await p.dispatchEvent(`#chEditor [data-d="${k}"]`, 'change');
  };
  const remove = async (ch) => {
    const n = await p.$$eval('#explorer .row.chan', (e) => e.length);
    await p.click(`#explorer .row.chan[data-ch="${ch}"]`, { button: 'right' });
    await p.click('.chanmenu [data-cm="rm-file"]');
    await until((n) => document.querySelectorAll('#explorer .row.chan').length === n - 1, n);
  };
  const derive = async (expr, name, auto) => {
    const n = await p.$$eval('#explorer .row.chan', (e) => e.length);
    await p.click('#explorer .row.chan[data-ch="2"] .nm');
    await p.click('#selBar [data-sel="derive"]');
    await until(() => !!document.querySelector('#deriveDlg'));
    await p.fill('#deriveDlg [data-r="expr"]', expr);
    await p.fill('#deriveDlg [data-r="name"]', name);
    if (auto) await p.check('#deriveDlg input[value="auto"]');
    await until(() => !document.querySelector('#deriveDlg [data-ok]').disabled);
    await p.click('#deriveDlg [data-ok]');
    await until((n) => document.querySelectorAll('#explorer .row.chan').length > n, n);
  };
  /** A chart over a table of `channels`, 20 to 21 s in view, with Max and Median over the whole file. */
  const table = async (channels) => {
    await p.evaluate((channels) => window.__tlmApp.setPanes([{ channels: [0] }, { channels, mode: 'table' }]), channels);
    await p.evaluate(([a, b]) => window.__tlmApp.setView(a, b), [String(T0 + 20000000000n), String(T0 + 21000000000n)]);
    await until(() => /1,000 rows in view/.test(document.querySelector('[data-table] [data-tstat]')?.textContent ?? ''));
    await p.click(`${T} [data-summary]`);
    for (const k of ['on', 'file', 'median']) await p.click(`[data-ts="${k}"]`);
    await p.keyboard.press('Escape');
  };

  await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
  await p.click('#exFolder');
  await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
  await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm');

  // ---- a scale ----
  await table([0, 1]);
  const [m0, med0] = [max(all(0)), median(all(0))];
  check('the values and the summary, as recorded', (await near(cell(0, 0), v(0, FROM))) && (await near(sum('max:0'), m0)) && (await near(sum('median:0'), med0)), [await text(cell(0, 0)), v(0, FROM), await text(sum('max:0')), await text(sum('median:0'))]);
  const at = await view();
  await p.click('#stack [data-pane="0"] .chip[data-ch="0"]');
  await display('scale', '10');
  check('a scale: the rows show the new values', await near(cell(0, 0), v(0, FROM) * 10), [await text(cell(0, 0)), v(0, FROM) * 10]);
  check("the whole file's max", await near(sum('max:0'), m0 * 10), [await text(sum('max:0')), m0 * 10]);
  check('and its median, read again', await near(sum('median:0'), med0 * 10), [await text(sum('median:0')), med0 * 10]);
  check('the other column keeps its values', Math.abs((await num(cell(0, 1))) - v(1, FROM)) < 0.011 && (await near(sum('max:1'), max(all(1)))), [await text(cell(0, 1)), await text(sum('max:1'))]);
  await display('offset', '5');
  check('an offset too', (await near(cell(0, 0), v(0, FROM) * 10 + 5)) && (await near(sum('max:0'), m0 * 10 + 5)), [await text(cell(0, 0)), await text(sum('max:0'))]);
  check('the view stayed where it was', (await view()) === at, [at, await view()]);

  // ---- a filter and Apply to charts ----
  await p.click('#chEditor [data-close]');
  await p.fill(`${T} [data-filter="c0"]`, '> 12');
  await p.click(`${T} [data-fapply]`);
  const kept = (f) => all(0, f).filter((x) => x > 12);
  const k1 = kept((x) => x * 10 + 5);
  check('a filter applied to the charts leaves rows out', await until((n) => [...window.__tlmFake.masks.values()].join() === String(n), N - k1.length), [await masked(), N - k1.length]);
  check('and the summary is over the rows it keeps', await near(sum('max:0'), max(k1)), [await text(sum('max:0')), max(k1)]);
  await p.click('#stack [data-pane="0"] .chip[data-ch="0"]');
  await display('offset', '8');
  const k2 = kept((x) => x * 10 + 8);
  check('another offset: the filter keeps the rows that pass now', await until((n) => (document.querySelector('[data-table] [data-tstat]')?.textContent ?? '').startsWith(`${n.toLocaleString('en-US')} of`), k2.length), [await text(`${T} [data-tstat]`), k2.length, k1.length]);
  check('the charts leave out those that do not', await until((n) => [...window.__tlmFake.masks.values()].join() === String(n), N - k2.length), [await masked(), N - k2.length]);
  check('and so does the summary', (await near(sum('median:0'), median(k2))) && (await near(sum('max:0'), max(k2))), [await text(sum('median:0')), await text(sum('max:0'))]);
  await p.click('#chEditor [data-dreset]');
  await until(() => window.__tlmFake.adjusts.at(-1).length === 0);
  await p.click('#chEditor [data-close]');
  await p.click(`${T} [data-clear]`);
  check('all undone: the rows as recorded', (await near(cell(0, 0), v(0, FROM))) && (await near(sum('max:0'), m0)) && (await until(() => window.__tlmFake.masks.size === 0)), [await text(cell(0, 0)), await text(sum('max:0')), await masked()]);

  // ---- a derived channel removed, with another after it ----
  await fake(() => (window.__tlmFake.recipes = ['P1', 'P2'].map((name) => ({ name, expr: 'accel_x * 2', automatic: true }))));
  await derive('roll * 2', 'P3', true);
  const [a, b, c] = [6, 7, 8];
  await table([a, b, c]);
  check('three derived channels, each its own values', (await near(cell(0, 0), v(a, FROM))) && (await near(cell(0, 1), v(b, FROM))) && (await near(cell(0, 2), v(c, FROM))) && (await near(sum(`max:${b}`), max(all(b)))), [await text(cell(0, 0)), await text(cell(0, 1)), await text(cell(0, 2))]);
  await remove(a);
  check('the first removed: the others move up a column', await until((w) => [...document.querySelectorAll('[data-pane="1"] [data-table] .tth[data-col]')].map((x) => x.dataset.col).join().endsWith(w), `c${a},c${b}`), await heads());
  check('with their own values, not those of the one before', (await near(cell(0, 0), v(b, FROM))) && (await near(cell(0, 1), v(c, FROM))), [await text(cell(0, 0)), v(b, FROM), await text(cell(0, 1)), v(c, FROM)]);
  check('and their own summary', (await near(sum(`max:${a}`), max(all(b)))) && (await near(sum(`median:${b}`), median(all(c)))), [await text(sum(`max:${a}`)), max(all(b)), await text(sum(`median:${b}`)), median(all(c))]);
  await remove(a);
  await remove(a);

  // ---- Apply to charts lifted between two derived changes: nothing stays left out ----
  await table([0, 1]);
  await p.fill(`${T} [data-filter="c0"]`, '> 1');
  await p.click(`${T} [data-fapply]`);
  await until(() => window.__tlmFake.masks.size === 1);
  await derive('roll * 3', 'P4', false); // the core shows another recording than the one masked
  check('a derived channel added: the charts still leave the rows out', await until((n) => [...window.__tlmFake.masks.values()].join() === String(n), all(0).filter((x) => !(x > 1)).length), await masked());
  await p.click(`${T} [data-fapply]`);
  check('Apply to charts off: every row is back', await until(() => window.__tlmFake.masks.size === 0), await masked());
  await remove(a);
  await p.waitForTimeout(600);
  check('and none goes missing once the derived channel is gone again', (await masked()) === '', await masked());
  await p.click(`${T} [data-clear]`);

  // ---- another file of the tab, moved in time ----
  await p.click(`#explorer .row.file[data-path="${B}"]`);
  await p.click('#explorer .row.file.sel', { button: 'right' });
  await p.click('.filemenu [data-fm="add"]');
  await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
  await table([0, 7]);
  // its channel 1 (accel_y·2) holds the last of its own samples, 10 ms apart
  check("another file's column", await near(cell(0, 1), v(1, 2000, 100)), [await text(cell(0, 1)), v(1, 2000, 100)]);
  const was = await view();
  await p.click('#explorer .row.slot[data-slot="2"]');
  await p.selectOption('[data-falign="2"]', 'manual');
  await p.fill('[data-foff="2"]', '2.5');
  await p.press('[data-foff="2"]', 'Tab');
  await until(() => /\+2\.5/.test(document.querySelector('[data-offset]')?.textContent ?? ''));
  check('moved 2.5 s later: the rows hold its samples of 2.5 s before', await near(cell(0, 1), v(1, 1750, 100)), [await text(cell(0, 1)), v(1, 1750, 100)]);
  check('with the view where it was', (await view()) === was, [was, await view()]);
}, { files: { [A]: {}, [B]: { samples: 20000, rate: 100 } }, launch: null });
