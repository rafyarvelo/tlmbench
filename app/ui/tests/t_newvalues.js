// Panes besides the tables show a file's values as they are now (Dec 25; t_tablevalues has the tables): after a scale, a
// Gauges pane reads its trend lines and the ends of its automatic ranges again, and a channel gets the decimals of its new
// range; after another file of the tab is moved in time, XY and Spectrum panes ask again. The view stays where it was:
// each kept what it had read by file and view alone.
import { run } from './lib.js';

const T0 = 1767225600000000000n;
const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;

run('newvalues', async ({ p, check, text, until, fake, wait }) => {
  const view = () => p.evaluate(() => { const { t0, t1 } = window.__tlmApp.view(); return `${t0}-${t1}`; });
  const show = async (panes) => {
    await p.evaluate((panes) => window.__tlmApp.setPanes(panes), panes);
    await p.evaluate(([a, b]) => window.__tlmApp.setView(a, b), [String(T0 + 20000000000n), String(T0 + 21000000000n)]);
  };
  await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
  await p.click('#exFolder');
  await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
  await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm');

  // ---- a scale: a trend line, an automatic range and the decimals ----
  await show([{ channels: [0] }, { channels: [0], mode: 'gauges', widgets: { accel_x: { type: 'spark' } } }, { channels: [0], mode: 'gauges', widgets: { accel_x: { type: 'bar' } } }, { channels: [0], mode: 'cv' }]);
  await p.evaluate((t) => window.__tlmApp.setCursor('A', t), String(T0 + 20000000000n));
  const ends = () => p.$$eval('#stack [data-pane="2"] [data-gw] .gtk', (e) => e.slice(-2).map((x) => parseFloat(x.textContent.replace('−', '-'))).join());
  const endsAre = (want) => until((w) => [...document.querySelectorAll('#stack [data-pane="2"] [data-gw] .gtk')].slice(-2).map((x) => parseFloat(x.textContent.replace('−', '-'))).join() === w, want);
  const tile = () => text('#stack [data-pane="3"] [data-tile="0"] .tval');
  const tileIs = (re) => until((re) => new RegExp(re).test(document.querySelector('#stack [data-pane="3"] [data-tile="0"] .tval')?.textContent.trim() ?? ''), re);
  // accel_x runs to ±1.3, and is 1.0002 at 20 s
  check('as recorded: a bar from -1.5 to 1.5, a value of three decimals', (await endsAre('-1.5,1.5')) && (await tileIs('^1\\.000(?!\\d)')), [await ends(), await tile()]);
  await wait(600);
  const traced = () => fake(() => window.__tlmFake.frames.filter((f) => f.widgets.some((w) => w.trace)).length);
  const [n0, at] = [await traced(), await view()];
  await p.click('#stack [data-pane="0"] .chip[data-ch="0"]');
  await p.fill('#chEditor [data-d="scale"]', '1000');
  await p.dispatchEvent('#chEditor [data-d="scale"]', 'change');
  await until(() => window.__tlmFake.adjusts.at(-1).some((a) => a.scale === 1000));
  check('scaled by 1,000: the bar has the ends of the new range', await endsAre('-1500,1500'), await ends());
  check('the trend line is read again', await until((n) => window.__tlmFake.frames.filter((f) => f.widgets.some((w) => w.trace)).length > n, n0), [n0, await traced()]);
  check('the value has the decimals of its new range: none', await tileIs('^1,?000(?![\\d.])'), await tile());
  check('the view stayed where it was', (await view()) === at, [at, await view()]);
  await p.click('#chEditor [data-dreset]');
  check('undone: the first range and decimals are back', (await endsAre('-1.5,1.5')) && (await tileIs('^1\\.000(?!\\d)')), [await ends(), await tile()]);
  await p.click('#chEditor [data-close]');

  // a big file is still being read again when its new values are asked for: the range comes once it is there
  await fake(() => (window.__tlmFake.statsWait = 3));
  await p.click('#stack [data-pane="0"] .chip[data-ch="0"]');
  await p.fill('#chEditor [data-d="scale"]', '10');
  await p.dispatchEvent('#chEditor [data-d="scale"]', 'change');
  check('no summaries yet: the range is asked for until they are there', await endsAre('-15,15'), [await ends(), await fake(() => window.__tlmFake.statsWait)]);
  await p.click('#chEditor [data-dreset]');
  await p.click('#chEditor [data-close]');

  // ---- another file of the tab moved in time, inside the first one's span ----
  await p.click(`#explorer .row.file[data-path="${B}"]`);
  await p.click('#explorer .row.file.sel', { button: 'right' });
  await p.click('.filemenu [data-fm="add"]');
  await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
  await p.click('#explorer .row.slot[data-slot="2"]');
  await p.selectOption('[data-falign="2"]', 'manual');
  await show([{ channels: [0] }, { channels: [0, 7], mode: 'xy' }, { channels: [7], mode: 'spectrum' }]);
  await until(() => window.__tlmFake.xyAsks.length > 0 && window.__tlmFake.spectra.length > 0);
  await wait(800);
  const asked = () => fake(() => [window.__tlmFake.xyAsks.length, window.__tlmFake.spectra.length, window.__tlmFake.groupMaps.length]);
  const [x0, s0, g0] = await asked();
  const was = await view();
  await p.fill('[data-foff="2"]', '2.5');
  await p.press('[data-foff="2"]', 'Tab');
  await until((n) => window.__tlmFake.groupMaps.length > n, g0);
  check('moved 2.5 s: the XY pane reads its points again', await until((n) => window.__tlmFake.xyAsks.length > n, x0), [x0, await asked()]);
  check('the Spectrum pane too', await until((n) => window.__tlmFake.spectra.length > n, s0), [s0, await asked()]);
  check('with the view where it was', (await view()) === was, [was, await view()]);
}, { files: { [A]: {}, [B]: { samples: 10000, rate: 100 } }, launch: null });
