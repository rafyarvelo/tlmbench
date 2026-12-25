// The File stats tab (owner, Dec 12): a row per file of the folder, the files in tabs or the ones picked, with the
// channels' numbers across. Read as it shows, three at a time, only what is missing; sorted by any header; numbers far
// from the other files' marked; other units and missing channels said; opened from its row, or at a min or max; CSV;
// Stop; kept with the session.
import { run } from './lib.js';

const DIR = '/data/flights';
const CH = ['time', 'temp', 'volt', 'mode'];
const f = (temp, x = {}) => ({
  channels: CH, units: ['s', 'C', 'V', ''], timeColumn: 'time', labels: { mode: ['A', 'B'] }, start: Date.UTC(2026, 9, 12, 8, 30), seconds: 600,
  nums: { temp: { unit: 'C', min: 20, max: temp, mean: temp / 2, maxAt: 90 }, volt: { unit: 'V', min: 21.5, max: 25.2, mean: 23.1 } },
  ...x,
});
const files = {
  [`${DIR}/run-1.tlm`]: f(70),
  [`${DIR}/run-2.tlm`]: f(71),
  [`${DIR}/run-3.tlm`]: f(96.5),
  [`${DIR}/run-4.tlm`]: f(69.5),
  [`${DIR}/run-5.tlm`]: f(70.5, { seconds: 12 }),
  [`${DIR}/run-10.tlm`]: f(70.2),
  // Kelvin, where the others are in Celsius
  [`${DIR}/kelvin.tlm`]: f(343, { nums: { temp: { unit: 'K', min: 293, max: 343, mean: 318 }, volt: { unit: 'V', min: 21.5, max: 25.2, mean: 23.1 } } }),
  [`${DIR}/bad.tlm`]: { broken: 'the header is cut short' },
  // in a sub-folder, without `temp`, and counted from its start
  [`${DIR}/archive/gps.csv`]: { channels: ['volt', 'lat'], units: ['V', 'deg'], seconds: 600, relative: true, derived: ['speed'], nums: { volt: { unit: 'V', min: 21.5, max: 25.1, mean: 23.1 } } },
  [`${DIR}/archive/old.tlm`]: f(70.1),
};
const N = Object.keys(files).length;

run(
  'filestats',
  async ({ p, check, until, fake, text, visible }) => {
    const names = () => p.$$eval('#statsTab [data-srow] .name', (n) => n.map((x) => x.textContent));
    const cell = (file, col) => p.evaluate(([file, col]) => [...document.querySelectorAll('#statsTab [data-srow]')].find((r) => r.querySelector('.name').textContent === file)?.querySelector(`[data-scol="${CSS.escape(col)}"]`)?.textContent.trim(), [file, col]);
    const idle = (n = N) => until((n) => !document.querySelector('#statsTab [data-sstop]') && document.querySelectorAll('#statsTab [data-srow]').length === n && !document.querySelector('#statsTab [data-swhy="waiting"]'), n, 10000);
    const reads = () => fake(() => window.__tlmFake.fileStatReads.map((r) => ({ path: r.path.split('/').pop(), channels: r.channels })));
    const tab = () => text('#wsTabs [aria-selected="true"]');

    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await until(() => document.querySelectorAll('#explorer .row.file').length >= 8);

    // from the + menu: the folder
    await p.click('#wsTabNew');
    check('the + menu offers the folder and the files in tabs', /every file in flights/.test(await text('.addmenu [data-newstats="folder"]')) && /files open in tabs/.test(await text('.addmenu [data-newstats="tabs"]')));
    await p.click('.addmenu [data-newstats="folder"]');
    check('File stats opens as a tab of its own, in front', await until(() => /File stats · flights/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '')), await tab());
    check('it reads every recording by itself, the sub-folder’s too', await idle(), await text('#statsTab'));
    // the first file that can be read says which channels there are (bad.tlm can't), then each is read for their numbers
    check('it starts with the first channels of the first file that reads, not its time or its text', (await p.$$eval('#statsTab [data-sch]', (c) => c.map((x) => x.dataset.sch))).join() === 'temp,volt' && (await reads()).slice(0, 2).map((r) => `${r.path}:${r.channels}`).join() === 'bad.tlm:,kelvin.tlm:', await reads());
    check('each file is read once for them', (await reads()).slice(2).length === N - 1 && (await reads()).slice(2).every((r) => r.channels.join() === 'temp,volt'), await reads());

    // the channels: pick temp and volt
    await p.click('#statsTab [data-spick="channels"]');
    const listed = await p.$$eval('.statsmenu [data-spickch]', (c) => c.map((x) => x.innerText.replace(/\s+/g, ' ').trim()));
    check('the picker lists every channel with its unit and how many files have it, text channels left out', listed.some((l) => /^temp\s*C · in 8 of 9$/.test(l)) && listed.some((l) => /^volt\s*V$/.test(l)) && listed.some((l) => /^ƒ speed\s*W · in 1 of 9$/.test(l)) && !listed.some((l) => /^mode/.test(l)), listed);
    await p.click('.statsmenu [data-snone]');
    check('Clear takes every channel off', (await p.$$('#statsTab [data-sch]')).length === 0);
    await p.fill('.statsmenu [data-sfind]', 'tem');
    check('typing finds a channel', (await p.$$eval('.statsmenu [data-spickch]', (c) => c.map((x) => x.dataset.spickch))).join() === 'temp');
    await p.click('.statsmenu [data-spickch="temp"]');
    await p.fill('.statsmenu [data-sfind]', '');
    await p.click('.statsmenu [data-spickch="volt"]');
    await p.keyboard.press('Escape');
    await idle();
    check('min, max and mean of each across, its unit in the header', (await p.$$eval('#statsTab [data-ssort]', (h) => h.map((x) => x.dataset.ssort.replace('\n', ' ')))).join('|') === 'file|start|length|temp min|temp max|temp mean|volt min|volt max|volt mean|odd' && /temp\s*C/.test(await text('#statsTab [data-sch="temp"]')), await p.$$eval('#statsTab [data-ssort]', (h) => h.map((x) => x.dataset.ssort)));
    check('a file’s numbers read in the channel’s decimals', (await cell('run-3.tlm', 'temp\nmax')).startsWith('96.5') && /^00:10:00/.test(await cell('run-1.tlm', 'length')), [await cell('run-3.tlm', 'temp\nmax'), await cell('run-1.tlm', 'length')]);

    // what stands out
    check('two files stand out: the hot one and the short one', await until(() => /2 stand out/.test(document.querySelector('#statsTab [data-ssaid]')?.textContent ?? '')), await text('#statsTab [data-ssaid]'));
    const odd = () => p.$$eval('#statsTab td.odd', (c) => c.map((x) => `${x.closest('tr').querySelector('.name').textContent} ${x.dataset.scol.replace('\n', ' ')} ${x.querySelector('.mark').textContent}`));
    check('...with their numbers marked, above or below', (await odd()).sort().join(', ') === 'run-3.tlm temp max ▲, run-3.tlm temp mean ▲, run-5.tlm length ▼', await odd());
    check('a file in another unit says it and isn’t compared', /^343.*K$/.test(await cell('kelvin.tlm', 'temp\nmax')), await cell('kelvin.tlm', 'temp\nmax'));
    check('a file without the channel shows a dash', (await cell('gps.csv', 'temp\nmax')) === '–');
    check('a file that can’t be read says why in its row, and the line counts it', /Couldn't be read: the header is cut short/.test(await text('#statsTab [data-swhy="error"]')) && /1 couldn't be read/.test(await text('#statsTab [data-ssaid]')), await text('#statsTab [data-swhy="error"]'));
    check('a file from a sub-folder says which', /gps\.csv\s*archive/.test(await p.evaluate(() => [...document.querySelectorAll('#statsTab .fnm')].map((x) => x.innerText.replace(/\s+/g, ' ')).join('|'))));
    check('a start is a date; a file counted from its start has none', /2026-10-12 08:30/.test(await text('#statsTab tbody')));

    // sorting
    check('files start in name order, numbers in them counted (run-2 before run-10)', (await names()).indexOf('run-2.tlm') < (await names()).indexOf('run-10.tlm'), await names());
    await p.click('#statsTab [data-soddfirst]');
    check('the line’s button puts the odd files first, the most marked first', (await names()).slice(0, 2).join() === 'run-3.tlm,run-5.tlm', await names());
    const byMax = () => p.evaluate(() => [...document.querySelectorAll('#statsTab [data-ssort]')].find((x) => x.dataset.ssort === 'temp\nmax').click());
    await byMax();
    check('a number’s header sorts by it, the largest first, files without one last', (await names())[0] === 'kelvin.tlm' && (await names())[1] === 'run-3.tlm' && ['bad.tlm', 'gps.csv'].includes((await names()).at(-1)), await names());
    await byMax();
    check('a second click turns it, those without still last', (await names())[0] === 'run-4.tlm' && ['bad.tlm', 'gps.csv'].includes((await names()).at(-1)), await names());
    check('the header says which way', (await p.evaluate(() => [...document.querySelectorAll('#statsTab th[aria-sort]')].map((t) => t.getAttribute('aria-sort')).join())) === 'ascending');

    // the numbers shown
    const n0 = (await reads()).length;
    await p.click('#statsTab [data-spick="stats"]');
    await p.click('.statsmenu [data-sstat="min"]');
    await p.click('.statsmenu [data-sstat="mean"]');
    check('the last number can’t be unticked', await p.$eval('.statsmenu [data-sstat="max"]', (e) => e.disabled));
    await p.click('.statsmenu [data-sstat="count"]');
    await p.keyboard.press('Escape');
    check('other numbers show at once, nothing read again', (await cell('run-1.tlm', 'temp\ncount')) === '6,000' && (await reads()).length === n0, [await cell('run-1.tlm', 'temp\ncount'), (await reads()).length - n0]);
    check('a new tab starts with them', (await p.evaluate(() => window.__tlmSettings.get('fileStatsShow'))).join() === 'max,count');

    // another channel reads only the files that have it, for it
    await p.click('#statsTab [data-spick="channels"]');
    await p.click('.statsmenu [data-spickch="speed"]');
    await p.keyboard.press('Escape');
    // its cells wait for the read, not its rows: idle alone could look before the read began
    await until((n) => window.__tlmFake.fileStatReads.length > n, n0);
    await idle();
    const more = (await reads()).slice(n0);
    check('another channel is read only where it is, on its own', more.length === 1 && more[0].path === 'gps.csv' && more[0].channels.join() === 'speed', more);
    await p.evaluate(() => document.querySelector('#statsTab [data-sch="speed"] .chx').click());
    check('its × leaves it out', !(await p.$('#statsTab [data-sch="speed"]')));

    // CSV
    await fake(() => (window.__tlmFake.savePick = '/tmp/stats.csv'));
    await p.click('#statsTab [data-scsv]');
    const w = await until(() => window.__tlmFake.written, null, 3000);
    check('the table as CSV, a row per file as sorted, with what stands out and why a file is missing', !!w && w.path === '/tmp/stats.csv' && w.text.startsWith('file,start,length_s,temp max [C],temp count,volt max [V],volt count,stands_out,other_units,error\n') && /\/run-3\.tlm,2026-10-12 08:30:00,600,96\.5,6000,25\.2,6000,temp max,,\n/.test(w.text) && /kelvin\.tlm.*,temp in K,/.test(w.text) && /bad\.tlm,.*the header is cut short\n/.test(w.text) && w.text.trim().split('\n').length === N + 1, w && w.text);

    // open a file: its name; a max, there
    await p.evaluate(() => [...document.querySelectorAll('#statsTab [data-srow]')].find((r) => r.querySelector('.name').textContent === 'run-3.tlm').querySelector('[data-sat="max"]').click());
    check('a max opens its file with cursor A there and the channel charted', await until(() => /run-3/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '') && window.__tlmApp.cursors().A != null, null, 6000), await p.evaluate(() => window.__tlmApp.cursors()));
    check('...at the time the core gave', (await p.evaluate(() => String(window.__tlmApp.cursors().A))) === String(BigInt(Date.UTC(2026, 9, 12, 8, 30)) * 1000000n + 90000000000n), await p.evaluate(() => String(window.__tlmApp.cursors().A)));
    const toStats = () => p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /File stats · flights/.test(t.innerText)).click());
    const n1 = (await reads()).length;
    await toStats();
    check('back on the tab it is as it was, not read again', (await idle()) && (await reads()).length === n1 && (await names())[0] === 'run-4.tlm');
    await p.evaluate(() => [...document.querySelectorAll('#statsTab [data-srow]')].find((r) => r.querySelector('.name').textContent === 'run-2.tlm').querySelector('[data-sopen]').click());
    check('a file’s name opens it', await until(() => /run-2/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 6000));
    check('Explorer’s open files don’t count the tab', !/flights/.test(await text('#openFiles')) && /run-2/.test(await text('#openFiles')), await text('#openFiles'));

    // the files in tabs, from the tab's Files menu
    await toStats();
    await p.click('#statsTab [data-spick="files"]');
    await p.click('.statsmenu [data-sfrom="tabs"]');
    check('Files lists the ones open in tabs instead, in the same tab', await until(() => /File stats · open files/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '')) && (await until(() => document.querySelectorAll('#statsTab [data-srow]').length === 2)) && (await names()).join() === 'run-2.tlm,run-3.tlm', await names());
    check('with the channels it had', (await p.$$eval('#statsTab [data-sch]', (c) => c.map((x) => x.dataset.sch))).join() === 'temp,volt');
    await p.click('#statsTab [data-spick="files"]');
    await p.click('.statsmenu [data-sfrom="folder"]');
    await idle();

    // a table opened from a file starts with the selected pane's channels
    await p.click('#explorer .row.file[data-path$="run-2.tlm"]');
    await p.dblclick('#explorer .row.file[data-path$="run-2.tlm"]');
    await until(() => /run-2/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '') && document.querySelectorAll('#stack [data-pane]').length > 0);
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [2] }, { channels: [1] }]));
    await p.click('#wsTabNew');
    await p.click('.addmenu [data-newstats="tabs"]');
    await until(() => /File stats · open files/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''));
    await idle(2);
    const first = await p.$$eval('#statsTab [data-sch]', (c) => c.map((x) => x.dataset.sch));
    check('a table opened from a file starts with the channels of its selected pane', first.join() === 'volt', first);
    await p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /open files/.test(t.innerText)).querySelector('.tx').click());

    // files picked, and a sub-folder, from Explorer
    if (!(await visible('#explorer'))) await p.click('[data-rail="explorer"]');
    await p.click('#explorer .row.file[data-path$="run-1.tlm"]');
    await p.click('#explorer .row.file[data-path$="run-3.tlm"]', { modifiers: ['ControlOrMeta'] });
    await p.click('#explorer .row.file[data-path$="run-3.tlm"]', { button: 'right' });
    await p.click('.filemenu [data-fm="many-stats"]');
    check('files picked in Explorer have a table of their own', await until(() => /File stats · 2 files/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '')) && (await idle(2)) && (await names()).join() === 'run-1.tlm,run-3.tlm', await names());
    check('with two files nothing is said to stand out', !/stand/.test(await text('#statsTab [data-ssaid]')), await text('#statsTab [data-ssaid]'));
    await p.click('#explorer .row.dir[data-path$="archive"]', { button: 'right' });
    await p.click('.filemenu [data-dm="stats"]');
    check('a folder’s right-click lists that folder', await until(() => /File stats · archive/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '')) && (await idle(2)) && (await names()).sort().join() === 'gps.csv,old.tlm', await names());

    // Read again, and Stop
    await toStats();
    await idle();
    await fake(() => (window.__tlmFake.holdFileStats = true));
    await p.click('#statsTab [data-sread]');
    check('Read again reads them all, three at a time, and says how far', await until(() => window.__tlmFake.fileStatsHeld.length === 3) && new RegExp(`Reading 0 of ${N}`).test(await text('#statsTab [data-sread]')), await text('#statsTab [data-sread]'));
    await fake(() => window.__tlmFake.releaseFileStats());
    await until((n) => new RegExp(`Reading 1 of ${n}`).test(document.querySelector('#statsTab [data-sread]').textContent), N);
    // the next file's read takes its place
    await until(() => window.__tlmFake.fileStatsHeld.length === 3);
    const n2 = (await reads()).length;
    await p.click('#statsTab [data-sstop]');
    check('Stop ends it: the one read stays, the rest say not read', await until(() => !document.querySelector('#statsTab [data-sstop]')) && (await p.$$eval('#statsTab [data-swhy="waiting"]', (c) => c.map((x) => x.textContent.trim()))).join() === Array(N - 1).fill('not read').join(), await text('#statsTab tbody'));
    check('the core is told to stop the ones it was reading, and no other starts', (await until(() => window.__tlmFake.fileStatsHeld.length === 0)) && (await p.waitForTimeout(200), (await reads()).length) === n2, [await fake(() => window.__tlmFake.fileStatsHeld.length), (await reads()).length - n2]);
    // Stop as the reads are on their way to the core: they never begin, and the tab doesn't start others
    await fake(() => (window.__tlmFake.slow = { ...window.__tlmFake.slow, file_stats: 400 }));
    await p.click('#statsTab [data-sread]');
    await until(() => !!document.querySelector('#statsTab [data-sstop]'));
    await p.click('#statsTab [data-sstop]');
    await p.waitForTimeout(700);
    check('a read stopped before the core began it never runs', (await reads()).length === n2 && (await fake(() => window.__tlmFake.fileStatsHeld.length)) === 0 && !(await p.$('#statsTab [data-sstop]')), (await reads()).length - n2);
    await fake(() => delete window.__tlmFake.slow.file_stats);
    await fake(() => (window.__tlmFake.holdFileStats = false));
    check('the button offers the rest', (await text('#statsTab [data-sread]')) === `Read the other ${N - 1}`, await text('#statsTab [data-sread]'));
    await p.click('#statsTab [data-sread]');
    check('...and reads only those', (await idle()) && (await reads()).length === n2 + N - 1, (await reads()).length - n2);

    // kept with the session
    const kept = await until(() => window.__tlmSettings.get('sessions')?.['/data/flights']?.stats);
    check('the session keeps the tabs with what they show', kept?.length === 3 && kept[0].spec.channels.join() === 'temp,volt' && kept[0].spec.stats.join() === 'max,count' && (await p.evaluate(() => window.__tlmSettings.get('sessions')['/data/flights'].activeStats)) === 'folder:/data/flights', kept);
    await p.click('#wsTabs [aria-selected="true"] .tm');
    check('its tab menu has no layout actions, and says what it is', !(await p.$('.tabmenu [data-ws="saveas"]')) && /Every file's statistics/.test(await text('#wsStatus')), await text('#wsStatus'));
    await p.keyboard.press('Escape');
    // a Report tab among them, and the next launch's folder is read late: the tabs still come back where they were
    await p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /File stats · archive/.test(t.innerText)).querySelector('.tx').click());
    await p.click('[data-rail="checks"]');
    await p.click('#checksBody [data-cfolder]');
    await until(() => !!document.querySelector('#reportTab'));
    await p.click('[data-rail="explorer"]');
    await p.click('#explorer .row.dir[data-path$="archive"]', { button: 'right' });
    await p.click('.filemenu [data-dm="stats"]');
    await toStats();
    const strip = () => p.$$eval('#wsTabs .wstab .nm', (n) => n.map((x) => x.textContent));
    const was = await strip();
    check('a Report tab stands between File stats tabs', was.findIndex((n) => /^Report · /.test(n)) === was.length - 2 && /archive/.test(was.at(-1)), was);
    await until((n) => window.__tlmSettings.get('sessions')?.['/data/flights']?.reports?.length === 1 && window.__tlmSettings.get('sessions')['/data/flights'].stats.length === n, 3);
    await p.evaluate(() => sessionStorage.setItem('late', '1'));
    await p.reload();
    await until((n) => !!window.__tlmFake?.releaseListing && document.querySelectorAll('#wsTabs .wstab').length === n && !!document.querySelector('#statsTab'), was.length - 1, 8000);
    check('before the folder is read, the tabs but the Report are back in order, and nothing is read', (await strip()).join() === was.filter((n) => !/^Report/.test(n)).join() && (await reads()).length === 0, [await strip(), (await reads()).length]);
    await p.evaluate(() => sessionStorage.removeItem('late'));
    await fake(() => ((window.__tlmFake.holdListing = false), window.__tlmFake.releaseListing()));
    check('...then the Report takes its place among them', await until((w) => [...document.querySelectorAll('#wsTabs .wstab .nm')].map((x) => x.textContent).join() === w, was.join()), [was, await strip()]);
    check('a restart brings the tab back in front and reads it once the folder is', await until(() => /File stats · flights/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 8000) && (await idle()) && (await p.$$eval('#statsTab [data-sch]', (c) => c.map((x) => x.dataset.sch))).join() === 'temp,volt', await tab());

    // a derived channel's numbers follow its recipe, and what its expression names (review, Dec 24)
    const GPS = `${DIR}/archive/gps.csv`;
    const speed = (max) => fake(([p, max]) => (window.__tlmFake.files[p].nums.speed = { unit: 'W', min: 0, max, mean: max / 2 }), [GPS, max]);
    const since = async (n) => (await reads()).slice(n);
    const showChannel = async (c) => {
      await p.click('#statsTab [data-spick="channels"]');
      await p.click(`.statsmenu [data-spickch="${c}"]`);
      await p.keyboard.press('Escape');
    };
    const shows = (col, re) => until(([col, re]) => new RegExp(re).test(document.querySelector(`#statsTab [data-srow*="gps"] [data-scol="${col}\\a max"]`)?.textContent.trim() ?? ''), [col, re], 6000);
    await fake(() => window.__tlmFake.recipes.push({ name: 'speed', expr: 'volt * 2', unit: 'W', automatic: true }));
    await speed(5);
    await showChannel('speed');
    check('a derived channel is in the table', await shows('speed', '^5\\.?0*$'), await cell('gps.csv', 'speed\nmax'));
    await idle();
    let n3 = (await reads()).length;
    await p.click('#exMore');
    await p.click('.exmenu [data-ex="recipes"]');
    await until(() => !!document.querySelector('#recipesDlg [data-recipe="speed"]'));
    // the app hears of the recipe this test gave the core only now
    await until((n) => window.__tlmFake.fileStatReads.length === n, n3 + N);
    await idle();
    n3 = (await reads()).length;
    await speed(9);
    // the manager's Duplicate, Delete and the tick for any file all save the library; so does an edit
    await p.evaluate(() => document.querySelector('#recipesDlg [data-recipe="speed"] [data-dup]').click());
    check('a change to the recipes reads the files again, with the tab in front', await shows('speed', '^9\\.?0*$') && (await idle()) && (await since(n3)).length === N, [await cell('gps.csv', 'speed\nmax'), (await since(n3)).length]);
    await p.keyboard.press('Escape');

    await p.evaluate(() => [...document.querySelectorAll('#statsTab [data-srow]')].find((r) => r.querySelector('.name').textContent === 'run-2.tlm').querySelector('[data-sopen]').click());
    await until(() => /run-2/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 6000);
    await speed(12);
    await p.evaluate(() => window.__tlmSettings.set('limits', { volt: { wh: 25 } }));
    n3 = (await reads()).length;
    await toStats();
    check('a limit changed elsewhere: only the derived channel is read again', await shows('speed', '^12\\.?0*$') && (await since(n3)).map((r) => `${r.path} ${r.channels}`).join() === 'gps.csv speed', await since(n3));
    n3 = (await reads()).length;
    await p.evaluate(() => window.__tlmSettings.set('chdisp', { volt: { scale: 2 } }));
    check('a channel’s scale changed: read again with it, with the tab in front', await until((n) => window.__tlmFake.fileStatReads.length === n, n3 + N) && (await fake(() => window.__tlmFake.fileStatReads.at(-1).adjust[0]?.scale)) === 2, (await since(n3)).length);
    await idle();

    // a plugin that decodes files: its settings chosen in another window, then its own file built again
    n3 = (await reads()).length;
    await fake(() => window.__tlmFake.chosenElsewhere('demo', { settings: { scale: '2' }, files: {} }));
    check('a plugin’s settings changed: read again', (await until((n) => window.__tlmFake.fileStatReads.length === n, n3 + N)) && (await idle()), (await since(n3)).length);
    n3 = (await reads()).length;
    await fake(() => window.__tlmFake.pluginsChanged());
    check('a plugin built again: read again', (await until((n) => window.__tlmFake.fileStatReads.length === n, n3 + N)) && (await idle()), (await since(n3)).length);
    n3 = (await reads()).length;
    await fake(() => window.__tlmFake.chosenElsewhere('peak', { settings: { hold: '1' }, files: {} }));
    await p.waitForTimeout(400);
    check('an alignment plugin reads no file: nothing is read again', (await reads()).length === n3, (await since(n3)).length);

    // another tab clicked while the core is busy: it is the one shown, and keeps its file (review, Dec 24)
    await p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /run-2/.test(t.innerText)).click());
    await until(() => !document.querySelector('#statsTab'));
    await fake(() => (window.__tlmFake.holdExprEnv = true));
    await toStats();
    await p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /run-2/.test(t.innerText)).click());
    await until(() => !!window.__tlmFake.releaseExprEnv);
    await fake(() => window.__tlmFake.releaseExprEnv());
    await p.waitForTimeout(200);
    check('a tab clicked while File stats was coming up stays, with its file', !(await p.$('#statsTab')) && /run-2/.test(await tab()) && (await p.$$('#stack [data-pane]')).length > 0 && (await p.$$('#explorer .row.chan')).length > 0, [await tab(), (await p.$$('#stack [data-pane]')).length]);

    // a file of several packet types: a row each, opened at its type (review, Dec 24)
    await fake(() => {
      const f = window.__tlmFake;
      f.bin('/data/logs/log.bin', { spec: { channels: ['acc'], samples: 1000, rate: 100, parts: {
        imu: { channels: ['gx', 'gy'], samples: 1000, rate: 100, seconds: 10, nums: { gx: { min: -1, max: 3 }, gy: { min: -2, max: 4 } } },
        gps: { channels: ['alt', 'lat'], samples: 100, rate: 10, seconds: 10, nums: { alt: { min: 10, max: 412, maxAt: 4 }, lat: { min: 1, max: 2 } } },
      } } });
      f.decoders.log = { schema: 1, name: 'Log', files: ['log*.bin'], endian: 'little', header_size: 0, record_size: 0, time: { source: 'index' }, fields: [], packet_types: [{ name: 'imu' }, { name: 'gps' }], packets: { header_size: 4, checksum: 'none', compression: 'none' } };
      f.pickFolder = '/data/logs';
    });
    await p.click('#exFolder');
    await p.click('.exmenu [data-ex="open-folder"]');
    await until(() => !!document.querySelector('#explorer .row.file[data-path$="log.bin"]'));
    await p.click('#wsTabNew');
    await p.click('.addmenu [data-newstats="folder"]');
    check('a packet file has a row per type', await until(() => document.querySelectorAll('#statsTab [data-srow]').length === 2) && (await idle(2)) && (await names()).join() === 'log.bin · gps,log.bin · imu', await names());
    await showChannel('alt');
    await until(() => !!document.querySelector('#statsTab [data-srow$="gps"] [data-scol="alt\\a max"] [data-sat]'));
    const rowClick = (part, sel) => p.evaluate(([part, sel]) => [...document.querySelectorAll('#statsTab [data-srow]')].find((r) => r.querySelector('.name').textContent === `log.bin · ${part}`).querySelector(sel).click(), [part, sel]);
    const at4 = String(1767225600000000000n + 4000000000n);
    const charted = () => p.evaluate(() => window.__tlmApp.panes().flat());
    await rowClick('gps', '[data-scol="alt\\a max"] [data-sat]');
    check('a max of the second type opens the file with that type’s channel charted, and cursor A there', await until((t) => String(window.__tlmApp.cursors()?.A) === t, at4, 8000) && (await charted()).includes(2) && (await p.$$('#explorer .row.slot')).length === 2, [await p.evaluate(() => window.__tlmApp.cursors()), await charted()]);
    const back = () => p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /File stats · logs/.test(t.innerText)).click());
    await back();
    await idle(2);
    await rowClick('gps', '[data-sopen]');
    check('its name brings the tab that holds it, and opens nothing new', await until(() => !document.querySelector('#statsTab')) && (await p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].filter((t) => /log\.bin/.test(t.innerText)).length)) === 1, await tab());
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }]));
    await back();
    await idle(2);
    await rowClick('gps', '[data-scol="alt\\a max"] [data-sat]');
    check('a channel no pane shows gets one: the type’s own, numbered in its slot', await until(() => window.__tlmApp.panes().flat().includes(2), null, 6000), await charted());
    // its slot closed: the type opens in a tab of its own
    await p.hover('#explorer .row.slot[data-slot="2"]');
    await p.click('#explorer .row.slot[data-slot="2"] [data-closeslot]');
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 0);
    await back();
    await idle(2);
    await rowClick('gps', '[data-scol="alt\\a max"] [data-sat]');
    check('a type its file’s tab no longer holds opens by itself, its channel charted', await until(() => /log\.bin · gps/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '') && window.__tlmApp.panes().flat().includes(0), null, 6000) && (await until((t) => String(window.__tlmApp.cursors()?.A) === t, at4)), [await tab(), await charted()]);
  },
  {
    files,
    launch: null,
    setup: (fake) => {
      if (sessionStorage.getItem('late')) fake.holdListing = true;
      fake.checkSets = [{ schema: 1, name: 'Limits', runs_on_any_file: false, info_groups: [], check: [{ name: 'Volts', kind: 'check', group: 'Power', expect: 'volt > 20', severity: 'fail', grace: 0, settle: 0, enabled: true }] }];
      const plugin = (name, kind) => ({ file: `${name}.wasm`, path: `/plugins/${name}.wasm`, tier: 'wasm', kind, name, version: '0.1.0', description: null, shared: false, status: { state: 'loaded' }, choice_key: name, choice: { settings: {}, files: {} } });
      fake.plugins = fake.pluginFiles = [plugin('demo', 'decoder'), plugin('peak', 'estimator')];
    },
  },
);
