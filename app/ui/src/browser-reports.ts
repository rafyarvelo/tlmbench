// A folder's reports in browser-only mode, kept in the page's private storage (OPFS), a file for each set. The app keeps them
// with its settings; a tab's settings share a few million characters of `localStorage` with everything else the page keeps,
// which one report on a big folder can fill, and then no setting would be saved.

const DIR = 'tlmbench-reports';

const dir = async (): Promise<FileSystemDirectoryHandle> => (await navigator.storage.getDirectory()).getDirectoryHandle(DIR, { create: true });
/** A set's file: a hash, since its name can hold what a file's can't. */
async function fileOf(set: string): Promise<string> {
  const h = new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(set)));
  return `${[...h.slice(0, 16)].map((b) => b.toString(16).padStart(2, '0')).join('')}.json`;
}

/** One write at a time, so the last report of a set is the one that stays. */
let last: Promise<unknown> = Promise.resolve();

/** Keeps `report` as the set's last one; false where there is no room or no storage (what was kept before stays). */
export function keepReport(set: string, report: unknown): Promise<boolean> {
  const r = last.then(async () => {
    try {
      const w = await (await (await dir()).getFileHandle(await fileOf(set), { create: true })).createWritable();
      await w.write(JSON.stringify(report));
      await w.close();
      return true;
    } catch {
      return false;
    }
  });
  last = r;
  return r;
}

/** The set's last report, or null. */
export async function readReport(set: string): Promise<unknown> {
  await last;
  try {
    return JSON.parse(await (await (await (await dir()).getFileHandle(await fileOf(set))).getFile()).text());
  } catch {
    return null;
  }
}

export async function forgetReports(): Promise<void> {
  await last;
  await (await navigator.storage.getDirectory()).removeEntry(DIR, { recursive: true }).catch(() => {});
}
