// Draggable widths in a row (owner, Dec 3): a grip between two panes of a row shares the width between them (~200 px
// each at least), kept with the layout and after a reload; a double-click makes the widths equal again; Tab and ← →
// move it by keyboard (audit, Dec 11).
import { run } from './lib.js';

run('widths', async ({ p, check, until, settingsLS }) => {
  const widths = () => p.$$eval('#stack .prow:first-of-type > .pcol', (c) => c.map((x) => Math.round(x.getBoundingClientRect().width)));
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [1], beside: true }, { channels: [2], beside: true }]));
  await until(() => document.querySelectorAll('#stack .prow:first-of-type > .pcol').length === 3);
  const w0 = await widths();
  check('three panes side by side start equal', Math.max(...w0) - Math.min(...w0) <= 2, w0);
  check('a grip between each two', (await p.$$('#stack .prow:first-of-type > .wgrip')).length === 2);
  const g = await p.locator('#stack .prow:first-of-type > .wgrip').first().boundingBox();
  await p.mouse.move(g.x + g.width / 2, g.y + 40);
  await p.mouse.down();
  await p.mouse.move(g.x + g.width / 2 + 120, g.y + 40, { steps: 6 });
  await p.mouse.up();
  const w1 = await widths();
  check('dragging it right widens the left pane and narrows the right one, the third keeps its width', w1[0] - w0[0] > 100 && w0[1] - w1[1] > 100 && Math.abs(w1[2] - w0[2]) <= 3, [w0, w1]);
  const kept = () => {
    const s = { ...JSON.parse(localStorage.getItem('tlmbench.settings') || '{}'), ...JSON.parse(localStorage.getItem('tlmbench.settings.window.main') || '{}') };
    return Object.values(s.layouts ?? {}).some((l) => l.some((q) => q.grow > 1));
  };
  check('kept with the layout', await until(kept), (await settingsLS()).layouts);
  // not under ~200 px
  const g2 = await p.locator('#stack .prow:first-of-type > .wgrip').first().boundingBox();
  await p.mouse.move(g2.x + 3, g2.y + 40);
  await p.mouse.down();
  await p.mouse.move(g2.x + 2000, g2.y + 40, { steps: 6 });
  await p.mouse.up();
  check('a pane keeps ~200 px at least', (await widths())[1] >= 195, await widths());
  await p.reload();
  await until(() => document.querySelectorAll('#stack .prow:first-of-type > .pcol').length === 3, null, 8000);
  check('the widths come back after a reload', (await widths())[0] > w0[0] + 100, await widths());
  await p.dblclick('#stack .prow:first-of-type > .wgrip');
  const w3 = await widths();
  check('a double-click makes them equal again', Math.max(...w3) - Math.min(...w3) <= 2, w3);

  // by keyboard, as the height grips (audit, Dec 11): Tab reaches it, ← → move the share a step
  const grip = '#stack .prow:first-of-type > .wgrip';
  check('the grip takes Tab', await p.$eval(grip, (e) => e.tabIndex === 0));
  // a view inside the recording, so an arrow that also panned would show (owner, rc.8 15.2)
  await p.evaluate(() => { const v = window.__tlmApp.view(); const [a, b] = [BigInt(v.t0), BigInt(v.t1)]; window.__tlmApp.setView(String(a + (b - a) / 4n), String(a + (b - a) / 2n)); });
  const view = await p.evaluate(() => window.__tlmApp.view());
  await p.focus(grip);
  for (let k = 0; k < 5; k++) await p.keyboard.press('ArrowRight');
  const w4 = await widths();
  const after = await p.evaluate(() => window.__tlmApp.view());
  check('→ on the grip leaves the charts where they were (no pan)', after.t0 === view.t0 && after.t1 === view.t1, [view, after]);
  check('→ widens the left pane a step at a time, the third keeps its width', w4[0] - w3[0] >= 40 && w4[0] - w3[0] <= 60 && w3[1] - w4[1] >= 40 && Math.abs(w4[2] - w3[2]) <= 3, [w3, w4]);
  check('and says where it is', +(await p.$eval(grip, (e) => e.getAttribute('aria-valuenow'))) > 50, await p.$eval(grip, (e) => e.getAttribute('aria-valuenow')));
  for (let k = 0; k < 5; k++) await p.keyboard.press('ArrowLeft');
  const w5 = await widths();
  check('← gives it back', Math.abs(w5[0] - w3[0]) <= 3, [w3, w5]);
}, { viewport: { width: 1400, height: 900 } });
