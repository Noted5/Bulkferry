import { useSyncExternalStore } from "react";
import { ApiError, api, type OwnShare, send } from "@/api";
import type { Picked } from "./files";
import type { News, Start } from "./worker";

/** Lives outside the pages, so an upload goes on while somebody looks at their links. */
export type Upload = {
  id: string;
  url: string;
  title: string;
  files: number;
  size: number;
  sent: number;
  speed: number;
  phase: "sending" | "offline" | "finishing" | "done" | "failed";
  expires?: number | null;
  problem?: { code: string; message: string; file?: string };
};

type Kept = { id: string; token: string };
/** Known to this browser and still open on the server */
export type Unfinished = Kept & { share: OwnShare };

const KEY = "bulkshare.uploads";
let current: Upload | undefined;
let worker: Worker | undefined;
let token = "";
const listeners = new Set<() => void>();

function change(next: Upload | undefined) {
  current = next;
  for (const tell of listeners) tell();
}

const subscribe = (tell: () => void) => {
  listeners.add(tell);
  return () => listeners.delete(tell);
};
export const useUpload = () => useSyncExternalStore(subscribe, () => current);

function kept(): Kept[] {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "[]");
  } catch {
    return [];
  }
}

function keep(list: Kept[]) {
  try {
    localStorage.setItem(KEY, JSON.stringify(list));
  } catch {
    // Without storage, an upload cannot go on after a reload. Everything else works.
  }
}

const forget = (id: string) => keep(kept().filter((one) => one.id !== id));

const leaving = (event: BeforeUnloadEvent) => event.preventDefault();

function run(start: Start) {
  token = start.token;
  worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  addEventListener("beforeunload", leaving);
  const awake = navigator.wakeLock?.request("screen").catch(() => undefined);
  const end = () => {
    worker?.terminate();
    worker = undefined;
    removeEventListener("beforeunload", leaving);
    awake?.then((lock) => lock?.release());
  };
  worker.onmessage = async ({ data }: MessageEvent<News>) => {
    if (!current) return;
    if (data.kind === "progress") {
      change({ ...current, sent: data.sent, speed: data.speed, phase: current.phase === "finishing" ? "finishing" : data.offline ? "offline" : "sending" });
    } else if (data.kind === "finishing") {
      change({ ...current, phase: "finishing", sent: current.size });
    } else if (data.kind === "done") {
      end();
      forget(start.share);
      const share = await details({ id: start.share, token: start.token }).catch(() => undefined);
      change({ ...current, phase: "done", expires: share?.expires });
    } else {
      end();
      change({ ...current, phase: "failed", problem: data });
    }
  };
  worker.onerror = () => {
    end();
    if (current) change({ ...current, phase: "failed", problem: { code: "unknown", message: "" } });
  };
  worker.postMessage(start);
}

export type Options = {
  title: string;
  message: string;
  sender: string;
  anonymous: boolean;
  as_zip: boolean;
  password: string | null;
  lifetime: number | null;
};

export async function begin(files: Picked[], options: Options) {
  type Reserved = { id: string; url: string; upload_token: string; files: { id: string }[] };
  const share = await api<Reserved>("POST", "/shares", {
    ...options,
    files: files.map(({ path, size, file }) => ({ path, size, modified: file.lastModified })),
  });
  keep([...kept(), { id: share.id, token: share.upload_token }]);
  const size = files.reduce((sum, file) => sum + file.size, 0);
  change({ id: share.id, url: share.url, title: options.title, files: files.length, size, sent: 0, speed: 0, phase: "sending" });
  run({ share: share.id, token: share.upload_token, resume: false, files: files.map(({ file }, i) => ({ id: share.files[i].id, file })) });
}

const details = ({ id, token }: Kept) =>
  send("GET", `/shares/${id}/details`, { headers: { authorization: `Bearer ${token}` } }).then((r) => r.json() as Promise<OwnShare>);

export async function unfinished(): Promise<Unfinished[]> {
  const open: Unfinished[] = [];
  for (const one of kept()) {
    if (one.id === current?.id && current.phase !== "failed") continue;
    try {
      const share = await details(one);
      if (share.status === "uploading" || share.status === "stalled") open.push({ ...one, share });
      else forget(one.id);
    } catch (error) {
      if (error instanceof ApiError && error.status >= 400 && error.status < 500) forget(one.id);
    }
  }
  return open;
}

/** Files of an upload that were not chosen again, by name. */
export function missing({ share }: Unfinished, chosen: Picked[]): { found: Start["files"]; missing: string[] } {
  const key = (path: string, size: number, modified: number | null) => `${path}\n${size}\n${modified}`;
  const byPath = new Map(chosen.map((item) => [key(item.path, item.size, item.file.lastModified), item.file]));
  // Chosen one by one, files have no folder in their name.
  const byName = new Map(chosen.map((item) => [key(item.file.name, item.size, item.file.lastModified), item.file]));
  const found: Start["files"] = [];
  const lost: string[] = [];
  for (const { id, path, size, modified } of share.files) {
    const file = byPath.get(key(path, size, modified)) ?? byName.get(key(path.slice(path.lastIndexOf("/") + 1), size, modified));
    if (file) found.push({ id, file });
    else lost.push(path);
  }
  return { found, missing: lost };
}

export function goOn(one: Unfinished, files: Start["files"]) {
  const { share } = one;
  change({ id: one.id, url: share.url, title: share.title, files: share.files.length, size: share.size, sent: share.received ?? 0, speed: 0, phase: "sending" });
  run({ share: one.id, token: one.token, resume: true, files });
}

export async function discard({ id, token }: Kept) {
  await send("DELETE", `/shares/${id}`, { headers: { authorization: `Bearer ${token}` } });
  forget(id);
}

export async function cancel() {
  if (!current) return;
  const { id } = current;
  worker?.terminate();
  worker = undefined;
  removeEventListener("beforeunload", leaving);
  await discard({ id, token });
  change(undefined);
}

/** Back to an empty page after the end. */
export const clear = () => change(undefined);

/** After signing out, nothing of the last person may stay. */
export function leave() {
  worker?.terminate();
  worker = undefined;
  removeEventListener("beforeunload", leaving);
  change(undefined);
}

export const isRunning = () => !!worker;
