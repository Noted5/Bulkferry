// Files from the share menu lie in the storage of the browser until they are uploaded. Each share has a folder of its
// own. Whoever works with one holds a lock with its name, so nobody else clears it away.

const PLACE = "shared";
const LIST = "list.json";
/** Somebody who does not sign in after sharing has changed their mind. */
const WAITS = 60 * 60_000;

export type Entry = { name: string; type: string };
type List = { time: number; files: Entry[] };

export const lockOf = (id: string) => `bulkferry.shared.${id}`;

const place = async (create = false) => (await navigator.storage.getDirectory()).getDirectoryHandle(PLACE, { create });

export const folder = async (id: string) => (await place(true)).getDirectoryHandle(id, { create: true });

export async function finish(id: string, files: Entry[]) {
  const list = await (await folder(id)).getFileHandle(LIST, { create: true });
  const out = await list.createWritable();
  await out.write(JSON.stringify({ time: Date.now(), files } satisfies List));
  await out.close();
}

const listIn = async (one: FileSystemDirectoryHandle) => JSON.parse(await (await (await one.getFileHandle(LIST)).getFile()).text()) as List;

export const remove = async (id: string) => (await place()).removeEntry(id, { recursive: true }).catch(() => {});

async function folders(): Promise<[string, FileSystemDirectoryHandle][]> {
  const all: [string, FileSystemDirectoryHandle][] = [];
  const shelf = await place().catch(() => undefined);
  if (shelf) for await (const [id, one] of shelf.entries()) if (one.kind === "directory") all.push([id, one as FileSystemDirectoryHandle]);
  return all.sort(([a], [b]) => a.localeCompare(b));
}

/** Removes what nobody wants any more. */
export async function tidy() {
  for (const [id, one] of await folders()) {
    await navigator.locks.request(lockOf(id), { ifAvailable: true }, async (lock) => {
      if (!lock) return;
      const list = await listIn(one).catch(() => undefined);
      if (!list || Date.now() - list.time > WAITS) await remove(id);
    });
  }
}

const mine = new Map<string, () => void>();

/** Everything that waits. From now on it belongs to this page, until `release` or the end of the page. */
export async function take(): Promise<File[]> {
  await tidy();
  const files: File[] = [];
  for (const [id, one] of await folders()) {
    if (mine.has(id)) continue;
    const got = await new Promise<boolean>((resolve) => {
      navigator.locks
        .request(lockOf(id), { ifAvailable: true }, (lock) => {
          resolve(!!lock);
          return lock ? new Promise<void>((free) => mine.set(id, free)) : undefined;
        })
        .catch(() => resolve(false));
    });
    if (!got) continue;
    const list = await listIn(one).catch(() => undefined);
    // Taken once. After a reload, they are gone like any other chosen file.
    await one.removeEntry(LIST).catch(() => {});
    for (const [i, { name, type }] of (list?.files ?? []).entries()) {
      const file = await (await one.getFileHandle(String(i))).getFile();
      files.push(new File([file], name, { type, lastModified: file.lastModified }));
    }
  }
  return files;
}

/** The files are uploaded, or somebody signs out. */
export async function release() {
  for (const [id, free] of mine) {
    await remove(id);
    free();
  }
  mine.clear();
}

/** Also what still waits */
export async function empty() {
  await release();
  for (const [id] of await folders()) await navigator.locks.request(lockOf(id), { ifAvailable: true }, async (lock) => void (lock && (await remove(id))));
}
