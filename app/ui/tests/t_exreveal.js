// Explorer: a folder shows in the system's file manager (Windows test plan note 1): right-click a folder row, or the
// folder header's menu, › Show in Finder (Show in File Explorer on Windows, Open in file manager on Linux). The app
// asks the core to reveal it (reveal_path); it runs nothing itself. Browser-only mode has no such item (t_browserfolder).
import { run } from './lib.js';

const DIR = '/data/flights';
const files = {
  [`${DIR}/2026-10-12/flight.tlm`]: {},
  [`${DIR}/bench/esc_bench.csv`]: { channels: ['rpm', 'temp'], units: ['rpm', '°C'] },
};
const WORD = /^(Show in Finder|Show in File Explorer|Open in file manager)$/;

run(
  'exreveal',
  async ({ p, check, fake, until }) => {
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    check('the folder is listed', await until(() => document.querySelectorAll('#explorer .row.dir').length === 2));

    await p.click('#explorer .row.dir[data-path$="bench"]', { button: 'right' });
    const items = await p.$$eval('.filemenu .mi', (e) => e.map((x) => x.textContent.trim()));
    check("a folder's right-click menu names the system's file manager", items.length === 1 && WORD.test(items[0]), items);
    check('…as this platform calls it', items[0] === ({ darwin: 'Show in Finder', win32: 'Show in File Explorer' }[process.platform] ?? 'Open in file manager'), items);
    check('the right-click left the folder as it was (still open)', (await p.getAttribute('#explorer .row.dir[data-path$="bench"]', 'aria-expanded')) === 'true');
    await p.click('.filemenu [data-dm="reveal"]');
    check('it shows that folder in the file manager', await until(() => (window.__tlmFake.revealedPaths ?? []).includes('/data/flights/bench')), await p.evaluate(() => window.__tlmFake.revealedPaths));
    check('the menu closed', !(await p.$('.filemenu')));

    await p.click('#exFolder');
    const hdr = await p.$$eval('.exmenu .mi', (e) => e.map((x) => x.textContent.trim()));
    check("the folder header's menu has it too", hdr.some((x) => WORD.test(x)), hdr);
    await p.click('.exmenu [data-ex="reveal"]');
    check('…for the folder Explorer shows', await until(() => (window.__tlmFake.revealedPaths ?? []).includes('/data/flights')), await p.evaluate(() => window.__tlmFake.revealedPaths));
  },
  { files },
);
