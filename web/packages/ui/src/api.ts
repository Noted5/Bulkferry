import { has, t } from "@/lang";

export class ApiError extends Error {
  status: number;
  code: string;
  more: Record<string, unknown>;

  constructor(status: number, code: string, message: string, more: Record<string, unknown> = {}) {
    super(message);
    this.status = status;
    this.code = code;
    this.more = more;
  }
}

/** Translated if the language file knows the code, otherwise the sentence of the server. */
export function explain(error: unknown): string {
  if (!(error instanceof ApiError)) return t("error.unknown");
  const key = `error.${error.code}`;
  return has(key) ? t(key) : error.message;
}

type Options = { body?: unknown; raw?: BodyInit; headers?: Record<string, string>; signal?: AbortSignal };

let askPassword: (() => Promise<boolean>) | undefined;

/** The website shows a dialog when the server wants the password again. */
export function onPasswordNeeded(ask: () => Promise<boolean>) {
  askPassword = ask;
  return () => {
    askPassword = undefined;
  };
}

let signedOut: (() => void) | undefined;

/** Called when the session has ended. */
export function onSignedOut(tell: () => void) {
  signedOut = tell;
  return () => {
    signedOut = undefined;
  };
}

export async function send(method: string, path: string, options: Options = {}): Promise<Response> {
  const { body, raw, headers, signal } = options;
  let response: Response;
  try {
    response = await fetch(`/api/v1${path}`, {
      method,
      signal,
      headers: { ...(body !== undefined && { "content-type": "application/json" }), ...headers },
      body: body !== undefined ? JSON.stringify(body) : raw,
    });
  } catch (error) {
    if (signal?.aborted) throw error;
    throw new ApiError(0, "offline", t("error.offline"));
  }
  if (response.ok) return response;
  const { code, message, ...more } = await response
    .json()
    .then((answer) => answer.error)
    .catch(() => ({ code: "unknown", message: t("error.unknown") }));
  if (code === "sign_in") signedOut?.();
  if (code === "confirm" && askPassword && (await askPassword())) return send(method, path, options);
  throw new ApiError(response.status, code, message, more);
}

export const api = async <T>(method: string, path: string, body?: unknown): Promise<T> =>
  (await send(method, path, { body })).json();

export const get = <T>(path: string, signal?: AbortSignal): Promise<T> =>
  send("GET", path, { signal }).then((response) => response.json());

// What the server answers. The full description is in docs/openapi.yaml.

export type Role = "admin" | "user";

export type State = {
  setup_needed: boolean;
  user: { id: string; name: string; role: Role; limits: Limits } | null;
  https: boolean;
  warning: string | null;
  passkeys: boolean;
  /** Emails can be sent */
  mail: boolean;
  /** Links can be encrypted from here */
  encrypted: boolean;
  version: string;
  name: string;
  accent: string;
  accent_color: string;
  logo: number | null;
  backgrounds: string[];
  /** When the next background picture comes */
  background: "never" | "visit" | "page" | "time";
  shuffle: boolean;
  slideshow: number;
  theme: "system" | "light" | "dark";
  side: "left" | "center" | "right";
  note: string;
  /** Other services for signing in. Empty where they cannot work */
  services: { id: string; name: string; issuer: string }[];
  /** What went wrong at such a service. Told once */
  problem: string | null;
  has_password: boolean;
  imprint: boolean;
  privacy: boolean;
  version_days: number;
  uploaders: "admin" | "users" | "anyone";
  anonymous: boolean;
  default_lifetime: number | null;
  max_lifetime: number | null;
  max_share_size: number | null;
  /** How many things an admin should look at */
  news: number;
};

export type Limits = { storage_limit: number | null; share_limit: number | null; lifetime_limit: number | null };

export type SharedFile = {
  id: string;
  path: string;
  size: number;
  modified: number | null;
  received?: number;
  /** Its number in an encrypted link */
  n?: number;
  /** For its owner, the reason */
  held_back?: boolean | string | null;
  /** The virus scanner has not looked at it yet. */
  scanning?: boolean;
  /** For its owner: what the scanner said */
  scan?: "waiting" | "queued" | "clean" | "infected" | "large" | "failed" | "released" | null;
  thumb?: boolean;
  view?: "image" | "heic" | "raw" | "psd" | "ai" | "video" | "audio" | "pdf" | "text" | null;
};

/** What one link has instead of the look of the server */
export type OwnLook = { accent: string | null; accent_color: string | null; background: string | null };

export type Audience = "anyone" | "users" | "some";

/** A link that opens later. `opens_in` counts from the clock of the server. */
export type Closed = { opens: number; opens_in: number; title: string; message: string; sender: string; look: OwnLook };

export type Status = "uploading" | "stalled" | "ready" | "expired" | "revoked" | "failed";

export type Share = {
  status: Status;
  title: string;
  message: string;
  sender: string;
  as_zip: boolean;
  /** Files and names are unreadable without the part behind the # of the link. */
  encrypted: boolean;
  size: number;
  zip_size?: number;
  created: number;
  ready: number | null;
  expires: number | null;
  /** Set as long as visitors have to wait */
  opens: number | null;
  look: OwnLook;
  received?: number;
  speed?: number;
  seconds_left?: number | null;
  /** Some files wait for the virus scanner. */
  scanning?: boolean;
  files: SharedFile[];
};

/** A file in a shared room */
export type RoomFile = SharedFile & {
  by: string;
  /** Not only a name that somebody gave, but an account on this server */
  account: boolean;
  added: number;
  /** Added by this person, who may also delete it */
  mine: boolean;
};

/** Files that somebody is adding to a room right now */
export type Adding = { id: string; by: string; account: boolean; files: number; size: number; received: number; stalled: boolean; mine: boolean };

export type Room = {
  status: "open";
  title: string;
  message: string;
  owner: string;
  created: number;
  expires: number | null;
  size: number;
  files: RoomFile[];
  /** Bytes that still fit in. `null`: no limit */
  left: number | null;
  may_add: boolean;
  /** The owner, or an admin */
  own: boolean;
  adding: Adding[];
};

export type OwnShare = Share & {
  id: string;
  url: string;
  password: boolean;
  lifetime: number | null;
  downloads: number;
  card: boolean;
  audience: Audience;
  /** The names of those who may open it, with the audience "some" */
  guests: string[];
  /** When the files of a withdrawn link are deleted */
  purge: number | null;
  received_files: boolean;
  /** It is part of a shared room. */
  in_room: boolean;
  /** Set if the files go to one computer. Then there is no link. */
  offer?: "waiting" | "accepted" | "declined" | "expired" | "taken" | "failed";
  /** Files that are still being added to a link that works already */
  adding?: SharedFile[];
  old: { id: string; path: string; size: number; until: number }[];
};
