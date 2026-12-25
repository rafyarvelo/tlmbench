// Sets for some files of a folder (owner, Dec 16): a set's Only files named patterns (`files` in its TOML) and a set
// that runs on every file with its channels. The Report grid shows a file a set isn't for as "not for this file" (not
// "can't run"), its pass rates count only the files each set is for, the CSV says so, and the sidebar lists the set
// under Not running on this file as For other files, without Run here; a set for any file, none of whose checks can run
// on this one, is there too as Not for this file (it read "can't run" where the Report said not for this file). The
// editor saves the patterns.
import { run } from './lib.js';

const DIR = '/data/mixed';
const CH = ['motor_rpm', 'battery_v'];
const files = {
  [`${DIR}/flight_01.tlm`]: { channels: CH },
  [`${DIR}/flight_02.tlm`]: { channels: CH },
  [`${DIR}/bench_1.csv`]: { channels: ['torque_nm'] },
};
const FLIGHTS = {
  schema: 1,
  name: 'Flights',
  runs_on_any_file: true,
  files: ['FLIGHT_*.tlm'],
  info_groups: [],
  check: [{ name: 'RPM below 7500', kind: 'check', group: 'Propulsion', expect: 'motor_rpm < 7500', severity: 'fail', grace: 0, settle: 0, enabled: true }],
};
const BENCH = {
  schema: 1,
  name: 'Bench',
  runs_on_any_file: true,
  info_groups: [],
  check: [{ name: 'Torque below 5', kind: 'check', group: 'Rig', expect: 'torque_nm < 5', severity: 'fail', grace: 0, settle: 0, enabled: true }],
};

run(
  'checkfiles',
  async ({ p, check, until, fake, text }) => {
    // the rail toggles the panel: open it only when it isn't showing
    const showChecks = async () => (await p.isVisible('#checksBody')) || (await p.click('[data-rail="checks"]'));
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    // a flight has no torque: the core says so for a file in the window as for one of the folder's
    await fake(() => (window.__tlmFake.checkOutcomes = { 'Torque below 5': { verdict: 'cant', message: "no channel called 'torque_nm'" } }));
    await p.click('#exFolder');
    await until(() => document.querySelectorAll('#explorer .row.file').length >= 3);
    await p.dblclick(`#explorer .row.file[data-path="${DIR}/flight_01.tlm"]`);
    await until(() => /flight_01/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 6000);
    await showChecks();

    // the sidebar on a flight: Flights runs; nothing of Bench can run here, so it is not listed with its result
    check('a set for flight_* runs on flight_01', await until(() => !!document.querySelector('#checksBody [data-cset="Flights"] [data-cv]')), await text('#checksBody'));
    check('a set none of whose checks can run here is not for this file, as in the Report', await until(() => !document.querySelector('#checksBody [data-cset="Bench"]') && document.querySelector('#checksBody [data-cother="Bench"] [data-cnotfor]')?.textContent === 'Not for this file'), await text('#checksBody'));
    check('with no Run here, and nothing in the panel says can\'t run', !(await p.$('#checksBody [data-cattach="Bench"]')) && !/can't run/i.test(await text('#checksBody')), await text('#checksBody'));
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [], mode: 'checks' }]));
    check('a Checks pane says the same', await until(() => !!document.querySelector('#stack [data-fchecks] [data-cps="Flights"]') && !document.querySelector('#stack [data-fchecks] [data-cps="Bench"]') && document.querySelector('#stack [data-cpidle="Bench"] [data-cpnotfor]')?.textContent === 'Not for this file'), await text('#stack [data-fchecks]'));
    // a set whose expression doesn't read is not hidden as another file's: its error is about the set
    await fake(() => (window.__tlmFake.checkOutcomes = { 'Torque below 5': { verdict: 'err', message: 'expected a value' } }));
    await p.evaluate((f) => window.__tlmApp.openPaths([f]), `${DIR}/flight_02.tlm`);
    check("a set whose check can't be read keeps its place, with the error", await until(() => /flight_02/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? '') && /error/i.test(document.querySelector('#checksBody [data-cset="Bench"]')?.textContent ?? '')), await text('#checksBody'));
    await fake(() => (window.__tlmFake.checkOutcomes = {}));

    // the report of both sets on the folder
    await showChecks();
    await p.click('#checksBody [data-cfolder]');
    await until(() => !!document.querySelector('#reportTab'));
    await p.click('#reportTab [data-ffold-set]');
    await p.click('.setpickmenu [data-fset="Bench"]');
    await p.keyboard.press('Escape');
    await until(() => /Flights, Bench|Bench, Flights/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''));
    await p.click('#reportTab [data-frun]');
    await until(() => document.querySelector('#reportTab [data-frun]')?.textContent === 'Run again' && !/…/.test(document.querySelector('#reportTab .cgrid tbody').textContent), null, 10000);
    const row = (name) => p.evaluate((n) => [...document.querySelectorAll('#reportTab .cgrid tbody tr')].find((tr) => tr.dataset.file.endsWith(n))?.innerText.replace(/\s+/g, ' ').trim() ?? '', name);
    const cell = (name, set) => p.evaluate(([n, s]) => [...document.querySelectorAll('#reportTab .cgrid tbody tr')].find((tr) => tr.dataset.file.endsWith(n))?.querySelector(`td[data-cset="${s}"]`)?.innerText.trim() ?? '', [name, set]);
    check('the bench file is not for Flights (its pattern), not "can\'t run"', (await cell('bench_1.csv', 'Flights')) === 'not for this file', await row('bench_1.csv'));
    check('a flight is not for Bench (a set for any file, and nothing in it runs there)', (await cell('flight_01.tlm', 'Bench')) === 'not for this file', await row('flight_01.tlm'));
    check('...and each runs where it is for', /Pass/.test(await cell('flight_01.tlm', 'Flights')) && /Fail/.test(await cell('bench_1.csv', 'Bench')), [await row('flight_01.tlm'), await row('bench_1.csv')]);
    check('nothing in the grid says can\'t run', !/can't run/i.test(await text('#reportTab .cgrid tbody')), await text('#reportTab .cgrid tbody'));
    check('the core was asked once per file for both sets', (await fake(() => window.__tlmFake.checkRuns.filter((r) => r.folder).length)) === 3);

    // pass rates count the files a set is for
    await p.click('#reportTab [data-ftab="report"]');
    const rates = await p.evaluate(() => [...document.querySelectorAll('#reportTab .creport tbody tr')].map((tr) => tr.innerText.replace(/\s+/g, ' ').trim()));
    check('RPM: 2 of 2 files; Torque: 0 of 1', rates.some((r) => /RPM below 7500.*2 of 2 files/.test(r)) && rates.some((r) => /Torque below 5.*0 of 1 files?/.test(r)), rates);
    await p.click('#reportTab [data-ftab="grid"]');

    // the CSV says which
    await fake(() => (window.__tlmFake.savePick = '/tmp/r.csv'));
    await p.click('#reportTab [data-fcsv]');
    const csv = await until(() => window.__tlmFake.written?.text, null, 4000);
    check('the CSV says not for this file', /bench_1\.csv,Flights,,,,not for this file/.test(csv ?? ''), csv);

    // a file none of the report's sets is for isn't sent to the core at all (owner, Dec 17: the run read every file)
    await p.click('#reportTab [data-ffold-set]');
    await p.click('.setpickmenu [data-fset="Bench"]');
    await p.keyboard.press('Escape');
    await until(() => /Report · Flights$/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText.trim() ?? ''));
    const r0 = await fake(() => window.__tlmFake.checkRuns.filter((r) => r.folder).length);
    await p.click('#reportTab [data-frun]');
    await until(() => document.querySelector('#reportTab [data-frun]')?.textContent === 'Run again' && !/…/.test(document.querySelector('#reportTab .cgrid tbody').textContent), null, 10000);
    const asked = await fake((n) => window.__tlmFake.checkRuns.filter((r) => r.folder).slice(n).map((r) => r.path.split('/').pop()), r0);
    check('Flights alone: the bench file is listed, not for this file, and never opened', !asked.includes('bench_1.csv') && asked.length === 2 && (await cell('bench_1.csv', 'Flights')) === 'not for this file', [asked, await row('bench_1.csv')]);
    await p.click('#reportTab [data-ffold-set]');
    await p.click('.setpickmenu [data-fset="Bench"]');
    await p.keyboard.press('Escape');

    // the sidebar on the bench file: Flights is under Not running on this file, For other files, without Run here
    await p.click('[data-rail="explorer"]').catch(() => {});
    await p.dblclick(`#explorer .row.file[data-path="${DIR}/bench_1.csv"]`);
    await until(() => /bench_1/.test(document.querySelector('#wsTabs [aria-selected="true"]')?.innerText ?? ''), null, 6000);
    await showChecks();
    check('Flights shows For other files on bench_1, with no Run here', await until(() => !!document.querySelector('#checksBody [data-cfor="Flights"]') && !document.querySelector('#checksBody [data-cattach="Flights"]')), await text('#checksBody'));
    check('the core was not asked to run Flights on it', (await fake(() => window.__tlmFake.checkRuns.filter((r) => !r.folder && r.path.endsWith('bench_1.csv')).every((r) => !r.sets.includes('Flights')))));

    // the editor: Only files named, saved as `files`
    await p.click('#checksBody [data-cedit="Flights"]');
    await until(() => !!document.querySelector('#recDlg [data-sfiles]'));
    check('the editor shows the patterns', (await p.inputValue('#recDlg [data-sfiles]')) === 'FLIGHT_*.tlm');
    await p.fill('#recDlg [data-sfiles]', 'flight_*.tlm, bench_?.csv');
    await p.dispatchEvent('#recDlg [data-sfiles]', 'change');
    await p.click('#recDlg [data-ssave]');
    check('Save keeps them as a list', await until(() => JSON.stringify(window.__tlmFake.checkSetSaves.at(-1)?.set.files) === '["flight_*.tlm","bench_?.csv"]'), await fake(() => window.__tlmFake.checkSetSaves.at(-1)?.set.files));
    check('...and Flights runs on the bench file now', await until(() => !!document.querySelector('#checksBody [data-cset="Flights"]') && !document.querySelector('#checksBody [data-cfor="Flights"]'), null, 5000), await text('#checksBody'));
  },
  {
    files,
    launch: `${DIR}/flight_01.tlm`,
    setupArg: [FLIGHTS, BENCH, DIR],
    setup: (fake, [FLIGHTS, BENCH, DIR]) => {
      fake.checkSets = [FLIGHTS, BENCH];
      fake.checkOutcomes = {};
      const cant = (c) => ({ verdict: 'cant', message: `There's no channel called ${c}` });
      fake.checkFileOutcomes = {
        [`${DIR}/flight_01.tlm`]: { 'Torque below 5': cant('torque_nm') },
        [`${DIR}/flight_02.tlm`]: { 'Torque below 5': cant('torque_nm') },
        [`${DIR}/bench_1.csv`]: { 'Torque below 5': { verdict: 'fail', runs: [[1, 2]] }, 'RPM below 7500': cant('motor_rpm') },
      };
    },
    settings: { checkAttach: { files: {}, layouts: {} } },
  },
);
