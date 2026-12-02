// Starter charts, when chosen, on a wide file (see t_wide): a pane for each of the first three groups, up to two channels
// of one unit each (design: the primary file), never hundreds of channels in a pane.
import { run } from './lib.js';

const N = 773;
const G = ['motor', 'battery', 'imu', 'gps', 'esc', 'thermal', 'aero', 'misc'];
const U = ['V', 'A', 'degC', 'rpm', 'm/s', 'Pa', 'deg'];
const channels = Array.from({ length: N }, (_, k) => `${G[k % 8]}.ch${String(k).padStart(3, '0')}`);
const units = Array.from({ length: N }, (_, k) => U[k % 7]);
const files = { '/data/wide.bin': { channels, units, samples: 9400, rate: 100 } };

run('widestarter', async ({ p, check, until }) => {
  check('three panes', await until(() => document.querySelectorAll('#stack section.pane').length === 3, null, 15000));
  const panes = await p.evaluate(() => [...document.querySelectorAll('#stack section.pane')].map((s) => [...s.querySelectorAll('.chip')].map((c) => Number(c.dataset.ch))));
  // groups in the file's order: motor (0, 8, ...), battery (1, 9, ...), imu (2, 10, ...); units repeat every 7 channels
  check('one per group for the first three groups, up to two channels of the first channel\'s unit', JSON.stringify(panes) === JSON.stringify([[0, 56], [1, 57], [2, 58]]), panes);
}, { files, settings: { fileOpenNew: 'starter' }, wait: 1500 });
