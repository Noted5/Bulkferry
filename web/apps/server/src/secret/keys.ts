// The secrets of the links that were made in this browser. Nobody else knows them, not even the server.
import type { Info } from "./format";

// Still the first name of this project, so nobody loses the secrets that are there already.
const KEY = "bulkshare.secrets";
const MOST = 500;

type Kept = { id: string; secret: string; name: string };

function all(): Kept[] {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "[]");
  } catch {
    return [];
  }
}

function write(list: Kept[]) {
  try {
    localStorage.setItem(KEY, JSON.stringify(list.slice(0, MOST)));
  } catch {
    // Without storage, the whole link is only on the page that made it.
  }
}

export const secretOf = (id: string) => all().find((one) => one.id === id);

export function remember(id: string, secret: string, { title, files }: Info) {
  const name = title || files[0]?.path.split("/")[0] || "";
  write([{ id, secret, name }, ...all().filter((one) => one.id !== id)]);
}

/** A copy of a link has the same files with the same secret. */
export function rememberCopy(from: string, to: string) {
  const old = secretOf(from);
  if (old) write([{ ...old, id: to }, ...all()]);
}

/** The next person at this computer must not find them. */
export const forgetAll = () => localStorage.removeItem(KEY);

/** The link as it works, or nothing if this browser does not know the secret */
export function wholeLink({ id, url, encrypted }: { id: string; url: string; encrypted?: boolean }): string | undefined {
  if (!encrypted) return url;
  const secret = secretOf(id)?.secret;
  return secret && `${url}#${secret}`;
}
