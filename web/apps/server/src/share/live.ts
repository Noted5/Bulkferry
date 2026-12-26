import { useEffect, useState } from "react";
import { ApiError, get, type Share } from "@/api";

export type View = { kind: "loading" } | { kind: "locked" } | { kind: "over"; code: string } | { kind: "offline" } | { kind: "share"; share: Share };

const over = (error: unknown): View =>
  error instanceof ApiError && error.status !== 0 && error.status < 500 ? { kind: "over", code: error.code } : { kind: "offline" };

/** What is behind a link, and every change of it while somebody still uploads. */
export function useShare(slug: string) {
  const [view, setView] = useState<View>({ kind: "loading" });
  const [round, setRound] = useState(0);
  const kind = view.kind === "share" ? view.share.status : view.kind;
  const live = kind === "uploading" || kind === "stalled";

  useEffect(() => {
    const stop = new AbortController();
    get<Share | { status: "locked" }>(`/shares/${slug}`, stop.signal).then(
      (answer) => setView(answer.status === "locked" ? { kind: "locked" } : { kind: "share", share: answer }),
      (error) => stop.signal.aborted || setView(over(error)),
    );
    return () => stop.abort();
  }, [slug, round]);

  useEffect(() => {
    if (!live) return;
    let last = Date.now();
    const show = (share: Share) => {
      last = Date.now();
      // With many files, most events leave out the list.
      setView((before) => ({ kind: "share", share: { ...share, files: share.files ?? (before.kind === "share" ? before.share.files : []) } }));
    };
    const events = new EventSource(`/api/v1/shares/${slug}/events`);
    events.addEventListener("share", (event) => show(JSON.parse(event.data)));
    events.addEventListener("over", (event) => {
      events.close();
      setView({ kind: "over", code: JSON.parse(event.data).code });
    });
    // Some proxies swallow live events. Then this asks every few seconds instead.
    const ask = setInterval(() => {
      if (Date.now() - last < 9000) return;
      get<Share>(`/shares/${slug}`).then(show, (error) => error.status >= 400 && error.status < 500 && setView(over(error)));
    }, 4000);
    return () => {
      events.close();
      clearInterval(ask);
    };
  }, [slug, live]);

  // Without a connection, look again by itself.
  useEffect(() => {
    if (view.kind !== "offline") return;
    const timer = setTimeout(() => setRound((n) => n + 1), 5000);
    return () => clearTimeout(timer);
  }, [view]);

  return { view, reload: () => setRound((n) => n + 1) };
}
