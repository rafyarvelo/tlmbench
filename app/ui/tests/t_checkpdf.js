// Report as PDF… (owner, Dec 14): a folder run's files and sets, or the file in front's, as one printable file the core
// writes; which checks get a chart and the page size, kept in settings; where it goes is asked, with progress and a note.
import { run } from './lib.js';

const DIR = '/data/flights';
const CH = ['motor_rpm', 'battery_v'];
const files = { [`${DIR}/flight_0412.tlm`]: { channels: CH }, [`${DIR}/flight_0418.tlm`]: { channels: CH } };
const check1 = { name: 'RPM below 7500', kind: 'check', group: 'Propulsion', expect: 'motor_rpm < 7500', severity: 'fail', grace: 0, settle: 0, enabled: true };
const SETS = [
  { schema: 1, name: 'Flight acceptance', runs_on_any_file: true, info_groups: [], check: [check1] },
  { schema: 1, name: 'Bench', runs_on_any_file: false, info_groups: [], check: [{ ...check1, name: 'Bench RPM' }] },
];

run(
  'checkpdf',
  async ({ p, check, until, fake, text }) => {
    const asked = () => fake(() => window.__tlmFake.pdfReports ?? []);
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await until(() => document.querySelectorAll('#explorer .row.file').length >= 2);
    await p.click('[data-rail="checks"]');

    // with no file in front there is nothing to report from the panel
    await p.click('#checksPanel [data-cmore]');
    check('no file open: the panel’s Report as PDF… is off', await p.$eval('[data-cm="pdf"]', (b) => b.disabled || b.getAttribute('aria-disabled') === 'true'));
    await p.keyboard.press('Escape');

    // the Report tab: off until the run has results
    await p.click('#checksBody [data-cfolder]');
    await until(() => !!document.querySelector('#reportTab [data-fpdf]'));
    check('before a run there is nothing to print', await p.$eval('#reportTab [data-fpdf]', (b) => b.disabled));
    await p.click('#reportTab [data-frun]');
    await until(() => document.querySelector('#reportTab [data-frun]').textContent === 'Run again', null, 10000);
    await p.click('#reportTab [data-fpdf]');
    const ticked = () => p.$$eval('.pdfmenu [aria-checked="true"]', (b) => b.map((x) => x.innerText.trim()));
    check('it offers what to chart and the page, failing checks on Letter first', (await ticked()).join() === 'Checks that failed or warned,Letter', await ticked());
    await p.click('.pdfmenu [data-pdfcharts="all"]');
    await p.click('.pdfmenu [data-pdfpaper="a4"]');
    check('a choice keeps the menu open and shows', (await ticked()).join() === 'Every check,A4', await ticked());

    // a cancelled dialog writes nothing
    await fake(() => (window.__tlmFake.savePick = null));
    await p.click('.pdfmenu [data-pdfsave]');
    await p.waitForTimeout(100);
    check('cancelling the save dialog writes nothing', (await asked()).length === 0);

    await fake(() => Object.assign(window.__tlmFake, { savePick: '/tmp/out/flights.pdf', holdPdf: true }));
    await p.click('#reportTab [data-fpdf]');
    check('the choices are remembered', (await ticked()).join() === 'Every check,A4', await ticked());
    await p.click('.pdfmenu [data-pdfsave]');
    check('the top bar shows it being written', await until(() => /Writing the report/.test(document.body.innerText)));
    check('one report at a time', await p.$eval('#reportTab [data-fpdf]', (b) => b.disabled));
    await fake(() => ((window.__tlmFake.holdPdf = false), window.__tlmFake.releasePdf()));
    check('a note says what was written', await until(() => /Wrote flights\.pdf: 3 pages\./.test(document.body.innerText)), await text('body'));
    const [w] = await asked();
    check('the core gets every file of the run with its sets, by path', w.entries.length === 2 && w.entries.every((e) => e.file == null && e.sets.join() === 'Flight acceptance') && w.entries.map((e) => e.path).sort().join() === Object.keys(files).join(), w);
    check('and the choices', w.charts === 'all' && w.paper === 'a4' && w.out === '/tmp/out/flights.pdf', w);

    // the file in front, from the panel's ⋯: the sets that run on it, as it is open
    await p.click('[data-rail="explorer"]');
    await p.dblclick('#explorer .row.file[data-path$="flight_0412.tlm"]');
    await p.click('[data-rail="checks"]');
    await until(() => /RPM below 7500/.test(document.querySelector('#checksBody')?.innerText ?? ''));
    await p.click('#checksPanel [data-cmore]');
    await p.click('[data-cm="pdf"]');
    await p.click('.pdfmenu [data-pdfsave]');
    await until(() => window.__tlmFake.pdfReports.length === 2);
    const f = (await asked())[1];
    check('the open file, by its id, with the set that runs on it', f.entries.length === 1 && f.entries[0].path.endsWith('flight_0412.tlm') && typeof f.entries[0].file === 'number' && f.entries[0].sets.join() === 'Flight acceptance', f);

    // a failure says why
    await fake(() => (window.__tlmFake.exportFails = '/tmp/out/flights.pdf: no space left on device'));
    await until(() => !/Writing the report/.test(document.body.innerText));
    await p.click('#checksPanel [data-cmore]');
    await p.click('[data-cm="pdf"]');
    await p.click('.pdfmenu [data-pdfsave]');
    check('a failure says why', await until(() => /Couldn't write the report: .*no space left/.test(document.body.innerText)));
  },
  { files, launch: null, setupArg: SETS, setup: (fake, sets) => Object.assign(fake, { checkSets: sets, checkOutcomes: {} }), settings: { checkAttach: { files: {}, layouts: {} } } },
);
