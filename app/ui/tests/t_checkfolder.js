// The Report tab (S5.3-15): Run on folder… opens a tab of its own in the strip that runs one set on every recording in
// Explorer's folder: files × groups in a grid; each check's pass rate, sorted and filtered by group, with a trend in date
// order (a summary value as a line; a point opens its file); results as CSV; kept with the set and in the session, back
// as it was without running; a click on a cell opening that file at its first violation in the group.
import { run } from './lib.js';

const DIR = '/data/flights';
const CH = ['motor_rpm', 'battery_v', 'flight_mode'];
const files = {
  [`${DIR}/flight_0412.tlm`]: { channels: CH },
  [`${DIR}/flight_0418.tlm`]: { channels: CH },
  [`${DIR}/flight_0415.tlm`]: { channels: CH },
  [`${DIR}/gps_logger.csv`]: { channels: ['lat', 'lon'] },
  // in a sub-folder: the run goes into folders too (S5.3-15)
  [`${DIR}/archive/flight_0301.tlm`]: { channels: CH },
  '/data/bench/esc.csv': { channels: ['rpm'] },
};
const day = (d) => String(BigInt(Date.UTC(2026, 9, d)) * 1000000n);
const SET2 = {
  schema: 1,
  name: 'Power check',
  runs_on_any_file: false,
  info_groups: [],
  check: [{ name: 'Battery above 22 V', kind: 'check', group: 'Battery', expect: 'battery_v > 22', severity: 'warn', grace: 0, settle: 0, enabled: true }],
};
const SET = {
  schema: 1,
  name: 'Flight acceptance',
  runs_on_any_file: false,
  info_groups: [],
  check: [
    { name: 'RPM below 7500', kind: 'check', group: 'Propulsion', expect: 'motor_rpm < 7500', severity: 'fail', grace: 0, settle: 0, enabled: true },
    { name: 'Battery above 21 V', kind: 'check', group: 'Power', expect: 'battery_v > 21', severity: 'fail', grace: 0, settle: 0, enabled: true },
  ],
};

run(
  'checkfolder',
  async ({ p, check, until, fake, text, settingsLS }) => {
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await until(() => document.querySelectorAll('#explorer .row.dir, #explorer .row.file').length >= 4);
    await p.click('[data-rail="checks"]');
    await p.click('#checksBody [data-cfolder]');
    // S5.3-15 (owner Nov 17): the report is a tab of its own in the strip
    check('Run on folder opens a Report tab in the strip, in front', await until(() => /Report · Flight acceptance/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '')));
    check('it fills the centre, with the set to report', !!(await p.$('#reportTab')) && /^Flight acceptance/.test((await text('#reportTab [data-ffold-set]')).trim()), await text('#reportTab [data-ffold-set]'));
    await p.click('#reportTab [data-frun]');
    const done = await until(() => document.querySelectorAll('#reportTab .cgrid tbody tr').length === 5 && document.querySelector('#reportTab [data-frun]').textContent === 'Run again', null, 10000);
    check('the folder run checks every recording', done);
    // audit Nov 22: the run's time written as the trend's dates are, not in the locale's form beside them
    check("the run's time reads 2026-11-22 19:57", /^Run \d{4}-\d\d-\d\d \d\d:\d\d$/.test(await text('#reportTab [data-fwhen]')), await text('#reportTab [data-fwhen]'));
    // audit Nov 22: the all-panes Charts, Tables, Both had nothing to act on here
    check('the sidebar says where the checks of a file show, not to open a recording', await until(() => /Open a file from it/.test(document.querySelector('#checksBody [data-creport]')?.textContent ?? '')) && !/Open a recording/.test(await text('#checksBody')), await text('#checksBody'));
    check('the Report tab has no panes for Charts, Tables or Both', await p.$$eval('[data-allmode]', (b) => b.length === 3 && b.every((x) => x.disabled)));
    const grid = await p.evaluate(() => [...document.querySelectorAll('#reportTab .cgrid tbody tr')].map((tr) => [...tr.children].map((td) => td.innerText.replace(/\s+/g, ' ').trim()).join(' | ')));
    check("files × groups, the sub-folder's too", grid.length === 5 && grid.some((r) => /flight_0301/.test(r)) && grid.some((r) => /flight_0418/.test(r)) && grid.some((r) => /gps_logger/.test(r)), grid);
    check('the core ran the set once on each, by path', (await fake(() => window.__tlmFake.checkRuns.filter((r) => r.folder).length)) === 5);
    check('a failing file shows Fail in its group', grid.some((r) => /flight_0418.*Fail/.test(r)), grid);
    check("a file without the channels says it can't run", grid.some((r) => /gps_logger.*can't run/i.test(r)), grid.find((r) => /gps_logger/.test(r)));

    // pass rates and trends
    await p.click('#reportTab [data-ftab="report"]');
    const rows = () => p.evaluate(() => [...document.querySelectorAll('#reportTab .creport tbody tr')].map((tr) => ({ t: tr.innerText.replace(/\s+/g, ' ').trim(), pts: tr.querySelectorAll('.tspark circle').length, line: !!tr.querySelector('[data-tline]') })));
    const rep = await rows();
    check('each check with its pass rate', rep.length === 2 && rep.every((r) => /\d+ of \d+ files|not run/.test(r.t)), rep);
    const rpm = rep.find((r) => /RPM below 7500/.test(r.t));
    check('RPM passed in 3 of 4 files (the one without channels did not run)', /3 of 4 files/.test(rpm.t), rpm.t);
    check('a trend with a point per file, oldest first', rpm.pts === 5 && /2026-10-12 → 2026-10-18/.test(await text('#reportTab .rbar')), [rep.map((r) => r.pts), await text('#reportTab .rbar')]);
    check("a summary value's trend is a line, with its range", rpm.line && /6500 – 7600/.test(rpm.t), rpm);
    // sort by pass rate: Battery (4 of 4) after RPM (3 of 4) going up
    await p.click('#reportTab [data-rsort="rate"]');
    const byRate = (await rows()).map((r) => r.t.split(' ')[0]);
    await p.click('#reportTab [data-rsort="rate"]');
    const byRate2 = (await rows()).map((r) => r.t.split(' ')[0]);
    check('sorts by pass rate, both ways', byRate.join() === 'RPM,Battery' && byRate2.join() === 'Battery,RPM', [byRate, byRate2]);
    await p.selectOption('#reportTab [data-rgroup]', 'Power');
    check('filter by group', await p.evaluate(() => [...document.querySelectorAll('#reportTab .creport tbody tr td:nth-child(2)')].every((td) => td.textContent === 'Power')));
    await p.selectOption('#reportTab [data-rgroup]', '');

    // CSV
    await fake(() => (window.__tlmFake.savePick = '/tmp/results.csv'));
    await p.click('#reportTab [data-fcsv]');
    const w = await until(() => window.__tlmFake.written, null, 3000);
    check('results as CSV go where the person chose', !!w && w.path === '/tmp/results.csv' && /^file,set,group,check,kind,verdict/.test(w.text) && /flight_0418.*,Flight acceptance,Propulsion,RPM below 7500,check,fail/.test(w.text), w && w.text.slice(0, 200));

    // the report is kept with the set: another tab in front, then the Report tab again, and it is there without running
    check('the tab says when it was run', !!(await p.$('#reportTab [data-fwhen]')));
    await p.click('[data-rail="explorer"]');
    await p.dblclick('#explorer .row.file[data-path$="flight_0412.tlm"]');
    check('a file opened in front hides the report and shows its panes', await until(() => !document.querySelector('#reportTab') && document.querySelectorAll('#stack [data-pane]').length > 0));
    await p.evaluate(() => [...document.querySelectorAll('#wsTabs [role="tab"], #wsTabs .wstab')].find((t) => /Report/.test(t.innerText))?.click());
    await p.click('#reportTab [data-ftab="grid"]');
    check('back on the Report tab, the report is as it was, not run again', await until(() => document.querySelectorAll('#reportTab .cgrid tbody tr').length === 5) && (await fake(() => window.__tlmFake.checkRuns.filter((r) => r.folder).length)) === 5);
    check('kept in settings with the set', !!(await settingsLS()).folderReports?.['Flight acceptance']?.rows);
    check('and the session keeps the tab', await until(() => window.__tlmSettings.get('sessions')?.['/data/flights']?.reports?.[0]?.set === 'Flight acceptance'), await p.evaluate(() => window.__tlmSettings.get('sessions')?.['/data/flights']));

    // a trend point opens its file
    await p.click('#reportTab [data-ftab="report"]');
    await p.evaluate(() => document.querySelector('#reportTab [data-rrow="RPM below 7500"] [data-tpt$="flight_0415.tlm"]').dispatchEvent(new MouseEvent('click', { bubbles: true })));
    check('a trend point opens that file', await until(() => /flight_0415/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 6000));

    // a cell opens its file at the violation
    await p.evaluate(() => [...document.querySelectorAll('#wsTabs [role="tab"], #wsTabs .wstab')].find((t) => /Report/.test(t.innerText))?.click());
    await p.click('#reportTab [data-ftab="grid"]');
    await p.evaluate(() => [...document.querySelectorAll('#reportTab .cgrid tbody tr')].find((tr) => /flight_0418/.test(tr.textContent)).querySelector('[data-go]').click());
    check('clicking a cell opens that file', await until(() => /flight_0418/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 6000));
    check('the Report tab stays in the strip', [...(await p.$$eval('#wsTabs .nm', (n) => n.map((x) => x.textContent)))].includes('Report · Flight acceptance'));
    check('at its first violation in that group', await until(() => window.__tlmApp.view().t0 !== window.__tlmApp.view().first, null, 5000), await p.evaluate(() => window.__tlmApp.view()));

    // a double-click on a file's row opens it (owner's 1.0.0 pass: it did nothing)
    await p.evaluate(() => [...document.querySelectorAll('#wsTabs [role="tab"], #wsTabs .wstab')].find((t) => /Report/.test(t.innerText))?.click());
    await until(() => !!document.querySelector('#reportTab .cgrid'));
    await p.evaluate(() => [...document.querySelectorAll('#reportTab .cgrid tbody tr')].find((tr) => /flight_0415/.test(tr.textContent)).querySelector('.fnm').dispatchEvent(new MouseEvent('dblclick', { bubbles: true })));
    check('double-clicking a row opens that file', await until(() => /flight_0415/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 6000));

    // several sets at once (owner, Nov 28; as tlmbench check --set a --set b): tick another in the Sets menu
    const toReport = () => p.evaluate(() => [...document.querySelectorAll('#wsTabs [role="tab"], #wsTabs .wstab')].find((t) => /Report/.test(t.innerText))?.click());
    await toReport();
    await until(() => !!document.querySelector('#reportTab'));
    await p.click('#reportTab [data-ffold-set]');
    check('the Sets menu ticks the set shown, and it can\'t be the last one unticked', (await p.isChecked('.setpickmenu [data-fset="Flight acceptance"]').catch(() => p.evaluate(() => document.querySelector('.setpickmenu [data-fset="Flight acceptance"]')?.getAttribute('aria-checked') === 'true'))) && (await p.$eval('.setpickmenu [data-fset="Flight acceptance"]', (e) => e.disabled)));
    await p.click('.setpickmenu [data-fset="Power check"]');
    await p.keyboard.press('Escape');
    check('ticking another reports both: the tab is named for them', await until(() => /Report · Flight acceptance, Power check/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '')), await text('#wsTabs [aria-selected="true"]'));
    const heads = () => p.$$eval('#reportTab .cgrid thead tr', (r) => r.map((tr) => [...tr.children].map((c) => c.textContent.trim()).join('|')));
    check('the grid heads each set over its groups', JSON.stringify(await heads()) === JSON.stringify(['||Flight acceptance|Power check', 'File|Result|Propulsion|Power|Battery']), await heads());
    check('the kept results of the first show at once; the other says not run until Run', await until(() => /not run/.test([...document.querySelectorAll('#reportTab .cgrid tbody td[data-cset="Power check"]')].map((t) => t.textContent).join())) && /Fail/.test(await text('#reportTab .cgrid tbody')), await text('#reportTab .cgrid tbody'));
    const before = await fake(() => window.__tlmFake.checkRuns.filter((r) => r.folder).length);
    await p.click('#reportTab [data-frun]');
    await until(() => document.querySelector('#reportTab [data-frun]').textContent === 'Run again' && !/…/.test(document.querySelector('#reportTab .cgrid tbody').textContent), null, 10000);
    const runs = await fake((n) => window.__tlmFake.checkRuns.filter((r) => r.folder).slice(n), before);
    check('Run opens each file once for both sets', runs.length === 5 && runs.every((r) => r.sets.join() === 'Flight acceptance,Power check'), runs.map((r) => r.sets));
    const g2 = await p.evaluate(() => [...document.querySelectorAll('#reportTab .cgrid tbody tr')].map((tr) => [...tr.children].map((td) => td.innerText.replace(/\s+/g, ' ').trim()).join(' | ')));
    check("each file's row has both sets' groups; its result is the worst of them", g2.some((r) => /flight_0418\.tlm \| ✗ Fail \| ✗ Fail \| ✓ Pass \| ✗ Fail/.test(r)) && g2.some((r) => /flight_0412\.tlm \| ✓ Pass \| ✓ Pass \| ✓ Pass \| ✓ Pass/.test(r)), g2);
    // Stop (owner, Dec 17): no file starts after it; the files done keep their results, the rest say not run
    await fake(() => (window.__tlmFake.holdFolderRun = true));
    const n0 = await fake(() => window.__tlmFake.checkRuns.filter((r) => r.folder).length);
    await p.click('#reportTab [data-frun]');
    check('while it runs, Stop shows beside it', await until(() => window.__tlmFake.folderHeld.length === 3) && (await p.isVisible('#reportTab [data-fstop]')), await text('#reportTab .frow'));
    await fake(() => window.__tlmFake.releaseFolderRun());
    await until(() => /Running 1 of 5/.test(document.querySelector('#reportTab [data-frun]').textContent));
    await p.click('#reportTab [data-fstop]');
    check('Stop ends the run at once: Run again, and the line says where it stopped', await until(() => document.querySelector('#reportTab [data-frun]').textContent === 'Run again') && /stopped after 1 of 5 files/.test(await text('#reportTab [data-fwhen]')) && !(await p.$('#reportTab [data-fstop]')), await text('#reportTab .frow'));
    // the files the core was reading finish there; their results are left out and no other file starts
    await fake(() => { while (window.__tlmFake.folderHeld.length) window.__tlmFake.releaseFolderRun(); });
    await p.waitForTimeout(150);
    const ran = await fake((n) => window.__tlmFake.checkRuns.filter((r) => r.folder).length - n, n0);
    const gs = await p.evaluate(() => [...document.querySelectorAll('#reportTab .cgrid tbody tr')].map((tr) => tr.children[1].innerText.trim()));
    check('no file starts after Stop (one done, three being read), and the ones it was reading are left out', ran === 4 && gs.filter((t) => /Pass|Fail/.test(t)).length === 1 && gs.filter((t) => /not run$/.test(t)).length === 4, [ran, gs]);
    check('the stopped report is kept with its sets', await p.evaluate(() => window.__tlmSettings.get('folderReports')['Flight acceptance']?.stopped === true));
    await fake(() => (window.__tlmFake.holdFolderRun = false));
    await p.click('#reportTab [data-frun]');
    check('Run again runs every file, and the stopped line goes', await until(() => document.querySelector('#reportTab [data-frun]').textContent === 'Run again' && !/…|not run/.test([...document.querySelectorAll('#reportTab .cgrid tbody tr')].map((tr) => tr.children[1].textContent).join()), null, 10000) && !(await p.$('#reportTab [data-fstopped]')) && (await p.evaluate(() => !window.__tlmSettings.get('folderReports')['Flight acceptance']?.stopped)), await text('#reportTab .frow'));
    // many sets make the grid wider than the tab: it scrolls sideways, cells keep one line, the file names and the
    // header (two rows: each set over its groups) stay in place
    await p.setViewportSize({ width: 420, height: 900 });
    const geo = () => p.evaluate(() => {
      const box = document.querySelector('#reportTab .cgrid').closest('.fscroll');
      const rows = [...document.querySelectorAll('#reportTab .cgrid thead tr')].map((r) => r.getBoundingClientRect());
      const name = document.querySelector('#reportTab .cgrid tbody tr td').getBoundingClientRect();
      const cell = document.querySelector('#reportTab .cgrid tbody td[data-cset="Power check"]').getBoundingClientRect();
      return { scrolls: box.scrollWidth > box.clientWidth + 1, boxLeft: box.getBoundingClientRect().left, nameLeft: name.left, rowsApart: rows.length === 2 && rows[0].bottom <= rows[1].top + 0.5, oneLine: cell.height < 34 };
    });
    const g1 = await geo();
    check('a grid wider than the tab scrolls sideways; its cells keep one line; the two header rows don\'t overlap', g1.scrolls && g1.oneLine && g1.rowsApart, g1);
    await p.evaluate(() => (document.querySelector('#reportTab .cgrid').closest('.fscroll').scrollLeft = 10000));
    // the sticky column takes its place after the scroll is laid out (Linux CI, Nov 30, read it a moment before)
    await until(() => { const box = document.querySelector('#reportTab .cgrid').closest('.fscroll').getBoundingClientRect(); const name = document.querySelector('#reportTab .cgrid tbody tr td').getBoundingClientRect(); return Math.abs(name.left - box.left) <= 1; });
    const g3 = await geo();
    check('...and scrolled right, the file names stay at the left', Math.abs(g3.nameLeft - g3.boxLeft) <= 1, g3);
    await p.setViewportSize({ width: 1440, height: 900 });
    await p.click('#reportTab [data-ftab="report"]');
    const rr = await p.$$eval('#reportTab .creport tbody tr', (r) => r.map((tr) => `${tr.dataset.rset}: ${tr.dataset.rrow}`));
    check('pass rates list every set\'s checks, the set named with the group', rr.length === 3 && rr.includes('Power check: Battery above 22 V') && /Power check › Battery/.test(await text('#reportTab .creport')), rr);
    await p.selectOption('#reportTab [data-rgroup]', 'Power check\nBattery');
    check('the group filter names the set', (await p.$$eval('#reportTab .creport tbody tr', (r) => r.map((tr) => tr.dataset.rrow))).join() === 'Battery above 22 V');
    await p.selectOption('#reportTab [data-rgroup]', '');
    await fake(() => (window.__tlmFake.savePick = '/tmp/both.csv'));
    await p.click('#reportTab [data-fcsv]');
    const w2 = await until(() => window.__tlmFake.written?.path === '/tmp/both.csv' && window.__tlmFake.written, null, 3000);
    check('the CSV has a row per file, set and check', !!w2 && /flight_0418\.tlm,Power check,Battery,Battery above 22 V,check,fail/.test(w2.text) && /flight_0418\.tlm,Flight acceptance,Power,Battery above 21 V/.test(w2.text), w2 && w2.text.slice(0, 300));
    check('each set\'s results are kept with it', !!(await settingsLS()).folderReports?.['Power check']?.rows?.['/data/flights/flight_0418.tlm']?.res && !!(await settingsLS()).folderReports?.['Flight acceptance']?.rows);
    check('and the session keeps the tab with both', await until(() => window.__tlmSettings.get('sessions')?.['/data/flights']?.reports?.some((r) => r.set === 'Flight acceptance\nPower check')), await p.evaluate(() => window.__tlmSettings.get('sessions')?.['/data/flights']?.reports));
    // unticking one shows the other alone, from what was kept, nothing run again
    const kept = await fake(() => window.__tlmFake.checkRuns.filter((r) => r.folder).length);
    await p.click('#reportTab [data-ffold-set]');
    await p.click('.setpickmenu [data-fset="Flight acceptance"]');
    await p.keyboard.press('Escape');
    await p.click('#reportTab [data-ftab="grid"]');
    check('unticking one reports the other alone, as kept, without running', await until(() => /Report · Power check$/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText.trim() ?? '') && document.querySelectorAll('#reportTab .cgrid thead tr').length === 1 && /flight_0418.*Fail/.test(document.querySelector('#reportTab .cgrid tbody')?.innerText.replace(/\s+/g, ' ') ?? '')) && (await fake((n) => window.__tlmFake.checkRuns.filter((r) => r.folder).length - n, kept)) === 0, await text('#reportTab'));

    // owner's 5.9 (Dec 14): a cell of a set that doesn't run on the file opened it with the set under "Not running on
    // this file" and Run here: the set now runs there, so the sidebar shows the result the Report has
    await p.evaluate(() => [...document.querySelectorAll('#reportTab .cgrid tbody tr')].find((tr) => /flight_0418/.test(tr.textContent)).querySelector('td[data-cset="Power check"] [data-go]').click());
    check("a cell of a set that didn't run on the file opens it", await until(() => /flight_0418/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 6000));
    await p.click('[data-rail="checks"]').catch(() => {});
    const side = () => p.evaluate(() => ({ runs: !!document.querySelector('#checksBody [data-cset="Power check"]'), idle: !!document.querySelector('#checksBody [data-cother="Power check"]'), verdict: document.querySelector('#checksBody [data-cset="Power check"] [data-cv]')?.textContent ?? '' }));
    check('...and the set runs there: in the sidebar with its result, not under Not running on this file', await until(() => { const r = document.querySelector('#checksBody [data-cset="Power check"] [data-cv]'); return !!r && !document.querySelector('#checksBody [data-cother="Power check"]'); }, null, 5000), await side());
    check('it is attached to the file, and a note says so', (await p.evaluate(() => window.__tlmSettings.get('checkAttach').files['/data/flights/flight_0418.tlm'] ?? [])).includes('Power check') && /Power check runs on flight_0418\.tlm now/.test(await text('#wsNote')), await text('#wsNote'));
    await p.click('#wsNote .tbtn');
    check("the note's Undo takes it off the file", await until(() => !!document.querySelector('#checksBody [data-cother="Power check"]')) && !(await p.evaluate(() => window.__tlmSettings.get('checkAttach').files['/data/flights/flight_0418.tlm'] ?? [])).includes('Power check'), await side());

    // the next launch, with a folder (and the sets it shares) that is slow to answer, or doesn't: nothing waits for it, and the
    // Report tab comes back in front with its results once it is read, however long that takes
    await p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /Report · /.test(t.textContent)).querySelector('.nm').click());
    await until(() => !!document.querySelector('#reportTab .cgrid'));
    const strip = () => p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].map((t) => (t.getAttribute('aria-selected') === 'true' ? '> ' : '') + t.querySelector('.nm').textContent));
    const was = await strip();
    const others = was.filter((n) => !/Report · /.test(n));
    const session = (d = DIR) => p.evaluate((d) => window.__tlmSettings.get('sessions')?.[d], d);
    await until((d) => !!window.__tlmSettings.get('sessions')?.[d]?.activeReport, DIR);
    const kept0 = await session();
    await p.evaluate(() => sessionStorage.setItem('late', '1'));
    const relaunch = async () => {
      await p.reload();
      // the start page is the last thing the app's start does
      return until((n) => !!window.__tlmFake?.releaseListing && document.querySelectorAll('#wsTabs .wstab').length === n && !!document.querySelector('.start.overlay'), others.length, 8000);
    };
    const answer = () => fake((l) => ((window.__tlmFake.checkSets = l), window.__tlmFake.releaseListing()), [SET, SET2]);
    const reports = (s) => JSON.stringify([s?.reports, s?.activeReport]);
    check('at the next launch the files are back and the start goes on while the folder is read', !!(await relaunch()), await strip());
    check('...the session keeps the Report tab still to come, and that it was in front', reports(await session()) === reports(kept0), [await session(), kept0]);
    await p.waitForTimeout(11000);
    await answer();
    check('a folder that took over 10 s brings the Report back in front, in its place, with its results', await until((w) => [...document.querySelectorAll('#wsTabs .wstab')].map((t) => (t.getAttribute('aria-selected') === 'true' ? '> ' : '') + t.querySelector('.nm').textContent).join() === w && document.querySelectorAll('#reportTab .cgrid tbody tr').length === 5, was.join()), [was, await strip()]);
    check('...without running again', (await fake(() => window.__tlmFake.checkRuns.filter((r) => r.folder).length)) === 0);

    // a tab chosen meanwhile stays in front
    await until((d) => !!window.__tlmSettings.get('sessions')?.[d]?.activeReport, DIR);
    await relaunch();
    await p.keyboard.press('Escape');
    const other = await p.evaluate(() => {
      const t = [...document.querySelectorAll('#wsTabs .wstab')].find((x) => x.getAttribute('aria-selected') !== 'true');
      t.querySelector('.nm').click();
      return t.querySelector('.nm').textContent;
    });
    await until((n) => document.querySelector('#wsTabs [aria-selected="true"] .nm')?.textContent === n, other);
    await answer();
    check('a tab chosen while the folder is read stays in front, and the Report takes its place', await until((n) => document.querySelectorAll('#wsTabs .wstab').length === n, was.length) && (await strip()).includes(`> ${other}`) && (await strip()).map((n) => n.replace('> ', '')).join() === was.map((n) => n.replace('> ', '')).join(), [other, await strip()]);

    // another folder opened meanwhile has its own tabs, and the first keeps its Report for later
    const B = '/data/bench';
    await p.evaluate(([B, f]) => window.__tlmSettings.set('sessions', { ...window.__tlmSettings.get('sessions'), [B]: { files: [f], active: f } }), [B, `${B}/esc.csv`]);
    await relaunch();
    await p.keyboard.press('Escape');
    if (!(await p.isVisible('#exFolder'))) await p.click('[data-rail="explorer"]');
    await fake((d) => Object.assign(window.__tlmFake, { holdListing: false, pickFolder: d }), B);
    await p.click('#exFolder');
    check('another folder opened while the first is read shows its own tabs', await until(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].map((t) => t.textContent).join() === 'esc.csv'), await strip());
    await p.waitForTimeout(600);
    check('...and each folder keeps its session', (await session(B)).files.join() === `${B}/esc.csv` && !(await session(B)).reports && (await session()).reports?.length === kept0.reports.length && (await session()).files.length === kept0.files.length, [await session(B), await session()]);

    // the first folder answers after all: the one opened since stays open, with its tabs, and what is saved for each stays
    const names = () => p.evaluate(() => [document.querySelector('#exFolder')?.textContent.trim(), window.__tlmSettings.get('folder'), [...document.querySelectorAll('#wsTabs .wstab .nm')].map((t) => t.textContent).join()]);
    const files0 = async () => JSON.stringify([(await session()).files, (await session()).reports, (await session(B)).files]);
    const saved = await files0();
    const stays = async (what) => {
      await p.waitForTimeout(800);
      const now = await names();
      check(what, /bench/.test(now[0]) && now[1] === B && now[2] === 'esc.csv' && (await files0()) === saved && !/Couldn't list/.test((await text('#wsNote').catch(() => '')) ?? ''), [now, saved, await files0()]);
    };
    await answer();
    await stays('a first folder that answers after another was opened changes nothing: the open folder, its tabs and both sessions stay');
    check('...and no notice says it is still being read', !(await p.$('#explorer [data-listing]')));

    // the same while the app runs: a slow folder chosen, then another before it answers (and a change on disk in between)
    const choose = async (d, hold) => {
      await fake(([d, hold]) => Object.assign(window.__tlmFake, { pickFolder: d, holdListing: hold }), [d, hold]);
      await p.click('#exFolder');
      await p.click('.exmenu [data-ex="open-folder"]');
    };
    await choose(DIR, true);
    check('a slow folder chosen puts the tabs away', await until(() => !document.querySelector('#wsTabs .wstab') && /flights/.test(document.querySelector('#explorer [data-listing]')?.textContent ?? '')), await names());
    await fake((d) => ((window.__tlmFake.holdListing = false), window.__tlmFake.folderChanged(d)), B);
    await answer();
    check('a change in the folder still shown meanwhile does not call it off', await until((n) => /flights/.test(document.querySelector('#exFolder')?.textContent ?? '') && document.querySelectorAll('#wsTabs .wstab').length === n, was.length), await names());
    await p.waitForTimeout(600);
    await choose(B, false);
    await until(() => document.querySelector('#wsTabs .wstab .nm')?.textContent === 'esc.csv');
    await p.waitForTimeout(600);
    await choose(DIR, true);
    await until(() => !document.querySelector('#wsTabs .wstab') && !!document.querySelector('#explorer [data-listing]'));
    await choose(B, false);
    check('another chosen before the slow one answers opens with its own tabs', await until(() => document.querySelector('#wsTabs .wstab .nm')?.textContent === 'esc.csv'), await names());
    await answer();
    await stays('...and stays open when the slow one answers');
    // one that fails late says nothing either
    await choose(DIR, true);
    await until(() => !!document.querySelector('#explorer [data-listing]'));
    await choose(B, false);
    await until(() => document.querySelector('#wsTabs .wstab .nm')?.textContent === 'esc.csv');
    await fake((d) => {
      const F = window.__tlmFake;
      window.__files = F.files;
      F.files = Object.fromEntries(Object.entries(F.files).filter(([f]) => !f.startsWith(d)));
      F.releaseListing();
    }, DIR);
    await stays('...and when it fails instead');
    await fake(() => (window.__tlmFake.files = window.__files));

    // a folder opened while the last session's files are still opening (each takes 2.5 s here) gets its own tabs, not theirs
    const flights = () => fake((d) => [...window.__tlmFake.open.values()].filter((o) => o.r.path.startsWith(d)).length, DIR);
    const restart = async (how, ready) => {
      await p.evaluate(([d, how]) => (sessionStorage.setItem('late', how), window.__tlmSettings.set('folder', d)), [DIR, how]);
      await p.reload();
      await until(ready, null, 8000);
      await p.keyboard.press('Escape');
      if (!(await p.isVisible('#exFolder'))) await p.click('[data-rail="explorer"]');
    };
    const opens = () => /flights/.test(document.querySelector('#exFolder')?.textContent ?? '') && window.__tlmFake.calls.includes('open') && !!document.querySelector('#wsTabs .wstab.opening');
    await restart('files', opens);
    await choose(B, false);
    check("a folder opened while the last session's files are still opening shows its own tabs", await until(() => [...document.querySelectorAll('#wsTabs .wstab')].map((t) => t.textContent.trim()).join().startsWith('esc.csv') && document.querySelectorAll('#wsTabs .wstab').length === 1, null, 2000), await names());
    await p.waitForTimeout(3000);
    await stays('...a file that arrives after that adds no tab, and both sessions stay');
    check('...and is closed again', (await flights()) === 0, await flights());

    // back before the file on its way has arrived: it is asked for again, and every tab comes back once
    await restart('files', opens);
    await choose(B, false);
    await until(() => document.querySelector('#wsTabs .wstab .nm')?.textContent === 'esc.csv');
    await choose(DIR, false);
    check('back in the first folder meanwhile, all its tabs come back, once each', await until((w) => [...document.querySelectorAll('#wsTabs .wstab .nm')].map((t) => t.textContent).join() === w, was.map((n) => n.replace('> ', '')).join(), 15000), [was, await strip()]);
    await p.waitForTimeout(800);
    check('...and the sessions stay', (await files0()) === saved, [saved, await files0()]);

    // a file the app was asked to open is still opened, in front of the other folder's tabs
    await restart('asked', opens);
    await choose(B, false);
    check('the file the app was asked to open at launch opens all the same, beside the tabs of the folder opened since', await until(() => [...document.querySelectorAll('#wsTabs .wstab')].map((t) => (t.getAttribute('aria-selected') === 'true' ? '> ' : '') + t.querySelector('.nm').textContent).join() === 'esc.csv,> flight_0415.tlm', null, 12000), await strip());
    check('...and the first folder keeps its session', JSON.stringify([(await session()).files, (await session()).reports]) === JSON.stringify(JSON.parse(saved).slice(0, 2)), await session());
    await p.evaluate(([B, f]) => window.__tlmSettings.set('sessions', { ...window.__tlmSettings.get('sessions'), [B]: { files: [f], active: f } }), [B, `${B}/esc.csv`]);

    // a folder opened before the start has come to the last session's files
    await restart('start', () => /flights/.test(document.querySelector('#exFolder')?.textContent ?? ''));
    await choose(B, false);
    await until(() => document.querySelector('#wsTabs .wstab .nm')?.textContent === 'esc.csv');
    await p.waitForTimeout(3000);
    await stays("a folder opened before the last session's files are asked for keeps its own tabs, and both sessions stay");

    // a shared configuration read late: the one of the folder opened since is what the core is left with
    await fake((d) => (window.__tlmFake.slowIf = (cmd, a) => (cmd === 'config_use' && a.folder === d ? 1500 : 0)), DIR);
    await choose(DIR, false);
    await until((n) => /flights/.test(document.querySelector('#exFolder')?.textContent ?? '') && document.querySelectorAll('#wsTabs .wstab').length === n, others.length);
    await choose(B, false);
    await until(() => document.querySelector('#wsTabs .wstab .nm')?.textContent === 'esc.csv');
    await p.waitForTimeout(2000);
    const used = await fake(() => window.__tlmFake.cfgCalls.filter((c) => c.cmd === 'use').map((c) => c.folder));
    check("a first folder's shared configuration that is read late does not stay in place of the open one's", used.includes(DIR) && used.at(-1) === B, used);
    await stays('...and its sets and sessions stay');
    await p.evaluate(() => sessionStorage.setItem('late', '1'));

    // a folder that is gone: the files' tabs stay, and its session keeps the Report for when it is back
    await p.evaluate((d) => window.__tlmSettings.set('folder', d), DIR);
    await relaunch();
    await fake(() => ((window.__tlmFake.files = {}), window.__tlmFake.releaseListing()));
    check("a folder that can't be read says so, and the files' tabs stay", await until((d) => (document.querySelector('#wsNote')?.textContent ?? '').includes(`Couldn't list ${d}`), DIR) && (await strip()).length === others.length, [await text('#wsNote'), await strip()]);
    check('...and its session keeps the Report', (await session()).reports?.length === kept0.reports.length, await session());
  },
  {
    files,
    launch: `${DIR}/flight_0412.tlm`,
    setupArg: [SET, DIR, day(12), day(15), day(18), day(16), SET2],
    setup: (fake, [SET, DIR, d12, d15, d18, d16, SET2]) => {
      fake.checkSets = [SET, SET2];
      fake.checkOutcomes = {};
      // the later launches: no file asked for, and the folder with its sets is read late
      const late = sessionStorage.getItem('late');
      if (late === '1') Object.assign(fake, { launch: null, holdListing: true, checkSets: [] });
      // or its files are slow to open, one the app was asked for too, or the start itself is
      else if (late) Object.assign(fake, { launch: late === 'asked' ? `${DIR}/flight_0415.tlm` : null, slowIf: (cmd, a) => (late === 'start' ? cmd === 'launch' && 2500 : cmd === 'open' && a.path.startsWith(DIR) && 2500) });
      fake.checkFileTimes = { [`${DIR}/archive/flight_0301.tlm`]: d12, [`${DIR}/flight_0412.tlm`]: d12, [`${DIR}/flight_0415.tlm`]: d15, [`${DIR}/flight_0418.tlm`]: d18, [`${DIR}/gps_logger.csv`]: d16 };
      const cant = (c) => ({ verdict: 'cant', message: `There's no channel called ${c}` });
      fake.checkFileOutcomes = {
        [`${DIR}/flight_0418.tlm`]: { 'RPM below 7500': { verdict: 'fail', runs: [[4, 5]], value: 7600 }, 'Battery above 22 V': { verdict: 'fail', runs: [[1, 2]] } },
        [`${DIR}/flight_0412.tlm`]: { 'RPM below 7500': { value: 6800 } },
        [`${DIR}/flight_0415.tlm`]: { 'RPM below 7500': { value: 7000 } },
        [`${DIR}/archive/flight_0301.tlm`]: { 'RPM below 7500': { value: 6500 } },
        [`${DIR}/gps_logger.csv`]: { 'RPM below 7500': cant('motor_rpm'), 'Battery above 21 V': cant('battery_v'), 'Battery above 22 V': cant('battery_v') },
      };
    },
    settings: { checkAttach: { files: {}, layouts: {} } },
  },
);
