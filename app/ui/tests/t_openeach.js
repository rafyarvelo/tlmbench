// Open each with layout ▸ on the right-click of several picked files in Explorer (D-ui-92, owner Dec 12): one tab per
// file, each laid out with the saved layout (Open together puts them in one tab); the layouts are listed by name; more
// than 8 files ask first ("Open N tabs?": Cancel opens nothing, Open opens all).
import { run } from './lib.js';

const DIR = '/data/many';
const names = Array.from({ length: 10 }, (_, i) => `r${String(i + 1).padStart(2, '0')}.tlm`);
const files = Object.fromEntries(names.map((n) => [`${DIR}/${n}`, {}]));
const row = (n) => `#explorer .row.file[data-path="${DIR}/${n}"]`;

run(
  'openeach',
  async ({ p, check, fake, until, text }) => {
    const tabs = () => p.$$eval('#wsTabs .wstab', (t) => t.map((x) => `${x.querySelector('.nm')?.textContent}|${x.dataset.tip}`));
    const pick = async (list) => {
      await p.click(row(list[0]));
      for (const n of list.slice(1)) await p.click(row(n), { modifiers: ['ControlOrMeta'] });
    };
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await until(() => document.querySelectorAll('#explorer .row.file').length === 10);

    // three files: the menu, the layouts by name, one tab each
    await pick(names.slice(0, 3));
    await p.click(row(names[1]), { button: 'right' });
    check('the menu of several files has Open each with layout ▸', await until(() => !!document.querySelector('.filemenu [data-fm="many-withlayout"]')), await text('.filemenu'));
    check('...next to Open and Open together', !!(await p.$('.filemenu [data-fm="many-open"]')) && !!(await p.$('.filemenu [data-fm="many-together"]')));
    await p.click('.filemenu [data-fm="many-withlayout"]');
    check('it lists the layout by name', await until(() => !!document.querySelector('.filemenu [data-fmlayout="Review"]')), await text('.filemenu'));
    await p.click('.filemenu [data-fmlayout="Review"]');
    check('one tab per file', await until(() => document.querySelectorAll('#wsTabs .wstab').length === 3, null, 8000), await tabs());
    const t = await tabs();
    check('...each named for the layout and on its own file', names.slice(0, 3).every((n) => t.some((x) => x.startsWith('Review|') && x.includes(n))), t);
    // owner's 15.11/15.15 (Dec 14): nothing told those tabs apart; each says its file, and its tooltip (never retired) the path
    const marks = await p.$$eval('#wsTabs .wstab', (e) => e.map((x) => [x.querySelector('[data-wsfile]')?.textContent ?? '', x.dataset.tip, x.hasAttribute('data-tip-always')]));
    check('...each tab shows its file after the layout, and keeps its path as a tooltip', names.slice(0, 3).every((n) => marks.some(([f, tip, always]) => f === `· ${n}` && tip.endsWith(n) && always)), marks);
    // the layout's name leads (owner, Dec 15: the file's name overpowered it): the file's is regular and smaller, and
    // gives up its room first, so a long file name never cuts the layout's
    const look = await p.$eval('#wsTabs .wstab[aria-selected=true]', (t) => {
      const f = t.querySelector('[data-wsfile]'), n = t.querySelector('.nm');
      if (!f || !n) return null;
      f.textContent = '· ' + 'a-very-long-recording-name-'.repeat(6) + '.csv';
      const cf = getComputedStyle(f), cn = getComputedStyle(n);
      return { fw: cf.fontWeight, fs: cf.fontSize, nw: cn.fontWeight, nameCut: n.scrollWidth > n.clientWidth + 1, fileCut: f.scrollWidth > f.clientWidth + 1 };
    });
    check("...the layout's name leads: the file's is regular and smaller, and a long one is cut before the layout's", look && Number(look.fw) < Number(look.nw) && look.fs === '11.5px' && !look.nameCut && look.fileCut, look);
    check("...with the layout's pane", (await p.evaluate(() => window.__tlmApp.panes())).length === 1, await p.evaluate(() => window.__tlmApp.panes()));
    check('the selection is cleared', !(await p.isVisible('#fileSelBar')));
    check('no question for three files', (await fake(() => window.__tlmFake.asked)) == null);

    // ten files ask first
    await pick(names);
    await p.click(row(names[4]), { button: 'right' });
    await p.click('.filemenu [data-fm="many-withlayout"]');
    await fake(() => ((window.__tlmFake.answer = false), (window.__tlmFake.asked = null)));
    await p.click('.filemenu [data-fmlayout="Review"]');
    check('ten files ask "Open 10 tabs?"', await until(() => /10 files/.test(window.__tlmFake.asked ?? ''), null, 3000), await fake(() => window.__tlmFake.asked));
    await p.waitForTimeout(500);
    check('Cancel opens nothing', (await tabs()).length === 3, await tabs());
    await pick(names);
    await p.click(row(names[4]), { button: 'right' });
    await p.click('.filemenu [data-fm="many-withlayout"]');
    await fake(() => ((window.__tlmFake.answer = true), (window.__tlmFake.asked = null)));
    await p.click('.filemenu [data-fmlayout="Review"]');
    check('Open opens all of them', await until(() => document.querySelectorAll('#wsTabs .wstab').length === 10, null, 15000), (await tabs()).length);
    await p.waitForTimeout(500);
    check('...one each: a file that has the layout already is not opened twice', (await tabs()).length === 10, (await tabs()).length);
  },
  { files, launch: null, settings: { workspaces: [{ schema: 1, name: 'Review', panes: [{ channels: ['accel_x'] }] }] } },
);
