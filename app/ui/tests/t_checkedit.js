// The editor of rules and checks, past what t_checks does with it: every kind of row written with the lists (outside,
// is / is not a value name, past its limits, an aggregate), rows moved and turned from check into rule, categories made
// and renamed there, value names offered while an expression is typed, groups that are info only, and where a set runs:
// this file, only files named so, and whenever a layout is in front, which a new set keeps under the name it is saved with.
import { run } from './lib.js';

const FILE = '/data/flight.tlm';
const SET = {
  name: 'Acceptance', runs_on_any_file: false, info_groups: [], check: [
    { name: 'RPM below 7500', kind: 'check', group: 'Limits', expect: 'motor_rpm < 7500', severity: 'fail', grace: 0, settle: 0, enabled: true },
    { name: 'Battery above 21', kind: 'check', group: 'Power', expect: 'battery_v > 21', severity: 'fail', grace: 0, settle: 0, enabled: true },
  ],
};

run(
  'checkedit',
  async ({ p, check, fake, until, text, settingsLS }) => {
    const row = (k) => `#recDlg .ckrow[data-k="${k}"]`;
    const saved = (n) => fake((n) => window.__tlmFake.checkSets.find((s) => s.name === n), n);
    const save = async () => { await p.click('#recDlg [data-ssave]'); return until(() => !document.querySelector('#recDlg')); };
    const edit = async (n) => { await p.hover('#checksBody'); await p.locator(`#checksBody [data-cedit="${n}"]`).click({ force: true }); await until(() => !!document.querySelector('#recDlg')); };
    const attach = async () => (await settingsLS()).checkAttach;
    await p.click('[data-rail="checks"]');
    await until(() => !!document.querySelector('#checksBody [data-cedit="Acceptance"]'));

    // ----- each kind of test the lists write -----
    await edit('Acceptance');
    const e0 = (f) => `${row(0)} [data-xp="${f}"]`;
    await p.selectOption(e0('op'), 'outside');
    check('"outside" starts with a second value of its own', (await p.inputValue(e0('v'))) === '7500' && (await p.inputValue(e0('v2'))) === '7501', [await p.inputValue(e0('v')), await p.inputValue(e0('v2')).catch(() => null)]);
    await p.fill(e0('v'), '100');
    await p.press(e0('v'), 'Tab');
    await p.fill(e0('v2'), '7500');
    await p.press(e0('v2'), 'Tab');
    await p.selectOption(`${row(1)} [data-xp="ch"]`, 'flight_mode');
    await p.selectOption(`${row(1)} [data-xp="op"]`, 'isnt');
    check('a channel with value names offers them', (await p.$$eval(`${row(1)} [data-xp="v"] option`, (o) => o.map((x) => x.value))).join() === 'Idle,Mission');
    await p.selectOption(`${row(1)} [data-xp="v"]`, 'Mission');
    // three more: an aggregate, past its alarm limits (the pane's own), past limits that aren't set
    for (let i = 0; i < 3; i++) await p.click('#recDlg [data-kadd]');
    check('+ Check puts the new rows in the group of the last one', (await p.inputValue(`${row(4)} [data-kf="group"]`)) === 'Power');
    await p.selectOption(`${row(2)} [data-xp="agg"]`, 'p95');
    await p.fill(`${row(2)} [data-xp="v"]`, '9');
    await p.press(`${row(2)} [data-xp="v"]`, 'Tab');
    check('an aggregate has no "outside" or limits to choose', (await p.$$eval(`${row(2)} [data-xp="op"] option`, (o) => o.map((x) => x.value))).join() === '<,<=,>,>=,==,!=');
    await p.selectOption(`${row(3)} [data-xp="op"]`, 'alarm');
    check('"past its alarm limits" says which they are', /\(500 to …\)/.test(await text(`${row(3)} .ckx`)), await text(`${row(3)} .ckx`));
    await p.selectOption(`${row(4)} [data-xp="ch"]`, 'accel_x');
    await p.selectOption(`${row(4)} [data-xp="op"]`, 'warn');
    check('...and that a channel has none', /no limits set/.test(await text(`${row(4)} .ckx`)), await text(`${row(4)} .ckx`));
    for (const [k, n] of [[2, 'P95'], [3, 'Alarm'], [4, 'Warn']]) await p.fill(`${row(k)} [data-kf="name"]`, n);

    // ----- moving a row, info groups, files -----
    check('the first row can\'t move up, nor the last down', (await p.isDisabled(`${row(0)} [aria-label="Move up"]`)) && (await p.isDisabled(`${row(4)} [aria-label="Move down"]`)));
    await p.click(`${row(1)} [aria-label="Move up"]`);
    check('Move up swaps the rows, each with its own test', (await p.inputValue(`${row(0)} [data-kf="name"]`)) === 'Battery above 21' && (await p.inputValue(`${row(0)} [data-xp="op"]`)) === 'isnt' && (await p.inputValue(`${row(1)} [data-xp="op"]`)) === 'outside');
    await p.check('#recDlg [data-kinfo="Limits"]');
    await p.check('#recDlg [data-kinfo="Power"]');
    await p.uncheck('#recDlg [data-kinfo="Power"]');
    await p.fill('#recDlg [data-sfiles]', ' flight*.tlm , ,rig/*.tlm');
    await p.press('#recDlg [data-sfiles]', 'Tab');
    check('Save keeps the set and closes the editor', await save());
    const s1 = await saved('Acceptance');
    check('the tests as written', s1.check.map((k) => k.name).join() === 'Battery above 21,RPM below 7500,P95,Alarm,Warn' && s1.check[0].expect === "flight_mode != 'Mission'" && /motor_rpm < 100 \|\| motor_rpm > 7500/.test(s1.check[1].expect) && /^percentile\(motor_rpm, 95\) > 9$|^p95\(motor_rpm\) > 9$/.test(s1.check[2].expect) && /motor_rpm/.test(s1.check[3].expect) && /accel_x/.test(s1.check[4].expect), s1.check.map((k) => k.expect));
    check('...the group that is info only, and the files it is for', s1.info_groups.join() === 'Limits' && s1.files.join() === 'flight*.tlm,rig/*.tlm', [s1.info_groups, s1.files]);

    // ----- opened again: each reads back in the lists -----
    await edit('Acceptance');
    check('each opens in the lists again, as it was chosen', (await Promise.all([0, 1, 2, 3, 4].map((k) => p.inputValue(`${row(k)} [data-xp="op"]`).catch(() => 'text')))).join() === 'isnt,outside,>,alarm,warn', await Promise.all([0, 1, 2, 3, 4].map((k) => p.inputValue(`${row(k)} [data-xp="op"]`).catch(() => 'text'))));

    // ----- a rule, with a category made there -----
    await p.selectOption(`${row(2)} [data-kf="kind"]`, 'rule');
    check('a check made a rule asks for a category in place of a severity', !!(await p.$(`${row(2)} [data-kf="cat"]`)) && !(await p.$(`${row(2)} [data-kf="sev"]`)));
    const catsNow = async () => ((await settingsLS()).eventCats ?? []).length;
    const catsBefore = await catsNow();
    await p.selectOption(`${row(2)} [data-kf="cat"]`, '__new');
    await until(() => !!document.querySelector('#askDlg input'));
    await p.keyboard.press('Escape');
    await until(() => !document.querySelector('#askDlg'));
    check('naming none leaves the category it had', !!(await p.$(row(2))) && (await catsNow()) === catsBefore, [catsBefore, await catsNow()]);
    await p.selectOption(`${row(2)} [data-kf="cat"]`, 'alarm').catch(() => {});
    await p.selectOption(`${row(2)} [data-kf="cat"]`, '__new');
    await until(() => !!document.querySelector('#askDlg input'));
    await p.fill('#askDlg input', 'Over-speed');
    await p.press('#askDlg input', 'Enter');
    check('+ New category… adds it and gives it to the rule', await until((s) => document.querySelector(s)?.selectedOptions[0]?.textContent === 'Over-speed', `${row(2)} [data-kf="cat"]`), await p.inputValue(`${row(2)} [data-kf="cat"]`));
    const cat = (await settingsLS()).eventCats.at(-1);
    check('...with a colour of its own, marked on charts', cat.name === 'Over-speed' && cat.id === 'over-speed' && /^#/.test(cat.color) && cat.chart === true, cat);
    await p.click('#recDlg [data-ckcats] summary');
    const last = (await p.$$('#recDlg [data-cname]')).length - 1;
    check('the categories list how many rules use each', / 1 rule(?!s)/.test(await p.$eval(`#recDlg .ckcat:has([data-cname="${last}"])`, (e) => e.textContent)));
    await p.fill(`#recDlg [data-cname="${last}"]`, 'Too fast');
    await p.press(`#recDlg [data-cname="${last}"]`, 'Tab');
    check('renaming one keeps the rules on it', (await settingsLS()).eventCats.at(-1).name === 'Too fast' && (await p.inputValue(`${row(2)} [data-kf="cat"]`)) === 'over-speed');
    await p.fill(`#recDlg [data-cname="${last}"]`, '  ');
    await p.press(`#recDlg [data-cname="${last}"]`, 'Tab');
    check('...an empty name isn\'t taken', (await settingsLS()).eventCats.at(-1).name === 'Too fast');
    await p.click('#recDlg [data-cadd]');
    check('+ Category adds one, its name ready to type over', await until(() => document.activeElement?.matches('[data-cname]') && document.activeElement.value === 'New category' && getSelection().toString() === 'New category'));

    // ----- an expression: value names while typing, the keys, and back to lists -----
    await p.click(`${row(0)} [data-xm="expect"]`);
    const inp = `${row(0)} [data-xt="expect"]`;
    await p.fill(inp, '');
    await p.type(inp, "flight_mode == 'm");
    const sugg = () => p.$$eval('#recDlg .acpop .aci', (l) => l.map((x) => x.textContent.trim() + (x.classList.contains('on') ? '*' : '')));
    check('typing a value in quotes offers the channel\'s value names', await until(() => document.querySelectorAll('#recDlg .acpop .aci').length === 1) && (await sugg()).join() === "Mission'*", await sugg());
    await p.press(inp, 'Tab');
    check('Tab takes it, the quote closed', (await p.inputValue(inp)) === "flight_mode == 'Mission'", await p.inputValue(inp));
    await p.fill(inp, '');
    await p.type(inp, 'mo');
    await until(() => document.querySelectorAll('#recDlg .acpop .aci').length >= 1);
    const n = (await sugg()).length;
    await p.press(inp, 'ArrowUp');
    check('↑ from the first goes round to the last', (await sugg()).at(-1).endsWith('*') && (await sugg()).length === n, await sugg());
    await p.press(inp, 'ArrowDown');
    check('↓ comes round to the first', (await sugg())[0].endsWith('*'), await sugg());
    await p.press(inp, 'Escape');
    check('Escape closes the suggestions, not the editor', (await sugg()).length === 0 && !!(await p.$('#recDlg')));
    await p.fill(inp, 'motor_rpm > 1 && battery_v > 2');
    await p.click(`${row(0)} [data-xm="expect"]`);
    check('Lists for an expression they can\'t show starts the row again', (await p.inputValue(`${row(0)} [data-xp="op"]`)) === '>' && (await p.inputValue(`${row(0)} [data-xp="v"]`)) === '0');
    // a When of its own, then taken off
    await p.click(`${row(0)} [data-kwhen]`);
    check('+ When adds a condition, with Settle', !!(await p.$(`${row(0)} [data-xt="when"]`)) && !!(await p.$(`${row(0)} [data-kf="settle"]`)));
    await p.click(`${row(0)} [data-xw]`);
    check('Remove When takes both away', !(await p.$(`${row(0)} [data-xt="when"]`)) && !(await p.$(`${row(0)} [data-kf="settle"]`)));

    // ----- where a saved set runs -----
    await p.check('#recDlg [data-sfile]');
    check('This file attaches a saved set at once', (await attach()).files[FILE].join() === 'Acceptance', await attach());
    await p.uncheck('#recDlg [data-sfile]');
    check('...and unticked takes it off', (await attach()).files[FILE].length === 0, await attach());
    check('no layout is in front: nothing offers one', !(await p.$('#recDlg [data-slayout]')));
    await p.click('#recDlg .dclose');

    // ----- with a layout in front -----
    await p.click('#wsTabNew');
    await p.locator('.addmenu .mi', { hasText: 'Review' }).first().click();
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent.startsWith('Review'));
    await edit('Acceptance');
    await p.check('#recDlg [data-slayout]');
    check('a saved set can run whenever the layout is in front', (await attach()).layouts.Review.join() === 'Acceptance', await attach());
    check('...so it runs now', await (async () => { await p.click('#recDlg .dclose'); return until(() => !!document.querySelector('#checksBody [data-cedit="Acceptance"]')); })());

    // a new set, ticked for the layout before it has its name
    await p.click('#checksBody [data-cnew], [data-cnew]');
    await until(() => !!document.querySelector('#recDlg'));
    await p.uncheck('#recDlg [data-sfile]');
    await p.check('#recDlg [data-slayout]');
    check('a new set isn\'t attached before it is saved', (await attach()).layouts.Review.join() === 'Acceptance', await attach());
    await p.fill('#recDlg [data-sname]', 'For reviews');
    await p.click('#recDlg [data-kadd]');
    await p.fill(`${row(0)} [data-kf="name"]`, 'RPM is positive');
    check('it saves', await save());
    check('...and runs with the layout under the name it was given', await until(() => JSON.parse(localStorage.getItem('tlmbench.settings')).checkAttach?.layouts?.Review?.includes('For reviews')) && (await attach()).layouts.Review.join() === 'Acceptance,For reviews' && !(await attach()).files[FILE]?.length, await attach());
    // one cancelled leaves nothing behind
    await p.click('#checksBody [data-cnew], [data-cnew]');
    await until(() => !!document.querySelector('#recDlg'));
    await p.check('#recDlg [data-slayout]');
    await p.keyboard.press('Escape');
    await until(() => !document.querySelector('#recDlg'));
    check('a new set closed without saving attaches nothing', (await attach()).layouts.Review.join() === 'Acceptance,For reviews', await attach());
  },
  {
    files: { [FILE]: { channels: ['motor_rpm', 'battery_v', 'flight_mode', 'accel_x'] } },
    settings: {
      folder: '/data',
      layouts: { [FILE]: [{ channels: [0, 1] }] },
      workspaces: [{ schema: 1, name: 'Review', panes: [{ channels: ['motor_rpm'] }] }],
      valueMaps: { flight_mode: { 0: 'Idle', 1: 'Mission' } },
      limits: { motor_rpm: { al: 500 } },
      checkAttach: { files: { [FILE]: ['Acceptance'] }, layouts: {} },
    },
    setupArg: SET,
    setup: (fake, SET) => { fake.checkSets = [SET]; },
  },
);
