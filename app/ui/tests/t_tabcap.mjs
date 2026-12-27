// How far tabs may grow for their names (tabcap.ts): no name is cut while there is room for it, a crowded strip keeps
// its tabs as narrow as before, and what is left goes to the longest names. No browser.
import { LAYOUT_TAB_MAX, TAB_MAX, tabCap } from '../src/tabcap.ts';

let failed = 0;
let passed = 0;
const check = (label, cond, got) => {
  if (cond) passed++;
  else failed++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${label}${cond || got === undefined ? '' : ' — got ' + JSON.stringify(got)}`);
};
const F = TAB_MAX;
const L = LAYOUT_TAB_MAX;
/** The widths the tabs then have. */
const widths = (natural, base, room) => { const { cap } = tabCap(natural, base, room); return natural.map((w, k) => Math.min(w, Math.max(base[k], cap))); };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

check('one long name with room is whole', same(widths([340], [F], 400), [340]), widths([340], [F], 400));
check('...and takes what there is when it is longer than that', same(widths([900], [F], 400), [400]), widths([900], [F], 400));
check('two long names share the room', same(widths([500, 600], [F, F], 700), [350, 350]), widths([500, 600], [F, F], 700));
check('a short name keeps its width, and the long one gets the rest', same(widths([120, 600], [F, F], 500), [120, 380]), widths([120, 600], [F, F], 500));
check("a layout's tab starts from more, a file's grows to it first", same(widths([500, 500], [F, L], 560), [260, 300]), widths([500, 500], [F, L], 560));
check('no room to give: the widths of a crowded strip', same(widths([400, 400, 400], [F, F, F], 660), [F, F, F]) && !tabCap([400, 400, 400], [F, F, F], 660).over);
check('tabs that do not fit even then scroll, as wide as before', tabCap([400, 400, 400], [F, F, F], 659).over && tabCap([400, 400, 400], [F, F, F], 659).cap === 0);
check('what only a crowded strip may use keeps it from scrolling, and no name grows into it', same(tabCap([400, 400], [F, F], 400, 440), { cap: 0, over: false }) && tabCap([400, 400], [F, F], 400, 439).over);
check('no tabs', same(tabCap([], [], 500), { cap: 0, over: false }), tabCap([], [], 500));

// whatever the names and the room: the tabs fit (or the strip scrolls), and a name is cut only when under a pixel a tab is left
let bad = null;
let seed = 7;
const rnd = (n) => (seed = (seed * 48271) % 2147483647) % n;
for (let k = 0; k < 4000; k++) {
  const natural = Array.from({ length: 1 + rnd(7) }, () => 96 + rnd(500));
  const base = natural.map(() => (rnd(3) ? F : L));
  const room = rnd(2400);
  const w = widths(natural, base, room);
  const sum = w.reduce((a, b) => a + b, 0);
  const { over } = tabCap(natural, base, room);
  const cut = w.some((x, i) => x < natural[i]);
  if ((over ? sum <= room : sum > room) || (!over && cut && room - sum >= natural.length)) bad ??= { natural, base, room, w, over };
}
check('any names, any room: they fit or scroll, and none is cut beside free room', bad == null, bad);

console.log(`${failed ? 'FAIL' : 'PASS'} tabcap: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
