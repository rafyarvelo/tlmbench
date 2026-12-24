// The Gauges view's rules that need no page: the widget a channel gets when its saved one isn't at hand, and how the
// ends of a scale are written. No browser.
import { gEnd, gNum, layoutOf } from '../src/gauges.ts';

let failed = 0;
let passed = 0;
const check = (label, cond, got) => {
  if (cond) passed++;
  else failed++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${label}${cond || got === undefined ? '' : ' — got ' + JSON.stringify(got)}`);
};

const alt = { ch: 0, name: 'altitude', unit: 'm', labelled: 0 };
const type = (saved, custom) => layoutOf([alt], { altitude: { type: saved } }, custom).get(0)?.type;
check('a built-in widget the layout names is used', type('tank') === 'tank', type('tank'));
check("one of yours or the folder's is used while it is at hand", type('sw_dial', (id) => id === 'sw_dial') === 'sw_dial');
// 1.0.0's pass: a pane of altitude alone, its widget a folder's that wasn't open, was an empty card
check('one that is gone gives the automatic widget, not an empty card', type('sw_dial', () => false) === 'spark' && type('sw_dial') === 'spark', type('sw_dial'));
check('a pair whose partner left the pane is a single widget again', type('xy') === 'spark', type('xy'));

// 1.0.0's pass: a range of 60 to 80 on a channel of three decimals read 60.000 to 80.000
check('the end of a scale has no zeros after its last decimal', gEnd(60, 3) === '60' && gEnd(0, 3) === '0' && gEnd(-10, 2) === '-10', [gEnd(60, 3), gEnd(0, 3), gEnd(-10, 2)]);
check('and keeps the decimals it needs', gEnd(0.25, 3) === '0.25' && gEnd(2.5, 3) === '2.5' && gEnd(100.125, 3) === '100.125', [gEnd(0.25, 3), gEnd(2.5, 3), gEnd(100.125, 3)]);
check('whole tens, thousands and very small ends are left whole', gEnd(7500, 0) === '7500' && gEnd(60000, 3) === gNum(60000, 3) && gEnd(2e-12) === gNum(2e-12), [gEnd(7500, 0), gEnd(60000, 3), gEnd(2e-12)]);
check('a reading keeps its decimals, so it does not jump about as it changes', gNum(60, 3) === '60.000');

console.log(`${failed ? 'FAIL' : 'PASS'} gaugelogic: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
