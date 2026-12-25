// What a browser tab keeps about a recording beside its columns, in this browser's storage and never in the folder: the events you
// add to it (the app's events/), and how it lined up with another file (its timemaps/). It is kept by what the file holds, not by its name, so a renamed copy finds it;
// what the open folder shares is found by the file's name in the folder, as a tab can't work out the app's identity of a file
// (it reads the disk's modified time in nanoseconds).

import type { TlmEvent } from './events.svelte';
import { relIn } from './folderpath';

/** What a file holds, from the name of its cache entry (`<name>-<size>-<hash>[-i<import choices>][-<descriptor>[-<type>]][-p<plugin>][-a<what it asked for>]`):
 *  its contents, the import choices that name its time, and its packet type. A descriptor edited later is the same file. */
export function identityOf(entry: string): string {
  const m = /-(\d+-[0-9a-f]{16})(-i[0-9a-f]{12})?(?:-[0-9a-f]{12}(-(?!(?:p[0-9a-f]{12}|(?:p[0-9a-f]{12}-)?a[0-9a-f]{16})$).+?)?)?(?:-p[0-9a-f]{12})?(?:-a[0-9a-f]{16})?$/.exec(entry);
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

// ---------- events ----------

const EVENTS = 'tlmbench.events';
/** Your events, by what their file holds. */
function readEvents(): Record<string, TlmEvent[]> {
  try {
    const o = JSON.parse(localStorage.getItem(EVENTS) ?? '{}');
    return o && typeof o === 'object' && !Array.isArray(o) ? o : {};
  } catch {
    return {};
  }
}

/** The events you added to a file, in start order. */
export const ownEvents = (id: string): TlmEvent[] => readEvents()[id] ?? [];

/** Keeps `events` as the file's own (none: nothing is kept for it). */
export function keepEvents(id: string, events: TlmEvent[]): void {
  const { [id]: _, ...rest } = readEvents();
  try {
    localStorage.setItem(EVENTS, JSON.stringify(events.length ? { ...rest, [id]: events } : rest));
  } catch {
    throw new Error("This browser's storage for the page is full, so the event isn't kept. Delete events you no longer need, or use the app.");
  }
}

/** The open folder's `.tlmbench/events/`, by the recording's name in it. */
let sharedEvents: { folder: string; files: { recording: string; events: TlmEvent[] }[] } = { folder: '', files: [] };
export const setSharedEvents = (folder: string, files: { recording: string; events: TlmEvent[] }[]): void => void (sharedEvents = { folder, files });

/** Yours, then the ones the folder shares for the file that you don't have (the app's events_list), in start order. */
export function eventsOf(file: Known): TlmEvent[] {
  const out = [...ownEvents(file.id)];
  const name = relIn(sharedEvents.folder, file.path);
  for (const f of sharedEvents.files) if (name && f.recording === name) for (const e of f.events) if (!out.some((o) => o.id === e.id)) out.push(e);
  const order = (a: TlmEvent, b: TlmEvent) => (BigInt(a.start) < BigInt(b.start) ? -1 : BigInt(a.start) > BigInt(b.start) ? 1 : 0);
  return out.sort(order);
}

/** A file as an events file names it: by its path in the open folder, else its own name. */
export const recordingName = (path: string): string => relIn(sharedEvents.folder, path) ?? path.split('/').pop()!;

/** Reset app › Your events. */
export const forgetEvents = (): void => localStorage.removeItem(EVENTS);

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

/** One of a folder's files: it leaves out what is empty. */
export type SharedMap = Pair & Pick<SavedMap, 'method' | 'seconds' | 'locked' | 'knots'> & Partial<Pick<SavedMap, 'channel' | 'in_target' | 'plugin' | 'params' | 'pairs'>>;

/** The open folder's `.tlmbench/timemaps/`, by the two files' names in it. */
let sharedMaps: SharedMap[] = [];
export const setSharedMaps = (l: SharedMap[]): void => void (sharedMaps = l);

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
  try {
    localStorage.setItem(MAPS, JSON.stringify([...others, map].slice(-MAX_MAPS)));
  } catch {
    throw new Error("This browser's storage for the page is full, so how these files line up isn't kept. Delete events you no longer need, or use the app.");
  }
}

/** How the pair was left (the app's timemap_find): yours, by what the files hold or else their names, then the folder's. */
export function findMap(folder: string, primary: Known, file: Known): SavedMap | null {
  const [p, f] = [nameIn(folder, primary.path), nameIn(folder, file.path)];
  const named = (x: Pair) => x.primary === p && x.file === f;
  const own = read<KeptMap>(MAPS);
  const m = own.find((x) => x.primary_id === primary.id && x.file_id === file.id) ?? own.find(named) ?? sharedMaps.find(named);
  if (!m) return null;
  const { method, seconds, channel = '', in_target = '', plugin = '', params = '', locked, knots, pairs = [] } = m;
  return { method, seconds, channel, in_target, plugin, params, locked, knots, pairs };
}

/** Reset app › Alignments. */
export const forgetMaps = (): void => localStorage.removeItem(MAPS);
