// Live: the Connect dialog (TCP, UDP, a growing file; a descriptor for sockets), a live tab following now (LIVE,
// REC time, window presets, no overview), a view you choose holding it (scrubbing back, Jump to live), the Sources
// panel's stream health, Stop, switching tabs, and closing.
import { run } from './lib.js';

const TCP = 'tcp://127.0.0.1:9000';
run('live', async ({ p, check, text, visible, fake, plotAt, until, settingsLS, wait }) => {
  const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
  const span = (v) => Number(BigInt(v.t1) - BigInt(v.t0)) / 1e9;
  await fake((e) => (window.__tlmFake.sources[e] = { channels: ['rpm', 'temp', 'volts'], rate: 1000, already: 40 }), TCP);

  await p.click('[data-rail="live"]');
  check('Live opens the Connect dialog', await p.isVisible('#liveDlg'));
  check('the dialog starts on file playback, which needs a recording', (await p.getAttribute('#liveDlg [data-kind="playback"]', 'aria-pressed')) === 'true' && (await p.isDisabled('#lvConnect')));
  await p.click('#liveDlg [data-kind="tcp"]');
  check('TCP needs a descriptor', await p.isDisabled('#lvConnect'));
  check('laid out as the prototype\'s: the kinds on the left, each with what it\'s for', (await p.$$eval('#liveDlg .lvkind', (b) => b.map((x) => x.querySelector('b').textContent))).join() === 'File playback,Serial port,UDP,TCP,Tail a file' && (await p.getAttribute('#liveDlg [data-kind="tcp"]', 'aria-pressed')) === 'true');
  check('...over a scrim, with a × to close', (await p.isVisible('.scrim')) && (await p.isVisible('#liveDlg .dclose')));
  await p.click('#liveDlg [data-kind="serial"]');
  // with Reconnect a missing port opens a tab that waits for it (t_nolisten); without, the dialog says why
  await p.uncheck('#lvReconnect');
  await p.fill('#lvPort', '/dev/tty.usbserial-1');
  await p.fill('#lvDesc', '/data/frames.toml');
  await p.selectOption('#lvBaud', '921600');
  await p.click('#lvConnect');
  check('a serial port, with its baud rate', await until(() => /serial:\/\/\/dev\/tty\.usbserial-1\?baud=921600/.test(document.getElementById('lvErr')?.textContent ?? '')), await text('#lvErr'));
  await p.click('#liveDlg [data-kind="tcp"]');
  await p.fill('#lvHost', '127.0.0.1');
  await p.fill('#lvPortNo', '9999');
  await p.fill('#lvDesc', '/data/frames.toml');
  await p.click('#lvConnect');
  check('a refused connection says so', await until(() => /nothing is listening at 127\.0\.0\.1:9999/.test(document.getElementById('lvErr')?.textContent ?? '')), await text('#lvErr'));
  await p.check('#lvReconnect');
  await p.fill('#lvHost', '127.0.0.1');
  await p.fill('#lvPortNo', '9000');
  // S5.5-02: nothing reads the stream until asked; Preview a frame reads it for a second and shows the latest frame
  check('the preview names the channels and does not read the stream by itself', await until(() => /Decodes as/.test(document.getElementById('lvPreview')?.textContent ?? '')) && !(await p.$('#lvValues')) && (await fake(() => window.__tlmFake.previewReads)) === 0);
  await p.click('#lvRead');
  check('Preview a frame shows the latest frame and the frames a second', await until(() => /rpm = 1500/.test(document.getElementById('lvValues')?.textContent ?? '') && /1000 frames a second/.test(document.getElementById('lvPreview')?.textContent ?? '')), await text('#lvPreview'));
  await p.click('#lvConnect');
  check('connecting opens a live tab', await until(() => document.querySelector('#wsTabs [aria-selected=true]')?.dataset.tip === 'tcp://127.0.0.1:9000') && !(await p.isVisible('#liveDlg')));
  check('a pulsing dot on the live tab and on the rail', (await p.$$('[data-live-tab]')).length === 1 && (await p.$$('[data-live-dot]')).length === 1);
  check('the live strip: LIVE, the session\'s name and the time recorded', (await text('#lvBadge')) === 'LIVE' && (await text('#lvSession')) === '127.0.0.1:9000' && /REC 4\d\.\d+ s/.test(await text('#lvRec')), await text('#liveStrip'));
  check('no overview in a live tab', !(await p.$('.overview')));
  check('every channel drawn', await until(() => window.__tlmApp.drawn().every((d) => d && d.length)));

  // Derive… works on a live tab: the derived channel is a ƒ row that follows the source
  await p.click('#explorer .row.chan[data-ch="0"] .nm');
  await p.click('#explorer .row.chan[data-ch="1"] .nm', { modifiers: ['ControlOrMeta'] });
  await p.click('#selBar [data-sel="derive"]');
  await until(() => !!document.querySelector('#deriveDlg'));
  await p.selectOption('#deriveDlg [data-r="tpl"]', 'prod');
  check('a live file can be derived on', await until(() => /samples/.test(document.querySelector('#recStat')?.textContent ?? '')), await text('#recStat'));
  await p.click('#deriveDlg [data-ok]');
  check('the derived channel is a ƒ row on the live file', await until(() => document.querySelectorAll('#explorer .row.chan[data-derived]').length >= 1), await text('#explorer'));

  // following now: the view's end moves with the recording, over the window
  const v1 = await app('view');
  // the source is asked how far it has recorded about every frame while following (D-live-10: a 100 ms poll alone cost
  // the display latency 50 ms on average), not every 100 ms
  // Measured as the app's own wait between a poll's reply and its next poll, against the page's frame interval over the
  // same time: a count of polls per wall-clock time (and per frame) fell with the suite's load, which stretches each
  // round trip, and failed twice (Dec 1); the wait doesn't: one or two frames now (the poll goes on the frame after the
  // reply is handled: 27 ms at 17 ms frames here, 74 ms at 33 ms under the suite's load), 70 to 95 ms with the old
  // 100 ms timer. Judged against the frames only: a fixed cap failed under load.
  const k0 = await p.evaluate(() => (window.__tlmFake.livePolls ?? []).length);
  const frame = await p.evaluate(() => new Promise((ok) => { const ts = []; const f = (t) => (ts.push(t), ts.length < 40 ? requestAnimationFrame(f) : ok(ts)); requestAnimationFrame(f); }));
  const gaps = await p.evaluate((k) => { const l = window.__tlmFake.livePolls.slice(k); return l.slice(1).map((x, i) => x.at - l[i].done).filter((g) => g >= 0); }, k0);
  const med = (a) => [...a].sort((x, y) => x - y)[a.length >> 1];
  const fms = med(frame.slice(1).map((t, i) => t - frame[i]));
  check('following polls the source again at the next frame, not on a 100 ms timer', gaps.length >= 5 && med(gaps) <= Math.max(3 * fms, 25), { waitMs: Math.round(med(gaps) ?? -1), frameMs: Math.round(fms), polls: gaps.length + 1 });
  const v2 = await app('view');
  check('the view follows now', BigInt(v2.t1) > BigInt(v1.t1) && Math.abs(span(v2) - 30) < 0.01, [v1, v2]);
  await p.click('#liveStrip [data-lwin="10"]');
  check('a window preset', Math.abs(span(await app('view')) - 10) < 0.01 && (await p.getAttribute('#liveStrip [data-lwin="10"]', 'aria-pressed')) === 'true');

  // a view you choose holds; scrub back; Jump to live
  const c = await plotAt(0);
  await p.mouse.move(c.x, c.y);
  await p.mouse.wheel(0, -300);
  await wait(300);
  check('zooming holds the view', (await text('#lvFollow')) === 'Jump to live');
  const held = await app('view');
  await wait(400);
  check('…while recording goes on', JSON.stringify(await app('view')) === JSON.stringify(held) && /REC/.test(await text('#lvRec')));
  await p.evaluate(() => { const r = document.getElementById('lvScrub'); r.value = '500'; r.dispatchEvent(new Event('input', { bubbles: true })); });
  check('scrubbing back says how far', /^−\d+\.\d+ s/.test(await text('#lvAt')), await text('#lvAt'));
  await p.click('#lvFollow');
  check('Jump to live follows again', (await text('#lvFollow')) === 'Following' && (await until(() => !document.getElementById('lvAt'))));
  // End is Jump to live from the keyboard (R3.4, the prototype's key)
  await p.mouse.move(c.x, c.y);
  await p.mouse.wheel(0, -300);
  await until(() => document.getElementById('lvFollow')?.textContent === 'Jump to live');
  await p.click('#lvRec');
  await p.keyboard.press('End');
  check('End jumps to live', await until(() => document.getElementById('lvFollow')?.textContent === 'Following'), await text('#lvFollow'));

  // Sources: stream health and the recording; Stop
  await p.click('#lvSrcBtn');
  check('the Sources panel has a card for the source', (await p.$$('#lvSources [data-card]')).length === 1 && (await text('#lvSrcBtn')) === '1 source');
  check('Sources shows the stream health (the recording raw: owner, Dec 1)', /1,000 records\/s|99\d records\/s/.test(await text('#lvRate')) && (await text('#lvDrop')) === '0' && (await text('#lvFile')) === 'source-1.bin', await text('#lvSources'));
  // owner's 8.7 (Dec 14): Start page › Live recordings reopened the recording with starter charts, not the live tab's
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [2, 0] }, { channels: [1] }]));
  await p.click('#lvStop');
  // the badge changes as Stop returns; the card's Stop goes with the next poll of the cards (CI, Nov 16: checking the button
  // the moment the badge changed raced that poll on a busy runner), so both are waited for together
  check('Stop ends the recording', await until(() => document.getElementById('lvBadge')?.textContent === 'STOPPED' && !document.getElementById('lvStop')), await p.evaluate(() => [document.getElementById('lvBadge')?.textContent, !!document.getElementById('lvStop')]));

  check("Stop keeps the live tab's panes as its recording's own layout", await until(() => JSON.stringify(window.__tlmSettings.get('layouts')?.['/rec/session-1/source-1.bin']?.map((x) => x.channels)) === '[[2,0],[1]]'), await p.evaluate(() => window.__tlmSettings.get('layouts')?.['/rec/session-1/source-1.bin']));

  // another tab hides the strip; coming back, it is there
  await fake(() => window.__tlmFake.drop(['/data/flight.tlm']));
  await until(() => document.querySelector('#wsTabs [aria-selected=true]')?.dataset.tip === '/data/flight.tlm');
  check('a file tab has no live strip', !(await visible('#liveStrip')) && !!(await p.$('.overview')));
  await p.click('#wsTabs .wstab[data-tip="tcp://127.0.0.1:9000"]');
  check('back in the live tab', await until(() => !!document.getElementById('liveStrip')) && (await until(() => document.getElementById('lvBadge')?.textContent === 'STOPPED')));
  check('live tabs are not reopened at launch', !(await settingsLS()).sessions[''].files.includes(TCP), (await settingsLS()).sessions);
  await p.hover('#wsTabs .wstab[data-tip="tcp://127.0.0.1:9000"]');
  await p.click('#wsTabs .wstab[data-tip="tcp://127.0.0.1:9000"] .tx');
  check('closing the tab closes the source', await until((e) => ![...window.__tlmFake.open.values()].some((o) => o.r.path === e), TCP));
  // ...and the recording opens with those charts
  await fake(() => window.__tlmFake.drop(['/rec/session-1/source-1.bin']));
  check('the recording reopens with the same charts', await until(() => document.querySelector('#wsTabs [aria-selected=true]')?.dataset.tip === '/rec/session-1/source-1.bin' && JSON.stringify(window.__tlmApp.panes()) === '[[2,0],[1]]'), await p.evaluate(() => window.__tlmApp.panes()));
}, { files: { '/data/flight.tlm': {}, '/rec/session-1/source-1.bin': { channels: ['rpm', 'temp', 'volts'] } }, launch: null });
