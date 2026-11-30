// Feedback for slow work (owner, Nov 30): a command to the core that takes over half a second says what it is doing
// under the top bar until it finishes, and a file being opened has a placeholder where its tab will be; quick work shows
// neither. `fake.slow` makes a command slow.
import { run } from './lib.js';

run('busy', async ({ p, check, until, fake, wait }) => {
  await until(() => document.querySelectorAll('#wsTabs .wstab').length === 1);
  // what shows while a file opens slowly
  await fake(() => {
    window.__tlmFake.slow = { open: 1400 };
    window.__seen = { place: 0, busy: 0 };
    new MutationObserver(() => {
      if (document.querySelector('[data-opening]')) window.__seen.place++;
      if (document.querySelector('#wsBusy')) window.__seen.busy++;
    }).observe(document.body, { subtree: true, childList: true });
  });
  await fake(() => window.__tlmFake.osOpen(['/data/b.tlm']));
  check('a file that takes a while has a placeholder where its tab will be', await until(() => document.querySelector('#wsTabs [data-opening]')?.textContent.includes('Opening b.tlm'), null, 1000));
  check('...and no busy line before half a second', !(await p.$('#wsBusy')));
  check('after half a second, the line says what it is doing', await until(() => /Opening b\.tlm…/.test(document.querySelector('#wsBusy')?.textContent ?? ''), null, 1500), await p.$eval('#wsBusy', (e) => e.textContent).catch(() => 'none'));
  check('when it opens, its tab replaces the placeholder and the line goes', await until(() => !document.querySelector('[data-opening]') && !document.querySelector('#wsBusy') && [...document.querySelectorAll('#wsTabs .wstab')].some((t) => /b\.tlm/.test(t.textContent)), null, 4000));

  // quick work shows neither
  await fake(() => { window.__tlmFake.slow = {}; window.__seen = { place: 0, busy: 0 }; });
  await fake(() => window.__tlmFake.osOpen(['/data/c.tlm']));
  await until(() => [...document.querySelectorAll('#wsTabs .wstab')].some((t) => /c\.tlm/.test(t.textContent)), null, 4000);
  await wait(700);
  check('a quick open shows no placeholder and no busy line', (await fake(() => window.__seen)).place === 0 && (await fake(() => window.__seen)).busy === 0, await fake(() => window.__seen));

  // any named command, not only opening: a zoom whose drawing is slow (the owner's 300 ms table, made slower)
  await fake(() => (window.__tlmFake.slow = { view: 900 }));
  await p.evaluate(() => { const v = window.__tlmApp.view(); const [a, b] = [BigInt(v.t0), BigInt(v.t1)]; window.__tlmApp.setView(String(a + (b - a) / 4n), String(a + (b - a) / 2n)); });
  const said = await until(() => document.querySelector('#wsBusy')?.textContent, null, 3000);
  check('a slow redraw says so too', /Drawing…/.test(said ?? ''), said);
  await fake(() => (window.__tlmFake.slow = {}));
  check('...and goes when it is drawn', await until(() => !document.querySelector('#wsBusy'), null, 4000));
}, { files: { '/data/a.tlm': {}, '/data/b.tlm': {}, '/data/c.tlm': {} }, launch: '/data/a.tlm' });
