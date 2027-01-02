// Notes on events: a longer comment typed in an event's fields, kept with it by the core; an icon on the rows that have one opens it
// under the row, with its line breaks; the filter finds its words; a marker's tooltip and a table's tag show its start; events
// that can't be edited here (shared ones) show theirs too, and rules' events offer none.
import { run } from './lib.js';

const FILE = '/data/flight.tlm';
const LONG = `Pump 2 cut out.\n${'x'.repeat(300)}`;

run(
  'eventnotes',
  async ({ p, check, text, until, fake, wait }) => {
    const app = (f, a) => p.evaluate(([f, a]) => window.__tlmApp[f](a), [f, a]);
    const saves = () => fake(() => window.__tlmFake.eventSaves);
    const row = (name) => `#eventsPanel .evitem:has(.evname:text-is("${name}"))`;
    const field = '#eventsPanel [data-evf="note"]';
    await p.evaluate(() => { const v = window.__tlmApp.view(); window.__tlmApp.setCursor('A', String((BigInt(v.t0) + BigInt(v.t1)) / 2n)); });
    await p.click('[data-rail="events"]');
    check('the folder’s event and yours are listed', await until(() => document.querySelectorAll('#eventsPanel .ev[data-ev]').length === 2));

    // ---------- writing one ----------
    check('an event without a note has no icon', !(await p.$(`${row('Liftoff')} [data-evnote]`)) && !(await p.$('#eventsPanel [data-evnotetext]')));
    await p.hover(row('Liftoff'));
    await p.click(`${row('Liftoff')} [data-evedit]`);
    check('its fields have a Note, empty', (await until((f) => !!document.querySelector(f), field)) && (await p.inputValue(field)) === '' && (await p.getAttribute(field, 'maxlength')) === '10000');
    await p.click(field);
    await p.keyboard.type('  Wind from the west.');
    await p.keyboard.press('Enter');
    check('Enter is a new line, and nothing is saved while you type', (await p.inputValue(field)) === '  Wind from the west.\n' && !(await saves()).length, await p.inputValue(field));
    check('a second after the last key it is saved, without the blank ends', await until(() => window.__tlmFake.eventSaves.length === 1 && window.__tlmFake.eventSaves[0].note === 'Wind from the west.'), await saves());
    await wait(100);
    check('and the field stays as typed', (await p.inputValue(field)) === '  Wind from the west.\n' && (await p.evaluate(() => document.activeElement?.dataset.evf)) === 'note', await p.inputValue(field));
    await p.keyboard.type('Check the vane. ');
    await p.keyboard.press('ControlOrMeta+Enter');
    check('⌘ or Ctrl + Enter saves it at once and closes the fields', await until(() => window.__tlmFake.eventSaves.length === 2 && !document.querySelector('#eventsPanel .evform')), await saves());
    check('the rest of the event as it was', (await saves())[1].note === 'Wind from the west.\nCheck the vane.' && (await saves())[1].name === 'Liftoff' && (await saves())[1].category === 'mode', await saves());
    await wait(1200);
    check('and not once more later', (await saves()).length === 2, await saves());

    // ---------- reading it ----------
    const icon = `${row('Liftoff')} [data-evnote]`;
    check('the row has the icon, closed', (await until((s) => !!document.querySelector('#eventsPanel [data-evnote="a"]'))) && (await p.getAttribute(icon, 'aria-expanded')) === 'false' && (await p.getAttribute(icon, 'aria-label')) === 'Note on Liftoff');
    await p.click(icon);
    const shown = '#eventsPanel [data-evnotetext="a"]';
    check('a click opens the note under the row, line breaks and all', (await until((s) => document.querySelector(s)?.textContent === 'Wind from the west.\nCheck the vane.', shown)) && (await p.$eval(shown, (e) => getComputedStyle(e).whiteSpace)).startsWith('pre-wrap') && (await p.getAttribute(icon, 'aria-expanded')) === 'true', await text(shown));
    check('and doesn’t move the view', (await app('view')).back === 0, await app('view'));
    await p.click(`${row('Liftoff')} [data-evedit]`);
    check('while you edit, the field stands for it', (await until((f) => !!document.querySelector(f), field)) && !(await p.$(shown)) && (await p.inputValue(field)) === 'Wind from the west.\nCheck the vane.');
    await p.click('#eventsPanel [data-evdone]');
    await p.click(icon);
    check('a second click closes it', await until((s) => !document.querySelector(s), shown));

    // ---------- the folder's ----------
    check('a shared event’s note opens too, with nothing to edit', !(await p.$(`${row('Turn')} [data-evedit]`)));
    await p.click(`${row('Turn')} [data-evnote]`);
    check('as text, whatever is in it', await until(() => document.querySelector('#eventsPanel [data-evnotetext="s"]')?.textContent === '<b>Gusts</b>'), await text('#eventsPanel'));
    await p.click(row('Turn'), { button: 'right' });
    check('its menu has no note to edit', !(await p.$('.evmenu [data-em="note"]')) && !!(await p.$('.evmenu [data-em="show"]')));
    await p.keyboard.press('Escape');

    // ---------- finding it ----------
    await p.fill('#evQ', 'VANE');
    check('the filter finds a word of a note', await until(() => [...document.querySelectorAll('#eventsPanel .evname')].map((e) => e.textContent).join() === 'Liftoff'), await text('#eventsPanel'));
    await p.fill('#evQ', '');

    // ---------- the marker's tooltip ----------
    const over = async () => {
      const at = await p.evaluate(() => { const v = window.__tlmApp.view(); const e = window.__tlmFake.events['/data/flight.tlm'].find((x) => x.id === 'a'); const el = document.querySelector('#stack [data-pane="1"] .plot'); const r = el.getBoundingClientRect(); const [l, w] = [window.__tlmApp.gutter().px, parseFloat(el.style.getPropertyValue('--pr'))]; return { x: r.left + l + ((r.width - l - w) * Number(BigInt(e.start) - BigInt(v.t0))) / Number(BigInt(v.t1) - BigInt(v.t0)), y: r.top + r.height / 2 }; });
      await p.mouse.move(at.x + 40, at.y);
      await p.mouse.move(at.x, at.y);
    };
    await over();
    check('pointing at its marker shows the note', await until(() => document.querySelector('#evTip .evtipnote')?.textContent === 'Wind from the west.\nCheck the vane.'), await text('#evTip'));
    await p.mouse.move(5, 5);

    // ---------- changing it, from the menu ----------
    await p.click(row('Liftoff'), { button: 'right' });
    check('the menu of one with a note says Edit note…', /Edit note…/.test(await text('.evmenu')), await text('.evmenu'));
    await p.click('.evmenu [data-em="note"]');
    check('and goes straight to it', await until(() => document.activeElement?.dataset.evf === 'note'));
    await p.click('#eventsPanel [data-evf="name"]');
    await p.click(row('Liftoff'), { button: 'right' });
    await p.click('.evmenu [data-em="note"]');
    check('with the fields open already, too', await until(() => document.activeElement?.dataset.evf === 'note'), await p.evaluate(() => document.activeElement?.outerHTML.slice(0, 200)));
    await p.fill(field, LONG);
    await p.click('#eventsPanel [data-evdone]');
    check('Done saves what is in the field', await until((n) => window.__tlmFake.eventSaves.at(-1).note === n, LONG));
    await over();
    check('a long note is cut in the tooltip', await until(() => { const t = document.querySelector('#evTip .evtipnote')?.textContent ?? ''; return t.startsWith('Pump 2 cut out.\nxxx') && t.endsWith('…') && t.length === 240; }), await text('#evTip'));
    await p.mouse.move(5, 5);
    await p.hover('#stack [data-pane="0"] .phead');
    await p.click('#stack [data-pane="0"] [data-vmenu]');
    await p.click('.viewmenu [data-vm="table"]');
    // from the event on: the tagged row is the first in sight
    await p.evaluate(() => { const e = window.__tlmFake.events['/data/flight.tlm'].find((x) => x.id === 'a'); window.__tlmApp.setView(e.start, String(BigInt(e.start) + 500000000n)); });
    check('and on one line in a table’s tag', await until(() => { const t = [...document.querySelectorAll('[data-evtag]')].map((e) => e.dataset.tip ?? '').find((x) => x.startsWith('Liftoff')) ?? ''; return /^Liftoff · Mode[^·]* · Pump 2 cut out\. xxx+…$/.test(t); }), await p.$$eval('[data-evtag]', (e) => e.map((x) => x.dataset.tip)));

    // ---------- taking it away ----------
    await p.click(row('Liftoff'), { button: 'right' });
    await p.click('.evmenu [data-em="note"]');
    await p.fill(field, '   ');
    await p.click('#eventsPanel [data-evdone]');
    check('an emptied note is none: the icon goes', (await until(() => !document.querySelector('#eventsPanel [data-evnote="a"]'))) && (await saves()).at(-1).note == null, (await saves()).at(-1));
    await p.click(row('Liftoff'), { button: 'right' });
    check('and the menu offers to add one', /Add a note…/.test(await text('.evmenu')), await text('.evmenu'));
    await p.keyboard.press('Escape');

    // ---------- a save that fails ----------
    await p.click(row('Liftoff'), { button: 'right' });
    await p.click('.evmenu [data-em="note"]');
    await fake(() => (window.__tlmFake.eventSaveFails = 'the disk is full'));
    await p.fill(field, 'kept?');
    await p.press(field, 'Tab');
    check('a save that fails says why, and the text stays in the field', (await until(() => /the disk is full/.test(document.querySelector('#evMsg')?.textContent ?? ''))) && (await p.inputValue(field)) === 'kept?', [await text('#evMsg'), await p.inputValue(field)]);
    await wait(50);
  },
  {
    files: { [FILE]: {} },
    launch: FILE,
    setup: (fake) => {
      // the launch file starts at the fake core's first time and lasts 200 s
      const at = (sec) => String(1767225600000000000n + BigInt(sec) * 1_000_000_000n);
      fake.events['/data/flight.tlm'] = [
        { id: 'a', name: 'Liftoff', start: at(60), duration: '0', category: 'mode', source: 'user', channels: [] },
        { id: 's', name: 'Turn', start: at(120), duration: '5000000000', category: 'alarm', source: 'shared', by: 'Ana', channels: [], note: '<b>Gusts</b>' },
      ];
    },
  },
);
