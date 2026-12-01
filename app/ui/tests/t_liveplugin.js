// A live stream a decoder plugin decodes (owner, Dec 1): the Connect dialog's Decode with picks a loaded decoder plugin
// instead of a format descriptor for serial, UDP and TCP (shown only when one is loaded). It is recorded raw like a
// packet description's stream: the File extension field defaults to the plugin's own, a different one is refused,
// and Sources names the raw file. The fake core stands in for tlmbench-live (its own tests: raw::tests).
import { run } from './lib.js';

const TCP = 'tcp://127.0.0.1:9200';
const row = (name, kind, state, tier = 'wasm') => ({ file: `${name}.wasm`, path: `/plugins/${name}.wasm`, tier, kind, name, version: '0.1.0', description: null, shared: false, folder: null, status: { state } });

run('liveplugin', async ({ p, check, text, fake, until, settingsLS }) => {
  await fake((e) => (window.__tlmFake.sources[e] = { channels: ['volts', 'status'], rate: 100, already: 5 }), TCP);
  await p.click('[data-rail="live"]');
  await p.click('#liveDlg [data-kind="tcp"]');
  await p.fill('#lvHost', '127.0.0.1');
  await p.fill('#lvPortNo', '9200');
  check('no decoder plugin loaded: no Decode with, the descriptor as before', !(await p.$('#lvDecoder')) && !!(await p.$('#lvDesc')));
  await p.keyboard.press('Escape');

  await fake((rows) => {
    window.__tlmFake.plugins = rows;
    window.__tlmFake.decoderPlugins = { demo: { ext: 'demo' } };
  }, [row('demo', 'decoder', 'loaded'), row('align', 'estimator', 'loaded'), row('fast', 'decoder', 'off', 'native')]);
  await p.click('[data-rail="live"]');
  await p.click('#liveDlg [data-kind="tcp"]');
  check('a loaded decoder plugin: Decode with offers it beside a descriptor', await until(() => !!document.getElementById('lvDecoder')));
  const options = await p.$$eval('#lvDecoder option', (o) => o.map((x) => x.textContent));
  check('...only the loaded decoders (not an estimator, not one turned off)', JSON.stringify(options) === JSON.stringify(['A format descriptor', 'The plugin demo']), options);
  await p.fill('#lvHost', '127.0.0.1');
  await p.fill('#lvPortNo', '9200');
  check('Connect waits for a descriptor or a plugin', await p.isDisabled('#lvConnect'));
  await p.selectOption('#lvDecoder', 'demo');
  check('the plugin chosen: no descriptor field, a note instead', !(await p.$('#lvDesc')) && (await text('#lvPluginNote')).includes('Its channels show once data arrives'));
  check('...and Connect is ready without one', await until(() => !document.getElementById('lvConnect').disabled));
  check('the preview names the plugin and the raw recording', await until(() => /demo 0\.1\.0 \(plugin\), recorded as received/.test(document.getElementById('lvPreview')?.textContent ?? '')), await text('#lvPreview'));
  check('...with no Preview a frame (its channels come from what arrives)', !(await p.$('#lvRead')));
  check("File extension defaults to the plugin's own", (await p.getAttribute('#lvExt', 'placeholder')) === 'demo' && (await text('#lvExtNote')).includes('source-N.demo. It reopens through the plugin demo'), await text('#lvExtNote'));

  await p.fill('#lvExt', 'bin');
  await p.click('#lvConnect');
  check('an extension the plugin would not claim is refused, saying which', await until(() => /reads \.demo files/.test(document.getElementById('lvErr')?.textContent ?? '')), await text('#lvErr'));
  await p.fill('#lvExt', '');
  await p.click('#lvConnect');
  await until(() => document.querySelectorAll('[data-live-tab]').length === 1);
  const connects = await fake(() => window.__tlmFake.liveConnects);
  const last = connects.at(-1);
  check('connected through the plugin, no descriptor sent', last.plugin === 'demo' && !last.descriptor && !last.ext, last);
  await p.click('#lvSrcBtn');
  check('Sources names the raw recording', await until(() => document.getElementById('lvFile')?.textContent === 'source-1.demo'), await text('#lvSources'));
  await p.keyboard.press('Escape');

  const form = (await settingsLS()).liveForm;
  check('the dialog remembers the plugin for next time', form?.plugin === 'demo' && form?.kind === 'tcp', form);
});
