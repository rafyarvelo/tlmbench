// Small numbers in Measure (owner, rc.4: a std dev at the 6th decimal read 0.000): a measurement keeps at least three
// significant digits beyond the channel's decimals, and a channel whose values differ only far down gets decimals
// enough to tell them apart.
import { run } from './lib.js';

run('measuredec', async ({ p, check }) => {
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
});
