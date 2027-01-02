/// <reference lib="webworker" />
// Stands between a page with an encrypted link and the browser. The browser asks for a normal file, and this fetches
// the encrypted one and decrypts it on the way. It keeps no secrets: for every file, it asks the page that is open.
import { type Job, respond } from "./stream";

declare const self: ServiceWorkerGlobalScope;

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));
self.addEventListener("message", (event) => {
  // Any message keeps this helper awake. This one is from a page that was loaded past it.
  if (event.data === "claim") event.waitUntil(self.clients.claim());
});

/** The page that knows what this is about */
async function find(slug: string, id: string): Promise<{ job: Job; page: Client } | undefined> {
  const pages = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  const ask = (page: Client) =>
    new Promise<{ job: Job; page: Client }>((resolve, reject) => {
      const { port1, port2 } = new MessageChannel();
      port1.onmessage = ({ data }) => (data ? resolve({ job: data, page }) : reject());
      setTimeout(reject, 5000);
      page.postMessage({ ask: id }, [port2]);
    });
  // A PDF inside the page counts as one too, and a tab that sleeps does not answer. Nobody waits for them.
  const open = pages.filter((page) => new URL(page.url).pathname.split("/")[2] === slug);
  return Promise.any(open.map(ask)).catch(() => undefined);
}

self.addEventListener("fetch", (event) => {
  const [, place, slug, what, id] = new URL(event.request.url).pathname.split("/");
  if (place !== "s" || what !== "open" || !id) return;
  const answer = async () => {
    const found = await find(slug, id);
    if (!found) return new Response("Open the link again to load this file.", { status: 410 });
    let last = 0;
    return new Promise<Response>((resolve) => {
      const over = new Promise<void>((end) => {
        const response = respond(found.job, event.request.headers.get("range"), (sent, how) => {
          const now = Date.now();
          if (how || now - last > 250) found.page.postMessage({ about: id, sent, how });
          if (how || now - last > 250) last = now;
          if (how) end();
        });
        resolve(response);
      });
      // Otherwise the browser may end this helper in the middle of a long download.
      event.waitUntil(over);
    });
  };
  event.respondWith(answer());
});
