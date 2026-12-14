// A shortcut pressed while the window starts: the shell is up before the app's code has loaded and bound the keys. ⌘O
// pressed in that gap was lost (Linux CI, Dec 13: t_resetreal and t_exportreal saw no Open); it is held and runs once
// the app is in, once.
import { run } from './lib.js';

run('startkeys', async ({ p, check, fake, until, wait }) => {
  await p.waitForSelector('#wsTabs');
  check('the shell is up while the app is held back', !(await p.evaluate(() => !!window.__tlmApp)));
  await fake((d) => (window.__tlmFake.pick = d), '/data/b.tlm');
  await p.keyboard.press('ControlOrMeta+o');
  await wait(300);
  check('nothing opens before the app is in', (await p.evaluate(() => document.querySelectorAll('#wsTabs .wstab').length)) === 0);
  await p.evaluate(() => window.__tlmReleaseStart());
  check('⌘O pressed while the window started opens the file once the app is in', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'b.tlm', null, 10000));
  await wait(400);
  check('once', (await fake(() => window.__tlmFake.openedWith.filter((o) => o.path === '/data/b.tlm').length)) === 1);
  await fake((d) => (window.__tlmFake.pick = d), '/data/c.tlm');
  await p.keyboard.press('ControlOrMeta+o');
  check('and a shortcut after the start runs at once, as before', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'c.tlm'));
}, { files: { '/data/b.tlm': {}, '/data/c.tlm': {} }, launch: null, ready: false, setup: () => (window.__tlmHoldStart = new Promise((r) => (window.__tlmReleaseStart = r))) });
