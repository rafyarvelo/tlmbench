// The UI's coverage report from the files a run of the tests with TLM_JS_COVERAGE left (docs/developers/coverage.md):
//   node jscov-report.mjs <folder of the run> [<folder for the report>]
// Run it from a scratch folder that has `monocart-coverage-reports` and `@bcoe/v8-coverage`: they are no dependency of
// the repository. Prints lines and branches per source file, and the source files no test's page loaded.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const SRC = fileURLToPath(new URL('../src', import.meta.url));
const need = createRequire(join(process.cwd(), 'package.json'));
const { mergeProcessCovs } = need('@bcoe/v8-coverage');
const { CoverageReport } = need('monocart-coverage-reports');
const [raw, out = 'jscov-report'] = process.argv.slice(2);
if (!raw) throw new Error('usage: node jscov-report.mjs <folder of the run> [<folder for the report>]');

// one file at a time: all at once, a run's files don't fit in memory. A script is its name (each has its text's hash in
// it), since each test serves the page from a port of its own
const sources = new Map();
let all = { result: [] };
const files = readdirSync(raw).filter((f) => f.endsWith('.json'));
for (const f of files) {
  const result = JSON.parse(readFileSync(join(raw, f), 'utf8')).map((s) => {
    const url = s.url.replace(/^.*\/assets\//, 'http://ui/assets/');
    if (s.source && !sources.has(url)) sources.set(url, s.source);
    return { scriptId: '0', url, functions: s.functions };
  });
  all = mergeProcessCovs([all, { result }]);
}
// (a chunk without a map is Vite's own glue, not a source file)
const mapped = (text) => /\/\/# sourceMappingURL=data:/.test(text ?? '');
const list = all.result.filter((s) => mapped(sources.get(s.url))).map((s) => ({ ...s, source: sources.get(s.url) }));
if (!list.length) throw new Error('no script with its source map: build the UI with vite build --sourcemap inline, then run the tests');

const report = new CoverageReport({
  name: 'TelemetryBench UI',
  outputDir: resolve(out),
  reports: ['json-summary', 'json'],
  logging: 'error',
  // the app, browser-only mode and the viewer are three builds of the same sources: one row each
  sourcePath: (p) => p.replace(/^.*?(?=(^|\/)src\/)\/?/, ''),
  sourceFilter: (p) => /(^|\/)src\/[^?]+\.(ts|svelte)$/.test(p) && !p.includes('node_modules'),
});
await report.add(list);
await report.generate();

const summary = JSON.parse(readFileSync(join(out, 'coverage-summary.json'), 'utf8'));
const name = (p) => p.replace(/^.*?(^|\/)src\//, '');
const pct = (m) => `${m.covered}/${m.total}`.padStart(12) + `${m.total ? ((100 * m.covered) / m.total).toFixed(1) : '-'}%`.padStart(8);
const rows = Object.entries(summary).filter(([k]) => k !== 'total').map(([k, v]) => [name(k), v]).sort((a, b) => a[0].localeCompare(b[0]));
console.log(`${files.length} files of ${raw}\n${'lines'.padStart(20)}${'branches'.padStart(20)}`);
for (const [k, v] of rows) console.log(`${pct(v.lines)}${pct(v.branches)}  ${k}`);
console.log(`${pct(summary.total.lines)}${pct(summary.total.branches)}  total`);
const seen = new Set(rows.map(([k]) => k));
const walk = (d) => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? walk(join(d, f)) : [relative(SRC, join(d, f)).replaceAll('\\', '/')]));
const none = walk(SRC).filter((f) => /\.(ts|svelte)$/.test(f) && !f.endsWith('.d.ts') && !seen.has(f));
if (none.length) console.log(`no figure: ${none.join(', ')}`);
