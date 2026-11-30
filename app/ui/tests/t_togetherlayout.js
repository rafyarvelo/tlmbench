// Files opened together into a new tab (owner, Nov 30, Windows): the first file's own remembered layout (a table) showed
// and then turned into the together layout. A new tab now shows "Opening N files together…" and no panes until every
// file is in, then the together layout; the first file's own layout stays as it was. `fake.slow` widens the window.
import { run } from './lib.js';

run('togetherlayout', async ({ p, check, until, fake, settingsLS }) => {
  await fake(() => {
    window.__tlmFake.slow = { group_set: 700, open: 300 };
    window.__seen = { table: 0, assembling: 0 };
    new MutationObserver(() => {
      if (document.querySelector('#stack [data-table]')) window.__seen.table++;
      if (document.querySelector('#assembling')) window.__seen.assembling++;
    }).observe(document.body, { subtree: true, childList: true });
  });
  // Explorer: the folder, both files picked, Open together
  await fake(() => (window.__tlmFake.pickFolder = '/data'));
  await p.click('#exFolder');
  await until(() => document.querySelectorAll('#explorer .row.file').length === 2);
  await p.click('#explorer .row.file[data-path="/data/a.tlm"]');
  await p.click('#explorer .row.file[data-path="/data/b.tlm"]', { modifiers: ['ControlOrMeta'] });
  await p.click('[data-fsel="together"]');
  check('while the files open, the panes say so', await until(() => /Opening 2 files together/.test(document.querySelector('#assembling')?.textContent ?? ''), null, 3000));
  check('then one tab with both files', await until(() => document.querySelectorAll('#wsTabs .wstab').length === 1 && (window.__tlmApp.panes() ?? []).length > 0 && !document.querySelector('#assembling'), null, 8000), await p.evaluate(() => window.__tlmApp.panes()));
  const seen = await fake(() => window.__seen);
  check('the first file\'s remembered table never showed', seen.table === 0, seen);
  check('...and its own layout is kept for when it opens alone', JSON.stringify((await settingsLS()).layouts?.['/data/a.tlm']) === JSON.stringify([{ channels: [0, 1], mode: 'table' }]), (await settingsLS()).layouts?.['/data/a.tlm']);
  await fake(() => (window.__tlmFake.slow = {}));
}, {
  files: { '/data/a.tlm': {}, '/data/b.tlm': {} },
  launch: null,
  settings: { layouts: { '/data/a.tlm': [{ channels: [0, 1], mode: 'table' }] } },
});
