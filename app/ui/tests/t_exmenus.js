// Explorer's menus: the folder menu (open, expand and collapse all, remove the folder, close all files), the ⋯ menu
// (how many channels, add every channel shown, a new chart or table, files that can't be opened), the filter
// matching units and categories, "Open only this", and the title row (Add shown, Categories) and folder button.
import { run } from './lib.js';

const DIR = '/data/flights';
const files = { [`${DIR}/a/flight.tlm`]: {}, [`${DIR}/a/hover.csv`]: { channels: ['volts', 'amps'], units: ['V', 'A'] } };

run('exmenus', async ({ p, check, text, visible, fake, paneCount, until, settingsLS, wait }) => {
  const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
  const rows = () => p.$$eval('#explorer .tree .row', (r) => r.map((x) => x.querySelector('.nm').textContent));
  await fake(([d, u]) => ((window.__tlmFake.pickFolder = d), (window.__tlmFake.unopenable = [u])), [DIR, `${DIR}/a/notes.json`]);
  await p.click('#exFolder');
  await until(() => document.querySelectorAll('#explorer .row.file').length >= 2);
  check('files the app cannot open stay out of the list', !(await rows()).includes('notes.json'), await rows());

  check('a folder with no file open says "No file open", not the start page', (await visible('#noFile')) && !(await p.isVisible('#startPage >> visible=true')) && /No file open/.test(await text('#noFile')), await text('#empty'));
  await p.click('#noFileStart');
  check('and its Start page button opens the start page', await p.isVisible('#startPage >> visible=true'));
  await p.keyboard.press('Escape');
  check('Esc closes it, back to "No file open"', await visible('#noFile'));
  await p.click('#exMore');
  check('⋯ says how many are hidden', /Show files that can't be opened \(1 hidden\)/.test(await text('.exmenu')), await text('.exmenu'));
  await p.click('.exmenu [data-ex="showall"]');
  check('and Show lists them, dimmed', (await rows()).includes('notes.json') && (await p.$$('#explorer .row.cant')).length === 1);
  await p.dblclick('#explorer .row.cant');
  check('they do not open', (await p.$$('#wsTabs .wstab')).length === 0);
  await p.click('#exMore');
  await p.click('.exmenu [data-ex="showall"]');

  // folder menu: the folder's name and ▾ (with no folder the button opens one)
  check('the folder button shows the folder\'s name', (await text('#exFolder')) === 'flights' && (await p.getAttribute('#exFolder', 'aria-haspopup')) === 'menu', await text('#exFolder'));
  await p.click('#exFolder');
  await p.click('.exmenu [data-ex="collapse"]');
  check('Collapse all folders (menu)', (await rows()).join() === 'a', await rows());
  await p.click('#exFolder');
  await p.click('.exmenu [data-ex="expand"]');
  check('Expand all folders (menu)', (await rows()).join() === 'a,flight.tlm,hover.csv', await rows());

  // open one, then ⋯ adds
  await p.click('#explorer .row.file[data-path$="flight.tlm"]');
  check('a selected file offers Only this', await visible('#explorer .row.file.sel .tbtn[data-tip]'));
  await p.dblclick('#explorer .row.file[data-path$="flight.tlm"]');
  await until(() => document.querySelectorAll('#explorer .row.chan').length === 6);
  // the title row: Add shown says what it adds, Categories toggles the grouping (saved)
  check('Add shown names the count and the pane', (await p.getAttribute('#exAddShown', 'data-tip')) === 'Add all 6 channels to pane 1', await p.getAttribute('#exAddShown', 'data-tip'));
  check('Categories is on', (await p.getAttribute('#exCats', 'aria-pressed')) === 'true' && (await p.$$('#explorer .row.cat')).length > 1);
  await p.click('#exCats');
  check('Categories off: a flat list, saved', (await p.$$('#explorer .row.cat')).length === 0 && (await settingsLS()).exCategories === false);
  await p.click('#exCats');
  await p.click('[data-file-chev]');
  check('a file\'s channels fold away under it', (await p.$$('#explorer .row.chan')).length === 0 && (await settingsLS()).exFilesShut.length === 1);
  await p.click('[data-file-chev]');
  check('and come back', (await p.$$('#explorer .row.chan')).length === 6);
  await p.focus('#explorer .row.file.open');
  await p.keyboard.press('ArrowLeft');
  check('← on the file folds them too', (await p.$$('#explorer .row.chan')).length === 0);
  await p.keyboard.press('ArrowRight');
  check('→ shows them', (await p.$$('#explorer .row.chan')).length === 6);
  await p.fill('#explorer .exfilter input', 'rpm');
  const n = await paneCount();
  await p.click('#exMore');
  check('Add all N counts what the filter shows', /Add all 2 channels to pane/.test(await text('.exmenu')), await text('.exmenu'));
  await p.click('.exmenu [data-ex="new-table"]');
  check('Open them in a new table', (await paneCount()) === n + 1 && (await p.$$('#stack [data-table]')).length === 1);
  await p.fill('#explorer .exfilter input', 'deg');
  check('the filter matches units', (await p.$$('#explorer .row.chan')).length === 2, await rows());
  await p.fill('#explorer .exfilter input', 'accel');
  check('and categories', (await p.$$('#explorer .row.chan')).length === 2, await rows());
  await p.fill('#explorer .exfilter input', '');

  // a folder folds with a filter on (owner, Dec 3): the filter opens folders with a match, a click still closes one
  await p.fill('#explorer .exfilter input', 'hover');
  const hoverRow = () => p.$('#explorer .row.file[data-path$="hover.csv"]');
  check('the filter opens the folder with the match', await until(() => !!document.querySelector('#explorer .row.file[data-path$="hover.csv"]')));
  await p.click(`#explorer .row.dir[data-path="${DIR}/a"]`);
  check('a click folds it while filtering', await until(() => !document.querySelector('#explorer .row.file[data-path$="hover.csv"]')), !!(await hoverRow()));
  await p.click(`#explorer .row.dir[data-path="${DIR}/a"]`);
  check('...and opens it again', await until(() => !!document.querySelector('#explorer .row.file[data-path$="hover.csv"]')));
  await p.fill('#explorer .exfilter input', '');

  // ⋯ says how many channels it acts on, as the prototype's
  await p.click('#exMore');
  check('⋯ heads its items with the channels shown', /^6 channels/i.test(await text('.exmenu')), await text('.exmenu'));
  await p.keyboard.press('Escape');

  // Open with its default app: the OS opens the file (the app runs nothing itself)
  await p.click('#explorer .row.file[data-path$="flight.tlm"]', { button: 'right' });
  await p.click('.filemenu [data-fm="system"]');
  check('Open with its default app asks the OS to open the file', await until(() => window.__tlmFake.openedWithSystem?.length === 1 && window.__tlmFake.openedWithSystem[0].endsWith('flight.tlm')), await fake(() => window.__tlmFake.openedWithSystem));

  // an open file's right-click has the ⋯ menu's channel actions, for its own channels; a file not open has none
  await p.click('#explorer .row.file[data-path$="flight.tlm"]', { button: 'right' });
  check("an open file's menu adds all its channels", /Add all 6 channels to pane/.test(await text('.filemenu [data-fm="addall"]')), await text('.filemenu'));
  const before = await paneCount();
  await p.click('.filemenu [data-fm="newtable"]');
  check('and opens them in a new table', await until((n) => document.querySelectorAll('#stack section.pane').length === n + 1, before) && (await p.evaluate(() => window.__tlmApp.panes()[window.__tlmApp.sel()].length)) === 6 && (await p.evaluate(() => window.__tlmApp.modes()[window.__tlmApp.sel()])) === 'table', await p.evaluate(() => window.__tlmApp.panes()));
  await p.click('#explorer .row.file[data-path$="hover.csv"]', { button: 'right' });
  check('a file not open offers none', !(await p.$('.filemenu [data-fm="addall"]')) && !(await p.$('.filemenu [data-fm="newchart"]')));
  await p.keyboard.press('Escape');

  // Open only this
  await p.dblclick('#explorer .row.file[data-path$="hover.csv"]');
  await until(() => document.querySelectorAll('#wsTabs .wstab').length === 2);
  await p.click('#explorer .row.file[data-path$="flight.tlm"]', { button: 'right' });
  await p.click('.filemenu [data-fm="only"]').catch(() => {});
  await wait(400);
  check('Open only this closes the other tabs', (await p.$$('#wsTabs .wstab')).length === 1 && (await text('#wsTabs .nm')) === 'flight.tlm', await text('#wsTabs'));
  await p.click('#exFolder');
  await p.click('.exmenu [data-ex="remove"]');
  check('Remove the folder empties the tree but not the tabs', (await settingsLS()).folder === '' && (await p.$$('#wsTabs .wstab')).length === 1);
}, { files, launch: null });
