import { useEffect, useLayoutEffect, useMemo, useState, useSyncExternalStore } from "react";
import type { Share, SharedFile } from "@/api";
import { viewerOf } from "~/share/kinds";
import { canEncrypt, type Info, isSecret } from "./format";
import helperUrl from "./helper?worker&url";
import { loadInfo, reveal } from "./reveal";
import { type Job, type Part, respond, sizeOf } from "./stream";

/** What a browser without a helper can hold in its memory */
const MOST_IN_MEMORY = 1_000_000_000;

export type Saving = { sent: number; total: number; how?: string };

/** The files of a link, however they lie on the server */
export type Door = {
  view: (file: SharedFile) => string;
  picture: (file: SharedFile) => string;
  /** The server hands it out itself. Missing: only `save` can get it. */
  address?: (file: SharedFile) => string;
  save: (file: SharedFile) => void;
  saveAll: () => void;
};

let running = new Map<string, Saving>();
const listeners = new Set<() => void>();
function change(id: string, next: Saving | undefined) {
  running = new Map(running);
  if (next) running.set(id, next);
  else running.delete(id);
  for (const tell of listeners) tell();
}
const active = () => [...running.values()].some((one) => !one.how);

/** Downloads that this page decrypts. They end when it is closed. */
export function useSavings(): Saving[] {
  const all = useSyncExternalStore(
    (tell) => {
      listeners.add(tell);
      return () => listeners.delete(tell);
    },
    () => running,
  );
  const list = useMemo(() => [...all.values()], [all]);
  const busy = list.some((one) => !one.how);
  useEffect(() => {
    if (!busy) return;
    const leaving = (event: BeforeUnloadEvent) => event.preventDefault();
    addEventListener("beforeunload", leaving);
    return () => removeEventListener("beforeunload", leaving);
  }, [busy]);
  return list;
}

/** What the open link knows, for the questions of the helper */
let link: { slug: string; secret: string; share: Share } | undefined;

const part = ({ slug }: { slug: string }, file: SharedFile, quiet: boolean): Part => ({
  url: `/s/${slug}/file/${file.id}${quiet ? "?quiet=true" : ""}`,
  n: file.n ?? 0,
  path: file.path,
  size: file.size,
  modified: file.modified ?? null,
});

/** `view-` and the ID of a file, `save-` and the ID, or `all`. The rest only makes it different every time. */
function jobFor(id: string): Job | undefined {
  if (!link) return;
  const { secret, share } = link;
  const [what, name] = id.split("-");
  const free = share.files.filter((file) => !file.held_back);
  if (what === "all") {
    return { secret, name: `${share.title.replace(/[\\/:*?"<>|]/g, "_").trim() || "Bulkferry"}.zip`, files: free.map((file, i) => part(link!, file, i > 0)) };
  }
  const file = free.find((one) => one.id === name);
  if (!file) return;
  const type = (what === "view" && viewerOf(file.path)?.[1]) || "application/octet-stream";
  return { secret, type, name: what === "view" ? undefined : file.path.slice(file.path.lastIndexOf("/") + 1), files: [part(link, file, what === "view")] };
}

let helper: Promise<ServiceWorker | undefined> | undefined;

/** Starts the helper and waits until it stands between this page and the browser. */
function start(): Promise<ServiceWorker | undefined> {
  helper ??= (async () => {
    const { serviceWorker } = navigator;
    if (!serviceWorker) return;
    serviceWorker.addEventListener("message", ({ data, ports }) => {
      if (data.ask) ports[0].postMessage(jobFor(data.ask));
      const before = running.get(data.about);
      if (before) change(data.about, { ...before, sent: data.sent, how: data.how });
    });
    serviceWorker.startMessages();
    await serviceWorker.register(helperUrl, { scope: "/s/" });
    // Some browsers say yes and never start it.
    const ready = await Promise.race([serviceWorker.ready, new Promise<undefined>((resolve) => setTimeout(resolve, 5000))]);
    if (!ready) return;
    const { active } = ready;
    if (!serviceWorker.controller) {
      const taken = new Promise((resolve) => serviceWorker.addEventListener("controllerchange", resolve, { once: true }));
      active?.postMessage("claim");
      await Promise.race([taken, new Promise((resolve) => setTimeout(resolve, 5000))]);
    }
    return serviceWorker.controller ?? undefined;
  })().catch(() => undefined);
  return helper;
}

async function save(what: string) {
  const id = `${what}-${crypto.randomUUID().slice(0, 8)}`;
  const job = jobFor(id);
  if (!job || !link) return;
  const total = sizeOf(job);
  // Finished ones make room.
  for (const [old, { how }] of running) if (how) change(old, undefined);
  change(id, { sent: 0, total });
  const worker = await start();
  if (worker) {
    const frame = document.createElement("iframe");
    frame.hidden = true;
    frame.src = `/s/${link.slug}/open/${id}`;
    document.body.append(frame);
    // Without a word from the page, browsers end a helper after a while.
    const awake = setInterval(() => {
      if (active()) navigator.serviceWorker.controller?.postMessage("awake");
      else clearInterval(awake);
    }, 10_000);
    return;
  }
  if (total > MOST_IN_MEMORY) return change(id, { sent: 0, total, how: "large" });
  let how: string | undefined;
  const answer = respond(job, null, (sent, end) => {
    how = end;
    change(id, { sent, total, how: end === "done" ? undefined : end });
  });
  const blob = await answer.blob().catch(() => undefined);
  if (!blob) return change(id, { sent: 0, total, how: how ?? "unknown" });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = job.name ?? "";
  anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
  change(id, { sent: total, total, how: "done" });
}

/** The server itself hands out what is not encrypted. */
export const plainDoor = (slug: string, single?: string): Door => ({
  view: (file) => `/s/${slug}/view/${file.id}`,
  picture: (file) => `/s/${slug}/${file.thumb ? "thumb" : "view"}/${file.id}`,
  address: (file) => `/s/${slug}/file/${file.id}`,
  save: (file) => location.assign(`/s/${slug}/file/${file.id}`),
  saveAll: () => location.assign(single ? `/s/${slug}/file/${single}` : `/s/${slug}/zip`),
});

/** The same for files in a shared room */
export const roomDoor = (slug: string): Door => ({
  view: (file) => `/room/${slug}/view/${file.id}`,
  picture: (file) => `/room/${slug}/${file.thumb ? "thumb" : "view"}/${file.id}`,
  address: (file) => `/room/${slug}/file/${file.id}`,
  save: (file) => location.assign(`/room/${slug}/file/${file.id}`),
  saveAll: () => location.assign(`/room/${slug}/zip`),
});

export type Opened = { kind: "wait" } | { kind: "open"; share: Share; door: Door } | { kind: "missing" | "wrong" | "insecure" | "offline" };

/** Makes an encrypted link readable. Every other link is returned as it is. */
export function useOpened(slug: string, share: Share | undefined): Opened {
  const [info, setInfo] = useState<{ secret: string; info?: Info; helped?: boolean; failed?: "wrong" | "offline" }>();
  const [secret, setSecret] = useState(() => location.hash.slice(1));
  const encrypted = !!share?.encrypted;
  useEffect(() => {
    const read = () => setSecret(location.hash.slice(1));
    addEventListener("hashchange", read);
    return () => removeEventListener("hashchange", read);
  }, []);
  const possible = encrypted && canEncrypt() && isSecret(secret);
  useEffect(() => {
    if (!possible) return;
    let old = false;
    loadInfo(slug, secret).then(
      (info) => {
        if (old) return;
        setInfo({ secret, info });
        // Previews come with the helper. The names do not have to wait for it.
        start().then((worker) => old || !worker || setInfo({ secret, info, helped: true }));
      },
      (error) => old || setInfo({ secret, failed: error?.name === "OperationError" || error?.name === "SyntaxError" ? "wrong" : "offline" }),
    );
    return () => {
      old = true;
    };
  }, [possible, slug, secret]);
  const opened = useMemo((): Opened => {
    if (!share) return { kind: "wait" };
    if (!share.encrypted) {
      const single = share.files.length === 1 && !share.as_zip ? share.files[0].id : undefined;
      return { kind: "open", share, door: plainDoor(slug, single) };
    }
    if (!canEncrypt()) return { kind: "insecure" };
    if (!isSecret(secret)) return { kind: "missing" };
    if (info?.secret !== secret) return { kind: "wait" };
    if (!info.info) return { kind: info.failed ?? "wrong" };
    const open = reveal(share, info.info, !!info.helped && !share.as_zip);
    const single = open.files.length === 1 && !open.as_zip;
    const view = (file: SharedFile) => `/s/${slug}/open/view-${file.id}`;
    const door: Door = { view, picture: view, save: (file) => save(`save-${file.id}`), saveAll: () => save(single ? `save-${open.files[0].id}` : "all") };
    return { kind: "open", share: open, door };
  }, [share, slug, secret, info]);
  // Before the browser asks for the first picture
  useLayoutEffect(() => {
    if (opened.kind === "open" && opened.share.encrypted) link = { slug, secret, share: opened.share };
  }, [opened, slug, secret]);
  return opened;
}

/** Of everything together, as the page shows it before the download */
export function downloadSize(share: Share): number {
  const free = share.files.filter((file) => !file.held_back);
  if (share.files.length === 1 && !share.as_zip) return share.size;
  if (!share.encrypted) return share.zip_size ?? share.size;
  return sizeOf({ secret: "", files: free.map((file) => part({ slug: "" }, file, true)) });
}
