// Typing in a field keeps the letters: with the pointer over a chart, an "a" or "b" typed in a text field (a layout's
// name, the filter) placed cursor A or B and switched to Box zoom (owner, Dec 3).
import { run } from './lib.js';

run('typekeys', async ({ p, check, plotAt, wait }) => {
  const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
  await p.keyboard.press('p');
  const at = await plotAt(0, 0.5);
  await p.mouse.move(at.x, at.y);
  await p.focus('#explorer .exfilter input');
  await p.keyboard.type('ab');
  await wait(200);
  const c = await app('cursors');
  check('the letters go into the field', (await p.inputValue('#explorer .exfilter input')) === 'ab');
  check('no cursor is placed', !c.A && !c.B, c);
  check('the mouse mode stays Pan', (await app('mode')) === 'pan', await app('mode'));
  const view = await p.evaluate(() => JSON.stringify(window.__tlmApp.view?.() ?? null));
  for (const k of ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Alt+ArrowLeft', 'Alt+ArrowRight']) await p.keyboard.press(k);
  await wait(200);
  check('arrow keys (and ⌥ arrows) in a field leave the view alone', (await p.evaluate(() => JSON.stringify(window.__tlmApp.view?.() ?? null))) === view, await p.evaluate(() => window.__tlmApp.view?.()));
  await p.fill('#explorer .exfilter input', '');
  await p.mouse.move(at.x, at.y);
  await p.click('#stack [data-pane="0"] .plot', { position: { x: 5, y: 5 } }).catch(() => {});
  await p.mouse.move(at.x, at.y);
  await p.evaluate(() => document.activeElement?.blur());
  await p.keyboard.press('a');
  check('over a chart, outside a field, A still places cursor A', !!(await app('cursors')).A);
});
