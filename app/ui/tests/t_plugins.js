// Plugins, step 5.9: Settings lists them with tier and version (a native one stays off until you turn it on, a
// folder's native one is refused, a broken one says why), Open folder and Rescan, and an alignment plugin in the
// Alignment section (chosen, its parameters, remembered with the pair). The fake core stands in for `tlmbench-plugin`;
// the Rust side has its own tests (crates/plugin/tests).
import { run } from './lib.js';

const DIR = '/data/runs';
const A = `${DIR}/flight.tlm`;
const B = `${DIR}/gps.tlm`;
const files = {
  [A]: {},
  [B]: { channels: ['lat', 'lon', 'accel_x'], units: ['deg', 'deg', 'g'], samples: 20000, rate: 100 },
};
run(
  'plugins',
  async ({ p, check, text, visible, fake, until, settingsLS }) => {
    const calls = (k) => fake((k) => window.__tlmFake[k], k);
    await p.click('[data-rail="settings"]');
    check('Settings lists every plugin file', await until(() => document.querySelectorAll('[data-plugin]').length === 7), await p.$$eval('[data-plugin]', (r) => r.map((x) => x.dataset.plugin)));
    const line = (f) => p.$eval(`[data-plugin="${f}"]`, (e) => e.textContent.replace(/\s+/g, ' ').trim());
    check('a WASM decoder shows its name, version, kind and tier', /demo 0\.1\.0 · Decoder · WASM, sandboxed/.test(await line('my_decoder.wasm')), await line('my_decoder.wasm'));
    check('a payload plugin says so (D-ingest-09)', /demo-payload 0\.1\.0 · Payload · WASM, sandboxed/.test(await line('my_payload.wasm')), await line('my_payload.wasm'));
    check('an alignment plugin says so, and its description', /peak.*Alignment · WASM, sandboxed.*Lines files up/.test(await line('my_estimator.wasm')), await line('my_estimator.wasm'));
    check('a native plugin is off and says it is not loaded', /Native, runs with your rights/.test(await line('libfast.dylib')) && /Off/.test(await line('libfast.dylib')) && !(await p.isChecked('[data-pluginon="libfast.dylib"]')), await line('libfast.dylib'));
    check('a plugin that will not load says why', /not a plugin component/.test(await text('[data-plugin="bad.wasm"] [data-plugwhy]')));
    check('the folder\'s native plugin is refused, with no switch', /only from your own/.test(await text('[data-plugin="shared.so"] [data-plugwhy]')) && !(await p.$('[data-pluginon="shared.so"]')));
    check('a folder\'s plugin says where it came from', /from this folder/.test(await line('shared.so')));

    // a folder's plugins wait for your OK
    check("a folder's plugin is listed, not loaded, and says why", /Not loaded until you trust/.test(await text('[data-plugin="team.wasm"] [data-plugwhy]')), await line('team.wasm'));
    check('the folder asks once for all of them', /waiting for your OK/.test(await text('[data-plugfolder]')) && (await p.$$('[data-plugtrust]')).length === 1, await text('[data-plugfolder]'));
    await p.click('[data-plugtrust]');
    check('Trust rescans with the folder trusted', await until(() => window.__tlmFake.trustedFolders?.join() === '/data/.tlmbench/plugins'), await calls('trustedFolders'));
    check('it is remembered in settings', (await settingsLS()).trustedPluginFolders?.join() === '/data/.tlmbench/plugins', (await settingsLS()).trustedPluginFolders);
    check('and the plugin loads, as a decoder', (await until(() => /Decoder · WASM/.test(document.querySelector('[data-plugin="team.wasm"]')?.textContent ?? ''))) && /trusted/.test(await text('[data-plugfolder]')), await line('team.wasm'));
    await p.click('[data-plugdistrust]');
    check('Stop trusting puts it back to waiting', (await until(() => /Not loaded until you trust/.test(document.querySelector('[data-plugin="team.wasm"] [data-plugwhy]')?.textContent ?? ''))) && (await settingsLS()).trustedPluginFolders?.length === 0);

    // the files and settings a plugin asks for
    const ask = '[data-plugask="my_payload.wasm"]';
    const chosen = () => fake(() => window.__tlmFake.choices?.at(-1));
    check('a plugin that asks for files and settings has a line for each, one that asks for none has none', (await p.$$eval(`${ask} [data-plugfile], ${ask} [data-plugset]`, (r) => r.length)) === 6 && (await p.$$('[data-plugask]')).length === 1, await p.$$eval('[data-plugask]', (r) => r.map((x) => x.textContent)));
    check('a file found by name says where it comes from; a needed one that is only ever chosen says so', /From the recording's folder \(\*\.def\)/.test(await text(`${ask} [data-plugfile="companion"]`)) && /Needed: choose a file/.test(await text(`${ask} [data-plugfile="table"]`)), await text(ask));
    check("each setting starts at the plugin's default", (await p.inputValue(`${ask} [data-plugset="scale"] input`)) === '1' && (await p.isChecked(`${ask} [data-plugset="hold"] input`)) && (await p.inputValue(`${ask} [data-plugset="unit"] select`)) === 'V');
    await p.fill(`${ask} [data-plugset="scale"] input`, '2.5');
    await p.press(`${ask} [data-plugset="scale"] input`, 'Tab');
    check("a number is kept when you leave the field, under the plugin's own key", (await until(() => window.__tlmFake.choices?.at(-1)?.choice.settings.scale === '2.5')) && (await chosen()).key === 'demo-payload', await chosen());
    check('and it says when it counts', await until(() => /files you open from now on/.test(document.querySelector('[data-plugasknote]')?.textContent ?? '')), await text(ask));
    await p.fill(`${ask} [data-plugset="scale"] input`, 'loud');
    await p.press(`${ask} [data-plugset="scale"] input`, 'Tab');
    check("what isn't a number is refused and the last value comes back", (await until(() => /takes a number/.test(document.querySelector('[data-plugasknote]')?.textContent ?? ''))) && (await p.inputValue(`${ask} [data-plugset="scale"] input`)) === '2.5' && (await chosen()).choice.settings.scale === '2.5', await text(ask));
    await p.uncheck(`${ask} [data-plugset="hold"] input`);
    await p.selectOption(`${ask} [data-plugset="unit"] select`, 'mV');
    check('a toggle and a choice are kept with the rest', await until(() => ((s) => s.hold === 'false' && s.unit === 'mV' && s.scale === '2.5')(window.__tlmFake.choices.at(-1).choice.settings)), await chosen());
    await p.check(`${ask} [data-plugset="hold"] input`);
    check("a value set back to the default isn't kept", await until(() => !('hold' in window.__tlmFake.choices.at(-1).choice.settings)), await chosen());
    await fake(() => (window.__tlmFake.pick = '/cal/bench table.bin'));
    await p.click(`${ask} [data-plugpick="table"]`);
    check('Choose… keeps the file picked and shows its name', await until(() => window.__tlmFake.choices.at(-1).choice.files.table === '/cal/bench table.bin' && /bench table\.bin/.test(document.querySelector('[data-plugfile="table"]')?.textContent ?? '')), await text(ask));
    await p.click(`${ask} [data-plugclear="table"]`);
    check('Clear forgets it', await until(() => !('table' in window.__tlmFake.choices.at(-1).choice.files) && !document.querySelector('[data-plugclear]')), await chosen());
    await fake(() => (window.__tlmFake.chooseFails = 'settings.toml: not saved'));
    await p.selectOption(`${ask} [data-plugset="unit"] select`, 'V');
    check("a choice the core can't keep says why", await until(() => /not saved/.test(document.querySelector('[data-plugasknote]')?.textContent ?? '')), await text(ask));
    check('and the list shows the value kept', await until(() => document.querySelector('[data-plugask="my_payload.wasm"] [data-plugset="unit"] select').value === 'mV'), await p.inputValue(`${ask} [data-plugset="unit"] select`));
    await p.click(`${ask} [data-plugset="hold"] input`);
    check('so does a switch', await until(() => document.querySelector('[data-plugask="my_payload.wasm"] [data-plugset="hold"] input').checked));
    await p.fill(`${ask} [data-plugset="scale"] input`, '8');
    await p.press(`${ask} [data-plugset="scale"] input`, 'Tab');
    check('and a number', await until(() => document.querySelector('[data-plugask="my_payload.wasm"] [data-plugset="scale"] input').value === '2.5'), await p.inputValue(`${ask} [data-plugset="scale"] input`));
    await fake(() => (window.__tlmFake.chooseFails = null));

    // two changes made before the first is kept both count
    await fake(() => {
      const set = (key, fn) => fn(document.querySelector(`[data-plugask="my_payload.wasm"] [data-plugset="${key}"] :is(input, select)`));
      set('hold', (e) => e.click());
      set('scale', (e) => ((e.value = '7'), e.dispatchEvent(new Event('change', { bubbles: true }))));
    });
    check('two quick changes both count', await until(() => ((s) => s.hold === 'false' && s.scale === '7')(window.__tlmFake.choices.at(-1).choice.settings)), await chosen());

    // another window's Settings
    await fake(() => window.__tlmFake.chosenElsewhere('demo-payload', { settings: { hold: 'false', scale: '9', unit: 'mV' }, files: {} }));
    check("another window's change shows here", await until(() => document.querySelector('[data-plugask="my_payload.wasm"] [data-plugset="scale"] input').value === '9'));
    await p.fill(`${ask} [data-plugset="scale"] input`, '7');
    await p.press(`${ask} [data-plugset="scale"] input`, 'Tab');
    await until(() => window.__tlmFake.choices.at(-1).choice.settings.scale === '7');
    await fake(() => window.__tlmFake.chosenElsewhere('demo-payload', { settings: { hold: 'true', scale: '7', unit: 'mV' }, files: {} }));
    await until(() => document.querySelector('[data-plugask="my_payload.wasm"] [data-plugset="hold"] input').checked);
    await p.uncheck(`${ask} [data-plugset="hold"] input`);
    check("and a change here keeps the other window's", await until(() => ((s) => s.hold === 'false' && s.scale === '7' && s.unit === 'mV')(window.__tlmFake.choices.at(-1).choice.settings)), await chosen());

    // sharing them with a folder (owner, Dec 23)
    check('with no folder open there is nothing to share them with', !(await p.$('[data-plugfoldersets]')));
    await p.fill(`${ask} [data-plugset="label"] input`, 'my rig');
    await p.press(`${ask} [data-plugset="label"] input`, 'Tab');
    await until(() => window.__tlmFake.choices.at(-1).choice.settings.label === 'my rig');
    const rail = async (name) => {
      if ((await p.getAttribute(`[data-rail="${name}"]`, 'aria-pressed')) !== 'true') await p.click(`[data-rail="${name}"]`);
    };
    const openFolder = async (from) => {
      await fake(([d, from]) => ((window.__tlmFake.pickFolder = d), (window.__tlmFake.cfgFrom = { categories: [], widgets: [], ...from })), [DIR, from]);
      const n = await fake(() => window.__tlmFake.cfgCalls.filter((c) => c.cmd === 'use').length);
      await rail('explorer');
      await p.click('#exFolder');
      if (await p.$('.exmenu [data-ex="refresh"]')) await p.click('.exmenu [data-ex="refresh"]');
      await until((n) => window.__tlmFake.cfgCalls.filter((c) => c.cmd === 'use').length > n, n);
      await rail('settings');
      await until((a) => !!document.querySelector(a), ask);
    };
    const own = () => fake(() => window.__tlmFake.cfgCalls.filter((c) => c.cmd === 'scan' || c.cmd === 'share').at(-1)?.own.plugin_settings);
    await openFolder({});
    await fake(() => (window.__tlmFake.cfgRows = [{ kind: 'plugin-settings', key: 'plugin-settings/demo-payload.toml', name: 'demo-payload', state: 'new', detail: 'hold false, scale 7, unit mV' }]));
    await p.click(`${ask} [data-plugshare]`);
    check('Share with this folder… opens Share, with the values it would write', await until(() => /hold false, scale 7, unit mV/.test(document.querySelector('[data-share-row="plugin-settings:plugin-settings/demo-payload.toml"]')?.textContent ?? '')), await text('#shareDlg'));
    check('it offers every setting as it is now, and never a personal one', JSON.stringify(await own()) === '{"demo-payload":{"scale":"7","hold":"false","unit":"mV"}}', await own());
    check('nothing is shared until picked', await p.$eval('[data-share-row^="plugin-settings"] select', (s) => s.value) === '');
    await p.selectOption('[data-share-row^="plugin-settings"] select', 'share');
    await p.click('#shareGo');
    check('and then it is', await until(() => window.__tlmFake.cfgCalls.some((c) => c.cmd === 'share' && c.keys.join() === 'plugin-settings:plugin-settings/demo-payload.toml')));
    await p.keyboard.press('Escape');

    await openFolder({ plugin_settings: { 'demo-payload': { scale: '40', label: 'theirs' }, gone: { x: '1' } } });
    const off = (k) => p.$eval(`${ask} [data-plugset="${k}"] :is(input, select)`, (e) => [e.disabled, e.type === 'checkbox' ? String(e.checked) : e.value].join());
    check("a folder's value shows greyed, as the folder's; what it doesn't set stays yours", (await until((a) => document.querySelector(`${a} [data-plugset="scale"] input`)?.disabled, ask)) && (await off('scale')) === 'true,40' && (await off('unit')) === 'false,mV' && /From the folder/.test(await text(`${ask} [data-plugset="scale"]`)), { scale: await off('scale'), unit: await off('unit'), line: await text(`${ask} [data-plugset="scale"]`) });
    check('a personal setting is never taken from a folder', (await off('label')) === 'false,my rig', await off('label'));
    await p.click(`${ask} [data-plugmine]`);
    check('Use mine instead brings yours back, for this folder alone', (await until((a) => document.querySelector(`${a} [data-plugset="scale"] input`)?.disabled === false, ask)) && (await off('scale')) === 'false,7' && (await chosen()).choice.mine.join() === `${DIR}/.tlmbench` && (await chosen()).choice.settings.scale === '7', await chosen());
    await p.click(`${ask} [data-plugtheirs]`);
    check("Use the folder's goes back", (await until((a) => document.querySelector(`${a} [data-plugset="scale"] input`)?.disabled, ask)) && (await chosen()).choice.mine.length === 0, await chosen());
    // sharing yours over the folder's: yours over its, other plugins' as they are, and yours set aside no more
    await p.click(`${ask} [data-plugmine]`);
    await until(() => window.__tlmFake.choices.at(-1).choice.mine.length === 1);
    await fake(() => (window.__tlmFake.cfgRows = [{ kind: 'plugin-settings', key: 'plugin-settings/demo-payload.toml', name: 'demo-payload', state: 'changed', detail: 'scale 7' }]));
    await p.click(`${ask} [data-plugshare]`);
    await until(() => !!document.querySelector('[data-share-row^="plugin-settings"] select'));
    check("another plugin's settings in the folder are offered as they are", JSON.stringify((await own()).gone) === '{"x":"1"}' && (await own())['demo-payload'].scale === '7', await own());
    await p.selectOption('[data-share-row^="plugin-settings"] select', 'share');
    await p.click('#shareGo');
    check("once shared, the folder's (now yours) count again", await until(() => window.__tlmFake.choices.at(-1).choice.mine.length === 0), await chosen());
    await p.keyboard.press('Escape');
    await fake(() => (window.__tlmFake.chooseFails = 'settings.toml: read-only'));
    await p.click(`${ask} [data-plugmine]`);
    check("setting a folder's aside that can't be kept says why", await until(() => /read-only/.test(document.querySelector('[data-plugasknote]')?.textContent ?? '')));
    await fake(() => (window.__tlmFake.chooseFails = null));

    // turning a native plugin on
    await p.check('[data-pluginon="libfast.dylib"]');
    check('turning it on rescans with it on', await until(() => window.__tlmFake.nativeOn?.join() === 'libfast.dylib'), await calls('nativeOn'));
    check('it is remembered in settings', (await settingsLS()).nativePlugins?.join() === 'libfast.dylib', (await settingsLS()).nativePlugins);
    check('and it no longer says off', await until(() => !/Off/.test(document.querySelector('[data-plugin="libfast.dylib"]')?.textContent ?? '')));
    await p.uncheck('[data-pluginon="libfast.dylib"]');
    check('turning it off again forgets it', await until(() => window.__tlmFake.nativeOn?.length === 0) && (await settingsLS()).nativePlugins?.length === 0);

    // Open folder, Rescan
    await p.click('#pluginsOpen');
    check('Open folder asks the core to reveal it', await until(() => window.__tlmFake.pluginsRevealed === 1), await calls('pluginsRevealed'));
    const n = await calls('scans');
    await p.click('#pluginsRescan');
    check('Rescan reads the folders again', await until((n) => window.__tlmFake.scans > n, n));
    // hot reload: the core read a changed plugins folder by itself; Settings follows without Rescan
    await fake(() => {
      window.__tlmFake.plugins = [...window.__tlmFake.plugins, { file: 'rebuilt.wasm', path: '/plugins/rebuilt.wasm', tier: 'wasm', kind: 'decoder', name: 'rebuilt', version: '0.2.0', description: null, shared: false, status: { state: 'loaded' } }];
      window.__tlmFake.pluginsChanged();
    });
    check('a plugin built again shows by itself, and a note says so', await until(() => !!document.querySelector('[data-plugin="rebuilt.wasm"]') && /Plugins changed on disk/.test(document.querySelector('#wsNote')?.textContent ?? '')), await p.evaluate(() => document.querySelector('#wsNote')?.textContent));

    // an alignment plugin in the Alignment section
    await fake((d) => (window.__tlmFake.pickFolder = d), DIR);
    await p.click('[data-rail="explorer"]');
    await p.click('#exFolder');
    await p.dblclick(`#explorer .row.file[data-path="${A}"]`);
    await until(() => document.querySelector('#wsTabs [aria-selected=true] .nm')?.textContent === 'flight.tlm');
    await p.click(`#explorer .row.file[data-path="${B}"]`);
    await p.click('#explorer .row.file.sel', { button: 'right' });
    await p.click('.filemenu [data-fm="add"]');
    await until(() => document.querySelectorAll('#explorer .row.slot').length === 2);
    await p.click('#explorer .row.slot[data-slot="2"]');
    const options = await p.$$eval('[data-falign="2"] option', (o) => o.map((x) => x.value));
    check('the Alignment list offers the loaded estimator, not the decoder or the broken one', options.includes('plugin:peak') && options.length === 8 && !options.some((o) => /demo|bad/.test(o)), options);
    await fake(() => (window.__tlmFake.alignResults.plugin = { knots: [['0', '2500000000']], residuals: [], quality: 1, note: 'Peaks of accel_x matched' }));
    await p.selectOption('[data-falign="2"]', 'plugin:peak');
    check('choosing it asks the core for that plugin', await until(() => window.__tlmFake.aligns.at(-1)?.method.method === 'plugin'), await calls('aligns'));
    const last = async () => (await calls('aligns')).at(-1).method;
    check('with its name and no parameters yet', (await last()).name === 'peak' && (await last()).params === '', await last());
    check('its note shows, and the result can be kept or undone', await until(() => /Peaks of accel_x matched/.test(document.querySelector('.align .anote')?.textContent ?? '')) && (await visible('[data-preview]')));
    await p.fill('[data-fparams="2"]', '{"channel": "accel_x"}');
    await p.press('[data-fparams="2"]', 'Tab');
    check('its parameters go with the next run', await until(() => window.__tlmFake.aligns.at(-1)?.method.params === '{"channel": "accel_x"}'), await last());
    check('the file\'s summary names the plugin', /peak/.test(await text('#explorer .row.slot[data-slot="2"] [data-asum]')), await text('#explorer .row.slot[data-slot="2"] [data-asum]'));
    check('the pair is saved with the plugin and its parameters', await until(() => window.__tlmFake.timemaps.at(-1)?.plugin === 'peak' && window.__tlmFake.timemaps.at(-1)?.params === '{"channel": "accel_x"}'), await calls('timemaps'));
  },
  {
    files,
    launch: null,
    setup: (fake) => {
      // what one plugin asks for: two files (one found by name, one only ever chosen) and a setting of each kind
      const ASKS = {
        files: [
          { id: 'companion', name: '*.def', label: 'Message definition', required: true },
          { id: 'table', name: '', label: 'Calibration table', required: true },
        ],
        settings: [
          { key: 'scale', label: 'Scale', help: 'Multiplies every value', kind: 'number', default: '1' },
          { key: 'hold', label: 'Hold values', help: null, kind: 'toggle', default: 'true' },
          { key: 'unit', label: 'Unit', help: null, kind: 'choice', choices: ['V', 'mV'], default: 'V' },
          { key: 'label', label: 'Label', help: null, kind: 'text', default: '', personal: true },
        ],
      };
      fake.pluginFiles = [
        { file: 'my_decoder.wasm', path: '/plugins/my_decoder.wasm', tier: 'wasm', kind: 'decoder', name: 'demo', version: '0.1.0', description: 'The template\'s made-up DEMO format', shared: false, status: { state: 'loaded' } },
        { file: 'my_estimator.wasm', path: '/plugins/my_estimator.wasm', tier: 'wasm', kind: 'estimator', name: 'peak', version: '0.1.0', description: 'Lines files up on the moment a channel peaks', shared: false, status: { state: 'loaded' } },
        { file: 'my_payload.wasm', path: '/plugins/my_payload.wasm', tier: 'wasm', kind: 'payload', name: 'demo-payload', version: '0.1.0', description: 'Status packets and packed integers', shared: false, status: { state: 'loaded' }, choice_key: 'demo-payload', choice: { settings: {}, files: {} }, needs: ASKS },
        { file: 'libfast.dylib', path: '/plugins/libfast.dylib', tier: 'native', kind: 'decoder', name: 'libfast', version: null, description: null, shared: false, status: { state: 'off' } },
        { file: 'bad.wasm', path: '/plugins/bad.wasm', tier: 'wasm', kind: null, name: 'bad', version: null, description: null, shared: false, status: { state: 'failed', why: '/plugins/bad.wasm: not a plugin component (unknown binary)' } },
        { file: 'shared.so', path: '/data/.tlmbench/plugins/shared.so', tier: 'native', kind: 'decoder', name: 'shared', version: null, description: null, shared: true, folder: '/data/.tlmbench/plugins', status: { state: 'failed', why: 'Native plugins load only from your own plugins folder' } },
        { file: 'team.wasm', path: '/data/.tlmbench/plugins/team.wasm', tier: 'wasm', kind: null, kindWhenTrusted: 'decoder', name: 'team', version: null, description: null, shared: true, folder: '/data/.tlmbench/plugins', waiting: true, status: { state: 'untrusted' } },
      ];
      fake.plugins = fake.pluginFiles;
    },
  },
);
