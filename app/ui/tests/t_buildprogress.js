// A tab of several files and its files' build progress (rc.4, found with test plan 6.2's stuck "Reading 0%"): the
// tab follows its first file's own build while the core's build of the tab waits for it, and ends when the tab is read;
// progress the core sends before group_set's reply is the tab's, not lost.
import { run } from './lib.js';

run(
  'buildprogress',
  async ({ p, check, until, fake, text }) => {
    const app = (f, a) => p.evaluate(([f, a]) => window.__tlmApp[f](a), [f, a]);
    const front = () => p.evaluate(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent);

    // a file being read, then a second (already read) added to its tab
    await fake(() => window.__tlmFake.drop(['/data/a.tlm']));
    await until(() => window.__tlmApp.building() !== null);
    await fake(() => window.__tlmFake.build('/data/a.tlm', 0.25));
    check('(the first file is a quarter read)', await until(() => window.__tlmApp.building()?.done === 50000), await app('building'));
    await app('addToTab', '/data/b.tlm');
    check('(a tab of two files)', await until(() => /a.*b|\+/.test(document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent ?? '') && document.querySelectorAll('#stack [data-pane]').length > 0), await front());
    // the core's build of the tab waits for a.tlm and says nothing meanwhile: the tab takes a.tlm's own progress, counted over
    // both files (a 200,000 of 300,000 samples)
    await fake(() => window.__tlmFake.build('/data/a.tlm', 0.75));
    check('the tab follows its first file\'s own progress, over both files', await until(() => window.__tlmApp.building()?.done === 150000 && window.__tlmApp.building()?.total === 300000), await app('building'));
    await fake(() => window.__tlmFake.build('/data/a.tlm', 1));
    check('read to the end: no hatching, no "Reading" left', await until(() => window.__tlmApp.building() === null && !/Reading/.test(document.querySelector('#status')?.textContent ?? '')), [await app('building'), await p.$eval('#status', (e) => e.textContent)]);

    // progress the core sends before group_set's reply (the files were read by then) ends the tab's reading too
    await fake(() => {
      window.__tlmFake.groupReadByReply = true;
      window.__tlmFake.files['/data/c.tlm'] = { built: false, samples: 100000 };
    });
    await fake(() => window.__tlmFake.drop(['/data/c.tlm']));
    await until(() => /c\.tlm/.test(document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent ?? '') && window.__tlmApp.building() !== null);
    await fake(() => window.__tlmFake.build('/data/c.tlm', 0.5));
    await until(() => window.__tlmApp.building()?.done === 50000);
    await app('addToTab', '/data/b.tlm');
    check('progress that came before the reply is the tab\'s: no hatching, no "Reading" left', await until(() => window.__tlmApp.building() === null && !/Reading/.test(document.querySelector('#status')?.textContent ?? '')), [await app('building'), await p.$eval('#status', (e) => e.textContent)]);

    // a built file whose "0 of n" came before its reply (browser-only mode reads a file whole before it answers): the
    // reply's built is the last word (rc.4 browser plan A1.2–A1.4: "Reading 0%" stayed on every file it opened)
    await fake(() => (window.__tlmFake.files['/data/d.tlm'] = { zeroFirst: true, samples: 50000 }));
    await fake(() => window.__tlmFake.drop(['/data/d.tlm']));
    await until(() => /d\.tlm/.test(document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent ?? ''));
    check('a built file\'s reply outweighs the "0 of n" that came before it: no "Reading" left', await until(() => window.__tlmApp.building() === null && !/Reading/.test(document.querySelector('#status')?.textContent ?? '')), [await app('building'), await p.$eval('#status', (e) => e.textContent)]);
  },
  {
    files: { '/data/a.tlm': { built: false }, '/data/b.tlm': { samples: 100000 } },
    launch: null,
    // the status bar, where "Reading n%" shows
    settings: { showPerf: true },
  },
);
