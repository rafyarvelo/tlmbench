// The summary under a table (owner, Dec 3): off until its Summary menu turns it on; min, max, mean and std of the rows in
// view or the whole file at once from the core's summaries; percentiles, and everything over the rows a filter keeps, from
// a full read, blank with a progress line until ready; a click on a number offers Check this…, which fills in a check that
// holds today; a column of names shows no numbers; kept with the table in its layout.
import { run } from './lib.js';

const F = '/data/flight.tlm';
const T0 = 1767225600000000000n;
const N = 200000;
const RATE = 1000;

run('tablesummary', async ({ p, check, text, until, settingsLS, wait, fake }) => {
  const T = '#stack [data-pane="0"] [data-table]';
  const cell = (id) => text(`${T} [data-sumcell="${id}"]`);
  const num = (id) => p.evaluate((s) => parseFloat(document.querySelector(s)?.textContent.replace('−', '-')), `${T} [data-sumcell="${id}"]`);
  const near = (id, want, ms) => until(([s, w]) => Math.abs(parseFloat(document.querySelector(s)?.textContent.replace('−', '-')) - w) <= Math.max(0.006, Math.abs(w) * 0.005), [`${T} [data-sumcell="${id}"]`, want], ms);
  const over = () => p.getAttribute(`${T} [data-sum]`, 'data-sum').catch(() => null);
  const openMenu = async () => { if (!(await p.$('[data-ts="on"]'))) await p.click(`${T} [data-summary]`); await p.waitForSelector('[data-ts="on"]'); };
  const saved = async () => (await settingsLS()).layouts?.[F]?.[0]?.sum;
  // the fake core's channel `ch` at sample i, and its numbers over some rows
  const v = (ch, i) => Math.fround((ch + 1) * Math.sin((i / RATE) * (0.05 + 0.031 * ch)) + 0.3 * Math.sin((i / RATE) * (1.7 + ch)));
  const of = (ch, keep = () => true, a = 0, b = N) => {
    const xs = [];
    for (let i = a; i < b; i++) if (keep(i)) xs.push([v(ch, i), i]);
    const mean = xs.reduce((s, [x]) => s + x, 0) / xs.length;
    const up = [...xs].sort((x, y) => x[0] - y[0] || x[1] - y[1]);
    const at = (q) => { const k = (up.length - 1) * q; const i = Math.floor(k); return up[i][0] + (up[Math.min(i + 1, up.length - 1)][0] - up[i][0]) * (k - i); };
    return { n: xs.length, min: up[0][0], max: up.at(-1)[0], maxI: up.find(([x]) => x === up.at(-1)[0])[1], mean, std: Math.sqrt(xs.reduce((s, [x]) => s + (x - mean) ** 2, 0) / xs.length), median: at(0.5), p95: at(0.95) };
  };
  const all = of(0);

  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1], mode: 'table' }]));
  await until(() => /200,000 rows in view/.test(document.querySelector('[data-table] [data-tstat]')?.textContent ?? ''));
  check('no summary until it is turned on', !(await p.$(`${T} [data-sum]`)) && (await fake(() => window.__tlmFake.summaries.length)) === 0);

  // ---- on, from the table's bar ----
  await p.click(`${T} [data-summary]`);
  check('the Summary menu has it off', (await p.getAttribute('[data-ts="on"]', 'aria-checked')) === 'false');
  await p.click('[data-ts="on"]');
  check('on: a line each for min, max, mean and std', await until(() => [...document.querySelectorAll('[data-table] [data-sumrow]')].map((e) => e.dataset.sumrow).join() === 'min,max,mean,std'), await p.$$eval(`${T} [data-sumrow]`, (e) => e.map((x) => x.dataset.sumrow)));
  check('the menu stays open for more', !!(await p.$('[data-ts="median"]')));
  check('it covers the rows in view, and says so', (await over()) === 'view' && (await text(`${T} [data-sumover]`)) === 'In view', await text(`${T} [data-sumover]`));
  check('the max', await near('max:0', all.max), [await cell('max:0'), all.max]);
  check('the min', await near('min:0', all.min), [await cell('min:0'), all.min]);
  check('the mean and the spread', (await near('mean:0', all.mean)) && (await near('std:0', all.std)), [await cell('mean:0'), await cell('std:0'), all]);
  check("the other column's too", await near('max:1', of(1).max), [await cell('max:1'), of(1).max]);
  check('all from the summaries: no full read', (await fake(() => window.__tlmFake.summaries.length)) === 0);
  await p.keyboard.press('Escape');
  const layout = await p.evaluate(() => { const r = (s) => document.querySelector(s).getBoundingClientRect(); const s = r('[data-table] [data-sum]'); const b = r('[data-table]'); const f = r('[data-table] [data-row="0"]'); return { s: [s.top, s.bottom], b: [b.top, b.bottom], row: [f.top, f.height] }; });
  check('the summary stays inside the table, under its rows', layout.s[1] <= layout.b[1] + 1 && layout.s[0] >= layout.row[0] + layout.row[1] - 1, layout);
  await p.evaluate(() => { const s = document.querySelector('[data-table] [role="grid"]').parentElement; s.scrollTop = 2000; });
  await wait(300);
  const held = await p.evaluate(() => document.querySelector('[data-table] [data-sum]').getBoundingClientRect().bottom);
  check('and stays there while they scroll', Math.abs(held - layout.s[1]) <= 1, [held, layout.s[1]]);

  // ---- in view, and the whole file ----
  await p.evaluate(([a, b]) => window.__tlmApp.setView(a, b), [String(T0 + 10n * 1000000000n), String(T0 + 20n * 1000000000n)]);
  const ten = of(0, () => true, 10 * RATE, 20 * RATE);
  check('zooming in, the numbers follow the view', await near('max:0', ten.max), [await cell('max:0'), ten.max]);
  await openMenu();
  await p.click('[data-ts="file"]');
  check('Whole file covers every row', (await until(() => document.querySelector('[data-table] [data-sum]').dataset.sum === 'file')) && (await near('max:0', all.max)), [await over(), await cell('max:0')]);
  await wait(600);
  check('saved with the layout', JSON.stringify(await saved()) === '{"over":"file"}', await saved());

  // ---- percentiles: a full read, blank until ready ----
  await fake(() => (window.__tlmFake.summaryMs = 1600));
  await p.click('[data-ts="median"]');
  check('ticking Median adds its line, blank while it reads', await until(() => { const c = document.querySelector('[data-table] [data-sumcell="median:0"]'); return !!c && c.textContent.trim() === '' && !!document.querySelector('[data-table] [data-sumprog]'); }), await cell('median:0'));
  check('the others stay', Math.abs((await num('max:0')) - all.max) < 0.01, await cell('max:0'));
  check('it says how far it is', await until(() => /^Reading… [1-9]\d?%$/.test(document.querySelector('[data-table] [data-sumover]')?.textContent.trim() ?? ''), null, 4000), await text(`${T} [data-sumover]`));
  check('the median comes', await near('median:0', all.median, 8000), [await cell('median:0'), all.median]);
  check('then the second column, and the line goes', (await near('median:1', of(1).median, 8000)) && (await until(() => !document.querySelector('[data-table] [data-sumprog]'))), await cell('median:1'));
  await fake(() => (window.__tlmFake.summaryMs = 0));
  await p.click('[data-ts="p95"]');
  check('p95', await near('p95:0', all.p95), [await cell('p95:0'), all.p95]);
  check('read once a column', (await fake(() => window.__tlmFake.summaries.length)) === 4, await fake(() => window.__tlmFake.summaries.map((s) => [s.channel, s.percentiles])));
  await p.keyboard.press('Escape');

  // ---- room for the rows ----
  /** The rows wholly in sight between the header and the summary (or the table's bottom), and the summary's lines. */
  const sight = () => p.evaluate(() => {
    const t = document.querySelector('[data-table]');
    const box = t.querySelector('[role="grid"]').parentElement;
    const r = box.getBoundingClientRect();
    const top = t.querySelector('.thead').getBoundingClientRect().bottom;
    const s = t.querySelector('[data-sum]')?.getBoundingClientRect();
    const end = s ? s.top : r.top + box.clientHeight;
    const lines = [...t.querySelectorAll('[data-sumrow]')];
    return {
      h: Math.round(t.getBoundingClientRect().height),
      rows: [...t.querySelectorAll('[data-row]')].filter((e) => { const b = e.getBoundingClientRect(); return b.top >= top - 1 && b.bottom <= end + 1; }).length,
      lines: lines.map((e) => e.dataset.sumrow),
      whole: lines.every((e) => e.getBoundingClientRect().bottom <= r.top + box.clientHeight + 1),
      top: box.scrollTop,
    };
  });
  await p.evaluate(() => (document.querySelector('[data-table] [role="grid"]').parentElement.scrollTop = 0));
  await until(() => !!document.querySelector('[data-table] [data-row="0"]'));
  const six = await sight();
  check('six lines in a table of the default height: all shown, and at least three rows', six.lines.join() === 'min,max,mean,std,median,p95' && six.whole && six.rows >= 3, six);
  check('with nothing to step through', !(await p.$(`${T} [data-sumstep]`)));
  const grip = `${T} [aria-label="Table height"]`;
  const shorter = async () => { const was = (await sight()).h; await p.focus(grip); await p.keyboard.press('ArrowUp'); await until((h) => Math.round(document.querySelector('[data-table]').getBoundingClientRect().height) < h, was); await wait(80); return sight(); };
  let at = six;
  for (let k = 0; k < 20 && at.lines.length === 6; k++) at = await shorter();
  check('made shorter, some lines give way to the rows', at.lines.length > 0 && at.lines.length < 6 && at.lines[0] === 'min' && at.whole && at.rows >= 3, at);
  const shown = at.lines.length;
  check('▲ ▼ say so: nothing above, some below', (await p.isDisabled(`${T} [data-sumstep="-1"]`)) && new RegExp(`^${6 - shown} more below`).test((await p.getAttribute(`${T} [data-sumstep="1"]`, 'data-tip')) ?? ''), await p.getAttribute(`${T} [data-sumstep="1"]`, 'data-tip'));
  await p.click(`${T} [data-sumstep="1"]`);
  check('▼ steps a line down', await until(() => document.querySelector('[data-table] [data-sumrow]')?.dataset.sumrow === 'max'), (await sight()).lines);
  check('the lines on screen keep their number, the scope and their values', (await sight()).lines.length === shown && (await text(`${T} [data-sumover]`)) === 'Whole file' && (await near('max:0', all.max)), await sight());
  await p.click(`${T} [data-sumstep="-1"]`);
  await until(() => document.querySelector('[data-table] [data-sumrow]')?.dataset.sumrow === 'min');
  await p.hover(`${T} [data-sumcell="min:0"]`);
  await p.mouse.wheel(0, 22 * 6);
  check('the wheel steps to the last line', await until(() => [...document.querySelectorAll('[data-table] [data-sumrow]')].at(-1)?.dataset.sumrow === 'p95'), (await sight()).lines);
  check('and the rows stay where they are', (await sight()).top === 0 && (await p.isDisabled(`${T} [data-sumstep="1"]`)), await sight());
  await p.mouse.wheel(0, -22 * 6);
  check('and back to the first', await until(() => document.querySelector('[data-table] [data-sumrow]')?.dataset.sumrow === 'min'), (await sight()).lines);
  const seen = [];
  for (let k = 0; k < 20 && at.lines.length; k++) seen.push((at = await shorter()));
  check('at every height a summary leaves three rows whole', seen.every((s) => !s.lines.length || (s.rows >= 3 && s.whole)), seen);
  check('a very short table shows rows and no summary', !at.lines.length && at.rows >= 1, at);
  check('and the Summary button says why', /taller/.test((await p.getAttribute(`${T} [data-summary]`, 'data-tip')) ?? ''), await p.getAttribute(`${T} [data-summary]`, 'data-tip'));
  for (let k = 0; k < 20 && at.h > 92; k++) at = await shorter();
  check('down to the shortest', at.h <= 92 && !at.lines.length, at);
  await openMenu();
  check('its menu too, still ticked', (await p.getAttribute('[data-ts="on"]', 'aria-checked')) === 'true' && /no room/.test((await text('[data-ts="on"]')) ?? ''), await text('[data-ts="on"]'));
  await p.keyboard.press('Escape');
  await p.dblclick(grip);
  check('back at the default height, all six again', await until(() => document.querySelectorAll('[data-table] [data-sumrow]').length === 6), await sight());
  check('with their numbers', (await near('p95:0', all.p95, 8000)) && (await near('max:0', all.max)), [await cell('p95:0'), await cell('max:0')]);

  // a chart with its table: the summary's lines are extra height there too
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1], mode: 'both' }]));
  await until(() => !!document.querySelector('[data-table] [data-row="0"]'));
  const bare = await sight();
  await openMenu();
  for (const k of ['median', 'on', 'on', 'median', 'p95']) await p.click(`[data-ts="${k}"]`);
  await p.keyboard.press('Escape');
  await until(() => document.querySelectorAll('[data-table] [data-sumrow]').length === 6);
  await wait(100);
  const both = await sight();
  check('under a chart: six lines, and no row fewer', both.lines.length === 6 && both.whole && both.rows >= 3 && both.rows >= bare.rows, [bare, both]);

  // ---- going to a row: in sight between the header and the summary ----
  /** Where the row at time `t` is, once it is drawn whole between the two (else the last place seen). */
  const inSight = async (t) => {
    const at = (t) => {
      const e = document.querySelector(`[data-table] [data-row][data-t="${t}"]`)?.getBoundingClientRect();
      const top = document.querySelector('[data-table] .thead').getBoundingClientRect().bottom;
      const end = document.querySelector('[data-table] [data-sum]').getBoundingClientRect().top;
      return { row: e && [e.top, e.bottom], top, end, ok: !!e && e.top >= top - 1 && e.bottom <= end + 1 };
    };
    await until(`(${at})(${JSON.stringify(t)}).ok`);
    return p.evaluate(at, t);
  };
  for (const mode of ['table', 'both']) {
    for (const n of [4, 6]) {
      const name = `${mode === 'both' ? 'chart and table' : 'table'}, ${n} lines`;
      await p.evaluate((mode) => window.__tlmApp.setPanes([{ channels: [0, 1], mode }]), mode);
      await until(() => !!document.querySelector('[data-table] [data-row="0"]'));
      await openMenu();
      for (const k of n === 6 ? ['on', 'median', 'p95'] : ['on']) await p.click(`[data-ts="${k}"]`);
      await p.keyboard.press('Escape');
      await until((n) => document.querySelectorAll('[data-table] [data-sumrow]').length === n, n);
      for (const [c, s] of [['A', 15], ['B', 17]]) {
        const t = String(T0 + BigInt(s) * 1000000000n);
        await p.evaluate(([c, t]) => window.__tlmApp.setCursor(c, t), [c, t]);
        await wait(150);
        await p.click(`${T} [data-go="${c}"]`);
        const got = await inSight(t);
        check(`${name}: Go to ${c} shows its row`, got.ok, got);
      }
      // 10 to 20 s holds three stretches over 0.7: ▼ twice goes to the second, in the middle of the rows kept
      await p.fill(`${T} [data-filter="c0"]`, '> 0.7');
      await until(() => /^3 matches$/.test(document.querySelector('[data-table] [data-fpos]')?.textContent ?? ''));
      for (const k of [1, 2]) {
        await p.click(`${T} [data-fstep="1"]`);
        await until((k) => document.querySelector('[data-table] [data-fpos]')?.textContent === `${k} of 3`, k);
      }
      const hit = String(T0 + BigInt(Array.from({ length: 10 * RATE }, (_, i) => i + 10 * RATE).filter((i) => v(0, i) > 0.7 && v(0, i - 1) <= 0.7)[1]) * 1000000n);
      const got = await inSight(hit);
      check(`${name}: a filter's ▼ shows its match`, got.ok, [got, await text(`${T} [data-fpos]`)]);
    }
  }
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1], mode: 'table' }]));
  await until(() => !!document.querySelector('[data-table] [data-row="0"]'));
  await openMenu();
  for (const k of ['on', 'file', 'median', 'p95']) await p.click(`[data-ts="${k}"]`);
  await p.keyboard.press('Escape');
  await near('p95:0', all.p95, 8000);

  // ---- a click on a number ----
  await p.click(`${T} [data-sumcell="max:0"] button`);
  check('its menu names it', /max/i.test((await text('.summenu')) ?? ''), await text('.summenu'));
  await p.click('[data-sm="cursor"]');
  check('Put cursor A there: at the max', await until((t) => window.__tlmApp.cursors().A === t, String(T0 + BigInt(all.maxI) * 1000000n)), [await p.evaluate(() => window.__tlmApp.cursors().A), all.maxI]);
  await p.click(`${T} [data-sumcell="mean:0"] button`);
  check('a mean has no place to go to', !(await p.$('[data-sm="cursor"]')) && !!(await p.$('[data-sm="copy"]')));
  await p.keyboard.press('Escape');

  // Copy: the whole number, not the rounded one in the cell
  const setClip = (ok) => p.evaluate((ok) => { window.__copied = null; Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (t) => { if (!ok) throw new Error('no'); window.__copied = t; } }, configurable: true }); }, ok);
  await setClip(true);
  await p.click(`${T} [data-sumcell="max:0"] button`);
  await p.click('[data-sm="copy"]');
  check('Copy the number copies all of it', (await until(() => window.__copied)) === String(all.max), [await p.evaluate(() => window.__copied), all.max]);
  check('and says so', await until(() => /^Copied -?\d/.test(document.querySelector('#wsNote')?.textContent.trim() ?? '')), await text('#wsNote'));
  await setClip(false);
  await p.click(`${T} [data-sumcell="max:0"] button`);
  await p.click('[data-sm="copy"]');
  check('or that the clipboard was not there', await until(() => /clipboard was not available/.test(document.querySelector('#wsNote')?.textContent ?? '')), await text('#wsNote'));

  // ---- Check this… ----
  const form = () => p.evaluate(() => { const r = document.querySelector('#recDlg .ckrow.focus'); return r && { set: document.querySelector('#recDlg [data-sname]')?.value, name: r.querySelector('[data-kf="name"]')?.value, kind: r.querySelector('[data-kf="kind"]')?.value, fields: [...r.querySelectorAll('input, select, textarea')].map((e) => e.value) }; });
  await p.click(`${T} [data-sumcell="p95:0"] button`);
  const says = await text('[data-sm="check"]');
  await p.click('[data-sm="check"]');
  await until(() => !!document.querySelector('#recDlg .ckrow.focus'));
  const f1 = await form();
  check('Check this… opens a new check in the channel\'s own set', f1?.set === 'accel_x checks' && f1.name === 'accel_x 95th percentile' && f1.kind !== 'rule', f1);
  const limit = Number(/p95\(accel_x\) < (-?[\d.]+)/.exec(says ?? '')?.[1]);
  check('filled in: the 95th percentile of the channel under a limit just past it', f1?.fields.includes('p95') && f1.fields.includes(String(limit)) && limit > all.p95 && limit < all.p95 + 0.05, [says, f1?.fields, all.p95]);
  await p.keyboard.press('Escape');
  await until(() => !document.querySelector('#recDlg'));

  // ---- over the rows a filter keeps ----
  await fake(() => ((window.__tlmFake.summaryMs = 1200), (window.__tlmFake.summaries.length = 0)));
  await p.fill(`${T} [data-filter="c1"]`, '> 1');
  const ten1 = of(0, (i) => v(1, i) > 1, 10 * RATE, 20 * RATE);
  check('a filter: every number blank until it is read', await until(() => document.querySelector('[data-table] [data-sum]').dataset.sum === 'rows' && ['min', 'max', 'mean', 'std', 'p95'].every((s) => document.querySelector(`[data-table] [data-sumcell="${s}:0"]`)?.textContent.trim() === '')), [await over(), await cell('max:0')]);
  check('then over the rows kept', (await near('max:0', ten1.max, 8000)) && (await near('mean:0', ten1.mean)) && (await near('p95:0', ten1.p95)), [await cell('max:0'), await cell('mean:0'), await cell('p95:0'), ten1]);
  check('and it says so', (await near('max:1', of(1, (i) => v(1, i) > 1, 10 * RATE, 20 * RATE).max, 8000)) && (await until(() => document.querySelector('[data-table] [data-sumover]').textContent.trim() === 'Rows kept')), await text(`${T} [data-sumover]`));
  check('the core got the query, not a span of its own', (await fake(() => window.__tlmFake.summaries.every((s) => s.query != null))));
  await openMenu();
  check('the menu offers no span then: the filter says which rows', !(await p.$('[data-ts="file"]')));
  await p.keyboard.press('Escape');
  await p.click(`${T} [data-sumcell="max:0"] button`);
  const when = await text('[data-sm="check"]');
  check('Check this… keeps the filter as its When', /max\(accel_x\) < [\d.]+ when accel_y > 1/.test(when ?? ''), when);
  await p.click('[data-sm="check"]');
  await until(() => !!document.querySelector('#recDlg .ckrow.focus'));
  const f2 = await form();
  check('in the editor too', f2?.name === 'accel_x max' && f2.fields.some((x) => /^accel_y/.test(x)) && f2.fields.includes('max'), f2);
  await p.keyboard.press('Escape');
  await until(() => !document.querySelector('#recDlg'));

  // a filter changed while it reads: the read stops, and the numbers are of the new one
  await fake(() => ((window.__tlmFake.summaryMs = 6000), window.__tlmFake.cancelled.clear()));
  await p.fill(`${T} [data-filter="c1"]`, '> 0.5');
  await until(() => !!document.querySelector('[data-table] [data-sumprog]') && window.__tlmFake.summaries.length > 2);
  await fake(() => (window.__tlmFake.summaryMs = 0));
  await p.fill(`${T} [data-filter="c1"]`, '> 1.5');
  const next = of(0, (i) => v(1, i) > 1.5, 10 * RATE, 20 * RATE);
  check('a new filter stops the read and starts its own', (await near('mean:0', next.mean, 8000)) && (await fake(() => window.__tlmFake.cancelled.size > 0)), [await cell('mean:0'), next.mean]);
  /** The numbers on screen are of the newest query's rows, in every column: nothing left to read. */
  const read = async (id, expr) => {
    await until(([id, expr]) => window.__tlmFake.queriesRun.at(-1)?.filters?.some((f) => f.col === id && f.expr === expr), [id, expr]);
    await until(() => { const k = [...window.__tlmFake.queries.keys()].at(-1); return [0, 1].every((ch) => window.__tlmFake.summaries.some((s) => s.query === k && s.channel === ch)); }, null, 8000);
    return until(() => !document.querySelector('[data-table] [data-sumprog]') && /\d/.test(document.querySelector('[data-table] [data-sumcell="max:0"]')?.textContent ?? ''), null, 8000);
  };
  await read('c1', '> 1.5');

  // ---- a menu open while the numbers are read again ----
  const menuNow = () => p.evaluate(() => { const m = document.querySelector('.summenu'); return m && { text: m.innerText.replace(/\s+/g, ' ').trim(), items: [...m.querySelectorAll('[data-sm]')].map((e) => [e.dataset.sm, Math.round(e.getBoundingClientRect().top)]) }; });
  const shift = (a, b) => p.evaluate(([a, b]) => window.__tlmApp.setView(a, b), [String(T0 + BigInt(Math.round(a * 1e9))), String(T0 + BigInt(Math.round(b * 1e9)))]);
  await fake(() => (window.__tlmFake.summaryMs = 2000));
  await p.click(`${T} [data-sumcell="max:0"] button`);
  await wait(400); // it grows into place
  const opened = await menuNow();
  check('the menu has all three', opened?.items.map(([k]) => k).join() === 'check,cursor,copy', opened);
  await shift(10, 16);
  check('the view moves on: the numbers go while they are read', await until(() => document.querySelector('[data-table] [data-sumcell="max:0"]')?.textContent.trim() === '', null, 4000), await cell('max:0'));
  check('the open menu keeps its items where they were', JSON.stringify(await menuNow()) === JSON.stringify(opened), [opened, await menuNow()]);
  const to16 = of(0, (i) => v(1, i) > 1.5, 10 * RATE, 16 * RATE);
  check('and once the new numbers are in', (await near('max:0', to16.max, 8000)) && JSON.stringify(await menuNow()) === JSON.stringify(opened), [await cell('max:0'), await menuNow()]);
  const offered = /(max\(accel_x\) < )([\d.]+) when/.exec(opened?.text ?? '')?.[2];
  await p.click('[data-sm="check"]');
  await until(() => !!document.querySelector('#recDlg .ckrow.focus'));
  const f3 = await form();
  check('Check this… makes the check it offered', !!offered && !!f3?.fields.includes(offered) && Number(offered) > next.max && to16.max < next.max - 0.05, [offered, f3?.fields, next.max, to16.max]);
  await p.keyboard.press('Escape');
  await until(() => !document.querySelector('#recDlg'));
  await fake(() => (window.__tlmFake.summaryMs = 0));
  await shift(10, 20);
  await near('max:0', next.max, 8000);
  // a filter typed since isn't what the number was read with (both in one go: the new one is asked for 0.2 s later)
  await p.evaluate(() => {
    const box = document.querySelector('[data-table] [data-filter="c1"]');
    box.value = '> 1';
    box.dispatchEvent(new Event('input', { bubbles: true }));
    document.querySelector('[data-table] [data-sumcell="max:0"] button').click();
  });
  await until(() => !!document.querySelector('.summenu'));
  check('its When is the filter the number was read with', / when accel_y > 1\.5/.test((await menuNow())?.text ?? ''), await menuNow());
  await read('c1', '> 1');
  check('also once the new filter is in', / when accel_y > 1\.5/.test((await menuNow())?.text ?? ''), await menuNow());
  await p.keyboard.press('Escape');
  await until(() => !document.querySelector('.summenu'));
  await p.fill(`${T} [data-filter="c1"]`, '> 1.5');
  await read('c1', '> 1.5');

  // a condition on the time can't go into a check: the app says so
  await p.fill(`${T} [data-filter="t"]`, '> 12');
  await read('t', '> 12');
  await p.click(`${T} [data-sumcell="max:0"] button`);
  await p.click('[data-sm="check"]');
  check('Check this… says what of the filter it left out', await until(() => /no check form/.test(document.querySelector('#wsNote')?.textContent ?? '')), await text('#wsNote'));
  await until(() => !!document.querySelector('#recDlg .ckrow.focus'));
  await p.keyboard.press('Escape');
  await until(() => !document.querySelector('#recDlg'));
  await p.click(`${T} [data-clear]`);
  check('clearing it, the whole file again', (await until(() => document.querySelector('[data-table] [data-sum]').dataset.sum === 'file')) && (await near('max:0', all.max)), await cell('max:0'));

  // ---- kept with the table ----
  await wait(600);
  check('the choices are saved', JSON.stringify(await saved()) === '{"over":"file","show":["min","max","mean","std","median","p95"]}', await saved());
  await p.reload();
  await until(() => !!document.querySelector('[data-table] [data-sum]'), null, 15000);
  check('and come back', (await over()) === 'file' && (await near('median:0', all.median, 8000)), [await over(), await cell('median:0')]);
  await openMenu();
  await p.click('[data-ts="on"]');
  check('off again: the lines go, and so does the choice', (await until(() => !document.querySelector('[data-table] [data-sum]'))) && (await wait(500), (await saved()) == null), await saved());
  await p.keyboard.press('Escape');

  // ---- the Event column has nothing to sum up ----
  await fake(([f, t]) => (window.__tlmFake.events[f] = [{ id: 'a', name: 'Climb', start: t, duration: '5000000000', category: 'mode', source: 'user', channels: [] }]), [F, String(T0)]);
  await p.evaluate(() => window.__tlmApp.loadEvents());
  await until(() => !!document.querySelector('[data-table] .tth[data-col="e"]'));
  await openMenu();
  await p.click('[data-ts="on"]');
  check('the summary leaves the Event column empty, and in line', await until(() => { const r = document.querySelector('[data-table] [data-sumrow="max"]'); const h = document.querySelector('[data-table] .tth[data-col="e"]'); const c = r?.lastElementChild; return !!c && c.textContent.trim() === '' && Math.abs(c.getBoundingClientRect().left - h.getBoundingClientRect().left) <= 1; }), await text(`${T} [data-sumrow="max"]`));
  await p.keyboard.press('Escape');

  // numbers that keep moving, as in a live recording: an open menu stays, and copies the number it was opened on
  await shift(0, 10);
  await near('max:0', of(0, () => true, 0, 10 * RATE).max);
  await setClip(true);
  await p.click(`${T} [data-sumcell="max:0"] button`);
  await wait(400);
  const still = await menuNow();
  const before = await cell('max:0');
  for (let s = 1; s <= 8; s++) {
    await shift(s, s + 10);
    await wait(150);
  }
  check('the numbers move on under it', await until((b) => document.querySelector('[data-table] [data-sumcell="max:0"]')?.textContent.trim() !== b, before), [before, await cell('max:0')]);
  check('the menu stays open, as it was', !!still && JSON.stringify(await menuNow()) === JSON.stringify(still), [still, await menuNow()]);
  await p.click('[data-sm="copy"]');
  check('Copy gives the number it names', (await until(() => window.__copied)) === String(of(0, () => true, 0, 10 * RATE).max), await p.evaluate(() => window.__copied));

  // ---- a column that holds names ----
  await fake(() => (window.__tlmFake.pick = '/data/modes.tlm'));
  await p.click('#b-more');
  await p.click('.moremenu .mi:has-text("Open recording")');
  await until(() => document.querySelectorAll('#wsTabs .wstab').length === 2);
  await wait(500);
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1], mode: 'table' }]));
  await until(() => !!document.querySelector('[data-table] [data-row]'));
  await openMenu();
  await p.click('[data-ts="on"]');
  check('names have no min or mean: –, and it says why', (await until(() => document.querySelector('[data-table] [data-sumcell="mean:0"]')?.textContent.trim() === '–')) && /names/.test((await p.getAttribute(`${T} [data-sumcell="mean:0"]`, 'data-tip')) ?? ''), await cell('mean:0'));
  check('the numbers beside them do', await until(() => /\d/.test(document.querySelector('[data-table] [data-sumcell="mean:1"]')?.textContent ?? '')), await cell('mean:1'));
}, { files: { [F]: {}, '/data/modes.tlm': { channels: ['mode', 'rpm'], labels: { mode: ['Idle', 'Mission', 'Return'] } } }, launch: F });
