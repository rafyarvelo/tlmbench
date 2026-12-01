// Rules & checks: a new set made while a file is open runs on that file from the start (owner, Dec 1). The editor's
// "This file" starts ticked for + New set (and Add check…), so saving attaches it; unticked, it isn't. A Checks pane
// with no channels shows the new set's checks, and under its sets lists those not running on this file with Run here,
// as the sidebar does. Owner's report: a check added from the sidebar never showed in a channel-less Checks pane.
import { run } from './lib.js';

const OLD = {
  schema: 1,
  name: 'Bench limits',
  runs_on_any_file: false,
  info_groups: [],
  check: [{ name: 'Battery above 20 V', kind: 'check', group: 'Power', expect: 'battery_v > 20', severity: 'fail', grace: 0, settle: 0, enabled: true }],
};

run(
  'checknew',
  async ({ p, check, text, until, fake }) => {
    const PATH = '/data/flight.tlm';
    const attached = () => p.evaluate((f) => window.__tlmSettings.get('checkAttach').files[f] ?? [], PATH);
    const pane = () => text('#stack [data-pane="0"] [data-fchecks]');
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [], mode: 'checks' }]));
    await until(() => !!document.querySelector('#stack [data-pane="0"] [data-fchecks]'));
    check('a set not attached is listed under "Not running on this file", with Run here', await until(() => !!document.querySelector('#stack [data-fchecks] [data-cpidle="Bench limits"] [data-cprun]')) && /Not running on this file/.test(await pane()), await pane());

    // the sidebar's + New set, a check, Save: exactly the owner's steps
    await p.click('[data-rail="checks"]');
    await until(() => !!document.querySelector('#checksBody'));
    await p.click('[data-cnew]');
    await until(() => !!document.querySelector('#recDlg'));
    check('a new set made with a file open starts with This file ticked', await p.isChecked('#recDlg [data-sfile]'));
    await p.fill('#recDlg [data-sname]', 'My checks');
    await p.click('#recDlg [data-kadd]');
    await p.fill('#recDlg .ckrow [data-kf="name"]', 'RPM is positive');
    await p.click('#recDlg [data-ssave]');
    check('saved', await until(() => !document.querySelector('#recDlg')) && (await fake(() => window.__tlmFake.checkSetSaves.at(-1)?.set.name)) === 'My checks');
    check('…and attached to the open file, under its saved name', (await attached()).includes('My checks'), await attached());
    check('the channel-less Checks pane shows its check', await until(() => /RPM is positive/.test(document.querySelector('#stack [data-pane="0"] [data-fchecks]')?.innerText ?? '')), await pane());
    check('…and the core ran it on the file', await until(() => window.__tlmFake.checkRuns.some((r) => r.sets.includes('My checks'))));

    // unticked: saved, not attached; the pane lists it as not running here, and Run here attaches it
    await p.click('[data-cnew]');
    await until(() => !!document.querySelector('#recDlg'));
    await p.fill('#recDlg [data-sname]', 'Later');
    await p.click('#recDlg [data-kadd]');
    await p.fill('#recDlg .ckrow [data-kf="name"]', 'Sats above 4');
    await p.uncheck('#recDlg [data-sfile]');
    await p.click('#recDlg [data-ssave]');
    check('unticked: saved', await until(() => !document.querySelector('#recDlg')) && (await fake(() => window.__tlmFake.checkSetSaves.at(-1)?.set.name)) === 'Later');
    check('…but not attached', !(await attached()).includes('Later'), await attached());
    check('the pane lists it as not running on this file', await until(() => !!document.querySelector('#stack [data-fchecks] [data-cpidle="Later"]')) && !/Sats above 4/.test(await pane()), await pane());
    await p.click('#stack [data-fchecks] [data-cprun="Later"]');
    check('Run here attaches it and the pane shows its check', await until(() => /Sats above 4/.test(document.querySelector('#stack [data-pane="0"] [data-fchecks]')?.innerText ?? '')) && (await attached()).includes('Later'), [await attached(), await pane()]);
    check('…and leaves the list', !(await p.$('#stack [data-fchecks] [data-cpidle="Later"]')));

    // Add check… on a channel: a new set, ticked; cancelled, nothing is attached
    await p.click('[data-rail="explorer"]');
    await p.click('#explorer .row.chan[data-ch="1"] .nm', { button: 'right' });
    await p.evaluate(() => [...document.querySelectorAll('.chanmenu .mi')].find((x) => x.textContent === 'Add check…').click());
    await until(() => !!document.querySelector('#recDlg'));
    check('Add check… starts a new set with This file ticked', await p.isChecked('#recDlg [data-sfile]'));
    await p.click('#recDlg [data-x]');
    check('…and a cancelled one attaches nothing', !(await attached()).includes('battery_v checks'), await attached());

    // with channels, the pane shows only their checks: no such list
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0], mode: 'checks' }]));
    check('a Checks pane with channels has no such list', await until(() => !!document.querySelector('#stack [data-fchecks]')) && !(await p.$('#stack [data-fchecks] [data-cpother]')));
  },
  {
    files: { '/data/flight.tlm': { channels: ['motor_rpm', 'battery_v', 'flight_mode', 'accel_x', 'gps_sats'] } },
    setupArg: [OLD],
    setup: (fake, [OLD]) => {
      fake.checkSets = [OLD];
    },
  },
);
