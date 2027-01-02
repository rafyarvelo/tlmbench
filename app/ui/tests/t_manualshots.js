// The manual's pictures of spectrograms and of a note on an event are taken again from the built UI (shots-manual.js), so that a
// change that breaks their scenes shows here and not when the manual is next illustrated. They are left in out/manual.
import { mkdirSync, readFileSync } from 'node:fs';
import { manualShots } from './shots-manual.js';

const ids = ['spectrogram-pane', 'spectrogram-settings', 'event-note'];
mkdirSync('out/manual', { recursive: true });
await manualShots('out/manual', ids);
const png = (id) => { try { return readFileSync(`out/manual/${id}.png`).length > 20_000; } catch { return false; } };
const bad = ids.filter((id) => !png(id));
console.log(`${bad.length || process.exitCode ? 'FAIL' : 'PASS'} manualshots: ${ids.length - bad.length} ok, ${bad.length} failed${bad.length ? ` (${bad.join(', ')})` : ''}`);
process.exit(bad.length || process.exitCode ? 1 : 0);
