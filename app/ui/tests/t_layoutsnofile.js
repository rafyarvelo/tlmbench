// With no file open, your layouts can't open (they lay out the file in front) and say "open a file first" wherever
// they are listed; a layout shared in the folder opens its own files, so it can, from the start page too (owner, rc.7 14.3).
import { run } from './lib.js';

const ROOT = '/rec';
const REVIEW = { schema: 1, name: 'Flight review', by: 'a.chen', files: [{ path: 'flights/a.tlm', slot: 1 }], panes: [{ channels: ['accel_x'] }] };

run(
  'layoutsnofile',
  async ({ p, check, fake, until, text }) => {
    await fake((v) => (window.__tlmFake.views['/rec'] = v), { 'flight-review.tlmview.json': REVIEW });
    await p.click('#wsTabNew');
    await until(() => document.querySelectorAll('.addmenu [data-shopen]').length === 1);
    check('the + menu: yours says to open a file first', /open a file first/.test(await text('.addmenu [data-wsopen="Mine"]')), await text('.addmenu [data-wsopen="Mine"]'));
    await p.keyboard.press('Escape');
    await p.click('[data-rail="layouts"]');
    check('Layouts sidebar: the same words', await until(() => /open a file first/.test(document.querySelector('[data-lopen="Mine"]')?.textContent ?? '')), await text('[data-lopen="Mine"]'));
    await p.click('#b-start');
    const mine = '#startPage [data-layout="Mine"]';
    const theirs = '#startPage [data-layout="flight-review.tlmview.json"]';
    check('start page: yours says to open a file first, and is off', await until((m) => /open a file first/.test(document.querySelector(m)?.textContent ?? ''), mine) && (await p.$eval(mine, (b) => b.disabled)), await text(mine).catch(() => ''));
    check("...the folder's can open", await until((t) => document.querySelector(t)?.disabled === false, theirs));
    await p.click(theirs);
    check("the folder's layout opens its file with no file open", await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Flight review'), await text('#wsTabs').catch(() => ''));
  },
  { files: { '/rec/flights/a.tlm': { channels: ['accel_x', 'roll'] } }, launch: null, settings: { folder: ROOT, workspaces: [{ schema: 1, name: 'Mine', panes: [{ channels: ['accel_x'] }] }] } },
);
