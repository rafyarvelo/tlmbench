// A selected file's row in Explorer keeps Open and Only this inside the panel, whatever else the row shows (1.1.0's
// on-screen check: Only this ran past the edge on a row with a badge). The no-descriptor badge and the data rate give way
// first, then the end of the name; a panel too narrow for both buttons keeps Open.
import { run } from './lib.js';

const DIR = '/data/flights';
const A = `${DIR}/rigs/2026-12-24_flight_recorder_0412.tlm`;
const B = `${DIR}/rigs/hover.tlm`;
const BIN = `${DIR}/rigs/2026-12-24_logger_dump_0007.bin`;
const files = { [A]: { channels: ['motor_rpm', 'battery_v'] }, [B]: { channels: ['motor_rpm', 'battery_v'] }, [`${DIR}/top.tlm`]: {} };
const SET = {
  schema: 1,
  name: 'Flight acceptance',
  runs_on_any_file: true,
  info_groups: [],
  check: [{ name: 'RPM below 7500', kind: 'check', group: 'Propulsion', expect: 'motor_rpm < 7500', severity: 'fail', grace: 0, settle: 0, enabled: true }],
};

run(
  'exrow',
  async ({ p, check, fake, until, wait }) => {
    await fake(([d, b]) => ((window.__tlmFake.pickFolder = d), window.__tlmFake.bin(b)), [DIR, BIN]);
    await p.click('#exFolder');
    await until(() => document.querySelectorAll('#explorer .row.file').length === 4);
    const row = (path) => `#explorer .row.file[data-path="${path}"]`;
    await until((r) => !!document.querySelector(`${r} .fbadge`), row(BIN));
    // A's checks ran, and its tab is behind B's: its row has the badge, the dot and, selected, the two buttons
    await p.dblclick(row(A));
    await until((r) => !!document.querySelector(`${r} [data-chkfile]`), row(A));
    await p.dblclick(row(B));
    await until((r) => document.querySelector(r)?.classList.contains('open'), row(B));

    /** In the page: where the parts of a row are, against the panel's inside. */
    const parts = (path) => p.evaluate((r) => {
      const e = document.querySelector(r);
      const tree = e.closest('.tree');
      const edge = tree.getBoundingClientRect().left + tree.clientLeft + tree.clientWidth;
      const shown = (x) => !!x && x.getClientRects().length > 0;
      const nm = e.querySelector('.nm');
      const fb = e.querySelector('.fbadge');
      const b = [...e.querySelectorAll(':scope > .tbtn')].filter(shown);
      return {
        inside: Math.round(edge - Math.max(...[...e.children].filter(shown).map((x) => x.getBoundingClientRect().right))),
        sideways: tree.scrollWidth > tree.clientWidth,
        buttons: b.map((x) => x.textContent),
        cutButtons: b.filter((x) => x.scrollWidth > x.clientWidth).map((x) => x.textContent),
        name: Math.round(nm.getBoundingClientRect().width),
        nameCut: nm.scrollWidth > nm.clientWidth,
        check: shown(e.querySelector('.cbadge')),
        // wrapped out of sight: below the box that clips it
        badge: fb ? fb.getBoundingClientRect().top < fb.parentElement.getBoundingClientRect().bottom - 2 : null,
        badgeWhole: fb ? fb.getBoundingClientRect().right <= edge && fb.scrollWidth <= fb.clientWidth : null,
      };
    }, row(path));
    /** A click on the row's name: its middle can be a button. */
    const select = async (path) => {
      await p.click(row(path), { position: { x: 62, y: 14 } });
      await until((r) => document.querySelector(r)?.classList.contains('sel'), row(path));
    };
    const width = async (w) => {
      await p.evaluate((n) => window.__tlmSettings.set('leftWidth', n), w);
      await wait(150);
    };

    const plain = await parts(BIN);
    check('a row that is not selected shows its badge whole, its name giving way', plain.badge && plain.badgeWhole && plain.inside >= 0 && plain.buttons.length === 0, plain);

    await select(A);
    const a = await parts(A);
    check('at the usual width a checked file open in another tab has both buttons whole, inside the panel', a.check && a.buttons.join() === 'Open,Only this' && a.cutButtons.length === 0 && a.inside >= 0 && !a.sideways, a);
    check('...and its name still reads', a.name >= 38, a);
    await select(BIN);
    const b = await parts(BIN);
    check('so has one with no descriptor: the badge leaves its room to the name and the buttons', b.buttons.join() === 'Open,Only this' && b.cutButtons.length === 0 && b.inside >= 0 && !b.sideways && b.badge === false && b.name > 80, b);
    await width(600);
    const w = await parts(BIN);
    check('with room for all, the badge is there too', w.badge && w.badgeWhole && !w.nameCut && w.inside >= 0, w);

    const out = [];
    for (const n of [200, 215, 230, 250, 270, 285, 300, 330, 400])
      for (const f of [A, BIN, `${DIR}/top.tlm`]) {
        await width(n);
        await select(f);
        const r = await parts(f);
        if (r.inside < 0 || r.sideways || !r.buttons.includes('Open') || r.cutButtons.includes('Open')) out.push({ n, f, ...r });
      }
    check('at any width of the panel nothing runs past its edge, and Open is whole', out.length === 0, out);
    await width(200);
    await select(A);
    check('the narrowest panel keeps Open alone', (await parts(A)).buttons.join() === 'Open', await parts(A));
    await p.click(row(A), { button: 'right' });
    check("...with Open only this in the file's menu", await until(() => !!document.querySelector('.filemenu [data-fm="only"]:not(:disabled)')));
    await p.keyboard.press('Escape');

    await width(300);
    await p.click(`${row(A)} .only`);
    check('Only this opens the file and closes the other tabs', await until((a) => { const t = [...document.querySelectorAll('#wsTabs .wstab')]; return t.length === 1 && t[0].dataset.path === a; }, A), await p.$$eval('#wsTabs .wstab', (t) => t.map((x) => x.dataset.path)));
  },
  { files, launch: null, setupArg: SET, setup: (fake, SET) => ((fake.checkSets = [SET]), (fake.checkOutcomes = { 'RPM below 7500': { verdict: 'fail', runs: [[1, 2]] } })) },
);
