import {
  ArrowRight01Icon,
  File01Icon,
  FileImageIcon,
  FileTextIcon,
  FileVideoIcon,
  FileZipIcon,
  Folder01Icon,
} from "@hugeicons/core-free-icons";
import { type CSSProperties, type ReactNode, useMemo, useState } from "react";
import { Icon } from "@/components/arc/lib/icons";
import { bytes, t } from "@/lang";
import styles from "./file-list.module.css";

export type Item = { key: string; path: string; size: number };

type Folder<T> = { name: string; path: string; size: number; folders: Map<string, Folder<T>>; files: T[] };
type Row<T> = { depth: number; name: string } & ({ folder: Folder<T>; open: boolean } | { item: T });

const KINDS = [
  [/\.(jpe?g|png|gif|webp|avif|hei[cf]|svg|bmp|tiff?|raw|dng|cr[23]|nef|arw|raf|orf|rw[2l]|pef|srw|ps[db]|ai)$/i, FileImageIcon],
  [/\.(mp4|mov|mkv|webm|avi|m4v)$/i, FileVideoIcon],
  [/\.(zip|rar|7z|t?gz|tar|xz|bz2)$/i, FileZipIcon],
  [/\.(txt|md|pdf|docx?|odt|rtf|csv|xlsx?|pptx?)$/i, FileTextIcon],
] as const;

const icon = (name: string) => KINDS.find(([ending]) => ending.test(name))?.[1] ?? File01Icon;

function tree<T extends Item>(items: T[]): Folder<T> {
  const root: Folder<T> = { name: "", path: "", size: 0, folders: new Map(), files: [] };
  for (const item of items) {
    let at = root;
    for (const name of item.path.split("/").slice(0, -1)) {
      let next = at.folders.get(name);
      if (!next) {
        next = { name, path: `${at.path}${name}/`, size: 0, folders: new Map(), files: [] };
        at.folders.set(name, next);
      }
      next.size += item.size;
      at = next;
    }
    at.files.push(item);
  }
  return root;
}

function rows<T extends Item>(folder: Folder<T>, open: ReadonlySet<string>, depth = 0, out: Row<T>[] = []): Row<T>[] {
  for (const inner of folder.folders.values()) {
    const isOpen = open.has(inner.path);
    out.push({ depth, name: inner.name, folder: inner, open: isOpen });
    if (isOpen) rows(inner, open, depth + 1, out);
  }
  for (const item of folder.files) out.push({ depth, name: item.path.slice(item.path.lastIndexOf("/") + 1), item });
  return out;
}

const HEIGHT = 48;
const VISIBLE = 6.5;

type Props<T> = {
  items: T[];
  note?: (item: T) => ReactNode;
  end?: (item: T, name: string) => ReactNode;
  /** Makes the name a button, for files that can be looked at */
  look?: (item: T) => (() => void) | undefined;
  /** On a phone, the note goes below the name, because both are long. */
  below?: boolean;
};

/** Files with their folders. Only the rows in sight exist, so ten thousand files are no problem. */
export function FileList<T extends Item>({ items, note, end, look, below }: Props<T>) {
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [top, setTop] = useState(0);
  const root = useMemo(() => tree(items), [items]);
  const all = useMemo(() => rows(root, open), [root, open]);
  const first = Math.max(0, Math.floor(top / HEIGHT) - 4);
  const shown = all.slice(first, first + Math.ceil(VISIBLE) + 9);
  const toggle = (path: string) =>
    setOpen((before) => {
      const next = new Set(before);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  return (
    <div
      className={styles.box}
      style={{ maxHeight: HEIGHT * VISIBLE }}
      onScroll={(event) => setTop(event.currentTarget.scrollTop)}
    >
      <ul className={styles.list} style={{ height: all.length * HEIGHT }} aria-label={t("share.files")}>
        {shown.map((row, i) => {
          const place = { top: (first + i) * HEIGHT, "--depth": row.depth } as CSSProperties;
          if ("folder" in row) {
            const { folder, name } = row;
            return (
              <li key={folder.path} className={styles.row} style={place} aria-setsize={all.length} aria-posinset={first + i + 1}>
                <button
                  type="button"
                  className={styles.folder}
                  aria-expanded={row.open}
                  aria-label={t(row.open ? "share.closeFolder" : "share.openFolder", { name })}
                  onClick={() => toggle(folder.path)}
                >
                  <span className={styles.arrow} data-open={row.open || undefined}>
                    <Icon icon={ArrowRight01Icon} />
                  </span>
                  <Icon icon={Folder01Icon} size={18} />
                  <span className={styles.name} title={name}>
                    {name}
                  </span>
                  <span className={styles.size}>{bytes(folder.size)}</span>
                </button>
              </li>
            );
          }
          const { item, name } = row;
          return (
            <li key={item.key} className={styles.row} data-below={below || undefined} style={place} aria-setsize={all.length} aria-posinset={first + i + 1}>
              <span className={styles.icon}>
                <Icon icon={icon(name)} size={18} />
              </span>
              {look?.(item) ? (
                <button type="button" className={`${styles.name} ${styles.look}`} title={name} aria-label={t("share.preview", { name })} onClick={look(item)}>
                  {name}
                </button>
              ) : (
                <span className={styles.name} title={name}>
                  {name}
                </span>
              )}
              <span className={styles.size}>{note?.(item) ?? bytes(item.size)}</span>
              {end?.(item, name)}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
