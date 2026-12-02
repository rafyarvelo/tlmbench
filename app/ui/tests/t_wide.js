// A wide file (owner, Dec 1: rc.4 on Windows, a descriptor file of 773 f64 channels took about 10 s to show its first pane,
// the window nearly froze, and closing a pane froze it for about 5 s). A new file opens as one table of every channel at
// twice a table's height (design: the primary file; owner, Dec 1), its overview draws one channel (the design; owner,
// Dec 2), not all 773, and a pane header draws a few dozen chips with the rest in "+N". Starter charts, when chosen, follow the
// design: a pane for each of the first three groups, up to two channels of one unit each. The common pane actions on this
// file (add, move, close, switch view, take a channel out, undo) each finish well inside a generous bound, and none
// holds the page in one long task: before the fix, a header fitted its chips with a layout per chip and Explorer asked
// every pane about every row (773 × 773), and the overview drew every channel of the pane.
import { run } from './lib.js';

const N = 773;
const G = ['motor', 'battery', 'imu', 'gps', 'esc', 'thermal', 'aero', 'misc'];
const U = ['V', 'A', 'degC', 'rpm', 'm/s', 'Pa', 'deg'];
const channels = Array.from({ length: N }, (_, k) => `${G[k % 8]}.ch${String(k).padStart(3, '0')}`);
const units = Array.from({ length: N }, (_, k) => U[k % 7]);
const files = { '/data/wide.bin': { channels, units, samples: 9400, rate: 100 } };
// every long task the page has had (ms), from before it loads
const watch = () => {
  window.__long = [];
  try {
    new PerformanceObserver((l) => l.getEntries().forEach((e) => window.__long.push(Math.round(e.duration)))).observe({ type: 'longtask', buffered: true });
  } catch { /* no long task timing here */ }
};
// CI's software GPU and a loaded runner: bounds a frozen window breaks by far (it took 12-15 s tasks), not a slow machine
const LONG_MS = 1500;
const ACTION_MS = 3000;

run('wide', async ({ p, check, until, wait }) => {
  check('with One table chosen, a file opened for the first time is one table of every channel', await until(() => { const s = document.querySelectorAll('#stack section.pane'); return s.length === 1 && s[0].classList.contains('tablemode'); }, null, 15000));
  const table = await p.evaluate(() => {
    const t = document.querySelector('#stack [data-table]');
    return { h: Math.round(t.getBoundingClientRect().height), style: t.getAttribute('style') ?? '' };
  });
  check('...twice a table pane\'s height (492 px), set on the pane so its grip resizes it and the layout keeps it', table.h === 492 && table.style.includes('492px'), table);
  const head = await p.evaluate(() => ({ chips: document.querySelectorAll('#stack section.pane .chip').length, more: document.querySelector('#stack [data-more-chips]')?.textContent.trim() ?? '' }));
  const folded = Number(head.more.replace('+', ''));
  check('its header draws a few dozen chips at most, the rest folded into +N', head.chips > 0 && head.chips <= 48 && folded >= N - 48, head);
  const visibleChips = await p.evaluate(() => [...document.querySelectorAll('#stack section.pane .chip')].filter((c) => !c.hidden).length);
  check('...and +N counts every channel not shown', visibleChips + folded === N, { visibleChips, folded });
  const full = await p.evaluate(() => document.querySelectorAll('#explorer .row.chan:not(.far)').length);
  check('...drawing in full only the rows near its view (the rest are empty rows of the same height)', full > 0 && full < 120, full);
  await p.evaluate(() => { const t = document.querySelector('#explorer .tree'); t.scrollTop = t.scrollHeight; });
  check('...and the rows scrolled to are drawn', await until(() => { const r = [...document.querySelectorAll('#explorer .row.chan')]; return !r[r.length - 1].classList.contains('far') && !!r[r.length - 1].querySelector('.nm'); }, null, 3000));
  await p.evaluate(() => (document.querySelector('#explorer .tree').scrollTop = 0));
  check('Explorer lists every channel, with the row actions only on the selected row', (await p.evaluate(() => document.querySelectorAll('#explorer .row.chan').length)) === N && (await p.evaluate(() => document.querySelectorAll('#explorer .row.chan [data-hov]').length)) <= 1);
  const ov = await p.evaluate(() => document.querySelector('[data-ovch] option')?.textContent ?? '');
  check('the overview draws one channel, the pane\'s first, and says which', ov.includes('motor.ch000'), ov);
  check('...and asks the core for that one channel', await until(() => window.__tlmFake.views.some((v) => v.id === 0xffffffff) && window.__tlmFake.views.filter((v) => v.id === 0xffffffff).every((v) => v.channels === 1), null, 5000));
  await wait(1000);
  const atOpen = await p.evaluate(() => window.__long ?? []);
  check(`opening it holds the page in no task over ${LONG_MS} ms`, atOpen.every((d) => d < LONG_MS), atOpen);

  // the owner's rc.4 layout: four panes of 193 channels (tables here: CI's software GL draws 773 traces slowly, which the
  // GPU doesn't), and a small chart pane
  const per = Math.ceil(N / 4);
  await p.evaluate(([n, per]) => window.__tlmApp.setPanes([...Array.from({ length: 4 }, (_, i) => ({ channels: Array.from({ length: Math.min(per, n - i * per) }, (_, k) => i * per + k), mode: 'table' })), { channels: [0, 8] }]), [N, per]);
  await until(() => document.querySelectorAll('#stack section.pane').length === 5, null, 8000);
  await wait(1500);
  const act = async (label, fn, done) => {
    await p.evaluate(() => (window.__long = []));
    const t0 = Date.now();
    await fn();
    const ok = await until(done, null, ACTION_MS + 2000);
    const ms = Date.now() - t0;
    await wait(400);
    const long = await p.evaluate(() => window.__long);
    check(`${label}: done in ${ms} ms, no task over ${LONG_MS} ms`, !!ok && ms < ACTION_MS && long.every((d) => d < LONG_MS), { ms, long });
  };
  const count = () => p.evaluate(() => document.querySelectorAll('#stack section.pane').length);
  // the pane after the one closed keeps its element (panes are keyed by themselves): keyed by index, every later pane was
  // re-rendered with the next one's 193 channels, 2.9 s in the real window (owner, Dec 2)
  await p.evaluate(() => document.querySelector('#stack section.pane[data-pane="2"]').setAttribute('data-probe', 'kept'));
  await act('closing a pane of 193 channels', () => p.evaluate(() => document.querySelectorAll('#stack section.pane')[1].querySelector('[data-pclose]').click()), () => document.querySelectorAll('#stack section.pane').length === 4);
  check('...and the panes after it keep their elements, not re-rendered with the next pane\'s channels', await p.evaluate(() => document.querySelector('#stack section.pane[data-pane="1"]')?.getAttribute('data-probe') === 'kept'));
  await act('undo brings it back', () => p.keyboard.press('ControlOrMeta+z'), () => document.querySelectorAll('#stack section.pane').length === 5);
  await act('a channel taken out of a pane', () => p.evaluate(() => document.querySelector('#stack [data-pane="0"] [data-chip-x="1"]').click()), () => !document.querySelector('#stack [data-pane="0"] .chip[data-ch="1"]'));
  const view = async (i, mode) => {
    await p.hover(`#stack [data-pane="${i}"] .phead`);
    await p.click(`#stack [data-pane="${i}"] [data-vmenu]`);
    await p.click(`.viewmenu [data-vm="${mode}"]`);
  };
  await act('a pane of 193 channels switched to values', () => view(0, 'values'), () => document.querySelectorAll('#stack [data-pane="0"] [data-tile]').length > 100);
  await act('...and back to a table', () => view(0, 'table'), () => document.querySelector('#stack [data-pane="0"]').classList.contains('tablemode'));
  await act('a channel added from Explorer to the selected pane', () => async () => { await p.evaluate(() => document.querySelectorAll('#stack section.pane')[4].click()); await p.click('#explorer .row.chan[data-ch="16"] .nm'); await p.evaluate(() => document.querySelector('#explorer .row.chan[data-ch="16"] [data-hadd]').click()); }, () => !!document.querySelector('#stack section.pane:last-child .chip[data-ch="16"]') || [...document.querySelectorAll('#stack section.pane')].some((s) => s.querySelector('.chip[data-ch="16"]') && s.querySelectorAll('.chip').length <= 3));
  await act('a new chart pane from Explorer', async () => { await p.click('#explorer .row.chan[data-ch="24"] .nm'); await p.evaluate(() => document.querySelector('#explorer .row.chan[data-ch="24"] [data-hnew="chart"]').click()); }, () => document.querySelectorAll('#stack section.pane').length === 6);
  check('(six panes now)', (await count()) === 6);
  await act('a pane of 193 channels duplicated from its menu', async () => {
    await p.hover('#stack [data-pane="0"] .phead');
    await p.click('#stack [data-pane="0"] [aria-label="More for pane 1"]');
    await p.getByRole('menuitem', { name: 'Duplicate', exact: true }).click();
  }, () => document.querySelectorAll('#stack section.pane').length === 7);
}, { files, settings: { fileOpenNew: 'table' }, setup: watch, wait: 1500 });

