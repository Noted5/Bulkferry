import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import type { Arriving } from "./helper";
import helperUrl from "./helper?worker&url";
import { take } from "./shelf";

/** Only browsers on Android have a share menu that knows websites, and only with HTTPS. */
const possible = isSecureContext && /Android/.test(navigator.userAgent) && "serviceWorker" in navigator && "locks" in navigator && "getDirectory" in (navigator.storage ?? {});

type Question = Event & { prompt: () => Promise<unknown>; userChoice: Promise<{ outcome: "accepted" | "dismissed" }> };
let question: Question | undefined;
const listeners = new Set<() => void>();
function change(next: Question | undefined) {
  question = next;
  for (const tell of listeners) tell();
}

/** Has to run before the browser asks whether this page wants to be installed. */
export function start() {
  if (!possible) return;
  // The address of the helper changes with every version, and the browser then takes the new one.
  navigator.serviceWorker.register(helperUrl, { scope: "/shared" }).catch(() => {});
  addEventListener("beforeinstallprompt", (event) => {
    event.preventDefault();
    change(event as Question);
  });
  addEventListener("appinstalled", () => change(undefined));
}

/** Asks the person whether they want to install the website. Missing where it is not possible, or done already. */
export function useInstall(): (() => Promise<void>) | undefined {
  const now = useSyncExternalStore(
    (tell) => {
      listeners.add(tell);
      return () => listeners.delete(tell);
    },
    () => question,
  );
  return (
    now &&
    (async () => {
      await now.prompt();
      // Each question can be asked only once.
      await now.userChoice;
      change(undefined);
    })
  );
}

async function ask(): Promise<Arriving> {
  const helper = (await navigator.serviceWorker.getRegistration("/shared"))?.active;
  if (!helper) return { phase: "none" };
  return new Promise((resolve) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = ({ data }) => resolve(data);
    setTimeout(resolve, 5000, { phase: "none" });
    helper.postMessage("how far", [port2]);
  });
}

export type Incoming = Exclude<Arriving, { phase: "none" }> | { phase: "failed"; why: "lost" } | undefined;

/** Brings files from the share menu onto the page, also those from before signing in. */
export function useIncoming(onFiles: (files: File[]) => void): [Incoming, () => void] {
  const [state, setState] = useState<Incoming>();
  const latest = useRef(onFiles);
  useEffect(() => {
    latest.current = onFiles;
  });
  useEffect(() => {
    if (!possible) return;
    let over = false;
    (async () => {
      const wanted = new URLSearchParams(location.search).get("shared");
      // Otherwise a reload would tell the same again.
      if (wanted !== null) history.replaceState(history.state, "", location.pathname);
      let news = await ask();
      while (news.phase === "taking" && !over) {
        setState(news);
        await new Promise((resolve) => setTimeout(resolve, 250));
        news = await ask();
      }
      if (over) return;
      const files = await take();
      if (files.length) latest.current(files);
      setState(news.phase === "failed" ? news : wanted !== null && !files.length ? { phase: "failed", why: "lost" } : undefined);
    })().catch(() => over || setState({ phase: "failed", why: "broken" }));
    return () => {
      over = true;
    };
  }, []);
  return [state, () => setState(undefined)];
}
