// Save report… (owner, Dec 14): a folder run's files and sets, or the file in front's, as one PDF or HTML file the core
// writes; the format, which checks get a chart and the page size, kept in settings; where it goes is asked, with progress and a note.
import { run } from './lib.js';

const DIR = '/data/flights';
const TCP = 'tcp://127.0.0.1:9000';
const CH = ['motor_rpm', 'battery_v'];
const files = { [`${DIR}/flight_0412.tlm`]: { channels: CH }, [`${DIR}/flight_0418.tlm`]: { channels: CH } };
const check1 = { name: 'RPM below 7500', kind: 'check', group: 'Propulsion', expect: 'motor_rpm < 7500', severity: 'fail', grace: 0, settle: 0, enabled: true };
const SETS = [
  { schema: 1, name: 'Flight acceptance', runs_on_any_file: true, info_groups: [], check: [check1] },
  { schema: 1, name: 'Bench', runs_on_any_file: false, info_groups: [], check: [{ ...check1, name: 'Bench RPM' }] },
];

run(
  'checkreport',
  async ({ p, check, until, fake, text }) => {
    const asked = () => fake(() => window.__tlmFake.pdfReports ?? []);
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await until(() => document.querySelectorAll('#explorer .row.file').length >= 2);
    await p.click('[data-rail="checks"]');

    // with no file in front there is nothing to report from the panel
    await p.click('#checksPanel [data-cmore]');
    check('no file open: the panel’s Save report… is off', await p.$eval('[data-cm="report"]', (b) => b.disabled || b.getAttribute('aria-disabled') === 'true'));
    await p.keyboard.press('Escape');

    // the Report tab: off until the run has results
    await p.click('#checksBody [data-cfolder]');
    await until(() => !!document.querySelector('#reportTab [data-freport]'));
    check('before a run there is nothing to print', await p.$eval('#reportTab [data-freport]', (b) => b.disabled));
    await p.click('#reportTab [data-frun]');
    await until(() => document.querySelector('#reportTab [data-frun]').textContent === 'Run again', null, 10000);
    await p.click('#reportTab [data-freport]');
    const ticked = () => p.$$eval('.reportmenu [aria-checked="true"]', (b) => b.map((x) => x.innerText.trim()));
    check('it offers PDF or HTML, what to chart and the page: a PDF of failing checks on Letter first', (await ticked()).join() === 'PDF, to print and sign,Checks that failed or warned,Letter', await ticked());
    await p.click('.reportmenu [data-rcharts="all"]');
    await p.click('.reportmenu [data-rpaper="a4"]');
    check('a choice keeps the menu open and shows', (await ticked()).join() === 'PDF, to print and sign,Every check,A4', await ticked());

    // a cancelled dialog writes nothing
    await fake(() => (window.__tlmFake.savePick = null));
    await p.click('.reportmenu [data-rsave]');
    await p.waitForTimeout(100);
    check('cancelling the save dialog writes nothing', (await asked()).length === 0);

    await fake(() => Object.assign(window.__tlmFake, { savePick: '/tmp/out/flights.pdf', holdPdf: true }));
    await p.click('#reportTab [data-freport]');
    check('the choices are remembered', (await ticked()).join() === 'PDF, to print and sign,Every check,A4', await ticked());
    await p.click('.reportmenu [data-rsave]');
    check('the top bar shows it being written', await until(() => /Writing the report/.test(document.body.innerText)));
    check('one report at a time', await p.$eval('#reportTab [data-freport]', (b) => b.disabled));
    await fake(() => ((window.__tlmFake.holdPdf = false), window.__tlmFake.releasePdf()));
    check('a note says what was written', await until(() => /Wrote flights\.pdf: 3 pages\./.test(document.body.innerText)), await text('body'));
    await p.click('#wsNote .tbtn');
    check('its button shows the file in the file manager', await until(() => (window.__tlmFake.revealedPaths ?? []).join() === '/tmp/out/flights.pdf'), await fake(() => window.__tlmFake.revealedPaths ?? null));
    const [w] = await asked();
    check('the core gets every file of the run with its sets, by path', w.entries.length === 2 && w.entries.every((e) => e.file == null && e.sets.join() === 'Flight acceptance') && w.entries.map((e) => e.path).sort().join() === Object.keys(files).join(), w);
    check('and the open folder, which they are named from', w.options.root === DIR, w.options);
    check('and the choices', w.options.format === 'pdf' && w.options.charts === 'all' && w.options.paper === 'a4' && w.out === '/tmp/out/flights.pdf', w);

    // a stopped run: only the files it got to
    const again = () => until(() => document.querySelector('#reportTab [data-frun]').textContent === 'Run again', null, 10000);
    await fake(() => (window.__tlmFake.holdFolderRun = true));
    await p.click('#reportTab [data-frun]');
    await until(() => window.__tlmFake.folderHeld.length === 2);
    check('off while the run goes', await p.$eval('#reportTab [data-freport]', (b) => b.disabled));
    await fake(() => window.__tlmFake.releaseFolderRun());
    await until(() => /Running 1 of 2/.test(document.querySelector('#reportTab [data-frun]').textContent));
    await p.click('#reportTab [data-fstop]');
    await again();
    await fake(() => { window.__tlmFake.holdFolderRun = false; while (window.__tlmFake.folderHeld.length) window.__tlmFake.releaseFolderRun(); });
    await fake(() => Object.assign(window.__tlmFake, { pdfPages: 1, revealFails: 'the file has gone' }));
    await p.click('#reportTab [data-freport]');
    await p.click('.reportmenu [data-rsave]');
    check('one page is one page', await until(() => /Wrote flights\.pdf: 1 page\./.test(document.body.innerText)), await text('#wsNote'));
    const part = (await asked()).at(-1);
    check('a stopped run prints the files it got to, not the rest', part.entries.length === 1, part.entries);
    check('and says how many it never got to, as the whole run had none', part.options.unreached === 1 && w.options.unreached === 0, part.options);
    await p.click('#wsNote .tbtn');
    check("a file that can't be shown says why", await until(() => /Couldn't show it: .*the file has gone/.test(document.body.innerText)), await text('#wsNote'));

    // the file in front, from the panel's ⋯: the sets that run on it, as it is open
    await p.click('[data-rail="explorer"]');
    await p.dblclick('#explorer .row.file[data-path$="flight_0412.tlm"]');
    await p.click('[data-rail="checks"]');
    await until(() => /RPM below 7500/.test(document.querySelector('#checksBody')?.innerText ?? ''));
    await p.click('#checksPanel [data-cmore]');
    await p.click('[data-cm="report"]');
    await p.click('.reportmenu [data-rsave]');
    await until(() => window.__tlmFake.pdfReports.length === 3);
    const f = (await asked())[2];
    check('the open file, by its id, with the set that runs on it', f.entries.length === 1 && f.entries[0].path.endsWith('flight_0412.tlm') && typeof f.entries[0].file === 'number' && f.entries[0].sets.join() === 'Flight acceptance', f);

    // several files in the tab: each by its id, with its own sets
    const [A, B] = Object.keys(files);
    await until(() => !/Writing the report/.test(document.body.innerText));
    await p.click('[data-rail="explorer"]');
    await p.click(`#explorer .row.file[data-path="${B}"]`);
    await p.click('#explorer .row.file.sel', { button: 'right' });
    await p.click('.filemenu [data-fm="add"]');
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
    await p.click('[data-rail="checks"]');
    await until(() => document.querySelector('#checksBody')?.innerText.includes('flight_0418'));
    await p.click('#checksPanel [data-cmore]');
    await p.click('[data-cm="report"]');
    await p.click('.reportmenu [data-rsave]');
    await until(() => window.__tlmFake.pdfReports.length === 4);
    const both = (await asked())[3].entries;
    check('a tab with two files prints both, each by its id', both?.map((e) => e.path).join() === [A, B].join() && new Set(both.map((e) => e.file)).size === 2 && both.every((e) => e.sets.join() === 'Flight acceptance'), both);

    // as HTML: no page size, and the file is an .html
    await until(() => !/Writing the report/.test(document.body.innerText));
    await p.click('#checksPanel [data-cmore]');
    await p.click('[data-cm="report"]');
    await p.click('.reportmenu [data-rformat="html"]');
    check('HTML has no page size to pick', (await ticked()).join() === 'HTML, to open in a browser,Every check' && !(await p.$('.reportmenu [data-rpaper]')), await ticked());
    await fake(() => (window.__tlmFake.savePick = '/tmp/out/flights.html'));
    await p.click('.reportmenu [data-rsave]');
    check('and the note says it was written', await until(() => /Wrote flights\.html\./.test(document.body.innerText)), await text('#wsNote'));
    check('the core is asked for HTML', (await asked()).at(-1).options.format === 'html', (await asked()).at(-1).options);

    // a failure says why
    await fake(() => (window.__tlmFake.exportFails = '/tmp/out/flights.pdf: no space left on device'));
    await until(() => !/Writing the report/.test(document.body.innerText));
    await p.click('#checksPanel [data-cmore]');
    await p.click('[data-cm="report"]');
    await p.click('.reportmenu [data-rsave]');
    check('a failure says why', await until(() => /Couldn't write the report: .*no space left/.test(document.body.innerText)));

    // a live tab's results still change: its recording has the report
    await fake((e) => (window.__tlmFake.sources[e] = { channels: ['motor_rpm', 'battery_v'], rate: 1000, already: 40 }), TCP);
    await p.click('[data-rail="live"]');
    await p.click('#liveDlg [data-kind="tcp"]');
    await p.fill('#lvHost', '127.0.0.1');
    await p.fill('#lvPortNo', '9000');
    await p.fill('#lvDesc', '/data/frames.toml');
    await p.click('#lvConnect');
    await until((e) => document.querySelector('#wsTabs [aria-selected=true]')?.dataset.tip === e, TCP);
    // the panel stays open from the folder run, and its rail button would hide it
    if (!(await p.isVisible('#checksPanel [data-cmore]'))) await p.click('[data-rail="checks"]');
    await p.click('#checksPanel [data-cmore]');
    const item = await p.$eval('[data-cm="report"]', (b) => ({ off: b.disabled || b.getAttribute('aria-disabled') === 'true', tip: b.dataset.tip }));
    check('a live tab has no report, and the item says where it is', item.off && /Open the recording/.test(item.tip ?? ''), item);
  },
  { files, launch: null, setupArg: SETS, setup: (fake, sets) => Object.assign(fake, { checkSets: sets, checkOutcomes: {} }), settings: { checkAttach: { files: {}, layouts: {} } } },
);
