// A pane's ⋯ menu › Clear all channels (Windows test plan note 8): every channel out of that pane, the pane kept (and
// the others untouched), a note with Undo, one ⌘Z step and ⇧⌘Z again; greyed on an empty pane; out of reach while locked.
import { run } from './lib.js';

run('paneclear', async ({ p, check, until, text }) => {
  const panes = () => p.evaluate(() => JSON.stringify(window.__tlmApp.panes()));
  const menu = async (i) => {
    await p.hover(`#stack [data-pane="${i}"] .phead`);
    await p.click(`#stack [data-pane="${i}"] [data-pmenu]`);
    await p.waitForSelector('.panemenu');
  };
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1] }, { channels: [2, 3] }]));
  await until(() => document.querySelectorAll('#stack section.pane').length === 2);

  await menu(1);
  check("a pane's ⋯ menu has Clear all channels", !!(await p.$('.panemenu [data-pm="clear"]:not(:disabled)')));
  await p.click('.panemenu [data-pm="clear"]');
  check('it empties that pane and keeps it', await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[0,1],[]]'), await panes());
  check('a note says so, with Undo', /Removed every channel from pane 2/.test(await text('#wsNote')) && /Undo/.test(await text('#wsNote')), await text('#wsNote'));
  await p.click('#wsNote button.tbtn');
  check("the note's Undo puts them back", await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[0,1],[2,3]]'), await panes());
  await p.keyboard.press('ControlOrMeta+Shift+z');
  check('⇧⌘Z clears it again', await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[0,1],[]]'), await panes());
  await p.click('#stack');
  await p.keyboard.press('ControlOrMeta+z');
  check('⌘Z puts them back', await until(() => JSON.stringify(window.__tlmApp.panes()) === '[[0,1],[2,3]]'), await panes());

  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1] }, { channels: [] }]));
  await until(() => document.querySelectorAll('#stack section.pane').length === 2);
  await menu(1);
  check('greyed on an empty pane', !!(await p.$('.panemenu [data-pm="clear"]:disabled')));
  await p.keyboard.press('Escape');

  await p.click('#b-lock');
  await p.hover('#stack [data-pane="0"] .phead');
  check('locked: the ⋯ menu is off, so nothing can be cleared', !!(await p.$('#stack [data-pane="0"] [data-pmenu]:disabled')) && (await panes()) === '[[0,1],[]]', await panes());
  await p.click('#stack [data-pane="0"] .phead', { button: 'right' });
  check('…and right-click offers no Clear all channels', !(await p.$('.panemenu [data-pm="clear"]:not(:disabled)')));
});
