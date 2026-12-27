// The few shapes that every screen is made of

import {
  Alert01Icon, AppWindowIcon, ArrowLeft01Icon, ArrowRight01Icon, Copy01Icon, File01Icon, FileImageIcon, FileTextIcon, FileVideoIcon, FileZipIcon,
  Folder01Icon, MusicNote01Icon,
} from "@hugeicons/core-free-icons";
import type { IconSvgElement } from "@hugeicons/react";
import { AnimatePresence, motion } from "motion/react";
import { type CSSProperties, type ReactNode, useEffect, useId, useRef, useState } from "react";
import { Button, type ButtonProps } from "@/components/arc/button/button";
import { Checkbox } from "@/components/arc/checkbox/checkbox";
import { Icon } from "@/components/arc/lib/icons";
import { motionTokensV2 as motionTokens } from "@/components/arc/lib/motion-tokens";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Switch } from "@/components/arc/switch/switch";
import { type File, type Kind, type Person, system } from "./agent";
import styles from "./app.module.css";
import { back, backFrom, copy, keyOf, useModel, want } from "./model";
import { count, short, size } from "./words";

export { Icon, styles };

export const KIND_ICONS: Record<Kind, IconSvgElement> = {
  folder: Folder01Icon,
  picture: FileImageIcon,
  video: FileVideoIcon,
  audio: MusicNote01Icon,
  document: FileTextIcon,
  archive: FileZipIcon,
  program: AppWindowIcon,
  other: File01Icon,
};
const ENDINGS: [RegExp, Kind][] = [
  [/\.(jpe?g|png|gif|webp|hei[cf]|avif|jxl|bmp|tiff?|svg|psd|ai|raw|cr[23]|nef|arw|dng)$/i, "picture"],
  [/\.(mp4|mov|mkv|avi|webm|m4v|wmv|mpe?g)$/i, "video"],
  [/\.(mp3|wav|flac|m4a|aac|ogg|opus|wma|aiff)$/i, "audio"],
  [/\.(pdf|docx?|xlsx?|pptx?|od[tsp]|txt|md|rtf|csv|epub)$/i, "document"],
  [/\.(zip|7z|rar|tar|gz|xz|bz2|zst|tgz|iso)$/i, "archive"],
  [/\.(exe|msix?|bat|cmd|ps1|com|scr|js|vbs|jar|lnk|dmg|pkg|app|deb|rpm|appimage|sh)$/i, "program"],
];

type PageProps = {
  title: string;
  note?: ReactNode;
  /** Beside the title */
  corner?: ReactNode;
  children?: ReactNode;
  /** Below everything, always in sight */
  buttons?: ReactNode;
  /** The space between the parts */
  gap?: "tight" | "wide";
  /** The rows of a page that does not scroll as a whole */
  rows?: string;
};

/** Title with a way back, the content, and the buttons at the bottom edge */
export function Page({ title, note, corner, children, buttons, gap, rows }: PageProps) {
  const model = useModel();
  const heading = useRef<HTMLHeadingElement>(null);
  const key = keyOf(model.screen);
  // Whoever listens to the page or uses only the keyboard begins at its top, unless there is something to type.
  // oxlint-disable-next-line react/exhaustive-deps
  useEffect(() => {
    const page = heading.current?.closest("main");
    if (!page?.contains(document.activeElement)) heading.current?.focus({ preventScroll: true });
  }, [key]);
  const goesBack = backFrom(model) !== null;
  return (
    <main className={styles.page}>
      <header className={styles.head} data-top={!goesBack || undefined}>
        {goesBack && (
          <Button className={styles.back} variant="ghost" size="sm" iconOnly aria-label="Back" onClick={back}>
            <Icon icon={ArrowLeft01Icon} size={20} />
          </Button>
        )}
        <div className={styles.line}>
          <h1 ref={heading} tabIndex={-1}>{title}</h1>
          {corner}
        </div>
        {note && <p className={styles.note}>{note}</p>}
      </header>
      <div
        className={styles.content}
        data-tight={gap === "tight" || undefined}
        data-wide={gap === "wide" || undefined}
        data-fill={rows ? true : undefined}
        style={rows ? ({ "--rows": rows } as CSSProperties) : undefined}
      >
        {children}
      </div>
      <footer className={styles.below}>
        <p role="status" className={`${styles.note} ${styles.centred}`} hidden={!model.notice}>
          {model.notice}
        </p>
        {buttons}
      </footer>
    </main>
  );
}

export const Main = (props: ButtonProps) => <Button size="lg" {...props} />;
export const Other = (props: ButtonProps) => <Button size="lg" variant="secondary" {...props} />;
export const Half = ({ children }: { children: ReactNode }) => <div className={styles.half}>{children}</div>;
export const Label = ({ children }: { children: ReactNode }) => <h2 className={styles.label} style={{ fontSize: "inherit" }}>{children}</h2>;
export const Note = ({ children, small, centred, bad }: { children: ReactNode; small?: boolean; centred?: boolean; bad?: boolean }) => (
  <p className={[small ? styles.small : styles.note, centred && styles.centred, bad && styles.bad].filter(Boolean).join(" ")}>{children}</p>
);

export function Link({ children, name, middle, ...props }: { children: ReactNode; name?: string; middle?: boolean; onClick: () => void; disabled?: boolean }) {
  return (
    <button type="button" className={`${styles.link} ${middle ? styles.middle : ""}`} aria-label={name} {...props}>
      {children}
    </button>
  );
}

export const Group = ({ children, scroll }: { children: ReactNode; scroll?: boolean }) => (
  <div className={styles.group} data-scroll={scroll || undefined}>{children}</div>
);

export const Sign = ({ icon, alarm }: { icon?: IconSvgElement; alarm?: boolean }) => (
  <span className={styles.sign} data-alarm={alarm || undefined}>
    <Icon icon={alarm ? Alert01Icon : icon!} size={18} />
  </span>
);

export const Words = ({ title, detail, bad, wrap }: { title: ReactNode; detail?: ReactNode; bad?: boolean; wrap?: boolean }) => (
  <span className={styles.words} data-wrap={wrap || undefined}>
    <span className={styles.strong}>{title}</span>
    {detail && <span className={`${styles.small} ${bad ? styles.bad : ""}`}>{detail}</span>}
  </span>
);

/** Something to know, maybe with something to do at the end */
export const Fact = ({ icon, alarm, end, ...words }: { icon?: IconSvgElement; alarm?: boolean; end?: ReactNode; title: string; detail?: ReactNode; bad?: boolean; wrap?: boolean }) => (
  <div className={styles.row}>
    <Sign icon={icon} alarm={alarm} />
    <Words {...words} />
    {end}
  </div>
);

/** Leads to another screen */
export function Next({ icon, alarm, face, does, name, onClick, children, ...words }: {
  icon?: IconSvgElement;
  alarm?: boolean;
  face?: ReactNode;
  /** What a click does, for somebody who only hears the row */
  does?: string;
  name?: string;
  title: string;
  detail?: ReactNode;
  children?: ReactNode;
  onClick: () => void;
}) {
  return (
    <button type="button" className={styles.row} aria-label={name} onClick={onClick}>
      {face ?? <Sign icon={icon} alarm={alarm} />}
      {does && <span className="hidden">{does} </span>}
      {children ?? <Words {...words} />}
      <Icon icon={ArrowRight01Icon} className={styles.chevron} />
    </button>
  );
}

export function Toggle({ title, detail, on, onChange }: { title: string; detail?: string; on: boolean; onChange: (on: boolean) => void }) {
  const id = useId();
  return (
    <label className={`${styles.row} ${styles.toggle}`} htmlFor={id}>
      <Words title={title} detail={detail} wrap />
      <Switch id={id} checked={on} onCheckedChange={onChange} aria-label={title} />
    </label>
  );
}

export function Check({ title, detail, face, on, onChange }: { title: string; detail?: string; face: ReactNode; on: boolean; onChange: () => void }) {
  const id = useId();
  return (
    <label className={styles.row} htmlFor={id}>
      <Checkbox id={id} checked={on} onCheckedChange={onChange} aria-label={`${title}, ${detail}`} />
      {face}
      <Words title={title} detail={detail} />
    </label>
  );
}

/** Rows that come and go while the others make room */
export function List({ children, className = styles.group }: { children: { key: string; row: ReactNode }[]; className?: string }) {
  return (
    <div className={className}>
      <AnimatePresence initial={false} mode="popLayout">
        {children.map(({ key, row }) => (
          <motion.div
            key={key}
            layout="position"
            initial={{ opacity: 0, scale: 0.96 }}
            animate={{ opacity: 1, scale: 1 }}
            exit={{ opacity: 0, transition: { duration: motionTokens.duration.exit } }}
            transition={motionTokens.spring.smooth}
          >
            {row}
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

/** A heading with a few answers to choose from */
export function Choice<T extends string>({ label, options, value, onChange }: { label: string; options: readonly (readonly [T, string])[]; value: T; onChange: (value: T) => void }) {
  return (
    <div className={styles.stack}>
      <Label>{label}</Label>
      <SegmentedControl
        label={label}
        fullWidth
        options={options.map(([value, label]) => ({ value, label }))}
        value={value}
        onValueChange={(value) => onChange(value as T)}
      />
    </div>
  );
}

export function Face({ name, picture, side, version = 0, onLook }: { name: string; picture: string | null | undefined; side: number; version?: number; onLook?: (there: boolean) => void }) {
  const [address, setAddress] = useState<string>();
  useEffect(() => {
    let [old, made] = [false, ""];
    const found = picture === undefined ? Promise.resolve(new ArrayBuffer(0)) : system.face(picture);
    void found.then(
      (bytes) => {
        if (old) return;
        onLook?.(bytes.byteLength > 0);
        if (!bytes.byteLength) return setAddress(undefined);
        made = URL.createObjectURL(new Blob([bytes], { type: "image/jpeg" }));
        setAddress(made);
      },
      () => old || setAddress(undefined),
    );
    return () => {
      old = true;
      if (made) URL.revokeObjectURL(made);
    };
  }, [picture, version, onLook]);
  return (
    <span className={styles.face} style={{ "--side": `${side}px` } as CSSProperties} aria-hidden="true">
      {address ? <img src={address} alt="" /> : [...name.trim()][0]?.toUpperCase()}
    </span>
  );
}
export const Avatar = ({ person, side }: { person: Person; side: number }) => <Face name={person.name} picture={person.picture ?? undefined} side={side} />;

export const Bar = ({ done, label }: { done: number; label: string }) => (
  <span className={styles.bar} role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.floor(done * 100)} style={{ "--done": `${done * 100}%` } as CSSProperties}>
    <span />
  </span>
);

/** How something ended */
export function Mark({ end }: { end: "good" | "bad" | "stopped" }) {
  const shapes = {
    good: <path d="M9 18.5l6 6 12-13" pathLength={1} />,
    bad: <path d="M18 9v11.5M18 26v.01" />,
    stopped: <rect x="11" y="11" width="14" height="14" rx="3.5" fill="currentColor" stroke="none" />,
  };
  return (
    <span className={styles.mark} data-end={end} aria-hidden="true">
      <svg width="36" height="36" viewBox="0 0 36 36" fill="none" stroke="currentColor" strokeWidth={end === "bad" ? 4 : 3} strokeLinecap="round" strokeLinejoin="round">
        {shapes[end]}
      </svg>
    </span>
  );
}

/** The link itself, to see where it leads. A click copies it. */
export function Address({ url, onCopy = () => void copy(url) }: { url: string; onCopy?: () => void }) {
  return (
    <Group>
      <button type="button" className={`${styles.row} ${styles.address}`} aria-label={`Copy the link ${short(url)}`} title="Click to copy" onClick={onCopy}>
        <span>{short(url)}</span>
        <Icon icon={Copy01Icon} />
      </button>
    </Group>
  );
}

type Row = { name: string; depth: number; ids: number[]; folder: boolean; size: number | null };
type Folder = { folders: Map<string, Folder>; files: File[]; own: number[] };

/** Files below their folders, as in a file manager */
export function treeRows(files: File[]): Row[] {
  const folder = (): Folder => ({ folders: new Map(), files: [], own: [] });
  const top = folder();
  for (const file of files) {
    const parts = file.path.split("/");
    if (!file.dir) parts.pop();
    let at = top;
    for (const part of parts) {
      if (!at.folders.has(part)) at.folders.set(part, folder());
      at = at.folders.get(part)!;
    }
    if (file.dir) at.own.push(file.id);
    else at.files.push(file);
  }
  const names = new Intl.Collator("en");
  const name = (file: File) => file.path.slice(file.path.lastIndexOf("/") + 1);
  const write = (at: Folder, depth: number): Row[] => [
    ...[...at.folders].sort(([a], [b]) => names.compare(a, b)).flatMap(([title, inner]) => {
      // Folders that only lead to one other folder share its row.
      while (!inner.files.length && !inner.own.length && inner.folders.size === 1) {
        const [[next, only]] = inner.folders;
        [title, inner] = [`${title} / ${next}`, only];
      }
      const below = write(inner, depth + 1);
      const ids = [...new Set([...inner.own, ...below.flatMap((row) => row.ids)])];
      return [{ name: title, depth, ids, folder: true, size: null }, ...below];
    }),
    ...at.files.sort((a, b) => names.compare(name(a), name(b))).map((file) => ({ name: name(file), depth, ids: [file.id], folder: false, size: file.size })),
  ];
  return write(top, 0);
}

/** `count` is how many there are, because long lists come shortened. With `choice`, files can be left out. */
export function Tree({ files, total, choice }: { files: File[]; total: number; choice?: boolean }) {
  const { without } = useModel();
  return (
    <div className={`${styles.group} ${styles.tree}`} data-scroll="" role="list" aria-label="Files" style={{ alignSelf: "start", maxHeight: "100%" }}>
      {treeRows(files).map((row) => {
        const kind = row.folder ? "folder" : (ENDINGS.find(([ending]) => ending.test(row.name))?.[1] ?? "other");
        // Deeper folders do not move further to the right, or there would be no room for names.
        const look = { className: styles.leaf, "data-folder": row.folder || undefined, style: { "--depth": Math.min(row.depth, 4) } as CSSProperties };
        const words = (
          <>
            <Icon icon={KIND_ICONS[kind]} />
            <span>{row.name}</span>
            <small className={styles.small}>{row.size === null ? "" : size(row.size)}</small>
          </>
        );
        const key = `${row.depth} ${row.name} ${row.ids[0]}`;
        const on = row.ids.every((id) => !without.includes(id));
        return (
          <div key={key} role="listitem">
            {choice ? (
              <label {...look}>
                {/* The box of a folder stands for everything in it. */}
                <Checkbox checked={on} onCheckedChange={() => want(row.ids, !on)} aria-label={row.name} />
                {words}
              </label>
            ) : (
              <div {...look}>{words}</div>
            )}
          </div>
        );
      })}
      {total > files.length && <p className={styles.leaf}>and {count(total - files.length, "more file", "more files")}</p>}
    </div>
  );
}
