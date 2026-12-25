// Alignment methods that fit (S5.6-05): Sync points (a point from cursors A and B, a second point, remove), Event
// matching (asks the core for the events method, the picker names the event) and Time channel (asks for the time
// source, applies the map it returns, Keep and Undo). Each asks the core for its method with its arguments and the
// map that comes back is the one in force. The fake core stands in for the matching itself (the core's own tests are
// `tlmbench-core::timemap` and the store's align tests).
import { run } from './lib.js';

const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;
const files = { [A]: {}, [B]: { channels: ['lat', 'lon', 'accel_x'], units: ['deg', 'deg', 'g'], samples: 20000, rate: 100 } };

const S = 1000000000n;

run(
  'alignmethods',
  async ({ p, check, text, visible, fake, until }) => {
    const calls = (k) => fake((k) => window.__tlmFake[k], k);
    const last = async () => (await calls('aligns')).at(-1);
    const offset = () => text('[data-offset]');
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm');
    await p.click(`#explorer .row.file[data-path="${B}"]`);
    await p.click('#explorer .row.file.sel', { button: 'right' });
    await p.click('.filemenu [data-fm="add"]');
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
    await p.click('#explorer .row.slot[data-slot="2"]');
    check('the Alignment section opens', await visible('.align[data-align="2"]'));
    const methods = await p.$$eval('[data-falign="2"] option', (o) => o.map((x) => x.textContent));
    check('the picker offers Sync points, Event matching and Time channel', ['Sync points', 'Event matching', 'Time channel'].every((m) => methods.includes(m)), methods);

    // Sync points: a point is cursor A (file 1) and cursor B (this file), and the map shifts file 2 by their difference
    const cursors = (a, b) => p.evaluate(([a, b]) => window.__tlmPlay.cursors(a, b), [a, b]);
    await p.selectOption('[data-falign="2"]', 'sync');
    check('Sync points lists no point until one is added', (await until(() => document.querySelector('[data-addpair]'))) && !(await p.$('[data-pairs] .pair')));
    await cursors(5, 2);
    await until(() => !document.querySelector('[data-addpair]').disabled);
    await p.click('[data-addpair]');
    check('a point asks the core for the sync method with the pair', await until(() => window.__tlmFake.aligns.at(-1)?.method.method === 'sync' && window.__tlmFake.aligns.at(-1).method.pairs.length === 1), await last());
    const pair = (await last()).method.pairs[0];
    check("the pair is this file's moment then file 1's (3 s apart)", BigInt(pair[1]) - BigInt(pair[0]) === 3n * S, pair);
    check('the point is listed', await until(() => document.querySelectorAll('[data-pairs] .pair').length === 1));
    check('file 2 is shifted by the difference (+3 s)', await until(() => /\+3/.test(document.querySelector('[data-offset]')?.textContent ?? '')), await offset());
    check('the result is a preview to keep, with its fit', (await visible('[data-preview]')) && (await visible('[data-fit]')));
    await cursors(25, 22);
    await p.click('[data-addpair]');
    check('a second point asks with both pairs', await until(() => window.__tlmFake.aligns.at(-1)?.method.pairs.length === 2), await last());
    const maps = await calls('groupMaps');
    check('and the map has two knots (offset and drift)', maps.at(-1).knots.length === 2, maps.at(-1));
    check('the drift shows', await until(() => /ppm/.test(document.querySelector('[data-offset]')?.textContent ?? '')), await offset());
    await p.click('[data-pairs] .pair:first-child .x');
    check('removing a point asks again with the one left', await until(() => window.__tlmFake.aligns.at(-1)?.method.pairs.length === 1), await last());
    await p.click('[data-keep]');
    check('Keep leaves the map in force', !(await visible('[data-preview]')) && /\+/.test(await offset()), await offset());

    // Event matching: the core matches events of both files; the note says how many
    await fake(() => (window.__tlmFake.alignResults.events = { knots: [['0', '-1200000000']], residuals: [['1000000000', 100000], ['4000000000', -100000]], quality: 0.9, note: 'Matched 2 events: −1.20 s', channel: null }));
    await p.selectOption('[data-falign="2"]', 'events');
    check('Event matching asks the core for the events method', await until(() => window.__tlmFake.aligns.at(-1)?.method.method === 'events'), await last());
    check('with no event name picked (automatic)', (await last()).method.name === null, await last());
    check('the picker is labelled for the event name', /Event name/.test(await text('.align')));
    check('its note says what matched', await until(() => /Matched 2 events: −1\.20 s/.test(document.querySelector('.align .anote')?.textContent ?? '')), await text('.align .anote'));
    check('its map is in force (−1.20 s)', await until(() => /−1\.2/.test(document.querySelector('[data-offset]')?.textContent ?? '')), await offset());
    check('it shows a fit and the residuals', /90%/.test(await text('[data-quality]')) && (await p.$$('.fit circle')).length === 2);
    await p.click('[data-undo]');
    check('Undo takes the map back', await until(() => !document.querySelector('[data-preview]') && !/−1\.2/.test(document.querySelector('[data-offset]')?.textContent ?? '')), await offset());
    // the names are the events both files have (they were the channels both have)
    const picks = () => p.$$eval('[data-fchan="2"] option', (o) => o.map((x) => x.textContent));
    check('with no event in both files there is only Automatic, and no channel is offered', await until(() => [...document.querySelectorAll('[data-fchan="2"] option')].map((o) => o.textContent).join() === 'Automatic'), await picks());
    await fake(([A, B]) => {
      const ev = (id, name, s) => ({ id, name, start: String(1767225600000000000n + BigInt(s) * 1000000000n), duration: '0', category: '', source: 'user', channels: [] });
      window.__tlmFake.events[A] = [ev('a1', 'Takeoff', 4), ev('a2', 'Armed', 2), ev('a3', 'Armed', 9), ev('a4', 'Bump', 6)];
      window.__tlmFake.events[B] = [ev('b1', 'Armed', 1), ev('b2', 'Takeoff', 3), ev('b3', 'GPS fix', 2)];
      return window.__tlmApp.loadEvents();
    }, [A, B]);
    check('the picker lists the events both files have, each once', await until(() => [...document.querySelectorAll('[data-fchan="2"] option')].map((o) => o.textContent).join() === 'Automatic,Armed,Takeoff'), await picks());
    await p.selectOption('[data-fchan="2"]', 'Armed');
    check('one picked goes to the core by name', await until(() => window.__tlmFake.aligns.at(-1)?.method.name === 'Armed' && window.__tlmFake.aligns.at(-1).method.method === 'events'), await last());
    await fake((B) => ((window.__tlmFake.events[B] = []), window.__tlmApp.loadEvents()), B);
    check('one that a file no longer has stays picked, and says so', await until(() => { const s = document.querySelector('[data-fchan="2"]'); return s.value === 'Armed' && s.selectedOptions[0].textContent === 'Armed (not in both files)'; }), await picks());
    // the event's name is no channel: the next method starts at Automatic
    await p.selectOption('[data-falign="2"]', 'xcorr');
    check('another method is not given the event\'s name as its channel', await until(() => window.__tlmFake.aligns.at(-1)?.method.method === 'xcorr') && (await last()).method.channel === null, await last());
    await p.selectOption('[data-falign="2"]', 'events');
    await fake(() => Reflect.deleteProperty(window.__tlmFake.alignResults, 'events'));
    await p.selectOption('[data-falign="2"]', 'xcorr');
    check('Cross-correlation still lists the channels both files have', await until(() => [...document.querySelectorAll('[data-fchan="2"] option')].map((o) => o.textContent).join() === 'Automatic,accel_x'), await picks());
    await p.selectOption('[data-falign="2"]', 'events');
    check("events that can't be matched say so", await until(() => /No clear match/.test(document.querySelector('.align .anote')?.textContent ?? '')), await text('.align .anote'));

    // Time channel: the core reads the time source both files record
    await fake(() => (window.__tlmFake.alignResults.timesource = { knots: [['0', '-200000000000']], residuals: [], quality: 1, note: 'gps_tow: −3.33 min', channel: 'gps_tow' }));
    await p.selectOption('[data-falign="2"]', 'timesrc');
    check('Time channel asks the core for the time source', await until(() => window.__tlmFake.aligns.at(-1)?.method.method === 'timesource'), await last());
    check('with the channel left to the core (Automatic)', (await last()).method.channel === null, await last());
    check('the picker is the Channel, with Automatic first', /Automatic/.test(await p.$eval('[data-fchan="2"]', (s) => s.options[0].textContent)));
    check('the note names the channel it matched', await until(() => /gps_tow: −3\.33 min/.test(document.querySelector('.align .anote')?.textContent ?? '')), await text('.align .anote'));
    check('the map it returns is in force', await until(() => /−00:03:20/.test(document.querySelector('[data-offset]')?.textContent ?? '')), await offset());
    await p.click('[data-keep]');
    check('Keep applies it', !(await visible('[data-preview]')));
    // each file's own time channel, named otherwise in each (owner, Dec 3): file 1's picked, then this file's
    check('"In this file" opens once file 1\'s channel is known (Automatic found gps_tow)', !(await p.$eval('[data-ftarget="2"]', (s) => s.disabled)));
    const own = await p.$eval('[data-fchan="2"]', (s) => s.options[1].value);
    await p.selectOption('[data-fchan="2"]', own);
    check('file 1\'s channel goes to the core', await until((n) => window.__tlmFake.aligns.at(-1)?.method.channel === n && window.__tlmFake.aligns.at(-1)?.method.in_target == null, own), await last());
    // the real core fails on the same name when this file names it otherwise: file 1's pick stays, and so does the
    // second picker (owner, Dec 4)
    await fake(() => (window.__tlmFake.alignResults.timesource = new Error('Both files need a channel named accel_y')));
    const other = await p.$eval('[data-fchan="2"]', (s) => s.options[2].value);
    await p.selectOption('[data-fchan="2"]', other);
    check('a failed match keeps file 1\'s channel and opens "In this file"', await until((n) => document.querySelector('[data-fchan="2"]').value === n && !document.querySelector('[data-ftarget="2"]').disabled, other), await p.$eval('[data-fchan="2"]', (s) => s.value));
    await fake(() => (window.__tlmFake.alignResults.timesource = { knots: [['0', '-200000000000']], residuals: [], quality: 1, note: 'accel_y and lat: −3.33 min', channel: 'accel_y' }));
    await p.selectOption('[data-ftarget="2"]', 'lat');
    check('...and this file\'s, named otherwise, with file 1\'s', await until(() => !!window.__tlmFake.aligns.at(-1)?.method.channel && window.__tlmFake.aligns.at(-1)?.method.in_target === 'lat'), await last());
  },
  { files, launch: null },
);
