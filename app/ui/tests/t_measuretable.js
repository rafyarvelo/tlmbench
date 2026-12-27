// Measure's Cursors table with many long-named channels (owner, Dec 3): a name cut short shows in full on hover, each
// column's width is dragged at its right edge and kept, the rows scroll under a fixed header in a box whose bottom grip
// sets its height (kept), the rows keep their scroll as the table is drawn again, and a double-click puts either back.
import { run } from './lib.js';

const names = Array.from({ length: 20 }, (_, k) => `propulsion_subsystem_motor_${k}_temperature_sensor`);

run(
  'measuretable',
  async ({ p, check, until, plotAt, settingsLS, wait }) => {
    await p.click('#exMore');
    await p.click('.exmenu [data-ex="add-all"]');
    await until(() => window.__tlmApp.panes()[window.__tlmApp.sel()]?.length >= 20);
    await p.keyboard.press('c');
    const [a, b] = [await plotAt(0, 0.3), await plotAt(0, 0.6)];
    await p.mouse.click(a.x, a.y);
    await p.mouse.click(b.x, b.y);
    check('the table lists every channel', await until(() => document.querySelectorAll('#mpCur tr[data-mrow]').length === 20));

    const box = () => p.evaluate(() => { const w = document.querySelector('#mpCur [data-mtwrap]'); return { h: w.clientHeight, sh: w.scrollHeight, top: w.scrollTop }; });
    const b0 = await box();
    check('the rows scroll in a box about eight rows high, so the stats stay near', b0.sh > b0.h && b0.h <= 210, b0);
    const head = await p.evaluate(() => getComputedStyle(document.querySelector('#mpCur .mtab th')).position);
    check('under a header that stays', head === 'sticky', head);

    // once the table has settled: on GitHub it was measured too early once (Dec 25)
    await until(() => ((e) => e.scrollWidth > e.clientWidth)(document.querySelector('#mpCur tr[data-mrow] td')));
    const td = await p.$eval('#mpCur tr[data-mrow] td', (e) => ({ tip: e.dataset.tip, keep: e.dataset.tipKeep != null, cut: e.scrollWidth > e.clientWidth }));
    check('a long name is cut short, with its full name (and unit) as a tip that never retires', td.cut && td.tip.startsWith(names[0]) && td.keep, td);
    await p.hover('#mpCur tr[data-mrow] td');
    check('hovering it shows the full name', await until((n) => document.querySelector('.tip:not([hidden])')?.textContent.startsWith(n), names[0]));

    // a column's right edge: drag to widen the names
    const g = await p.$eval('#mpCur [data-mcol="0"]', (e) => { const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; });
    const w0 = await p.$eval('#mpCur .mtab th', (e) => e.getBoundingClientRect().width);
    await p.mouse.move(g.x, g.y);
    await p.mouse.down();
    await p.mouse.move(g.x + 60, g.y, { steps: 4 });
    await p.mouse.up();
    const cols = (await settingsLS()).measureCols;
    check('dragging a column edge sets its width, kept in settings', cols?.length === 4 && Math.abs(cols[0] - (w0 + 60)) <= 3, { cols, w0 });

    // the bottom grip: drag to make the rows taller
    const hg = await p.$eval('#mpCur [data-mhgrip]', (e) => { const r = e.getBoundingClientRect(); return { x: r.left + 40, y: r.top + 3 }; });
    await p.mouse.move(hg.x, hg.y);
    await p.mouse.down();
    await p.mouse.move(hg.x, hg.y + 80, { steps: 4 });
    await p.mouse.up();
    const rh = (await settingsLS()).measureRowsH;
    check('dragging the bottom grip sets the rows\' height, kept in settings', Math.abs(rh - (b0.h + 80)) <= 3, { rh, h: b0.h });

    // drawn again (the cursors move): widths, height and the rows' scroll stay
    await p.$eval('#mpCur [data-mtwrap]', (w) => (w.scrollTop = 60));
    await p.mouse.click(b.x + 20, b.y);
    await wait(500);
    const again = await p.evaluate(() => ({ fixed: document.querySelector('#mpCur .mtab').classList.contains('fixed'), w: document.querySelector('#mpCur .mtab th').getBoundingClientRect().width, top: document.querySelector('#mpCur [data-mtwrap]').scrollTop, h: document.querySelector('#mpCur [data-mtwrap]').clientHeight }));
    check('drawn again as the cursor moves: the widths, height and scroll stay', again.fixed && Math.abs(again.w - cols[0]) <= 3 && again.top === 60 && Math.abs(again.h - rh) <= 3, again);

    await p.dblclick('#mpCur [data-mcol="1"]');
    await p.dblclick('#mpCur [data-mhgrip]');
    const s = await settingsLS();
    check('a double-click puts the columns and the height back', (s.measureCols ?? []).length === 0 && s.measureRowsH === 0, s);
    check('...and the table fits the panel again', await until(() => !document.querySelector('#mpCur .mtab').classList.contains('fixed')));
  },
  { files: { '/data/wide.tlm': { channels: names, units: names.map(() => '°C') } } },
);
