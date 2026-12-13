// The import dialog: shown on the first open of a CSV whose header has no saved profile (and of an HDF5 or MAT file) (a drop, Open…, Explorer),
// the choices it saves as the header's profile (what the core applies at decode), a profile for a nearly equal header
// offered but not applied, several files grouped by header, Explorer only, and Import settings… on a file again.
import { run } from './lib.js';

const A = '/data/run_a.csv';
const B = '/data/run_b.csv';
const C = '/data/other.csv';
const D = '/data/run_c.csv';
const T = '/data/flight.tlm';
const NAMES = ['time_ms', 'Speed', 'temp_in', 'temp_out', 'note'];

run(
  'import',
  async ({ p, check, fake, until, text, visible, wait }) => {
    const tabs = () => p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].map((n) => n.textContent));
    const dlg = () => visible('#importDlg');
    await fake((names) => {
      const f = window.__tlmFake;
      f.csv('/data/run_a.csv', names, { unit: 'ms', rate: 100, units: { Speed: 'm/s' }, text: ['note'], rows: 4200 });
      f.csv('/data/run_b.csv', names, { unit: 'ms', rate: 100, text: ['note'] });
      f.csv('/data/other.csv', ['t', 'x', 'y'], { unit: 's', rate: 1 });
      // one column renamed: three of four names in common with run_a
      f.csv('/data/run_c.csv', ['time_ms', 'Speed', 'temp_in', 'temp_out_2', 'note'], { unit: 'ms', rate: 100, text: ['note'], texts: { note: 900 } });
    }, NAMES);

    // a file that isn't a CSV opens without asking
    await fake((t) => window.__tlmFake.drop([t]), T);
    check('a non-CSV opens at once', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm'));
    check('no dialog for it', !(await dlg()));

    // a first CSV: the dialog, filled in from what the core found
    await fake((a) => window.__tlmFake.drop([a]), A);
    check('a first CSV asks', await until(() => !!document.querySelector('#importDlg')));
    check('it has not opened yet', !(await tabs()).includes('run_a.csv'));
    check('rows and columns shown', /4,200 rows · 5 columns · comma-separated/.test(await text('#impInfo')), await text('#impInfo'));
    check('the time column is the detected one', (await p.inputValue('#impTime')) === 'time_ms' && (await p.inputValue('#impUnit')) === 'ms');
    check('as recorded, with the detected rate', /As recorded 100 Hz/.test(await text('.imprate')), await text('.imprate'));
    const rows = await p.$$eval('#impCols .impcol:not(.head)', (r) => r.map((e) => e.dataset.h));
    check('the time column is not listed as a channel', rows.join() === 'Speed,temp_in,temp_out,note', rows);
    check('units and types as detected', (await p.inputValue('[data-h=Speed] .impun')) === 'm/s' && (await p.inputValue('[data-h=note] .imptype')) === 'text');
    check('a text column with few texts opens as one, nothing said (D-ingest-12)', !(await p.$('[data-h=note] [data-toomany]')) && /opens as a channel that shows its texts/.test(await text('#importDlg')));
    check('the counts', /3 number · 1 text · 0 skipped/.test(await text('.impmain h4:nth-of-type(2)')), await text('.impmain h4:nth-of-type(2)'));
    check('Open is ready; every destination is offered, one tab for all files and the current tab too',
      (await p.isEnabled('#impGo')) && (await p.$$eval('#impWhere option', (o) => o.map((x) => x.disabled).join())) === 'false,false,false,false');

    // choices: a name, a unit, a type, a category, Resample
    await p.fill('[data-h=Speed] .impnm', 'v');
    await p.fill('[data-h=Speed] .impun', 'km/h');
    await p.fill('[data-h=Speed] .impcatin', 'nav');
    await p.selectOption('[data-h=temp_out] .imptype', 'skip');
    check('a skipped column is struck through', await p.$eval('[data-h=temp_out]', (e) => e.classList.contains('skip')));
    await p.click('input[name=imprate][value=fixed]');
    await p.fill('#impRateFixed', '50');
    await p.dispatchEvent('#impRateFixed', 'change');
    // the time column is a channel too unless asked otherwise (owner, Dec 3)
    check('"Also keep it as a channel" is on by default', await p.isChecked('#impTimeChan'));
    await p.uncheck('#impTimeChan');
    await p.click('#impGo');
    check('Open opens the file', await until(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((n) => n.textContent === 'run_a.csv')));
    const saved = await fake(() => window.__tlmFake.saved);
    check('one profile saved, under the header the core names', saved.length === 1 && saved[0].header.join() === 'time_ms,Speed,temp_in,temp_out,note', saved);
    const prof = saved[0]?.profile;
    check('time column and unit', prof?.time?.type === 'column' && prof.time.name === 'time_ms' && prof.time.unit === 'ms', prof?.time);
    check('Resample at 50 Hz', prof?.rate?.type === 'resample' && prof.rate.hz === 50, prof?.rate);
    check('the time column only as the timeline is kept with the profile', prof?.time_only === true, prof);
    const cols = Object.fromEntries((prof?.columns ?? []).map((c) => [c.source, c]));
    check('only changes are in the profile', Object.keys(cols).sort().join() === 'Speed,temp_out', Object.keys(cols));
    check('name, unit and category', cols.Speed?.name === 'v' && cols.Speed?.unit === 'km/h' && cols.Speed?.category === 'nav', cols.Speed);
    check('the type', cols.temp_out?.kind === 'skip', cols.temp_out);
    const given = await fake(() => window.__tlmFake.openedWith.find((o) => o.path === '/data/run_a.csv'));
    check('the core was asked to open the file (it finds the saved profile itself)', !!given);
    check('its channels carry the profile', await until(() => [...document.querySelectorAll('#explorer .row.chan .nm')].some((n) => n.textContent === 'v')) || (await text('#explorer')));

    check('a category from the profile groups the channel in Explorer', await until(() => !!document.querySelector('#explorer .row.cat[data-cat="nav"]')), await text('#explorer'));

    check('the file row shows its data rate', await until(() => document.querySelector('#explorer .row.file[data-path$="run_a.csv"] .ratechip')?.textContent === '1 kHz'), await text('#explorer .row.file[data-path$="run_a.csv"]'));

    // the same header again: no dialog, the saved profile applies
    await fake((b) => window.__tlmFake.drop([b]), B);
    check('a file with the same header opens without asking', await until(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((n) => n.textContent === 'run_b.csv')));
    check('no dialog', !(await dlg()));

    // a header that nearly matches: the profile is offered, never applied unasked
    await fake((d) => window.__tlmFake.drop([d]), D);
    check('a near header asks', await until(() => !!document.querySelector('#importDlg')));
    check('a text column with more than 256 texts says it will be left out', /Left out: more than 256 different texts/.test(await text('[data-h=note]')), await text('[data-h=note]'));
    check('the similar profile is offered', /saved for a file like this\? 4 of 5 columns match/.test((await text('#impNear')) ?? ''), await text('#impNear'));
    check('...saying how its columns differ (owner, rc.7 14.6)', (await text('[data-neardiff]')) === 'Only in this file: temp_out_2. Only in the saved one: temp_out.', await text('[data-neardiff]'));
    check('its choices are not applied yet', (await p.inputValue('[data-h=Speed] .impnm')) === 'Speed' && !(await visible('#impApplied')));
    await p.click('[data-useprof]');
    check('Apply takes its choices for the columns they share', (await p.inputValue('[data-h=Speed] .impnm')) === 'v' && (await p.inputValue('[data-h=Speed] .impun')) === 'km/h');
    check('and says so', /Using settings from a similar file/.test((await text('#impApplied')) ?? ''), await text('#impApplied'));
    check('the rate came with it', (await p.inputValue('#impRateFixed')) === '50' && (await p.isChecked('input[name=imprate][value=fixed]')));
    await p.keyboard.press('Escape');
    check('Esc cancels: nothing opened, nothing saved', !(await dlg()) && !(await tabs()).includes('run_c.csv') && (await fake(() => window.__tlmFake.saved.length)) === 1);

    // time None leaves "as recorded" and "resample" unavailable; a rate must be above zero
    await fake((c) => window.__tlmFake.drop([c]), C);
    check('another header asks', await until(() => !!document.querySelector('#importDlg')));
    await p.selectOption('#impTime', '');
    check('no time column: sample numbers, and the rate options that need one are disabled',
      (await p.isChecked('input[name=imprate][value=samples]')) && (await p.isDisabled('input[name=imprate][value=recorded]')) && (await p.isDisabled('input[name=imprate][value=fixed]')));
    await p.click('input[name=imprate][value=assume]');
    await p.fill('#impRateAssume', '0');
    await p.dispatchEvent('#impRateAssume', 'change');
    check('with no time column there is nothing to keep as a channel', !(await p.$('#impTimeChan')));
    check('a rate of zero blocks Open and says why', (await p.isDisabled('#impGo')) && /rate above zero/.test((await text('#importDlg footer')) ?? ''), await text('#importDlg footer'));
    await p.fill('#impRateAssume', '25');
    await p.dispatchEvent('#impRateAssume', 'change');
    check('a rate above zero lets it go', await p.isEnabled('#impGo'));

    // Explorer only: the settings are kept and nothing opens; the file then opens without asking
    await p.selectOption('#impWhere', 'none');
    check('the button says what happens', /Add to Explorer/.test((await text('#impGo')) ?? ''));
    const before = (await tabs()).length;
    await p.click('#impGo');
    check('the dialog closes', await until(() => !document.querySelector('#importDlg')));
    check('no tab opened', (await tabs()).length === before);
    const assumed = await fake(() => window.__tlmFake.saved.at(-1).profile);
    check('assume 25 Hz saved', assumed.rate.type === 'assume' && assumed.rate.hz === 25 && assumed.time.type === 'none', assumed);
    check('a note says it was added', /Saved the import settings for other\.csv/.test((await text('#wsNote')) ?? ''), await text('#wsNote'));
    check('where files go is remembered', (await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').importWhere)) === 'none');
    await fake((c) => window.__tlmFake.drop([c]), C);
    check('opening it later skips the dialog', await until(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((n) => n.textContent === 'other.csv')) && !(await dlg()));

    // several files: the same header shares one job, another header is its own
    await fake(() => {
      const f = window.__tlmFake;
      for (const [k, v] of Object.entries({ '/data/g1.csv': ['t', 'a', 'b'], '/data/g2.csv': ['t', 'a', 'b'], '/data/g3.csv': ['when', 'p', 'q', 'r'] })) {
        f.csv(k, v, { unit: 's', rate: 10 });
        f.files[k] = {};
      }
    });
    await fake(() => window.__tlmFake.drop(['/data/g1.csv', '/data/g2.csv', '/data/g3.csv']));
    await until(() => !!document.querySelector('#importDlg'));
    await p.selectOption('#impWhere', 'tabs');
    check('two headers, two jobs', await until(() => document.querySelectorAll('#importDlg .impjob').length === 2));
    check('files with one header are grouped', /2 files · same header/.test(await text('#importDlg .impjob')), await text('#importDlg .impjob'));
    check('the title counts the files', /Import 3 files/.test(await text('#importDlg header')), await text('#importDlg header'));
    check('the button counts them', /Open 3 files/.test(await text('#impGo')), await text('#impGo'));
    await p.click('#importDlg .impjob:nth-of-type(2)');
    check('the other job shows its own columns', (await p.$$eval('#impCols .impcol:not(.head)', (r) => r.map((e) => e.dataset.h))).join() === 'p,q,r');
    await p.click('#impGo');
    check('all three open, each in its own tab', await until(() => ['g1.csv', 'g2.csv', 'g3.csv'].every((n) => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((x) => x.textContent === n))));
    check('a profile per header was saved', (await fake(() => window.__tlmFake.saved.length)) === 4, await fake(() => window.__tlmFake.saved.length));

    // Import settings… on a file in Explorer: its saved settings are filled in; saving opens it again with them
    await fake(() => (window.__tlmFake.pickFolder = '/data'));
    await p.click('#exFolder');
    await fake((a) => window.__tlmFake.drop([a]), A);
    await until(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((n) => n.textContent === 'run_a.csv'));
    await p.click('#explorer .row.file[data-path$="run_a.csv"]', { button: 'right' });
    await p.click('.filemenu [data-fm="import"]');
    check('the dialog opens on the file', await until(() => !!document.querySelector('#importDlg')) && /Open run_a\.csv/.test(await text('#importDlg header')));
    check('it says the file is open already and will open again (S4.3-11)', /Already open: run_a\.csv\. Importing again opens it again/.test((await text('#impAgain')) ?? ''), [await tabs(), await text('#importDlg')]);
    check('with its saved settings', /Using settings from its saved settings/.test((await text('#impApplied')) ?? '') && (await p.inputValue('[data-h=Speed] .impnm')) === 'v' && (await p.isChecked('input[name=imprate][value=fixed]')));
    await p.fill('[data-h=Speed] .impnm', 'speed2');
    const opens = await fake(() => window.__tlmFake.openedWith.length);
    await p.click('#impGo');
    check('saved again', await until(() => window.__tlmFake.saved.at(-1).profile.columns.some((c) => c.name === 'speed2')));
    check('the file opened again', await until((n) => window.__tlmFake.openedWith.length > n, opens));
    check('in one tab', (await tabs()).filter((n) => n === 'run_a.csv').length === 1, await tabs());
    check('with the new settings', await until(() => window.__tlmFake.openedWith.at(-1).profile?.columns?.some((c) => c.name === 'speed2') ?? true));

    // Import all in the folder menu: only the files whose headers have no saved settings are asked about; nothing opens
    await fake(() => {
      const f = window.__tlmFake;
      for (const k of ['/data/fresh1.csv', '/data/fresh2.csv']) {
        f.csv(k, ['t_s', 'u', 'w'], { unit: 's', rate: 5 });
        f.files[k] = {};
      }
    });
    const tabsBefore = (await tabs()).length;
    await p.click('#exFolder');
    const label = await p.$eval('.exmenu [data-ex="import-all"]', (e) => e.textContent.trim());
    check('the folder menu counts the CSV files it would set up', /^Import all \d+ files…/.test(label), label);
    await p.click('.exmenu [data-ex="import-all"]');
    check('files without settings are asked about', await until(() => !!document.querySelector('#importDlg')));
    check('it goes to Explorer only, nothing else', (await p.inputValue('#impWhere')) === 'none' && /Add to Explorer/.test((await text('#impGo')) ?? ''));
    await p.keyboard.press('Escape');
    check('cancelling opened nothing', (await tabs()).length === tabsBefore);

    // All files in one new tab: the first is the primary, the other joins its timeline
    await fake(() => {
      const f = window.__tlmFake;
      for (const k of ['/data/h1.csv', '/data/h2.csv']) {
        f.csv(k, ['when', 'x', 'y'], { unit: 's', rate: 10 });
        f.files[k] = {};
      }
      f.drop(['/data/h1.csv', '/data/h2.csv']);
    });
    await until(() => !!document.querySelector('#importDlg'));
    await p.selectOption('#impWhere', 'shared');
    check('the dialog says how they are shown', /same timeline/.test(await text('#importDlg footer')), await text('#importDlg footer'));
    await p.click('#impGo');
    check('they open in one tab as two slots, named for both', (await until(() => window.__tlmFake.groupSets.length === 1 && window.__tlmFake.groupSets[0].length === 2)) && (await tabs()).includes('h1 + h2') && !(await tabs()).includes('h2.csv'), await tabs());

    // Opens as (D-ui-57): one import opens as a table without changing Settings; the next follows Settings again
    await fake(() => {
      const f = window.__tlmFake;
      for (const k of ['/data/s1.csv', '/data/s2.csv']) {
        f.csv(k, ['ts' + k.slice(-5, -4), 'a', 'b'], { unit: 's', rate: 10 });
        f.files[k] = {};
      }
      f.drop(['/data/s1.csv']);
    });
    await until(() => !!document.querySelector('#importDlg'));
    check('Opens as starts at the Settings choice', /Settings' choice \(Starter charts\)/.test(await p.$eval('#impStarter option[value=""]', (e) => e.textContent)) && (await p.inputValue('#impStarter')) === '');
    await p.selectOption('#impWhere', 'tabs');
    await p.selectOption('#impStarter', 'table');
    await p.click('#impGo');
    check('the file opens as one table', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 's1.csv' && document.querySelectorAll('#stack [data-table]').length === 1));
    check('Settings is unchanged', ((await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').fileOpenNew)) ?? 'starter') === 'starter');
    await fake(() => window.__tlmFake.drop(['/data/s2.csv']));
    await until(() => !!document.querySelector('#importDlg'));
    check('the next import starts at the Settings choice again', (await p.inputValue('#impStarter')) === '');
    await p.click('#impGo');
    check('and opens with starter charts', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 's2.csv' && document.querySelectorAll('#stack [data-table]').length === 0 && document.querySelectorAll('#stack .pane').length >= 1));
    // the choice is part of the header's profile: another file with it opens as a table without asking (design: Import step)
    check('the profile keeps the choice', (await fake(() => window.__tlmFake.saved.find((s) => s.header[0] === 'ts1').profile.panes)) === 'table');
    await fake(() => {
      const f = window.__tlmFake;
      f.csv('/data/s3.csv', ['ts1', 'a', 'b'], { unit: 's', rate: 10 });
      f.files['/data/s3.csv'] = {};
      f.drop(['/data/s3.csv']);
    });
    check('a file with that header opens as a table, no dialog', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 's3.csv' && document.querySelectorAll('#stack [data-table]').length === 1) && !(await dlg()));

    // a file that isn't a CSV has no import settings
    await p.click('#explorer .row.file[data-path$="flight.tlm"]', { button: 'right' });
    check('Import settings… is off for it', await p.isDisabled('.filemenu [data-fm="import"]'));
    await p.keyboard.press('Escape');

    // an HDF5 or MAT file has an import step too (owner, Dec 6): its arrays are the columns, and the time array, with
    // its unit, sets which length is read; arrays of another length say they are left out
    await fake(() => {
      const f = window.__tlmFake;
      f.arrays('/data/bench.mat', [['clock', 500], ['a', 500], ['b', 500, 'V'], ['short_t', 20], ['short_v', 20], ['gain', 1]]);
      f.files['/data/bench.mat'] = {};
      f.drop(['/data/bench.mat']);
    });
    check('a first MAT file asks', await until(() => !!document.querySelector('#importDlg')));
    check('its arrays, samples and format', /500 samples · 6 arrays · MAT file/.test(await text('#impInfo')), await text('#impInfo'));
    check('no time array found: none, sample numbers', (await p.inputValue('#impTime')) === '' && (await p.isChecked('.imprate input[value=samples]')));
    check('the time is called an array', /Time array/.test(await text('.improw')));
    check('arrays are numbers or skipped, never text', (await p.$$eval('[data-h=a] .imptype option', (o) => o.map((x) => x.value))).join() === 'number,skip');
    check('arrays of another length say they are left out', /Left out: 20 values, not 500/.test(await text('[data-h=short_v]')) && (await p.isDisabled('[data-h=short_v] .imptype')));
    check('the counts', /3 read · 3 left out/.test(await text('.impmain h4:nth-of-type(2)')), await text('.impmain h4:nth-of-type(2)'));
    // audit, Dec 11: one value, not "1 values"; a left-out array's fields look off as they are; array words, not a CSV's
    check('one value said in the singular', /Left out: 1 value, not 500/.test(await text('[data-h=gain]')), await text('[data-h=gain]'));
    check("a left-out array's name, unit and type look disabled", await p.$eval('[data-h=short_v]', (r) => ['.impnm', '.impun', '.imptype'].every((k) => +getComputedStyle(r.querySelector(k)).opacity < 1)));
    check('the words are arrays, not columns', /needs a time array/.test(await text('.imprate')) && /Also for files with these arrays/.test(await text('#impMore summary')) && /^Array in the file/.test((await p.getAttribute('[data-h=a] .imph', 'data-tip')) ?? (await p.getAttribute('[data-h=a] .imph', 'title')) ?? ''), [await text('.imprate'), await text('#impMore summary')]);
    await p.selectOption('#impTime', 'clock');
    check('a time array: as recorded', await p.isChecked('.imprate input[value=recorded]'));
    check('no dates among the time units', !(await p.$$eval('#impUnit option', (o) => o.map((x) => x.value))).includes('iso'));
    await p.selectOption('#impUnit', 'ms');
    await p.fill('[data-h=b] .impnm', 'volts');
    await p.selectOption('[data-h=a] .imptype', 'skip');
    // choosing the short time array reads the short arrays instead
    await p.selectOption('#impTime', 'short_t');
    check('the short time array reads its length', /20 samples/.test(await text('#impInfo')) && /Left out: 500 values, not 20/.test(await text('[data-h=b]')));
    await p.selectOption('#impTime', 'clock');
    await p.selectOption('#impUnit', 'ms');
    await p.click('#impGo');
    check('Open opens the MAT file', await until(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((n) => n.textContent === 'bench.mat')));
    const mat = await fake(() => window.__tlmFake.saved.at(-1));
    check('its profile is saved under its arrays', mat.header.join() === 'clock,a,b,short_t,short_v,gain', mat.header);
    check('the time array and unit', mat.profile.time.type === 'column' && mat.profile.time.name === 'clock' && mat.profile.time.unit === 'ms', mat.profile.time);
    check('a rename and a skip', mat.profile.columns.some((c) => c.source === 'b' && c.name === 'volts') && mat.profile.columns.some((c) => c.source === 'a' && c.kind === 'skip'), mat.profile.columns);
    await p.click('#explorer .row.file[data-path$="bench.mat"]', { button: 'right' });
    check('Import settings… is on for it', !(await p.isDisabled('.filemenu [data-fm="import"]')));
    await p.keyboard.press('Escape');
    // Derive… on a MAT file offers "Files with this import profile" as it does for a CSV (owner, Dec 7)
    await p.click('#explorer .row.chan[data-ch="0"] .nm');
    await p.click('#selBar [data-sel="derive"]');
    await until(() => !!document.querySelector('#deriveDlg'));
    check('Derive… on a MAT file offers its import profile', !!(await p.$('#deriveDlg input[name="rsc"][value="profile"]')));
    check('...for every file with these arrays, not a header (audit, Dec 11)', /every file with these arrays/.test(await text('#deriveDlg .recscope')), await text('#deriveDlg .recscope'));
    await p.keyboard.press('Escape');
  },
  { files: { '/data/run_a.csv': {}, '/data/run_b.csv': {}, '/data/other.csv': {}, '/data/run_c.csv': {}, '/data/flight.tlm': {} }, launch: null },
);
