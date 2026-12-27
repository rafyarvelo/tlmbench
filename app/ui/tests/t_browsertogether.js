// Several files in one browser tab (docs/manual/06-several-files.md): Open together, Compare, Add to this tab, Make primary and
// closing a slot; the Alignment section with the page's own core behind it (a match on a channel, Keep, an offset, a lock), kept
// over a reload and forgotten by Reset; a folder's alignment for a pair and its shared view of two files; a derived channel over
// both files; an alignment plugin in the page's sandbox. Nothing is written to the folder. t_browsertogetherdrive tests the
// page's side without a browser.
// Needs the built page (just viewer); without it the test says so and passes. The plugin's part needs the template built.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { ROOT, runTab } from './browsertab.js';

const wave = (t) => Math.sin(t * 3.1) + Math.cos(t * 7.7) + 0.3 * Math.sin(t * 23);
const csv = (n, at, more) => `time,sig,${more}\n${Array.from({ length: n }, (_, i) => `${i / 100},${wave(at + i / 100)},${i}`).join('\n')}\n`;
const view = { schema: 1, name: 'Both runs', by: 'a.chen', files: [{ path: 'run-1.csv', slot: 1 }, { path: 'run-2.csv', slot: 2, align: { method: 'manual', seconds: 2, locked: false, knots: [['0', '2000000000']], pairs: [] } }], view: [1, 6], panes: [{ channels: ['sig', 'sig·2'] }] };
const files = {
  // run-2 starts 0.4 s into run-1; run-3 is lined up by the folder
  'run-1.csv': csv(1200, 0, 'rpm'),
  'run-2.csv': csv(900, 0.4, 'volts'),
  'run-3.csv': csv(600, 1, 'amps'),
  '.tlmbench/timemaps/run-1--run-3.toml': 'schema = 1\nprimary = "run-1.csv"\nfile = "run-3.csv"\nmethod = "manual"\nseconds = 3.0\nlocked = false\nknots = [[0, 3000000000]]\n',
  '.tlmbench/views/both.tlmview.json': JSON.stringify(view),
};
const PLUGIN = join(ROOT, 'plugins/template-estimator/target/wasm32-wasip2/release/my_estimator.wasm');
if (existsSync(PLUGIN)) files['.tlmbench/plugins/peak.wasm'] = readFileSync(PLUGIN);

await runTab('browsertogether', { files }, async ({ p, check, until, text, rail, row, tabs, openFolder, folder, reload, imports }) => {
  const front = () => p.$eval('#wsTabs [aria-selected=true] .nm', (e) => e.textContent).catch(() => null);
  const slots = () => p.$$eval('#explorer .row.slot', (r) => r.map((x) => x.dataset.tip.split('/').pop()));
  const pick = async (...names) => {
    await rail('explorer');
    await p.click(row(names[0]));
    for (const n of names.slice(1)) await p.click(row(n), { modifiers: ['ControlOrMeta'] });
  };
  const slotCount = (n) => imports((n) => document.querySelectorAll('#explorer .row.slot').length === n && !!window.__tlmApp.panes().length, n);
  const offset = () => text('[data-offset]');
  const align = async (slot) => {
    if (!(await p.$(`.align[data-align="${slot}"]`))) await p.click(`#explorer .row.slot[data-slot="${slot}"]`);
    return until((s) => !!document.querySelector(`.align[data-align="${s}"]`), slot);
  };
  check('the folder lists its recordings', await openFolder());

  // ---------- Open together ----------
  await pick('run-1.csv', 'run-2.csv');
  check('two files picked offer Open together and Compare', !!(await p.$('[data-fsel="together"]')) && !!(await p.$('[data-fsel="compare"]')));
  await p.click(row('run-1.csv'), { button: 'right' });
  check('so does their menu, without File stats, which needs the app', (await until(() => !!document.querySelector('.filemenu [data-fm="many-together"]'))) && !(await p.$('.filemenu [data-fm="many-stats"]')));
  await p.keyboard.press('Escape');
  await until(() => !document.querySelector('.filemenu'));
  await pick('run-1.csv', 'run-2.csv');
  await p.click('[data-fsel="together"]');
  check('Open together: one tab named for both, a slot each', (await slotCount(2)) && (await front()) === 'run-1 + run-2', [await tabs(), await slots(), await text('#wsNote')]);
  const panes = await p.evaluate(() => window.__tlmApp.panes());
  check('the channel they share is one pane with both', panes.some((x) => x.length > 1), panes);
  check('both draw', await until(() => window.__tlmApp.drawn().flat().filter((c) => c != null).length >= 2), await p.evaluate(() => window.__tlmApp.drawn()));

  // ---------- alignment ----------
  check('the second file has an Alignment section', await align(2));
  const methods = await p.$$eval('[data-falign="2"] option', (o) => o.map((x) => x.value));
  check('with every method the app has', ['starts', 'clock', 'timesrc', 'events', 'xcorr', 'sync', 'manual'].every((m) => methods.includes(m)), methods);
  await p.selectOption('[data-falign="2"]', 'xcorr');
  await until(() => !!document.querySelector('[data-fchan="2"]'));
  await p.selectOption('[data-fchan="2"]', 'sig');
  check('Cross-correlation finds the 0.4 s between them, and says how well it fits', await until(() => /Matched on sig/.test(document.querySelector('.align[data-align="2"]')?.textContent ?? '') && !!document.querySelector('[data-fit]')) && /40\d(\.\d+)? ms|0\.4/.test((await offset()) ?? ''), [await offset(), await text('.align[data-align="2"]')]);
  await p.click('[data-keep]');
  await p.waitForTimeout(900); // kept a moment after the change

  // ---------- a table's summary over both, and a scale ----------
  // the channels' numbers in the tab, from their chips
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1, 2, 3, 4, 5] }]));
  await until(() => document.querySelectorAll('#stack .chip[data-ch]').length === 6);
  const names = await p.$$eval('#stack .chip[data-ch]', (r) => Object.fromEntries(r.map((e) => [e.dataset.ch, e.textContent])));
  const at = (name) => Number(Object.keys(names).find((c) => names[c].includes(name)));
  const [rpm, volts] = [at('rpm'), at('volts')];
  await p.evaluate(([rpm, volts]) => window.__tlmApp.setPanes([{ channels: [rpm] }, { channels: [rpm, volts], mode: 'table' }]), [rpm, volts]);
  await p.click('#stack [data-pane="1"] [data-summary]');
  await p.click('[data-ts="on"]');
  await p.keyboard.press('Escape');
  const max = (ch, want) => until(([c, want]) => parseFloat(document.querySelector(`#stack [data-sumcell="max:${c}"]`)?.textContent.replace(/[,\s]/g, '')) === want, [ch, want]);
  const said = () => p.$$eval('#stack [data-sumcell]', (e) => e.map((x) => `${x.dataset.sumcell} ${x.textContent}`));
  check("a table's summary has both files' numbers", (await max(rpm, 1199)) && (await max(volts, 899)), [names, await said()]);
  await p.click(`#stack [data-pane="0"] .chip[data-ch="${rpm}"]`);
  await p.fill('#chEditor [data-d="scale"]', '10');
  await p.dispatchEvent('#chEditor [data-d="scale"]', 'change');
  check('a scale changes them, with the view left alone', (await max(rpm, 11990)) && (await max(volts, 899)), await said());
  await p.click('#chEditor [data-dreset]');
  check('and back', await max(rpm, 1199), await said());
  await p.click('#chEditor [data-close]');
  // the second file's channel: a scale is kept under its own name, `volts`, not the `volts·2` or so it may show
  await p.click(`#stack [data-pane="1"] .chip[data-ch="${volts}"]`);
  await p.fill('#chEditor [data-d="scale"]', '10');
  await p.dispatchEvent('#chEditor [data-d="scale"]', 'change');
  check("a scale on the second file's channel changes its values", (await max(volts, 8990)) && (await max(rpm, 1199)), await said());
  await p.click('#chEditor [data-dreset]');
  check('and back too', await max(volts, 899), await said());
  await p.click('#chEditor [data-close]');
  await p.click('#wsTabNew');
  await until(() => !!document.querySelector('.addmenu'));
  check('the + menu leaves it out too', (await p.locator('.addmenu [data-newstats]').count()) === 0 && !!(await p.$('.addmenu [data-wsnew]')));
  await p.keyboard.press('Escape');

  // ---------- a derived channel over both ----------
  await p.click('#exDerive');
  await p.fill('#deriveDlg [data-r="name"]', 'gap');
  await p.fill('#deriveDlg [data-r="expr"]', 'sig - "sig·2"');
  check('Derive previews an expression over both files', await until(() => document.querySelector('#deriveDlg [data-ok]')?.disabled === false), await text('#deriveDlg'));
  await p.click('#deriveDlg [data-ok]');
  check('and the channel joins file 1', await until(() => [...document.querySelectorAll('#explorer .row.chan .nm')].some((x) => x.textContent === 'gap')), await p.$$eval('#explorer .row.chan .nm', (r) => r.map((x) => x.textContent)));

  // ---------- a third file, with the folder's alignment ----------
  await p.click(row('run-3.csv'), { button: 'right' });
  await p.click('.filemenu [data-fm="add"]');
  check('Add to this tab: a third slot', await slotCount(3), await slots());
  await align(3);
  check("lined up as the folder's .tlmbench/timemaps says", await until(() => document.querySelector('[data-falign="3"]')?.value === 'manual' && /\+3/.test(document.querySelector('.align[data-align="3"]')?.textContent ?? '')), await text('.align[data-align="3"]'));

  // ---------- a reload ----------
  await reload();
  check('a reload brings back the tab with its files', await until(() => document.querySelectorAll('#explorer .row.slot').length === 3), [await tabs(), await slots()]);
  await align(2);
  check('lined up as they were', await until(() => document.querySelector('[data-falign="2"]')?.value === 'xcorr'), await text('.align[data-align="2"]'));
  check('and the derived channel over both', await until(() => [...document.querySelectorAll('#explorer .row.chan .nm')].some((x) => x.textContent === 'gap')), await p.$$eval('#explorer .row.chan .nm', (r) => r.map((x) => x.textContent)));

  // ---------- slots ----------
  await p.click('#explorer .row.slot[data-slot="2"]', { button: 'right' });
  await p.click('.filemenu [data-fm="primary"]');
  check('Make primary: the second file is file 1', await until(() => /run-2/.test(document.querySelector('#explorer .row.slot[data-slot="1"]')?.dataset.tip ?? '')), await slots());

  // ---------- Compare, on a fresh tab: how the pair was left wins ----------
  await p.click('#wsTabs .wstab[aria-selected=true] .tm');
  await p.click('#tmClose');
  await until(() => !document.querySelectorAll('#wsTabs .wstab').length);
  if (await p.$('#startPage.overlay')) await p.click('#startPage.overlay [aria-label="Close the start page"]');
  // past the moment how the closed files line up would have been kept
  await p.waitForTimeout(900);
  check('a tab closed just after a change says nothing', !/open/.test((await text('#wsNote')) ?? ''), await text('#wsNote'));
  await pick('run-1.csv', 'run-2.csv');
  await p.click('[data-fsel="compare"]');
  check('Compare opens both, named "vs", a pane per channel they share', (await slotCount(2)) && (await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'run-1 vs run-2')), await tabs());
  await align(2);
  check('opened again, the pair is lined up as it was left', await until(() => document.querySelector('[data-falign="2"]')?.value === 'xcorr'), await text('.align[data-align="2"]'));

  // ---------- a shared view of two files ----------
  await rail('layouts');
  await p.click('[data-lshared="both.tlmview.json"]');
  check("a folder's view of two files opens both with its panes", await imports(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Both runs' && window.__tlmApp.panes().length === 1 && window.__tlmApp.panes()[0].length === 2), [await tabs(), await text('#wsNote')]);

  // ---------- an alignment plugin ----------
  if (!existsSync(PLUGIN)) console.log('  (skipped: the template estimator is not built)');
  else {
    await rail('settings');
    await until(() => !!document.querySelector('#pluginSet [data-plugin="peak.wasm"]'));
    check('the folder\'s alignment plugin is listed as one', /Alignment/.test((await text('#pluginSet [data-plugin="peak.wasm"]')) ?? ''), await text('#pluginSet'));
    await p.click('#pluginSet [data-plugtrust]');
    await rail('explorer');
    await align(2);
    check('trusted, it is one more method', await until(() => !!document.querySelector('[data-falign="2"] option[value="plugin:peak"]')), await p.$$eval('[data-falign="2"] option', (o) => o.map((x) => x.value)));
    await p.selectOption('[data-falign="2"]', 'plugin:peak');
    await p.fill('[data-fparams="2"]', '{"channel": "sig"}');
    await p.press('[data-fparams="2"]', 'Enter');
    check('and lines the file up in the page', await until(() => /Peaks of sig matched/.test(document.querySelector('.align[data-align="2"]')?.textContent ?? ''), null, 40000), await text('.align[data-align="2"]'));
  }

  // ---------- no room left ----------
  await p.evaluate(() => {
    window.__put = Storage.prototype.setItem;
    Storage.prototype.setItem = function (k, v) {
      if (k === 'tlmbench.timemaps') throw new DOMException('full', 'QuotaExceededError');
      return window.__put.call(this, k, v);
    };
  });
  await rail('explorer');
  await align(2);
  await p.selectOption('[data-falign="2"]', 'manual');
  await p.click('[data-nudge="+"]');
  check('a browser with no room for an alignment says so', await until(() => /how these files line up isn't kept/.test(document.querySelector('#wsNote')?.textContent ?? '')), await text('#wsNote'));
  await p.evaluate(() => void (Storage.prototype.setItem = window.__put));

  // ---------- reset, and nothing written ----------
  await p.waitForTimeout(900);
  check('nothing was written to the folder', JSON.stringify(await folder()) === JSON.stringify(Object.keys(files).sort()), await folder());
  check('the alignments are in this browser', (await p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.timemaps') ?? '[]').length)) > 0);
  await rail('settings');
  await p.click('#setResetApp');
  for (const e of await p.$$('#resetDlg [data-reset]')) if ((await e.getAttribute('data-reset')) !== 'alignments' && (await e.isChecked())) await e.click();
  await p.click('#resetGo');
  check('Reset app › Alignments forgets them', await until(() => localStorage.getItem('tlmbench.timemaps') === null));
});
