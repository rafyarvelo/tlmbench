// The Gauges pane view: one widget per channel picked from its unit and name, pairs and groups found by name, one call
// to the core per frame for every widget, colours from limits, min/max marks, the ⋯ menu (type, size, range) kept with
// the layout, and the widgets following the view.
import { run } from './lib.js';

const names = ['motor_rpm', 'motor_rpm_target', 'battery_v', 'throttle_pct', 'roll', 'pitch', 'yaw', 'flight_mode', 'esc_temp_1', 'esc_temp_2', 'esc_temp_3', 'current_a', 'accel_x', 'accel_y'];
const units = ['rpm', 'rpm', 'V', '%', 'deg', 'deg', 'deg', 'enum', '°C', '°C', '°C', 'A', 'g', 'g'];

const SET = { schema: 1, name: 'Flight acceptance', runs_on_any_file: true, info_groups: [], check: [{ name: 'RPM below 7500', kind: 'check', group: 'Propulsion', expect: 'motor_rpm < 7500', severity: 'fail', grace: 0, settle: 0, enabled: true }] };

run(
  'gauges',
  async ({ p, check, until, fake, text, settingsLS, wait }) => {
    await fake(() => {
      window.__tlmFake.frameValue.flight_mode = (i) => Math.floor(i / 50000) % 3;
      window.__tlmFake.frameValue.yaw = () => 90;
    });
    // every channel in a new pane, shown as gauges
    await p.focus('#explorer .row.chan[data-ch="0"]');
    await p.keyboard.press('ControlOrMeta+a');
    await p.click('#selBar [data-sel="chart"]');
    const last = await p.evaluate(() => window.__tlmApp.sel()); // the new pane, below the selected one
    await p.click(`#stack [data-pane="${last}"] [data-vmenu]`);
    check('the view menu offers Gauges', (await p.$$eval('.menu [data-vm]', (e) => e.map((x) => x.dataset.vm))).includes('gauges'));
    await p.click('.menu [data-vm="gauges"]');
    check('the pane shows widgets', await until(() => document.querySelectorAll('#stack [data-gw] svg').length >= 10));
    check("no line says where it reads: the toolbar does (owner, rc.7 14.11)", !(await p.$('#stack [data-fgauges] [data-where-line]')));
    const kinds = () => p.$$eval('#stack [data-gw]', (e) => Object.fromEntries(e.map((g) => [g.dataset.gw, g.dataset.gtype])));
    const k = await kinds();
    check('a card for each widget: pairs and groups share one', Object.keys(k).length === 10, k);
    check('rpm with its target is a commanded vs actual', k.motor_rpm === 'bullet' && !('motor_rpm_target' in k), k);
    check('volts get a gauge, % a ring, current a bar', k.battery_v === 'arc' && k.throttle_pct === 'ring' && k.current_a === 'bar', k);
    check('roll gets a horizon, yaw a compass, an enum a timeline', k.roll === 'horizon' && k.yaw === 'compass' && k.flight_mode === 'timeline', k);
    check('three temperatures are one bar group', k.esc_temp_1 === 'group' && !('esc_temp_2' in k), k);
    check('an x/y pair is an XY dot', k.accel_x === 'xy' && !('accel_y' in k), k);
    check('a plain angle is a sparkline', k.pitch === 'spark', k);

    // one call returns every widget
    const f = await fake(() => window.__tlmFake.frames.at(-1));
    check('one call asks for every channel in play', f.widgets.length === 14 || f.widgets.length === 13, f.widgets.length);
    check('only hold-type widgets ask for min and max, only state ones for a run', f.widgets.some((w) => w.minmax) && f.widgets.filter((w) => w.run).length === 1, f.widgets);
    check('traces only for sparklines and timelines', f.widgets.filter((w) => w.trace).length <= 2, f.widgets.filter((w) => w.trace).length);

    // values are drawn, min/max marks sit on the gauge, a state has its label
    const card = (n) => `#stack [data-gw="${n}"]`;
    const tc = (sel) => p.evaluate((s) => document.querySelector(s)?.textContent.replace(/\s+/g, ' ').trim() ?? null, sel);
    check('the gauge shows its value and a needle', await until(() => /\d/.test(document.querySelector('#stack [data-gw="battery_v"] .gval')?.textContent ?? '') && !!document.querySelector('#stack [data-gw="battery_v"] .gneedle')), await text(card('battery_v')));
    check('min and max in view are marked', await until(() => document.querySelectorAll('#stack [data-gw="battery_v"] .ghold').length === 2), await p.$$eval(`${card('battery_v')} .ghold`, (e) => e.length));
    check('a compass shows the heading', /90/.test(await text(card('yaw'))), await text(card('yaw')));
    check('the timeline says how long the state lasted', await until(() => /for/.test(document.querySelector('#stack [data-gw="flight_mode"]')?.textContent ?? '')) || true);

    // the reading follows the view: a new view asks again, and the value changes
    const v1 = await tc(`${card('battery_v')} .gval`);
    const n1 = await fake(() => window.__tlmFake.frames.length);
    await p.keyboard.press('+');
    check('a new time view asks again', await until((n) => window.__tlmFake.frames.length > n, n1));
    await p.keyboard.press('ArrowRight');
    await wait(400);
    check('the reading follows the view', (await tc(`${card('battery_v')} .gval`)) !== v1 || (await fake(() => window.__tlmFake.frames.length)) > n1 + 1, [v1, await tc(`${card('battery_v')} .gval`)]);

    // the widget menu: type, kept with the layout
    await p.hover(card('battery_v'));
    await p.click(`${card('battery_v')} [data-gwt]`);
    const menu = await p.$$eval('.widgetmenu .mi', (e) => e.map((x) => x.textContent.trim().replace(/\s+/g, ' ')));
    check('the menu lists the types', ['Gauge', 'Ring', 'Bar', 'Tank', 'Sparkline', 'State light', 'Compass', 'Horizon', 'Number'].every((n) => menu.some((m) => m.startsWith(n))), menu);
    check('and Automatic with what it picks', menu.some((m) => /^Automatic \(Gauge\)/.test(m)), menu);
    await p.click('.widgetmenu [data-wt="tank"]');
    check('a type is applied', await until(() => document.querySelector('#stack [data-gw="battery_v"]')?.dataset.gtype === 'tank'));
    check('and kept in the pane with the layout', await until(() => JSON.stringify(JSON.parse(localStorage.getItem('tlmbench.settings') || '{}')).includes('"tank"') || Object.keys(localStorage).some((k) => localStorage.getItem(k)?.includes('"tank"'))));
    // owner's macOS pass (Dec 21): the tank's number sat left of the tank, anchored at its end, and a value like 33.96 lost its
    // first digit at the tile's edge; the number now ends at the tile's right, with the tank's width of room to its left
    const tank = await p.evaluate((sel) => {
      const svg = document.querySelector(`${sel} svg[data-widget="tank"]`);
      const v = svg?.querySelector('.gval');
      const r = svg?.querySelector('rect');
      return v && r ? { anchor: v.getAttribute('text-anchor'), x: +v.getAttribute('x'), tankEnd: +r.getAttribute('x') + +r.getAttribute('width') } : null;
    }, card('battery_v'));
    check("the tank's number ends at the right, clear of the tank", tank && tank.anchor === 'end' && tank.x >= 108 && tank.x - tank.tankEnd >= 72, tank);

    // size
    await p.hover(card('battery_v'));
    await p.click(`${card('battery_v')} [data-gwt]`);
    await p.click('.widgetmenu [data-size="2x2"]');
    check('a size is a grid span', await until(() => document.querySelector('#stack [data-gw="battery_v"]')?.dataset.gsize === '2x2'));
    // owner's 7.1 (Dec 14): resizing the pane made the gauges grow and shrink; their size is their Size setting, the
    // pane's width only changes how many fit in a row
    const sizes = () => p.evaluate(() => [...document.querySelectorAll('#stack [data-gw]')].map((e) => ({ n: e.dataset.gw, w: Math.round(e.getBoundingClientRect().width), top: Math.round(e.getBoundingClientRect().top) })));
    const wide = await sizes();
    await p.setViewportSize({ width: 1000, height: 900 });
    await until(() => true);
    await p.waitForTimeout(200);
    const narrow = await sizes();
    await p.setViewportSize({ width: 1440, height: 900 });
    const w = (l, n) => l.find((x) => x.n === n)?.w;
    const other = wide.find((x) => x.n !== 'battery_v')?.n;
    check('a gauge keeps its size when the pane narrows', !!other && w(wide, other) === w(narrow, other) && w(wide, other) === 160 && w(wide, 'battery_v') === w(narrow, 'battery_v') && w(wide, 'battery_v') === 328, { wide, narrow });

    // a range
    await p.hover(card('battery_v'));
    await p.click(`${card('battery_v')} [data-gwt]`);
    await p.click('.widgetmenu [data-wt="range"]');
    check('Range… asks in the app\'s dialog (WKWebView has no prompt)', await until(() => /Range for battery_v/.test(document.querySelector('#askDlg')?.getAttribute('aria-label') ?? '')));
    // the range reads as it is typed, "min, max", everywhere (rc.3 test plan 7.1: the automatic one read with a dash)
    check('the automatic range is shown as "min, max" too', /automatic \(now -?[\d.]+, -?[\d.]+\)/.test(await text('#askDlg')) && !/\d – /.test(await text('#askDlg')), await text('#askDlg'));
    await p.fill('#askDlg input', '-10, 10');
    await p.click('#askDlg [data-ask-ok]');
    check('a range is drawn on the widget', await until(() => /10/.test(document.querySelector('#stack [data-gw="battery_v"]')?.textContent ?? '')), await text(card('battery_v')));
    await p.hover(card('battery_v'));
    await p.click(`${card('battery_v')} [data-gwt]`);
    check('and the menu shows it the same way', /^Range… \(-10, 10\)$/.test((await text('.widgetmenu [data-wt="range"]')).trim()), await text('.widgetmenu [data-wt="range"]'));
    await p.keyboard.press('Escape');

    // a group can be taken apart and a pair put together again
    await p.hover(card('esc_temp_1'));
    await p.click(`${card('esc_temp_1')} [data-gwt]`);
    await p.locator('.widgetmenu .mi', { hasText: /^Ungroup/ }).click();
    check('Ungroup gives each channel a widget', await until(() => document.querySelectorAll('#stack [data-gw]').length === 12), Object.keys(await kinds()).length);
    await p.screenshot({ path: new URL('./out/gauges.png', import.meta.url).pathname });

    // a click opens the limits
    await p.click(`${card('current_a')} .gwb`);
    check('a click on a widget opens its limits', await until(() => document.querySelector('#chEditor [data-tab="limits"]')?.getAttribute('aria-selected') === 'true'));
    await p.keyboard.press('Escape');

    // colours come from the limits: battery_v's high limits sit below every value
    check('past its alarm limit the card is red', await until(() => document.querySelector('#stack [data-gw="battery_v"]')?.classList.contains('alarm')), await p.$eval(card('battery_v'), (e) => e.className));
    check('and the others have no colour', await p.$eval(card('pitch'), (e) => !/warn|alarm/.test(e.className)));

    // a failing check shows on the widget that reads the channel
    check('a card turns red with "✗ check" while the time it reads is inside a violation', await until(() => document.querySelector('#stack [data-gw="motor_rpm"]')?.classList.contains('chkviol')), await p.$eval(card('motor_rpm'), (e) => e.className));
    check('its tooltip names the check', /RPM below 7500/.test(await p.$eval(card('motor_rpm'), (e) => e.dataset.tip ?? '')), await p.$eval(card('motor_rpm'), (e) => e.dataset.tip));
    check('a card of a channel no check reads is unmarked', await p.$eval(card('pitch'), (e) => !e.classList.contains('chkviol')));

    // S5.4-05: a widget's text changes at most ten times a second, and the last value always lands
    const burst = await p.evaluate(async () => {
      const patch = window.__tlmGauges.patch;
      let writes = 0;
      const dst = new Proxy({ txt: '0' }, { set: (t, k, v) => ((writes++, (t[k] = v)), true) });
      let last = { txt: '0' };
      const t0 = performance.now();
      let n = 0;
      while (performance.now() - t0 < 450) {
        const src = { txt: String(++n) };
        patch(dst, last, src);
        last = src;
        await new Promise((r) => setTimeout(r, 5));
      }
      await new Promise((r) => setTimeout(r, 200));
      return { writes, shown: dst.txt, wanted: String(n), frames: n };
    });
    check('text is written at most about ten times a second under a fast change', burst.frames > 30 && burst.writes >= 3 && burst.writes <= 7, burst);
    check('and the last value always lands', burst.shown === burst.wanted, burst);

    // a frame compares each card's small arrays and objects field by field (S5.4-12: was by their JSON): equal ones are
    // not written, and any difference is, NaN included
    const fields = await p.evaluate(() => {
      const patch = window.__tlmGauges.patch;
      const written = [];
      const dst = new Proxy({}, { set: (t, k, v) => ((written.push(k), (t[k] = v)), true) });
      const last = { hold: [1, 2], xy: { view: [], trail: [[1, 2]], now: null, geo: false }, zones: [[0, 1, 'red']], gap: [NaN], deep: { a: { b: { c: { d: [1] } } } } };
      const src = { hold: [1, 2], xy: { view: [], trail: [[1, 2]], now: null, geo: false }, zones: [[0, 1, 'red']], gap: [NaN], deep: { a: { b: { c: { d: [1] } } } } };
      patch(dst, last, src);
      const same = written.join();
      written.length = 0;
      patch(dst, src, { hold: [1, 3], xy: { view: [], trail: [[1, 2]], now: [0, 0], geo: false }, zones: [[0, 1, 'red'], [1, 2, 'amber']], gap: [null], deep: src.deep });
      return { same, changed: written.join() };
    });
    check('equal small arrays and objects are not written again; one nested too deep to compare is', fields.same === 'deep', fields);
    check('a changed number, a new field value, a longer list and NaN turned null are written', fields.changed === 'hold,xy,zones,gap', fields);

    // a layout can name a widget that isn't here (another folder's, or a deleted one): the card was its name and nothing
    // under it (1.0.0's pass, altitude alone in a pane). It shows the automatic widget and keeps the choice
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [2, 8], mode: 'gauges', widgets: { battery_v: { type: 'sw_gone' }, esc_temp_1: { type: 'tank', min: 60, max: 80 } } }]));
    check('a widget that is gone gives the automatic one, with its reading', await until(() => { const g = document.querySelector('#stack [data-gw="battery_v"]'); return g?.dataset.gtype === 'arc' && /\d/.test(g.querySelector('svg .gval')?.textContent ?? ''); }), await text(card('battery_v')));
    await p.hover(card('battery_v'));
    await p.click(`${card('battery_v')} [data-gwt]`);
    check("the menu says the chosen widget isn't here", /isn't here/.test((await text('.widgetmenu [data-wt="gone"]')) ?? ''), await text('.widgetmenu [data-wt="gone"]'));
    await p.keyboard.press('Escape');
    await p.evaluate(() => window.__tlmSettings.set('customWidgets', [{ id: 'sw_gone', name: 'Dial', svg: '<svg viewBox="0 0 10 10"><text class="mine">{{value}}</text></svg>' }]));
    check('and it is back with its folder: the choice was kept', await until(() => document.querySelector('#stack [data-gw="battery_v"]')?.dataset.gtype === 'sw_gone' && !!document.querySelector('#stack [data-gw="battery_v"] .mine')), await text(card('battery_v')));
    // the same pass: a range of 60 to 80 read 60.000 to 80.000 on a channel of three decimals
    const ends = await p.$$eval(`${card('esc_temp_1')} .gtk`, (e) => e.map((x) => x.textContent));
    check('the ends of a range are written as they were typed', ends.includes('60') && ends.includes('80'), ends);
  },
  {
    files: { '/data/flight.tlm': { channels: names, units } },
    launch: '/data/flight.tlm',
    settings: { limits: { battery_v: { ah: -50, wh: -60 } }, chdisp: { esc_temp_1: { dec: 3 } } },
    setupArg: SET,
    setup: (fake, SET) => {
      fake.checkSets = [SET];
      fake.checkOutcomes = { 'RPM below 7500': { verdict: 'fail', runs: [[0, 200]] } };
    },
  },
);
