export type Picked = { key: string; path: string; size: number; file: File };

const JUNK = /(^|\/)(\.DS_Store|Thumbs\.db|desktop\.ini)$/i;

function numbered(path: string, taken: Set<string>): string {
  if (!taken.has(path)) return path;
  const [, start, ending] = /^(.*?)(\.[^./]*)?$/s.exec(path) ?? [];
  for (let n = 2; ; n++) {
    const next = `${start} (${n})${ending ?? ""}`;
    if (!taken.has(next)) return next;
  }
}

/** Adds files. The same file twice counts once, and another one with the same name gets a number. */
export function add(before: Picked[], found: { path: string; file: File }[]): Picked[] {
  const taken = new Map(before.map((item) => [item.path, item]));
  const paths = new Set(taken.keys());
  const next = [...before];
  for (const { path, file } of found) {
    if (JUNK.test(path)) continue;
    const same = taken.get(path);
    if (same && same.size === file.size && same.file.lastModified === file.lastModified) continue;
    const free = numbered(path, paths);
    paths.add(free);
    const item = { key: free, path: free, size: file.size, file };
    taken.set(free, item);
    next.push(item);
  }
  return next;
}

export const fromInput = (files: Iterable<File>) => [...files].map((file) => ({ path: file.webkitRelativePath || file.name, file }));

/** Dropped files, and everything inside dropped folders. */
export async function fromDrop(data: DataTransfer): Promise<{ path: string; file: File }[]> {
  // Has to happen at once. After the first pause, the browser empties the list.
  const entries = [...data.items].map((item) => (item.kind === "file" ? item.webkitGetAsEntry() : null));
  if (!entries.some(Boolean)) return fromInput(data.files);
  const found: { path: string; file: File }[] = [];
  const visit = async (entry: FileSystemEntry, prefix: string): Promise<void> => {
    const path = prefix + entry.name;
    if (entry.isFile) {
      const file = await new Promise<File>((resolve, reject) => (entry as FileSystemFileEntry).file(resolve, reject));
      found.push({ path, file });
      return;
    }
    const reader = (entry as FileSystemDirectoryEntry).createReader();
    // Chrome hands out at most 100 entries at a time.
    for (;;) {
      const some = await new Promise<FileSystemEntry[]>((resolve, reject) => reader.readEntries(resolve, reject));
      if (some.length === 0) break;
      for (const inner of some) await visit(inner, `${path}/`);
    }
  };
  for (const entry of entries) if (entry) await visit(entry, "");
  return found;
}
