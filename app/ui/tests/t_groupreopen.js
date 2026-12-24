// A tab of two files with derived channels comes back whole (owner, Dec 3: it came back as "needs a file" and without its
// derived channels). A recipe made from file 2's channels alone is file 2's own, kept in its names, so file 2 has it
// alone too; one reading both files stays file 1's and applies once both files are in. A tab saved as a layout keeps its
// files in the session; Share… carries the recipes its panes plot; Add to this file reaches the file that has the channels.
import { run } from './lib.js';

const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;
const files = { [A]: {}, [B]: { channels: ['lat', 'lon'], units: ['deg', 'deg'], samples: 20000, rate: 100 } };

run(
  'groupreopen',
  async ({ p, check, fake, until, settingsLS }) => {
    const rows = () => p.$$eval('#explorer .row.chan', (e) => e.map((x) => x.querySelector('.nm').textContent));
    const derive = async (chs, name) => {
      await p.click(`#explorer .row.chan[data-ch="${chs[0]}"] .nm`);
      for (const c of chs.slice(1)) await p.click(`#explorer .row.chan[data-ch="${c}"] .nm`, { modifiers: ['ControlOrMeta'] });
      if (chs.length > 1) {
        await p.click(`#explorer .row.chan[data-ch="${chs.at(-1)}"] .nm`, { button: 'right' });
        await p.click('.selmenu [data-sm="derive"]');
      } else await p.click('#exDerive');
      await until(() => !!document.querySelector('#deriveDlg'));
      await p.fill('#deriveDlg [data-r="name"]', name);
      await until(() => !document.querySelector('#deriveDlg [data-ok]').disabled);
      const expr = await p.inputValue('#deriveDlg [data-r="expr"]');
      await p.click('#deriveDlg [data-ok]');
      await until(() => !document.querySelector('#deriveDlg'));
      return expr;
    };
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');
    await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm');
    await p.evaluate((b) => window.__tlmApp.addToTab(b), B);
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);

    // file 2's channel alone: its own recipe, in its own names
    const e1 = await derive([6], 'LatStep');
    check('the dialog names file 2\'s channel as the tab does', e1.includes('"lat·2"'), e1);
    const lib = async () => (await fake(() => window.__tlmFake.recipes)).find((r) => r.name === 'LatStep');
    check('it is kept in file 2\'s names', (await lib())?.expr === e1.replace('"lat·2"', 'lat'), await lib());
    let s = await settingsLS();
    check('it is file 2\'s, not file 1\'s', s.fileRecipes?.[B]?.includes('LatStep') && !s.fileRecipes?.[A]?.includes('LatStep'), s.fileRecipes);
    check('the tab shows it as file 2\'s channel', await until(() => [...document.querySelectorAll('#explorer .row.chan .nm')].some((n) => n.textContent.includes('LatStep'))), await rows());
    // both files: file 1's, applied with the group
    const e2 = await derive([0, 6], 'Offset');
    check('a recipe reading both files keeps the tab\'s names', e2.includes('"lat·2"'), e2);
    s = await settingsLS();
    check('...and is file 1\'s', s.fileRecipes?.[A]?.includes('Offset') && !s.fileRecipes?.[B]?.includes('Offset'), s.fileRecipes);

    // Share… carries the recipes its panes plot
    const ch = await p.$$eval('#explorer .row.chan', (e) => e.filter((x) => x.dataset.derived != null).map((x) => +x.dataset.ch));
    await p.evaluate((ch) => window.__tlmApp.setPanes([{ channels: ch }]), ch);
    const view = await p.evaluate(() => window.__tlmApp.sharedView('Review'));
    check('the shared view carries both recipes', ['LatStep', 'Offset'].every((n) => view.recipes?.some((r) => r.name === n)), view.recipes);

    // the tab becomes a layout tab: the session still has its second file
    await p.evaluate(() => window.__tlmApp.saveAs('Review'));
    check('the session keeps the layout tab\'s second file', await until(([dir, a, b]) => {
      const all = { ...JSON.parse(localStorage.getItem('tlmbench.settings') || '{}'), ...JSON.parse(localStorage.getItem('tlmbench.settings.window.main') || '{}') };
      return all.sessions?.[dir]?.groups?.[a]?.[0]?.path === b && all.sessions[dir].ws?.some((w) => w.name === 'Review');
    }, [DIR, A, B], 8000));

    await fake(() => (window.__tlmFake.derivedApplied = []));
    await p.reload();
    check('the layout tab comes back with both files, no file asked for', await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'Review' && document.querySelectorAll('#explorer .row.slot').length === 2, null, 10000) && !(await p.$('#slotPick')));
    check('both derived channels are back', await until(() => ['LatStep', 'Offset'].every((n) => [...document.querySelectorAll('#explorer .row.chan[data-derived] .nm')].some((x) => x.textContent.includes(n))), null, 8000), await rows());
    const applied = await fake(() => window.__tlmFake.derivedApplied);
    check('file 1\'s recipe was applied with the group, once both files were in', applied.some((d) => d.group != null && d.recipes.includes('Offset')), applied);
    check('the panes still plot them', (await p.evaluate(() => window.__tlmApp.panes()))[0]?.length === 2, await p.evaluate(() => window.__tlmApp.panes()));

    // file 2 alone has its own recipe
    await p.dblclick(`#explorer .row.file[data-path="${B}"]`);
    check('file 2 opened alone has LatStep', await until((b) => (window.__tlmFake.opened.at(-1)?.path === b) && [...document.querySelectorAll('#explorer .row.chan[data-derived] .nm')].some((x) => x.textContent === 'LatStep'), B, 8000), await rows());

    // Add to this file from the Recipes list (on file 2, alone): a recipe of yours, added where it is in front
    await fake(() => window.__tlmFake.recipes.push({ name: 'LonStep', expr: 'delta(lon)', automatic: false }));
    await p.click('#exMore');
    await p.click('.exmenu [data-ex="recipes"]');
    await p.click('#recipesDlg [data-recipe="LonStep"] [data-tofile]');
    check('Add to this file puts it on the file in front', await until((b) => [...document.querySelectorAll('#explorer .row.chan[data-derived] .nm')].some((x) => x.textContent === 'LonStep'), B, 5000) && (await settingsLS()).fileRecipes?.[B]?.includes('LonStep'), [await rows(), (await settingsLS()).fileRecipes]);

    // a folder whose configuration takes a while to read: the tab is back before the recipe library is
    await p.evaluate(() => localStorage.setItem('fake.late', '1'));
    await p.reload();
    await until(() => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((x) => x.textContent === 'Review'), null, 10000);
    await p.click('#wsTabs .wstab .nm:text-is("Review")');
    check('a recipe reading both files applies once the folder is read', await until(() => [...document.querySelectorAll('#explorer .row.chan[data-derived] .nm')].some((x) => x.textContent.includes('Offset')), null, 10000), await rows());
    await p.evaluate(() => localStorage.removeItem('fake.late'));

    // file 2 gone: the tab says so by name and opens with file 1
    await p.evaluate((b) => localStorage.setItem('fake.gone', b), B);
    await p.reload();
    check('a file that is gone is named, and the tab opens with the other', await until(() => /gps\.tlm isn.t where it was/.test(document.querySelector('#note, .note, [data-note]')?.textContent ?? document.body.innerText), null, 10000) && !!(await p.$('#wsTabs .wstab')), await p.evaluate(() => document.body.innerText.match(/.*where it was.*/)?.[0] ?? null));
    // ...and still is once the session's other tabs are tried: gps.tlm's own tab doesn't put a plainer note over it
    await p.waitForTimeout(1500);
    check('...and the note naming it stays', await p.evaluate(() => /gps\.tlm isn.t where it was/.test(document.body.innerText)), await p.evaluate(() => document.body.innerText.match(/.*(isn.t|couldn).*/i)?.[0] ?? null));
    check('no slot picker asks for it while restoring', !(await p.$('#slotPick')));
  },
  {
    files,
    launch: null,
    // the recipe library survives the reload, as the core's does
    setup: (fake) => {
      const key = 'fake.recipes';
      try {
        fake.recipes = JSON.parse(localStorage.getItem(key) || '[]');
      } catch {
        return;
      }
      const gone = localStorage.getItem('fake.gone');
      if (gone) delete fake.files[gone];
      const keep = () => localStorage.setItem(key, JSON.stringify(fake.recipes));
      if (localStorage.getItem('fake.late')) {
        const all = fake.recipes;
        fake.recipes = [];
        fake.slowIf = (cmd) => (cmd === 'config_use' ? (setTimeout(() => (fake.recipes = all), 1500), 1600) : 0);
      } else setInterval(keep, 50);
    },
  },
);
