// The Gauges view's rules that need no page: the widget a channel gets when its saved one isn't at hand. No browser.
import { layoutOf } from '../src/gauges.ts';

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

console.log(`${failed ? 'FAIL' : 'PASS'} gaugelogic: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
