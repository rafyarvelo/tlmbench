// Writing a descriptor by hand in the form: each choice goes into the descriptor the form sends (framing, the length
// field, the checksum and compression, the time base), a choice guesses the field a person would pick, a renamed field
// is renamed where the descriptor names it (the time, the events), a cleared unit or scale is left out rather than kept
// empty, and nothing is written until it is asked for.
import { run } from './lib.js';

const BIN = '/data/logs/rig_0930.bin';
const RIG = {
  schema: 1, name: 'Rig', files: [], endian: 'little', header_size: 0, record_size: 24,
  time: { source: 'rate', rate_hz: 100 },
  sequence: 'seq',
  fields: [
    { name: 'mark', type: 'u16', offset: 0 }, { name: 'seq', type: 'u16', offset: 2 }, { name: 'boot_us', type: 'u32', offset: 4 },
    { name: 'rpm', type: 'u16', offset: 8, unit: 'rpm', scale: 2 }, { name: 'time_s', type: 'f32', offset: 12 },
  ],
};

run(
  'descriptoredit',
  async ({ p, check, text, until, fake, visible }) => {
    await fake(([bin, d]) => {
      const f = window.__tlmFake;
      f.bin(bin);
      f.decoders.rig = d;
    }, [BIN, RIG]);
    const sent = () => fake(() => window.__tlmFake.previewed.at(-1));
    /** Waits until the form has sent a descriptor `pred` holds for. */
    const sends = (pred, arg) => until(`(${pred})(window.__tlmFake.previewed.at(-1) ?? {}, ${JSON.stringify(arg ?? null)})`);
    const put = async (sel, v) => { await p.fill(sel, v); await p.press(sel, 'Tab'); };
    const ff = (i, f) => `#dscDlg [data-fi="${i}"] [data-ff="${f}"]`;
    await p.evaluate((b) => window.__tlmApp.openPaths([b]), BIN);
    check('the form opens for a file nothing names', await until(() => !!document.querySelector('#dscDlg')));
    await p.selectOption('#dscPick', '/cache/decoders/rig.toml');
    await until(() => document.querySelectorAll('#dscDlg [data-fi]').length === 5);

    // ----- time: each source, and the field it picks -----
    check('a rate shows its rate and no field', (await p.inputValue('#dscRate')) === '100' && !(await p.$('#dscTimeField')));
    await put('#dscRate', '250');
    check('the rate is sent', await sends((d) => d.time?.source === 'rate' && d.time.rate_hz === 250), (await sent()).time);
    await p.selectOption('#dscTime', 'counter');
    check('a counter takes the whole-number field named like a time, not the float', await sends((d) => d.time?.source === 'counter' && d.time.field === 'boot_us' && d.time.clock_hz === 1e6), (await sent()).time);
    await p.fill('#dscWrap', '1');
    await p.press('#dscWrap', 'Tab');
    check('a counter wraps at 2 or more', await sends((d) => d.time?.wraps_at === 2), (await sent()).time);
    await put('#dscWrap', '');
    check('...and blank is the field\'s own range', await sends((d) => d.time?.source === 'counter' && d.time.wraps_at == null), (await sent()).time);
    await p.selectOption('#dscTime', 'field');
    check('a field in place of it keeps the choice, in µs', await sends((d) => d.time?.source === 'field' && d.time.field === 'boot_us' && d.time.unit === 'us'), (await sent()).time);
    await p.selectOption('#dscTime', 'index');
    check('sample numbers need no field', await sends((d) => JSON.stringify(d.time) === '{"source":"index"}'), (await sent()).time);
    check('...and the preview counts samples', await until(() => document.querySelector('#dscTable tbody tr td')?.textContent === '0'), await text('#dscTable tbody tr td'));
    // with no whole-number field of that kind, a float in seconds
    await put(ff(2, 'name'), 'boots');
    await p.selectOption('#dscTime', 'field');
    check('a float named like a time is taken in seconds', await sends((d) => d.time?.field === 'time_s' && d.time.unit === 's'), (await sent()).time);

    // ----- fields -----
    await p.check(ff(3, 'events'));
    check('Events lists the field', await sends((d) => d.events?.join() === 'rpm'), (await sent()).events);
    await put(ff(3, 'name'), '  speed ');
    check('renamed, its events follow, the spaces gone', await sends((d) => d.fields[3].name === 'speed' && d.events?.join() === 'speed'), await sent());
    await put(ff(4, 'name'), 'clock');
    check('...and the time field\'s name does too', await sends((d) => d.time?.field === 'clock'), (await sent()).time);
    await put(ff(1, 'name'), 'count');
    check('...and the sequence\'s', await sends((d) => d.sequence === 'count'), (await sent()).sequence);
    await p.uncheck(ff(3, 'events'));
    check('Events off takes it out', await sends((d) => (d.events ?? []).length === 0), (await sent()).events);
    await put(ff(3, 'unit'), ' ');
    await put(ff(3, 'scale'), '');
    check('a cleared unit and scale are left out', await sends((d) => !('unit' in d.fields[3]) && !('scale' in d.fields[3])), (await sent()).fields[3]);
    check('...and read as none and 1', (await p.inputValue(ff(3, 'unit'))) === '' && (await p.inputValue(ff(3, 'scale'))) === '1', [await p.inputValue(ff(3, 'unit')), await p.inputValue(ff(3, 'scale'))]);
    await put(ff(3, 'value_offset'), '-5');
    await put(ff(3, 'offset'), '-3');
    check('a value offset may be negative, a byte offset not', await sends((d) => d.fields[3].value_offset === -5 && d.fields[3].offset === 0), (await sent()).fields[3]);
    await put(ff(3, 'offset'), '8');
    await p.selectOption(ff(3, 'type'), 'f32');
    check('a float takes no bits', await until((s) => document.querySelector(s)?.disabled, ff(3, 'bits')));
    await p.selectOption(ff(3, 'type'), 'u16');
    await put('#dscHeader', '24');
    check('the file\'s header is skipped', await sends((d) => d.header_size === 24), (await sent()).header_size);
    await put('#dscHeader', '-1');
    check('...and is never less than none', await sends((d) => d.header_size === 0), (await sent()).header_size);

    // ----- packets, by hand -----
    await p.selectOption('#dscFraming', 'packets');
    check('Packets asks for its framing', await sends((d) => d.packets?.header_size === 2 && d.packets.checksum === 'none'), (await sent()).packets);
    await put('#dscSync', ' a55a ');
    await put('#dscPHeader', '4');
    await p.selectOption('#dscLen', 'payload');
    check('a length field starts after the sync word', await sends((d) => d.packets?.sync === 'A55A' && d.packets.header_size === 4 && d.packets.length?.counts === 'payload' && d.packets.length.offset === 2 && d.packets.length.type === 'u16'), (await sent()).packets);
    await put('#dscLenAt', '3');
    await p.selectOption('#dscLenType', 'u8');
    await p.selectOption('#dscLen', 'packet');
    check('counting the whole packet keeps where it is and its type', await sends((d) => d.packets?.length?.counts === 'packet' && d.packets.length.offset === 3 && d.packets.length.type === 'u8'), (await sent()).packets);
    await p.selectOption('#dscLen', 'none');
    check('None takes it out', await sends((d) => d.packets && !('length' in d.packets)), (await sent()).packets);
    await p.selectOption('#dscComp', { index: 1 });
    check('the compression is sent', await sends((d) => d.packets?.compression !== 'none'), (await sent()).packets);
    await put('#dscSync', '');
    check('no sync word is none, not an empty one', await sends((d) => d.packets && d.packets.sync == null), (await sent()).packets);
    await p.selectOption('#dscFraming', 'records');
    check('Fixed-width records again: the framing is gone', await sends((d) => !d.packets), (await sent()).packets);

    // ----- nothing written without being asked -----
    check('nothing is saved yet', (await fake(() => window.__tlmFake.savedDescriptors.length)) === 0);
    await p.keyboard.press('Escape');
    check('Escape closes the form', await until(() => !document.querySelector('#dscDlg')) && !(await visible('#dscDlg')));
    check('...and the saved descriptor is as it was', JSON.stringify(await fake(() => window.__tlmFake.decoders.rig)) === JSON.stringify(RIG) && (await fake(() => window.__tlmFake.savedDescriptors.length)) === 0);

    // a file with no sync word in it
    await fake(() => window.__tlmFake.bin('/data/logs/noise.bin', { bytes: Uint8Array.from({ length: 512 }, (_, k) => (k * k * 7 + (k >> 3)) & 255) }));
    await p.evaluate(() => window.__tlmApp.openPaths(['/data/logs/noise.bin']));
    await until(() => /noise\.bin/.test(document.querySelector('#dscDlg header')?.textContent ?? ''));
    await p.click('#dscFind');
    check('Find frames says when no sync word repeats', await until(() => /No repeating sync word found/.test(document.querySelector('#dscFound')?.textContent ?? '')), await text('#dscFound'));
    check('...and leaves the framing as it was', (await p.inputValue('#dscFraming')) === 'records', await p.inputValue('#dscFraming'));
  },
  { files: { '/data/logs/other.csv': { channels: ['a', 'b'] } }, launch: null, settings: { folder: '/data/logs' } },
);
