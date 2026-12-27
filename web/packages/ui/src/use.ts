import { useCallback, useEffect, useRef, useState } from "react";
import { get } from "@/api";

const kept = new Map<string, unknown>();
/** When somebody else signs in, nothing of the one before may show. */
export const forgetAll = () => kept.clear();

/**
 * Loads something and keeps the old value while it loads again. With `keep`, a page that somebody comes back to
 * shows at once what it showed before, and then what is new.
 */
export function useLoad<T>(path: string | null, keep = false) {
  const [state, setState] = useState<{ path: string | null; data?: T; error?: unknown }>(() => ({ path, data: keep && path !== null ? (kept.get(path) as T | undefined) : undefined }));
  const [round, setRound] = useState(0);
  useEffect(() => {
    if (path === null) return;
    const stop = new AbortController();
    get<T>(path, stop.signal).then(
      (data) => {
        if (keep) kept.set(path, data);
        setState({ path, data });
      },
      (error) => stop.signal.aborted || setState((before) => ({ ...before, path, error })),
    );
    return () => stop.abort();
  }, [path, round, keep]);
  const reload = useCallback(() => setRound((n) => n + 1), []);
  const set = useCallback((data: T) => setState((before) => ({ ...before, data, error: undefined })), []);
  return { data: state.data, error: state.error, loading: state.path !== path || (!state.data && !state.error), reload, set };
}

/** Asks again and again while something moves and somebody looks at the page. */
export function useAgain(reload: () => void, active: boolean, every = 2000) {
  useEffect(() => {
    if (!active) return;
    const timer = setInterval(() => document.visibilityState === "visible" && reload(), every);
    return () => clearInterval(timer);
  }, [reload, active, every]);
}

/** For buttons: whether it runs, and what went wrong. */
export function useAction<A extends unknown[]>(work: (...values: A) => Promise<unknown>) {
  const [state, setState] = useState<{ busy: boolean; error?: unknown; done: boolean }>({ busy: false, done: false });
  const latest = useRef(work);
  useEffect(() => {
    latest.current = work;
  });
  const run = useCallback(async (...values: A) => {
    setState({ busy: true, done: false });
    try {
      await latest.current(...values);
      setState({ busy: false, done: true });
    } catch (error) {
      setState({ busy: false, done: false, error });
    }
  }, []);
  const clear = useCallback(() => setState({ busy: false, done: false }), []);
  return { ...state, run, clear };
}

export function useDelayed<T>(value: T, ms: number): T {
  const [late, setLate] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setLate(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return late;
}

export function useMedia(query: string): boolean {
  const [matches, setMatches] = useState(() => matchMedia(query).matches);
  useEffect(() => {
    const media = matchMedia(query);
    const update = () => setMatches(media.matches);
    update();
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, [query]);
  return matches;
}
