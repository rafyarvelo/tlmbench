// Opening files (Open…, ⌘O, a drop), a file whose summaries are still being read (hatching, Measure waiting for
// exact stats), the coarse label on a cold file, and a channel's gap factor dialog.
import { run } from './lib.js';

const A = '/data/flight.tlm';
const B = '/data/bench run.csv';
const COLD = '/data/cold.tlm';

run('open', async ({ p, check, text, visible, fake, paneCount, plotAt, settingsLS, until, wait }) => {
  const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
  check('empty state with no file', (await visible('#empty')) && (await paneCount()) === 0);

  // Open… asks the dialog; ⌘O too
  await fake((a) => (window.__tlmFake.pick = a), A);
  await p.click('#explorer .exnone button:last-of-type'); // the empty Explorer's "recording" link
  check('Open… opens the picked file', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm'));
  check('empty state hidden', !(await visible('#empty')) && (await paneCount()) === 3);
  await fake((b) => (window.__tlmFake.pick = b), B);
  await p.keyboard.press('ControlOrMeta+o');
  check('Open… lets any file be picked (a binary log goes on to the descriptor form)', (await fake(() => window.__tlmFake.dialogOpts?.filters)) == null, await fake(() => window.__tlmFake.dialogOpts));
  check('⌘O opens another in a tab of its own', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'bench run.csv'));
  check('the first stays open in its tab', (await fake(() => window.__tlmFake.open.size)) === 2 && (await p.$$('#wsTabs .wstab')).length === 2);

  // a drop opens the first dropped file
  await fake((a) => window.__tlmFake.drop([a]), A);
  check('a dropped file opens', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm'));

  // a dropped folder does what Open folder… does (sheet A4: it was opened as a file, "Is a directory")
  const errsBefore = await text('#wsNote .txt').catch(() => '');
  await p.click('#onlyOpen');
  await fake(() => window.__tlmFake.drop(['/data']));
  check('a dropped folder is listed in Explorer', await until(() => document.querySelectorAll('#explorer .row.file').length === 2), await p.$$eval('#explorer .row', (r) => r.length));
  check('and is not opened as a file', !/Is a directory|Couldn't open/.test(await text('#wsNote .txt').catch(() => '')), [errsBefore, await text('#wsNote .txt').catch(() => '')]);
  check('the folder is kept in settings, as Open folder… does', (await settingsLS()).folder === '/data', (await settingsLS()).folder);
  check('a different folder lists every file: "only the open files" turns off (follow-ups, A2)', (await settingsLS()).exOnlyOpen === false && (await p.getAttribute('#onlyOpen', 'aria-pressed')) === 'false');

  // a file being read: hatched, Measure waits for exact stats, then fills in
  await fake((c) => (window.__tlmFake.files[c] = { built: false }), COLD);
  await fake((c) => window.__tlmFake.drop([c]), COLD);
  check('a file being read', await until(() => window.__tlmApp.building() !== null));
  await wait(400); // the opening views (coarse, then exact) come first
  const asked = await fake(() => window.__tlmFake.precisions.length);
  await fake((c) => window.__tlmFake.build(c, 0.4), COLD);
  check('progress', await until(() => window.__tlmApp.building()?.done === 80000), await app('building'));
  check('the read part is drawn', await until(() => window.__tlmApp.drawn().some((d) => d && d.length)));
  await wait(400);
  check('refreshes while reading are exact, not coarse first', (await fake((n) => window.__tlmFake.precisions.slice(n), asked)).every((x) => x === 'exact'), await fake((n) => window.__tlmFake.precisions.slice(n), asked));
  check('no coarse label while reading', (await p.$$('.pill[data-coarse]')).length === 0);
  await p.keyboard.press('c');
  for (const fx of [0.1, 0.3]) {
    const pt = await plotAt(0, fx);
    await p.mouse.click(pt.x, pt.y);
  }
  check('Measure waits for exact stats', await until(() => /exact stats once it's read \(40%\)/.test(document.getElementById('measure').innerText)), await text('#measure'));
  await fake((c) => window.__tlmFake.build(c, 1), COLD);
  check('built: no hatching', await until(() => window.__tlmApp.building() === null));
  check('Measure fills in its stats', await until(() => /Std dev/.test(document.getElementById('measure').innerText)), await text('#measure'));
  await p.keyboard.press('Escape');

  // a file read to the end before the core's reply came (its progress came first, sheet 6.2): no hatching left
  // ("Reading 0%" stayed on the first pane)
  await fake(() => (window.__tlmFake.files['/data/small.tlm'] = { built: false, readByReply: true, samples: 6000 }));
  await fake(() => window.__tlmFake.drop(['/data/small.tlm']));
  await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'small.tlm');
  await wait(300);
  check('a file read before the reply: no hatching', (await app('building')) === null, await app('building'));
  check('and no "Reading" in the status bar', !/Reading/.test(await text('#status')), await text('#status'));

  // a cold file: the first view is coarse and labelled, the exact one replaces it
  // closed, then opened again cold (its tab would keep the view it had)
  await p.hover(`#wsTabs .wstab[data-tip="${COLD}"]`);
  await p.click(`#wsTabs .wstab[data-tip="${COLD}"] .tx`);
  check('closing a tab closes its file', await until((c) => ![...window.__tlmFake.open.values()].some((o) => o.r.path === c), COLD));
  await fake((c) => (window.__tlmFake.files[c] = { cold: true }), COLD);
  await fake(() => {
    const seen = (window.__coarseSeen = []);
    new MutationObserver(() => seen.push(document.querySelectorAll('.pill[data-coarse]').length)).observe(document.getElementById('stack'), { subtree: true, childList: true });
  });
  await fake((c) => window.__tlmFake.drop([c]), COLD);
  check('coarse label shown first', await until(() => window.__coarseSeen.some((n) => n > 0)));
  // owner's macOS pass (Dec 21): a pane that turns into one with no plot (Values, Stats) dropped no coarse label it had,
  // since no exact view is asked for it; it has none
  const coldPanes = await app('panes');
  await p.evaluate((ps) => window.__tlmApp.setPanes(ps.map((channels, k) => ({ channels, mode: k % 2 ? 'stats' : 'values' }))), coldPanes);
  check('a Values or Stats pane is never labelled coarse', await until(() => document.querySelectorAll('.pill[data-coarse]').length === 0, null, 600), await p.$$eval('.pill[data-coarse]', (x) => x.length));
  await p.evaluate((ps) => window.__tlmApp.setPanes(ps.map((channels) => ({ channels }))), coldPanes);
  // the cold file's exact view is slow on purpose (800 ms in the fake core); under the full suite's load (three
  // browsers on an 8 GB Mac) it once took over the default 5 s (Dec 1)
  check('then the exact view hides it', await until(() => document.querySelectorAll('.pill[data-coarse]').length === 0, null, 12000));

  // a coarse view the exact one replaces at once isn't labelled. The label's 300 ms run on the page's own clock: on a
  // loaded runner an exact view that takes 60 ms can be drawn later than that, and then the label is right (CI, Dec 25).
  // So one file in five without it is enough: an app that labels too soon labels them all
  const quick = [];
  for (let k = 1; k <= 5 && !quick.some((q) => q.coarse && !q.label); k++) {
    const name = `quick-${k}.tlm`;
    await fake((n) => {
      window.__tlmFake.files[`/data/${n}`] = { cold: true, exactMs: 60 };
      window.__tlmFake.precisions.length = window.__coarseSeen.length = 0;
      window.__tlmFake.drop([`/data/${n}`]);
    }, name);
    await until((n) => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === n, name);
    await wait(700);
    quick.push(await p.evaluate(() => ({ coarse: window.__tlmFake.precisions.includes('coarse'), label: window.__coarseSeen.some((n) => n > 0) })));
  }
  check('a quickly replaced coarse view has no label', quick.some((q) => q.coarse && !q.label), quick);
  await fake(() => window.__tlmFake.drop(['/data/cold.tlm']));
  await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'cold.tlm');

  // gap factor: right-click a chip
  await p.click('#stack .chip[data-ch="1"]', { button: 'right' });
  check('the channel menu', /accel_y.*Gap factor….*4×/s.test(await text('.menu')), await text('.menu'));
  await p.click('.menu [data-gap]');
  check('the dialog', /Gap factor/.test(await text('.dlg')) && (await p.inputValue('.dlg input')) === '4');
  await p.fill('.dlg input', '1');
  await p.click('.dlg [data-apply]');
  check('below 2 is refused', await visible('.dlg [data-err]'));
  await p.fill('.dlg input', '8');
  const sent = await fake(() => window.__tlmFake.calls.filter((c) => c === 'view').length);
  await p.keyboard.press('Enter');
  check('applied and closed', !(await visible('.dlg')) && (await settingsLS()).gapFactors?.[COLD]?.[1] === 8, await settingsLS());
  check('the panes asked again', await until((n) => window.__tlmFake.calls.filter((c) => c === 'view').length > n, sent));
  await p.click('#stack .chip[data-ch="1"]', { button: 'right' });
  check('the menu shows the new factor', /8×/.test(await text('.menu')), await text('.menu'));
  await p.keyboard.press('Escape');
  check('Esc closes the menu', !(await visible('.menu')));
  await p.click('#chans .chan[data-ch="1"]', { button: 'right' });
  await p.click('.menu [data-gap]');
  await p.click('.dlg [data-reset]');
  check('Reset to 4 forgets it', !(await settingsLS()).gapFactors?.[COLD], await settingsLS());
  await wait(100);
}, { files: { [A]: {}, [B]: { channels: ['volts', 'amps', 'temp'], units: ['V', 'A', '°C'] } }, launch: null });
