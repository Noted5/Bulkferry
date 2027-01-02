import { useSyncExternalStore } from "react";
import { ApiError, api, type OwnShare, send } from "@/api";
import type { Access } from "~/access";
import { empty } from "~/incoming/shelf";
import { type Info, newSecret, sealedSize, sealInfo } from "~/secret/format";
import { forgetAll, remember } from "~/secret/keys";
import { loadInfo, reveal } from "~/secret/reveal";
import type { Picked } from "./files";
import type { News, Start } from "./worker";

/** Lives outside the pages, so an upload goes on while somebody looks at their links. */
export type Upload = {
  id: string;
  /** Empty when somebody else gets the files */
  url: string;
  /** What is being sent: a new link, more files for one, files for somebody who asked, or for everybody in a room */
  kind: "link" | "add" | "request" | "room" | "computer";
  /** The name of the computer */
  to?: string;
  /** The key is only in the link. */
  encrypted?: boolean;
  title: string;
  files: number;
  size: number;
  sent: number;
  speed: number;
  /** `asking` and `delivering` only with a computer: before the upload, and after it */
  phase: "asking" | "sending" | "offline" | "finishing" | "delivering" | "done" | "failed";
  expires?: number | null;
  problem?: { code: string; message: string; file?: string };
};

type Kept = { id: string; token: string; secret?: string };
/** Known to this browser and still open on the server */
export type Unfinished = Kept & { share: OwnShare };

const KEY = "bulkferry.uploads";
let current: Upload | undefined;
let worker: Worker | undefined;
/** Ends the worker, and lets the screen sleep again */
let stop = () => {};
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
  stop();
  worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  addEventListener("beforeunload", leaving);
  const awake = navigator.wakeLock?.request("screen").catch(() => undefined);
  stop = () => {
    worker?.terminate();
    worker = undefined;
    removeEventListener("beforeunload", leaving);
    awake?.then((lock) => lock?.release());
    stop = () => {};
  };
  worker.onmessage = async ({ data }: MessageEvent<News>) => {
    if (!current) return;
    if (data.kind === "progress") {
      change({ ...current, sent: data.sent, speed: data.speed, phase: current.phase === "finishing" ? "finishing" : data.offline ? "offline" : "sending" });
    } else if (data.kind === "finishing") {
      change({ ...current, phase: "finishing", sent: current.size });
    } else if (data.kind === "done") {
      stop();
      forget(start.share);
      if (current.kind === "computer") {
        change({ ...current, phase: "delivering" });
        await until({ id: start.share, token: "" }, "taken");
        return;
      }
      const share = await details({ id: start.share, token: start.token }).catch(() => undefined);
      change({ ...current, phase: "done", expires: share?.expires });
    } else {
      stop();
      change({ ...current, phase: "failed", problem: data });
    }
  };
  worker.onerror = () => {
    stop();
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
  card: boolean;
  password: string | null;
  lifetime: number | null;
} & Access;

const total = (files: { size: number }[]) => files.reduce((sum, file) => sum + file.size, 0);

async function start(kind: Upload["kind"], path: string, title: string, files: Picked[], options: object) {
  type Reserved = { id: string; url?: string; upload_token: string; files: { id: string; known?: boolean }[] };
  const list = files.map(({ path, size, file }) => ({ path, size, modified: file.lastModified }));
  const share = await api<Reserved>("POST", path, { ...options, files: list });
  keep([...kept().filter((one) => one.id !== share.id), { id: share.id, token: share.upload_token }]);
  change({ id: share.id, url: share.url ?? "", kind, title, files: files.length, size: total(files), sent: 0, speed: 0, phase: "sending" });
  run({ share: share.id, token: share.upload_token, resume: false, files: files.map(({ file }, i) => ({ id: share.files[i].id, known: share.files[i].known, file })) });
}

export const begin = (files: Picked[], options: Options, encrypt: boolean) =>
  encrypt ? beginSecret(files, options) : start("link", "/shares", options.title, files, options);

/** The server gets numbers instead of names, and everything else as one block that it cannot read. */
async function beginSecret(files: Picked[], { title, message, ...options }: Options) {
  const secret = newSecret();
  const info: Info = { title, message, files: files.map(({ path, size, file }) => ({ path, size, modified: file.lastModified })) };
  const list = files.map(({ size }, i) => ({ path: String(i + 1), size: sealedSize(size) }));
  type Reserved = { id: string; url: string; upload_token: string; files: { id: string }[] };
  const share = await api<Reserved>("POST", "/shares", { ...options, files: list, sealed: await sealInfo(secret, info) });
  keep([...kept(), { id: share.id, token: share.upload_token, secret }]);
  remember(share.id, secret, info);
  change({ id: share.id, url: `${share.url}#${secret}`, kind: "link", encrypted: true, title, files: files.length, size: total(list), sent: 0, speed: 0, phase: "sending" });
  run({ share: share.id, token: share.upload_token, secret, resume: false, files: files.map(({ file }, i) => ({ id: share.files[i].id, n: i + 1, file })) });
}

/** They appear in the link once all of them are there. */
export const addTo = (share: OwnShare, files: Picked[]) => start("add", `/shares/${share.id}/files`, share.title, files, {});

export const sendTo = (slug: string, title: string, files: Picked[], options: { message: string; sender: string }) =>
  start("request", `/requests/${slug}/shares`, title, files, options);

/** Everybody in the room sees them, once all of them are there. */
export const addToRoom = (slug: string, title: string, files: Picked[], sender: string) => start("room", `/rooms/${slug}/shares`, title, files, { sender });

const details = ({ id, token }: Kept) =>
  send("GET", `/shares/${id}/details`, { headers: token ? { authorization: `Bearer ${token}` } : {} }).then((r) => r.json() as Promise<OwnShare>);

/** Watches what happens at the computer, until it is there or impossible. */
async function until(one: Kept, wanted: "accepted" | "taken"): Promise<OwnShare | undefined> {
  while (current?.id === one.id) {
    const share = await details(one).catch((error) => {
      if (error instanceof ApiError && error.status >= 400 && error.status < 500) throw error;
    });
    if (current?.id !== one.id) return;
    if (share?.offer === wanted) {
      if (wanted === "taken") change({ ...current, phase: "done" });
      return share;
    }
    if (share && share.offer !== "waiting" && share.offer !== "accepted") {
      change({ ...current, phase: "failed", problem: { code: `offer_${share.offer}`, message: "" } });
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 1000));
  }
}

/** Asks somebody at a computer first. They can also take only some of the files. */
export async function sendToComputer(files: Picked[], device: { id: string; name: string }) {
  type Reserved = { id: string; upload_token: string; files: { id: string }[] };
  const list = files.map(({ path, size, file }) => ({ path, size, modified: file.lastModified }));
  const share = await api<Reserved>("POST", "/shares", { files: list, device: device.id });
  const one = { id: share.id, token: share.upload_token };
  token = share.upload_token;
  change({ id: share.id, url: "", kind: "computer", to: device.name, title: "", files: files.length, size: total(files), sent: 0, speed: 0, phase: "asking" });
  const byId = new Map(files.map(({ file }, i) => [share.files[i].id, file]));
  until(one, "accepted")
    .then((accepted) => {
      if (!accepted || !current) return;
      keep([...kept().filter((other) => other.id !== one.id), one]);
      change({ ...current, files: accepted.files.length, size: total(accepted.files), phase: "sending" });
      run({ share: one.id, token: one.token, resume: false, files: accepted.files.map(({ id }) => ({ id, file: byId.get(id)! })) });
    })
    .catch((error) => {
      const { code, message } = error instanceof ApiError ? error : { code: "unknown", message: "" };
      if (current) change({ ...current, phase: "failed", problem: { code, message } });
    });
}

/** What still has to arrive, with what is there already */
export const openFiles = (share: OwnShare) =>
  share.status === "uploading" || share.status === "stalled" ? share.files : (share.adding ?? []);

/** Whether this browser has sent it, and can go on with it */
export const isFromHere = (id: string) => kept().some((one) => one.id === id);

export async function unfinished(): Promise<Unfinished[]> {
  const open: Unfinished[] = [];
  for (const one of kept()) {
    if (one.id === current?.id && current.phase !== "failed") continue;
    try {
      let share = await details(one);
      if (share.encrypted) {
        if (!one.secret) throw new ApiError(410, "", "");
        const headers = { authorization: `Bearer ${one.token}` };
        share = reveal(share, await loadInfo(one.id, one.secret, headers), false);
      }
      if (openFiles(share).length) open.push({ ...one, share });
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
  for (const { id, n, path, size, modified } of openFiles(share)) {
    const file = byPath.get(key(path, size, modified)) ?? byName.get(key(path.slice(path.lastIndexOf("/") + 1), size, modified));
    if (file) found.push({ id, n, file });
    else lost.push(path);
  }
  return { found, missing: lost };
}

export function goOn(one: Unfinished, files: Start["files"]) {
  const { share } = one;
  const open = openFiles(share);
  const kind = share.offer ? "computer" : share.in_room ? "room" : share.status === "ready" ? "add" : share.url ? "link" : "request";
  const { secret } = one;
  const sent = open.reduce((sum, file) => sum + (file.received ?? 0), 0);
  const size = secret ? open.reduce((sum, file) => sum + sealedSize(file.size), 0) : total(open);
  const url = secret ? `${share.url}#${secret}` : (share.url ?? "");
  change({ id: one.id, url, kind, encrypted: !!secret, title: share.title, files: open.length, size, sent, speed: 0, phase: "sending" });
  run({ share: one.id, token: one.token, secret, resume: true, files });
}

export async function discard(one: Kept) {
  const headers = { authorization: `Bearer ${one.token}` };
  const share = await details(one);
  if (share.status === "ready") {
    // Only the additions go, the link stays as it is.
    for (const file of share.adding ?? []) await api("DELETE", `/shares/${one.id}/files/${file.id}`);
  } else {
    await send("DELETE", `/shares/${one.id}`, { headers });
  }
  forget(one.id);
}

export async function cancel() {
  if (!current) return;
  const { id } = current;
  stop();
  await discard({ id, token });
  change(undefined);
}

/** Back to an empty page after the end. */
export const clear = () => change(undefined);

/** After signing out, nothing of the last person may stay. */
export function leave() {
  stop();
  change(undefined);
  forgetAll();
  empty().catch(() => {});
}

export const isRunning = () => !!worker;
