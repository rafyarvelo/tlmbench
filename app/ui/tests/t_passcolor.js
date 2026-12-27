// The green of a check that passed reads in both themes (1.1.0's on-screen check: Pass in the Report tab was too pale in
// the light one, a colour no theme set): at least 4.5:1 against what is behind it, in the Report tab, the Rules & checks
// panel and a Checks pane.
import { run } from './lib.js';

const DIR = '/data/flights';
const CH = ['motor_rpm', 'battery_v'];
const files = { [`${DIR}/flight_0412.tlm`]: { channels: CH }, [`${DIR}/flight_0418.tlm`]: { channels: CH } };
const one = (name, group, expect) => ({ name, kind: 'check', group, expect, severity: 'fail', grace: 0, settle: 0, enabled: true });
const SET = { schema: 1, name: 'Flight acceptance', runs_on_any_file: true, info_groups: [], check: [one('RPM below 7500', 'Propulsion', 'motor_rpm < 7500'), one('Battery above 21 V', 'Power', 'battery_v > 21')] };

/** In the page: the lowest contrast of the elements `sel` finds against the colours painted behind them. */
const contrast = (sel) => {
  const c = document.createElement('canvas');
  c.width = c.height = 1;
  const g = c.getContext('2d', { willReadFrequently: true });
  const lum = ([r, gr, b]) => [r, gr, b].map((x) => ((x /= 255), x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4)).reduce((s, x, k) => s + x * [0.2126, 0.7152, 0.0722][k], 0);
  const paint = (colors) => {
    g.clearRect(0, 0, 1, 1);
    for (const x of colors) (g.fillStyle = x), g.fillRect(0, 0, 1, 1);
    return lum(g.getImageData(0, 0, 1, 1).data);
  };
  const found = [...document.querySelectorAll(sel)].filter((e) => e.getClientRects().length);
  const each = found.map((e) => {
    const behind = [];
    for (let x = e; x; x = x.parentElement) behind.unshift(getComputedStyle(x).backgroundColor);
    const [a, b] = [paint(behind), paint([...behind, getComputedStyle(e).color])].sort((x, y) => y - x);
    return Math.round(((a + 0.05) / (b + 0.05)) * 100) / 100;
  });
  return { n: each.length, least: Math.min(...each) };
};

run(
  'passcolor',
  async ({ p, check, until, fake, wait }) => {
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await until(() => document.querySelectorAll('#explorer .row.file').length === 2);
    await p.dblclick('#explorer .row.file');
    await until(() => document.querySelectorAll('#stack section.pane').length > 0);
    await p.click('[data-rail="checks"]');
    const inBoth = async (where, sel) => {
      await until((s) => !!document.querySelector(s), sel);
      for (const theme of ['light', 'dark']) {
        await p.evaluate((t) => window.__tlmSettings.set('theme', t), theme);
        await p.mouse.move(2, 600);
        await wait(300);
        const r = await p.evaluate(contrast, sel);
        check(`${where}, ${theme} theme: a pass reads (4.5:1 or more)`, r.n > 0 && r.least >= 4.5, r);
      }
    };
    await inBoth('the Rules & checks panel', '#checksBody .cv.pass');

    await p.click('#stack section.pane [data-vmenu]');
    await p.click('.viewmenu [data-vm="checks"]');
    await inBoth('a Checks pane', '#stack .cv.pass');

    await p.click('#checksBody [data-cfolder]');
    await until(() => !!document.querySelector('#reportTab [data-frun]'));
    await p.click('#reportTab [data-frun]');
    await until(() => document.querySelectorAll('#reportTab .cgrid tbody tr').length === 2 && document.querySelector('#reportTab [data-frun]').textContent === 'Run again', null, 10000);
    await inBoth('the Report tab', '#reportTab .cv.pass');
  },
  {
    files,
    launch: null,
    setupArg: SET,
    setup: (fake, SET) => {
      fake.checkSets = [SET];
      fake.checkOutcomes = { 'RPM below 7500': { verdict: 'pass' }, 'Battery above 21 V': { verdict: 'pass' } };
    },
  },
);
