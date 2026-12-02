// Starter charts, the default for a file opened for the first time (owner, Dec 2), stay light (design: the primary file; owner, Dec 2: starter charts of many channels seemed
// to cause a major delay). A grouped file: a pane for each of the first three groups, up to two channels of one unit each,
// never hundreds of channels in a pane (the wide file of t_wide). A file whose channels share no prefix: a pane for each of
// its first three channels, so a file of two channels shows both. Never more than six channels charted.
import { run } from './lib.js';

const N = 773;
const G = ['motor', 'battery', 'imu', 'gps', 'esc', 'thermal', 'aero', 'misc'];
const U = ['V', 'A', 'degC', 'rpm', 'm/s', 'Pa', 'deg'];
const channels = Array.from({ length: N }, (_, k) => `${G[k % 8]}.ch${String(k).padStart(3, '0')}`);
const units = Array.from({ length: N }, (_, k) => U[k % 7]);
const flat = ['altitude', 'speed', 'heading', 'pressure', 'voltage', 'current', 'temperature'];
const files = {
  '/data/wide.bin': { channels, units, samples: 9400, rate: 100 },
  '/data/flat.csv': { channels: flat, units: flat.map(() => 'V'), samples: 2000, rate: 100 },
  '/data/two.csv': { channels: ['altitude', 'speed'], samples: 2000, rate: 100 },
};

run('widestarter', async ({ p, check, until }) => {
  const shown = () => p.evaluate(() => [...document.querySelectorAll('#stack section.pane')].map((s) => [...s.querySelectorAll('.chip')].map((c) => Number(c.dataset.ch))));
  check('three panes', await until(() => document.querySelectorAll('#stack section.pane').length === 3, null, 15000));
  const panes = await shown();
  // groups in the file's order: motor (0, 8, ...), battery (1, 9, ...), imu (2, 10, ...); units repeat every 7 channels
  check('one per group for the first three groups, up to two channels of the first channel\'s unit', JSON.stringify(panes) === JSON.stringify([[0, 56], [1, 57], [2, 58]]), panes);
  check('...six channels charted at most', panes.flat().length <= 6, panes);

  const openTab = async (path) => {
    await p.evaluate((f) => window.__tlmApp.openPaths([f]), path);
    await until((f) => document.querySelector(`#wsTabs .wstab[aria-selected="true"]`)?.dataset.path === f, path, 8000);
    await until(() => document.querySelectorAll('#stack section.pane').length > 0, null, 8000);
    return shown();
  };
  const flatPanes = await openTab('/data/flat.csv');
  check('channels that share no prefix: a pane for each of the first three, one channel each', JSON.stringify(flatPanes) === JSON.stringify([[0], [1], [2]]), flatPanes);
  const twoPanes = await openTab('/data/two.csv');
  check('a file of two channels shows both, a pane each', JSON.stringify(twoPanes) === JSON.stringify([[0], [1]]), twoPanes);
}, { files, launch: '/data/wide.bin', appDefaults: true, wait: 1500 });
