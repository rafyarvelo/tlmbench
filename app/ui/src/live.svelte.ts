// Live: a tab whose file grows, its view following now (design: Live streaming). A live tab is a file tab whose file
// grows; this is what its strip shows. app.ts polls the source and moves the view.
import type { ConnectForm, TriggerForm } from './settings.svelte';
import { tabs } from './tabs.svelte';

/** A source's stream health (tlmbench_live::Health). */
export interface Health {
  endpoint: string;
  bytes_in: number;
  records_in: number;
  records_dropped: number;
  records_written: number;
  sequence_missing: number;
  sequence_repeated: number;
  malformed_bytes: number;
  rows_skipped: number;
  rows_back_in_time: number;
  /** The recording's files; a packet stream's one raw file (`source-1.bin`). */
  files: string[];
  /** A raw stream: bytes that found the ring full, missing from the recording. */
  bytes_dropped?: number;
  ring_bytes: number;
  ring_high_water_bytes: number;
  ended: boolean;
  error: string | null;
  paused: boolean;
  seconds: number;
  /** TCP and serial with Reconnect: the link dropped and the source is connecting again; how many times it has. */
  reconnecting?: boolean;
  reconnects?: number;
  /** The device's clock went back by more than a second this many times; each jumps following to its new time. */
  clock_resets?: number;
}

/** Where a trigger stands (tlmbench_store::trigger::Status). */
export interface TriggerStatus {
  armed: boolean;
  count: number;
  /** The latest crossing, ns as text. */
  last: string | null;
  /** Fired, and the recording hasn't reached its post time yet. */
  pending: boolean;
  error: string | null;
  spec: (Omit<TriggerForm, 'channel'> & { channel: string }) | null;
  /** The same crossing as an event rule's condition. */
  rule: string | null;
}

/** One source of the session, as its card shows it. */
export interface SourceCard {
  /** The tab's key; `file` is the source's own id in the core (a tab of several sources has a card for each). */
  key: number;
  file: number;
  /** The first source of its tab (the one the strip's readouts follow). */
  primary: boolean;
  name: string;
  endpoint: string;
  health: Health;
  /** The source was stopped by hand (else it ended by itself, or runs). */
  stopped: boolean;
  /** A replay, whose pause is a real pause. */
  replay: boolean;
  /** Where its session is recorded, and whether it is kept. */
  session: string;
  recording: boolean;
}

/** Window presets, in seconds. */
export const LIVE_WINDOWS = [10, 30, 60, 300];

/** Speeds a file playback runs at. */
export const LIVE_SPEEDS = [0.5, 1, 2, 5, 10, 50];

/** The state a source is in, for its badge and card. */
export function stateOf(h: Health | null, stopped: boolean): 'streaming' | 'paused' | 'stopped' | 'ended' | 'reconnecting' {
  if (!h) return 'streaming';
  if (stopped) return 'stopped';
  if (h.ended) return 'ended';
  if (h.reconnecting) return 'reconnecting';
  return h.paused ? 'paused' : 'streaming';
}

export const live = $state({
  /** The tab in front is a live one. */
  on: false,
  /** The view follows now (a view you choose holds it; Jump to live comes back). */
  following: true,
  win: 30,
  /** Seconds recorded, and how far back the view's end is (0 when following). */
  recorded: 0,
  back: 0,
  health: null as Health | null,
  session: '',
  /** What this session's source is called. */
  name: '',
  /** The recording is kept (Record while streaming was on). */
  recording: true,
  /** The source was stopped by hand. */
  stopped: false,
  /** The source in front is a replay of a file. */
  replay: false,
  trigger: null as TriggerStatus | null,
  /** The Sources panel is open. */
  sources: false,
  /** Every live tab's source (the Sources panel's cards). */
  cards: [] as SourceCard[],
  /** The Connect dialog is open, and why the last connect failed. */
  connect: false,
  /** Connecting from a live tab adds a source to its session (the tab's key), or opens a tab of its own (null). */
  addTo: null as number | null,
  /** The form the dialog opens with (a saved connection), and the one it was saved as. */
  preset: null as (Partial<ConnectForm> & { id?: string }) | null,
  error: '',
  connecting: false,
  /** Nothing answered the first try to connect, and the core keeps trying: what the dialog says meanwhile. */
  waiting: '',
  /** The session drawn small behind the scrubber: points in 0..1 across and 0..1 up, as an SVG path. */
  trace: '',
});

/** What a Connect dialog hands over. */
export interface ConnectArgs {
  endpoint: string;
  descriptor: string;
  name: string;
  record: boolean;
  /** TCP and serial: connect again when the link drops. */
  reconnect?: boolean;
  /** Where the recording goes; empty: Settings' folder. */
  recordTo?: string;
  /** A stream recorded raw (a packet description's or a plugin's): its file's extension; empty is their own. */
  ext?: string;
  /** A decoder plugin (its name) that decodes the stream instead of a descriptor. */
  plugin?: string;
}

/** What the strip and the dialog do: app.ts fills these in. */
/** How a source decodes; after a read, its latest frame and the frames a second brought (S5.5-02). */
export interface Preview {
  detail: string;
  channels: [string, string | null][];
  values?: [string, number][];
  seen_hz?: number;
  /** The stream is recorded raw, as received (a packet description's): the file extension it gets by default. */
  raw_ext?: string;
}

export const liveActions = {
  connect: (_a: ConnectArgs, _save: boolean, _form: ConnectForm) => {},
  setWindow: (_s: number) => {},
  jump: () => {},
  scrub: (_fraction: number) => {},
  stop: (_key?: number, _file?: number) => {},
  /** Pauses or resumes a source (the one in front when no key). */
  pause: (_key?: number, _file?: number) => {},
  /** Closes a source's tab. */
  remove: (_key: number, _file?: number) => {},
  /** Starts an event rule that marks the armed trigger's crossings in any recording. */
  makeRule: () => {},
  /** Opens a source's tab. */
  show: (_key: number) => {},
  /** Arms a trigger, or stops it (null); returns why it couldn't. */
  trigger: async (_spec: TriggerForm | null): Promise<string | null> => null,
  preview: async (_endpoint: string, _descriptor: string, _read = false, _plugin = ''): Promise<Preview | string> => '',
  /** Keeps the changes made to a saved connection in the Connect dialog, without connecting (D-ui-01). */
  saveConnection: (_id: string, _form: ConnectForm) => {},
  /** Opens the Connect dialog: for a session in front, "+ Add source" (its source joins it). */
  openConnect: (add: boolean, preset?: Partial<ConnectForm> & { id?: string }) => {
    live.addTo = add ? tabs.active : null;
    live.preset = preset ?? null;
    live.error = '';
    live.connect = true;
  },
};
