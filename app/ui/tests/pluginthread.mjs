// The page's plugin Worker (src/browser-plugin-worker.ts) as a Node thread, over the browser's side of its libraries: the
// plugin is translated and run as in the page. A Node thread can't load a blob: address, so the plugin's glue is loaded as a data: one.
import { registerHooks } from 'node:module';
import { parentPort } from 'node:worker_threads';

registerHooks({
  resolve(s, c, next) {
    if (s.startsWith('data:')) return next(s, c);
    if (s.startsWith('./') && !/\.\w+$/.test(s)) return next(`${s}.ts`, c);
    // what a browser would be given, not Node's own files and sockets
    return next(s, s.startsWith('@bytecodealliance/') ? { ...c, conditions: c.conditions.filter((x) => x !== 'node' && x !== 'node-addons') } : c);
  },
});
class TextBlob extends Blob {
  constructor(parts, o) {
    super(parts, o);
    this.parts = parts;
  }
}
globalThis.Blob = TextBlob;
URL.createObjectURL = (b) => `data:text/javascript;base64,${Buffer.from(b.parts.join('')).toString('base64')}`;
URL.revokeObjectURL = () => {};
globalThis.self = { postMessage: (m, move) => parentPort.postMessage(m, move) };
await import('../src/browser-plugin-worker.ts');
parentPort.on('message', (data) => self.onmessage({ data }));
