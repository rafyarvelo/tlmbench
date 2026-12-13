// Channels shared through the folder (owner, Dec 3): `.tlmbench/channels.toml` gives units, decimals, value labels,
// limits, colour and line by channel name. The folder's unit, decimals, labels and limits win over yours ("From the
// folder's channels.toml", "Use mine instead"); your colour and line win over the folder's, its being the default.
// Expressions get the folder's labels and limits; Share writes the folder's with your looks. All from a read-only folder.
import { run } from './lib.js';

const DIR = '/data/rig2';
const A = `${DIR}/bench.tlm`;
const files = { [A]: { channels: ['rpm', 'mode'], samples: 2000, rate: 100 } };

run(
  'chshare',
  async ({ p, check, fake, until, settingsLS, text }) => {
    await fake((d) => {
      const F = window.__tlmFake;
      F.pickFolder = d;
      // a read-only folder: what it shares applies all the same (nothing is written to read it)
      F.readOnly = [d];
      F.cfgFrom = {
        categories: [],
        widgets: [],
        icons: [],
        channels: {
          rpm: { unit: 'krpm', decimals: 1, warn_high: 7000, alarm_high: 7600, color: 3 },
          mode: { labels: { 0: 'Idle', 1: 'Armed' }, color: 4, dash: true },
        },
      };
    }, DIR);
    await p.click('#exFolder');
    await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'bench.tlm');
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0, 1], mode: 'values' }]));
    await until(() => !!document.querySelector('#stack [data-tile="0"]'));

    // the folder's limits and labels reach expressions
    const env = () => fake(() => window.__tlmFake.exprEnv);
    check("expressions get the folder's limits", await until(() => window.__tlmFake.exprEnv?.limits?.some((l) => l.channel === 'rpm' && l.alarm && l.hi === 7600)), await env());
    check("...and its value labels", (await env()).labels.some((l) => l.channel === 'mode' && l.text === 'Armed' && l.value === 1), (await env()).labels);

    // rpm: you have limits of your own for it (from another rig)
    await p.click('#stack [data-tile="0"]');
    await until(() => document.querySelector('#chEditor [data-tab="limits"]')?.getAttribute('aria-selected') === 'true');
    check("the Limits tab shows the folder's, says so and offers yours", (await p.inputValue('#chEditor [data-lim="ah"]')) === '7600' && (await p.isDisabled('#chEditor [data-lim="ah"]')) && !!(await p.$('#chEditor [data-chsrc="folder"] [data-usemine]')));
    check('a field from the folder looks disabled, dimmed (audit, Dec 11)', (await p.$eval('#chEditor [data-lim="ah"]', (e) => getComputedStyle(e).opacity)) === '0.6', await p.$eval('#chEditor [data-lim="ah"]', (e) => getComputedStyle(e).opacity));
    await p.click('#chEditor [data-tab="display"]');
    check("the title gives the unit in force, the folder's (audit, Dec 11)", (await text('#chEditor header [data-unit]')) === 'krpm', await text('#chEditor header [data-unit]'));
    check("unit and decimals are the folder's too", (await p.inputValue('#chEditor [data-d="unit"]')) === 'krpm' && (await p.inputValue('#chEditor [data-d="dec"]')) === '1' && (await p.isDisabled('#chEditor [data-d="unit"]')));
    check('the two notes under the looks are two sentences, with a space (audit, Dec 11)', /set them\. Saved in settings/.test(await p.$eval('#chEditor [data-chsrc="shared"]', (e) => e.parentElement.textContent)), await p.$eval('#chEditor [data-chsrc="shared"]', (e) => e.parentElement.textContent));
    check("the folder's colour is the default", !!(await p.$('#chEditor [data-sw="3"].on')) && !!(await p.$('#chEditor [data-chsrc="shared"]')));
    await p.click('#chEditor [data-sw="5"]');
    check('your colour wins over it', !!(await p.$('#chEditor [data-sw="5"].on')) && (await settingsLS()).chdisp?.rpm?.color === 5 && !(await p.$('#chEditor [data-chsrc="shared"]')), (await settingsLS()).chdisp);
    check("...and editing it doesn't copy the folder's unit into yours", (await settingsLS()).chdisp.rpm.unit === undefined, (await settingsLS()).chdisp.rpm);

    // Use mine instead: your limits apply here, and the editor says whose they are
    await p.click('#chEditor [data-tab="limits"]');
    await p.click('#chEditor [data-usemine]');
    check('Use mine instead remembers the channel for this folder', await until(async () => true) && JSON.stringify((await settingsLS()).chMine?.[DIR]) === '["rpm"]', (await settingsLS()).chMine);
    check('...your limits show, editable and not dimmed', await until(() => !document.querySelector('#chEditor [data-lim="ah"]').disabled && getComputedStyle(document.querySelector('#chEditor [data-lim="ah"]')).opacity === '1') && (await p.inputValue('#chEditor [data-lim="wh"]')) === '100' && (await p.inputValue('#chEditor [data-lim="ah"]')) === '' && !!(await p.$('#chEditor [data-chsrc="mine"] [data-usefolder]')));
    check('...and expressions get yours', await until(() => !window.__tlmFake.exprEnv.limits.some((l) => l.channel === 'rpm' && l.hi === 7600)), (await env()).limits);
    await p.click('#chEditor [data-usefolder]');
    check("Use the folder's brings its limits back", await until(() => document.querySelector('#chEditor [data-lim="ah"]')?.value === '7600') && !(await settingsLS()).chMine?.[DIR]);
    await p.keyboard.press('Escape');

    // mode: the folder's labels show as text and can't be edited while they apply
    await p.click('#stack [data-tile="1"]');
    await until(() => !!document.querySelector('#chEditor'));
    await p.click('#chEditor [data-tab="labels"]');
    check("the folder's value labels show, from the folder", /1 = Armed/.test(await p.inputValue('#chEditor [data-vl]')) && (await p.isDisabled('#chEditor [data-vl]')) && !!(await p.$('#chEditor [data-chsrc="folder"]')));
    await p.keyboard.press('Escape');

    // Share writes the folder's meaning with your looks over its own
    await p.click('#exFolder');
    await p.click('.exmenu [data-ex="share"]');
    await until(() => window.__tlmFake.cfgCalls.some((c) => c.cmd === 'scan'));
    const own = (await fake(() => window.__tlmFake.cfgCalls.filter((c) => c.cmd === 'scan').at(-1).own)).channels;
    check("Share sends the folder's limits and unit with your colour", own?.rpm?.alarm_high === 7600 && own.rpm.unit === 'krpm' && own.rpm.color === 5 && own.mode?.labels?.['1'] === 'Armed' && own.mode.dash === true, own);
  },
  { files, settings: { limits: { rpm: { wh: 100 } } } },
);
