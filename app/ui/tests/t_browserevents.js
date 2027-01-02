// Events in browser-only mode (docs/manual/07-events.md): the Events panel in the rail with the markers and ranges you add, kept
// in this browser by what the file holds, and downloaded as the file a folder holds; a folder's `.tlmbench/events/` beside them, read-only; the events a marked column
// makes; marks on the charts and a table's tag; several files, a marker moved to another and Event matching; a reload, Reset
// and nothing written to the folder. t_browsereventsdrive tests the page's side without a browser.
// Needs the built page (just viewer); without it the test says so and passes.
import { readFileSync } from 'node:fs';
import { runTab } from './browsertab.js';

const csv = (n, more) => `t,v,mode,${more}\n${Array.from({ length: n }, (_, i) => `${i / 100},${Math.sin(i / 40)},${i < 300 ? 1 : i < 700 ? 3 : 2},${i}`).join('\n')}\n`;
const files = {
  'a.csv': csv(1200, 'rpm'),
  'b.csv': csv(1000, 'volts'),
  '.tlmbench/events/a.toml': 'schema = 1\nrecording = "a.csv"\nidentity = "someone-elses"\n\n[[event]]\nid = "s1"\nname = "Takeoff"\nnote = "Gusts from the west"\nstart = 1000000000\nby = "Ana"\n',
};

await runTab('browserevents', { files }, async ({ p, check, until, text, rail, row, openFolder, folder, reload, imports, settings }) => {
  const names = () => p.$$eval('#eventsPanel .ev .evname', (e) => e.map((x) => x.textContent));
  const has = (n) => until((n) => [...document.querySelectorAll('#eventsPanel .ev .evname')].some((x) => x.textContent === n), n);
  const kept = () => p.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tlmbench.events') ?? '{}')).flat());
  /** Cursors A and B at these seconds of the recording. */
  const cursors = async (a, b) => {
    await p.evaluate((t) => ['A', 'B'].forEach((c, k) => window.__tlmApp.setCursor(c, String(t[k] * 1e9))), [a, b]);
    return until((t) => window.__tlmApp.cursors().A === t, String(a * 1e9));
  };
  /** Names the event being edited. */
  const rename = async (name) => {
    await until(() => !!document.querySelector('#eventsPanel [data-evf="name"]'));
    await p.fill('#eventsPanel [data-evf="name"]', name);
    await p.dispatchEvent('#eventsPanel [data-evf="name"]', 'change');
    const ok = await has(name);
    await p.click('#eventsPanel [data-evdone]');
    return ok;
  };

  // ---------- a file whose import marks a column ----------
  await openFolder();
  await rail('explorer');
  await p.dblclick(row('a.csv'));
  check('the import dialog has an Events box for each column', await until(() => !!document.querySelector('#impCols [data-h="mode"] [data-evcol]')));
  await p.check('#impCols [data-h="mode"] [data-evcol]');
  check('the file opens', await imports(() => document.querySelectorAll('#stack section.pane').length > 0));
  await rail('events');
  check('the rail has Events, with the folder’s event and the ones the column makes', (await has('Takeoff')) && (await has('3')) && (await has('2')), await names());
  check('the folder’s is tagged Shared and the file’s File, with nothing to edit', (await p.$$('#eventsPanel [data-evro="shared"]')).length === 1 && (await p.$$('#eventsPanel [data-evro="file"]')).length === 2 && !(await p.$('#eventsPanel [data-evedit]')));

  // ---------- yours ----------
  await p.click('#evMarker');
  check('a marker with no cursor says to place one', await until(() => /Place cursor A first/.test(document.querySelector('#evMsg')?.textContent ?? '')), await text('#eventsPanel'));
  check('both cursors are placed', await cursors(5, 6));
  await p.click('#evMarker');
  check('Marker at A adds one, named and kept', (await rename('Liftoff')) && (await kept()).some((e) => e.name === 'Liftoff' && e.start === '5000000000' && e.duration === '0'), await kept());
  await p.click('#eventsPanel .evitem:has(.evname:text-is("Liftoff"))', { button: 'right' });
  await p.click('.evmenu [data-em="note"]');
  await p.fill('#eventsPanel [data-evf="note"]', 'Line one\nline two');
  await p.click('#eventsPanel [data-evdone]');
  check('a note on it is kept too', await until(() => Object.values(JSON.parse(localStorage.getItem('tlmbench.events') ?? '{}')).flat().some((e) => e.note === 'Line one\nline two')), await kept());
  await p.click('#eventsPanel [data-evnote="s1"]');
  check('the folder’s note opens under its event', await until(() => document.querySelector('#eventsPanel [data-evnotetext="s1"]')?.textContent === 'Gusts from the west'), await text('#eventsPanel'));
  await p.click('#evRange');
  check('Range A–B adds one that lasts', (await rename('Climb')) && (await kept()).some((e) => e.name === 'Climb' && e.duration === '1000000000'), await kept());
  check('every event is marked on the charts', await until(() => window.__tlmApp.eventsDrawn()[0] === 5), await p.evaluate(() => window.__tlmApp.eventsDrawn()));
  await p.click('#eventsPanel .evitem:has(.evname:text-is("Climb"))', { button: 'right' });
  await p.click('.evmenu [data-em="delete"]');
  check('Delete takes one away', (await until(() => ![...document.querySelectorAll('#eventsPanel .evname')].some((x) => x.textContent === 'Climb'))) && !(await kept()).some((e) => e.name === 'Climb'), await kept());
  await p.evaluate(() => {
    window.__put = Storage.prototype.setItem;
    Storage.prototype.setItem = function (k, v) {
      if (k === 'tlmbench.events') throw new DOMException('full', 'QuotaExceededError');
      return window.__put.call(this, k, v);
    };
  });
  await p.click('#evMarker');
  check('a browser with no room for an event says so, and keeps the ones it has', (await until(() => /storage for the page is full, so the event isn't kept/.test(document.querySelector('#evMsg')?.textContent ?? ''))) && (await kept()).length === 1, [await text('#evMsg'), await kept()]);
  await p.evaluate(() => void (Storage.prototype.setItem = window.__put));
  const [dl] = await Promise.all([p.waitForEvent('download'), p.click('#evExport')]);
  const out = readFileSync(await dl.path(), 'utf8');
  check('Export downloads yours as the file a folder holds, with none of the folder’s', dl.suggestedFilename() === 'a-csv.toml' && /recording = "a\.csv"/.test(out) && /name = "Liftoff"/.test(out) && !/Takeoff/.test(out), [dl.suggestedFilename(), out]);
  await rail('explorer');
  await p.evaluate(() => {
    const e = window.__tlmApp.eventList().find((x) => x.name === 'Liftoff');
    window.__tlmApp.setPanes([{ channels: [0], mode: 'table' }, { channels: [0] }]);
    // from the event on: the tagged row is the first in sight
    window.__tlmApp.setView(e.start, String(BigInt(e.start) + 500000000n));
  });
  check('a table tags the row it is at', await until(() => !!document.querySelector('#stack [data-evtag]')));
  await p.evaluate(() => document.querySelector('#stack [data-evtag]')?.click());
  check('a click on the tag shows it in the Events panel', await until(() => !!document.querySelector('[data-panel="events"]:not([hidden]) .ev.revealed')));

  // ---------- a reload ----------
  await reload();
  await rail('events');
  check('a reload brings back yours, the folder’s and the file’s', (await has('Liftoff')) && (await has('Takeoff')) && (await has('3')), await names());

  // ---------- several files ----------
  await rail('explorer');
  await p.click(row('b.csv'), { button: 'right' });
  await p.click('.filemenu [data-fm="add"]');
  check('a second file joins the tab', await imports(() => document.querySelectorAll('#explorer .row.slot').length === 2));
  await rail('events');
  check('events say which file they are of', await until(() => !!document.querySelector('#eventsPanel [data-evfilelbl]')), await names());
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }]));
  await p.waitForTimeout(500);
  check('cursors are placed again', await cursors(7, 8));
  await p.click('#evMarker');
  await until(() => !!document.querySelector('#eventsPanel [data-evf="file"]'));
  await p.selectOption('#eventsPanel [data-evf="file"]', '2');
  check('a marker moves to the other file', await until(() => Object.keys(JSON.parse(localStorage.getItem('tlmbench.events') ?? '{}')).length === 2), await kept());
  check('and is named there', await rename('Liftoff'));
  await p.click('#evExport');
  check('Export asks which file’s, of several with events of yours', await until(() => document.querySelectorAll('.evmenu [data-evout]').length === 2));
  const [dl2] = await Promise.all([p.waitForEvent('download'), p.click('.evmenu [data-evout="2"]')]);
  check('and downloads that one’s', dl2.suggestedFilename() === 'b-csv.toml' && /recording = "b\.csv"/.test(readFileSync(await dl2.path(), 'utf8')), dl2.suggestedFilename());
  const starts = () =>
    p.evaluate(() => [1, 2].map((s) => window.__tlmApp.eventList().find((e) => e.name === 'Liftoff' && (e.slot ?? 1) === s)?.start));
  const [a, b] = await starts();
  check('at a time of its own', a === '5000000000' && b === '7000000000', [a, b]);
  await rail('explorer');
  await p.click('#explorer .row.slot[data-slot="2"]');
  check('Alignment has Event matching', await until(() => !!document.querySelector('[data-falign="2"] option[value="events"]')));
  await p.selectOption('[data-falign="2"]', 'events');
  check('it lines the file up by the event both have', await until(() => /Paired 1 “Liftoff” event/.test(document.querySelector('.align[data-align="2"]')?.textContent ?? '')), await text('.align[data-align="2"]'));
  check('so the two are at one time', await until(() => {
    const l = [1, 2].map((s) => window.__tlmApp.eventList().find((e) => e.name === 'Liftoff' && (e.slot ?? 1) === s)?.start);
    return !!l[0] && l[0] === l[1];
  }), await starts());

  // ---------- reset, and nothing written ----------
  check('your events are kept apart from the settings', !JSON.stringify(await settings()).includes('Liftoff'));
  check('nothing was written to the folder', JSON.stringify(await folder()) === JSON.stringify(Object.keys(files).sort()), await folder());
  await rail('settings');
  await p.click('#setResetApp');
  for (const e of await p.$$('#resetDlg [data-reset]')) if (((await e.getAttribute('data-reset')) === 'events') !== (await e.isChecked())) await e.click();
  await p.click('#resetGo');
  check('Reset app › Your events forgets them', await until(() => localStorage.getItem('tlmbench.events') === null));
});
