// The panes a tab was left with come back with the session when one plots a derived channel or another file's channel
// (1.0.0's release test, B7: they came back as the first file's starter charts), found by name when the numbers moved.
import { run } from './lib.js';

const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;
const C = `${DIR}/solo.tlm`;
const files = { [A]: {}, [B]: { channels: ['lat', 'lon'], units: ['deg', 'deg'], samples: 20000, rate: 100 }, [C]: {} };

run(
  'layoutreopen',
  async ({ p, check, fake, until, settingsLS }) => {
    const front = (n) => until((n) => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === n, n, 10000);
    const state = () => p.evaluate(() => JSON.stringify([window.__tlmApp.panes(), window.__tlmApp.modes()]));
    const comesBack = (want) => until((w) => JSON.stringify([window.__tlmApp.panes(), window.__tlmApp.modes()]) === w, want, 10000);
    const channels = () => p.$$eval('#explorer .row.chan', (e) => e.map((x) => ({ ch: +x.dataset.ch, name: x.querySelector('.nm').textContent })));
    const derive = async (ch, name) => {
      await p.click(`#explorer .row.chan[data-ch="${ch}"] .nm`);
      await p.click('#exDerive');
      await until(() => !!document.querySelector('#deriveDlg'));
      await p.fill('#deriveDlg [data-r="name"]', name);
      await until(() => !document.querySelector('#deriveDlg [data-ok]').disabled);
      await p.click('#deriveDlg [data-ok]');
      await until(() => !document.querySelector('#deriveDlg'));
      await until((n) => [...document.querySelectorAll('#explorer .row.chan .nm')].some((x) => x.textContent === n), name);
    };
    // lays the tab out, then duplicates pane 3: an edit of the person's, which is what keeps a layout
    const arrange = async (panes) => {
      await p.evaluate((ps) => window.__tlmApp.setPanes(ps), panes);
      await p.click('#stack [data-pane="2"] .phead', { button: 'right' });
      await p.locator('[role=menuitem]', { hasText: /^Duplicate/ }).first().click();
      await until((n) => window.__tlmApp.panes().length === n, panes.length + 1);
    };
    const sessionSaved = (active, others) =>
      until(
        ([dir, active, others]) => {
          const all = { ...JSON.parse(localStorage.getItem('tlmbench.settings') || '{}'), ...JSON.parse(localStorage.getItem('tlmbench.settings.window.main') || '{}') };
          const s = all.sessions?.[dir];
          return s?.active === active && (s.groups?.[active]?.length ?? 0) === others && all.layouts?.[active]?.length === 4;
        },
        [DIR, active, others],
        8000,
      );

    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('#exFolder');

    // one file, a derived channel in a pane
    await p.dblclick(`#explorer .row.file[data-path="${C}"]`);
    await front('solo.tlm');
    await derive(0, 'Mine');
    const mine = (await channels()).find((c) => c.name === 'Mine').ch;
    await arrange([{ channels: [0, mine] }, { channels: [1], mode: 'spectrum' }, { channels: [mine] }]);
    const one = await state();
    check('the layout names the derived channel, and only that', JSON.stringify((await settingsLS()).layoutNames?.[C]) === JSON.stringify({ [mine]: 'Mine' }), (await settingsLS()).layoutNames);
    check('the session is saved', await sessionSaved(C, 0));
    await p.reload();
    await front('solo.tlm');
    check('one file: the panes come back, the derived channel in them', await comesBack(one), [await state(), one]);

    // two files: the second one's channel in a pane, beside a derived channel of the first
    await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
    await front('flight.tlm');
    await derive(1, 'Own');
    await p.evaluate((b) => window.__tlmApp.addToTab(b), B);
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
    const lon = Math.max(...(await channels()).map((c) => c.ch));
    await arrange([{ channels: [0, lon], mode: 'spectrogram', spec: { channel: lon } }, { channels: [lon], mode: 'spectrum' }, { channels: [2] }]);
    const two = await state();
    check('the session is saved with both files', await sessionSaved(A, 1));
    await p.reload();
    await front('flight + gps');
    check("two files: the panes come back, the second file's channel in them", await comesBack(two), [await state(), two]);
    check('...with both files in the tab', (await p.$$('#explorer .row.slot')).length === 2);

    // the recipe deleted meanwhile: its channel goes from the panes, the rest stay, the others under their new numbers
    await p.evaluate(() => sessionStorage.setItem('fake.norecipes', '1'));
    await p.reload();
    await front('flight + gps');
    const gone = JSON.stringify([[[0, lon - 1], [lon - 1], [2], [2]], ['spectrogram', 'spectrum', 'chart', 'chart']]);
    check('a derived channel that is gone moves no other channel', await comesBack(gone), [await state(), gone]);
    check('and a spectrogram still shows the channel picked for it', await until((c) => window.__tlmFake.spectrograms.at(-1)?.channel === c, lon - 1), await fake(() => window.__tlmFake.spectrograms.at(-1)));
  },
  {
    files,
    launch: null,
    // the recipe library survives a reload, as the core's does (until the test deletes it)
    setup: (fake) => {
      const key = 'fake.recipes';
      fake.recipes = sessionStorage.getItem('fake.norecipes') ? [] : JSON.parse(localStorage.getItem(key) || '[]');
      setInterval(() => localStorage.setItem(key, JSON.stringify(fake.recipes)), 50);
    },
    settings: { showStart: false },
  },
);
