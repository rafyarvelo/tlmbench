// A menu drawn inside a pane scrolls with the wheel (rc.4 test plan 7.1, owner Nov 29: a gauge's ⋯ menu taller than the
// window didn't scroll; the stack took the wheel to zoom).
import { run } from './lib.js';

run(
  'menuwheel',
  async ({ p, check, until }) => {
    // a gauges pane of one channel: its widget's menu lists every widget type
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [2], mode: 'gauges' }, { channels: [0, 1] }]));
    await until(() => document.querySelectorAll('#stack [data-pane="0"] [data-gw]').length > 0);
    await p.hover('#stack [data-pane="0"] [data-gw]');
    await p.evaluate(() => ((window.__tlmGauges ??= { renderMs: [], deriveMs: [] }).budgetMs = 0));
    await p.click('#stack [data-pane="0"] [data-gw] [data-gwt]');
    const m = await until(() => { const e = document.querySelector('.widgetmenu'); return e && e.scrollHeight > e.clientHeight + 4 && { rows: e.querySelectorAll('.mi').length }; });
    check('(the widget menu is taller than the window)', !!m, m);
    const box = await p.evaluate(() => { const r = document.querySelector('.widgetmenu').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; });
    const view = await p.evaluate(() => window.__tlmApp.view());
    await p.mouse.move(box.x, box.y);
    await p.mouse.wheel(0, 300);
    check('the wheel scrolls the menu', await until(() => document.querySelector('.widgetmenu')?.scrollTop > 0), await p.evaluate(() => document.querySelector('.widgetmenu')?.scrollTop));
    check('...and doesn\'t zoom the chart behind it', JSON.stringify(await p.evaluate(() => window.__tlmApp.view())) === JSON.stringify(view));
    // the readings go on changing behind it (Play, the pointer on a chart): the menu keeps its place
    const at = await p.evaluate(() => document.querySelector('.widgetmenu').scrollTop);
    const node = await p.evaluateHandle(() => document.querySelector('.widgetmenu'));
    for (let k = 1; k <= 8; k++) {
      await p.evaluate((f) => { const v = window.__tlmApp.view(); window.__tlmApp.hoverAt(String(BigInt(v.t0) + ((BigInt(v.t1) - BigInt(v.t0)) * BigInt(f)) / 10n)); }, k);
      await p.waitForTimeout(0);
      await p.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    }
    const after = await p.evaluate((n) => ({ same: n === document.querySelector('.widgetmenu'), top: document.querySelector('.widgetmenu')?.scrollTop }), node);
    check('...and keeps its place while the readings change behind it', after.same && Math.abs(after.top - at) < 2, { at, ...after });
    await p.mouse.wheel(0, 300);
    check('...and scrolls on from there', await until((at) => document.querySelector('.widgetmenu')?.scrollTop > at, at));
    await p.keyboard.press('Escape');

    // a chart right behind the menu (owner, rc.4 macOS 7.1: "the pane steals the scroll and it zooms"): the stack's
    // wheel found the pane by the pointer's position, under the menu
    await p.setViewportSize({ width: 1200, height: 560 });
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1] }, { channels: [2], mode: 'gauges' }]));
    await until(() => document.querySelectorAll('#stack [data-pane="1"] [data-gw]').length > 0);
    await p.hover('#stack [data-pane="1"] [data-gw]');
    await p.click('#stack [data-pane="1"] [data-gw] [data-gwt]');
    await until(() => document.querySelector('.widgetmenu'));
    // a point on the menu with the chart's plot under it
    const spot = await p.evaluate(() => {
      const m = document.querySelector('.widgetmenu');
      const r = m.getBoundingClientRect();
      const plot = document.querySelector('#stack [data-pane="0"]').getBoundingClientRect();
      // the middle of the overlap of the menu and the chart pane
      const y = (Math.max(r.top, plot.top) + Math.min(r.bottom, plot.bottom)) / 2;
      const x = (Math.max(r.left, plot.left) + Math.min(r.right, plot.right)) / 2;
      return { x, y, overChart: y > plot.top + 30 && y < plot.bottom - 30 && x > r.left && x < r.right, tall: m.scrollHeight > m.clientHeight + 4, menu: [r.top, r.bottom], plot: [plot.top, plot.bottom] };
    });
    check('(the menu is over the chart, and taller than the window)', spot.overChart && spot.tall, spot);
    const view2 = await p.evaluate(() => window.__tlmApp.view());
    await p.mouse.move(spot.x, spot.y);
    await p.mouse.wheel(0, 300);
    check('over a chart, the wheel scrolls the menu', await until(() => document.querySelector('.widgetmenu')?.scrollTop > 0, null, 2000), await p.evaluate(() => document.querySelector('.widgetmenu')?.scrollTop));
    await p.waitForTimeout(400); // a zoom glides in over a few frames
    check('...and the chart behind it doesn\'t zoom', JSON.stringify(await p.evaluate(() => window.__tlmApp.view())) === JSON.stringify(view2), [view2, await p.evaluate(() => window.__tlmApp.view())]);
  },
  { viewport: { width: 1200, height: 300 } },
);
