// The start page: what shows with no file (open a folder or recording, connect a live source, recent recordings),
// the rail's logo opening it over the tabs (Esc or opening something closes it), recent recordings kept newest
// first, and "Show this page at launch" (on: it is over the restored tabs at launch; off: it isn't); recent folders, each
// opening with its session, one that is gone said so and removable.
import { run } from './lib.js';

const LONG = '/data/bench/2026-12-20 endurance run with the second battery pack and the new controller firmware.csv';
const files = { [LONG]: {}, '/data/a.tlm': {}, '/data/b.tlm': {}, '/data/c.tlm': {}, '/runs/x/1.tlm': {}, '/runs/y/2.tlm': {} };

run('start', async ({ p, check, text, visible, fake, until, settingsLS, wait }) => {
  check('no file: the start page', (await p.isVisible('#startPage >> visible=true')) && /Open folder/.test(await text('#startPage')) && /None yet/.test(await text('#startPage')));
  await p.click('[data-start="live"] >> visible=true');
  check('Connect live source… opens the dialog', await visible('#lvConnect'));
  await p.keyboard.press('Escape');

  await fake((d) => (window.__tlmFake.pick = d), '/data/a.tlm');
  await p.click('[data-start="open"] >> visible=true');
  check('Open recording… opens a file and the page goes', await until(() => document.querySelectorAll('#wsTabs .wstab').length === 1) && !(await p.isVisible('#startPage >> visible=true')));
  for (const f of ['/data/b.tlm', '/data/c.tlm']) {
    await fake((d) => (window.__tlmFake.pick = d), f);
    await p.click('#b-start');
    await p.click('[data-start="open"] >> visible=true');
    await wait(300);
  }
  await until(() => document.querySelectorAll('#wsTabs .wstab').length === 3);
  check('recent recordings, newest first', (await settingsLS()).recent.join() === '/data/c.tlm,/data/b.tlm,/data/a.tlm', (await settingsLS()).recent);

  await p.click('#b-start');
  check('the logo opens the page over the tabs', (await p.isVisible('#startPage >> visible=true')) && (await p.$$eval('.start.overlay [data-recent]', (e) => e.map((x) => x.dataset.recent))).join() === '/data/c.tlm,/data/b.tlm,/data/a.tlm');
  check('a recent recording says its folder, channels and length (D-ui-36)', /\/data · \d+ channels? · /.test(await text('.start.overlay [data-recent="/data/c.tlm"]')), await text('.start.overlay [data-recent="/data/c.tlm"]'));
  check('the page has the three cards, Live sources and Layouts beside the recents', (await p.$$('.start.overlay .card')).length === 3 && /live sources/i.test(await text('.start.overlay')) && /layouts/i.test(await text('.start.overlay')) && /No layouts yet/.test(await text('.start.overlay')), [(await p.$$('.start.overlay .card')).length, await text('.start.overlay')]);
  await p.keyboard.press('Escape');
  check('Esc closes it', !(await p.isVisible('#startPage >> visible=true')));
  await p.click('#b-start');
  await p.click('[data-recent="/data/a.tlm"] >> visible=true');
  check('a recent recording opens its tab and closes the page', !(await p.isVisible('#startPage >> visible=true')) && (await text('#wsTabs [aria-selected=true] .nm')) === 'a.tlm');

  // a long name stays on one line, cut short, with the whole path in the row's tip (1.0.0's pass: it wrapped to three)
  await p.evaluate((f) => window.__tlmApp.openPaths([f]), LONG);
  await until(() => document.querySelectorAll('#wsTabs .wstab').length === 4);
  await p.click('#b-start');
  const row = await p.$eval(`.start.overlay [data-recent="${LONG}"]`, (e) => ({ row: e.getBoundingClientRect().height, one: document.querySelector('.start.overlay [data-recent="/data/a.tlm"]').getBoundingClientRect().height, tip: e.dataset.tip, over: e.scrollWidth > e.clientWidth }));
  check('a long name keeps its row to one line, inside the list', row.row === row.one && !row.over && row.tip === LONG, row);
  await p.keyboard.press('Escape');
  await p.evaluate(() => [...document.querySelectorAll('#wsTabs .wstab')].find((t) => /endurance/.test(t.innerText)).querySelector('.tx').click());
  await until(() => document.querySelectorAll('#wsTabs .wstab').length === 3);

  // at launch
  await p.reload();
  await wait(1200);
  check('at launch the page is over the restored tabs', (await p.isVisible('#startPage >> visible=true')) && (await p.$$('#wsTabs .wstab')).length === 3);
  await p.click('#startPage [data-set="showStart"] >> visible=true');
  check('the switch turns it off, saved', (await settingsLS()).showStart === false);
  await p.reload();
  await wait(1200);
  check('then it stays closed at launch', !(await p.isVisible('#startPage >> visible=true')));

  // Recent folders (owner, Dec 13: in v1): the folders opened last, newest first, each opening with its session
  const openFolder = async (dir) => {
    await fake((d) => (window.__tlmFake.pickFolder = d), dir);
    if (!(await p.isVisible('#startPage >> visible=true'))) await p.click('#b-start');
    await p.click('[data-start="folder"] >> visible=true');
    await until(() => document.querySelector('#explorer')?.textContent.includes(dir === '/runs/x' ? '1.tlm' : '2.tlm'));
    await wait(300);
  };
  await openFolder('/runs/x');
  await p.evaluate(() => window.__tlmApp.openPaths(['/runs/x/1.tlm']));
  await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === '1.tlm');
  await wait(300);
  await openFolder('/runs/y');
  check('opening folders keeps them, newest first', (await settingsLS()).recentFolders?.join() === '/runs/y,/runs/x', (await settingsLS()).recentFolders);
  const startShown = async () => (await p.isVisible('#startPage >> visible=true')) || (await p.click('#b-start'), await until(() => !!document.querySelector('#startPage')?.offsetParent));
  await startShown();
  const rows = () => p.$$eval('#startPage [data-recentfolder]', (e) => e.filter((x) => x.offsetParent).map((x) => x.dataset.recentfolder));
  check('the start page lists them beside the recent recordings', (await rows()).join() === '/runs/y,/runs/x' && /current/.test(await text('#startPage [data-recentfolder="/runs/y"]')), [await rows(), await text('#startPage [data-recentfolder="/runs/y"]')]);
  await p.click('#startPage [data-recentfolder="/runs/x"] .connopen');
  check('one opens its folder in Explorer, and the page goes', await until(() => document.querySelector('#explorer')?.textContent.includes('1.tlm')) && !(await p.isVisible('#startPage >> visible=true')) && (await settingsLS()).folder === '/runs/x');
  check('with its session: the file it had open comes back', await until(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((n) => n.textContent === '1.tlm')));
  check('and it is the newest again', (await settingsLS()).recentFolders.join() === '/runs/x,/runs/y', (await settingsLS()).recentFolders);
  // a folder that is gone says so, isn't opened, and can be removed
  await fake(() => delete window.__tlmFake.files['/runs/y/2.tlm']);
  await startShown();
  const y = '#startPage [data-recentfolder="/runs/y"]';
  check('a folder that is gone says so', await until(() => document.querySelector('#startPage [data-recentfolder="/runs/y"]')?.classList.contains('gone')) && /Not found/.test(await text(y)) && (await p.$eval(`${y} .connopen`, (b) => b.disabled)), await text(y));
  check('one that is there does not', !(await p.$eval('#startPage [data-recentfolder="/runs/x"]', (e) => e.classList.contains('gone'))));
  await p.click(`${y} [data-folderx] >> visible=true`);
  check('× removes it from the start page', (await rows()).join() === '/runs/x' && (await settingsLS()).recentFolders.join() === '/runs/x', await rows());
}, { files, launch: null });
