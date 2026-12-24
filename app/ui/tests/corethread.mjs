// The page's checks Worker as a Node thread: runs src/browser-checks-worker.ts itself (a browser's `self` is this thread's port).
import { registerHooks } from 'node:module';
import { parentPort } from 'node:worker_threads';

// the page's sources name each other without `.ts`, as Vite resolves them
registerHooks({ resolve: (s, c, next) => (s.startsWith('./') && !/\.\w+$/.test(s) ? next(`${s}.ts`, c) : next(s, c)) });
globalThis.self = { postMessage: (m, move) => parentPort.postMessage(m, move) };
await import('../src/browser-checks-worker.ts');
parentPort.on('message', (data) => self.onmessage({ data }));
