// A shared alignment rule (owner, Dec 3): a folder's `.tlmbench/alignment.toml` names a method and its channels, and a
// new pair of its files (no time map of its own) lines up by it at once, applied, the Alignment section saying so.
// "Use for new files in this folder" makes a file's alignment your rule (yours win over the folder's; Share writes it);
// a rule that doesn't fit a pair says why, and the default applies.
import { run } from './lib.js';

const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;
const C = `${DIR}/imu.tlm`;
const D = `${DIR}/baro.tlm`;
const E = `${DIR}/gps2.tlm`;
const X = `${DIR}/x1.tlm`;
const Y = `${DIR}/x2.tlm`;
const files = {
  [A]: { channels: ['gps_time', 'rpm'], samples: 20000, rate: 100 },
  [B]: { channels: ['GPS_TOW', 'lat'], samples: 20000, rate: 100 },
  [C]: { channels: ['GPS_TOW', 'accel'], samples: 20000, rate: 100 },
  [D]: { channels: ['pressure'], samples: 20000, rate: 100 },
  [E]: { channels: ['GPS_TOW', 'lat'], samples: 20000, rate: 100 },
  [X]: { channels: ['gps_time', 'rpm'], samples: 20000, rate: 100 },
  [Y]: { channels: ['GPS_TOW', 'lat'], samples: 20000, rate: 100 },
};

run(
  'alignrule',
  async ({ p, check, text, fake, until, settingsLS }) => {
    const last = () => fake(() => window.__tlmFake.aligns.at(-1));
    await fake((d) => {
      const F = window.__tlmFake;
      F.pickFolder = d;
      F.cfgFrom = { categories: [], widgets: [], icons: [], alignment: { method: 'timesrc', channel: 'gps_time', in_target: 'GPS_TOW' } };
      F.alignResults = { timesource: { knots: [['0', '5000000000']], quality: 0.97, channel: 'gps_time' } };
    }, DIR);
    await p.click('#exFolder');
    await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm');
    const add = async (path, n) => {
      await p.click(`#explorer .row.file[data-path="${path}"]`);
      await p.click('#explorer .row.file.sel', { button: 'right' });
      await p.click('.filemenu [data-fm="add"]');
      await until((n) => document.querySelectorAll('#explorer .row.slot').length === n, n);
    };
    await add(B, 2);
    check("a new pair lines up by the folder's rule: its method and both channels reach the core", await until(() => window.__tlmFake.aligns.some((a) => a.method.method === 'timesource')) && JSON.stringify((await last()).method) === JSON.stringify({ method: 'timesource', channel: 'gps_time', in_target: 'GPS_TOW' }), await last());
    await p.click('#explorer .row.slot[data-slot="2"]');
    check("the Alignment section says it is the folder's rule", await until(() => document.querySelector('.align[data-align="2"] [data-rule="folder"]')) && /folder's rule/.test(await text('.align[data-align="2"] [data-rule]')));
    check('it is applied, with no Keep or Undo to answer', (await p.inputValue('[data-falign="2"]')) === 'timesrc' && !(await p.$('.align[data-align="2"] [data-keep]')));

    // your rule: this pair's alignment, for new files from the folder
    await p.selectOption('[data-falign="2"]', 'starts');
    check('another method is no longer the rule', await until(() => !document.querySelector('.align[data-align="2"] [data-rule]')));
    check('"Use for new files in this folder" is offered', (await p.getAttribute('[data-userule]', 'data-userule')) === 'off');
    const lefts = await p.evaluate(() => { const al = document.querySelector('.align[data-align="2"]'); const r = document.createRange(); const b = al.querySelector('[data-userule]'); r.selectNodeContents(b); return [al.querySelector('.arow').getBoundingClientRect().left, r.getBoundingClientRect().left]; });
    check('the link lines up with the section\'s text, not centred (audit, Dec 11)', Math.abs(lefts[0] - lefts[1]) <= 1, lefts);
    await p.click('[data-userule]');
    check('it becomes your rule for the folder', await until(async () => true) && JSON.stringify((await settingsLS()).alignRules?.[DIR]) === JSON.stringify({ method: 'starts' }), (await settingsLS()).alignRules);
    check('...and says so: Stop using for new files', (await p.getAttribute('[data-userule]', 'data-userule')) === 'on' && /Stop using/.test(await text('[data-userule]')));
    await add(C, 3);
    await p.click('#explorer .row.slot[data-slot="3"]');
    check('yours win over the folder\'s for a new pair', await until(() => document.querySelector('.align[data-align="3"] [data-rule="yours"]')) && (await p.inputValue('[data-falign="3"]')) === 'starts', await p.inputValue('[data-falign="3"]'));
    await p.click('.align[data-align="3"] [data-userule]');
    check('Stop using takes your rule away', await until(async () => true) && !(await settingsLS()).alignRules?.[DIR], (await settingsLS()).alignRules);

    // a rule that doesn't fit a pair: the default applies and a note says why
    await fake(() => (window.__tlmFake.alignResults = { timesource: new Error('No time channel "gps_time" in baro.tlm') }));
    await add(D, 4);
    check("a rule that doesn't fit says why", await until(() => /alignment rule didn't fit baro\.tlm: No time channel/.test(document.querySelector('#wsNote')?.textContent ?? '')), await text('#wsNote').catch(() => ''));
    await p.click('#explorer .row.slot[data-slot="4"]');
    check('...and the default applies, not marked as a rule', await until(() => ['clock', 'starts'].includes(document.querySelector('[data-falign="4"]')?.value)) && !(await p.$('.align[data-align="4"] [data-rule]')), await p.inputValue('[data-falign="4"]'));

    // Open together and Compare follow the rule too (owner, rc.7 14.14 F: only Add to this tab did)
    await fake(() => (window.__tlmFake.alignResults = { timesource: { knots: [['0', '5000000000']], quality: 0.97, channel: 'gps_time' } }));
    const closeAll = async () => {
      await p.click(`#explorer .row.file[data-path="${A}"]`, { button: 'right' });
      await p.click('.filemenu [data-fm="closeall"]');
      await until(() => !document.querySelector('#wsTabs [role=tab]'));
    };
    await closeAll();
    await p.click(`#explorer .row.file[data-path="${B}"]`);
    await p.click(`#explorer .row.file[data-path="${C}"]`, { modifiers: ['ControlOrMeta'] });
    await p.click('[data-fsel="together"]');
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
    await p.click('#explorer .row.slot[data-slot="2"]');
    check("Open together lines a new pair up by the folder's rule", await until(() => document.querySelector('.align[data-align="2"] [data-rule="folder"]')) && (await p.inputValue('[data-falign="2"]')) === 'timesrc', await p.inputValue('[data-falign="2"]').catch(() => null));
    await closeAll();
    await p.dblclick(`#explorer .row.file[data-path="${B}"]`);
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'gps.tlm');
    await p.click(`#explorer .row.file[data-path="${E}"]`, { button: 'right' });
    await p.click('.filemenu [data-fm="compare"]');
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 2 && /vs/.test(document.querySelector('#wsTabs [aria-selected=true]')?.textContent ?? ''));
    check("Compare lines a new pair up by the folder's rule, not by their starts", await until(() => /time channel/.test(document.querySelector('#explorer .row.slot[data-slot="2"]')?.textContent ?? '')), await text('#explorer .row.slot[data-slot="2"]'));

    // the app's own default for a pair isn't kept as its time map: a pair opened before a rule fitted follows it later
    // (owner, rc.7 14.14: pairs opened together earlier kept their default and ignored the new rule)
    await closeAll();
    await fake(() => (window.__tlmFake.alignResults = { timesource: new Error('No time channel') }));
    const together = async () => {
      await p.click(`#explorer .row.file[data-path="${X}"]`);
      await p.click(`#explorer .row.file[data-path="${Y}"]`, { modifiers: ['ControlOrMeta'] });
      await p.click('[data-fsel="together"]');
      await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
    };
    await together();
    check('a rule that does not fit: the default applies', await until(() => /starts|clock/.test(document.querySelector('#explorer .row.slot[data-slot="2"]')?.textContent ?? '')), await text('#explorer .row.slot[data-slot="2"]'));
    await p.waitForTimeout(800);
    check('...and is not kept as the pair\'s time map', !(await fake(() => Object.keys(window.__tlmFake.savedMaps).some((k) => k.includes('x1.tlm|')))), await fake(() => Object.keys(window.__tlmFake.savedMaps)));
    await closeAll();
    await fake(() => (window.__tlmFake.alignResults = { timesource: { knots: [['0', '5000000000']], quality: 0.97, channel: 'gps_time' } }));
    await together();
    check('opened together again, the pair follows the rule', await until(() => /time channel/.test(document.querySelector('#explorer .row.slot[data-slot="2"]')?.textContent ?? '')), await text('#explorer .row.slot[data-slot="2"]'));
    await p.waitForTimeout(800);
    check("a rule's alignment is kept as the pair's time map", await fake(() => Object.keys(window.__tlmFake.savedMaps).some((k) => k.includes('x1.tlm|'))));
  },
  { files },
);
