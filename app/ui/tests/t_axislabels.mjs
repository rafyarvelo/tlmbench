// The labels along a chart's edges, from what drawAxes writes on a canvas that keeps its texts. No browser.
import { drawAxes, setTimeFormat } from '../src/axes.ts';

let failed = 0;
let passed = 0;
const check = (label, cond, got) => {
  if (cond) passed++;
  else failed++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${label}${cond || got === undefined ? '' : ' — got ' + JSON.stringify(got)}`);
};

const S = 1_000_000_000n;
/** The time and value labels of a plot of 900 × 200 px over `t0..t1` (seconds) with the left axis `left`. */
function labels(t0, t1, left) {
  const texts = [];
  const ctx = new Proxy({}, { get: (t, k) => (k in t ? t[k] : k === 'fillText' ? (text, x, y) => texts.push([text, x, y]) : () => {}), set: (t, k, v) => ((t[k] = v), true) });
  const at = (s) => BigInt(Math.round(s * 1000)) * (S / 1000n);
  drawAxes(ctx, { x: 60, y: 0, w: 900, h: 200 }, { t0: at(t0), t1: at(t1), left }, { grid: '', muted: '', mono: '', timeLabels: true });
  return { time: texts.filter(([, , y]) => y === 206).map(([t]) => t), value: texts.filter(([, , y]) => y !== 206).map(([t]) => t) };
}
const left = { min: -1, max: 1 };

setTimeFormat('auto', null, () => 0n, () => 'samples');
// 1.0.0's pass: an array of one sample, in the view it opens with (half a sample either side)
const one = labels(-0.5, 0.5, left).time;
check('an array of one sample has one label, 0', one.length === 1 && one[0] === '0', one);
const few = labels(-0.6, 3.4, left).time;
check('a few samples are each numbered once, with no -0', few.join() === '0,1,2,3', few);
const many = labels(0, 100_000, left).time;
check('many samples are at round numbers, not at a clock\'s steps', many[0] === '0' && many.includes('20,000') && new Set(many).size === many.length, many);

setTimeFormat('auto', null, () => 0n, () => 'relative');
const secs = labels(0, 1, left).time;
check('a file with time keeps its steps below a second', secs.join() === '0.0 s,0.2 s,0.4 s,0.6 s,0.8 s', secs);

// a value axis: zero is reached by adding steps, so it can come out a hair below
const v = labels(0, 1, { min: -0.3, max: 0.3 }).value;
check('zero on a value axis is 0.0, not -0.0', v.some((t) => /^0\.0*$/.test(t)) && !v.some((t) => /^-0\.?0*$/.test(t)), v);
const d = labels(0, 1, { min: -0.4, max: 0.4, dec: 0 }).value;
check('nor -0 where the channel has no decimals', !d.includes('-0') && d.includes('0'), d);
const n = labels(0, 1, { min: -0.3, max: -0.1 }).value;
check('a value below zero keeps its sign', n.length > 1 && n.every((t) => t.startsWith('-0.')), n);

console.log(`${failed ? 'FAIL' : 'PASS'} axislabels: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
