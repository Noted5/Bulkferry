import { lazy, type ReactNode, Suspense, useMemo, useState } from "react";
import type { SharedFile } from "@/api";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { t } from "@/lang";
import { FileList } from "@/parts/file-list";
import type { Door } from "~/secret/open";
import styles from "./page.module.css";

/** Loaded with the first look at a file, because most visitors only download. */
const Viewer = lazy(() => import("./viewer"));

/** The small picture of a camera file comes from its sender. Without one, it would take too long to make them all here. */
const isPicture = (file: SharedFile) =>
  !file.held_back && ((file.view === "image" && file.size < 3_000_000) || (!!file.thumb && ["image", "heic", "raw", "psd"].includes(file.view ?? "")));

type Props<T> = {
  files: T[];
  door: Door;
  /** Visitors see only the names, because they get one zip. */
  closed?: boolean;
  /** The list says more than the pictures, so there is always a way to it. */
  both?: boolean;
  note?: (file: T) => ReactNode;
  end?: (file: T, name: string) => ReactNode;
};

/** A list, or pictures, and a closer look at both */
export function Files<T extends SharedFile>({ files, door, closed, both, note, end }: Props<T>) {
  const items = useMemo(() => files.map((file) => ({ ...file, key: file.id })), [files]);
  const pictures = closed ? [] : files.filter(isPicture);
  const [wanted, setWanted] = useState<"list" | "gallery">();
  // Files of others can come and go meanwhile. The one that somebody looks at stays where it is.
  const [open, setOpen] = useState<{ start: string; files: T[] }>();
  const only = pictures.length > 0 && pictures.length === files.length;
  const gallery = pictures.length > 0 && (wanted ? wanted === "gallery" : only);
  const shown = gallery ? pictures : closed ? [] : files.filter((file) => file.view && !file.held_back);
  return (
    <>
      {pictures.length > 0 && (!only || both) && (
        <SegmentedControl
          fullWidth
          label={t("share.look")}
          value={gallery ? "gallery" : "list"}
          onValueChange={(value) => setWanted(value === "gallery" ? "gallery" : "list")}
          options={[
            { value: "list", label: t("share.list") },
            { value: "gallery", label: t("share.gallery") },
          ]}
        />
      )}
      {gallery ? (
        <ul className={styles.gallery} data-one={pictures.length === 1 || undefined} aria-label={t("share.gallery")}>
          {pictures.map((file) => (
            <li key={file.id}>
              <button type="button" className={styles.picture} aria-label={t("share.preview", { name: file.path })} onClick={() => setOpen({ start: file.id, files: shown })}>
                <img src={door.picture(file)} alt="" loading="lazy" decoding="async" />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <FileList below={both} items={items} note={note} look={(file) => (file.view && !file.held_back && !closed ? () => setOpen({ start: file.id, files: shown }) : undefined)} end={end} />
      )}
      {open && (
        <Suspense>
          <Viewer door={door} files={open.files} start={open.start} onClose={() => setOpen(undefined)} />
        </Suspense>
      )}
    </>
  );
}
