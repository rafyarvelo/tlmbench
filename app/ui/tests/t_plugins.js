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
    { key: 'label', label: 'Label', help: null, kind: 'text', default: '' },
  ],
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
