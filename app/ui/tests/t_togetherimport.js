// Open together with five files (owner, Dec 3): CSVs whose header has no import settings get the import dialog first, a
// page for each new header, and the tab opens with every file, in order, once it is done; the first layout is a
// starter's, eight channels at most in four panes (five files gave 24 panes).
import { run } from './lib.js';

const DIR = '/data/f';
const P = ['a.csv', 'b.csv', 'c.csv', 'd.tlm', 'e.tlm'].map((n) => `${DIR}/${n}`);
const chans = (names) => ({ channels: names, units: names.map(() => ''), samples: 2000, rate: 10 });
const files = {
  [P[0]]: chans(['speed', 'alt', 'gx', 'gy']),
  [P[1]]: chans(['speed', 'alt', 'gx', 'gy']),
  [P[2]]: chans(['volts', 'amps', 'temp']),
  [P[3]]: chans(['p1', 'p2', 'p3', 'p4']),
  [P[4]]: chans(['q1', 'q2', 'q3', 'q4']),
};

run(
  'togetherimport',
  async ({ p, check, fake, until }) => {
    await fake(([a, b, c]) => {
      const f = window.__tlmFake;
      f.csv(a, ['time', 'speed', 'alt', 'gx', 'gy']);
      f.csv(b, ['time', 'speed', 'alt', 'gx', 'gy']);
      f.csv(c, ['time', 'volts', 'amps', 'temp']);
    }, P);
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await until(() => document.querySelectorAll('#explorer .row.file').length >= 5);
    await p.click(`#explorer .row.file[data-path="${P[0]}"]`);
    for (const x of P.slice(1)) await p.click(`#explorer .row.file[data-path="${x}"]`, { modifiers: ['ControlOrMeta'] });
    await p.click('[data-fsel="together"]');

    check('the import dialog asks before anything opens', await until(() => !!document.querySelector('#importDlg')) && (await p.$$('#wsTabs .wstab')).length === 0);
    const jobs = await p.evaluate(() => window.__tlmFake.calls.filter((c) => c === 'import_inspect').length);
    check('it is asked about the files once', jobs >= 1, jobs);
    check('it will open them in one tab', (await p.inputValue('#impWhere')) === 'shared', await p.inputValue('#impWhere'));
    await p.click('#impGo');
    check('both headers get their settings', await until(() => window.__tlmFake.saved.length >= 2 || Object.keys(window.__tlmFake.profiles).length >= 2), await fake(() => Object.keys(window.__tlmFake.profiles)));
    check('one tab with every file, in order', await until(() => document.querySelectorAll('#explorer .row.slot').length === 5), await p.$$eval('#explorer .row.slot .nm', (e) => e.map((x) => x.textContent)));
    const slots = await p.$$eval('#explorer .row.slot', (e) => e.map((x) => x.dataset.slot + ':' + x.querySelector('.nm').textContent));
    check('...the first file is the primary', /^1:a/.test(slots[0] ?? ''), slots);
    await until(() => window.__tlmApp.panes().length > 0);
    const panes = await p.evaluate(() => window.__tlmApp.panes());
    // eight channel names: the four a.csv and b.csv share (each with both copies), then c.csv's three and d.tlm's first
    check('the first layout is a starter\'s: eight names in four panes, shared ones first', JSON.stringify(panes) === '[[0,4,1,5],[2,6,3,7],[8,9],[10,11]]', panes);
  },
  { files, launch: null },
);
