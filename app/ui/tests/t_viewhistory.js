// The views gone through, from the keyboard: Alt+← goes back and Alt+→ forward again, a new view after going back drops
// the way forward, and a locked view stays where it is both ways. And Close panes below leaves the pane and those above,
// with Undo bringing the rest back.
import { run } from './lib.js';

run('viewhistory', async ({ p, check, until, wait, paneCount }) => {
  const app = (f, ...a) => p.evaluate(([f, a]) => window.__tlmApp[f](...a), [f, a]);
  const at = async () => { const v = await app('view'); return `${v.t0}..${v.t1}`; };
  const whole = await at();
  const zoom = async (key) => { await p.keyboard.press(key); await wait(500); return at(); };
  await p.mouse.move(700, 300);
  const one = await zoom('+');
  const two = await zoom('+');
  check('two zooms in', one !== whole && two !== one, [whole, one, two]);
  const there = async (v) => { for (let i = 0; i < 30 && (await at()) !== v; i++) await wait(50); return (await at()) === v; };
  await p.keyboard.press('Alt+ArrowLeft');
  check('Alt+← goes back a view', await there(one), [await at(), one]);
  await p.keyboard.press('Alt+ArrowLeft');
  check('...and another', await there(whole), [await at(), whole]);
  await p.keyboard.press('Alt+ArrowRight');
  check('Alt+→ goes forward again', await there(one), [await at(), one]);
  await p.keyboard.press('Alt+ArrowRight');
  check('...as far as there were views', await there(two), [await at(), two]);
  await p.keyboard.press('Alt+ArrowRight');
  await wait(200);
  check('nothing is past the newest', (await at()) === two, await at());

  // locked: neither way moves the view
  await p.keyboard.press('Alt+ArrowLeft');
  await there(one);
  await p.keyboard.press('l');
  await until(() => document.querySelector('#b-lock')?.getAttribute('aria-pressed') === 'true');
  await p.keyboard.press('Alt+ArrowRight');
  await p.keyboard.press('Alt+ArrowLeft');
  await wait(300);
  check('a locked view stays where it is', (await at()) === one, [await at(), one]);
  await p.keyboard.press('l');
  await until(() => document.querySelector('#b-lock')?.getAttribute('aria-pressed') === 'false');
  await p.keyboard.press('Alt+ArrowRight');
  check('unlocked, the way forward is still there', await there(two), [await at(), two]);

  // a zoom of its own after going back: the old way forward is gone
  await p.keyboard.press('Alt+ArrowLeft');
  await there(one);
  const other = await zoom('+');
  await p.keyboard.press('Alt+ArrowRight');
  await wait(300);
  check('a new view after going back ends the way forward', (await at()) === other, [await at(), other]);

  // Close panes below
  check('three panes', (await paneCount()) === 3);
  const before = await app('panes');
  const menu = async (i) => {
    await p.hover(`#stack [data-pane="${i}"] .phead`);
    await p.click(`#stack [data-pane="${i}"] [data-pmenu]`);
  };
  await menu(2);
  check('the last pane has none below to close', await p.locator('.panemenu .mi', { hasText: 'Close panes below' }).isDisabled());
  await p.keyboard.press('Escape');
  await menu(0);
  await p.locator('.panemenu .mi', { hasText: 'Close panes below' }).click();
  check('Close panes below leaves the first', await until(() => document.querySelectorAll('#stack section.pane').length === 1) && JSON.stringify(await app('panes')) === JSON.stringify(before.slice(0, 1)), await app('panes'));
  await p.keyboard.press('ControlOrMeta+z');
  check('Undo brings the others back as they were', await until(() => document.querySelectorAll('#stack section.pane').length === 3) && JSON.stringify(await app('panes')) === JSON.stringify(before), await app('panes'));
});
