// The tabs' names use the room beside the strip (1.1.0's on-screen check: names were cut at 220 px with free room beside
// them, at 1,200 px and at full width). A name is cut only when nothing is left; the pointer's time, which comes and goes,
// moves neither the names nor ‹ ›; many tabs in a narrow window are as wide as before and scroll.
import { run } from './lib.js';

const LONG = '/data/2026-12-24_flight_0412_rig.tlm';
const OTHERS = ['/data/2026-12-24_flight_0413_vibration_rig_b.tlm', '/data/run-7.tlm', '/data/2026-12-25_hover_with_the_new_propellers.tlm', '/data/2026-12-26_bench_run_of_the_spare_motor.tlm', '/data/2026-12-26_bench_run_of_the_old_motor.tlm'];

run(
  'tabroom',
  async ({ p, check, until, wait, plotAt }) => {
    /** In the page: each tab's width and whether its name is cut, and the room left beside the strip with nothing in it. */
    const strip = () => p.evaluate(() => {
      const cut = (e) => !!e && e.scrollWidth > e.clientWidth;
      const bar = document.querySelector('.rangebar');
      const kids = [...bar.children].filter((e) => e.id !== 'hoverTxt');
      const span = document.getElementById('spanTxt');
      const used = kids.reduce((w, e) => w + e.offsetWidth, 0) + 10 * kids.length;
      return {
        tabs: [...document.querySelectorAll('#wsTabs .wstab')].map((t) => ({ w: Math.round(t.getBoundingClientRect().width), cut: cut(t.querySelector('.nm')) || cut(t.querySelector('.wsfile')) })),
        // the span in words keeps 130 px, so that names don't move while it changes
        free: bar.offsetWidth - used - (span ? Math.max(0, 130 - span.offsetWidth) : 0),
        arrows: !!document.getElementById('tabsRight'),
        window: innerWidth,
      };
    });
    const size = async (width) => {
      await p.setViewportSize({ width, height: 900 });
      await p.mouse.move(2, 500);
      await until(() => document.getElementById('hoverTxt').textContent === '');
      await wait(250);
      return strip();
    };
    const open = async (path) => {
      await p.evaluate((f) => window.__tlmApp.openPaths([f]), path);
      await until((f) => document.querySelector('#wsTabs [aria-selected=true]')?.dataset.path === f, path);
    };

    const full = await size(1440);
    check('one long name is whole at 1,440 px, wider than a crowded strip gives it', full.tabs.length === 1 && !full.tabs[0].cut && full.tabs[0].w > 220, full);
    const mid = await size(1200);
    check('...and at 1,200 px', !mid.tabs[0].cut && mid.tabs[0].w > 220, mid);

    // the pointer over a chart: its time shows whole, and the tab and the arrows stay as they were
    for (const width of [1200, 1440]) {
      const rest = await size(width);
      const at = await plotAt(0, 0.4);
      await p.mouse.move(at.x, at.y);
      await until(() => /pointer/.test(document.getElementById('hoverTxt').textContent));
      await wait(250);
      const over = await strip();
      const time = await p.$eval('#hoverTxt', (e) => ({ text: e.textContent, whole: e.scrollWidth <= e.clientWidth && e.getBoundingClientRect().width > 40 }));
      check(`the pointer over a chart at ${width} px shows its time whole and moves no name`, time.whole && JSON.stringify(over.tabs) === JSON.stringify(rest.tabs) && !over.arrows, { time, rest, over });
    }

    // more tabs, any width: a name is cut only when no room is left
    const seen = [];
    for (const [k, f] of OTHERS.entries()) {
      await open(f);
      for (const width of [1000, 1200, 1299, 1300, 1440, 1920]) seen.push({ n: k + 2, ...(await size(width)) });
    }
    const wasted = seen.filter((s) => s.tabs.some((t) => t.cut) && !s.arrows && s.free > 4 + s.tabs.length);
    check('a name is cut only when no room is left beside the strip', wasted.length === 0, wasted);
    check('...both ways happened: names cut, and names whole past 220 px', seen.some((s) => s.tabs.some((t) => t.cut)) && seen.some((s) => s.tabs.length > 1 && s.tabs.some((t) => t.w > 220 && !t.cut)), seen);
    const crowded = seen.filter((s) => s.arrows);
    check('tabs that do not fit scroll with ‹ ›, none wider than 220 px or cut before that', crowded.length > 0 && crowded.every((s) => s.tabs.every((t) => t.w <= 220 && (!t.cut || t.w === 220))), crowded);
    check('a short name keeps its width whatever the others get', new Set(seen.filter((s) => s.n >= 3).map((s) => s.tabs[2].w)).size <= 2, seen.filter((s) => s.n >= 3).map((s) => s.tabs[2].w));

    // the arrows and the widths settle at every width: at some they came and went for ever, each making room for the other
    const restless = [];
    for (const n of [6, 3, 2, 1]) {
      for (const f of OTHERS.slice(n - 1)) if (await p.$(`#wsTabs .wstab[data-path="${f}"]`)) await p.click(`#wsTabs .wstab[data-path="${f}"]`, { button: 'middle' });
      await until((k) => document.querySelectorAll('#wsTabs .wstab').length === k, n);
      for (let width = 760; width <= 1640; width += 19) {
        await p.setViewportSize({ width, height: 900 });
        const moves = await p.evaluate(() => new Promise((done) => {
          const read = () => [...document.querySelectorAll('.toolbar > *, #wsTabs > *')].map((e) => Math.round(e.getBoundingClientRect().left)).join();
          let [k, moved, last] = [0, 0, ''];
          const step = () => {
            const now = read();
            // the first frames are the new size's own
            if (k > 3 && now !== last) moved++;
            last = now;
            if (++k < 9) requestAnimationFrame(step);
            else done(moved);
          };
          requestAnimationFrame(step);
        }));
        if (moves) restless.push({ n, width, moves });
      }
    }
    check('the strip comes to rest at every width, with one to six tabs', restless.length === 0, restless);
    for (const f of OTHERS) await open(f);

    // closing tabs gives their room back, without the window changing size
    await size(1440);
    for (const f of OTHERS) await p.click(`#wsTabs .wstab[data-path="${f}"]`, { button: 'middle' });
    await until(() => document.querySelectorAll('#wsTabs .wstab').length === 1);
    await wait(250);
    const back = await strip();
    check('closing the others gives the name its room back', back.tabs.length === 1 && !back.tabs[0].cut && !back.arrows, back);

    // a layout's tab: its name and its file's
    await p.click('#wsTabNew');
    await p.click('.menu [role="menuitem"]:has-text("Rig review")');
    await until(() => document.querySelectorAll('#wsTabs .wstab').length === 2);
    await p.click(`#wsTabs .wstab[data-path="${LONG}"]`, { button: 'middle' });
    await wait(400);
    const lay = await size(1920);
    check("a layout's tab shows its name and its file's whole when there is room", lay.tabs.length === 1 && !lay.tabs[0].cut && lay.tabs[0].w > 300, lay);
  },
  {
    files: Object.fromEntries([LONG, ...OTHERS].map((f) => [f, {}])),
    launch: LONG,
    settings: { workspaces: [{ schema: 1, name: 'Rig review', panes: [{ channels: ['accel_x'] }] }] },
  },
);
