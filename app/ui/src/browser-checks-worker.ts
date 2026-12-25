// Browser-only mode's checks Worker: a core of its own, asked one command at a time by browser-checks.ts, so a check on a big
// file never holds up the page. It is given the samples it reads; it opens and keeps nothing itself.
import { loadCore, type Core } from './wasmcore';

type Ask = { wasm: string } | { id: number; cmd: string; args: unknown; bin?: ArrayBuffer };

let core: Core | null = null;
const post = (m: unknown, move: Transferable[] = []) => (self as unknown as Worker).postMessage(m, move);

self.onmessage = async (e: MessageEvent<Ask>) => {
  const m = e.data;
  if ('wasm' in m) {
    try {
      core = await loadCore(m.wasm);
      post({ ready: true });
    } catch {
      post({ ready: false });
    }
    return;
  }
  try {
    const value = core!(m.cmd, m.args, m.bin ? new Uint8Array(m.bin) : undefined);
    post({ id: m.id, value }, value instanceof ArrayBuffer ? [value] : []);
  } catch (err) {
    // the core's own errors are plain ones; anything else means it stopped (no memory left for it, above all)
    const stopped = (err as Error)?.constructor !== Error;
    post({ id: m.id, error: String((err as Error)?.message ?? err), stopped });
  }
};
