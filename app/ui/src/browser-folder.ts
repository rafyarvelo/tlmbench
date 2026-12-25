// Folders in browser-only mode (release plan R2.2, ledger D-brow-10): `showDirectoryPicker` where the browser has it, a
// read-only listing for Explorer as the app's `list_folder` gives, and the files inside opened by their handles. Nothing is
// ever written to the folder (the picker is asked for read access only). The handle is kept in the browser's IndexedDB so a
// reload can list the folder again, which needs the browser's permission again unless it remembers it.
//
// Paths: the folder is `local-folder://name`, a folder inside it `local-folder://name/sub`, a file `local://name/sub/f.csv`
// (the same prefix the page's picked files use, so a file opened from a folder comes back after a reload like any other).

import type { FolderEntry } from './ui.svelte';

export const FOLDER_PREFIX = 'local-folder://';
const FILE_PREFIX = 'local://';
const DB = 'tlmbench-folders';

/** The pieces of the File System Access API the DOM types of this project don't have. */
type DirHandle = FileSystemDirectoryHandle & {
  queryPermission?(d: { mode: 'read' }): Promise<PermissionState>;
  requestPermission?(d: { mode: 'read' }): Promise<PermissionState>;
};

const roots = new Map<string, DirHandle>();
const fileHandles = new Map<string, FileSystemFileHandle>();

function db(): Promise<IDBDatabase> {
  return new Promise((ok, fail) => {
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () => r.result.createObjectStore('handles');
    r.onsuccess = () => ok(r.result);
    r.onerror = () => fail(r.error);
  });
}

async function keep(name: string, h: DirHandle): Promise<void> {
  try {
    const d = await db();
    await new Promise<void>((ok, fail) => {
      const t = d.transaction('handles', 'readwrite');
      t.objectStore('handles').put(h, name);
      t.oncomplete = () => ok();
      t.onerror = () => fail(t.error);
    });
  } catch {
    /* no storage: the folder is chosen again after a reload */
  }
}

async function recall(name: string): Promise<DirHandle | null> {
  try {
    const d = await db();
    return await new Promise<DirHandle | null>((ok, fail) => {
      const q = d.transaction('handles').objectStore('handles').get(name);
      q.onsuccess = () => ok((q.result as DirHandle | undefined) ?? null);
      q.onerror = () => fail(q.error);
    });
  } catch {
    return null;
  }
}

/** The picker: the folder chosen as its path, or null when the person cancels. Read access only. Any other refusal
 *  (a managed Edge's policy: NotAllowedError, "not allowed by the user agent or the platform") is thrown, so the page
 *  can say so rather than do nothing (Windows test plan, note 6). */
export async function pickFolder(): Promise<string | null> {
  try {
    const h = (await (globalThis as unknown as { showDirectoryPicker(o: { mode: 'read' }): Promise<DirHandle> }).showDirectoryPicker({ mode: 'read' }));
    roots.set(h.name, h);
    void keep(h.name, h);
    return `${FOLDER_PREFIX}${h.name}`;
  } catch (e) {
    if ((e as { name?: string } | null)?.name === 'AbortError') return null; // cancelled
    throw e;
  }
}

const OPENABLE = /\.(csv|tsv|txt|tlm|parquet|mat)$/i;

/** What the page knows about files it has no reader of its own for: a descriptor that names the file, and whether its
 *  first bytes are binary (then the descriptor form opens for it, as in the app). */
export interface Readers {
  claims(name: string): boolean;
  binary(head: Uint8Array): boolean;
}

async function rootOf(name: string): Promise<DirHandle> {
  let root = roots.get(name) ?? null;
  if (!root) {
    root = await recall(name);
    if (root) roots.set(name, root);
  }
  if (!root) throw new Error('Choose the folder again: a browser tab doesn’t keep folders from an earlier visit.');
  return root;
}

/** The folder's tree for Explorer, as `list_folder` gives it: dot files and folders left out, folders before files, a folder
 *  with nothing in it left out, every file marked openable or not (a binary file no descriptor names: `needsDescriptor`). */
export async function listFolder(path: string, readers?: Readers): Promise<FolderEntry> {
  const name = path.slice(FOLDER_PREFIX.length).split('/')[0];
  const root = await rootOf(name);
  if ((await root.queryPermission?.({ mode: 'read' })) !== 'granted') {
    const asked = await root.requestPermission?.({ mode: 'read' }).catch(() => 'denied' as PermissionState);
    if (asked !== 'granted') throw new Error('Choose the folder again: the browser asks for permission on each visit.');
  }
  // swapped in at the end: a file opened while the folder is listed again still finds the ones beside it
  const listed = new Map<string, FileSystemFileHandle>();
  async function walk(h: DirHandle, rel: string, depth: number): Promise<FolderEntry | null> {
    const children: FolderEntry[] = [];
    if (depth < 8) {
      for await (const e of h.values()) {
        if (e.name.startsWith('.')) continue;
        const sub = rel ? `${rel}/${e.name}` : e.name;
        if (e.kind === 'directory') {
          const d = await walk(e as DirHandle, sub, depth + 1);
          if (d) children.push(d);
        } else {
          const fp = `${FILE_PREFIX}${name}/${sub}`;
          listed.set(fp, e as FileSystemFileHandle);
          const f = await (e as FileSystemFileHandle).getFile();
          const own = OPENABLE.test(e.name);
          const claimed = !own && !!readers?.claims(e.name);
          const needs = !own && !claimed && !!readers && f.size > 0 && readers.binary(new Uint8Array(await f.slice(0, 4096).arrayBuffer()));
          children.push({ path: fp, name: e.name, dir: false, bytes: f.size, openable: own || claimed || needs, ...(needs ? { needsDescriptor: true } : {}), children: [] });
        }
      }
    }
    children.sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
    if (depth > 0 && !children.length) return null;
    return { path: rel ? `${FOLDER_PREFIX}${name}/${rel}` : `${FOLDER_PREFIX}${name}`, name: h.name, dir: true, bytes: 0, children };
  }
  const tree = (await walk(root, '', 0)) as FolderEntry;
  fileHandles.clear();
  for (const [p, h] of listed) fileHandles.set(p, h);
  return tree;
}

/** A folder's file by its path (null for a path that is not from one, or that the browser doesn't let the page read). One
 *  asked for before its folder is listed (a reload brings its tabs back at once) is found through the folder's handle, with
 *  the files beside it. It asks for no permission: only listing the folder does. */
export async function folderFile(path: string): Promise<File | null> {
  const h = fileHandles.get(path) ?? (await comeBack(path));
  return h ? h.getFile() : null;
}

/** The folder a file's path is in (`local-folder://name`), or null: a file picked or dropped on the page has none. */
export const folderOf = (path: string): string | null => {
  const [name, ...rest] = path.startsWith(FILE_PREFIX) ? path.slice(FILE_PREFIX.length).split('/') : [];
  return rest.length ? `${FOLDER_PREFIX}${name}` : null;
};

async function comeBack(path: string): Promise<FileSystemFileHandle | null> {
  const [name, ...rest] = folderOf(path) ? path.slice(FILE_PREFIX.length).split('/') : [''];
  if (!name) return null;
  try {
    let dir = await rootOf(name);
    if ((await dir.queryPermission?.({ mode: 'read' })) !== 'granted') return null;
    for (const d of rest.slice(0, -1)) dir = (await dir.getDirectoryHandle(d)) as DirHandle;
    const at = path.slice(0, path.lastIndexOf('/') + 1);
    for await (const e of dir.values()) if (e.kind === 'file' && !e.name.startsWith('.')) fileHandles.set(`${at}${e.name}`, e as FileSystemFileHandle);
  } catch {
    /* not kept from an earlier visit, or gone */
  }
  return fileHandles.get(path) ?? null;
}

/** The file a plugin's or descriptor's companion name stands for, for the recording at `path`: beside it, then in the
 *  folder's `.tlmbench/decoders/` (`matches`: a name against a pattern). Hidden files never count, nor the recording. */
export async function companionFor(path: string, name: string, matches: (pattern: string, name: string) => boolean): Promise<File | null> {
  if (/[/\\:]/.test(name) || name.startsWith('.')) throw new Error(`companion "${name}" must be a plain file name`);
  const one = async (hits: [string, FileSystemFileHandle][], where: string): Promise<File | null> => {
    if (hits.length > 1) throw new Error(`${hits.length} files in ${where} match the companion file "${name}" (${hits.map((h) => h[0]).sort().slice(0, 4).join(', ')}): keep the one that describes this data`);
    return hits.length ? hits[0][1].getFile() : null;
  };
  const dir = path.slice(0, path.lastIndexOf('/') + 1);
  const beside = [...fileHandles].filter(([p]) => p !== path && p.startsWith(dir) && !p.slice(dir.length).includes('/') && matches(name, p.slice(dir.length))).map(([p, h]) => [p.slice(dir.length), h] as [string, FileSystemFileHandle]);
  const found = await one(beside, 'its folder');
  if (found || !fileHandles.has(path)) return found;
  const hits: [string, FileSystemFileHandle][] = [];
  try {
    const root = await rootOf(path.slice(FILE_PREFIX.length).split('/')[0]);
    const h = (await (await root.getDirectoryHandle('.tlmbench')).getDirectoryHandle('decoders')) as DirHandle;
    for await (const e of h.values()) if (e.kind === 'file' && !e.name.startsWith('.') && matches(name, e.name)) hits.push([e.name, e as FileSystemFileHandle]);
  } catch {
    /* no shared decoders */
  }
  return one(hits, '.tlmbench/decoders');
}

/** The folder's own `.tlmbench/` as texts by their path inside it (`widgets/dial/widget.toml`), for the core to read as
 *  the app reads one; none when it has none. Text files only, and none over 1 MB. Read access only, as everything here. */
export async function readConfig(path: string): Promise<Record<string, string> | null> {
  const name = path.slice(FOLDER_PREFIX.length).split('/')[0];
  let dir: DirHandle;
  try {
    dir = (await (await rootOf(name)).getDirectoryHandle('.tlmbench')) as DirHandle;
  } catch {
    return null;
  }
  const out: Record<string, string> = {};
  async function walk(h: DirHandle, rel: string, depth: number): Promise<void> {
    if (depth > 3) return;
    for await (const e of h.values()) {
      const sub = rel ? `${rel}/${e.name}` : e.name;
      if (e.kind === 'directory') await walk(e as DirHandle, sub, depth + 1);
      else if (/\.(toml|json|svg|html|js|css|txt)$/i.test(e.name)) {
        const f = await (e as FileSystemFileHandle).getFile();
        if (f.size <= 1 << 20) out[sub] = await f.text();
      }
    }
  }
  await walk(dir, '', 0);
  return out;
}

/** The views shared in the folder (`.tlmbench/views/*.tlmview.json`), by file name, as the app's `shared_views` gives them:
 *  each one's contents, or why it can't be read; none when it has none. */
export async function readViews(path: string): Promise<{ file: string; view: unknown; error: string | null }[]> {
  if (!path.startsWith(FOLDER_PREFIX)) return [];
  const out: { file: string; view: unknown; error: string | null }[] = [];
  try {
    const dir = (await (await (await rootOf(path.slice(FOLDER_PREFIX.length).split('/')[0])).getDirectoryHandle('.tlmbench')).getDirectoryHandle('views')) as DirHandle;
    for await (const e of dir.values()) {
      if (e.kind !== 'file' || !e.name.endsWith('.tlmview.json')) continue;
      try {
        out.push({ file: e.name, view: JSON.parse(await (await (e as FileSystemFileHandle).getFile()).text()), error: null });
      } catch (err) {
        out.push({ file: e.name, view: null, error: String((err as Error)?.message ?? err) });
      }
    }
  } catch {
    /* no views, or the folder waits for permission */
  }
  return out.sort((a, b) => (a.file < b.file ? -1 : 1));
}

/** The folder's `.tlmbench/plugins/`: its WASM plugins' bytes, and the names of native ones (which need the app). */
export async function readPluginsDir(path: string): Promise<{ wasm: { file: string; bytes: ArrayBuffer }[]; native: string[] }> {
  const out = { wasm: [] as { file: string; bytes: ArrayBuffer }[], native: [] as string[] };
  const name = path.slice(FOLDER_PREFIX.length).split('/')[0];
  try {
    const dir = (await (await (await rootOf(name)).getDirectoryHandle('.tlmbench')).getDirectoryHandle('plugins')) as DirHandle;
    for await (const e of dir.values()) {
      if (e.kind !== 'file') continue;
      if (/\.wasm$/i.test(e.name)) out.wasm.push({ file: e.name, bytes: await (await (e as FileSystemFileHandle).getFile()).arrayBuffer() });
      else if (/\.(dylib|so|dll)$/i.test(e.name)) out.native.push(e.name);
    }
  } catch {
    /* no plugins folder */
  }
  out.wasm.sort((a, b) => a.file.localeCompare(b.file));
  out.native.sort();
  return out;
}
