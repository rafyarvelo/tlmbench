// The UI's coverage report from the files a run of the tests with TLM_JS_COVERAGE left, pages' and Node's (docs/developers/coverage.md):
//   node jscov-report.mjs <folder of the run> [<folder for the report>]
// Run it from a scratch folder that has `monocart-coverage-reports` and `@bcoe/v8-coverage`: they are no dependency of
// the repository. Prints lines and branches per source file, and the source files no test's page loaded; `missed.txt` in
// the report's folder has the line numbers of what no test ran.
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { mapped, missed, readNode, readRun } from './jscov.mjs';

const SRC = fileURLToPath(new URL('../src', import.meta.url));
const need = createRequire(join(process.cwd(), 'package.json'));
const { mergeProcessCovs } = need('@bcoe/v8-coverage');
const { CoverageReport } = need('monocart-coverage-reports');
const [raw, out = 'jscov-report'] = process.argv.slice(2);
if (!raw) throw new Error('usage: node jscov-report.mjs <folder of the run> [<folder for the report>]');

/** Lines and branches per source file of what `run` (readRun's or readNode's) measured: the table, and what no test ran. */
async function report({ sources, results }, folder) {
  // one file at a time: all at once, a run's files don't fit in memory
  let all = { result: [] };
  for (const result of results()) all = mergeProcessCovs([all, { result }]);
  // (a chunk without a map is Vite's own glue, not a source file)
  const list = all.result.filter((s) => mapped(sources.get(s.url))).map((s) => ({ ...s, source: sources.get(s.url) }));
  if (!list.length) return null;
  const made = new CoverageReport({
    name: 'TelemetryBench UI',
    outputDir: resolve(folder),
    reports: ['json-summary', 'json'],
    logging: 'error',
    // the app, browser-only mode and the viewer are three builds of the same sources: one row each
    sourcePath: (p) => p.replace(/^.*?(?=(^|\/)src\/)\/?/, ''),
    sourceFilter: (p) => /(^|\/)src\/[^?]+\.(ts|svelte)$/.test(p) && !p.includes('node_modules'),
  });
  await made.add(list);
  await made.generate();
  const { total, ...files } = JSON.parse(readFileSync(join(folder, 'coverage-summary.json'), 'utf8'));
  const byName = ([a], [b]) => a.localeCompare(b);
  const rows = Object.entries(files).map(([k, v]) => [name(k), v]).sort(byName);
  console.log(`${'lines'.padStart(20)}${'branches'.padStart(20)}`);
  for (const [k, v] of rows) console.log(`${pct(v.lines)}${pct(v.branches)}  ${k}`);
  console.log(`${pct(total.lines)}${pct(total.branches)}  total`);
  const full = Object.entries(JSON.parse(readFileSync(join(folder, 'coverage-final.json'), 'utf8')));
  const none = full.map(([k, v]) => [name(k), missed(v)]).filter(([, m]) => m).sort(byName);
  return { seen: rows.map(([k]) => k), missed: none.map(([k, m]) => `${k}: ${m}\n`).join('') };
}
const name = (p) => p.replace(/^.*?(^|\/)src\//, '');
const pct = (m) => `${m.covered}/${m.total}`.padStart(12) + `${m.total ? ((100 * m.covered) / m.total).toFixed(1) : '-'}%`.padStart(8);

const run = readRun(raw);
console.log(`${run.files.length} files of ${raw}`);
const pages = await report(run, out);
if (!pages) throw new Error('no script with its source map: build the UI with vite build --sourcemap inline, then run the tests');
// Apart, and not in the figure above: Vite shortens the pages' code, so the two don't count the same lines
const node = readNode(raw, SRC);
if (node.files.length) console.log('\nThe same sources as the tests without a page run them, in Node:');
const alone = node.files.length ? await report(node, join(out, 'node')) : null;
writeFileSync(join(out, 'missed.txt'), pages.missed + (alone ? `\nIn the tests without a page:\n${alone.missed}` : ''));

const seen = new Set([...pages.seen, ...(alone?.seen ?? [])]);
const walk = (d) => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? walk(join(d, f)) : [relative(SRC, join(d, f)).replaceAll('\\', '/')]));
const none = walk(SRC).filter((f) => /\.(ts|svelte)$/.test(f) && !f.endsWith('.d.ts') && !seen.has(f));
if (none.length) console.log(`no figure: ${none.join(', ')}`);
