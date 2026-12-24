// A session of layout tabs comes back as it was (Dec 24: two tabs of one layout came back as one, each file only a layout
// showed got a tab of its own, and the order changed): the same layout on two files, a folder's view on two files, a layout
// deleted meanwhile (its file keeps a tab), and a session kept before sessions said which files had no tab of their own.
import { run } from './lib.js';

const DIR = '/data/runs';
const [A, B, C] = ['a', 'b', 'c'].map((n) => `${DIR}/${n}.tlm`);
const VIEW = { schema: 1, name: 'Review', by: 'a.chen', files: [{ path: 'a.tlm', slot: 1 }], panes: [{ channels: ['roll'] }, { channels: ['pitch'] }] };
const ws = [
  { path: A, name: 'Speed', at: 0 },
  { path: B, name: 'Speed', at: 2 },
  { path: A, name: 'Review', at: 3, shared: 'review.tlmview.json' },
  { path: B, name: 'Review', at: 4, shared: 'review.tlmview.json' },
  { path: C, name: 'Gone', at: 5 },
];

run(
  'layoutsession',
  async ({ p, check, until, settingsLS }) => {
    const tabs = () => p.$$eval('#wsTabs .wstab', (t) => t.map((x) => `${x.querySelector('.nm').textContent}@${(x.dataset.tip ?? '').split('/').pop()}${x.getAttribute('aria-selected') === 'true' ? '*' : ''}`));
    const are = (want) => until((w) => [...document.querySelectorAll('#wsTabs .wstab')].map((x) => `${x.querySelector('.nm').textContent}@${(x.dataset.tip ?? '').split('/').pop()}${x.getAttribute('aria-selected') === 'true' ? '*' : ''}`).join() === w, want.join(), 10000);
    const back = ['Speed@a.tlm*', 'b.tlm@b.tlm', 'Speed@b.tlm', 'Review@a.tlm', 'Review@b.tlm', 'c.tlm@c.tlm'];
    check('each layout tab is back on its file, in its place, with no tab of a file that had none', await are(back), await tabs());
    check('the one in front too, with its panes', await until(() => window.__tlmApp.panes().length === 1), await p.evaluate(() => window.__tlmApp.panes()));
    await p.locator('#wsTabs .wstab').nth(4).locator('.nm').click();
    check('the folder’s view on the other file has the view’s panes', await until(() => document.querySelector('#wsTabs [aria-selected=true]')?.dataset.tip?.endsWith('b.tlm') && window.__tlmApp.panes().length === 2), await tabs());
    const now = back.map((x) => x.replace('*', '')).map((x, k) => (k === 4 ? `${x}*` : x));
    await until((dir) => ({ ...JSON.parse(localStorage.getItem('tlmbench.settings') || '{}'), ...JSON.parse(localStorage.getItem('tlmbench.settings.window.main') || '{}') }).sessions?.[dir]?.activeWs === 'Review', DIR);
    const s = (await settingsLS()).sessions[DIR];
    check('the session says which file only layouts show', JSON.stringify(s.behind) === JSON.stringify([A]) && s.files.join() === [B, C, A].join() && s.ws.map((w) => w.at).join() === '0,2,3,4', s);
    await p.reload();
    check('and once more, as the app keeps it', await are(now), await tabs());

    // a session kept before: every file has its tab, as then
    await p.waitForTimeout(600);
    await p.addInitScript(() => {
      try {
        for (const k of ['tlmbench.settings', 'tlmbench.settings.window.main']) {
          const v = JSON.parse(localStorage.getItem(k) || 'null');
          for (const x of Object.values(v?.sessions ?? {})) delete x.behind;
          if (v) localStorage.setItem(k, JSON.stringify(v));
        }
      } catch {
        /* no storage here */
      }
    });
    await p.reload();
    check('an earlier version’s session opens as it did there, its layouts all back', await are(['Speed@a.tlm', 'b.tlm@b.tlm', 'Speed@b.tlm', 'Review@a.tlm', 'Review@b.tlm*', 'c.tlm@c.tlm', 'a.tlm@a.tlm']), await tabs());
  },
  {
    files: { [A]: {}, [B]: {}, [C]: {} },
    launch: null,
    setup: (fake, [dir, view]) => (fake.views[dir] = { 'review.tlmview.json': view }),
    setupArg: [DIR, VIEW],
    settings: {
      folder: DIR,
      showStart: false,
      workspaces: [{ schema: 1, name: 'Speed', panes: [{ channels: ['accel_x'] }] }],
      sessions: { [DIR]: { files: [B, A, C], behind: [A, C], active: A, activeWs: 'Speed', ws } },
    },
  },
);
