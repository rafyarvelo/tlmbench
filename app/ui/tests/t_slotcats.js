// Categories inside each file of a tab of several files (owner, Dec 3): each file's row groups its channels by category
// as a one-file tab does, each category folds on its own and is kept per file, and Collapse all and Expand all reach them.
import { run } from './lib.js';

const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;
const files = { [A]: {}, [B]: { channels: ['gps_lat', 'gps_lon', 'alt'], units: ['deg', 'deg', 'm'], samples: 20000, rate: 100 } };

run(
  'slotcats',
  async ({ p, check, fake, until, settingsLS }) => {
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm');
    await p.evaluate((b) => window.__tlmApp.addToTab(b), B);
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
    // the categories under each file's row, in order
    const tree = () => p.$$eval('#chans .row', (rs) => rs.filter((r) => r.matches('.slot, .cat')).map((r) => (r.matches('.slot') ? `#${r.dataset.slot}` : r.dataset.cat)));
    check('each file\'s channels are grouped by category under its row', await until(() => { const t = [...document.querySelectorAll('#chans .row')].filter((r) => r.matches('.slot, .cat')).map((r) => (r.matches('.slot') ? `#${r.dataset.slot}` : r.dataset.cat)); return t.join() === '#1,accel,motor,other,#2,gps,other'; }), await tree());
    // fold gps's "other": file 1's "other" stays open
    await p.click('#chans .row.slot[data-slot="2"] ~ .row.cat[data-cat="other"]');
    const closed = (await settingsLS()).exCatClosed ?? [];
    check('a category folds in its own file only, kept per file', closed.includes(`${B}\u0000other`) && !closed.includes('other') && !closed.includes(`${A}\u0000other`), closed);
    check('...and its channels hide there only', await until(() => ![...document.querySelectorAll('#chans .row.chan .nm')].some((n) => n.textContent === 'alt') && [...document.querySelectorAll('#chans .row.chan .nm')].some((n) => n.textContent === 'roll')));
    // Collapse all, then Expand all
    await p.click('#treeCollapse');
    const all = (await settingsLS()).exCatClosed ?? [];
    check('Collapse all folds every file\'s categories', [`${A}\u0000accel`, `${A}\u0000motor`, `${B}\u0000gps`].every((k) => all.includes(k)), all);
    await p.click('#treeExpand');
    check('Expand all opens them again', await until(() => [...document.querySelectorAll('#chans .row.chan .nm')].some((n) => n.textContent === 'alt')) && !((await settingsLS()).exCatClosed ?? []).some((k) => k.startsWith(B)), (await settingsLS()).exCatClosed);
    // the filter reaches them
    await p.fill('#explorer input[type=search]', 'lat');
    check('the filter shows the matching file\'s category only', await until(() => [...document.querySelectorAll('#chans .row.cat')].map((r) => r.dataset.cat).join() === 'gps'), await p.$$eval('#chans .row.cat', (r) => r.map((x) => x.dataset.cat)));
  },
  { files, launch: null },
);
