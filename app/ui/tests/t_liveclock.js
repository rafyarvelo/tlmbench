// A device that resets its clock (owner, Dec 1): the recording keeps the times as written, and the core starts the live
// view's next part, so following jumps to the device's new time. The tab says "The device's clock went back" once per
// jump (the core's `clock_resets` count growing), not on every poll. The fake core stands in for tlmbench-live (its own
// tests: tests::a_clock_reset_jumps_the_view_and_keeps_the_file, tests_cov's time watch).
import { run } from './lib.js';

const TCP = 'tcp://127.0.0.1:9300';

run('liveclock', async ({ p, check, text, fake, until }) => {
  await fake((e) => (window.__tlmFake.sources[e] = { channels: ['rpm', 'temp'], rate: 100, already: 5 }), TCP);
  await p.click('[data-rail="live"]');
  await p.click('#liveDlg [data-kind="tcp"]');
  await p.fill('#lvHost', '127.0.0.1');
  await p.fill('#lvPortNo', '9300');
  await p.fill('#lvDesc', '/data/frames.toml');
  await p.click('#lvConnect');
  await until(() => document.querySelectorAll('[data-live-tab]').length === 1);
  const notes = () => p.evaluate(() => window.__tlmApp.clockNotes());
  await p.waitForTimeout(400);
  check('no note while the clock runs on', (await notes()) === 0 && !/clock went back/.test((await p.$('#wsNote')) ? await text('#wsNote') : ''));
  await fake((e) => (window.__tlmFake.clockResets = { [e]: 1 }), TCP);
  check("a reset says so: The device's clock went back", await until(() => /The device's clock went back/.test(document.querySelector('#wsNote .txt')?.textContent ?? '')));
  await p.waitForTimeout(400);
  check('...once, however often the tab polls', (await notes()) === 1, await notes());
  await fake((e) => (window.__tlmFake.clockResets = { [e]: 2 }), TCP);
  check('another reset says so again', await until(() => window.__tlmApp.clockNotes() === 2));
  await p.waitForTimeout(300);
  check('...once', (await notes()) === 2, await notes());
});
