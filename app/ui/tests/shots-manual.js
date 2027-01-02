// The User Manual's screenshots (one per `<!-- shot: id — … -->` in docs/manual): the built UI with the fake core, over files
// shaped like tools/testdata/make.py's flights (altitude, speed, battery_v, temp; 60 s at 100 Hz), the same every run.
// Called by shots.js: `node shots.js OUTDIR --manual [id ...]`. Every scene writes OUTDIR/<id>.png, light (the manual is
// printed), and OUTDIR/<id>-dark.png where `dark: true`. `OUTDIR/manual-images.txt` lists which chapter uses which image.
import { open } from './lib.js';
import { spawn, spawnSync } from 'node:child_process';
import { createReadStream, existsSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '../../..');

/** make.py's flight: the same channels, units, length and rate (the fake core draws the waveforms). */
const FLIGHT = { channels: ['altitude', 'speed', 'battery_v', 'temp'], units: ['m', 'm/s', 'V', '°C'], samples: 6000, rate: 100 };
const DIR = '/home/you/flights';
const FILES = {
  [`${DIR}/flight-1.csv`]: FLIGHT,
  [`${DIR}/flight-2.csv`]: FLIGHT,
  [`${DIR}/flight-bad.csv`]: FLIGHT,
  [`${DIR}/flight-gap.csv`]: FLIGHT,
};
const WIDE = { width: 1440, height: 800 };

const hoverHead = async (p, i) => {
  await p.hover(`#stack [data-pane="${i}"] .phead`);
};
const viewMenu = async (p, i, vm) => {
  await hoverHead(p, i);
  await p.click(`#stack [data-pane="${i}"] [data-vmenu]`);
  if (vm) await p.click(`.viewmenu [data-vm="${vm}"]`);
};
/** Opens the folder in Explorer and flight-1 in a tab. */
const withFolder = async (p) => {
  await p.evaluate((d) => (window.__tlmFake.pickFolder = d), DIR);
  await p.click('#exFolder');
  await p.dblclick('#explorer .row.file[data-path$="flight-1.csv"]');
  await p.waitForTimeout(900);
};
/** A numbered badge on each element: the labelled shots (the numbers are explained in the chapter's text). */
const badges = (p, items) =>
  p.evaluate((items) => {
    items.forEach(([sel, label, where], n) => {
      const e = document.querySelector(sel);
      if (!e) return;
      const r = e.getBoundingClientRect();
      const b = document.createElement('div');
      b.textContent = label ?? String(n + 1);
      const [dx, dy] = where ?? [4, 4];
      b.style.cssText = `position:fixed;z-index:99999;left:${r.left + dx}px;top:${r.top + dy}px;min-width:20px;height:20px;padding:0 6px;border-radius:10px;background:#d4351c;color:#fff;font:600 12px/20px system-ui;text-align:center;box-shadow:0 1px 4px #0006;pointer-events:none`;
      document.body.appendChild(b);
    });
  }, items);
const park = (p) => p.mouse.move(5, 780);

export const scenes = [];
const scene = (id, o, fn) => scenes.push({ id, o, fn });

scene('start-page', { dark: true, launch: null, viewport: WIDE }, async (p) => {
  await withFolder(p);
  for (const f of ['flight-bad', 'flight-gap']) {
    await p.evaluate((x) => (window.__tlmFake.pick = x), `${DIR}/${f}.csv`);
    await p.click('#b-start');
    await p.click('[data-start="open"] >> visible=true');
    await p.waitForTimeout(500);
  }
  await p.click('#b-start');
  await p.waitForSelector('.start.overlay');
  await p.waitForTimeout(400);
});
scene('first-look', { dark: true, viewport: WIDE }, async (p) => {
  await park(p);
});
scene('window-parts', { dark: true, viewport: WIDE }, async (p) => {
  await withFolder(p);
  await p.click('[data-rail="measure"]');
  await p.waitForTimeout(500);
  await park(p);
  await badges(p, [['[data-rail="settings"]', '1', [14, 44]], ['#explorer', '2', [140, 260]], ['#wsTabs', '3', [150, 24]], ['#spanTxt', '4', [70, 26]], ['#stack', '5', [500, 150]], ['.ovplot', '6', [300, -26]], ['#measure', '7', [120, 300]]]);
});
scene('explorer', { viewport: WIDE }, async (p) => {
  await withFolder(p);
  await p.click('#explorer .row.file[data-path$="flight-1.csv"]').catch(() => {});
  await park(p);
});
scene('panes-grid', { viewport: WIDE }, async (p) => {
  await park(p);
});
scene('top-bar', { dark: true, viewport: WIDE, clip: { x: 0, y: 0, width: 1440, height: 76 } }, async (p) => {
  await park(p);
  await badges(p, [['#wsTabs', '1', [60, 34]], ['#rangeTxt', '2', [60, 34]], ['#m-box', '3', [8, 34]], ['#b-clear', '4', [8, 34]], ['[data-allmode="chart"]', '5', [8, 34]], ['#b-export', '6', [2, 34]], ['#b-more', '7', [2, 34]]]);
});
scene('pointer-values', { viewport: WIDE }, async (p) => {
  const r = await p.evaluate(() => { const b = document.querySelectorAll('#stack section.pane .plot')[1].getBoundingClientRect(); return { x: b.left + 60 + (b.width - 76) * 0.45, y: b.top + b.height / 2 }; });
  await p.mouse.move(r.x, r.y);
  await p.waitForTimeout(500);
});
scene('cursors-measure', { viewport: WIDE }, async (p) => {
  await p.click('#m-cursor');
  for (const f of [0.3, 0.62]) {
    const c = await p.evaluate((f) => { const r = document.querySelectorAll('#stack section.pane .plot')[0].getBoundingClientRect(); return { x: r.left + 60 + (r.width - 76) * f, y: r.top + r.height / 2 }; }, f);
    await p.mouse.click(c.x, c.y);
  }
  await p.click('[data-rail="measure"]').catch(() => {});
  await p.waitForTimeout(500);
  await park(p);
});
scene('table-pane', { viewport: WIDE }, async (p) => {
  await viewMenu(p, 2, 'table');
  await p.waitForTimeout(700);
  await p.fill('#stack [data-pane="2"] [data-table] input[placeholder^="e.g."]', '> 1.5');
  await p.waitForSelector('#stack [data-pane="2"] [data-tfilt]');
  await p.click('#stack [data-pane="2"] [data-fapply]');
  await p.waitForTimeout(700);
  await park(p);
});
scene('table-summary', { viewport: WIDE }, async (p) => {
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1] }, { channels: [0, 1, 2, 3], mode: 'table' }]));
  await p.waitForSelector('#stack [data-pane="1"] [data-table] [data-row]');
  await p.click('#stack [data-pane="1"] [data-summary]');
  for (const k of ['on', 'file', 'median', 'p95']) await p.click(`[data-ts="${k}"]`);
  await p.waitForFunction(() => /\d/.test(document.querySelector('[data-sumcell="p95:3"]')?.textContent ?? '') && !document.querySelector('[data-sumprog]'));
  await p.keyboard.press('Escape');
  await p.click('#stack [data-pane="1"] [data-sumcell="max:3"] button');
  await p.waitForSelector('.summenu [data-sm="check"]');
  await p.waitForTimeout(400);
});
scene('transport', { viewport: WIDE }, async (p) => {
  await p.click('#b-play');
  await p.waitForTimeout(1500);
  await park(p);
});


// ---- shared fixtures for the dialogs ----
const BENCH = {
  schema: 1, name: 'Bench records', files: [], endian: 'little', header_size: 0, record_size: 12,
  time: { source: 'field', field: 't', unit: 'us' },
  fields: [
    { name: 't', type: 'u32', offset: 0 }, { name: 'altitude', type: 'f32', offset: 4, unit: 'm' },
    { name: 'battery', type: 'i16', offset: 8, unit: 'V', scale: 0.001 }, { name: 'armed', type: 'u8', offset: 10 },
  ],
};
/** make.py's flight-limits check set. */
const LIMITS = {
  schema: 1, name: 'Flight limits', runs_on_any_file: true, info_groups: [],
  check: [
    { name: 'Battery above 12 V', kind: 'check', group: 'Power', expect: 'battery_v > 12', severity: 'fail', grace: 0, settle: 0, enabled: true },
    { name: 'Temperature under 50', kind: 'check', group: 'Thermal', expect: 'temp < 50', severity: 'warn', grace: 0, settle: 0, enabled: true },
  ],
};
const RULES = {
  schema: 1, name: 'Event rules', runs_on_any_file: true, info_groups: [],
  check: [
    { name: 'Low battery', kind: 'rule', group: 'Alarm', expect: 'battery_v < 12.5', category: 'alarm', severity: 'fail', grace: 2, settle: 0, enabled: true },
  ],
};
const day = (d) => String(BigInt(Date.UTC(2026, 10, d)) * 1000000n);
const folder = async (p) => {
  await p.evaluate((d) => (window.__tlmFake.pickFolder = d), DIR);
  await p.click('#exFolder');
  await p.waitForTimeout(500);
};

scene('import-dialog', { launch: null, viewport: WIDE, files: { ...FILES, [`${DIR}/flight-new.csv`]: FLIGHT } }, async (p) => {
  await p.evaluate((d) => window.__tlmFake.csv(`${d}/flight-new.csv`, ['time', 'altitude', 'speed', 'battery_v', 'temp'], { unit: 's', rate: 100, units: { altitude: 'm', speed: 'm/s', battery_v: 'V', temp: '°C' }, rows: 6000 }), DIR);
  await folder(p);
  await p.dblclick('#explorer .row.file[data-path$="flight-new.csv"]');
  await p.waitForSelector('#importDlg');
  await p.waitForTimeout(500);
});
scene('descriptor-form', { launch: null, viewport: { width: 1440, height: 1300 } }, async (p) => {
  await p.evaluate(([d, bench]) => {
    const f = window.__tlmFake;
    const out = new Uint8Array(12 * 400);
    const dv = new DataView(out.buffer);
    for (let i = 0; i < 400; i++) { const t = i / 1000; dv.setUint32(i * 12, Math.round(t * 1e6), true); dv.setFloat32(i * 12 + 4, 120 + 80 * Math.sin(t / 9), true); dv.setInt16(i * 12 + 8, 12600 - 40 * t, true); out[i * 12 + 10] = t > 5 ? 1 : 0; }
    f.bin(`${d}/other/bench.bin`, { bytes: out, spec: { channels: ['altitude', 'battery', 'armed'], samples: 60000, rate: 1000 } });
    f.decoders['bench-records'] = bench;
  }, [DIR, BENCH]);
  await p.evaluate((d) => (window.__tlmFake.pickFolder = `${d}/other`), DIR);
  await p.click('#exFolder');
  await p.dblclick('#explorer .row.file[data-path$="bench.bin"]');
  await p.waitForSelector('#dscDlg');
  await p.selectOption('#dscPick', '/cache/decoders/bench-records.toml');
  await p.addStyleTag({ content: '.dscdlg{max-height:none!important}' });
  await p.waitForTimeout(800);
});
scene('export-data', { viewport: WIDE }, async (p) => {
  await p.click('#b-export');
  await p.click('.exportmenu [data-xm="data"]');
  await p.waitForSelector('#exportDlg');
  await p.waitForTimeout(500);
});
scene('connect-dialog', { launch: null, viewport: WIDE }, async (p) => {
  await p.click('[data-rail="live"]');
  await p.waitForSelector('#liveDlg, #lvHost, #lvPort');
  await p.click('#liveDlg [data-kind="udp"]').catch(() => {});
  await p.waitForTimeout(500);
});
scene('events-panel', { viewport: WIDE }, async (p) => {
  await p.click('[data-rail="events"]');
  await p.click('#m-cursor');
  for (const f of [0.25, 0.4]) { const c = await p.evaluate((f) => { const r = document.querySelectorAll('#stack section.pane .plot')[0].getBoundingClientRect(); return { x: r.left + 60 + (r.width - 76) * f, y: r.top + r.height / 2 }; }, f); await p.mouse.click(c.x, c.y); }
  await p.click('#evMarker');
  await p.fill('#eventsPanel [data-evf="name"]', 'Liftoff');
  await p.dispatchEvent('#eventsPanel [data-evf="name"]', 'change');
  await p.click('#eventsPanel [data-evdone]');
  await p.click('#evRange');
  await p.waitForTimeout(500);
});
/** A bench run with a vibration channel, sampled fast enough to have frequencies to show. */
const MOTOR = { viewport: WIDE, files: { [`${DIR}/motor-run.csv`]: { channels: ['vibration', 'rpm'], units: ['g', 'rpm'], samples: 120000, rate: 2000 } }, launch: `${DIR}/motor-run.csv` };
const spectrogram = async (p) => {
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [0], mode: 'spectrogram', h: 340 }]));
  await p.waitForSelector('#stack [data-pane="1"] [data-specline][data-state="shown"]');
};
scene('spectrogram-pane', MOTOR, async (p) => {
  await spectrogram(p);
  const r = await p.evaluate(() => { const b = document.querySelector('#stack [data-pane="1"] .plot').getBoundingClientRect(); return { x: b.left + 60 + (b.width - 76) * 0.55, y: b.top + 4 + (b.height - 30) * 0.57 }; });
  await p.mouse.move(r.x, r.y);
  await p.waitForTimeout(500);
});
scene('spectrogram-settings', MOTOR, async (p) => {
  await spectrogram(p);
  await hoverHead(p, 1);
  await p.click('#stack [data-pane="1"] [data-pmenu]');
  await p.click('.panemenu [data-pm="axes"]');
  await p.waitForSelector('.axdlg [data-sp="window"]');
  await p.waitForTimeout(400);
});
scene('event-note', { viewport: WIDE, open: { setup: (fake) => {
  const at = (sec) => String(1767225600000000000n + BigInt(sec) * 1_000_000_000n);
  fake.events['/home/you/flights/flight-1.csv'] = [
    { id: 'a', name: 'Liftoff', start: at(8), duration: '0', category: 'mode', source: 'user', channels: [] },
    { id: 'b', name: 'Battery sag', start: at(27), duration: '0', category: 'alarm', source: 'user', channels: ['battery_v'], note: 'Dropped to 10.9 V in the climb, back within two seconds.\nSame pack as last week. Check its cells before the next flight.' },
    { id: 'c', name: 'Gusts', start: at(41), duration: '6000000000', category: 'mode', source: 'shared', by: 'Ana', channels: [], note: 'Wind from the west, about 9 m/s.' },
  ];
} } }, async (p) => {
  await p.click('[data-rail="events"]');
  await p.click('#eventsPanel [data-evnote="b"]');
  const x = await p.evaluate(() => { const v = window.__tlmApp.view(); const el = document.querySelector('#stack [data-pane="1"] .plot'); const r = el.getBoundingClientRect(); const [l, w] = [window.__tlmApp.gutter().px, parseFloat(el.style.getPropertyValue('--pr'))]; return { x: r.left + l + ((r.width - l - w) * Number(1767225627000000000n - BigInt(v.t0))) / Number(BigInt(v.t1) - BigInt(v.t0)), y: r.top + r.height / 2 }; });
  await p.mouse.move(x.x + 30, x.y);
  await p.mouse.move(x.x, x.y);
  await p.waitForSelector('#evTip');
  await p.waitForTimeout(300);
});
scene('check-editor', { viewport: WIDE, open: { setup: (f, [a, b]) => { f.checkSets = [a, b]; }, setupArg: [LIMITS, RULES] } }, async (p) => {
  await p.click('[data-rail="checks"]');
  await p.waitForSelector('#checksBody');
  await p.click('#checksBody [data-cedit="Flight limits"]');
  await p.waitForSelector('#recDlg');
  await p.locator('#recDlg [data-xm]').nth(1).click();
  await p.click('#recDlg [data-kaddr]');
  await p.waitForTimeout(600);
});
const REPORT = { viewport: WIDE, open: { setupArg: [LIMITS, DIR, [day(1), day(2), day(3), day(4)]], setup: (f, [SET, DIR, days]) => {
  f.checkSets = [SET];
  f.checkOutcomes = {};
  const names = ['flight-1', 'flight-2', 'flight-bad', 'flight-gap'];
  f.checkFileTimes = Object.fromEntries(names.map((n, i) => [`${DIR}/${n}.csv`, days[i]]));
  f.checkFileOutcomes = {
    [`${DIR}/flight-1.csv`]: { 'Battery above 12 V': { value: 13.1 }, 'Temperature under 50': { value: 33.8 } },
    [`${DIR}/flight-2.csv`]: { 'Battery above 12 V': { value: 13.0 }, 'Temperature under 50': { value: 34.2 } },
    [`${DIR}/flight-bad.csv`]: { 'Battery above 12 V': { verdict: 'fail', runs: [[40, 50]], value: 11.4 }, 'Temperature under 50': { verdict: 'warn', runs: [[30, 35]], value: 52 } },
    [`${DIR}/flight-gap.csv`]: { 'Battery above 12 V': { value: 12.9 }, 'Temperature under 50': { value: 35.1 } },
  };
} } };
const reportTab = async (p) => {
  await folder(p);
  await p.click('[data-rail="checks"]');
  await p.click('#checksBody [data-cfolder]');
  await p.waitForSelector('#reportTab');
  await p.click('#reportTab [data-frun]');
  await p.waitForFunction(() => document.querySelector('#reportTab [data-frun]')?.textContent === 'Run again', null, { timeout: 10000 });
};
scene('report-tab', REPORT, async (p) => {
  await reportTab(p);
  await p.click('#reportTab [data-ftab="report"]');
  await p.waitForTimeout(600);
});
scene('report-menu', { ...REPORT, clip: { x: 640, y: 0, width: 800, height: 500 } }, async (p) => {
  await reportTab(p);
  await p.click('#reportTab [data-freport]');
  await p.waitForSelector('.reportmenu');
  await p.waitForTimeout(400);
});
// nine flights alike, one with a hot battery and one cut short
const NUMS = (i, hot) => {
  const w = (n) => ((i * 37 + n * 11) % 9) / 10;
  return {
    altitude: { min: 0.2 + w(1), max: 119.4 + w(2), mean: 71.6 + w(3) },
    battery_v: { min: 12.8 + w(4) / 5, max: 16.6 + w(5) / 10, mean: 14.7 + w(6) / 5 },
    temp: { min: 23.8 + w(7), max: 34.1 + w(8) + hot, mean: 29.2 + w(9) + hot / 4 },
  };
};
const FLIGHTS = Object.fromEntries(Array.from({ length: 9 }, (_, i) => [`${DIR}/flight-${i + 1}.csv`, { ...FLIGHT, seconds: i === 7 ? 21 : 60 + (i % 4) / 2, start: Date.UTC(2026, 9, 5 + i, 9, 12 * i), nums: NUMS(i, i === 4 ? 18.4 : 0) }]));
scene('file-stats', { viewport: WIDE, files: FLIGHTS }, async (p) => {
  await folder(p);
  await p.click('#wsTabNew');
  await p.click('.addmenu [data-newstats="folder"]');
  await p.waitForFunction(() => document.querySelector('#statsTab [data-sopen]'));
  await p.waitForFunction(() => !document.querySelector('#statsTab [data-sstop]') && !document.querySelector('#statsTab [data-swhy]'), null, { timeout: 10000 });
  await p.click('#statsTab [data-spick="channels"]');
  for (const c of ['altitude', 'speed', 'battery_v', 'temp']) if ((await p.$eval(`.statsmenu [data-spickch="${c}"]`, (e) => e.getAttribute('aria-checked'))) !== String(c !== 'speed')) await p.click(`.statsmenu [data-spickch="${c}"]`);
  await p.keyboard.press('Escape');
  await p.waitForFunction(() => /2 stand out/.test(document.querySelector('#statsTab [data-ssaid]')?.textContent ?? ''), null, { timeout: 10000 });
  await park(p);
  await p.waitForTimeout(400);
});
scene('settings-all', { viewport: WIDE }, async (p) => {
  await p.click('#b-settings');
  await p.click('#setPanel [data-sv="all"]').catch(() => {});
  await p.waitForTimeout(500);
});
scene('reset-app', { viewport: WIDE }, async (p) => {
  await p.click('#b-settings');
  await p.click('#setResetApp');
  await p.waitForSelector('#resetDlg');
  await p.waitForTimeout(300);
});
scene('channel-editor', { viewport: WIDE }, async (p) => {
  await p.click('#explorer .row.chan[data-ch="0"]', { button: 'right' });
  await p.click('.menu [data-cm="display"]');
  await p.waitForSelector('#chEditor');
  await p.waitForTimeout(300);
});
scene('derive-dialog', { viewport: WIDE }, async (p) => {
  await p.click('#exDerive');
  await p.waitForSelector('#deriveDlg');
  await p.waitForTimeout(500);
});
scene('share-dialog', { viewport: WIDE, open: { setupArg: [DIR], setup: (f, [d]) => {
  f.pickFolder = d;
  f.cfgRows = [
    { kind: 'views', key: 'views/altitude-and-battery.tlmview.json', name: 'Altitude and battery', state: 'new', detail: null },
    { kind: 'checks', key: 'checks/flight-limits.toml', name: 'Flight limits', state: 'changed', detail: null },
    { kind: 'recipes', key: 'recipes/power.toml', name: 'Power', state: 'same', detail: null },
    { kind: 'events', key: 'events/flight-1-csv.toml', name: 'flight-1.csv', state: 'changed', detail: '1 of yours not shared, 2 of theirs not yours' },
    { kind: 'categories', key: 'categories.toml', name: 'Event categories', state: 'folder', detail: null },
    { kind: 'widgets', key: 'widgets/level-bar', name: 'Level bar (code)', state: 'folder', detail: null },
  ];
  f.cfgRecipes = ['Power'];
} } }, async (p) => {
  await p.click('#exFolder');
  await p.waitForTimeout(400);
  await p.click('#exFolder');
  await p.click('.exmenu [data-ex="share"]');
  await p.waitForSelector('#shareDlg');
  await p.waitForTimeout(500);
});
/** A payload plugin that reads a definition file and asks for a calibration table and settings, as Settings lists it. */
const MESSAGES = {
  path: '/home/you/plugins/messages.wasm',
  file: 'messages.wasm',
  folder: null,
  tier: 'wasm',
  kind: 'payload',
  name: 'messages',
  version: '1.2.0',
  description: 'Messages in pieces, read as a definition file says',
  files: [],
  shared: false,
  status: { state: 'loaded' },
  choice_key: 'messages',
  needs: {
    files: [
      { id: 'companion', name: '*.msgdef', label: 'Message definition', required: true },
      { id: 'table', name: '', label: 'Calibration table', required: false },
    ],
    settings: [
      { key: 'gain', label: 'Gain', help: 'Multiplies every raw value', kind: 'number', default: '1' },
      { key: 'hold', label: 'Hold values between messages', help: 'Off: a channel has a value only where its own message came', kind: 'toggle', default: 'true' },
      { key: 'bus', label: 'Bus', help: null, kind: 'choice', choices: ['A', 'B'], default: 'A' },
      { key: 'operator', label: 'Operator', help: null, kind: 'text', default: '', personal: true },
    ],
  },
  choice: { settings: { gain: '2.5', bus: 'B' }, files: { table: '/home/you/calibration/bench-3.csv' } },
};
const withMessages = { setupArg: [DIR, MESSAGES], setup: (f, [d, plugin]) => {
  f.pickFolder = d;
  f.pluginFiles = [plugin];
  f.plugins = [plugin];
  f.cfgRows = [
    { kind: 'decoders', key: 'decoders/bench-messages.toml', name: 'Bench messages', state: 'same', detail: null },
    { kind: 'channels', key: 'channels.toml', name: 'Channels', state: 'changed', detail: null },
    { kind: 'plugin-settings', key: 'plugin-settings/messages.toml', name: 'messages', state: 'new', detail: 'bus B, gain 2.5, hold true' },
  ];
} };
scene('plugin-settings', { viewport: WIDE, open: withMessages }, async (p) => {
  await withFolder(p);
  await p.click('#b-settings');
  await p.waitForSelector('[data-plugask="messages.wasm"]');
  await p.$eval('[data-plugin="messages.wasm"]', (e) => e.scrollIntoView({ block: 'start' }));
  await p.waitForTimeout(400);
});
scene('share-plugin-settings', { viewport: WIDE, open: withMessages }, async (p) => {
  await withFolder(p);
  await p.click('#b-settings');
  await p.click('[data-plugask="messages.wasm"] [data-plugshare]');
  await p.waitForSelector('[data-share-row^="plugin-settings"] select');
  await p.selectOption('[data-share-row^="plugin-settings"] select', 'share');
  await p.waitForTimeout(400);
});
scene('shortcuts-menu', { viewport: WIDE }, async (p) => {
  await p.click('#b-more');
  await p.waitForTimeout(400);
});
scene('browser-access', { viewport: WIDE }, async (p) => {
  await p.click('#b-settings');
  await p.click('#browserOn').catch(() => {});
  await p.waitForTimeout(500);
});


// ---- slots, alignment, widgets, tabs ----
const twoFiles = async (p) => {
  await p.evaluate((d) => (window.__tlmFake.pickFolder = d), DIR);
  await p.click('#exFolder');
  await p.dblclick('#explorer .row.file[data-path$="flight-1.csv"]');
  await p.waitForTimeout(700);
  await p.click('#explorer .row.file[data-path$="flight-2.csv"]');
  await p.click('#explorer .row.file.sel', { button: 'right' });
  await p.click('.filemenu [data-fm="add"]');
  await p.waitForTimeout(800);
};
scene('slots', { launch: null, viewport: WIDE }, async (p) => {
  await twoFiles(p);
  await p.click('#explorer .row.chan[data-ch="4"] .box');
  await park(p);
});
scene('alignment-section', { launch: null, viewport: { width: 1440, height: 900 } }, async (p) => {
  await twoFiles(p);
  await p.click('#explorer .row.chan[data-ch="4"] .box');
  await p.evaluate(() => (window.__tlmFake.alignResults.xcorr = { knots: [['0', '-3330000000']], residuals: [['1000000000', 420000], ['9000000000', -310000], ['17000000000', 150000], ['25000000000', -90000]], quality: 0.97, note: 'Matched on altitude: −3.33 s, r = 0.97', channel: 'altitude' }));
  await p.click('#explorer .row.slot[data-slot="2"]');
  await p.selectOption('[data-falign="2"]', 'xcorr');
  await p.waitForTimeout(900);
  await park(p);
});
const gaugePane = async (p) => {
  await p.focus('#explorer .row.chan[data-ch="0"]').catch(() => {});
  await p.keyboard.press('ControlOrMeta+a');
  await p.click('#selBar [data-sel="chart"]');
  const idx = (await p.locator('#stack section.pane').count()) - 1;
  await viewMenu(p, idx, 'gauges');
  await p.waitForTimeout(800);
  return idx;
};
const LEVEL = { id: 'sw_levelbar', name: 'Level bar (code)', shared: '.tlmbench/widgets/level-bar', by: 'j.kim', code: `{\n  build(el, info) { el.innerHTML = '<b class="t"></b><i class="n"></i>'; el.querySelector('.n').textContent = info.name; },\n  update(el, x) { el.querySelector('.t').textContent = x.txt; }\n}` };
scene('trust-widget', { viewport: WIDE, open: { settings: { customWidgets: [LEVEL], trustedWidgetSources: [] } } }, async (p) => {
  await gaugePane(p);
  const card = '#stack [data-gw="battery_v"]';
  await p.hover(card);
  await p.click(`${card} [data-gwt]`);
  await p.click('.widgetmenu [data-wt="yourlist"]');
  await p.click('.widgetmenu [data-wt="sw_levelbar"]');
  await p.waitForTimeout(500);
  await p.click(`${card} [data-trustw]`);
  await p.waitForSelector('#trustDlg');
  await p.click('#trustDlg summary');
  await p.waitForTimeout(400);
});
scene('widget-editor', { viewport: { width: 1440, height: 900 } }, async (p) => {
  await gaugePane(p);
  const card = '#stack [data-gw="battery_v"]';
  await p.hover(card);
  await p.click(`${card} [data-gwt]`);
  await p.click('.widgetmenu [data-wt="yourlist"]');
  await p.waitForSelector('#widgetDlg');
  await p.waitForTimeout(300);
  await p.waitForTimeout(500);
});
scene('tab-strip', { viewport: WIDE }, async (p) => {
  await p.evaluate((d) => (window.__tlmFake.pickFolder = d), DIR);
  await p.click('[data-rail="layouts"]');
  await p.click('#lyNew');
  await p.fill('#lyName', 'Altitude and battery');
  await p.press('#lyName', 'Enter');
  await p.waitForTimeout(500);
  await p.click('#addPane').catch(() => {});
  await p.click('#wsTabs .wstab:first-child').catch(() => {});
  await p.click('#wsTabs .wstab:first-child', { button: 'right' }).catch(() => {});
  await p.waitForTimeout(400);
});


// one Gauges pane with six widgets, each at a value that looks like its channel; battery_v is below its warn limit
const GAUGES = { altitude: { type: 'arc', min: 0, max: 200 }, speed: { type: 'ring', min: 0, max: 40 }, battery_v: { type: 'bar', min: 12, max: 17 }, temp: { type: 'tank', min: 0, max: 80 }, armed: { type: 'state' }, heading: { type: 'compass' } };
const GAUGE_FILE = { channels: ['altitude', 'speed', 'battery_v', 'temp', 'armed', 'heading'], units: ['m', 'm/s', 'V', '°C', 'flag', 'deg'], labels: { armed: ['Disarmed', 'Armed'] }, samples: 6000, rate: 100 };
scene('gauges-pane', { viewport: { width: 1440, height: 560 }, files: { [`${DIR}/flight-1.csv`]: GAUGE_FILE }, open: { settings: { limits: { battery_v: { wl: 14.4, al: 13.6 } } } } }, async (p) => {
  await p.evaluate((widgets) => {
    // samples of 10 ms, the view's end is what the cards read
    Object.assign(window.__tlmFake.frameValue, { altitude: (i) => 130 + 32 * Math.sin(i / 1500), speed: (i) => 21 + 7 * Math.sin(i / 1100), battery_v: (i) => 16.4 - i / 2700, temp: (i) => 28 + i / 260, armed: () => 1, heading: () => 72 });
    window.__tlmApp.setPanes([{ channels: [0, 1, 2, 3, 4, 5], widgets }]);
  }, GAUGES);
  // from the menu, as a person does: the app then learns every channel's decimals, which the hook above doesn't ask for
  await viewMenu(p, 0, 'gauges');
  await park(p);
  // the picture is right only with all six, one of them in warn colour, and temp in its own three decimals
  await p.waitForFunction((widgets) => {
    const cards = [...document.querySelectorAll('#stack [data-gw]')];
    return cards.length === 6 && cards.every((c) => c.dataset.gtype === widgets[c.dataset.gw].type) && cards.filter((c) => c.classList.contains('warn')).map((c) => c.dataset.gw).join() === 'battery_v' && /51\.073(?!\d)/.test(cards.find((c) => c.dataset.gw === 'temp').textContent);
  }, GAUGES);
  await p.waitForTimeout(500);
});


// ---- scenes that are not the fake core: real builds over make.py's files, composites, a terminal ----
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.json': 'application/json', '.woff2': 'font/woff2' };
const serve = (dir) => new Promise((res) => {
  const srv = http.createServer((q, r) => {
    const f = join(dir, decodeURIComponent(new URL(q.url, 'http://x').pathname));
    if (!f.startsWith(dir) || !existsSync(f) || statSync(f).isDirectory()) return r.writeHead(404).end();
    r.writeHead(200, { 'content-type': TYPES[extname(f)] ?? 'application/octet-stream' });
    createReadStream(f).pipe(r);
  });
  srv.listen(0, '127.0.0.1', () => res(srv));
});
let testdata = null;
/** make.py's files, written once per run. */
const td = () => {
  if (!testdata) {
    testdata = mkdtempSync(join(tmpdir(), 'tlm-manual-shots-'));
    spawnSync('python3', [join(ROOT, 'tools/testdata/make.py'), join(testdata, 'td')], { stdio: 'ignore' });
  }
  return join(testdata, 'td');
};
/** Pictures in one page (a row or a column), as one PNG. */
const compose = async (file, pngs, { column = false, pad = 14, bg = '#e8ebef' } = {}) => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1700, height: 1000 } });
  await p.setContent(`<body style="margin:0;background:${bg}"><div id=c style="display:inline-flex;flex-direction:${column ? 'column' : 'row'};gap:${pad}px;padding:${pad}px;align-items:flex-start">${pngs.map((x) => `<img style="border:1px solid #9aa4af;border-radius:8px;display:block" src="data:image/png;base64,${x.toString('base64')}">`).join('')}</div></body>`);
  await p.locator('#c').screenshot({ path: file });
  await b.close();
};
const custom = (id, fn) => scenes.push({ id, custom: fn, o: {} });

custom('viewer-unlock', async (out) => {
  const CLI = join(ROOT, 'target/release/tlmbench');
  const VIEWER = join(ROOT, 'app/viewer/dist');
  if (!existsSync(CLI) || !existsSync(join(VIEWER, 'index.html'))) throw new Error('needs just viewer and the release CLI');
  const flights = join(td(), 'flights');
  const site = join(testdata, 'site');
  const r = spawnSync(CLI, ['export', 'html', join(flights, 'flight-bad.csv'), '--layout', 'Altitude and battery', '--checks', 'Flight limits', '--config', join(flights, '.tlmbench'), '--cache', join(testdata, 'cache'), '--viewer', VIEWER, '--out', site], { encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`export failed: ${r.stderr}`);
  const srv = await serve(site);
  const b = await chromium.launch();
  const p = await (await b.newContext({ viewport: { width: 1100, height: 520 }, colorScheme: 'light' })).newPage();
  await p.goto(`http://127.0.0.1:${srv.address().port}/index.html`);
  await p.waitForFunction(() => window.__tlmViewerLoaded === true, null, { timeout: 20000 });
  await p.mouse.move(5, 500);
  const head = { x: 0, y: 0, width: 1100, height: 46 };
  const locked = await p.screenshot({ clip: head });
  await p.click('#b-lock');
  await p.mouse.move(5, 500);
  await p.waitForTimeout(400);
  const unlocked = await p.screenshot({ clip: head });
  await b.close();
  srv.close();
  await compose(join(out, 'viewer-unlock.png'), [locked, unlocked], { column: true });
});
/** Browser-only mode with make.py's flights as its folder (their `.tlmbench/` too: their checks, and the files `shared` names), one flight open: `fn` takes
 *  the picture. */
const browserFlights = async (name, fn, shared = []) => {
  const SITE = join(ROOT, 'app/browser/dist');
  if (!existsSync(join(SITE, 'tlmbench_web.wasm'))) throw new Error('needs just viewer (app/browser/dist)');
  const flights = join(td(), 'flights');
  const files = Object.fromEntries(['flight-1.csv', 'flight-2.csv', 'flight-bad.csv', 'flight-gap.csv', '.tlmbench/checks/flight-limits.toml', ...shared].map((n) => [n, readFileSync(join(flights, n), 'utf8')]));
  const srv = await serve(SITE);
  const b = await chromium.launch();
  const p = await (await b.newContext({ viewport: { width: 1280, height: 720 }, colorScheme: 'light' })).newPage();
  p.setDefaultTimeout(20000);
  await p.addInitScript(() => {
    window.showDirectoryPicker = async () => {
      const root = await navigator.storage.getDirectory();
      const dir = await root.getDirectoryHandle('flights', { create: true });
      for (const [path, t] of Object.entries(window.__files)) {
        const at = path.split('/');
        let d = dir;
        for (const n of at.slice(0, -1)) d = await d.getDirectoryHandle(n, { create: true });
        const w = await (await d.getFileHandle(at.at(-1), { create: true })).createWritable();
        await w.write(t);
        await w.close();
      }
      return dir;
    };
  });
  await p.goto(`http://127.0.0.1:${srv.address().port}/index.html`, { waitUntil: 'domcontentloaded' });
  await p.evaluate((f) => (window.__files = f), files);
  await p.click('#startPage [data-start="folder"]');
  await p.waitForSelector(`#explorer .row.file[data-path$="${name}"]`);
  await p.dblclick(`#explorer .row.file[data-path$="${name}"]`);
  // a CSV seen for the first time asks how to read it, as in the app (D-brow-12): as detected
  await p.waitForSelector('#impGo');
  await p.click('#impGo');
  await p.waitForFunction(() => document.querySelectorAll('#stack section.pane').length > 0);
  await p.waitForTimeout(1500);
  await fn(p);
  await b.close();
  srv.close();
};
custom('browser-folder', (out) =>
  browserFlights('flight-1.csv', async (p) => {
    await p.mouse.move(5, 700);
    await p.screenshot({ path: join(out, 'browser-folder.png') });
  }));
custom('browser-checks', (out) =>
  browserFlights('flight-bad.csv', async (p) => {
    await p.click('[data-rail="checks"]');
    await p.waitForSelector('#checksBody .crow.v-fail');
    await p.mouse.move(5, 700);
    await p.waitForTimeout(500);
    await p.screenshot({ path: join(out, 'browser-checks.png') });
  }));
custom('browser-layouts', (out) =>
  browserFlights('flight-1.csv', async (p) => {
    // a layout of your own beside the one the folder shares
    await p.click('[data-rail="layouts"]');
    await p.click('#lySave');
    await p.fill('#lyName', 'Climb');
    await p.press('#lyName', 'Enter');
    await p.waitForSelector('[data-lopen="Climb"]');
    await p.mouse.move(5, 700);
    await p.waitForTimeout(500);
    await p.screenshot({ path: join(out, 'browser-layouts.png') });
  }, ['.tlmbench/views/altitude-and-battery.tlmview.json']));
custom('browser-together', (out) =>
  browserFlights('flight-1.csv', async (p) => {
    await p.click('#explorer .row.file[data-path$="flight-2.csv"]', { button: 'right' });
    await p.click('.filemenu [data-fm="add"]');
    await p.waitForSelector('#explorer .row.slot[data-slot="2"]');
    await p.click('#explorer .row.slot[data-slot="2"]');
    await p.waitForSelector('.align[data-align="2"]');
    // file 2's copy of what the first pane shows, over file 1's
    await p.click('#stack [data-pane="0"] .chip', { button: 'right' });
    await p.click('.chanmenu [data-cm="every"]');
    await p.mouse.move(5, 700);
    await p.waitForTimeout(1500);
    await p.screenshot({ path: join(out, 'browser-together.png') });
  }));
custom('browser-events', (out) =>
  browserFlights('flight-1.csv', async (p) => {
    // a marker of yours beside the two the folder shares
    await p.evaluate(() => {
      const t = BigInt(window.__tlmApp.eventList()[0].start) + 10000000000n;
      window.__tlmApp.setCursor('A', String(t));
    });
    await p.click('[data-rail="events"]');
    await p.click('#evMarker');
    await p.fill('#eventsPanel [data-evf="name"]', 'Level off');
    await p.dispatchEvent('#eventsPanel [data-evf="name"]', 'change');
    await p.click('#eventsPanel [data-evdone]');
    await p.mouse.move(5, 700);
    await p.waitForTimeout(500);
    await p.screenshot({ path: join(out, 'browser-events.png') });
  }, ['.tlmbench/events/flight-1.toml']));
custom('browser-report', (out) =>
  browserFlights('flight-1.csv', async (p) => {
    await p.click('[data-rail="checks"]');
    await p.click('#checksBody [data-cfolder]');
    await p.click('#reportTab [data-frun]');
    await p.waitForFunction(() => document.querySelector('#reportTab [data-frun]')?.textContent === 'Run again');
    await p.mouse.move(5, 700);
    await p.waitForTimeout(500);
    await p.screenshot({ path: join(out, 'browser-report.png') });
  }));
custom('python-show', async (out) => {
  const venv = process.env.TLMBENCH_VENV || join(ROOT, '.venv');
  const PY = [join(venv, 'bin/python'), join(venv, 'Scripts/python.exe')].find(existsSync);
  if (!PY) throw new Error('needs the Python package (just test) built after just viewer');
  // the cell as a reader types it, over what a notebook is given for it, in a page that looks like one
  const cell = 'import tlmbench\n\nrec = tlmbench.open("flight-1.csv")\nrec.show(["altitude", "battery_v"], height=520)';
  const script = 'import sys, tlmbench\nrec = tlmbench.open("flight-1.csv")\nprint(rec.show(["altitude", "battery_v"], height=520, browser=False)._repr_html_(), flush=True)\nsys.stdin.read()';
  const run = spawn(PY, ['-c', script], { cwd: join(td(), 'flights'), env: { ...process.env, TLMBENCH_CACHE: join(testdata, 'cache') } });
  let shown = '';
  let err = '';
  run.stderr.on('data', (d) => (err += d));
  await new Promise((res) => {
    run.stdout.on('data', (d) => (shown += d).includes('\n') && res());
    run.on('close', res);
  });
  if (!shown) throw new Error(`show failed: ${err}`);
  const b = await chromium.launch();
  const p = await (await b.newContext({ viewport: { width: 1100, height: 760 }, colorScheme: 'light' })).newPage();
  const mono = 'font:13px/1.5 ui-monospace,Menlo,Consolas,monospace';
  await p.setContent(`<body style="margin:0;background:#fff;font-family:system-ui"><div id=c style="padding:14px"><div style="display:flex;gap:10px"><span style="${mono};color:#307fc1;padding-top:9px">[1]:</span><pre style="flex:1;margin:0;padding:9px 12px;border:1px solid #dcdfe3;background:#f7f8fa;${mono}">${cell}</pre></div><div style="margin:10px 0 0 42px">${shown}</div></div></body>`);
  const frame = await (await p.waitForSelector('iframe')).contentFrame();
  await frame.waitForFunction(() => window.__tlmViewerLoaded === true, null, { timeout: 20000 });
  await p.waitForTimeout(500);
  await p.locator('#c').screenshot({ path: join(out, 'python-show.png') });
  await b.close();
  run.stdin.end();
});
custom('windows-two', async (out) => {
  const shots = [];
  for (const [w, view] of [[0, 'chart'], [1, 'table']]) {
    const { b, p, server } = await open({ files: FILES, launch: `${DIR}/flight-1.csv`, colorScheme: 'light', viewport: { width: 820, height: 640 }, wait: 1200 });
    if (view === 'table') await viewMenu(p, 2, 'table');
    await p.click('[data-rail="explorer"]').catch(() => {});
    await park(p);
    await p.waitForTimeout(500);
    shots.push(await p.screenshot());
    await b.close();
    server.close();
  }
  await compose(join(out, 'windows-two.png'), shots);
});
custom('cli-check', async (out) => {
  const CLI = join(ROOT, 'target/release/tlmbench');
  if (!existsSync(CLI)) throw new Error('needs the release CLI (cargo build --release -p tlmbench)');
  td();
  const args = ['check', 'flights/flight-bad.csv', 'flights/flight-1.csv', '--set', 'Flight limits', '--config', 'flights/.tlmbench', '--cache', join(testdata, 'cache')];
  const r = spawnSync(CLI, args, { cwd: td(), encoding: 'utf8' });
  const esc = (t) => t.replace(/&/g, '&amp;').replace(/</g, '&lt;');
  const cmd = 'tlmbench check flights/flight-bad.csv flights/flight-1.csv --set "Flight limits" --config flights/.tlmbench';
  const body = r.stdout.replace(/(Fail)/g, '<b style="color:#ff7b72">$1</b>').replace(/(Warn)/g, '<b style="color:#e3b341">$1</b>').replace(/(Pass)/g, '<b style="color:#56d364">$1</b>');
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1000, height: 400 } });
  await p.setContent(`<body style="margin:0;background:#e8ebef"><pre id=t style="display:inline-block;margin:14px;padding:16px 20px;border-radius:10px;background:#0d1117;color:#e6edf3;font:13px/1.55 ui-monospace,Menlo,Consolas,monospace;box-shadow:0 1px 6px #0004"><span style="color:#8b949e">$</span> ${esc(cmd)}\n${body.replace(/&/g, '&amp;').replace(/&amp;lt;/g, '&lt;')}<span style="color:#8b949e">$</span> echo $?\n${r.status}\n</pre></body>`);
  await p.locator('#t').screenshot({ path: join(out, 'cli-check.png') });
  await b.close();
});

// a page of the printable report, as the CLI writes it (the app's is the same); pdftoppm (Poppler) makes the picture
custom('check-report', async (out) => {
  const CLI = join(ROOT, 'target/release/tlmbench');
  if (!existsSync(CLI)) throw new Error('needs the release CLI (cargo build --release -p tlmbench)');
  td();
  const pdf = join(testdata, 'report.pdf');
  spawnSync(CLI, ['check', 'flight-bad.csv', '--set', 'Flight limits', '--cache', join(testdata, 'cache'), '--pdf', pdf], { cwd: join(td(), 'flights') });
  const r = spawnSync('pdftoppm', ['-r', '110', '-png', '-singlefile', pdf, join(out, 'check-report')], { encoding: 'utf8' });
  if (r.error || r.status) throw new Error(`needs pdftoppm (Poppler): ${r.error?.message ?? r.stderr}`);
});

/** Runs the scenes (all, or the ids given) into `out`. */
export async function manualShots(out, ids) {
  for (const s of scenes) {
    if (ids.length && !ids.includes(s.id)) continue;
    if (s.custom) {
      try {
        await s.custom(out);
        console.log(`${s.id}.png`);
      } catch (e) {
        console.log(`${s.id}: FAILED ${String(e.message || e).split('\n')[0]}`);
        process.exitCode = 1;
      }
      continue;
    }
    for (const scheme of s.o.dark ? ['light', 'dark'] : ['light']) {
      const { b, p, server, errs } = await open({ files: s.o.files ?? FILES, launch: s.o.launch === undefined ? `${DIR}/flight-1.csv` : s.o.launch, colorScheme: scheme, viewport: s.o.viewport ?? WIDE, wait: 1200, ...(s.o.open ?? {}) });
      p.setDefaultTimeout(8000);
      try {
        await s.fn(p, scheme);
        await p.waitForTimeout(300);
        const name = scheme === 'dark' ? `${s.id}-dark.png` : `${s.id}.png`;
        await p.screenshot({ path: join(out, name), ...(s.o.clip ? { clip: s.o.clip } : {}) });
        console.log(name, errs.length ? `(page errors: ${errs.slice(0, 2).join(' | ')})` : '');
      } catch (e) {
        console.log(`${s.id}: FAILED ${String(e.message || e).split('\n')[0]}`);
        await p.screenshot({ path: join(out, `fail-${s.id}.png`) }).catch(() => {});
        process.exitCode = 1;
      }
      await b.close();
      server.close();
    }
  }
  // which chapter uses which image (the list kept beside the images)
  const dir = join(ROOT, 'docs/manual');
  const rows = [];
  for (const f of readdirSync(dir).filter((x) => /^\d\d-.*\.md$/.test(x)).sort())
    for (const m of readFileSync(join(dir, f), 'utf8').matchAll(/!\[[^\]]*\]\(\.\.\/images\/manual\/([^)]+)\)/g)) rows.push(`| [${m[1]}](${m[1]}) | [${f}](../../manual/${f}) |`);
  writeFileSync(join(out, 'README.md'), `# Manual screenshots\n\nWritten by \`node app/ui/tests/shots.js OUTDIR --manual\` (\`app/ui/tests/shots-manual.js\`): the built UI over files shaped like \`tools/testdata/make.py\`'s flights, the real viewer, browser-only site and CLI over make.py's own files. The same data every time. Light, as the manual is printed. The gauges shot's file adds two channels (heading, armed) to the flight's four.\n\n| Image | Used by |\n| --- | --- |\n${rows.join('\n')}\n`);
  return existsSync(out);
}
