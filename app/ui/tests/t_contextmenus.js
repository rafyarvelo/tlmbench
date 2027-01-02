// Right-click menus where the app had none (owner, Nov 28: most of a pane showed the webview's own menu, Reload): a
// chart's plot offers the time under the pointer (cursors, a marker, Fit, Back) and then the pane's menu; another view's
// body the pane's menu; a gauge its widget's menu; a table's column header its ▾ menu; an event its actions. The desktop
// window shows no menu of the webview's own, except in text fields.
import { run } from './lib.js';

run('contextmenus', async ({ p, check, until, fake, plotAt }) => {
  const app = (f, a) => p.evaluate(([f, a]) => window.__tlmApp[f](a), [f, a]);
  const labels = (sel) => p.$$eval(`${sel} .mi`, (e) => e.map((x) => x.textContent.trim()));
  const view = async (i, vm) => {
    await p.hover(`#stack [data-pane="${i}"] .phead`);
    await p.click(`#stack [data-pane="${i}"] [data-vmenu]`);
    await p.click(`.menu [data-vm="${vm}"]`);
  };

  // a chart's plot: the time under the pointer, then the pane's own menu
  const at = await plotAt(0, 0.4);
  await p.mouse.click(at.x, at.y, { button: 'right' });
  check('a chart\'s plot has a menu of its own', await until(() => !!document.querySelector('.panemenu')));
  const items = await labels('.panemenu');
  check('...with the cursors at that time, a marker, Fit and Back', ['Set cursor A here', 'Set cursor B here', 'Marker here', 'Clear cursors', 'Fit', 'Back'].every((t) => items.some((x) => x.startsWith(t))), items);
  check('...and then the pane\'s own items', items.some((x) => /^Close pane/.test(x)) && items.some((x) => /^Split right/.test(x)), items);
  check('...under a heading with the time', /\d\d:\d\d/.test(await p.$eval('.panemenu', (e) => e.querySelector('.mh, [role="presentation"], .heading')?.textContent ?? e.textContent)), await p.$eval('.panemenu', (e) => e.textContent.slice(0, 80)));
  await p.click('.panemenu [data-pc="a"]');
  const view0 = await app('view');
  const want = BigInt(view0.t0) + ((BigInt(view0.t1) - BigInt(view0.t0)) * 40n) / 100n;
  const A = await until(() => window.__tlmApp.cursors().A != null);
  const got = BigInt((await app('cursors')).A ?? 0);
  const span = BigInt(view0.t1) - BigInt(view0.t0);
  check('Set cursor A here puts A at the pointer\'s time', A && (got > want ? got - want : want - got) < span / 50n, [String(got), String(want)]);
  const before = await fake(() => window.__tlmFake.eventSaves.length);
  const at2 = await plotAt(0, 0.6);
  await p.mouse.click(at2.x, at2.y, { button: 'right' });
  await until(() => !!document.querySelector('.panemenu [data-pc="marker"]'));
  await p.click('.panemenu [data-pc="marker"]');
  check('Marker here adds a marker at that time', await until((n) => window.__tlmFake.eventSaves.length > n, before), await fake(() => window.__tlmFake.eventSaves.length));

  // an event's row: show it, edit, delete
  await p.click('[data-rail="events"]');
  await until(() => document.querySelectorAll('#eventsPanel .evitem').length > 0);
  await p.click('#eventsPanel .evitem .ev', { button: 'right' });
  const ev = await labels('.evmenu');
  check('an event\'s right-click: Show on the charts, Edit…, Add a note…, Delete', ev.join('|') === 'Show on the charts|Edit…|Add a note…|Delete', ev);
  await p.click('.evmenu [data-em="edit"]');
  check('...Edit… opens it for editing', await until(() => !!document.querySelector('#eventsPanel [data-evf="name"]')));
  await p.click('#eventsPanel [data-evdone]');
  await p.click('#eventsPanel .evitem .ev', { button: 'right' });
  await p.click('.evmenu [data-em="delete"]');
  check('...Delete removes it', await until(() => document.querySelectorAll('#eventsPanel .evitem').length === 0));
  await p.click('[data-rail="explorer"]');

  // a table's column header: its ▾ menu
  await view(1, 'table');
  await until(() => !!document.querySelector('#stack [data-pane="1"] [data-table] .thtop'));
  await p.locator('#stack [data-pane="1"] [data-table] .thtop', { hasText: 'roll' }).first().click({ button: 'right' });
  check('a table\'s column header: its column menu', await until(() => !!document.querySelector('.colmenu')) && (await labels('.colmenu')).some((x) => /Sort/.test(x)), await labels('.colmenu').catch(() => []));
  await p.keyboard.press('Escape');

  // a gauge: its widget's menu
  await view(1, 'gauges');
  await until(() => document.querySelectorAll('#stack [data-pane="1"] [data-gw]').length > 0);
  await p.click('#stack [data-pane="1"] [data-gw] .gwb', { button: 'right' });
  check('a gauge: its widget\'s menu', await until(() => !!document.querySelector('.widgetmenu')) && (await labels('.widgetmenu')).some((x) => /^Range…/.test(x)), await labels('.widgetmenu').catch(() => []));
  await p.keyboard.press('Escape');

  // another view's body: the pane's menu
  await view(1, 'spectrum');
  await until(() => !!document.querySelector('#stack [data-pane="1"] canvas'));
  await p.click('#stack [data-pane="1"] canvas', { button: 'right' });
  check('a Spectrum pane\'s body: the pane\'s menu, with no cursors (no time there)', await until(() => !!document.querySelector('.panemenu')) && (await labels('.panemenu')).some((x) => /^Close pane/.test(x)) && !(await p.$('.panemenu [data-pc]')), await labels('.panemenu').catch(() => []));
  await p.keyboard.press('Escape');

  // a Spectrogram has a time axis, so its plot has the charts' time menu
  await view(1, 'spectrogram');
  await until(() => !!document.querySelector('#stack [data-pane="1"] .plot'));
  await p.click('#stack [data-pane="1"] .plot', { button: 'right' });
  check('a Spectrogram pane\'s plot: the pane\'s menu, with the cursors', await until(() => !!document.querySelector('.panemenu [data-pc]')), await labels('.panemenu').catch(() => []));
  await p.keyboard.press('Escape');

  // the desktop window: no menu of the webview's own, except in text fields
  const prevented = (sel) => p.evaluate((s) => { const e = new MouseEvent('contextmenu', { bubbles: true, cancelable: true }); document.querySelector(s).dispatchEvent(e); return e.defaultPrevented; }, sel);
  check('elsewhere the webview\'s own menu (Reload) doesn\'t show', (await prevented('#explorer')) && (await prevented('#stack')));
  check('...but a text field keeps its own (cut, copy, paste)', !(await prevented('#explorer input')));
});
