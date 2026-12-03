// A chip's right-click takes its channel out of that pane in one click, however long its name (owner, Dec 3); Explorer's
// right-click on a channel (no pane) doesn't offer it.
import { run } from './lib.js';

run('chipremove', async ({ p, check, until }) => {
  const panes = () => p.evaluate(() => window.__tlmApp.panes());
  const before = (await panes())[0];
  check('pane 1 starts with a channel', before.length >= 1, before);
  await p.click('#stack [data-pane="0"] .chip >> nth=0', { button: 'right' });
  check('the chip menu offers Remove from pane 1', /Remove from pane 1/.test(await p.textContent('.chanmenu [data-cm="rm-pane"]')));
  await p.click('.chanmenu [data-cm="rm-pane"]');
  check('...which takes the channel out of the pane', await until((n) => window.__tlmApp.panes()[0].length === n - 1 || window.__tlmApp.panes().length < 3, before.length), await panes());
  await p.click('#explorer .row.chan[data-ch="1"] .nm', { button: 'right' });
  check("Explorer's channel menu has no pane to remove it from", !(await p.$('.chanmenu [data-cm="rm-pane"]')));
});
