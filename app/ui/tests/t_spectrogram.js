// The Spectrogram pane view: chosen from the pane's view menu, it asks the core for one channel's frequencies over the time view
// and draws them on the charts' time axis, with their cursors, events, zoom and pan, and frequencies up the side; the line under
// it says the scale, the strongest frequency and what was read, or why there is nothing. Its settings (window, colours,
// frequencies) are in Pane settings and kept with the layout, as is the channel picked; Shift + scroll, a drag on the Hz axis and
// a double-click there zoom the frequencies; a saved image holds it.
import { run } from './lib.js';

const FILE = '/data/flight.tlm';

run(
  'spectrogram',
  async ({ p, check, text, until, fake, plotAt, settingsLS, wait }) => {
    const app = (f, a) => p.evaluate(([f, a]) => window.__tlmApp[f](a), [f, a]);
    const asked = () => fake(() => window.__tlmFake.spectrograms);
    const last = async () => (await asked()).at(-1);
    const line = '#stack [data-pane="0"] [data-specline]';
    const is = (state) => until(([l, s]) => document.querySelector(l)?.dataset.state === s, [line, state]);
    const settled = () => until(() => { const s = window.__tlmApp.spectrogram(0); const v = window.__tlmApp.view(); return s && !s.busy && s.t0 === v.t0 && s.t1 === v.t1; });
    const kept = async () => (await settingsLS()).layouts[FILE][0];
    const openSettings = async () => {
      await p.hover('#stack [data-pane="0"] .phead');
      await p.click('#stack [data-pane="0"] [data-pmenu]');
      await p.click('.panemenu [data-pm="axes"]');
      await until(() => !!document.querySelector('.axdlg [data-sp="window"]'));
    };
    /** The colour on the screen at a fraction of pane 1's plot (from its left and its bottom). */
    const colour = async (fx, fy) => {
      const png = (await p.screenshot()).toString('base64');
      const at = await p.evaluate(([fx, fy]) => { const r = window.__tlmApp.spectrogram(0).plot; return { x: r.left + r.x + r.w * fx, y: r.top + r.y + r.h * (1 - fy) }; }, [fx, fy]);
      return p.evaluate(async ([png, at]) => {
        const img = new Image();
        img.src = 'data:image/png;base64,' + png;
        await img.decode();
        const g = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height }).getContext('2d');
        g.drawImage(img, 0, 0);
        return [...g.getImageData(Math.round(at.x), Math.round(at.y), 1, 1).data].slice(0, 3);
      }, [png, at]);
    };
    const light = ([r, g, b]) => r + g + b;

    // ---------- the view ----------
    await p.hover('#stack [data-pane="0"] .phead');
    await p.click('#stack [data-pane="0"] [data-vmenu]');
    check('the view menu offers Spectrogram after Spectrum', /spectrum,spectrogram/.test((await p.$$eval('.viewmenu [data-vm]', (e) => e.map((x) => x.dataset.vm))).join()));
    await fake(() => (window.__tlmFake.slow = { spectrogram: 700 }));
    await p.click('.viewmenu [data-vm="spectrogram"]');
    check('until the first answer the line says it is being computed', (await is('asking')) && /Computing/.test(await text(line)), await text(line));
    check('the pane shows it', await is('shown'), await text(line));
    await fake(() => (window.__tlmFake.slow = {}));
    const a = await last();
    const v = await app('view');
    check('the core is asked for the first channel over the time view, a cell a pixel', a.channel === 0 && a.t0 === v.t0 && a.t1 === v.t1 && a.ask.cols > 300 && a.ask.rows > 50 && a.ask.window === null && a.ask.hz === null, a);
    check('frequencies up the side, from 0 to half the rate', await until(() => { const y = window.__tlmApp.axes()[0]; return y.u0.min === 0 && y.u0.max === 500 && y.u0.label === 'Hz' && !y.u1; }), (await app('axes'))[0]);
    // the fake core's tone rises from a tenth to seven tenths of the axis
    await p.mouse.move(5, 5);
    check('a strong cell stands out from a weak one', light(await colour(0.5, 0.4)) > light(await colour(0.5, 0.9)) + 150, [await colour(0.5, 0.4), await colour(0.5, 0.9)]);
    check('and it is where the tone is at that time', light(await colour(0.15, 0.19)) > light(await colour(0.15, 0.6)) + 150, [await colour(0.15, 0.19), await colour(0.15, 0.6)]);
    check('the plots under it still start at its left edge', await p.evaluate(() => { const l = window.__tlmApp.gutter().lefts.filter((x) => x != null); return l.length > 1 && l.every((x) => x === l[0]); }), await app('gutter'));

    // ---------- the line ----------
    check('the line gives the scale in the channel’s unit, 60 dB of it', (await p.$$eval(`${line} [data-specscale] .num`, (e) => e.map((x) => x.textContent))).join() === '0.001,1 g', await text(`${line} [data-specscale]`));
    check('...the strongest frequency and when', /strongest\s+[\d.]+ Hz\s+at\s+\S*\d/.test(await text(`${line} [data-specpeak]`)), await text(`${line} [data-specpeak]`));
    check('...and the window, with how long it is', /2,048 samples a column \(2\.\d+ s\)/.test(await text(`${line} [data-specwin]`)), await text(`${line} [data-specwin]`));
    check('nothing is said of reading when all of it was', !(await p.$(`${line} [data-specread]`)));
    check('its colours are painted, weakest to strongest', await p.$eval(`${line} canvas`, (c) => { const d = c.getContext('2d').getImageData(0, 4, 64, 1).data; return d[3] === 255 && d[0] + d[1] + d[2] + 200 < d[252] + d[253] + d[254]; }));
    await p.click(`${line} [data-specpeak]`);
    check('a click on the strongest puts cursor A there', await until(() => window.__tlmApp.cursors().A != null), await app('cursors'));
    await fake(() => (window.__tlmFake.spectrogramRead = 0.25));
    await p.keyboard.press('+');
    check('a long view says how much of it is read', await until((l) => /reads 25% of the view/.test(document.querySelector(`${l} [data-specread]`)?.textContent ?? ''), line), await text(line));
    await fake(() => (window.__tlmFake.spectrogramRead = 0.001));
    await p.keyboard.press('-');
    check('under a hundredth too', await until((l) => /reads <1% of the view/.test(document.querySelector(`${l} [data-specread]`)?.textContent ?? ''), line), await text(line));
    await fake(() => Object.assign(window.__tlmFake, { spectrogramRead: 1, spectrogramUneven: 0.254 }));
    await p.keyboard.press('+');
    check('and how much is left out for how its samples come', await until((l) => /25% left out as unevenly sampled/.test(document.querySelector(`${l} [data-specuneven]`)?.textContent ?? ''), line), await text(line));
    await fake(() => (window.__tlmFake.spectrogramUneven = 0.002));
    await p.keyboard.press('-');
    check('under a hundredth too', await until((l) => /^<1%/.test(document.querySelector(`${l} [data-specuneven]`)?.textContent ?? ''), line), await text(line));
    await fake(() => (window.__tlmFake.spectrogramUneven = 0));
    await p.keyboard.press('+');
    check('and nothing when it all comes evenly', await until((l) => !document.querySelector(`${l} [data-specuneven]`), line), await text(line));

    // ---------- the pointer, the time view ----------
    await p.keyboard.press('+');
    await wait(400);
    await settled();
    const mid = await plotAt(0, 0.5);
    const n0 = (await asked()).length;
    await p.mouse.move(mid.x, mid.y);
    check('the pointer’s time is on every chart', await until(() => window.__tlmApp.hoverT() != null));
    await wait(300);
    check('and moving it asks for nothing', (await asked()).length === n0, [(await asked()).length, n0]);
    await p.keyboard.press('ArrowRight');
    check('a pan asks for the new view', await until((n) => window.__tlmFake.spectrograms.length > n, n0));
    check('and ends with the view on the screen', await settled(), [await app('spectrogram', 0), await app('view')]);
    await p.keyboard.press('f');
    await settled();
    await p.mouse.move(5, 5);
    await p.keyboard.press('t');
    await wait(300);
    check('the theme repaints it, the strongest still standing out', light(await colour(0.5, 0.9)) > 600 && light(await colour(0.5, 0.4)) < light(await colour(0.5, 0.9)) - 150, [await colour(0.5, 0.4), await colour(0.5, 0.9)]);
    check('and its scale, from the light background down', await until((l) => { const d = document.querySelector(`${l} canvas`).getContext('2d').getImageData(0, 4, 64, 1).data; return d[0] + d[1] + d[2] > 740 && d[252] + d[253] + d[254] < 200; }, line));
    await p.keyboard.press('t');

    // ---------- the frequencies ----------
    const view = JSON.stringify(await app('view'));
    await p.mouse.move(mid.x, mid.y);
    await p.keyboard.down('Shift');
    await p.mouse.wheel(0, -400);
    await p.keyboard.up('Shift');
    check('Shift + scroll zooms the frequencies and leaves the time', (await until(() => { const y = window.__tlmApp.axes()[0].u0; return y.max - y.min < 400 && y.min >= 0 && y.max <= 500; })) && JSON.stringify(await app('view')) === view, (await app('axes'))[0]);
    const band = (await kept()).spec?.hz;
    check('kept with the pane', Array.isArray(band) && band[1] - band[0] < 400, await kept());
    check('and the core is asked for those alone', await until((b) => JSON.stringify(window.__tlmFake.spectrograms.at(-1).ask.hz) === b, JSON.stringify(band)), (await last()).ask);
    const gx = await p.evaluate(() => document.querySelector('#stack [data-pane="0"] .plot').getBoundingClientRect().left + 20);
    await p.mouse.move(gx, mid.y);
    await p.mouse.down();
    await p.mouse.move(gx, mid.y - 40, { steps: 4 });
    await p.mouse.up();
    check('a drag up on the Hz axis zooms in more', await until((w) => { const y = window.__tlmApp.axes()[0].u0; return y.max - y.min < w * 0.8; }, band[1] - band[0]), (await app('axes'))[0]);
    await p.mouse.dblclick(gx, mid.y);
    check('a double-click there shows all of them again', (await until(() => { const y = window.__tlmApp.axes()[0].u0; return y.min === 0 && y.max === 500; })) && (await kept()).spec === undefined, await kept());

    // ---------- its settings ----------
    await openSettings();
    check('Pane settings has the window, the colours and the frequencies, no value axes', (await p.$$eval('.axdlg [data-sp]', (e) => e.map((x) => x.dataset.sp))).join() === 'window,span,lo,hi' && !(await p.$('.axdlg [data-axis]')), await text('.axdlg'));
    check('the window is automatic, and says what that is now', /Automatic · 2,048 samples now/.test(await text('.axdlg [data-sp="window"]')), await text('.axdlg [data-sp="window"]'));
    check('each window says what it tells apart', /256 samples · 256\.0 ms, 3\.\d+ Hz apart/.test(await text('.axdlg [data-sp="window"]')), await text('.axdlg [data-sp="window"]'));
    await p.selectOption('.axdlg [data-sp="window"]', '256');
    check('a picked window is asked for', (await until(() => window.__tlmFake.spectrograms.at(-1).ask.window === 256)) && (await until((l) => /256 samples a column/.test(document.querySelector(l).textContent), line)), await text(line));
    await p.selectOption('.axdlg [data-sp="span"]', '40');
    check('the colours span 40 dB: a hundredth of the strongest', await until((l) => document.querySelector(`${l} [data-specscale] .num`).textContent === '0.01', line), await text(line));
    await p.fill('.axdlg [data-sp="hi"]', '200');
    await p.press('.axdlg [data-sp="hi"]', 'Tab');
    await p.fill('.axdlg [data-sp="lo"]', '20');
    await p.press('.axdlg [data-sp="lo"]', 'Tab');
    check('frequencies typed are the axis', await until(() => { const y = window.__tlmApp.axes()[0].u0; return y.min === 20 && y.max === 200; }), (await app('axes'))[0]);
    check('all of it is kept with the pane', JSON.stringify((await kept()).spec) === JSON.stringify({ window: 256, span: 40, hz: [20, 200] }), (await kept()).spec);
    await p.fill('.axdlg [data-sp="lo"]', '');
    await p.press('.axdlg [data-sp="lo"]', 'Tab');
    check('emptied, the lowest is 0 again', await until(() => window.__tlmApp.axes()[0].u0.min === 0), (await app('axes'))[0]);
    await p.click('.axdlg [data-axreset]');
    check('Reset puts everything back to automatic', (await until(() => window.__tlmApp.axes()[0].u0.max === 500)) && (await kept()).spec === undefined, await kept());
    await p.selectOption('.axdlg [data-sp="span"]', '80');
    await p.keyboard.press('Escape');

    // ---------- the channel ----------
    await p.hover('#stack [data-pane="0"] .phead');
    check('a pane of two channels has a picker, on the first', (await p.$$eval('#stack [data-pane="0"] [data-specch] option', (e) => e.map((x) => x.textContent))).join() === 'accel_x,accel_y' && (await p.inputValue('#stack [data-pane="0"] [data-specch]')) === '0');
    await p.selectOption('#stack [data-pane="0"] [data-specch]', '1');
    check('another one is asked for and kept', (await until(() => window.__tlmFake.spectrograms.at(-1).channel === 1)) && (await kept()).spec?.channel === 1, await kept());
    const ls = (await settingsLS()).layouts[FILE][0];
    check('in the settings it is a chart with a mark beside it, as 1.1.0 can draw', !('mode' in ls) && ls.spectrogram === 'mode', ls);
    await p.reload();
    await wait(800);
    check('the view, the channel and its settings come back after a reload', (await is('shown')) && (await app('modes'))[0] === 'spectrogram' && (await until(() => window.__tlmFake.spectrograms.at(-1)?.channel === 1)) && (await kept()).spec?.span === 80, await kept());

    // ---------- events, an image ----------
    await p.evaluate(() => { const v = window.__tlmApp.view(); window.__tlmApp.setCursor('A', String((BigInt(v.t0) + BigInt(v.t1)) / 2n)); });
    await p.click('[data-rail="events"]');
    await p.click('#evMarker');
    check('event markers are drawn on it', await until(() => window.__tlmApp.eventsDrawn()[0] === 1), await app('eventsDrawn'));
    await p.click('#eventsPanel [data-evdone]');
    const image = async (format, n) => {
      await p.click('#b-export');
      await p.click('.exportmenu [data-xm="image"]');
      await until(() => !!document.querySelector('#imageDlg'));
      await p.selectOption('#imFormat', format);
      await p.selectOption('#imWhat', 'all');
      await fake((f) => (window.__tlmFake.savePick = `/out/s.${f}`), format);
      await p.click('#imGo');
      return until((n) => window.__tlmFake.saved_files.length === n, n, 15000);
    };
    check('an SVG of the panes is saved', await image('svg', 1));
    const doc = await fake(() => new TextDecoder().decode(new Uint8Array(window.__tlmFake.saved_files[0].bytes)));
    check('with the picture in it, its cells not smoothed', /<image [^>]*href="data:image\/png;base64,/.test(doc) && /pixelated/.test(doc), doc.match(/<image.{0,200}/)?.[0]);
    check('and the axis in Hz', />Hz</.test(doc));
    check('a PNG too', await image('png', 2));
    const seen = await p.evaluate(() => {
      const c = window.__tlmImage;
      const d = c.getContext('2d').getImageData(Math.round(c.width / 2), 0, 1, Math.round(c.height / 3)).data;
      let most = 0;
      for (let k = 0; k < d.length; k += 4) most = Math.max(most, d[k] + d[k + 1] + d[k + 2]);
      return most;
    });
    check('with the tone’s colour where it is', seen > 500, seen);

    // ---------- nothing to show ----------
    const why = async (as, state, words, key) => {
      await fake((as) => (window.__tlmFake.spectrogramAs = as), as);
      await p.keyboard.press(key);
      check(`${state}: ${words}`, (await is(state)) && (await text(line)).includes(words), await text(line));
    };
    await why('short', 'short', 'Zoom out: a spectrogram needs at least 16 values of the channel in view', '+');
    await openSettings();
    check('with no answer to go by, no frequencies can be typed', await p.isDisabled('.axdlg [data-sp="lo"]') && await p.isDisabled('.axdlg [data-sp="hi"]'));
    await p.keyboard.press('Escape');
    await why('blank', 'none', 'Too few values of the channel in view', '-');
    await openSettings();
    await p.fill('.axdlg [data-sp="hi"]', '400');
    await p.press('.axdlg [data-sp="hi"]', 'Tab');
    await p.fill('.axdlg [data-sp="lo"]', '100');
    await p.press('.axdlg [data-sp="lo"]', 'Tab');
    check('where nothing is drawn they can, up to half the rate', await until(() => { const y = window.__tlmApp.axes()[0].u0; return y.min === 100 && y.max === 400; }), (await app('axes'))[0]);
    await p.click('.axdlg [data-axreset]');
    await p.keyboard.press('Escape');
    await why('uneven', 'uneven', 'The samples in view come too unevenly for a spectrogram', '+');
    await why('absent', 'absent', "This export doesn't have the samples in view", '-');
    await why('flat', 'shown', 'The channel doesn\'t change in view', '+');
    check('with no scale and nothing strongest', !(await p.$(`${line} [data-specscale]`)) && !(await p.$(`${line} [data-specpeak]`)), await text(line));
    await fake(() => (window.__tlmFake.spectrogramAs = 'fails'));
    await p.keyboard.press('+');
    check('a failure is said, once', await until(() => /Couldn't draw the spectrogram: no such channel/.test(document.querySelector('#wsNote')?.textContent ?? '')), await text('#wsNote'));
    // the zoom has ended and the note has taken its room
    await wait(1000);
    const n1 = (await asked()).length;
    await wait(800);
    check('and not asked for again and again', (await asked()).length === n1, [(await asked()).length, n1]);
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [3], mode: 'spectrogram' }]));
    check('with nothing drawn before, the line says so too', (await is('failed')) && /Couldn't draw/.test(await text(line)), await text(line));
    // a failure that comes late is the other channel's
    await p.evaluate(() => { window.__tlmFake.slow = { spectrogram: 600 }; window.__tlmApp.setPanes([{ channels: [1], mode: 'spectrogram' }]); });
    await until((n) => window.__tlmFake.spectrograms.length > n, (await asked()).length - 1);
    await until(() => window.__tlmFake.spectrograms.at(-1).channel === 1);
    await p.evaluate(() => { window.__tlmFake.spectrogramAs = null; window.__tlmFake.slow = {}; window.__states = []; new MutationObserver(() => window.__states.push(document.querySelector('#stack [data-pane="0"] [data-specline]')?.dataset.state)).observe(document.querySelector('#stack'), { subtree: true, childList: true, attributes: true }); window.__tlmApp.setPanes([{ channels: [2], mode: 'spectrogram' }]); });
    check('a failure that comes late is not put on the next channel', (await is('shown')) && !(await p.evaluate(() => window.__states)).includes('failed'), await p.evaluate(() => window.__states));
    // an image waits for the picture ten seconds, and says so when it had to go without
    await p.evaluate(() => { window.__tlmFake.slow = { spectrogram: 12000 }; window.__tlmApp.setPanes([{ channels: [3], mode: 'spectrogram' }]); });
    const before = await fake(() => window.__tlmFake.saved_files.length);
    check('an image saved without its picture says so', (await image('svg', before + 1)) && (await until(() => /A spectrogram took too long/.test(document.querySelector('#wsNote')?.textContent ?? ''))), await text('#wsNote'));
    await fake(() => (window.__tlmFake.slow = {}));
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [], mode: 'spectrogram' }, { channels: [2], mode: 'spectrogram' }]));
    check('a pane with no channels says to tick some', (await is('empty')) && /Tick channels/.test(await text(line)), await text(line));
    check('one channel needs no picker', !(await p.$('#stack [data-pane="1"] [data-specch]')));

    // ---------- every pane at once, and back ----------
    await p.click('#b-more');
    await p.click('.menu [data-more="views"]');
    await p.click('.menu [data-allview="gauges"]');
    await until(() => window.__tlmApp.modes()[1] === 'gauges');
    await p.click('#b-more');
    await p.click('.menu [data-more="views"]');
    await p.click('.menu [data-allview="spectrogram"]');
    check('Every pane as ▸ Spectrogram', await until(() => window.__tlmApp.modes()[1] === 'spectrogram'), await app('modes'));
    await p.hover('#stack [data-pane="1"] .phead');
    await p.click('#stack [data-pane="1"] [data-vmenu]');
    await p.click('.viewmenu [data-vm="chart"]');
    check('back to a chart, with its trace', await until(() => (window.__tlmApp.drawn()[1] ?? []).length === 1 && !document.querySelector('#stack [data-pane="1"] [data-specline]')), await app('drawn'));
  },
  { files: { [FILE]: {} }, launch: FILE },
);
