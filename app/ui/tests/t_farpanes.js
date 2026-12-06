// Panes off screen ask the core for nothing until scrolled near (owner, Dec 3: One pane each on 773 channels made 773
// views at once, ~5 s, where the same channels in one pane drew at once): a view asks for the panes on screen and about a
// screen away; scrolling down asks for the ones that came near, once.
import { run } from './lib.js';

const names = Array.from({ length: 60 }, (_, k) => `c${k}`);
run('farpanes', async ({ p, check, until, fake }) => {
  await p.evaluate((n) => window.__tlmApp.setPanes(Array.from({ length: n }, (_, k) => ({ channels: [k] }))), names.length);
  await fake(() => (window.__tlmFake.views = []));
  await p.evaluate(() => window.__tlmApp.setView('0', '2000000000'));
  await until(() => window.__tlmFake.views.length > 0, null, 5000);
  await p.waitForTimeout(500);
  const asked = await fake(() => [...new Set(window.__tlmFake.views.map((v) => v.id))]);
  check('a view asks for the panes near the screen, not all 60', asked.length > 0 && asked.length < 40 && asked.includes(0) && !asked.includes(59), asked);
  await fake(() => (window.__tlmFake.views = []));
  await p.evaluate(() => { const s = document.querySelector('#stack'); s.scrollTop = s.scrollHeight; });
  check('scrolling to the end asks for the panes that came near', await until(() => window.__tlmFake.views.some((v) => v.id === 59), null, 5000), await fake(() => window.__tlmFake.views.map((v) => v.id)));
  const n = await fake(() => window.__tlmFake.views.length);
  await p.evaluate(() => { const s = document.querySelector('#stack'); s.scrollTop -= 10; });
  await p.waitForTimeout(400);
  check('...and a small scroll among panes already asked for asks nothing more', (await fake(() => window.__tlmFake.views.length)) === n, await fake(() => window.__tlmFake.views.length));
}, { files: { '/data/many.tlm': { channels: names, samples: 20000, rate: 100 } }, launch: '/data/many.tlm', viewport: { width: 1400, height: 900 } });
