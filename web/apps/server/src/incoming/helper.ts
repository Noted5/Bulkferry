/// <reference lib="webworker" />
// Stands behind the share menu of a phone. Android hands over the files as a form for `/shared`. They never go to the
// server from here: they are laid aside in the browser, and the upload page opens at once and shows how far it is.
import { receive } from "./receive";
import { type Entry, finish, folder, lockOf, remove, tidy } from "./shelf";

declare const self: ServiceWorkerGlobalScope;

/** What the page hears when it asks */
export type Arriving = { phase: "none" } | { phase: "taking"; files: number; size: number } | { phase: "failed"; why: "room" | "broken" };

let now: Arriving = { phase: "none" };

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("message", (event) => {
  event.ports[0]?.postMessage(now);
  // Said once
  if (now.phase === "failed") now = { phase: "none" };
});

async function take(request: Request) {
  const id = `${Date.now()}-${crypto.randomUUID().slice(0, 8)}`;
  const files: Entry[] = [];
  let size = 0;
  now = { phase: "taking", files: 0, size };
  await navigator.locks.request(lockOf(id), async () => {
    try {
      await tidy();
      const shelf = await folder(id);
      await receive(request.body!, request.headers.get("content-type") ?? "", async (name, type) => {
        const file = await shelf.getFileHandle(String(files.length), { create: true });
        const out = await file.createWritable();
        // Some apps hand over a whole path.
        files.push({ name: name.slice(name.lastIndexOf("/") + 1) || "file", type });
        return {
          write: async (bytes) => {
            await out.write(bytes);
            size += bytes.length;
            now = { phase: "taking", files: files.length, size };
          },
          close: () => out.close(),
        };
      });
      if (files.length) await finish(id, files);
      else await remove(id);
      now = { phase: "none" };
    } catch (error) {
      await remove(id).catch(() => {});
      now = { phase: "failed", why: error instanceof DOMException && error.name === "QuotaExceededError" ? "room" : "broken" };
    }
  });
}

self.addEventListener("fetch", (event) => {
  if (event.request.method !== "POST" || new URL(event.request.url).pathname !== "/shared") return;
  event.waitUntil(take(event.request));
  event.respondWith(Response.redirect("/?shared", 303));
});
