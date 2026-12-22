// Rules & checks: the rail panel lists the sets that run on the open file (sets, groups, rows with verdicts), rolls up
// worst first, collapses info-only groups, steps through violations (▲ ▼), selects rows, marks failing channels (Explorer,
// chips) and files (Explorer, tab) and makes read-only Check failed events; the editor changes a row (Lists and ƒ with
// autocomplete), previews it on the open file and saves; Add check… and Mark when… start a row from a channel.
import { run } from './lib.js';

const SET = {
  schema: 1,
  name: 'Flight acceptance',
  runs_on_any_file: true,
  info_groups: ['Environment'],
  check: [
    { name: 'RPM below 7500 in Mission', kind: 'check', group: 'Propulsion', expect: 'motor_rpm < 7500', when: "flight_mode == 'Mission'", severity: 'fail', grace: 0.5, settle: 0, enabled: true },
    { name: 'Battery above 21 V', kind: 'check', group: 'Power', expect: 'battery_v > 21', severity: 'fail', grace: 1, settle: 0, enabled: true },
    { name: 'Peak current under 40 A', kind: 'check', group: 'Power', expect: 'max(motor_rpm) - min(motor_rpm) < 9000', severity: 'warn', grace: 0, settle: 0, enabled: true },
    { name: 'Air temperature under 30 °C', kind: 'check', group: 'Environment', expect: 'battery_v < 30', severity: 'fail', grace: 0, settle: 0, enabled: true },
  ],
};
const RULES = {
  schema: 1,
  name: 'Event rules',
  runs_on_any_file: true,
  info_groups: [],
  check: [
    { name: 'Shock', kind: 'rule', group: 'Alarm', expect: 'abs(motor_rpm) > 1.6', category: 'alarm', severity: 'fail', grace: 0, settle: 0, enabled: true },
    { name: 'ESC hot', kind: 'rule', group: 'Alarm', expect: 'past_warn(battery_v)', category: 'alarm', severity: 'fail', grace: 5, settle: 0, enabled: true },
    { name: 'Low battery', kind: 'rule', group: 'Data quality', expect: 'battery_v < 22.4', category: 'quality', severity: 'fail', grace: 5, settle: 0, enabled: false },
  ],
};

// a set with a group no check of which can run on the file (D-check-03)
const PARTIAL = {
  schema: 1,
  name: 'Weather station',
  runs_on_any_file: true,
  info_groups: [],
  check: [
    { name: 'Satellites above 6', kind: 'check', group: 'GPS', expect: 'gps_sats > 6', severity: 'fail', grace: 0, settle: 0, enabled: true },
    { name: 'Pressure above 900', kind: 'check', group: 'Weather', expect: 'pressure > 900', severity: 'fail', grace: 0, settle: 0, enabled: true },
    { name: 'Wind below 20', kind: 'check', group: 'Weather', expect: 'wind < 20', severity: 'fail', grace: 0, settle: 0, enabled: true },
  ],
};

run(
  'checks',
  async ({ p, check, text, until, fake, wait, settingsLS }) => {
    const rail = (n) => p.click(`[data-rail="${n}"]`);
    const body = () => text('#checksBody');
    const view = () => p.evaluate(() => window.__tlmApp.view().t0);
    await rail('checks');
    check('the Rules & checks panel opens from the rail', await until(() => !!document.querySelector('#checksBody')));
    // D-check-03: the group where nothing can run is one folded line, not a group
    check('a group no check of which can run is folded into one line', await until(() => /2 checks can't run here/.test(document.querySelector('[data-cset="Weather station"]')?.textContent ?? '')), await text('[data-cset="Weather station"]'));
    check('the group is not listed', !(await p.$('[data-cset="Weather station"] [data-cgrp="Weather"]')) && !!(await p.$('[data-cset="Weather station"] [data-cgrp="GPS"]')));
    await p.click('[data-cfold="Weather station"]');
    check('the line opens the group', await until(() => !!document.querySelector('[data-cset="Weather station"] [data-cgrp="Weather"]')));
    await p.click('[data-cfold="Weather station"]');
    check('it is called Rules & checks', /rules & checks/i.test(await text('#checksPanel .phd')), await text('#checksPanel .phd'));
    check('the sets that run on the file are listed', await until(() => /Flight acceptance/.test(document.querySelector('#checksBody').innerText) && /Event rules/.test(document.querySelector('#checksBody').innerText)), await body());
    const asked = await fake(() => window.__tlmFake.checkRuns.at(-1));
    check('the core was asked to run both sets on the open file', asked.path === '/data/flight.tlm' && asked.sets.includes('Flight acceptance') && asked.sets.includes('Event rules'), asked);

    // roll-up
    const t = await body();
    const grp = await p.$$eval('#checksBody .cgrp', (e) => e.map((x) => x.textContent.replace(/\s+/g, ' ').trim()));
    check('Power: one warned, none failed', grp.some((g) => /Power/.test(g) && /1 warning/.test(g) && !/failed/.test(g)), grp);
    check('Propulsion fails', grp.some((g) => /Propulsion/.test(g) && /1 of 1 failed/.test(g)), grp);
    check('an info-only group is marked and collapsed', grp.some((g) => /Environment.*info only/.test(g)) && !/Air temperature/.test(t), grp);
    check('rule groups count their events, with no pass/fail', grp.some((g) => /Alarm/.test(g) && /\d+ events?/.test(g) && !/failed/.test(g)), grp);
    check('the set says what failed, leaving out info-only groups', /Flight acceptance\s*✗\s*1 failed, 1 warning/.test(t), t);

    // badges and marks
    const cn = (sel) => p.evaluate((s) => document.querySelector(s)?.dataset.cn ?? null, sel);
    check('tab badge counts what failed', /✗ 1/.test((await cn('#wsTabs .wstab [data-chkfile]')) ?? ''), await cn('#wsTabs .wstab [data-chkfile]'));
    await rail('explorer');
    check('Explorer shows the same badge on the file', /✗ 1/.test((await cn('#explorer [data-chkfile]')) ?? ''), await cn('#explorer [data-chkfile]'));
    check('the file name keeps its own text', await p.evaluate(() => /^flight\.tlm$/.test(document.querySelector('#wsTabs .wstab .nm').innerText)));
    check('Explorer marks channels used by a failing check', await until(() => !!document.querySelector('#explorer .row.chan [data-chkdot]')));
    check('chips of failing channels are marked', await until(() => !!document.querySelector('#stack .chip [data-chkdot]')));

    // a badge on a tab that isn't in front shows that tab first, so the panel is about its file (owner, testing rc.8)
    await p.evaluate(() => window.__tlmApp.openPaths(['/data/other.tlm']));
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'other.tlm');
    await rail('explorer');
    await p.click('#wsTabs .wstab:has(.nm:text-is("flight.tlm")) [data-chkfile]');
    check("a tab's badge brings its tab to the front", await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm'), await p.$eval('#wsTabs [aria-selected=true] .nm', (e) => e.textContent));
    check('...and opens Rules & checks on its file', await until(() => !!document.querySelector('#checksBody')) && /Flight acceptance/.test(await body()), await body());

    // Check events
    await rail('events');
    const sum = await until(() => document.querySelector('#evSum')?.textContent.includes('from checks') && document.querySelector('#evSum').textContent, null, 5000);
    check('failures become Check failed events, read-only, next to rule events', /3 from checks/.test(sum) && /from rules/.test(sum), sum);
    check('with their own category', await p.evaluate(() => [...document.querySelectorAll('#eventsPanel .ev')].some((e) => /RPM below 7500/.test(e.textContent))));
    check('no markers or ranges of yours were saved for them', (await fake(() => window.__tlmFake.eventSaves.length)) === 0);
    await rail('checks');

    // stepping
    const row = (n) => p.locator('#checksBody .crow', { hasText: n }).first();
    const v0 = await view();
    await row('RPM below 7500').click({ position: { x: 40, y: 8 } });
    check('clicking a failing check goes to its first violation', await until((a) => window.__tlmApp.view().t0 !== a, v0, 4000));
    await wait(900);
    const v1 = await view();
    await row('RPM below 7500').hover();
    await row('RPM below 7500').locator('[data-cnext]').click();
    check('▼ steps to the next one', await until((a) => window.__tlmApp.view().t0 !== a, v1, 4000));
    await wait(900);
    const v2 = await view();
    await row('RPM below 7500').locator('[data-cprev]').click();
    check('▲ steps back to the one before', await until((a) => window.__tlmApp.view().t0 === a, v1, 4000), [v1, v2, await view()]);
    // a failed summary (one number) goes to where it comes from, with no ▲ ▼ (owner, Dec 17: max and min did nothing)
    const v3 = await view();
    await row('Peak current under 40 A').click({ position: { x: 40, y: 8 } });
    check('clicking a failed max goes to its sample', await until((a) => window.__tlmApp.view().t0 !== a, v3, 4000), [v3, await view()]);
    check('...and its result says where, with no ▲ ▼', /max 9500 \(limit 9000\) at /.test(await row('Peak current under 40 A').innerText()) && !(await row('Peak current under 40 A').locator('[data-cnext]').count()), await row('Peak current under 40 A').innerText());
    await row('RPM below 7500').click({ position: { x: 40, y: 8 } });

    // selecting
    const selN = () => p.evaluate(() => document.querySelectorAll('#checksBody .crow.sel').length);
    check('the row is selected', (await selN()) === 1);
    // a second click goes there again and keeps it selected (owner's 1.0.0 pass: it deselected)
    await wait(900);
    const vs = await view();
    await row('RPM below 7500').hover();
    await row('RPM below 7500').locator('[data-cnext]').click();
    await until((a) => window.__tlmApp.view().t0 !== a, vs, 4000);
    await wait(900);
    await row('RPM below 7500').click({ position: { x: 40, y: 8 } });
    check('a second click goes to its first violation again', await until((a) => window.__tlmApp.view().t0 === a, vs, 4000), [vs, await view()]);
    check('...and keeps it selected', (await selN()) === 1);
    // one violation: nothing to step through (owner's 1.0.0 pass: Battery above 12 V showed ▲ ▼)
    await row('ESC hot').hover();
    check('a row with one violation has no ▲ ▼', !(await row('ESC hot').locator('[data-cnext]').count()) && (await row('RPM below 7500').locator('[data-cnext]').count()) === 1);
    await p.keyboard.press('Escape');
    await row('RPM below 7500').click({ position: { x: 40, y: 8 } });
    await p.keyboard.press('Escape');
    check('Esc deselects', (await selN()) === 0);
    await row('RPM below 7500').click({ position: { x: 40, y: 8 } });
    await p.click('#checksBody .cknote, #checksBody .ckbar', { position: { x: 4, y: 4 } }).catch(() => {});
    check('a click on empty space in the panel deselects', (await selN()) === 0);
    const tip = await row('RPM below 7500').getAttribute('data-tip');
    check('the tooltip says what it expects, when, and which channels', /Expect motor_rpm < 7500/.test(tip) && /when flight_mode == 'Mission'/.test(tip) && /channels: motor_rpm/.test(tip), tip);
    await row('RPM below 7500').hover();
    await row('RPM below 7500').locator('[data-cchan]').click();
    const items = await p.$$eval('.chmenu .mi', (e) => e.map((x) => x.textContent));
    check("a row's channels button offers a new chart, the selected pane, a new table", items.some((x) => /in a new chart$/.test(x)) && items.some((x) => /to the selected pane/.test(x)) && items.some((x) => /in a new table/.test(x)), items);
    await p.keyboard.press('Escape');
    await row('RPM below 7500').click({ button: 'right', position: { x: 40, y: 8 } });
    const ctx = await p.$$eval('.chmenu .mi', (e) => e.map((x) => x.textContent));
    check('right-click has the same actions and Edit', ctx.some((x) => /Edit this check/.test(x)) && ctx.some((x) => /Select|Deselect/.test(x)), ctx);
    await p.keyboard.press('Escape');

    // the editor
    await p.click('#checksBody [data-cedit="Flight acceptance"]');
    check('the editor lists the checks and where the set runs', await until(() => document.querySelectorAll('#recDlg .ckrow').length === 4 && /every file with these channels/i.test(document.querySelector('#recDlg .ckatt').textContent)));
    const r2 = '#recDlg .ckrow[data-k="1"]';
    check('simple checks open as lists', (await p.inputValue(`${r2} [data-xp="ch"]`)) === 'battery_v' && (await p.inputValue(`${r2} input[data-xp="v"]`)) === '21');
    check('complex ones open as an expression', await p.evaluate(() => !!document.querySelector('#recDlg .ckrow[data-k="2"] [data-xt="expect"]')));
    check('each row previews on the open file', await until(() => /On flight\.tlm: /.test(document.querySelector('#recDlg .ckrow[data-k="1"] [data-kp]').textContent), null, 6000));
    const n0 = await fake(() => window.__tlmFake.checkPreviews.length);
    await p.fill(`${r2} input[data-xp="v"]`, '23');
    await p.dispatchEvent(`${r2} input[data-xp="v"]`, 'change');
    check('changing a value previews again', await until((n) => window.__tlmFake.checkPreviews.length > n, n0, 6000));
    // an earlier debounced preview can land after the change's: wait for the newest one
    check('with the new expression', await until(() => window.__tlmFake.checkPreviews.at(-1)?.expect === 'battery_v > 23', null, 6000), await fake(() => window.__tlmFake.checkPreviews.slice(-3).map((x) => x.expect)));
    // Set as limit (owner, Nov 28): a simple check's number becomes the channel's limit, alarm for Fail and warn for Warn
    check('a simple check offers Set as limit; one written as an expression of more does not', !!(await p.$(`${r2} [data-ksetlim]`)) && !(await p.$('#recDlg .ckrow[data-k="2"] [data-ksetlim]')));
    await p.click(`${r2} [data-ksetlim]`);
    check('Set as limit on "battery_v > 23" (Fail) makes 23 its low alarm limit', JSON.stringify((await settingsLS()).limits?.battery_v) === JSON.stringify({ al: 23 }), (await settingsLS()).limits);
    check('...and says so in the row', /Limit set\. battery_v: alarm ≤ 23(?! ·)/.test(await text(`${r2} [data-kp]`)), await text(`${r2} [data-kp]`));
    await p.selectOption(`${r2} [data-kf="sev"]`, 'warn');
    await p.selectOption(`${r2} [data-xp="op"]`, '<');
    await p.click(`${r2} [data-ksetlim]`);
    check('a Warn check "battery_v < 23" sets the high warn limit, the alarm limit kept', JSON.stringify((await settingsLS()).limits?.battery_v) === JSON.stringify({ al: 23, wh: 23 }), (await settingsLS()).limits);
    await p.selectOption(`${r2} [data-xp="op"]`, '>');
    await p.selectOption(`${r2} [data-kf="sev"]`, 'fail');
    check('...and the note goes once the check changes', !/Limit set/.test(await text(`${r2} [data-kp]`)), await text(`${r2} [data-kp]`));
    // + From limits with one limit on one channel (owner, Nov 30): one row, the right way round, for a high or a low limit
    const kept = await p.evaluate(() => window.__tlmSettings.get('limits'));
    const chans = await p.$$eval(`${r2} [data-xp="ch"] option`, (o) => o.map((x) => x.value).filter(Boolean));
    const only = async (ch, lim) => p.evaluate(([cs, c, l]) => window.__tlmSettings.set('limits', Object.fromEntries(cs.map((x) => [x, x === c ? l : {}]))), [chans, ch, lim]);
    const rowsNow = () => p.$$eval('#recDlg .ckrow', (r) => r.length);
    const lastRow = async () => {
      const k = (await rowsNow()) - 1;
      const s = `#recDlg .ckrow[data-k="${k}"]`;
      return { name: await p.inputValue(`${s} [data-kf="name"]`), expect: [await p.inputValue(`${s} [data-xp="ch"]`), await p.inputValue(`${s} [data-xp="op"]`), await p.inputValue(`${s} input[data-xp="v"]`)].join(' ') };
    };
    const fromLim = async (ch, lim, want) => {
      await only(ch, lim);
      const n = await rowsNow();
      await p.click('#recDlg [data-kfromlim]');
      const added = (await rowsNow()) - n;
      const got = added === 1 ? await lastRow() : { added };
      check(`+ From limits with only ${JSON.stringify(lim)} on ${ch} adds one row: "${want}"`, added === 1 && got.expect === want && got.name === `${ch} within alarm limits`, got);
      check('...with no error', !(await p.$('#recDlg .recstat.bad')), await p.$eval('#recDlg .recstat.bad', (e) => e.textContent).catch(() => ''));
      if (added) await p.click(`#recDlg .ckrow[data-k="${(await rowsNow()) - 1}"] [data-kdel]`);
    };
    await fromLim('motor_rpm', { ah: 7600 }, 'motor_rpm < 7600');
    await fromLim('battery_v', { al: 21 }, 'battery_v > 21');
    await fromLim('battery_v', { al: 0 }, 'battery_v > 0');
    // warn limits make Warn checks (owner, Nov 30)
    const sevOf = (k) => p.inputValue(`#recDlg .ckrow[data-k="${k}"] [data-kf="sev"]`);
    await only('motor_rpm', { wh: 7000 });
    let before = await rowsNow();
    await p.click('#recDlg [data-kfromlim]');
    let last = await lastRow();
    check('a warn limit alone adds one Warn check', (await rowsNow()) === before + 1 && last.expect === 'motor_rpm < 7000' && last.name === 'motor_rpm within warn limits' && (await sevOf(before)) === 'warn', { last, sev: await sevOf(before) });
    await p.click(`#recDlg .ckrow[data-k="${before}"] [data-kdel]`);
    await only('motor_rpm', { wh: 7000, ah: 7600 });
    before = await rowsNow();
    await p.click('#recDlg [data-kfromlim]');
    const sevs = [await sevOf(before), await sevOf(before + 1)];
    check('alarm and warn limits add a Fail check and a Warn check', (await rowsNow()) === before + 2 && sevs.join() === 'fail,warn', sevs);
    await p.click('#recDlg [data-kfromlim]');
    check('...and pressing it again adds nothing new', (await rowsNow()) === before + 2 && /no channel in this file has limits/i.test(await text('#recDlg .recstat.bad')));
    for (let i = 0; i < 2; i++) await p.click(`#recDlg .ckrow[data-k="${before}"] [data-kdel]`);
    await only('motor_rpm', {});
    before = await rowsNow();
    await p.click('#recDlg [data-kfromlim]');
    check('no limits at all adds nothing and says so', (await rowsNow()) === before && /no channel in this file has limits/i.test(await text('#recDlg .recstat.bad')));
    await p.evaluate((l) => window.__tlmSettings.set('limits', l), kept);
    // to text, with autocomplete
    await p.click(`${r2} [data-xm="expect"]`);
    const inp = `${r2} [data-xt="expect"]`;
    check('switches to an expression', (await p.inputValue(inp)) === 'battery_v > 23');
    await p.fill(inp, '');
    await p.type(inp, 'motor_r', { delay: 20 });
    const sugg = await until(() => [...document.querySelectorAll('#recDlg .acpop .aci span')].map((e) => e.textContent), null, 2000);
    check('autocomplete suggests channels', sugg.includes('motor_rpm'), sugg);
    await p.keyboard.press('Enter');
    check('Enter inserts the name', (await p.inputValue(inp)) === 'motor_rpm');
    await p.type(inp, ' > 3', { delay: 15 });
    // a new row from lists
    await p.click('#recDlg [data-kadd]');
    const nr = await p.evaluate(() => document.querySelectorAll('#recDlg .ckrow').length - 1);
    const nrow = `#recDlg .ckrow[data-k="${nr}"]`;
    check('+ Check adds a row with Expect and a severity', await p.evaluate((s) => !!document.querySelector(`${s} [data-kf="sev"]`) && !document.querySelector(`${s} [data-kf="cat"]`), nrow));
    await p.selectOption(`${nrow} [data-xp="ch"]`, 'battery_v');
    await p.selectOption(`${nrow} [data-xp="op"]`, '>=');
    await p.fill(`${nrow} input[data-xp="v"]`, '16');
    await p.dispatchEvent(`${nrow} input[data-xp="v"]`, 'change');
    await p.fill(`${nrow} [data-kf="name"]`, 'Sixteen volts');
    await p.fill(`${nrow} [data-kf="group"]`, 'Power');
    check('a check offers Missing values fail, off at first (missing values are no data; D-check-02)', !(await p.isChecked(`${nrow} [data-kf="missing"]`)));
    await p.check(`${nrow} [data-kf="missing"]`);
    check('a check has no First only (rules only)', !(await p.$(`${nrow} [data-kf="first"]`)));
    await p.fill('#recDlg [data-sdetail]', '2x,10s,2min');
    await p.click('#recDlg [data-ssave]');
    check('Save keeps the set in the core', await until(() => window.__tlmFake.checkSetSaves.length === 1), await fake(() => window.__tlmFake.checkSetSaves.length));
    const saved = await fake(() => window.__tlmFake.checkSetSaves[0]);
    check('with the edits', saved.replacing === 'Flight acceptance' && saved.set.check.length === 5 && saved.set.check[1].expect === 'motor_rpm > 3' && saved.set.check[4].expect === 'battery_v >= 16' && saved.set.check[4].name === 'Sixteen volts' && saved.set.check[4].missing === 'fail' && saved.set.check[0].missing === undefined, saved.set.check.map((k) => k.expect));
    check('the set\'s own Light detail is saved with it (D-cli-06)', saved.set.detail === '2x,10s,2min', saved.set.detail);
    check('and runs it again, showing the new check', await until(() => /Sixteen volts/.test(document.querySelector('#checksBody').innerText), null, 6000), await body());

    // the Checks pane view, on the pane that holds flight_mode and accel_x
    const vm = () => p.evaluate(() => [...document.querySelectorAll('#stack section.pane')].find((s) => s.querySelector('.chip[data-ch="2"]')).querySelector('[data-vmenu]').click());
    await vm();
    check('Checks is a pane view', (await p.$$eval('.menu [data-vm]', (e) => e.map((x) => x.dataset.vm))).includes('checks'));
    await p.click('.menu [data-vm="checks"]');
    check('a Checks pane with channels shows only the checks that use them', await until(() => { const t = document.querySelector('#stack [data-fchecks]')?.innerText ?? ''; return /RPM below 7500/.test(t) && !/Battery above/.test(t); }), await text('#stack [data-fchecks]'));
    await vm();
    await p.click('.menu [data-vm="chart"]');

    // Add check… from a channel
    await rail('explorer');
    await p.click('#explorer .row.chan[data-ch="1"] .nm', { button: 'right' });
    const menu = await p.$$eval('.chanmenu .mi', (e) => e.map((x) => x.textContent));
    check('the channel menu offers Mark when… and Add check…', menu.includes('Mark when…') && menu.includes('Add check…'), menu);
    await p.evaluate(() => [...document.querySelectorAll('.chanmenu .mi')].find((x) => x.textContent === 'Add check…').click());
    check('Add check… opens a new set with the channel', await until(() => document.querySelectorAll('#recDlg .ckrow').length === 1 && /battery_v/.test(document.querySelector('#recDlg .ckrow [data-kf="name"]').value)));
    await p.click('#recDlg [data-x]');

    // Mark when… adds a rule to Event rules
    await p.click('#explorer .row.chan[data-ch="1"] .nm', { button: 'right' });
    await p.evaluate(() => [...document.querySelectorAll('.chanmenu .mi')].find((x) => x.textContent === 'Mark when…').click());
    check('Mark when… adds a rule row to Event rules', await until(() => document.querySelector('#recDlg [data-sname]')?.value === 'Event rules' && document.querySelector('#recDlg .ckrow.focus [data-kf="kind"]')?.value === 'rule'));
    check('prefilled from the channel', await p.evaluate(() => /battery_v/.test(document.querySelector('#recDlg .ckrow.focus [data-kf="name"]').value)));
    await p.click('#recDlg [data-x]');
    check('nothing was saved by the cancelled edits', (await fake(() => window.__tlmFake.checkSetSaves.length)) === 1);
    // First only (owner, Dec 15): a rule can mark only the first stretch where it holds
    await p.click('#explorer .row.chan[data-ch="1"] .nm', { button: 'right' });
    await p.evaluate(() => [...document.querySelectorAll('.chanmenu .mi')].find((x) => x.textContent === 'Mark when…').click());
    await until(() => !!document.querySelector('#recDlg .ckrow.focus [data-kf="first"]'));
    check('a rule offers First only, off at first', !(await p.isChecked('#recDlg .ckrow.focus [data-kf="first"]')));
    await p.check('#recDlg .ckrow.focus [data-kf="first"]');
    await p.click('#recDlg [data-ssave]');
    check('First only is saved with the rule', await until(() => window.__tlmFake.checkSetSaves.length === 2 && window.__tlmFake.checkSetSaves[1].set.check.some((k) => k.kind === 'rule' && k.first_only === true)), await fake(() => window.__tlmFake.checkSetSaves[1]?.set.check));
    await until(() => !document.querySelector('#recDlg'));

    // a Checks pane with no channels shows every check, and says so rather than "Empty pane." (owner, rc.4 plan 7.1's note)
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [], mode: 'checks' }, { channels: [0] }]));
    check('a Checks pane with no channels shows every check', await until(() => /RPM below 7500/.test(document.querySelector('#stack [data-pane="0"] [data-fchecks]')?.innerText ?? '')), await text('#stack [data-pane="0"]'));
    check('...and its header says so, not "Empty pane."', !(await p.$('#stack [data-pane="0"] [data-empty-pane]')) && /^Every check/.test((await p.$eval('#stack [data-pane="0"] [data-every-check]', (e) => e.textContent).catch(() => '')) ?? ''), await text('#stack [data-pane="0"] .phead'));

    // it keeps its height and scrolls; a set or a group folds to one line with its counts, kept with the pane (owner, Nov 29)
    const pane0 = () => p.evaluate(() => { const e = document.querySelector('#stack [data-pane="0"] [data-fchecks]'); return { h: Math.round(e.getBoundingClientRect().height), rows: e.querySelectorAll('.cpr').length, text: e.innerText }; });
    check('the Checks pane keeps a height of its own (240 px to start)', Math.abs((await pane0()).h - 240) <= 2, await pane0());
    await p.click('#stack [data-pane="0"] [data-cpfold="s:Flight acceptance"]');
    check('a set folds to one line with its counts', await until(() => /2 fail · 1 warn · \d+ pass/.test(document.querySelector('#stack [data-pane="0"] [data-cps="Flight acceptance"]')?.innerText ?? '') && !document.querySelector('#stack [data-pane="0"] [data-cps="Flight acceptance"] .cpr')), await pane0());
    check('...kept with the pane', (await p.evaluate(() => window.__tlmApp.paneFold(0))).join() === 's:Flight acceptance', await p.evaluate(() => window.__tlmApp.paneFold(0)));
    await p.click('#stack [data-pane="0"] [data-cpfold="s:Flight acceptance"]');
    await p.click('#stack [data-pane="0"] [data-cpfold="g:Flight acceptance › Power"]');
    check('a group folds the same way', await until(() => { const t = document.querySelector('#stack [data-pane="0"] [data-cps="Flight acceptance"]')?.innerText ?? ''; return /1 warn · \d+ pass/.test(t) && !/Battery above 21 V/.test(t) && /RPM below 7500/.test(t); }), await pane0());
    await p.click('#stack [data-pane="0"] [data-cpfold="g:Flight acceptance › Power"]');
    // owner's 5.10 (Dec 14): the ▸ folds too, not only the name
    const clickTw = async () => { const r = await p.$eval('#stack [data-pane="0"] [data-cpfold="s:Flight acceptance"] .tw', (e) => { const b = e.getBoundingClientRect(); return { x: b.x + b.width / 2, y: b.y + b.height / 2 }; }); await p.mouse.click(r.x, r.y); };
    await clickTw();
    check('a click on the ▸ folds the set', await until(() => window.__tlmApp.paneFold(0).join() === 's:Flight acceptance'), await p.evaluate(() => window.__tlmApp.paneFold(0)));
    await clickTw();
    check('...and unfolds it', await until(() => window.__tlmApp.paneFold(0).length === 0), await p.evaluate(() => window.__tlmApp.paneFold(0)));
    // ...and its right-click folds or opens them all
    await p.click('#stack [data-pane="0"] [data-fchecks]', { button: 'right', position: { x: 600, y: 230 } });
    check('right-click offers Collapse all, and Expand all greyed while nothing is folded', await until(() => !!document.querySelector('.panemenu [data-pc="collapse"]:not([disabled])')) && (await p.$eval('.panemenu [data-pc="expand"]', (e) => e.disabled)));
    await p.click('.panemenu [data-pc="collapse"]');
    check('Collapse all folds every set and group', await until(() => { const f = window.__tlmApp.paneFold(0); return f.includes('s:Flight acceptance') && f.includes('g:Flight acceptance › Power'); }), await p.evaluate(() => window.__tlmApp.paneFold(0)));
    await p.click('#stack [data-pane="0"] [data-fchecks]', { button: 'right', position: { x: 600, y: 200 } });
    await p.click('.panemenu [data-pc="expand"]');
    check('Expand all opens them again', await until(() => window.__tlmApp.paneFold(0).length === 0), await p.evaluate(() => window.__tlmApp.paneFold(0)));

    // Rules & checks: a check's right-click › Move to set ▸ moves it to another set, and Undo moves it back (owner, Nov 29)
    await rail('checks');
    const saves = await fake(() => window.__tlmFake.checkSetSaves.length);
    await p.locator('#checksBody .crow', { hasText: 'Battery above 21 V' }).first().click({ button: 'right' });
    await p.click('.chmenu [data-ckmove]');
    check('Move to set ▸ lists the other sets', await until(() => [...document.querySelectorAll('.chmenu [data-ckto]')].map((x) => x.dataset.ckto).join() === 'Event rules,Weather station'), await p.$$eval('.chmenu .mi', (e) => e.map((x) => x.textContent)));
    await p.click('.chmenu [data-ckto="Weather station"]');
    const moved = await until((n) => { const s = window.__tlmFake.checkSetSaves.slice(n); return s.length >= 2 && s; }, saves);
    check('the check is saved in its new set, then taken out of its old one', moved && moved[0].set.name === 'Weather station' && moved[0].set.check.at(-1).name === 'Battery above 21 V' && moved[1].set.name === 'Flight acceptance' && !moved[1].set.check.some((k) => k.name === 'Battery above 21 V'), moved);
    check('...and says so, with Undo', await until(() => /Moved Battery above 21 V to Weather station/.test(document.querySelector('#wsNote')?.textContent ?? '')));
    await p.click('#wsNote button.tbtn');
    const back = await until((n) => { const s = window.__tlmFake.checkSetSaves.slice(n + 2); return s.length >= 2 && s; }, saves);
    check('Undo puts it back where it was', back && back[0].set.name === 'Flight acceptance' && back[0].set.check[1]?.name === 'Battery above 21 V' && back[1].set.name === 'Weather station' && !back[1].set.check.some((k) => k.name === 'Battery above 21 V'), back);

    // Check against limits… in the panel's ⋯ (design: "+ From limits in the editor, or Check against limits… in Sets…")
    await p.keyboard.press('Escape');
    await p.evaluate(() => window.__tlmSettings.set('limits', { motor_rpm: { ah: 7600, wh: 7000 }, battery_v: {}, flight_mode: {}, accel_x: {}, gps_sats: {} }));
    await p.click('[data-cmore]');
    await p.click('.menu [data-cm="limits"]');
    check('Check against limits… opens a new set named Limits', await until(() => document.querySelector('#recDlg [data-sname]')?.value === 'Limits'), await p.$eval('#recDlg [data-sname]', (e) => e.value).catch(() => 'no editor'));
    const lim = await p.$$eval('#recDlg .ckrow', (rows) => rows.map((r) => [r.querySelector('[data-kf="name"]').value, r.querySelector('[data-kf="sev"]')?.value]));
    check('...filled with a check for each limit: Fail for the alarm limit, Warn for the warn limit', JSON.stringify(lim) === JSON.stringify([['motor_rpm within alarm limits', 'fail'], ['motor_rpm within warn limits', 'warn']]), lim);

    // + Rule in the sidebar: a new rule row in Event rules (owner, Dec 17: it opened an empty set, and its row was a check)
    await p.click('#recDlg [data-x]');
    await until(() => !document.querySelector('#recDlg'));
    const s0 = await fake(() => window.__tlmFake.checkSetSaves.length);
    await p.click('#checksBody [data-cnewrule]');
    await until(() => document.querySelector('#recDlg [data-sname]')?.value === 'Event rules');
    check('+ Rule on a saved Event rules is titled Edit set', (await text('#recDlg [data-stitle]')) === 'Edit set', await text('#recDlg [data-stitle]'));
    const rows = await p.$$eval('#recDlg .ckrow', (r) => r.map((x) => [x.querySelector('[data-kf="kind"]').value, x.querySelector('[data-kf="name"]').value]));
    check('+ Rule opens Event rules with a new rule row last', rows.length > 1 && rows.every(([k]) => k === 'rule') && rows[rows.length - 1][1] === 'New rule', rows);
    await p.click('#recDlg [data-ssave]');
    const ruleSave = await until((n) => window.__tlmFake.checkSetSaves[n], s0);
    const newRule = ruleSave?.set.check[ruleSave.set.check.length - 1];
    check('Save keeps it as a rule in the same set, not a new one', ruleSave?.replacing === 'Event rules' && ruleSave.set.check.length === rows.length && newRule.kind === 'rule' && newRule.category === 'alarm', ruleSave);
  },
  {
    files: { '/data/flight.tlm': { channels: ['motor_rpm', 'battery_v', 'flight_mode', 'accel_x', 'gps_sats'] }, '/data/other.tlm': { channels: ['motor_rpm'] } },
    // its panes as these tests read them (its channels are in no group, so starter charts would chart motor_rpm alone)
    settings: { layouts: { '/data/flight.tlm': [{ channels: [0, 1] }, { channels: [2, 3] }, { channels: [4] }] } },
    setupArg: [SET, RULES, PARTIAL],
    setup: (fake, [SET, RULES, PARTIAL]) => {
      fake.checkSets = [SET, RULES, PARTIAL];
      fake.checkOutcomes = {
        'RPM below 7500 in Mission': { verdict: 'fail', runs: [[3, 4.5], [10, 11]], worst: 7995 },
        'Battery above 21 V': { verdict: 'pass' },
        'Peak current under 40 A': { verdict: 'warn', value: 9500, function: 'max', limit: 9000, runs: [], at: [25, 25] },
        'Air temperature under 30 °C': { verdict: 'fail', runs: [[20, 21]] },
        Shock: { verdict: 'mark', runs: [[5, 5], [6, 6.5], [7, 7]] },
        'ESC hot': { verdict: 'mark', runs: [[12, 14]] },
        'Satellites above 6': { verdict: 'pass' },
        'Pressure above 900': { verdict: 'cant', message: "There's no channel called pressure" },
        'Wind below 20': { verdict: 'cant', message: "There's no channel called wind" },
      };
    },
  },
);
