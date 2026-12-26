// Checks go by a file's values as they are now (review for 1.1.0, T5): in a tab of one file, a scale, or an edited recipe
// that a check names, runs them again with the tab left alone. The panel, check tiles and marks kept the verdict of the old
// values until the tab was left and opened again, so a check could say Pass where it now fails.
import { run } from './lib.js';

const F = '/data/flight.tlm';
const row = (name, expect) => ({ name, kind: 'check', group: 'Limits', expect, severity: 'fail', grace: 0, settle: 0, enabled: true });
const SET = { schema: 1, name: 'Limits', runs_on_any_file: true, info_groups: [], check: [row('Accel under 2', 'max(accel_x) < 2'), row('Twice under 3', 'max(Twice) < 3')] };

run('checksagain', async ({ p, check, until, fake }) => {
  const verdicts = () => p.evaluate(() => ({
    panel: [...document.querySelectorAll('#checksBody .crow')].map((e) => [...e.classList].find((c) => c.startsWith('v-'))).join(),
    tiles: [...document.querySelectorAll('#stack [data-cktile]')].map((e) => e.dataset.verdict).join(),
    runs: window.__tlmFake.checkRuns.length,
  }));
  /** Both the panel and the tiles have verdict `a` for the first check and `b` for the second. */
  const say = (a, b) => until(([a, b]) => [...document.querySelectorAll('#checksBody .crow')].map((e) => [...e.classList].find((c) => c.startsWith('v-'))).join() === `v-${a},v-${b}` && [...document.querySelectorAll('#stack [data-cktile]')].map((e) => e.dataset.verdict).join() === `${a},${b}`, [a, b]);
  const scale = async (v) => {
    await p.fill('#chEditor [data-d="scale"]', v);
    await p.dispatchEvent('#chEditor [data-d="scale"]', 'change');
  };
  await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [], mode: 'gauges', checkTiles: [{ set: 'Limits', check: 'Accel under 2' }, { set: 'Limits', check: 'Twice under 3' }] }]));
  await p.click('[data-rail="checks"]');
  check('as recorded, both checks pass: in the panel and on their tiles', await say('pass', 'pass'), await verdicts());

  // ---- a scale ----
  await p.click('#stack [data-pane="0"] .chip[data-ch="0"]');
  await scale('10');
  await until(() => window.__tlmFake.adjusts.at(-1).some((a) => a.scale === 10));
  check('scaled by 10, the check on it fails, with the tab left alone', await say('fail', 'pass'), await verdicts());
  check('its channel is marked', await until(() => !!document.querySelector('#stack .chip[data-ch="0"] [data-chkdot]')));
  await p.click('#chEditor [data-dreset]');
  check('undone, it passes again', await say('pass', 'pass'), await verdicts());
  check('and the mark goes', await until(() => !document.querySelector('#stack .chip[data-ch="0"] [data-chkdot]')));
  await p.click('#chEditor [data-close]');

  // ---- a recipe that a check names ----
  await p.click('[data-rail="explorer"]');
  await p.click('#explorer .row.chan[data-ch="6"]', { button: 'right' });
  await p.click('.chanmenu [data-cm="edit"]');
  await until(() => !!document.querySelector('#deriveDlg'));
  await p.fill('#deriveDlg [data-r="expr"]', 'accel_x * 20');
  await until(() => !document.querySelector('#deriveDlg [data-ok]').disabled);
  await p.click('#deriveDlg [data-ok]');
  await until(() => !document.querySelector('#deriveDlg') && window.__tlmFake.derivedApplied.length > 0);
  await p.click('[data-rail="checks"]');
  check('an edited recipe: the check that names it fails', await say('pass', 'fail'), await verdicts());

  // ---- a limit that a channel's recipe reads through another recipe ----
  await p.click('#stack [data-pane="0"] .chip[data-ch="0"]');
  const applied = await fake(() => window.__tlmFake.derivedApplied.length);
  await p.click('#chEditor [data-tab="limits"]');
  await p.fill('#chEditor [data-lim="wh"]', '1');
  await p.dispatchEvent('#chEditor [data-lim="wh"]', 'change');
  check('a new limit: the channel whose recipe reads it through another one is computed again', await until((n) => window.__tlmFake.derivedApplied.length > n, applied), [applied, await fake(() => window.__tlmFake.derivedApplied.length)]);
  await p.click('#chEditor [data-close]');
  await p.waitForTimeout(600);

  const n = (await verdicts()).runs;
  await p.waitForTimeout(600);
  check('and nothing keeps running them', (await verdicts()).runs === n, [n, await verdicts()]);
}, {
  files: { [F]: {} },
  launch: F,
  setupArg: SET,
  setup: (fake, SET) => {
    fake.checkSets = [SET];
    fake.recipes = [{ name: 'Twice', expr: 'accel_x * 2', automatic: true }, { name: 'Over', expr: 'past_warn(accel_x)', automatic: false }, { name: 'Alarmed', expr: 'Over * 1', automatic: true }];
    // accel_x runs to ±1.3
    fake.checkOutcomes = {
      'Accel under 2': (r) => ({ verdict: 1.3 * (r.adj?.accel_x?.scale ?? 1) < 2 ? 'pass' : 'fail', runs: r.adj ? [[3, 4]] : [], channels: ['accel_x'] }),
      'Twice under 3': () => ({ verdict: /\* 2$/.test(fake.recipes.find((x) => x.name === 'Twice')?.expr) ? 'pass' : 'fail', channels: ['Twice'] }),
    };
  },
});
