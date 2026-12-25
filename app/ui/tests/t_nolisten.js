// Nothing listening (owner, Dec 3): Connect to a TCP port with nothing there. With Reconnect off the dialog says so
// at once and stays open; with it on the tab opens at once with no sample, says RECONNECTING, and fills once the
// device comes up (connect first, power the rig second).
import { run } from './lib.js';

const TCP = 'tcp://127.0.0.1:9100';
run(
  'nolisten',
  async ({ p, check, text, fake, until }) => {
    const errs = [];
    p.on('pageerror', (e) => errs.push(String(e)));
    await p.click('[data-rail="live"]');
    await p.click('#liveDlg [data-kind="tcp"]');
    await p.fill('#lvHost', '127.0.0.1');
    await p.fill('#lvPortNo', '9100');
    await p.fill('#lvDesc', '/data/frames.toml');
    await p.uncheck('#lvReconnect');
    await p.click('#lvConnect');
    check('Reconnect off: the dialog says nothing is listening there', await until(() => /nothing is listening at 127\.0\.0\.1:9100/.test(document.getElementById('lvErr')?.textContent ?? '')), await text('#lvErr'));
    check('...and stays open', !!(await p.$('#liveDlg')));
    // 1.0.0 pass: the message was the last line of the part that scrolls, so in a short window Connect seemed to do nothing
    await p.click('#liveDlg button:has-text("Cancel")');
    await p.setViewportSize({ width: 1100, height: 460 });
    await p.click('[data-rail="live"]');
    await p.click('#liveDlg [data-kind="tcp"]');
    await p.fill('#lvHost', '127.0.0.1');
    await p.fill('#lvPortNo', '9100');
    await p.fill('#lvDesc', '/data/frames.toml');
    await p.uncheck('#lvReconnect');
    await p.$eval('#liveDlg .lvdlg', (d) => (d.scrollTop = 0));
    await p.click('#lvConnect');
    await until(() => !!document.getElementById('lvErr'));
    const seen = await p.evaluate(() => {
      const [d, e] = [document.querySelector('#liveDlg .lvdlg'), document.getElementById('lvErr')];
      const r = e.getBoundingClientRect();
      const at = document.elementFromPoint(r.left + 5, r.top + r.height / 2);
      return { scrolls: d.scrollHeight > d.clientHeight, top: d.scrollTop, inView: r.height > 0 && r.bottom <= innerHeight && (at === e || e.contains(at)) };
    });
    check('...in view without scrolling, in a window too short for the form', seen.scrolls && seen.top === 0 && seen.inView, seen);

    // while the core keeps trying (about 3 s) the dialog says so: it said only Connecting… until it gave up
    await fake(() => (window.__tlmFake.connectTries = 1200));
    await p.click('#lvConnect');
    check('at the first try that fails it says nothing is listening yet', await until(() => document.getElementById('lvWait')?.textContent === 'Nothing is listening at 127.0.0.1:9100 yet. Still trying…' && document.getElementById('lvConnect')?.textContent.trim() === 'Connecting…', null, 900), await text('#liveDlg footer'));
    check('...not as an error', !(await p.$('#lvErr')) && (await p.getAttribute('#lvWait', 'role')) === 'status');
    check('...and when it gives up, the reason takes its place', (await until(() => /Couldn't connect: nothing is listening at/.test(document.getElementById('lvErr')?.textContent ?? ''))) && !(await p.$('#lvWait')), await text('#lvErr'));
    await fake(() => (window.__tlmFake.connectTries = 0));

    await p.check('#lvReconnect');
    await p.click('#lvConnect');
    check('Reconnect on: the tab opens at once', await until(() => !document.querySelector('#liveDlg')));
    check('it says RECONNECTING', await until(() => document.getElementById('lvBadge')?.textContent === 'RECONNECTING'), await text('#lvBadge'));
    const tip = await p.getAttribute('#lvBadge', 'data-tip');
    check('its tip says it is connecting', /connecting/i.test(tip ?? ''), tip);
    check('its channels are listed before any sample', await until(() => /rpm/.test(document.querySelector('#explorer, .explorer')?.textContent ?? '')));

    await fake((e) => Object.assign(window.__tlmFake.sources[e], { listening: true, upAt: Date.now() }), TCP);
    check('the device comes up: LIVE', await until(() => document.getElementById('lvBadge')?.textContent === 'LIVE', null, 5000), await text('#lvBadge'));
    check('no page errors while it had no sample', errs.length === 0, errs);
  },
  { files: {}, launch: null },
);
