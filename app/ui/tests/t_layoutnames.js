// A layout tab keeps the layout's name when its recording's tab takes another file: only the recording's own tab is
// named for its files (the layout tabs were renamed with it, and read as file tabs until the app was opened again).
import { run } from './lib.js';

const A = '/data/flight.tlm';
const B = '/data/gps.tlm';

run('layoutnames', async ({ p, check, until }) => {
  const names = () => p.$$eval('#wsTabs .wstab .nm', (e) => e.map((x) => x.textContent));
  const tabs = (want) => until((w) => JSON.stringify([...document.querySelectorAll('#wsTabs .wstab .nm')].map((x) => x.textContent)) === w, JSON.stringify(want));
  const slots = (n) => until((k) => document.querySelectorAll('#explorer .row.slot').length === k, n);
  await p.click('#wsTabNew');
  await p.click('.menu [role="menuitem"]:has-text("Review")');
  check('a layout opens beside the recording\'s tab', await tabs(['flight.tlm', 'Review']), await names());

  // a file added while the recording's tab is in front, the layout's behind it
  await p.click('#wsTabs .wstab:has-text("flight.tlm") .nm');
  await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm');
  await p.evaluate((b) => window.__tlmApp.addToTab(b), B);
  await slots(2);
  check('a file added names the recording\'s tab for both, and the layout\'s keeps its name', await tabs(['flight + gps', 'Review']), await names());
  check('...its tooltip listing both files', await until(([a, b]) => { const t = [...document.querySelectorAll('#wsTabs .wstab .nm')].at(-1).dataset.tip ?? ''; return t.includes(a) && t.includes(b); }, [A, B]));

  // and closed again from the layout's tab
  await p.click('#wsTabs .wstab:has-text("Review") .nm');
  await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Review');
  await p.click('#explorer .row.slot[data-slot="2"]', { button: 'right' });
  await p.click('.filemenu .mi:has-text("Close this file")');
  check('the file closed from the layout\'s tab leaves its name too', await tabs(['flight.tlm', 'Review']), await names());
}, {
  files: { [A]: {}, [B]: { channels: ['lat', 'lon'], units: ['deg', 'deg'] } },
  launch: A,
  settings: { workspaces: [{ schema: 1, name: 'Review', panes: [{ channels: ['accel_x'] }] }] },
});
