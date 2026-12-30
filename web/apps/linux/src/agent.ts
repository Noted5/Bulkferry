// What the agent and the window say to each other. The same as in crates/bf-ipc/src/messages.rs, as JSON.

import { Channel, invoke } from "@tauri-apps/api/core";

export type Kind = "folder" | "picture" | "video" | "audio" | "document" | "archive" | "program" | "other";
export type Happening = "incoming" | "received" | "sent" | "link_ready" | "failed" | "downloaded";
export type Trust = "ask" | "trusted" | "blocked";
export type Events = Record<Happening, boolean>;

export type Settings = {
  name: string;
  anonymous: boolean;
  welcomed: boolean;
  online: boolean;
  port: number;
  download_dir: string | null;
  sort: "off" | "type" | "date";
  kind_folders: Partial<Record<Kind, string>>;
  existing: "keep_both" | "replace" | "ask";
  speed_limit: number | null;
  theme: "system" | "light" | "dark";
  sound: boolean;
  volume: number;
  sounds: Events;
  notifications: Events;
  quiet: boolean;
  localsend: boolean;
  link_server: string;
};

export type Person = {
  id: string;
  name: string;
  os: string;
  known: boolean;
  trusted: boolean;
  name_taken: boolean;
  picture: string | null;
  guest: boolean;
  server: boolean | null;
};
export type File = { id: number; path: string; size: number | null; dir: boolean };
export type Offer = {
  id: string;
  from: Person;
  files: File[];
  count: number;
  total: number;
  folder: string;
  free: number | null;
  taken: number;
  elsewhere: number;
};
export type Stage =
  | "Waiting" | "Connecting" | "Asking" | "Running" | "Paused" | "Held" | "Queued" | "Done" | "Cancelled"
  | { Failed: string };
export type Transfer = {
  id: string;
  receiving: boolean;
  other: Person;
  files: File[];
  count: number;
  bytes: number;
  total: number;
  speed: number;
  left: number | null;
  current: string | null;
  stage: Stage;
  failed: [string, string][];
  link: { url: string; password: boolean; expires: number | null } | null;
};
export type Text = { id: string; from: Person; body: string };
export type Known = {
  id: string;
  name: string;
  trust: Trust;
  last_seen: number;
  folder: string | null;
  near: boolean;
  wakes: boolean;
};
export type Way = "Looking" | "Home" | "Internet" | { Lost: string };
export type Server = {
  id: string;
  name: string;
  address: string;
  way: Way;
  version: string;
  user: string;
  room: number;
  uploads: boolean;
  anonymous: boolean;
  encrypted: boolean;
  default_lifetime: number | null;
  max_lifetime: number | null;
  max_size: number | null;
};
export type Life = { Uploading: number } | "Ready" | { Withdrawn: number | null } | "Over";
export type MyLink = {
  server: string;
  id: string;
  url: string;
  name: string;
  life: Life;
  files: number;
  bytes: number;
  encrypted: boolean;
  password: boolean;
  from: string | null;
  downloads: number;
  created: number;
  expires: number | null;
  opens: number | null;
};
export type Inbox = { server: string; id: string; url: string; title: string; uploads: number; expires: number | null };
export type End = { medium: "Cable" | "Wifi" | "Other"; speed: number };
export type Speed = { there: number; back: number; here: End; other: End };
export type Update =
  | "None" | "Unknown" | "Looking" | "Newest"
  | { Found: string } | { Loading: [string, number] } | { Ready: string } | { Failed: string };

export type State = {
  version: string;
  settings: Settings;
  online: boolean;
  problem: string | null;
  addresses: string[];
  nearby: Person[];
  offers: Offer[];
  transfers: Transfer[];
  texts: Text[];
  devices: Known[];
  autostart: boolean;
  menu: boolean;
  localsend_problem: string | null;
  guest: { address: string; files: number; downloaded: number; busy: boolean; browser: string | null } | null;
  check: { device: string; result: { Ok: Speed } | { Err: string } | null } | null;
  update: Update;
  servers: Server[];
  links: { links: MyLink[]; inboxes: Inbox[]; problems: [string, string][] } | null;
};

export type Show =
  | "Home" | "Settings" | "Links" | "Update"
  | { Send: string[] } | { Text: string } | { Offer: string } | { Transfer: string | null };
export type Place = "Centre" | "Tray" | "Quiet";
export type Push = { State: State } | { Show: [Show, Place] };

type Change = { Extend: number | null } | "Withdraw" | "Restore";
export type Command =
  | "Shown" | "ClearHistory" | "Picture" | "LookForUpdate" | "InstallUpdate" | "Quit"
  | { Viewing: string | null }
  | { Find: string }
  | { Send: { to: string[]; paths: string[]; zip: boolean } }
  | { Text: { to: string[]; body: string } }
  | { Share: { server: string; paths: string[]; zip: boolean; encrypt: boolean; password: string | null; lifetime: number | null } }
  | { Copy: string }
  | { CopyLink: string }
  | { Connect: { address: string; code: string; instead: string | null } }
  | { Disconnect: string }
  | { Links: boolean }
  | { Change: { server: string; link: string; what: Change } }
  | { OpenInbox: { server: string; title: string; lifetime: number | null } }
  | { CloseInbox: { server: string; inbox: string } }
  | { Pause: string } | { Resume: string } | { First: string } | { Wait: string }
  | { Invite: string[] | null }
  | { Check: string }
  | { Accept: { offer: string; files: number[] | null; replace: boolean | null } }
  | { Decline: string }
  | { Folder: { offer: string; folder: string } }
  | { Cancel: string } | { Retry: string } | { Dismiss: string } | { Reveal: string } | { Locate: string }
  | { Save: Settings }
  | { Online: boolean }
  | { Trust: { device: string; trust: Trust } }
  | { Rename: { device: string; name: string } }
  | { Keep: { device: string; folder: string | null } }
  | { Forget: string }
  | { Play: Happening }
  | { Autostart: boolean } | { Menu: boolean };

export type Past = {
  time: number;
  direction: "sent" | "received";
  device: string;
  device_name: string;
  names: string[];
  files: number;
  bytes: number;
  sources: string[];
  zip: boolean;
  folder: string | null;
  link: string | null;
  problem: string | null;
};

/** Something that was chosen. The size of a folder comes later. */
export type Item = { path: string; name: string; kind: Kind; size: number | null; files: number };
export type Pick = "files" | "folders" | "folder";

export type Start = { state: State; show: Show; place: Place; program: string };

/** What the program around this page can do */
export const system = {
  start: (hear: (push: Push | null) => void) => {
    const channel = new Channel<Push | null>();
    channel.onmessage = hear;
    return invoke<Start>("start", { channel });
  },
  /** Waits for the answer of the agent. An error is a sentence for people. */
  ask: (command: Command) => invoke<string | null>("ask", { command }),
  look: (paths: string[]) => invoke<{ items: Item[]; problems: string[] }>("look", { paths }),
  measure: (path: string) => invoke<[number, number]>("measure", { path }),
  pick: (what: Pick) => invoke<string[]>("pick", { what }),
  pickPicture: () => invoke<ArrayBuffer>("pick_picture"),
  savePicture: (jpeg: Uint8Array) => invoke<void>("save_picture", jpeg),
  removePicture: () => invoke<void>("remove_picture"),
  /** The own picture, or that of somebody nearby */
  face: (path: string | null) => invoke<ArrayBuffer>("face", { path }),
  past: () => invoke<Past[]>("past"),
  pasted: () => invoke<string | null>("pasted"),
  browse: (address: string) => invoke<void>("browse", { address }),
  onTop: (on: boolean) => invoke<void>("on_top", { on }),
  theme: (dark: boolean | null) => invoke<void>("theme", { dark }),
  /** The first page is painted. */
  painted: () => invoke<void>("painted"),
};
