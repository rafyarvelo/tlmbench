// A Worker of the page as a Node thread: runs the page's own Worker source (`workerData`: which one, the checks' by
// default); a browser's `self` is this thread's port.
import { registerHooks } from 'node:module';
import { parentPort, workerData } from 'node:worker_threads';

// the page's sources name each other without `.ts`, as Vite resolves them
registerHooks({ resolve: (s, c, next) => (s.startsWith('./') && !/\.\w+$/.test(s) ? next(`${s}.ts`, c) : next(s, c)) });
globalThis.self = { postMessage: (m, move) => parentPort.postMessage(m, move) };
await import(workerData ?? '../src/browser-checks-worker.ts');
parentPort.on('message', (data) => self.onmessage({ data }));
