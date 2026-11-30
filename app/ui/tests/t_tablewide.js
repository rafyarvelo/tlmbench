// A wide table (owner, Nov 30: a 128-channel table pane made a zoom take ~300 ms on Windows, against ~5 ms without it):
// columns are virtualised as rows are. Sample and Time stay pinned, only the columns in the horizontal view (and a margin)
// are drawn, with spacers keeping the scroll width, and only their channels are read; scrolling sideways draws and reads
// the next ones; Fit all to contents still fits columns that aren't drawn.
import { run } from './lib.js';

const N = 130;
const names = Array.from({ length: N }, (_, k) => `ch_${String(k).padStart(3, '0')}`);
const T = '#stack [data-table]';

run('tablewide', async ({ p, check, until, fake }) => {
  const all = Array.from({ length: 128 }, (_, k) => k + 2);
  await p.evaluate((chs) => window.__tlmApp.setPanes([{ channels: [0] }, { channels: chs, mode: 'table' }]), all);
  await until(() => document.querySelectorAll('#stack [data-table] .trw[data-t]').length > 3, null, 8000);
  const state = () => p.evaluate((t) => {
    const row = document.querySelector(`${t} .trw[data-t]`);
    const cells = [...row.querySelectorAll('[role="gridcell"]')];
    const heads = [...document.querySelectorAll(`${t} .tth`)].map((h) => h.dataset.col);
    const inner = document.querySelector(`${t} .tinner`);
    const pads = [...row.querySelectorAll('.tpad')].map((x) => x.getBoundingClientRect().width);
    const rowW = [...row.children].reduce((a, c) => a + c.getBoundingClientRect().width, 0);
    return { cells: cells.length, heads, innerW: parseFloat(inner.style.width), rowW, pads, filled: cells.slice(2).filter((c) => !['', '…'].includes(c.textContent.trim())).length, chs: cells.slice(2).length };
  }, T);
  const s0 = await state();
  check('a 128-column table draws only the columns in view and a margin, with Sample and Time', s0.cells < 40 && s0.heads[0] === 'n' && s0.heads[1] === 't', s0);
  check('...and its row is as wide as all the columns (a spacer stands for the rest)', Math.abs(s0.rowW - s0.innerW) < 2 && s0.pads.length === 1, s0);
  check('...and the drawn columns have values', s0.filled === s0.chs && s0.chs > 3, s0);
  const asked = await fake(() => window.__tlmFake.rowsChannels.at(-1));
  check('only the drawn columns\' channels are read', asked.length === s0.chs && asked.length < 40, asked.length);

  // scroll to the far right: the last columns are drawn and read, a spacer on the left, Sample and Time still there
  await p.evaluate((t) => { const sc = document.querySelector(`${t} .tscroll`); sc.scrollLeft = sc.scrollWidth; sc.dispatchEvent(new Event('scroll')); }, T);
  check('scrolled to the end, the last column is drawn', await until((t) => [...document.querySelectorAll(`${t} .tth`)].some((h) => h.dataset.col === 'c129'), T, 4000));
  const s1 = await state();
  check('...with Sample and Time pinned and a spacer for the columns before', s1.heads[0] === 'n' && s1.heads[1] === 't' && s1.pads.length >= 1 && Math.abs(s1.rowW - s1.innerW) < 2, s1);
  check('...and its values read', await until((t) => { const r = document.querySelector(`${t} .trw[data-t]`); const c = [...r.querySelectorAll('[role="gridcell"]')]; return !['', '…'].includes(c.at(-1)?.textContent.trim() ?? ''); }, T, 4000));
  check('...reading those channels, not the first ones', (await fake(() => window.__tlmFake.rowsChannels.at(-1))).includes(129) && !(await fake(() => window.__tlmFake.rowsChannels.at(-1))).includes(2));

  // Fit all to contents reaches columns that aren't drawn: it reads their values for the same rows first
  const n0 = await fake(() => window.__tlmFake.rowsChannels.length);
  await p.click(`${T} [data-autofit]`);
  await p.click('.colmenu [data-af="contents"]');
  const fitRead = await until((n) => window.__tlmFake.rowsChannels.slice(n).find((c) => c.includes(2)), n0, 4000);
  check('Fit all to contents reads the columns that aren\'t drawn', !!fitRead && !fitRead.includes(129), fitRead?.length);
  const widths = await until(() => { const w = JSON.parse(localStorage.getItem('tlmbench.settings') || '{}').layouts?.['/data/wide.tlm']?.[1]?.widths; return w && w.c2 && w.c129 && Object.keys(w).length >= 130 && w; }, null, 4000);
  check('...and saves a width for every column, drawn or not', !!widths, widths && Object.keys(widths).length);
}, { files: { '/data/wide.tlm': { channels: names } }, launch: '/data/wide.tlm', viewport: { width: 1400, height: 900 } });
