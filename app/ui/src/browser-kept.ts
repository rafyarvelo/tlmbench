// What a browser tab keeps about a recording beside its columns, in this browser's storage and never in the folder: how it lined
// up with another file (the app's timemaps/). It is kept by what the file holds, not by its name, so a renamed copy finds it;
// what the open folder shares is found by the file's name in the folder, as a tab can't work out the app's identity of a file
// (it reads the disk's modified time in nanoseconds).

import { relIn } from './folderpath';

/** What a file holds, from the name of its cache entry (`<name>-<size>-<hash>[-i<import choices>][-<descriptor>[-<type>]][-p<plugin>]`):
 *  its contents, the import choices that name its time, and its packet type. A descriptor edited later is the same file. */
export function identityOf(entry: string): string {
  const m = /-(\d+-[0-9a-f]{16})(-i[0-9a-f]{12})?(?:-[0-9a-f]{12}(-(?!p[0-9a-f]{12}$).+?)?)?(?:-p[0-9a-f]{12})?$/.exec(entry);
  return m ? `${m[1]}${m[2] ?? ''}${m[3] ?? ''}` : entry;
}

/** A file as what is kept finds it: what it holds, and its name in the open folder (its path outside one). */
export interface Known {
  id: string;
  path: string;
}
const nameIn = (folder: string, path: string) => relIn(folder, path) ?? path;

function read<T>(key: string): T[] {
  try {
    const l = JSON.parse(localStorage.getItem(key) ?? '[]');
    return Array.isArray(l) ? l : [];
  } catch {
    return [];
  }
}

// ---------- alignments ----------

const MAPS = 'tlmbench.timemaps';
/** The most pairs kept: the oldest go first. */
const MAX_MAPS = 500;

/** An alignment as the app's Alignment section reads it back. */
export interface SavedMap {
  method: string;
  seconds: number;
  channel: string;
  in_target: string;
  plugin: string;
  params: string;
  locked: boolean;
  /** `[the file's time, the shared time]`, ns as text. */
  knots: [string, string][];
  pairs: [number, number][];
}
type Pair = { primary: string; file: string };
type KeptMap = SavedMap & Pair & { primary_id: string; file_id: string };

/** The open folder's `.tlmbench/timemaps/`, by the two files' names in it. */
let sharedMaps: (SavedMap & Pair)[] = [];
export const setSharedMaps = (l: (SavedMap & Pair)[]): void => void (sharedMaps = l);

/** Keeps how `file` lines up with `primary` (the app's timemap_save). */
export function saveMap(m: Record<string, unknown>, primary: Known, file: Known): void {
  const folder = String(m.folder ?? '');
  const map: KeptMap = {
    primary: nameIn(folder, primary.path),
    file: nameIn(folder, file.path),
    primary_id: primary.id,
    file_id: file.id,
    method: String(m.method),
    seconds: Number(m.seconds) || 0,
    channel: String(m.channel ?? ''),
    in_target: String(m.inTarget ?? ''),
    plugin: String(m.plugin ?? ''),
    params: String(m.params ?? ''),
    locked: !!m.locked,
    knots: (m.knots as [string, string][]) ?? [],
    pairs: (m.pairs as [number, number][]) ?? [],
  };
  const others = read<KeptMap>(MAPS).filter((x) => !(x.primary_id === map.primary_id && x.file_id === map.file_id));
  localStorage.setItem(MAPS, JSON.stringify([...others, map].slice(-MAX_MAPS)));
}

/** How the pair was left (the app's timemap_find): yours, by what the files hold or else their names, then the folder's. */
export function findMap(folder: string, primary: Known, file: Known): SavedMap | null {
  const [p, f] = [nameIn(folder, primary.path), nameIn(folder, file.path)];
  const named = (x: Pair) => x.primary === p && x.file === f;
  const own = read<KeptMap>(MAPS);
  const m = own.find((x) => x.primary_id === primary.id && x.file_id === file.id) ?? own.find(named) ?? sharedMaps.find(named);
  if (!m) return null;
  const { method, seconds, channel, in_target, plugin, params, locked, knots, pairs } = m;
  return { method, seconds, channel, in_target, plugin, params, locked, knots, pairs };
}

/** Reset app › Alignments. */
export const forgetMaps = (): void => localStorage.removeItem(MAPS);
