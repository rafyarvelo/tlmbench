// Masks are per tab (owner, Dec 1; design: Filters, "for this tab only"): two tabs on one file, each with a table whose
// filter is applied to the charts, hold their masks at the same time; every view, values and stats request names its
// tab, so each tab's Measure counts only what its own filter keeps; a tab's mask is saved with its layout and goes when
// the tab closes.
import { run } from './lib.js';

const T0 = 1767225600000000000n;
const A = '/data/flight.tlm';

run('tabmasks', async ({ p, check, text, until, settingsLS, fake, plotAt }) => {
  const T = '#stack [data-pane="0"] [data-table]';
  const x = (i) => Math.fround(Math.sin((i / 1000) * 0.05) + 0.3 * Math.sin((i / 1000) * 1.7));
  const N = 200000;
  let over = 0;
  let under = 0;
  for (let i = 0; i < N; i++) {
    if (x(i) > 1.2) over++;
    if (x(i) < -1.2) under++;
  }
  const front = () => p.$eval('#wsTabs .wstab[aria-selected=true]', (t) => Number(t.dataset.tab));
  const tabMenu = async () => p.click(`#wsTabs .wstab[data-tab="${await front()}"] .tm`);
  const masks = () => fake(() => Object.fromEntries(window.__tlmFake.masks));
  const prefixes = (m) => [...new Set(Object.keys(m).map((k) => k.split(':')[0]))].sort();
  /** Cursors on a chart of the tab in front open Measure: its sample count between them, asked as tab `tab`, and the
   *  counts of samples over 1.2 and under -1.2 there. */
  const measured = async (tab) => {
    await fake(() => (window.__tlmFake.tabsAsked = []));
    await p.evaluate(() => document.activeElement?.blur());
    if ((await p.evaluate(() => window.__tlmApp.mode())) !== 'cursor') await p.keyboard.press('c');
    for (const at of [0.2, 0.8]) {
      const xy = await plotAt(1, at);
      await p.mouse.click(xy.x, xy.y);
    }
    await until((t) => window.__tlmFake.tabsAsked.includes(`stats:${t}`) && !document.getElementById('measure').hidden, tab);
    await p.waitForTimeout(400);
    const c = await p.evaluate(() => window.__tlmApp.cursors());
    const [ta, tb] = [BigInt(c.A), BigInt(c.B)].sort((x, y) => (x < y ? -1 : 1));
    const a = Math.ceil(Number(ta - T0) / 1e6);
    const b = Math.ceil(Number(tb + 1n - T0) / 1e6) - 1;
    let [hi, lo] = [0, 0];
    for (let i = a; i <= b; i++) {
      if (x(i) > 1.2) hi++;
      if (x(i) < -1.2) lo++;
    }
    return { text: await text('#measure'), hi, lo };
  };
  const samples = (t) => Number((/Samples\s*([\d,.\s]+)/.exec(t)?.[1] ?? '').replace(/\D/g, ''));

  // tab 1: a table keeping c0 > 1.2, applied to the charts
  await p.hover('#stack [data-pane="0"] .phead');
  await p.click('#stack [data-pane="0"] [data-vmenu]');
  await p.click('.viewmenu [data-vm="table"]');
  await until(() => !!document.querySelector('[data-table] [data-tstat]'));
  await p.fill(`${T} [data-filter="c0"]`, '> 1.2');
  await until(() => !!document.querySelector('[data-table] [data-tfilt]'));
  await p.click(`${T} [data-fapply]`);
  check('tab 1 masks the file', await until(() => window.__tlmFake.masks.size === 1));
  const one = await front();
  check('the mask is its tab\'s', Object.keys(await masks())[0] === `${one}:0`, await masks());
  // it becomes a workspace tab, saved with its filter and Apply
  await tabMenu();
  await p.click('.tabmenu [data-ws="saveas"]');
  await p.fill('#wsName', 'Highs');
  await p.press('#wsName', 'Enter');
  await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Highs');
  const ws = (await settingsLS()).workspaces?.find((w) => w.name === 'Highs');
  check("the layout keeps the tab's filter and Apply", ws?.panes[0].filters?.['c:accel_x'] === '> 1.2' && ws.panes[0].tfilt?.apply === true, ws?.panes[0]);

  // tab 2: the same file in its own tab, its table keeping c0 < -1.2
  await fake((f) => (window.__tlmFake.pick = f), A);
  await p.keyboard.press('ControlOrMeta+o');
  await until(() => document.querySelectorAll('#wsTabs .wstab').length === 2);
  const two = await front();
  check('a second tab on the file', two !== one, [one, two]);
  await until(() => !!document.querySelector(`${T} [data-filter="c0"]`));
  await p.fill(`${T} [data-filter="c0"]`, '< -1.2');
  if (!(await p.isChecked(`${T} [data-fapply]`))) await p.click(`${T} [data-fapply]`);
  check(
    'both tabs hold their masks at the same time',
    await until(([a, b, na, nb]) => window.__tlmFake.masks.get(`${a}:0`) === na && window.__tlmFake.masks.get(`${b}:0`) === nb, [one, two, N - over, N - under]),
    await masks(),
  );
  check('no other mask', JSON.stringify(prefixes(await masks())) === JSON.stringify([String(one), String(two)].sort()), await masks());
  check("tab 2's chip counts its own", await until((n) => document.querySelector('[data-fchip]')?.textContent.includes(n), `${(N - under).toLocaleString()} rows hidden`), await text('[data-fchip]'));

  // every request names the tab it is for
  const m2 = await measured(two);
  check("tab 2's Measure counts only what its filter keeps", m2.lo > 0 && samples(m2.text) === m2.lo, [samples(m2.text), m2]);
  const asked = await fake(() => [...new Set(window.__tlmFake.tabsAsked)]);
  check('its views, values and stats name tab 2', ['view', 'values_at', 'stats'].every((c) => asked.includes(`${c}:${two}`)) && asked.every((a) => a.endsWith(`:${two}`)), asked);
  const marks = await fake(() => window.__tlmFake.marksAsked.at(-1));
  check('and its marks', marks?.tab === two, marks);

  // back to tab 1: its mask was kept while it was behind, and its Measure is its own
  await p.click(`#wsTabs .wstab[data-tab="${one}"] .nm`);
  await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Highs');
  check("tab 2's mask stays while tab 1 is in front", (await masks())[`${two}:0`] === N - under, await masks());
  const m1 = await measured(one);
  check("tab 1's Measure counts only what its filter keeps", m1.hi > 0 && samples(m1.text) === m1.hi, [samples(m1.text), m1]);
  check('...and asks as tab 1', await fake((one) => window.__tlmFake.tabsAsked.every((a) => a.endsWith(`:${one}`)) && window.__tlmFake.tabsAsked.length > 0, one));
  check("tab 1's chip counts its own", await until((n) => document.querySelector('[data-fchip]')?.textContent.includes(n), `${(N - over).toLocaleString()} rows hidden`), await text('[data-fchip]'));

  // a spectrogram is its tab's too: the same channel, place and view in both, each without the rows its own table hides
  const spectrogram = async (tab) => {
    await p.hover('#stack [data-pane="1"] .phead');
    await p.click('#stack [data-pane="1"] [data-vmenu]');
    await p.click('.viewmenu [data-vm="spectrogram"]');
    return until((t) => document.querySelector('#stack [data-pane="1"] [data-specline]')?.dataset.state === 'shown' && window.__tlmFake.spectrograms.at(-1)?.tab === t, tab);
  };
  check("tab 1's spectrogram is asked for as tab 1", await spectrogram(one), await fake(() => window.__tlmFake.spectrograms.at(-1)));
  await p.click(`#wsTabs .wstab[data-tab="${two}"] .nm`);
  check("tab 2's as tab 2", await spectrogram(two), await fake(() => window.__tlmFake.spectrograms.at(-1)));
  await p.click(`#wsTabs .wstab[data-tab="${one}"] .nm`);
  check('back in tab 1 its own is asked for again, not shown from tab 2', await until((t) => window.__tlmFake.spectrograms.at(-1)?.tab === t, one), await fake(() => window.__tlmFake.spectrograms.map((s) => s.tab)));

  // closing tab 2 drops its masks; tab 1's stays
  await p.click(`#wsTabs .wstab[data-tab="${two}"] .nm`, { button: 'middle' });
  check('a closed tab takes its masks with it', await until(([a]) => window.__tlmFake.masks.size === 1 && window.__tlmFake.masks.has(`${a}:0`), [one]), await masks());

  // the chip's × in tab 1 takes only tab 1's back
  await p.click('[data-fchip] button');
  check('× lifts the mask', await until(() => window.__tlmFake.masks.size === 0 && !document.querySelector('[data-fchip]')), await masks());
});
