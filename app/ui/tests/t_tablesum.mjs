// The summary under a table, the parts that need no page: which statistics it shows, what a layout keeps of it, the limit
// just past a number, and the check a number becomes. The editor's Lists read the same checks back. No browser: vite
// loads the sources (they import each other without extensions, which Node alone can't follow).
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

let failed = 0;
let passed = 0;
const check = (label, cond, got) => {
  if (cond) passed++;
  else failed++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${label}${cond || got === undefined ? '' : ' — got ' + JSON.stringify(got)}`);
};
const is = (label, got, want) => check(label, JSON.stringify(got) === JSON.stringify(want), got);

const server = await createServer({ root: fileURLToPath(new URL('..', import.meta.url)), logLevel: 'error', appType: 'custom', server: { middlewareMode: true, hmr: false, ws: false, watch: null }, optimizeDeps: { noDiscovery: true } });
try {
  const { shownStats, sumOf, toggleStat, statOf, justPast, sumCheck, sumHeight, linesThatFit, lineAfter, rowToMiddle } = await server.ssrLoadModule('/src/tablesum.ts');
  const { parsePick, buildPick } = await server.ssrLoadModule('/src/checkexpr.ts');
  const { toWorkspace, fromWorkspace } = await server.ssrLoadModule('/src/workspaces.ts');
  const ids = (sum) => shownStats(sum).map((s) => s.id);

  // ---- which statistics ----
  is('no summary shows none', ids(undefined), []);
  is('one just turned on shows min, max, mean and std', ids({}), ['min', 'max', 'mean', 'std']);
  is('chosen ones come in their own order', ids({ show: ['p95', 'min'] }), ['min', 'p95']);
  is('ticking one adds it', toggleStat({ over: 'file' }, 'median'), { over: 'file', show: ['min', 'max', 'mean', 'std', 'median'] });
  is('back to the first four leaves nothing to save', toggleStat({ show: ['min', 'max', 'mean', 'std', 'p99'] }, 'p99'), {});
  is('the last one stays', toggleStat({ show: ['max'] }, 'max'), { show: ['max'] });

  // ---- what a layout keeps ----
  is('a layout with a summary this app knows', sumOf({ over: 'file', show: ['p99', 'max'] }), { over: 'file', show: ['max', 'p99'] });
  is('unknown statistics and spans are left out', sumOf({ over: 'moon', show: ['mode', 'min', 3] }), { show: ['min'] });
  is('only unknown ones: the first four', sumOf({ show: ['mode'] }), {});
  is('something else in its place: no summary', [sumOf(null) ?? 'none', sumOf('yes') ?? 'none'], ['none', 'none']);
  const names = ['temp', 'rpm'];
  const ws = toWorkspace('L', [{ channels: [0, 1], mode: 'table', sum: { over: 'file', show: ['max', 'p95'] } }, { channels: [1], mode: 'table' }], names);
  is('the layout file holds it with its pane', ws.panes.map((p) => p.sum ?? null), [{ over: 'file', show: ['max', 'p95'] }, null]);
  is('and gives it back', fromWorkspace(JSON.parse(JSON.stringify(ws)), names).panes.map((p) => p.sum ?? null), [{ over: 'file', show: ['max', 'p95'] }, null]);

  // ---- room for the rows (26 px each, three of them first) ----
  is('what lines take', [sumHeight(0), sumHeight(4), sumHeight(6)], [0, 89, 133]);
  is('six lines and three rows need 211 px', [linesThatFit(6, 78 + sumHeight(6), 26), linesThatFit(6, 78 + sumHeight(6) - 1, 26)], [6, 5]);
  is('one line, then none: the rows come first', [linesThatFit(6, 78 + sumHeight(1), 26), linesThatFit(6, 78 + sumHeight(1) - 1, 26), linesThatFit(6, 20, 26), linesThatFit(6, -40, 26)], [1, 0, 0, 0]);
  is('no more lines than there are', linesThatFit(4, 2000, 26), 4);
  for (let room = 0; room < 400; room++) {
    const n = linesThatFit(7, room, 26);
    if (n && room - sumHeight(n) < 78) check(`three rows left at ${room} px`, false, n);
  }
  is('steps stop at the ends', [lineAfter(0, 1, 6, 2), lineAfter(4, 1, 6, 2), lineAfter(1, -3, 6, 2), lineAfter(3, 0, 6, 6)], [1, 4, 0, 0]);

  // the row is whole between the header (60 px) and the summary: the usual table pane, chart and table, the opening table,
  // a short one with no summary
  for (const [view, lines] of [[202, 0], [291, 4], [335, 6], [166, 0], [255, 4], [299, 6], [448, 6], [130, 0]]) {
    const top = 60 + 5000 * 26 - rowToMiddle(5000, 26, view - 60 - sumHeight(lines));
    check(`a row gone to is in sight: ${view} px, ${lines} lines`, top >= 60 && top + 26 <= view - sumHeight(lines), top);
  }
  is('a row near the start: no further than the top', rowToMiddle(1, 26, 142), 0);
  is('no room for a row: it starts under the header', rowToMiddle(5000, 26, -10), 130000);

  // ---- a column's numbers ----
  const n = { count: 100, min: -3.14159, minT: '1', max: 81.234, maxT: '2', mean: 20.5, std: 2, p: { 0.5: 19.25, 0.95: null } };
  is('each statistic reads its own number', ['min', 'max', 'mean', 'std', 'median'].map((s) => statOf(n, s)), [-3.14159, 81.234, 20.5, 2, 19.25]);
  is('a percentile of no values, and one not read', [statOf(n, 'p95'), statOf(n, 'p99') === undefined], [null, true]);

  // ---- the limit just past it ----
  is('up, in the decimals shown', justPast(81.234, true, '81.23'), '81.24');
  is('up from a number shown whole', justPast(81, true, '81'), '82');
  is('down', justPast(-3.14159, false, '-3.142'), '-3.142');
  is('a number shown exactly still moves', [justPast(1.5, true, '1.5'), justPast(1.5, false, '1.5')], ['1.6', '1.4']);
  is('down past zero', justPast(0, false, '0.00'), '-0.01');
  is('text that is no plain number: 4 digits', justPast(12345.678, true, '12.3k'), '12350');
  for (const [v, t] of [[81.234, '81.23'], [1e17, '1e17'], [-1e17, '-1e17'], [123456789012, '123456789012.000'], [1.7e-9, '1.7e-9'], [0.1 + 0.2, '0.30'], [-0.05, '-0.05'], [1e-300, '1e-300'], [9.999, '10.0']])
    check(`past ${t} both ways, so the check holds today`, Number(justPast(v, true, t)) > v && Number(justPast(v, false, t)) < v, [justPast(v, true, t), justPast(v, false, t)]);

  // ---- the check ----
  is('a max becomes an upper limit', sumCheck('max', 'temp', n, '81.23'), { name: 'temp max', expect: 'max(temp) < 81.24', lost: false });
  is('a min becomes a lower one', sumCheck('min', 'temp', n, '-3.14').expect, 'min(temp) > -3.15');
  is('a name with spaces goes in quotes', sumCheck('median', 'Oil temp', n, '19.25'), { name: 'Oil temp median', expect: 'median("Oil temp") < 19.26', lost: false });
  is("std allows for the check's own estimate, a little more than the table's", sumCheck('std', 'temp', n, '2.00').expect, 'std(temp) < 2.02');
  is('std of one sample', sumCheck('std', 'temp', { ...n, count: 1, std: 0 }, '0.0').expect, 'std(temp) < 0.1');
  is('no number, no check', [sumCheck('p95', 'temp', n, '–'), sumCheck('p99', 'temp', n, ''), sumCheck('max', 'temp', { ...n, max: Infinity }, '∞')], [null, null, null]);
  is('the filter goes into When', sumCheck('max', 'temp', n, '81.23', [{ channel: 'rpm', text: '> 1000 and < 2000' }, { channel: 'temp', text: '' }]), { name: 'temp max', expect: 'max(temp) < 81.24', when: 'rpm > 1000 && rpm < 2000', lost: false });
  const timed = sumCheck('max', 'temp', n, '81.23', [{ channel: null, text: '< 10' }, { channel: 'rpm', text: '1..2' }]);
  is("a condition on the time can't: it is said", [timed.when, timed.lost], ['rpm >= 1 && rpm <= 2', true]);
  const blank = sumCheck('max', 'temp', n, '81.23', [{ channel: 'rpm', text: 'not blank' }]);
  is('nor one on blanks', [blank.when ?? null, blank.lost], [null, true]);
  is('nor blank beside one that can', sumCheck('max', 'temp', n, '81.23', [{ channel: 'rpm', text: '> 5 or blank' }]).lost, true);

  // ---- the editor's Lists ----
  for (const agg of ['median', 'p95', 'p99', 'std', 'max']) {
    const text = `${agg}(temp) < 81.24`;
    is(`Lists read ${text}`, parsePick(text), { agg, ch: 'temp', op: '<', v: '81.24', v2: '' });
    is('and write it back', buildPick(parsePick(text)), text);
  }
  is('a rolling median stays an expression', parsePick('median(temp, 5) < 3'), null);
  is('and a percentile the Lists have no word for', parsePick('p90(temp) < 3'), null);
  is('a channel that is called p95 is quoted', buildPick({ agg: 'max', ch: 'p95', op: '<', v: '3', v2: '' }), 'max("p95") < 3');
} catch (e) {
  failed++;
  console.log(`  FAIL script: ${e.stack ?? e}`);
} finally {
  await server.close();
}

console.log(`${failed ? 'FAIL' : 'PASS'} tablesum: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
