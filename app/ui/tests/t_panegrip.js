// A pane's grip (owner, Dec 1): a ⋮⋮ grip beside the pane's number shows on hover and drags the pane as the number does;
// a drag from the empty part of the header does the same, but not from a chip or a button; a locked view has no grip.
import { run } from './lib.js';

run('panegrip', async ({ p, check, wait, until }) => {
  const layout = () => p.evaluate(() => [...document.querySelectorAll('#stack .prow')].map((r) => [...r.querySelectorAll('section.pane')].map((s) => s.dataset.pane).join('/')).join(' | '));
  const size = (i) => p.evaluate((i) => { const r = document.querySelector(`#stack [data-pane="${i}"]`).getBoundingClientRect(); return { w: r.width, h: r.height }; }, i);
  const settled = async () => { let last = ''; for (let k = 0; k < 40; k++) { const now = JSON.stringify([await layout(), await size(0), await size(1)]); if (now === last) return true; last = now; await wait(100); } return false; };
  const grip = (i) => `#stack [data-pane="${i}"] [data-pgrip]`;
  // the empty part of a header, where its spacer is (the spacer has no height of its own), relative to the header
  const empty = (i) => p.evaluate((i) => { const h = document.querySelector(`#stack [data-pane="${i}"] .phead`).getBoundingClientRect(); const sp = document.querySelector(`#stack [data-pane="${i}"] .phead .spacer`).getBoundingClientRect(); return { x: sp.left - h.left + sp.width / 2, y: h.height / 2, ax: sp.left + sp.width / 2, ay: h.top + h.height / 2 }; }, i);
  check('three rows at first', (await until(() => document.querySelectorAll('#stack .prow').length === 3)) && (await settled()), await layout());

  const vis = (i) => p.$eval(grip(i), (g) => getComputedStyle(g).visibility);
  await p.mouse.move(5, 890);
  check('the grip hides until the header is hovered (calm UI)', (await vis(0)) === 'hidden');
  const e0 = await empty(0);
  await p.mouse.move(e0.ax, e0.ay);
  check('and shows on hover, beside the number', (await vis(0)) === 'visible' && (await p.$eval(grip(0), (g) => g.nextElementSibling?.classList.contains('pnum'))));
  check('its tooltip names the drag and the copy key', /^Drag to move this pane; hold .+ to copy it$/.test(await p.$eval(grip(0), (g) => g.dataset.tip)), await p.$eval(grip(0), (g) => g.dataset.tip));

  // the grip drags the pane: onto pane 0's right edge puts pane 2 beside it
  let s = await size(0);
  await p.dragAndDrop(grip(2), '#stack [data-pane="0"]', { force: true, targetPosition: { x: s.w * 0.92, y: s.h * 0.5 } });
  check('dragging the grip moves the pane', (await layout()) === '0/1 | 2', await layout());

  // the empty part of the header: from a clean three
  await p.evaluate(() => (localStorage.clear(), localStorage.setItem('tlmbench.settings', JSON.stringify({ fileOpenNew: 'starter' }))));
  await p.reload();
  await until(() => document.querySelectorAll('#stack .prow').length === 3);
  await settled();
  s = await size(0);
  const e2 = await empty(2);
  await p.dragAndDrop(`#stack [data-pane="2"] .phead`, '#stack [data-pane="0"]', { force: true, sourcePosition: { x: e2.x, y: e2.y }, targetPosition: { x: s.w * 0.92, y: s.h * 0.5 } });
  check('a drag from the empty part of the header moves the pane', (await layout()) === '0/1 | 2', await layout());

  // not from a button: the header isn't made draggable by a press there
  await p.hover('#stack [data-pane="1"] .phead');
  const b = await p.locator('#stack [data-pane="1"] [data-pmenu]').boundingBox();
  await p.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await p.mouse.down();
  check('a press on a button leaves the header undraggable', !(await p.$eval('#stack [data-pane="1"] .phead', (h) => h.getAttribute('draggable'))));
  await p.mouse.up();
  await p.keyboard.press('Escape');
  const e1 = await empty(1);
  await p.mouse.move(e1.ax, e1.ay);
  await p.mouse.down();
  check('a press on its empty part makes it draggable', (await p.$eval('#stack [data-pane="1"] .phead', (h) => h.getAttribute('draggable'))) === 'true');
  await p.mouse.up();
  check('and the release puts it back', await until(() => !document.querySelector('#stack [data-pane="1"] .phead').getAttribute('draggable')));
  const before = await layout();
  // a chip drag is still a channel drag, not a pane drag
  const ch = await p.$eval('#stack [data-pane="1"] .chip', (c) => c.dataset.ch);
  s = await size(1);
  await p.dragAndDrop(`#stack [data-pane="1"] .chip[data-ch="${ch}"]`, '#stack [data-pane="1"]', { force: true, targetPosition: { x: s.w * 0.5, y: s.h * 0.6 } });
  check('a drag from a chip still drags the channel, not the pane', (await layout()) === before, [before, await layout()]);

  // locked view: no grip, and the header doesn't drag
  await p.mouse.click(5, 890);
  await p.keyboard.press('l');
  await until(() => !document.querySelector('#stack [data-pgrip]'));
  check('a locked view has no grip', !(await p.$('#stack [data-pgrip]')));
  await p.mouse.move(e1.ax, e1.ay);
  await p.mouse.down();
  check('and its header never becomes draggable', !(await p.$eval('#stack [data-pane="1"] .phead', (h) => h.getAttribute('draggable'))));
  await p.mouse.up();
});
