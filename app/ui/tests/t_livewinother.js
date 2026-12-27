// The other side of Show in new window: a window handed a live source shows it, following, without connecting to it a
// second time.
import { run } from './lib.js';

const TCP = 'tcp://127.0.0.1:9000';

run(
  'livewinother',
  async ({ p, check, text, fake, until }) => {
    // the source is one another window connected: this page has no tab of it until it is handed over
    const src = await fake((e) => {
      window.__tlmFake.sources[e] = { channels: ['rpm', 'temp', 'volts'], rate: 1000, already: 40 };
      return window.__TAURI_INTERNALS__.invoke('live_connect_one', { args: { endpoint: e, descriptor: '/data/frames.toml', name: 'Bench' } }).then((o) => ({ id: o.id, name: 'Bench', endpoint: e }));
    }, TCP);
    const connects = await fake(() => window.__tlmFake.liveConnects.length);
    await fake((live) => window.__tlmFake.otherWindowTab({ live }), src);
    check('the source is a tab here', await until(() => !!document.querySelector('#wsTabs .wstab[aria-selected=true] [data-live-tab]')), await p.$$eval('#wsTabs .wstab', (t) => t.map((x) => x.outerHTML.slice(0, 200))));
    check('under its name, live', await until(() => document.getElementById('lvBadge')?.textContent === 'LIVE') && /Bench/.test(await text('#wsTabs')), [await text('#lvBadge'), await text('#wsTabs')]);
    check('nothing was connected again', (await fake(() => window.__tlmFake.liveConnects.length)) === connects);
    const v = () => p.evaluate(() => window.__tlmApp.view());
    const a = await v();
    check('it follows the newest samples', await until((t1) => BigInt(window.__tlmApp.view().t1) > BigInt(t1) + 500000000n, a.t1, 8000), [a, await v()]);
    check('its panes draw it', await until(() => window.__tlmApp.drawn().some((d) => d?.length > 0)), await p.evaluate(() => window.__tlmApp.drawn()));
  },
  { files: { '/data/flight.tlm': {} }, launch: null },
);
