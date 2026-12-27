// Gauges drawn together, from the widget menu: a channel with its target, an X with its Y, channels that differ by a
// number. Each can be taken apart and put together again, also after its partner got a widget of its own; the marks of the
// lowest and highest value come off and back; a range that makes no sense is the automatic one. A status word has a light
// for each bit.
import { run } from './lib.js';

const names = ['motor_rpm', 'motor_rpm_target', 'accel_x', 'accel_y', 'cell_1_v', 'cell_2_v', 'status'];

run(
  'widgetpairs',
  async ({ p, check, until, text, fake }) => {
    await fake(() => (window.__tlmFake.frameValue.status = () => 5));
    await p.focus('#explorer .row.chan[data-ch="0"]');
    await p.keyboard.press('ControlOrMeta+a');
    await p.click('#selBar [data-sel="chart"]');
    const pane = await p.evaluate(() => window.__tlmApp.sel());
    await p.click(`#stack [data-pane="${pane}"] [data-vmenu]`);
    await p.click('.menu [data-vm="gauges"]');
    const now = () => p.$$eval('#stack [data-gw]', (e) => e.map((g) => `${g.dataset.gw}:${g.dataset.gtype}`));
    /** The cards read so: `name` or `name:type`, in order, and the status word last. */
    const shows = (want) =>
      until((w) => {
        const have = [...document.querySelectorAll('#stack [data-gw]')];
        return have.length === w.length && w.every((x, i) => (x.includes(':') ? `${have[i].dataset.gw}:${have[i].dataset.gtype}` : have[i].dataset.gw) === x);
      }, [...want, 'status:flags']);
    const menu = async (name) => {
      await p.hover(`#stack [data-gw="${name}"]`);
      await p.click(`#stack [data-gw="${name}"] [data-gwt]`);
    };
    const choose = async (name, item) => {
      await menu(name);
      const it = p.locator('.widgetmenu .mi', { hasText: item });
      await it.click();
      // a pick closes the menu at once; a click the page never got (once in fifty runs, 52057780817) leaves it open
      if (await until(() => !document.querySelector('.widgetmenu'), null, 2000)) return;
      console.log(`  note: the menu stayed open after a click on ${item}, which is clicked again`);
      await it.click();
    };
    check('a channel and its target, and an X and its Y, share a widget; two of a kind have one each', await shows(['motor_rpm:bullet', 'accel_x:xy', 'cell_1_v', 'cell_2_v']), await now());

    // ----- a channel and its target -----
    await choose('motor_rpm', /^Separate/);
    check('apart, each has its own', await shows(['motor_rpm', 'motor_rpm_target', 'accel_x:xy', 'cell_1_v', 'cell_2_v']), await now());
    await menu('motor_rpm_target');
    await p.click('.widgetmenu [data-wt="tank"]');
    check('...and the target can take another widget', await until(() => document.querySelector('#stack [data-gw="motor_rpm_target"]')?.dataset.gtype === 'tank'), await now());
    await choose('motor_rpm', /^Commanded vs actual, with motor_rpm_target$/);
    check('together again from the menu, whatever the target was drawn as', await shows(['motor_rpm:bullet', 'accel_x:xy', 'cell_1_v', 'cell_2_v']), await now());

    // ----- an X and its Y -----
    await choose('accel_x', /^Separate/);
    check('an XY dot comes apart too', await shows(['motor_rpm:bullet', 'accel_x', 'accel_y', 'cell_1_v', 'cell_2_v']), await now());
    await choose('accel_x', /^XY dot, with accel_y$/);
    check('...and goes back together', await shows(['motor_rpm:bullet', 'accel_x:xy', 'cell_1_v', 'cell_2_v']), await now());

    // ----- channels that differ by a number -----
    await choose('cell_2_v', /^Bar group, with 1 similar$/);
    check('two cells make a bar group when asked', await shows(['motor_rpm:bullet', 'accel_x:xy', 'cell_2_v:group']), await now());
    await menu('cell_2_v');
    const head = await text('.widgetmenu');
    check("...whose menu names both", /cell_1_v \+ cell_2_v/.test(head), head);
    await p.locator('.widgetmenu .mi', { hasText: /^Ungroup/ }).click();
    check('...and come apart', await shows(['motor_rpm:bullet', 'accel_x:xy', 'cell_1_v', 'cell_2_v']), await now());

    // ----- the marks of the lowest and highest value -----
    const card = '#stack [data-gw="cell_1_v"]';
    await menu('cell_1_v');
    await p.click('.widgetmenu [data-wt="bar"]');
    const marks = (n) => until(([c, n]) => document.querySelectorAll(`${c} .ghold`).length === n, [card, n]);
    check('a bar marks the lowest and highest value in view', await marks(2), await p.$$eval(`${card} .ghold`, (e) => e.length));
    await menu('cell_1_v');
    check('...as its menu says', (await p.getAttribute('.widgetmenu [data-wt="hold"]', 'aria-checked')) === 'true');
    await p.click('.widgetmenu [data-wt="hold"]');
    check('unticked, the marks go', await marks(0), await p.$$eval(`${card} .ghold`, (e) => e.length));
    await menu('cell_1_v');
    check('...and the menu says so', (await p.getAttribute('.widgetmenu [data-wt="hold"]', 'aria-checked')) === 'false');
    await p.click('.widgetmenu [data-wt="hold"]');
    check('ticked, they are back', await marks(2), await p.$$eval(`${card} .ghold`, (e) => e.length));

    // ----- a range -----
    const range = async (value, name = 'cell_1_v') => {
      await menu(name);
      await p.click('.widgetmenu [data-wt="range"]');
      await until(() => !!document.querySelector('#askDlg input'));
      await p.fill('#askDlg input', value);
      await p.click('#askDlg [data-ask-ok]');
      await until(() => !document.querySelector('#askDlg'));
      await menu(name);
      const now = (await text('.widgetmenu [data-wt="range"]')).trim();
      await p.keyboard.press('Escape');
      return now;
    };
    let r = await range('0, 5');
    check('a range is kept', r === 'Range… (0, 5)', r);
    r = await range('5, 0');
    check('one that runs backwards is the automatic range', r === 'Range… (automatic)', r);
    r = await range('1 4');
    check('a space between the two will do', r === 'Range… (1, 4)', r);
    r = await range('');
    check('left empty it is automatic again', r === 'Range… (automatic)', r);

    // ----- a status word -----
    await range('0, 15', 'status');
    const lights = () => p.$$eval('#stack [data-gw="status"] circle', (e) => e.map((c) => (c.getAttribute('fill') === 'var(--grid)' ? '0' : '1')).join(''));
    check('a status word up to 15 has four lights', await until(() => document.querySelectorAll('#stack [data-gw="status"] circle').length === 4), await lights());
    check('...lit for the bits of 5', (await lights()) === '1010', await lights());
    check('...with the word in hexadecimal', /0x05/.test(await text('#stack [data-gw="status"]')), await text('#stack [data-gw="status"]'));
  },
  { files: { '/data/drive.tlm': { channels: names, units: ['rpm', 'rpm', 'g', 'g', 'V', 'V', 'bits'] } } },
);
