// What the shell shows about the app's state: app.ts writes it, the components render it.

import type { FileTime } from './axes';
import type { Check, CheckSet, Outcome } from './checks.svelte';
import type { TlmEvent } from './events.svelte';
import type { Workspace } from './workspaces';
import { type AlignRule, type Pin, setSetting, settings } from './settings.svelte';

/** A file's alignment as a rule for new files: the method and only what that method uses. */
export function ruleFrom(a: Pick<AlignView, 'method' | 'channel' | 'inTarget' | 'plugin' | 'params'>): AlignRule {
  const m = a.method as AlignRule['method'];
  return {
    method: m,
    ...((m === 'timesrc' || m === 'xcorr' || m === 'events') && a.channel ? { channel: a.channel } : {}),
    ...(m === 'timesrc' && a.inTarget ? { in_target: a.inTarget } : {}),
    ...(m === 'plugin' && a.plugin ? { plugin: a.plugin } : {}),
    ...(m === 'plugin' && a.params ? { params: a.params } : {}),
  };
}
export const sameRule = (a: AlignRule | undefined, b: AlignRule): boolean => !!a && ['method', 'channel', 'in_target', 'plugin', 'params'].every((k) => (a[k as keyof AlignRule] ?? '') === (b[k as keyof AlignRule] ?? ''));

/** A listed folder or recording (the app's `list_folder`). */
export interface FolderEntry {
  path: string;
  name: string;
  dir: boolean;
  bytes: number;
  /** A file the app can open (undefined: yes). Others are listed only when Explorer is asked to show them. */
  openable?: boolean;
  /** A binary file no descriptor names: Explorer says so, and opening it asks for one. */
  needsDescriptor?: boolean;
  /** A likely binary file no descriptor names, not yet looked into: the listing opens no file (Windows, Dec 3), and
   *  Explorer asks `folder_sniff` about the ones in its open folders afterwards (binary: `needsDescriptor`; text: not
   *  `openable`). */
  sniff?: boolean;
  children: FolderEntry[];
}

/** How a file of a tab lines up with the primary (file 1). */
export type AlignMethod = 'starts' | 'clock' | 'manual' | 'sync' | 'events' | 'xcorr' | 'timesrc' | 'plugin';
export interface AlignView {
  method: AlignMethod;
  /** Manual: seconds after the primary's start. */
  seconds: number;
  /** The channel matched on (cross-correlation, time channel). */
  channel?: string;
  /** Time channel: this file's own when it is named otherwise than file 1's `channel` (owner, Dec 3). */
  inTarget?: string;
  /** Lined up by an alignment rule when the pair was new: yours for the folder, or the folder's (owner, Dec 3). */
  rule?: 'yours' | 'folder';
  /** The app's default for a new pair (Same clock or Starts), not anyone's choice: not kept as the pair's time map,
   *  so a rule made later still applies (owner, rc.7 14.14). */
  auto?: boolean;
  /** The estimator plugin and its parameters (JSON text), for the plugin method. */
  plugin?: string;
  params?: string;
  /** One line from the method (`Matched on accel_x: +1.2 s, r = 0.98`) or why it failed. */
  note?: string;
  /** 0..1, for methods that fit something. */
  quality?: number;
  /** `[t_file_s, residual_ms]` per matched point. */
  residuals: [number, number][];
  /** Sync points: pairs of own time and primary time, in seconds from the timeline's start. */
  pairs: [number, number][];
  locked: boolean;
  /** The offset now, in seconds (the first knot's), and the drift in ppm. */
  offset: number;
  drift: number;
  /** A result waiting to be applied (the overlay preview). */
  preview?: { knots: [string, string][] } | null;
}
/** A file of the tab in front when it has several: its slot (1 is the primary), short name and alignment. */
export interface SlotRow {
  slot: number;
  file: number;
  path: string;
  /** Where its check results are kept (`checks.runs`): its path, or the path and type for a packet file's other types. */
  key: string;
  name: string;
  /** Its first channel in the tab's numbering, and how many it has. */
  first: number;
  count: number;
  align: AlignView;
}

/** What the line under a Spectrogram pane says: nothing to show and why, or how what is shown was made. */
export type SpecInfo =
  | { state: 'empty' | 'asking' | 'failed' | 'short' }
  | {
      /** `none`, `uneven` and `absent`: blank, for want of values, for how they come, or as the export left them out. */
      state: 'shown' | 'none' | 'uneven' | 'absent';
      /** Samples in a window, how long that is (s), how far apart its frequencies are and the highest one there is (Hz). */
      window: number;
      secs: number;
      step: number;
      top: number;
      /** How much of the view was read (1: every sample). */
      read: number;
      /** How much of the view is blank as its samples come at another rate. */
      uneven: number;
      /** The amplitudes the colours run between. */
      scale: { lo: number; hi: number } | null;
      /** The strongest cell: its time as text and in ns. */
      peak: { hz: number; amp: number; at: string; t: string } | null;
    };

export const ui = $state({
  /** Each Spectrogram pane's line, by pane. */
  specs: {} as Record<number, SpecInfo>,
  /** Counts theme changes (a setting, or the system's under Match system): canvases the page draws itself repaint on it. */
  themeTick: 0,
  /** Counts changes the core made to the cache's limits (Settings reads the cache again on it). */
  cacheTick: 0,
  /** An HTML export's viewer: it opens only what its export holds and edits nothing. */
  viewer: !!(globalThis as { __tlmViewer?: boolean }).__tlmViewer,
  /** A viewer's lock (`isLocked`): it opens locked, its time view and panes held until the person unlocks it (not kept anywhere). */
  locked: true,
  /** Browser-only mode: files from the page, no folders or live sources (the app has those). */
  browserOnly: !!(globalThis as { __tlmBrowserOnly?: unknown }).__tlmBrowserOnly,
  /** Whether a folder can be opened: always in the app, only where the browser has `showDirectoryPicker` in a tab. */
  canFolder: !(globalThis as { __tlmBrowserOnly?: unknown }).__tlmBrowserOnly || typeof (globalThis as { showDirectoryPicker?: unknown }).showDirectoryPicker === 'function',
  /** The viewer's export: its files, when it was made (Unix ms) and the app version, for the header. */
  viewerInfo: ((globalThis as { __tlmViewerInfo?: unknown }).__tlmViewerInfo ?? null) as null | { files: string[]; created: number | null; version: string },
  /** A layout that names files this tab doesn't have (`accel_x·2` needs file 2): the picker asks for them first. */
  slotPick: null as null | { name: string; need: number[]; pick: Record<number, string> },
  /** The files of the tab in front when it holds several (empty: one file). */
  slots: [] as SlotRow[],
  /** The open file's name and path ('' when none). */
  file: '',
  /** The folder Explorer lists (null: none open). */
  folder: null as FolderEntry | null,
  /** A folder being listed, shown in Explorer after a moment with the files found so far (Windows test plan 2.1). */
  listing: null as { path: string; name: string; files: number } | null,
  /** Its channels' names and units. */
  channels: [] as { name: string; unit: string | null; category?: string | null; /** A text channel's texts (value k is labels[k]). */ labels?: string[]; /** Samples called missing in this file. */ missing?: number; /** A derived channel: its recipe's expression. */ derived?: { expr: string; automatic: boolean } }[],
  path: '',
  /** How the open file's times read: sample numbers, dates and times, or offsets from its start. */
  time: 'relative' as FileTime,
  /** The view's time range, its span, and the pointer's time over a plot. */
  range: '',
  span: '',
  pointer: '',
  /** Measure's Stats panel title: what the stats cover. */
  statsTitle: 'Stats · visible range',
  canBack: false,
  /** The start page is open over the panes (it is also what shows with no file). */
  start: false,
  /** A Report tab is in front: the set it reports (S5.3-15); no file is then. */
  /** The Report tab in front: its key (`reportKey`, its sets one per line). */
  report: null as null | { set: string },
  /** A File stats tab is in front: what it shows is its tab's `stats`; no file is then. */
  fileStats: false,
  /** The time widgets and tiles read at (ns): the pointer, the playhead, cursor A or the end of the view; null with no file. */
  readAt: null as string | null,
  /** The pointer's time over a chart (ns), for panes that mark it (XY). */
  hover: null as string | null,
  /** Focus mode: only the panes and the range show. */
  focus: false,
  /** How often each open file's values changed under the same file id and view (`valuesChanged`): a scale, missing values,
   *  derived channels, a time map. What a pane keeps by file and view is read again when it goes up. */
  revs: {} as Record<number, number>,
  /** The open file's id, the time view and the cursors (exact ns as decimal strings), for table panes. */
  view: { file: null as number | null, t0: '0', t1: '1', first: '0', end: '1', A: null as string | null, B: null as string | null },
  /** What the charts mark: where the filter of table pane `pane` matches, and the rows Apply to charts leaves out,
   * as runs of time (ns). */
  marks: null as null | { pane: number; hits: [bigint, bigint][]; excluded: [bigint, bigint][]; overview: [bigint, bigint][] },
  /** The time span of the rows each table pane shows, by pane: a shaded band on the charts. */
  bands: {} as Record<number, [bigint, bigint]>,
  /** The table pane last scrolled: its band shows when no table pane is selected (one band at a time; owner, Dec 3). */
  bandLast: null as number | null,
  /** The band's tag while the pointer is over the band: the table pane it shows, and where (viewport px). */
  bandTag: null as null | { pane: number; x: number; y: number },
  /** A table's Apply to charts is on: how many rows it leaves out, and the pane that holds it. */
  filtered: null as null | { rows: number; pane: number },
  /** Both cursors are placed; any is. */
  cursors: false,
  anyCursor: false,
  /** Measure was closed by hand while cursors are placed: it stays closed until they're cleared. */
  measureDismissed: false,
  /** The last query (points, kind, time), for the status bar. */
  perf: '',
  /** A message for the person (an error, or what an edit did), shown under the top bar until closed. */
  note: '',
  /** Undoes what the note says was done (or, with `noteAction`, does what that names). */
  undo: null as null | (() => void),
  noteAction: 'Undo',
  /** The note says something finished well (an export): its dot is the accent colour, not the warning one. */
  noteOk: false,
  /** Work that runs on after its dialog closed (an HTML export): shown under the top bar with a progress bar. */
  task: null as null | { label: string; done: number; total: number },
  /** Files being opened: a placeholder in the tab strip each until its tab is up. */
  opening: [] as string[],
  /** Files opening together in one tab: the panes wait for all of them (owner, Nov 30: the first file's own layout
   *  showed, then turned into the together layout). */
  assembling: null as string | null,
  /** The views shared in Explorer's folder (`.tlmbench/views/`): each file's layout, or why it can't be read. */
  shared: [] as { file: string; ws: Workspace | null; error: string | null }[],
});

/** Measure shows when opened by hand, or by itself when both cursors are placed. */
export const measureShown = (open: boolean, auto: boolean) => open || (auto && ui.cursors && !ui.measureDismissed);

/** What the shell's controls do: app.ts fills these in. */
export const actions = {
  open: () => {},
  openFolder: () => {},
  refreshFolder: () => {},
  openPath: (_path: string) => {},
  /** Opens a file and closes every other tab. */
  openOnly: (_path: string) => {},
  closeFile: () => {},
  showTab: (_key: number) => {},
  closeTab: (_key: number) => {},
  closeOtherTabs: (_key: number) => {},
  /** Shows a tab in a new window and closes it here. */
  moveToWindow: (_key: number, _keep?: boolean) => {},
  /** A tab dragged out of the strip, let go at a screen point (logical pixels). */
  dropTab: (_key: number, _x: number, _y: number) => {},
  /** Closes a file: every tab showing it. */
  closePath: (_path: string) => {},
  openWithSystem: (_path: string) => {},
  /** Shows a file or folder in the system's file manager (Finder, File Explorer); the app itself runs nothing. */
  revealPath: (_path: string) => {},
  /** Closes the folder's tabs and forgets its saved session. */
  resetSession: () => {},
  /** Opens a folder's session ('' : the files opened without a folder): its folder in Explorer and its tabs. */
  openSession: (_folder: string) => {},
  /** Opens several files, each in a tab of its own (the last in front). */
  openPaths: (_paths: string[]) => {},
  /** Several files in one tab: add a file to the tab in front, close one of them, make one the primary. */
  addToTab: (_path: string) => {},
  /** Open together: the first file in a tab, the others on its timeline. */
  openTogether: (_paths: string[]) => {},
  closeSlot: (_slot: number) => {},
  makePrimary: (_slot: number) => {},
  /** A file's alignment: choose a method (with its parameters), nudge it, lock it, add a sync point from cursors A and B. */
  alignSet: (_slot: number, _method: AlignMethod, _arg?: { seconds?: number; channel?: string; inTarget?: string; plugin?: string; params?: string }) => {},
  alignRuleToggle: (_slot: number) => {},
  alignApply: (_slot: number) => {},
  alignDiscard: (_slot: number) => {},
  alignNudge: (_slot: number, _seconds: number) => {},
  alignLock: (_slot: number, _on: boolean) => {},
  alignPair: (_slot: number) => {},
  alignPairs: (_slot: number, _pairs: [number, number][]) => {},
  /** Channel prefix…: what a file's channels are called in legends and menus ('' for its name). */
  setPrefix: (_path: string, _prefix: string) => {},
  /** The slot picker: Open layout with the files chosen (an empty choice leaves that file out), or Cancel. */
  slotPickGo: () => {},
  slotPickCancel: () => {},
  /** Compare runs: two files in one tab with a pane per shared channel. */
  compare: (_a: string, _b: string) => {},
  /** Shows a file's import dialog again (its saved settings first); a recording that isn't a CSV opens as it is. */
  importAgain: (_path: string) => {},
  /** The import dialog: Open / Add to Explorer, and Cancel. */
  /** Import all: the dialog for the files whose headers have no saved settings, opening nothing. */
  importAll: (_paths: string[]) => {},
  importGo: () => {},
  importCancel: () => {},
  /** The Recipes manager's Import profiles tab: change one (name, recipes, layout, panes, prefix), use the tab in front as its layout, forget one. */
  profileChange: (_header: string[], _patch: Record<string, unknown>) => {},
  profileLayoutFromTab: (_header: string[]) => {},
  profileForget: (_header: string[]) => {},
  /** Loads the check sets and recipes the import dialog offers to attach to a profile. */
  importExtras: async (): Promise<void> => {},
  /** Export data… and Save the view as an image…: open the dialogs, write the files. */
  /** Derive…: a new channel from these channels (none, one, or two), editing a derived channel's recipe, removing it. */
  deriveOpen: (_chs: number[]) => {},
  /** Moves channels of one file to a category (a dialog at x, y). */
  categoryDialog: (_chs: number[], _x: number, _y: number) => {},
  deriveEdit: (_ch: number) => {},
  deriveTemplate: (_id: string) => {},
  deriveExpr: (_text: string) => {},
  deriveSubmit: () => {},
  deriveClose: () => {},
  deriveRemove: (_ch: number, _from: 'file' | 'all') => {},
  /** Events: add a marker at cursor A or a range A–B to the open file, save an edited one, delete one, frame one in the view. */
  eventAdd: (_range: boolean) => {},
  /** A pane's event markers were switched: draw and save the layout. */
  eventsRedraw: () => {},
  eventSave: (_e: TlmEvent) => {},
  eventDelete: (_id: string) => {},
  /** Moves an event you added to another file of the tab (its slot). */
  eventMove: (_id: string, _slot: number) => {},
  /** A browser tab's: the events you added to file n of the tab, as a download. */
  eventsExport: (_slot: number) => {},
  eventShow: (_id: string) => {},
  /** Rules & checks: keep a set (the name it had before, for an edit; an error to show, or null), delete one, run one
   *  row on the file in front (the editor's preview), frame a violation, open the editor on a set (null: a new one) at a
   *  row, run everything that applies again. */
  /** Saves a set (`was`: its name before, null for a new one); `file`: attach a new set to that file as it is saved. */
  checkSave: async (_set: CheckSet, _was: string | null, _file?: string | null, _layout?: string | null): Promise<string | null> => null,
  checkDelete: (_name: string) => {},
  checkPreview: async (_c: Check): Promise<Outcome | null> => null,
  checkShow: (_start: string, _end: string) => {},
  /** A table's filters as a new rule in Event rules (Save as rule). */
  filterRule: (_pane: number) => {},
  checkRow: (_ch: number, _k: { name: string; expect: string; when?: string }) => {},
  /** Brings back the reports kept for these sets' last folder runs, side by side. */
  checkFolderLoad: (_sets: string[]) => {},
  checkEditor: (_name: string | null, _focus?: number, _rule?: boolean, _fromLimits?: boolean) => {},
  checkRun: () => {},
  /** The folder run: run a set on Explorer's folder, write its results as CSV, open a grid cell's file at its first violation in the group. */
  checkFolderRun: (_sets: string[]) => {},
  checkFolderStop: () => {},
  checkFolderCsv: () => {},
  /** A browser tab's: a set as a download, and sets from files. */
  checkSetExport: (_name: string) => {},
  checkSetsImport: () => {},
  /** Save report…: the folder run's files and sets, or the tab in front's files with the sets that run on them. */
  saveCheckReport: (_of: 'folder' | 'tab') => {},
  checkOpenCell: (_path: string, _set: string, _group: string) => {},
  /** Opens (or brings to the front) the Report tab of a set run on the folder; the set reported can change there. */
  openReport: (_set?: string) => {},
  reportSets: (_sets: string[]) => {},
  /** Opens the File stats tab of a folder (Explorer's, or `paths[0]`), the files in tabs or the ones named, or brings it to the front; `here` changes the one in front instead. */
  openFileStats: (_from: 'folder' | 'tabs' | 'files', _paths?: string[], _here?: boolean) => {},
  stopFileStats: () => {},
  saveFileStats: (_csv: string) => {},
  /** The files open in tabs, live sources aside. */
  openFilePaths: (): string[] => [],
  /** Opens a file with cursor A at a time (ns, decimal), its channel charted. */
  openFileOf: (_path: string, _part?: string) => {},
  openFileAt: (_path: string, _part: string | undefined, _channel: string, _t: string) => {},
  syncExprEnv: async () => {},
  /** The Recipes manager: open, close, edit / duplicate / delete a recipe, automatic on or off, Export… and Import… text. */
  /** Share…: the dialog that writes what you pick to the folder's .tlmbench/ (or takes the folder's), and Export…. */
  shareOpen: () => {},
  /** Keeps what the CLI reads of the settings (`config_mirror`) up to date. */
  mirrorConfig: () => {},
  shareClose: () => {},
  shareApply: () => {},
  shareExport: () => {},
  recipesOpen: () => {},
  recipesClose: () => {},
  recipeEdit: (_name: string) => {},
  recipeDuplicate: (_name: string) => {},
  recipeToFront: (_name: string) => {},
  recipeDelete: (_name: string) => {},
  recipeAuto: (_name: string, _on: boolean) => {},
  recipesExport: () => {},
  recipesImport: (_text: string) => {},
  exportOpen: () => {},
  /** Settings › Reset app…: what was ticked ('settings', 'profiles', 'recipes', 'checks', 'layouts', 'events', 'widgets', 'alignments', 'cache'). */
  resetApp: (_what: string[]): Promise<void> => Promise.resolve(),
  htmlOpen: () => {},
  htmlGo: () => {},
  htmlClose: () => {},
  htmlSizes: () => {},
  exportGo: () => {},
  exportClose: () => {},
  imageOpen: () => {},
  imageGo: () => {},
  imageClose: () => {},
  /** The descriptor form for a file: the descriptor that names it, else a new one. */
  descriptorForm: (_path: string) => {},
  sniffFiles: (_paths: string[]) => {},
  dscPick: (_id: string) => {},
  dscUseFolders: async () => {},
  dscPreview: () => {},
  dscFind: () => {},
  dscSave: () => {},
  dscOpen: () => {},
  dscShareGo: () => {},
  dscClose: () => {},
  /** Closes several files, with Undo. */
  closePaths: (_paths: string[]) => {},
  saveSession: () => {},
  /** The native file picker for these extensions; null when cancelled. */
  pickFile: async (_ext: string[]): Promise<string | null> => null,
  fit: () => {},
  toggleTheme: () => {},
  toggleFocus: (_on?: boolean) => {},
  back: () => {},
  clearCursors: () => {},
  /** Fills Measure's panels again (one was just shown or moved). */
  refreshMeasure: () => {},
  /** Cursor A at a time the core gave (a statistic's min or max). */
  cursorAAt: (_t: string) => {},
  /** Asks again for the Stats panes' and stat tiles' numbers, a moment later. */
  paneStatsSoon: () => {},
  /** Places cursor A or B at a time (a table row). */
  placeCursor: (_which: 'A' | 'B', _t: bigint) => {},
  /** The pane and time under the pointer on a chart's plot (its right-click menu); null off every plot. */
  timeAt: (_x: number, _y: number): { pane: number; t: bigint } | null => null,
  /** A time as the readouts write it. */
  timeText: (_t: bigint): string => '',
  /** Centres the time view on a time, keeping its span. */
  centreOn: (_t: bigint) => {},
  /** Sets the time view (an XY pane's Alt-drag); refused while the view is locked. */
  setTimeView: (_t0: bigint, _t1: bigint) => {},
  /** The charts, overview and stats ask again (after what the core leaves out of them changed). */
  refreshViews: () => {},
  /** The pointer is over a table row (a time), or left the table (null): the charts show it as a hover line. */
  hoverAt: (_t: bigint | null) => {},
  /** The charts draw again (their marks changed). */
  redraw: () => {},
  /** Workspaces: Save as… (a layout of tab `key`, which then shows it; an error to show, or null), Save layout,
   * Revert changes, Delete layout, open one in a tab (on the file in front), and a new empty one. */
  saveAs: (_key: number, _name: string): string | null => null,
  saveWs: (_key: number) => {},
  /** ⌘S: saves the layout in front (a file tab asks for a name first). */
  saveFront: () => {},
  revertWs: (_key: number) => {},
  deleteWs: (_name: string) => {},
  /** Renames one of your layouts (an error to show, or null); open tabs follow. */
  renameWs: (_from: string, _to: string): string | null => null,
  /** Open with layout ▸ on a file's right-click: the file, then the layout (yours, or a shared one by its file) on it. */
  openWithLayout: (_path: string, _name: string, _shared?: string) => {},
  openEachWithLayout: (_paths: string[], _name: string, _shared?: string) => {},
  /** Duplicate recipe…: the Derive dialog prefilled as a new recipe; Save as new: the Edit recipe dialog's copy. */
  deriveDuplicate: (_name: string) => {},
  deriveSaveAsNew: () => {},
  openWs: (_name: string) => {},
  /** Pins a layout or recipe to the top bar, or takes it off (at most 8). */
  togglePin: (_kind: Pin['kind'], _name: string) => {},
  /** A pinned recipe's click: it joins the file in front. */
  runPin: (_kind: Pin['kind'], _name: string) => {},
  newWs: (_name: string): string | null => null,
  /** Shared views: list the folder's again, open one, share tab `key`'s layout under a name, export it to a file. */
  loadShared: () => {},
  openShared: (_file: string) => {},
  /** A browser tab's: a layout from a file. */
  layoutsImport: () => {},
  share: (_key: number, _name: string): string | null => null,
  exportWs: (_key: number) => {},
  /** What a pane's axis shows now, in its units (null before it's drawn). */
  axisRange: (_i: number, _key: 'u0' | 'u1'): [number, number] | null => null,
};

/** The one lock (owner, Nov 16, D-ui-62): it holds the time view and, unless the setting says not to, the layout. The app
 * keeps it in settings; a viewer opens locked and doesn't keep an unlock across reloads. */
export const isLocked = (): boolean => (ui.viewer ? ui.locked : settings.locked);
export function setLocked(on: boolean): void {
  if (ui.viewer) ui.locked = on;
  else setSetting('locked', on);
}
/** Whether the layout can't be changed now (a viewer's lock always holds its layout). */
export const viewLocked = (): boolean => (ui.viewer ? ui.locked : settings.locked && settings.lockLayout);

/** File `file`'s count in `ui.revs`: how often its values changed under the same id and view. */
export const revOf = (file: number | null): number => (file == null ? 0 : (ui.revs[file] ?? 0));
