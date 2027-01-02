// A spectrogram's picture (src/spectrogram.ts): the core's bytes read, its amplitudes as colours with blanks left see-through,
// what is under a pointer, and the frequencies an axis may show. No browser and no core.
import { checker } from './browserhost.mjs';

const { check, done } = checker('spectrumpicture');
const { ampAt, bandOf, decodeSpectrogram, hzText, nextAsk, pixels, ramp, rgbOf, scaleOf, shows } = await import('../src/spectrogram.ts');
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** A reply of 2 columns by 3 rows, 0 to 30 Hz over 0 to 200 ns; `amp` column by column, lowest first. */
function reply(amp, { peak = null, cols = 2, rows = 3 } = {}) {
  const b = new ArrayBuffer(104 + 4 * amp.length);
  const v = new DataView(b);
  [...'TLMG'].forEach((c, k) => v.setUint8(k, c.charCodeAt(0)));
  v.setUint32(4, cols, true);
  v.setUint32(8, rows, true);
  v.setUint32(12, 64, true);
  v.setUint32(16, peak ? 1 : 0, true);
  v.setBigInt64(24, 0n, true);
  v.setBigInt64(32, 200n, true);
  v.setFloat64(40, 60, true);
  v.setFloat64(48, 0, true);
  v.setFloat64(56, 30, true);
  v.setFloat64(64, 0.25, true);
  v.setUint32(20, 1, true);
  v.setFloat64(96, 0.5, true);
  if (peak) v.setBigInt64(72, peak.t, true), v.setFloat64(80, peak.hz, true), v.setFloat64(88, peak.amp, true);
  new Float32Array(b, 104).set(amp);
  return b;
}

// ---------- the bytes ----------
const s = decodeSpectrogram(reply([1, 10, 0, NaN, 0.01, 5], { peak: { t: 50n, hz: 15, amp: 10 } }));
check('the size, window, rate, times and frequencies are read', same([s.cols, s.rows, s.window, s.rate, String(s.t0), String(s.t1), s.lo, s.hi, s.read], [2, 3, 64, 60, '0', '200', 0, 30, 0.25]), s.cols);
check('the strongest cell too', s.peak.t === 50n && s.peak.hz === 15 && s.peak.amp === 10);
check('none when the core says none', decodeSpectrogram(reply([0, 0, 0, 0, 0, 0])).peak === null);
const bad = (b) => { try { decodeSpectrogram(b); return ''; } catch (e) { return e.message; } };
check('other bytes are refused', /not a spectrogram/.test(bad(new ArrayBuffer(8))) && /not a spectrogram/.test(bad(new ArrayBuffer(200))));

// ---------- colours ----------
check('a theme colour is read in full and as the build shortens it', same(rgbOf(' #1a2b3c'), [26, 43, 60]) && same(rgbOf('#fff'), [255, 255, 255]) && same(rgbOf('#0af'), [0, 170, 255]), [rgbOf(' #1a2b3c'), rgbOf('#fff'), rgbOf('#0af')]);
const line = ramp([[0, 0, 0], [100, 0, 0], [200, 200, 200]], 5);
check('the ramp runs through its stops in even steps', same(line, [[0, 0, 0], [50, 0, 0], [100, 0, 0], [150, 100, 100], [200, 200, 200]]), line);
check('the scale runs from the strongest down the decibels asked for', same(scaleOf(s, 20), { lo: 1, hi: 10 }) && Math.abs(scaleOf(s).lo - 0.01) < 1e-12);
check('nothing but zeros has no scale', scaleOf(decodeSpectrogram(reply([0, 0, 0, 0, 0, 0]))) === null);
const px = pixels(s, 20, ramp([[0, 0, 0], [255, 255, 255]], 256));
const at = (c, r) => [...px.slice(4 * (r * 2 + c), 4 * (r * 2 + c) + 4)];
check('the highest frequency is on top', same(at(0, 1), [255, 255, 255, 255]) && same(at(0, 2), [0, 0, 0, 255]), [at(0, 1), at(0, 2)]);
check('a cell with nothing to show is see-through', same(at(1, 2), [0, 0, 0, 0]), at(1, 2));
check('a zero and one under the scale are the weakest colour', same(at(0, 0), [0, 0, 0, 255]) && same(at(1, 1), [0, 0, 0, 255]));
check('half the amplitude is 6 dB down', at(1, 0)[0] === Math.round((1 + (20 * Math.log10(0.5)) / 20) * 255), at(1, 0));
check('zeros alone are drawn as the weakest', pixels(decodeSpectrogram(reply([0, 0, 0, 0, 0, 0])), 20, line).every((v, k) => v === (k % 4 === 3 ? 255 : 0)));
check('whether there is anything to show', shows(s) && !shows(decodeSpectrogram(reply(Array(6).fill(NaN)))));

check('what is left out, and why, is read from the reply', s.uneven === 0.5 && s.absent === true, [s.uneven, s.absent]);

// ---------- under the pointer ----------
check('the amplitude under a pointer', ampAt(s, 20n, 15) === 10 && ampAt(s, 150n, 25) === 5);
check('none in a blank cell or outside the picture', [ampAt(s, 150n, 5), ampAt(s, 200n, 5), ampAt(s, -1n, 5), ampAt(s, 20n, 30), ampAt(s, 20n, -1)].every((x) => x === null));
check('frequencies with the digits that tell them apart', same([hzText(12.3456, 0.5), hzText(12.3456), hzText(1234.6, 1), hzText(0), hzText(0.01234), hzText(250, 20)], ['12.3 Hz', '12.3 Hz', '1.235 kHz', '0 Hz', '0.0123 Hz', '250 Hz']), [hzText(12.3456, 0.5), hzText(12.3456), hzText(1234.6, 1), hzText(0), hzText(0.01234), hzText(250, 20)]);

// ---------- asking ----------
check('a moving view asks every 120 ms', nextAsk(1000, 1030, false) === 1120 && nextAsk(1000, 1900, false) === 1120);
check('on the page’s own thread it leaves the page as long as the last one took', nextAsk(1000, 1030, true) === 1120 && nextAsk(1000, 1900, true) === 2800);

// ---------- the axis ----------
check('a band stays inside what there is', same(bandOf(-5, 10, 50), [0, 10]) && same(bandOf(20, 90, 50), [20, 50]));
check('all of it is no band', bandOf(0, 50, 50) === undefined && bandOf(-9, 90, 50) === undefined);
check('and it never closes', same(bandOf(10, 10, 50), [10, 10.05]) && same(bandOf(60, 70, 50), [49.95, 50]), [bandOf(10, 10, 50), bandOf(60, 70, 50)]);
check('a band of nothing is none', bandOf(NaN, 5, 50) === undefined);
done();
