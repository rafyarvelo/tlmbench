// A layout tab's right-click menu (owner, Windows test plan 4.6): Pin to the top bar (Unpin when pinned), Rename… and
// Save layout, as the Layouts list offers them; a file tab has no Pin.
import { run } from './lib.js';

run('layouttab', async ({ p, check, until, settingsLS }) => {
  const front = () => p.$eval('#wsTabs .wstab[aria-selected=true]', (t) => t.dataset.tab);
  const rclick = async () => p.click(`#wsTabs .wstab[data-tab="${await front()}"]`, { button: 'right' });
  const item = (k) => `.tabmenu [data-ws="${k}"]`;
  await until(() => document.querySelectorAll('#wsTabs .wstab').length === 1);

  await rclick();
  check('a file tab has no Pin', !!(await p.$(item('saveas'))) && !(await p.$(item('pin'))));
  await p.click(item('saveas'));
  await p.fill('#wsName', 'Review');
  await p.press('#wsName', 'Enter');
  check('Save as… makes it a layout tab', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Review'));

  // Pin
  await rclick();
  check('its right-click menu has Pin to the top bar, Rename… and Save layout', (await p.textContent(item('pin'))) === 'Pin to the top bar' && !!(await p.$(item('rename'))) && !!(await p.$(item('save'))));
  await p.click(item('pin'));
  check('Pin puts it on the top bar', await until(() => !!document.querySelector('.tb[data-pin="Review"]')));
  check('and saves it in the settings', JSON.stringify((await settingsLS()).pins) === JSON.stringify([{ kind: 'layout', name: 'Review' }]), (await settingsLS()).pins);
  await rclick();
  check('then the menu says Unpin from the top bar', (await p.textContent(item('pin'))) === 'Unpin from the top bar');
  await p.click(item('pin'));
  check('Unpin takes it off', await until(() => !document.querySelector('.tb[data-pin]')));

  // Save: a change marks it, Save layout from the right-click menu saves it
  await p.hover('#stack [data-pane="0"] .phead');
  await p.click('#stack [data-pane="0"] [data-pmenu]');
  await p.locator('.panemenu .mi', { hasText: /^Duplicate$/ }).click();
  check('a change marks it unsaved', await until(() => !!document.querySelector('#wsTabs [aria-selected=true] [data-dirty]')));
  await rclick();
  await p.click(item('save'));
  check('Save layout saves it', (await until(() => !document.querySelector('#wsTabs [aria-selected=true] [data-dirty]'))) && (await settingsLS()).workspaces[0].panes.length === 4, (await settingsLS()).workspaces?.[0]?.panes?.length);

  // Rename…
  await rclick();
  await p.click(item('pin'));
  await rclick();
  await p.click(item('rename'));
  await p.fill('#wsName', 'Flight review');
  await p.press('#wsName', 'Enter');
  check('Rename… renames the layout and its tab', (await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Flight review')) && (await settingsLS()).workspaces[0].name === 'Flight review');
  check('and its pin follows the new name', await until(() => !!document.querySelector('.tb[data-pin="Flight review"]')), (await settingsLS()).pins);
});
