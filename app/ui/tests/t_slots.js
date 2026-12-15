// Several files in one tab: Add to tab puts a second file on the timeline as slot 2 (its channels `name·2`, read as
// `gps · lat`), the Alignment section (methods, offset, nudge, a preview to keep or undo, lock), Make primary,
// Channel prefix and closing a file. The fake core stands in for the core's Group and time maps.
import { run } from './lib.js';

const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;
const files = {
  [A]: {},
  [B]: { channels: ['lat', 'lon', 'accel_x'], units: ['deg', 'deg', 'g'], samples: 20000, rate: 100 },
  [`${DIR}/bench.tlm`]: { channels: ['volts', 'amps'], units: ['V', 'A'], samples: 5000, rate: 50 },
  [`${DIR}/scope.tlm`]: { channels: ['ch1'], units: ['V'], samples: 5000, rate: 50, relative: true },
};

run(
  'slots',
  async ({ p, check, text, visible, fake, until, plotAt }) => {
    const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
    const calls = (k) => fake((k) => window.__tlmFake[k], k);
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
    check('flight opens in its tab', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm'));
    check('one file: no slot rows', (await p.$$('#explorer .row.slot')).length === 0);

    // Add to this tab
    await p.click(`#explorer .row.file[data-path="${B}"]`);
    await p.click('#explorer .row.file.sel', { button: 'right' });
    await p.click('.filemenu [data-fm="add"]');
    check('Add to tab: two slots', await until(() => document.querySelectorAll('#explorer .row.slot').length === 2));
    check('the core was asked to group both', JSON.stringify(await calls('groupSets')) === '[[1,2]]', await calls('groupSets'));
    check('the Open list names both files', (await p.$$eval('#openFiles .ofile .ofnm', (e) => e.map((x) => x.textContent))).join() === 'flight.tlm,gps.tlm' && /Open · 2/.test(await p.$eval('.exoh', (e) => e.textContent)), await p.$$eval('#openFiles .ofile .ofnm', (e) => e.map((x) => x.textContent)));
    check('slot 1 is the primary', (await text('#explorer .row.slot[data-slot="1"] [data-primary]')) === 'primary');
    check('files logged on one clock: Same clock', /same clock/.test(await text('#explorer .row.slot[data-slot="2"] [data-asum]')));
    // owner's 6.2 note (Dec 14): the tab's row acted on file 1's channels only; it acts on every file's, and each file's
    // row on its own
    const total = await p.evaluate(() => window.__tlmApp.chanNames?.().length ?? document.querySelectorAll('#explorer .row.chan').length);
    const nPanes = (await app('panes')).length;
    await p.click(`#explorer .row.file[data-path="${A}"]`, { button: 'right' });
    await p.click('.filemenu [data-fm="newchart"]');
    const tabPane = await until((n) => window.__tlmApp.panes().length === n + 1 && window.__tlmApp.panes(), nPanes);
    check("the tab's row: New chart holds every file's channels", !!tabPane && tabPane.some((c) => c.length === total && c.includes(total - 1) && c.includes(0)), [total, tabPane]);
    await p.click('#explorer .row.slot[data-slot="2"]', { button: 'right' });
    await p.click('.filemenu [data-fm="newchart"]');
    const slotPane = await until((n) => window.__tlmApp.panes().length === n + 2 && window.__tlmApp.panes(), nPanes);
    check("a file's row in the tab: New chart holds that file's channels only", !!slotPane && slotPane.some((c) => JSON.stringify(c) === JSON.stringify([total - 3, total - 2, total - 1])), slotPane);
    await p.evaluate((n) => window.__tlmApp.setPanes(window.__tlmApp.panes().slice(0, n).map((c) => ({ channels: c }))), nPanes);
    // the row on hover: the method word gives way first, on one line, as file rows do (audit, Dec 11: "g…" with "time
    // channel" and "Make primary" on two lines each)
    await p.hover('#explorer .row.slot[data-slot="2"]');
    const row = await p.$eval('#explorer .row.slot[data-slot="2"]', (r) => {
      const h = (s) => r.querySelector(s)?.getBoundingClientRect().height ?? 0;
      const lh = parseFloat(getComputedStyle(r.querySelector('[data-asum]')).fontSize) * 1.6;
      return { nm: r.querySelector('.nm').getBoundingClientRect().width, em: parseFloat(getComputedStyle(r.querySelector('.nm')).fontSize), asum: h('[data-asum]'), mp: h('[data-makeprimary]'), lh };
    });
    check('the hovered row keeps the name readable and every word on one line', row.nm >= 3 * row.em - 1 && row.asum <= row.lh && row.mp <= row.lh + 8, row);
    check('slot 2 channels sit under it', (await p.$$eval('#explorer .row.chan .nm', (r) => r.map((x) => x.textContent))).slice(-3).join() === 'lat,lon,accel_x');
    check('still one tab', (await p.$$('#wsTabs .wstab')).length === 1);

    // a channel of slot 2 plots, named by its file
    await p.click('#explorer .row.chan[data-ch="6"] .box');
    check('slot 2 channel reads `gps · lat`', await p.evaluate(() => document.body.innerText.includes('gps · lat')));
    check('and is drawn', await until(() => window.__tlmApp.drawn().some((d) => d && d.includes(6))));

    // each file under the tab's row folds on its own; Collapse all and Expand all reach them (owner, Dec 3)
    const ch6 = () => p.$('#explorer .row.chan[data-ch="6"]');
    await p.click('#explorer [data-slot-chev="2"]');
    check("file 2's arrow folds its channels", !(await ch6()) && !!(await p.$('#explorer .row.chan[data-ch="0"]')));
    await p.click('#treeExpand');
    check('Expand all opens it again', !!(await until(() => !!document.querySelector('#explorer .row.chan[data-ch="6"]'))));
    await p.click('#explorer [data-slot-chev="2"]');
    await p.click('#explorer [data-slot-chev="2"]');
    check('...and its arrow opens it too', !!(await ch6()));

    // a file's row under the tab's row has the file's right-click menu, as its own row does (Windows test plan 6.1)
    await p.click('#explorer .row.slot[data-slot="2"]', { button: 'right' });
    const slotMenu = await p.$$eval('.filemenu .mi', (e) => e.map((x) => x.textContent)).catch(() => []);
    check('right-click on slot 2 opens its file menu (Alignment, Make primary, Close this file)', slotMenu.some((t) => /^Alignment and channel prefix/.test(t)) && slotMenu.some((t) => /^Make primary/.test(t)) && slotMenu.some((t) => /^Close this file/.test(t)), slotMenu);
    check('...with no Alignment section opened by it', !(await p.$('.align[data-align="2"]')));
    await p.click('.filemenu [data-fm="align"]');
    check('its Alignment item opens the section', await visible('.align[data-align="2"]'));
    await p.click('#explorer .row.slot[data-slot="2"]');
    check('a click on the row folds it again', !(await p.$('.align[data-align="2"]')));
    // from file 2's own row in the folder, with the tab's list folded (owner, Dec 3): it unfolds, shows and takes focus
    await p.click(`#explorer .row.file[data-path="${A}"] [data-file-chev]`);
    check('the tab\'s list folded', !(await p.$('#explorer .row.slot[data-slot="2"]')));
    await p.click(`#explorer .row.file[data-path="${B}"]`, { button: 'right' });
    await p.click('.filemenu [data-fm="align"]');
    check('Alignment from file 2\'s own row unfolds the tab\'s list and opens the section', await until(() => !!document.querySelector('.align[data-align="2"]')) && (await visible('.align[data-align="2"]')));
    check('...in view, with focus in it', await p.evaluate(() => { const b = document.querySelector('.align[data-align="2"]'); const r = b.getBoundingClientRect(); const ex = document.getElementById('explorer').getBoundingClientRect(); return b.contains(document.activeElement) && r.top < ex.bottom && r.bottom > ex.top; }));
    await p.click('#explorer .row.slot[data-slot="2"]');

    // Alignment: Offset, nudge, a method that fits with a preview
    await p.click('#explorer .row.slot[data-slot="2"]');
    check('the Alignment section opens', await visible('.align[data-align="2"]'));
    await p.selectOption('[data-falign="2"]', 'manual');
    await p.fill('[data-foff="2"]', '2.5');
    await p.press('[data-foff="2"]', 'Tab');
    const lastAlign = async () => (await calls('aligns')).at(-1);
    check('Offset asks for those seconds', await until(() => window.__tlmFake.aligns.at(-1)?.method.seconds === 2.5), await lastAlign());
    check('the offset reads back', await until(() => /\+2\.5/.test(document.querySelector('[data-offset]')?.textContent ?? '')), await text('[data-offset]'));
    const before = (await calls('groupMaps')).at(-1).knots;
    const n0 = (await calls('groupMaps')).length;
    await p.click('[data-nudge="+"]');
    await until((n) => window.__tlmFake.groupMaps.length > n, n0);
    const after = (await calls('groupMaps')).at(-1).knots;
    check('nudge moves the map by the step (10 ms)', BigInt(after[0][1]) - BigInt(before[0][1]) === 10_000_000n, [before, after]);

    const c = await plotAt(0);
    await p.mouse.move(c.x, c.y);
    check('the pointer readout gives both clocks over the shifted file\'s channel', await until(() => /gps own clock/.test(document.getElementById('hoverTxt')?.textContent ?? '')), await text('#hoverTxt'));
    await p.mouse.move(5, 5);
    await fake(() => (window.__tlmFake.alignResults.xcorr = { knots: [['0', '-3330000000']], residuals: [['1000000000', 400000], ['5000000000', -300000], ['9000000000', 200000]], quality: 0.97, note: 'Matched on accel_x: −3.33 s, r = 0.97', channel: 'accel_x' }));
    await p.selectOption('[data-falign="2"]', 'xcorr');
    check('Cross-correlation names the channel, offset and r', await until(() => /Matched on accel_x: −3\.33 s, r = 0\.97/.test(document.querySelector('.align .anote')?.textContent ?? '')));
    check('it shows the fit', /97%/.test(await text('[data-quality]')) && (await p.$$('.fit circle')).length === 3);
    const range = (await text('[data-resrange]')).replace(/\s+/g, ' ').trim();
    check("with a line at zero and the residuals' range as two numbers (audit, Nov 17)", !!(await p.$('.fit .zero')) && range === '+0.40 −0.30 ms', range);
    check('and a result to keep or undo', await visible('[data-preview]'));
    await p.click('[data-undo]');
    check('Undo puts the map back', (await until(() => !document.querySelector('[data-preview]'))) && JSON.stringify((await calls('groupMaps')).at(-1).knots) === JSON.stringify(after), (await calls('groupMaps')).at(-1));
    await p.selectOption('[data-falign="2"]', 'xcorr');
    await until(() => document.querySelector('[data-keep]'));
    await p.click('[data-keep]');
    check('Keep leaves it applied', !(await visible('[data-preview]')) && /−3\.33/.test(await text('[data-offset]')), await text('[data-offset]'));

    // a method that can't match says why
    await fake(() => (window.__tlmFake.alignResults.timesource = new Error('Both files need a channel named gps_tow')));
    await p.selectOption('[data-falign="2"]', 'timesrc');
    check('a method that fails says why, the map stays', (await until(() => /Both files need a channel named gps_tow/.test(document.querySelector('.align .anote')?.textContent ?? ''))) && /−3\.33/.test(await text('[data-offset]')));

    // Time channel (GPS time of week), ported from the prototype's t_align: the Channel picker names the channel (the option no longer carries a fixed gps_tow), and the note says what matched
    check('alignment offers Time channel and Cross-correlation', await p.$$eval('[data-falign="2"] option', (o) => o.some((x) => x.textContent === 'Time channel') && o.some((x) => /Cross-correlation/.test(x.textContent))));
    const keep = await fake(() => window.__tlmFake.alignResults.xcorr ?? null);
    await fake(() => (window.__tlmFake.alignResults.timesource = { knots: (window.__tlmFake.aligns.length, window.__tlmFake.lastKnots ?? [['0', '-200000000000']]), residuals: [], quality: 1, note: 'gps_tow: −3.33 min', channel: 'gps_tow' }));
    await p.selectOption('[data-falign="2"]', 'timesrc');
    check('Time channel says what it matched on', await until(() => /gps_tow: −3\.33 min/.test(document.querySelector('.align .anote')?.textContent ?? '')), await text('.align .anote'));
    await fake(() => delete window.__tlmFake.alignResults.timesource);
    void keep;
    // lock
    await p.check('[data-lock="2"]');
    check('Lock disables the controls', (await p.isDisabled('[data-falign="2"]')) && (await p.isDisabled('[data-nudge="+"]')));
    await p.uncheck('[data-lock="2"]');

    // Channel prefix
    await p.fill('[data-prefix="2"]', 'GPS');
    await p.press('[data-prefix="2"]', 'Tab');
    check('Channel prefix renames the channels', (await until(() => document.body.innerText.includes('GPS · lat'))) && (await text('#explorer .row.slot[data-slot="2"] .nm')) === 'GPS');
    check('the prefix is saved', (await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').filePrefix))?.[B] === 'GPS');

    // Make primary: the files swap slots and the plotted channel follows its file
    await p.hover('#explorer .row.slot[data-slot="2"]');
    await p.click('#explorer .row.slot[data-slot="2"] [data-makeprimary]');
    check('Make primary regroups with the files swapped', (await until(() => window.__tlmFake.groupSets.length === 2)) && JSON.stringify((await calls('groupSets')).at(-1)) === '[2,1]', await calls('groupSets'));
    check('gps is slot 1 now', await until(() => document.querySelector('#explorer .row.slot[data-slot="1"] .nm')?.textContent === 'GPS'));
    check('the pane keeps its channel (lat is channel 0 now)', (await app('panes')).flat().includes(0), await app('panes'));
    check('the tab is named for its files, the primary first', /^(gps|GPS) \+ /.test(await text('#wsTabs [aria-selected=true] .nm')), await text('#wsTabs [aria-selected=true] .nm'));

    // close a file of the tab
    await p.hover('#explorer .row.slot[data-slot="2"]');
    await p.click('#explorer .row.slot[data-slot="2"] [data-closeslot]');
    check('Close this file leaves one', await until(() => document.querySelectorAll('#explorer .row.slot').length === 0));
    check('and the channels of that file leave the panes', !(await app('panes')).flat().some((c) => c >= 3), await app('panes'));

    // Compare runs: two picked files, starts aligned, a pane per channel both have. A pair aligned before opens as it was
    // left (t_alignrule): the Time channel above is kept for flight|gps 600 ms after it's chosen, which a slow runner
    // reaches before Make primary (Linux CI, Dec 15), so this pair starts with no alignment kept
    await fake(() => ((window.__tlmFake.savedMaps = {}), (window.__tlmFake.timemaps = [])));
    const sel = async (a, b) => {
      await p.click(`#explorer .row.file[data-path="${a}"]`);
      await p.click(`#explorer .row.file[data-path="${b}"]`, { modifiers: ['ControlOrMeta'] });
    };
    await sel(A, B);
    check('two picked files offer Compare and Open together', (await visible('[data-fsel="compare"]')) && (await visible('[data-fsel="together"]')));
    await p.click('[data-fsel="compare"]');
    check('the compare tab is named for both', await until(() => /flight vs gps/i.test(document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent ?? '')), await text('#wsTabs [aria-selected=true] .nm'));
    check('starts are aligned', await until(() => window.__tlmFake.aligns.at(-1)?.method.method === 'starts'));
    check('one pane pairs the shared channel of both files', (await until(() => window.__tlmApp.panes().length === 1)) && JSON.stringify(await app('panes')) === '[[0,8]]', await app('panes'));

    // Open together: the first is the primary, the others follow on its timeline
    const C = `${DIR}/bench.tlm`;
    await sel(C, `${DIR}/scope.tlm`);
    await p.click('[data-fsel="together"]');
    check('Open together: one tab, two slots', await until(() => /^bench/.test(document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent ?? '') && document.querySelectorAll('#explorer .row.slot').length === 2));
    check('separate runs line up at their starts', /starts aligned/.test(await text('#explorer .row.slot[data-slot="2"] [data-asum]')) || /same clock/.test(await text('#explorer .row.slot[data-slot="2"] [data-asum]')));
    // D-ui-45: the folder's rows mark every file of the tab, with its slot and alignment
    check('every file of the tab is marked in the tree, with its slot number', await until(() => document.querySelectorAll('#explorer .row.file.slotted').length === 2) && (await p.$$eval('#explorer .row.file.slotted [data-fslot]', (e) => e.map((x) => x.textContent))).join() === '1,2');
    check('file 1 reads as the tab, with how many files, and file 2 says its alignment', /2 files/.test(await text('#explorer .row.file.slotted:has([data-fslot="1"]) [data-fslotmeta]')) && /starts aligned|same clock/.test(await text('#explorer .row.file.slotted:has([data-fslot="2"]) [data-fslotmeta]')));
    // D-ui-10: quiet rows, the unit and the pane show on hover
    const op = (sel) => p.$eval(sel, (e) => getComputedStyle(e).opacity);
    const u = '#explorer .row.chan .unit';
    if (await p.$(u)) {
      await p.mouse.move(5, 5);
      check('a channel row\'s unit is quiet until the pointer is on it', (await op(u)) === '0');
      await p.hover('#explorer .row.chan');
      check('and shows on hover', await until(() => getComputedStyle(document.querySelector('#explorer .row.chan .unit')).opacity === '1'));
    }
    // closing the tabs Open together and Compare made takes the slot numbers and the marks with it (owner, Nov 15)
    // (the compare tab goes last, so the window empties while it is in front)
    for (let n = 0; n < 8; n++) {
      const other = await p.$('#wsTabs .wstab:not(:has-text("vs")) .tx');
      if (!other) break;
      await other.click({ force: true });
      await p.waitForTimeout(150);
    }
    check('the compare tab is the one left', (await p.$$eval('#wsTabs .wstab .nm', (t) => t.map((x) => x.textContent))).join() === 'flight vs GPS', await p.$$eval('#wsTabs .wstab .nm', (t) => t.map((x) => x.textContent)));
    await p.click('#wsTabs [aria-selected=true] .tx');
    check('with every tab closed, no slot rows or numbers stay in Explorer', await until(() => document.querySelectorAll('#explorer .row.slot, #explorer .row.file.slotted, #explorer [data-fslot]').length === 0), await p.evaluate(() => [...document.querySelectorAll('#explorer .row.slot')].length));
  },
  { files, launch: null },
);
