// Double-click on a chart's plot fits the whole recording (Settings › Mouse, on by default; rc.4 browser plan A2.1: a
// double-click did nothing).
import { run } from './lib.js';

run('dblfit', async ({ p, check, until, plotAt }) => {
  const app = (f) => p.evaluate((f) => window.__tlmApp[f](), f);
  const whole = await app('view');
  await p.evaluate(() => document.activeElement?.blur());
  await p.keyboard.press('+');
  await p.keyboard.press('+');
  const zoomed = await until((w) => { const v = window.__tlmApp.view(); return BigInt(v.t1) - BigInt(v.t0) < BigInt(w.t1) - BigInt(w.t0) && v; }, whole);
  check('(zoomed in)', BigInt(zoomed.t1) - BigInt(zoomed.t0) < BigInt(whole.t1) - BigInt(whole.t0), [zoomed, whole]);
  const at = await plotAt(0, 0.5);
  await p.mouse.dblclick(at.x, at.y);
  check('a double-click on the plot fits the whole recording', await until((w) => { const v = window.__tlmApp.view(); return v.t0 === w.t0 && v.t1 === w.t1; }, whole), [await app('view'), whole]);
});
