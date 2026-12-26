// A saved layout keeps everything a pane has (its name, place, sizes, axes, table, gauges, X/Y and tiles), by channel
// name: opened on a recording whose channels are in another order it shows the same, saved again it is the same layout,
// and what the recording lacks is left out without losing it from the saved layout. A layout file may hold anything:
// values out of range don't reach the panes.
import { run } from './lib.js';

const FILE = '/data/run.tlm';
const names = ['roll', 'accel_x', 'speed', 'lon', 'lat', 'state'];
const FULL = {
  schema: 1,
  name: 'Everything',
  panes: [
    { channels: ['accel_x', 'roll'], name: 'Ride', h: 210, grow: 2, axis: { u0: { range: 'fixed', min: -4, max: 4, dec: 2, label: 'Accel' }, u1: { range: 'robust' } } },
    { channels: ['speed'], beside: true, view: 'stats', over: 'file' },
    { channels: ['roll'], under: true, view: 'values' },
    {
      channels: ['speed', 'accel_x', 'state'], view: 'both', tableH: 180,
      widths: { t: 140, 'c:speed': 90 },
      sort: [{ col: 'c:speed', desc: true }, { col: 't', desc: false }],
      filters: { 'c:accel_x': '> 0' },
      tfilt: { scope: 'file' },
      hide: ['state'],
      sum: { over: 'file', show: ['min', 'max'] },
    },
    { channels: ['speed', 'state'], view: 'gauges', widgets: { speed: { type: 'bar', lo: 0, hi: 200 } }, tileStat: { state: { show: 'max' } }, checkTiles: [{ set: 'Limits', check: 'Speed under 200' }] },
    { channels: ['lon', 'lat'], view: 'xy', x: 'lon', xyEqual: true, xyView: [-1, 1, -2, 2] },
  ],
};
/** What only another recording has, on the same panes. */
const FOREIGN = {
  schema: 1,
  name: 'Elsewhere',
  panes: [
    {
      channels: ['speed', 'gone_a', 'speed'], view: 'table', h: 5000, grow: -1, name: '   ',
      widths: { n: 50, 'c:gone_a': 70 },
      sort: [{ col: 'c:gone_a', desc: true }],
      filters: { 'c:gone_b': '> 1', t: '> 3' },
      hide: ['gone_c'],
      tileStat: { gone_a: { show: 'max' } },
      checkTiles: [{ set: 'Limits' }],
      colors: { speed: 3, accel_x: 99, gone_a: 2 },
      x: 'gone_a',
      over: 'yesterday',
    },
  ],
};

run(
  'layoutwhole',
  async ({ p, check, until, settingsLS, text }) => {
    const front = (n) => until((n) => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent.startsWith(n), n);
    const open = async (n) => {
      await p.click('#wsTabNew');
      await p.locator('.addmenu .mi', { hasText: n }).first().click();
      return front(n);
    };
    const ws = async (n) => (await settingsLS()).workspaces.find((w) => w.name === n);

    check('the layout opens', await open('Everything'));
    check('each pane in its place', await until(() => window.__tlmApp.layout().join() === 'row,beside,under,row,row,row'), await p.evaluate(() => window.__tlmApp.layout()));
    check('each in its view, its channels found by name', await p.evaluate(() => JSON.stringify([window.__tlmApp.modes(), window.__tlmApp.panes()])) === JSON.stringify([['chart', 'stats', 'values', 'both', 'gauges', 'xy'], [[1, 0], [2], [0], [2, 1, 5], [2, 5], [3, 4]]]), await p.evaluate(() => [window.__tlmApp.modes(), window.__tlmApp.panes()]));
    check('the pane\'s own name shows', /Ride/.test(await text('#stack [data-pane="0"] .phead')), await text('#stack [data-pane="0"] .phead'));
    check('its fixed axis is drawn', await until(() => { const a = window.__tlmApp.axes()[0]?.u0; return a?.min === -4 && a?.max === 4 && a?.label === 'Accel'; }), await p.evaluate(() => window.__tlmApp.axes()[0]));
    check('its height too', await until(() => +document.querySelector('#stack [data-pane="0"] .hgrip')?.getAttribute('aria-valuenow') === 210), await p.$eval('#stack [data-pane="0"] .hgrip', (g) => g.getAttribute('aria-valuenow')).catch(() => null));

    // saved under another name with nothing touched: the same layout, channel by channel
    await p.evaluate(() => window.__tlmApp.saveAs('Everything too'));
    check('Save as… writes it', await until(() => JSON.parse(localStorage.getItem('tlmbench.settings')).workspaces.some((w) => w.name === 'Everything too')));
    const again = (await ws('Everything too'))?.panes ?? [];
    const sorted = (v) => (Array.isArray(v) ? v.map(sorted) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : 1)).map(([k, x]) => [k, sorted(x)])) : v);
    FULL.panes.forEach((want, i) => {
      // the colours it drew with are added to a layout as it is saved
      const { colors, ...got } = again[i] ?? {};
      check(`pane ${i + 1} (${want.view ?? 'chart'}) comes back as it was saved`, JSON.stringify(sorted(got)) === JSON.stringify(sorted(want)), got);
      check(`...with a colour for ${want.channels.length === 1 ? 'its channel' : 'each of its channels'}`, want.channels.every((c) => colors?.[c] >= 1 && colors[c] <= 8), colors);
    });

    // a layout of another recording, and values no version of the app writes
    check('a layout naming channels this file lacks opens', await open('Elsewhere'));
    check('what is missing is named', await until(() => /run\.tlm has no channel gone_a: it stays out of "Elsewhere"/.test(document.querySelector('#wsNote .txt')?.textContent ?? '')), await text('#wsNote'));
    check('the channel it has is there once', JSON.stringify(await p.evaluate(() => window.__tlmApp.panes())) === '[[2]]', await p.evaluate(() => window.__tlmApp.panes()));
    await p.evaluate(() => window.__tlmApp.saveAs('Elsewhere here'));
    await until(() => JSON.parse(localStorage.getItem('tlmbench.settings')).workspaces.some((w) => w.name === 'Elsewhere here'));
    const kept = (await ws('Elsewhere here'))?.panes[0];
    check('what this file can\'t show, or no app would write, is not in what it saves', JSON.stringify(sorted(kept)) === JSON.stringify(sorted({ channels: ['speed'], view: 'table', h: 800, widths: { n: 50 }, filters: { t: '> 3' }, colors: { speed: 3 } })), kept);
    check('...and the layout it came from still has all it had', JSON.stringify((await ws('Elsewhere')).panes[0].channels) === JSON.stringify(FOREIGN.panes[0].channels), (await ws('Elsewhere')).panes[0]);
  },
  { files: { [FILE]: { channels: names, units: ['deg', 'g', 'm/s', 'deg', 'deg', ''] } }, launch: FILE, settings: { workspaces: [FULL, FOREIGN], layouts: { [FILE]: [{ channels: [0] }] } } },
);
