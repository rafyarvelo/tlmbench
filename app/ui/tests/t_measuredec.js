// Small numbers in Measure (owner, rc.4: a std dev at the 6th decimal read 0.000): a measurement keeps at least three
// significant digits beyond the channel's decimals, and a channel whose values differ only far down gets decimals
// enough to tell them apart.
import { run } from './lib.js';

run('measuredec', async ({ p, check, fake, until, wait }) => {
  const learn = (ch, lo, hi) => p.evaluate(([ch, lo, hi]) => window.__tlmApp.learnDecimals(99, ch, lo, hi), [ch, lo, hi]);
  const m = (ch, v) => p.evaluate(([ch, v]) => window.__tlmApp.fmtMeasure(99, ch, v), [ch, v]);
  await learn(0, -2, 12);
  check('a channel around 10 shows 2 decimals', (await m(0, 7.25)) === '7.25', await m(0, 7.25));
  check('...but a std dev of 0.000004 on it keeps three digits', (await m(0, 0.0000041234)) === '0.00000412', await m(0, 0.0000041234));
  check('...a tiny one goes to exponent form', (await m(0, 4.2e-12)) === '4.20e-12', await m(0, 4.2e-12));
  check('...zero stays in the channel\'s decimals', (await m(0, 0)) === '0.00', await m(0, 0));
  await learn(1, 1.000004, 1.000006);
  check('values that differ at the 6th decimal get the decimals to show it', (await m(1, 1.0000051)) === '1.00000510', await m(1, 1.0000051));
  await learn(2, -0.5, 0.5);
  check('an ordinary range keeps its decimals', (await m(2, 0.123456)) === '0.1235', await m(2, 0.123456));

  // owner's macOS pass (Dec 21): decimals came from whichever view drew a channel first, so the same file read 59.99 one
  // day and 59.990 the next; the whole file's range now settles them, and no view changes them after
  const learnWhole = (ch, lo, hi) => p.evaluate(([ch, lo, hi]) => window.__tlmApp.learnDecimals(99, ch, lo, hi, true), [ch, lo, hi]);
  await learn(3, 59.5, 60.4);
  check('a narrow first view gives more decimals', (await m(3, 59.99)) === '59.990', await m(3, 59.99));
  await learnWhole(3, 40, 61);
  check("the whole file's range replaces them", (await m(3, 59.99)) === '59.99', await m(3, 59.99));
  await learn(3, 59.5, 60.4);
  check('and a view drawn after it leaves them', (await m(3, 59.99)) === '59.99', await m(3, 59.99));
  await learnWhole(3, 59.5, 60.4);
  check('as does a second whole-file range', (await m(3, 59.99)) === '59.99', await m(3, 59.99));

  // 1.0.0's pass: speed at A read 22.38 in the Cursors panel and 22.378 in a Values tile. What was written before the
  // whole file's range came kept its decimals; here the range comes a second late, and both are written again (channel 5 isn't in the pane the file opens with, so the narrow view is the first to draw it)
  await fake(() => (window.__tlmFake.slowIf = (cmd, a) => (cmd === 'stats' && a.channels.includes(5) && BigInt(a.span.t1) - BigInt(a.span.t0) > 1_000_000_000n ? 1200 : 0)));
  await p.evaluate(() => {
    window.__tlmApp.setPanes([{ channels: [5], mode: 'cv' }]);
    // 40 ms where the channel is near its highest: a narrow view asks for a decimal more than the whole file
    const t0 = BigInt(window.__tlmApp.view().t0) + 7_600_000_000n;
    window.__tlmApp.setCursor('A', String(t0 + 20_000_000n));
    window.__tlmApp.setView(String(t0), String(t0 + 40_000_000n));
  });
  const read = () => p.evaluate(() => [document.querySelector('#stack [data-tile="5"] .tval')?.textContent ?? '', document.querySelector('#mpCur [data-mrow="5"] td:nth-child(2)')?.textContent ?? '']);
  await until(() => /\d/.test(document.querySelector('#stack [data-tile="5"] .tval')?.textContent ?? '') && /\d/.test(document.querySelector('#mpCur [data-mrow="5"] td:nth-child(2)')?.textContent ?? ''));
  const early = await read();
  await wait(1600);
  const late = await read();
  check('a tile and the Cursors panel agree on the decimals once the whole file is known', /\d/.test(late[0]) && late[0] === late[1], { early, late });
  check('and those are the whole file\'s, not the first view\'s', late[0].length < early[0].length, { early, late });

  // widgets (gauges, sparklines) and readouts (Values, tables, cursors) keep small numbers too (owner, Dec 3)
  const g = (v, d) => p.evaluate(([v, d]) => window.__tlmApp.gNum(v, d ?? undefined), [v, d ?? null]);
  // a duration rounds to tenths before it carries (owner's 1.0.0 pass: Stats read "In view · 00:04:60.0")
  const durs = await p.evaluate(() => [299.97e9, 59.96e9 + 60e9, 3599.96e9, 125.5e9].map((n) => window.__tlmApp.duration(n)));
  check('a duration carries a rounded 60 s into the minutes', durs.join() === '00:05:00.0,00:02:00.0,01:00:00.0,00:02:05.5', durs);
  check('a widget shows 0.0004123 as 0.000412, not 0.000', (await g(0.0004123)) === '0.000412', await g(0.0004123));
  check("...and keeps a widget's own decimals for ordinary values", (await g(12.3456)) === '12.35' && (await g(12.3456, 3)) === '12.346', [await g(12.3456), await g(12.3456, 3)]);
  check('...tiny ones in exponent form, big ones grouped', (await g(3e-12)) === '3.00e-12' && (await g(123456)) === (123456).toLocaleString(), [await g(3e-12), await g(123456)]);
}, { settings: { layouts: { '/data/flight.tlm': [{ channels: [0, 1] }] } } });
