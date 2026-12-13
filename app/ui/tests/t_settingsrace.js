// The settings every window shares, when windows save at the same moment (t_browser failed once on CI, run
// 48924702570): a window that starts while another saves a setting gets it, and its own startup save doesn't undo it;
// two windows saving different settings at once keep both.
import { run } from './lib.js';

run(
  'settingsrace',
  async ({ p, check, until, wait, fake }) => {
    const core = () => fake(() => JSON.parse(window.__tlmFake.sharedSettings ?? '{}'));
    const theme = () => p.evaluate(() => window.__tlmSettings.get('theme'));

    // set up below: another window saved theme light after this window read the settings, before it subscribed
    check('the other window saved before this one subscribed', await fake(() => !window.__tlmFake.beforeListen?.['settings-changed']));
    check('this window has the setting it missed', await until(() => window.__tlmSettings?.get('theme') === 'light'), await theme());
    await wait(500);
    check('and its startup save keeps it in the core', (await core()).theme === 'light', (await core()).theme);
    check('its own startup state is there too', !!(await core()).windows?.main, Object.keys((await core()).windows ?? {}));

    // two windows save different settings at once: the other window's save reaches the core, its event not yet here
    await fake(() => {
      const f = window.__tlmFake;
      f.sharedSettings = JSON.stringify({ ...JSON.parse(f.sharedSettings), zoomSpeed: 'fast' });
    });
    await p.evaluate(() => window.__tlmSettings.set('evChartsFollow', false));
    await wait(200);
    const c = await core();
    check('this window\'s save keeps the other window\'s setting', c.zoomSpeed === 'fast' && c.evChartsFollow === false, { zoomSpeed: c.zoomSpeed, evChartsFollow: c.evChartsFollow });
  },
  {
    setup: (fake) => {
      fake.sharedSettings = JSON.stringify({ theme: 'dark' });
      fake.beforeListen = { 'settings-changed': (f) => f.otherWindowSaved({ ...JSON.parse(f.sharedSettings), theme: 'light' }) };
    },
  },
);
