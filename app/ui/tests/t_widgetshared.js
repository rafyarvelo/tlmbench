// A code widget from a shared folder: a value card with "Run?" until you trust the folder; the prompt names the widget,
// who shared it and the folder, shows the code, and the answer is kept per folder.
import { run } from './lib.js';

const LEVEL = {
  id: 'sw_levelbar',
  name: 'Level bar (code)',
  shared: '.tlmbench/widgets/level-bar',
  by: 'j.kim',
  // as a folder's widget.js is written by hand: a module (the owner's rc.3 test plan 7.2 hit "Unexpected keyword
  // 'export'" on make.py's); what the editor keeps, a bare object, runs as before
  code: `// build(el, info) once, update(el, x) per frame
export default {
  build(el, info) { el.innerHTML = '<b class="t"></b><i class="n"></i>'; el.querySelector('.n').textContent = info.name; },
  update(el, x) { el.querySelector('.t').textContent = x.txt; },
};
`,
};

run(
  'widgetshared',
  async ({ p, check, until, wait, text, settingsLS }) => {
    await p.focus('#explorer .row.chan[data-ch="0"]');
    await p.keyboard.press('ControlOrMeta+a');
    await p.click('#selBar [data-sel="chart"]');
    const idx = await p.evaluate(() => window.__tlmApp.sel()); // the new pane, below the selected one
    await p.click(`#stack [data-pane="${idx}"] [data-vmenu]`);
    await p.click('.menu [data-vm="gauges"]');
    await until(() => document.querySelectorAll('#stack [data-gw] svg').length >= 3);
    const card = (n) => `#stack [data-gw="${n}"]`;
    await p.hover(card('current_a'));
    await p.click(`${card('current_a')} [data-gwt]`);
    await p.click('.widgetmenu [data-wt="yourlist"]');
    check('a shared widget says where it came from', /Shared in \.tlmbench\/widgets\/level-bar/.test(await p.$eval('.widgetmenu', (e) => e.textContent)));
    await p.click('.widgetmenu [data-wt="sw_levelbar"]');
    check('it waits for your OK and shows the value meanwhile', await until(() => !!document.querySelector('#stack [data-gw="current_a"] [data-trustw]') && /A/.test(document.querySelector('#stack [data-gw="current_a"]').innerText) && /Run\?/.test(document.querySelector('#stack [data-gw="current_a"]').innerText)), await text(card('current_a')));
    check('no frame yet', !(await p.$(`${card('current_a')} iframe`)));
    await p.click(`${card('current_a')} [data-trustw]`);
    check('the prompt names the widget, its sharer and the folder', await until(() => { const t = document.getElementById('trustDlg')?.innerText ?? ''; return /Level bar \(code\) by j\.kim/.test(t) && /\.tlmbench\/widgets\/level-bar/.test(t); }));
    check('and shows the code', await p.$eval('#trustDlg pre', (e) => /build\(el, info\)/.test(e.textContent)));
    await p.click('#trustDlg [data-x]');
    check('keeping value cards leaves it a card', !!(await p.$(`${card('current_a')} [data-trustw]`)) && !((await settingsLS()).trustedWidgetSources ?? []).length);
    await p.click(`${card('current_a')} [data-trustw]`);
    await p.click('#trustDlg [data-trust]');
    check('trusting runs it in a sandboxed frame', await until(() => document.querySelector('#stack [data-gw="current_a"] iframe.gcodefr')?.getAttribute('sandbox') === 'allow-scripts' || null, null, 8000));
    const drawn = async () => {
      const f = p.frames().find((x) => /host\.html/.test(x.url()));
      return f ? f.evaluate(() => [document.querySelector('.n')?.textContent ?? null, document.getElementById('w')?.textContent ?? '']).catch(() => null) : null;
    };
    let shown = null;
    for (let k = 0; k < 50 && shown?.[0] !== 'current_a'; k++) (shown = await drawn()), shown?.[0] !== 'current_a' && (await wait(100));
    check('...and it draws (a module-style widget.js runs, no "Widget error")', shown?.[0] === 'current_a' && !/Widget error/.test(shown[1]), shown);
    check('the folder is remembered', ((await settingsLS()).trustedWidgetSources ?? []).includes('.tlmbench/widgets/level-bar'), (await settingsLS()).trustedWidgetSources);

    // Settings › Run code widgets off (D-gauge-03): trusted code stops, the card stays a value card and nothing asks
    await p.click('#b-settings');
    await p.click('#setPanel [data-sv="all"]');
    await p.click('[data-set="codeWidgets"]');
    await p.click('[data-rail="explorer"]');
    check('with code widgets off the frame is gone and the card says so', await until(() => !document.querySelector('#stack [data-gw="current_a"] iframe') && !!document.querySelector('#stack [data-gw="current_a"] [data-codeoff]')), await text(card('current_a')));
    check('and nothing asks to run it', !(await p.$(`${card('current_a')} [data-trustw]`)));
    check('the setting is saved', (await settingsLS()).codeWidgets === false);
  },
  {
    files: { '/data/flight.tlm': { channels: ['battery_v', 'current_a', 'throttle_pct'], units: ['V', 'A', '%'] } },
    launch: '/data/flight.tlm',
    settings: { customWidgets: [LEVEL], trustedWidgetSources: [] },
  },
);
