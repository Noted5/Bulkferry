import { useCallback, useEffect, useState } from "react";
import { ApiError, type Closed, get, type Share } from "@/api";

/** What somebody has to do or be before they see more */
type Door = "locked" | "users_only" | "not_for_you";

export type View = { kind: "loading" } | { kind: Door } | { kind: "closed"; closed: Closed } | { kind: "over"; code: string } | { kind: "offline" } | { kind: "share"; share: Share };

type Answer = Share | { status: Door } | ({ status: "closed" } & Closed);

const seen = (answer: Answer): View => {
  if (answer.status === "closed") return { kind: "closed", closed: answer };
  return "files" in answer ? { kind: "share", share: answer } : { kind: answer.status };
};

const over = (error: unknown): View =>
  error instanceof ApiError && error.status !== 0 && error.status < 500 ? { kind: "over", code: error.code } : { kind: "offline" };

/** What is behind a link, and every change of it until all files are there and were checked. */
export function useShare(slug: string) {
  const [view, setView] = useState<View>({ kind: "loading" });
  const [round, setRound] = useState(0);
  const kind = view.kind === "share" ? view.share.status : view.kind;
  const live = kind === "uploading" || kind === "stalled" || (view.kind === "share" && !!view.share.scanning);

  useEffect(() => {
    const stop = new AbortController();
    get<Answer>(`/shares/${slug}`, stop.signal).then(
      (answer) => setView(seen(answer)),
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
    // It ended, or the owner has just closed it for this visitor. The answer to a new question says which.
    events.addEventListener("over", () => {
      events.close();
      setRound((n) => n + 1);
    });
    // Some proxies swallow live events. Then this asks every few seconds instead.
    const ask = setInterval(() => {
      if (Date.now() - last < 9000) return;
      get<Answer>(`/shares/${slug}`).then(
        (answer) => ("files" in answer ? show(answer) : setView(seen(answer))),
        (error) => error.status >= 400 && error.status < 500 && setView(over(error)),
      );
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

  const reload = useCallback(() => setRound((n) => n + 1), []);
  return { view, reload };
}
