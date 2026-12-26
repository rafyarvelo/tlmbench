// Which table row a cursor marks: the sample the Cursors panel reads (the core's nearest). No browser.
import { isNearest } from '../src/nearest.ts';

let failed = 0;
let passed = 0;
const check = (label, cond, got) => {
  if (cond) passed++;
  else failed++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${label}${cond || got === undefined ? '' : ' — got ' + JSON.stringify(got)}`);
};

/** The core's rule (`Opened::values_at`): the sample before `t` when it is as near as the one at or after it. */
function core(times, t) {
  const i = times.findIndex((x) => x >= t);
  if (i < 0) return times.length - 1;
  return i > 0 && t - times[i - 1] <= times[i] - t ? i - 1 : i;
}
const marked = (times, t) => times.flatMap((x, i) => (isNearest(t, x, times[i - 1] ?? null, times[i + 1] ?? null) ? [i] : []));

// 1.0.0's pass: with the cursor just before a sample the table marked the one before it
check('just before a sample marks that sample', marked([0n, 10n, 20n], 19n).join() === '2', marked([0n, 10n, 20n], 19n));
check('halfway marks the earlier, as the core does', marked([0n, 10n, 20n], 15n).join() === '1', marked([0n, 10n, 20n], 15n));
check('several samples at one time: the first', marked([0n, 10n, 10n, 20n], 10n).join() === '1', marked([0n, 10n, 10n, 20n], 10n));

let bad = null;
for (const times of [[0n, 10n, 20n, 30n], [0n, 1n, 50n, 52n, 300n], [5n, 10n, 10n, 10n, 40n], [0n, 0n, 7n]])
  for (let t = times[0]; t <= times[times.length - 1]; t++) if (marked(times, t).join() !== String(core(times, t))) bad ??= { times: times.map(String), t: String(t), got: marked(times, t), want: core(times, t) };
check('at every time one row is marked, the one the core reads', bad == null, bad);

check('a cursor past the rows shown marks none of them', marked([0n, 10n, 20n], 26n).length === 0 && marked([10n, 20n], 4n).length === 0);
check('one a little past the last still reads it', marked([0n, 10n, 20n], 24n).join() === '2', marked([0n, 10n, 20n], 24n));
check('a table of one row marks it', marked([10n], 12n).join() === '0');

console.log(`${failed ? 'FAIL' : 'PASS'} nearest: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
