import { ArrowLeft01Icon, ArrowRight01Icon, Cancel01Icon } from "@hugeicons/core-free-icons";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import type { SharedFile } from "@/api";
import { Icon } from "@/components/arc/lib/icons";
import { motionTokensV2 as motionTokens } from "@/components/arc/lib/motion-tokens";
import { bytes, t } from "@/lang";
import type { Door } from "~/secret/open";
import { fromAddress, NoPicture, pictureInside } from "./inside";
import { Save } from "./save";
import styles from "./viewer.module.css";

const nameOf = (file: SharedFile) => file.path.slice(file.path.lastIndexOf("/") + 1);

/** Looks at one file after the other. The next one comes from the side it lies on. */
export default function Viewer({ door, files, start, onClose }: { door: Door; files: SharedFile[]; start: string; onClose: () => void }) {
  const [{ at, way }, setPlace] = useState(() => ({ at: Math.max(0, files.findIndex((file) => file.id === start)), way: 0 }));
  const reduce = useReducedMotion();
  const touch = useRef<number | null>(null);
  const file = files[at];
  const move = (step: number) =>
    setPlace((place) => {
      const next = place.at + step;
      return next < 0 || next >= files.length ? place : { at: next, way: step };
    });
  const far = reduce ? 0 : 60;
  return (
    <DialogPrimitive.Root open onOpenChange={(open) => !open && onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Content
          className={styles.viewer}
          aria-describedby={undefined}
          onKeyDown={(event) => {
            // A film uses the arrows itself.
            if (event.target instanceof HTMLMediaElement) return;
            if (event.key === "ArrowRight") move(1);
            if (event.key === "ArrowLeft") move(-1);
          }}
          onTouchStart={(event) => {
            touch.current = event.touches.length === 1 ? event.touches[0].clientX : null;
          }}
          onTouchEnd={(event) => {
            const moved = touch.current === null ? 0 : event.changedTouches[0].clientX - touch.current;
            // Not while somebody has zoomed in
            if (Math.abs(moved) > 60 && (visualViewport?.scale ?? 1) === 1) move(moved < 0 ? 1 : -1);
          }}
        >
          <header className={styles.bar}>
            <div className="lines">
              <DialogPrimitive.Title className={`cut ${styles.name}`}>{nameOf(file)}</DialogPrimitive.Title>
              <span className="quiet small numbers">
                {bytes(file.size)}
                {files.length > 1 && `, ${t("viewer.position", { n: at + 1, total: files.length })}`}
              </span>
            </div>
            <div className={styles.buttons}>
              <Save door={door} file={file} className={styles.button} label={t("share.downloadFile", { name: nameOf(file) })} />
              <DialogPrimitive.Close className={styles.button} aria-label={t("viewer.close")}>
                <Icon icon={Cancel01Icon} size={20} />
              </DialogPrimitive.Close>
            </div>
          </header>
          <div className={styles.stage}>
            <AnimatePresence initial={false} custom={way}>
              <motion.div
                key={file.id}
                className={styles.face}
                custom={way}
                variants={{
                  enter: (w: number) => ({ opacity: 0, x: w * far }),
                  here: { opacity: 1, x: 0 },
                  leave: (w: number) => ({ opacity: 0, x: w * -far }),
                }}
                initial="enter"
                animate="here"
                exit="leave"
                transition={reduce ? { duration: 0 } : motionTokens.spring.smooth}
              >
                <Preview source={door.view(file)} file={file} />
              </motion.div>
            </AnimatePresence>
          </div>
          {files.length > 1 && (
            <>
              <button type="button" className={`${styles.button} ${styles.before}`} aria-label={t("viewer.before")} disabled={at === 0} onClick={() => move(-1)}>
                <Icon icon={ArrowLeft01Icon} size={20} />
              </button>
              <button type="button" className={`${styles.button} ${styles.next}`} aria-label={t("viewer.next")} disabled={at === files.length - 1} onClick={() => move(1)}>
                <Icon icon={ArrowRight01Icon} size={20} />
              </button>
            </>
          )}
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}

function Preview({ source, file }: { source: string; file: SharedFile }) {
  const [failed, setFailed] = useState<Trouble>();
  const fail = () => setFailed(file.view === "heic" ? "viewer.heic" : "viewer.failed");
  if (failed) return <p className={styles.note}>{t(failed)}</p>;
  switch (file.view) {
    case "raw":
    case "psd":
      return <Inside source={source} file={file} onFail={setFailed} />;
    case "ai":
      return <Illustrator source={source} file={file} onFail={setFailed} />;
    case "image":
    case "heic":
      return <img className={styles.media} src={source} alt={nameOf(file)} onError={fail} />;
    case "video":
      // Subtitles, if there are any, are inside the file.
      // oxlint-disable-next-line jsx-a11y/media-has-caption
      return <video className={styles.media} src={source} controls playsInline preload="metadata" onError={fail} />;
    case "audio":
      // oxlint-disable-next-line jsx-a11y/media-has-caption
      return <audio className={styles.audio} src={source} controls preload="metadata" onError={fail} />;
    case "pdf":
      return <Paper source={source} file={file} />;
    default:
      return <Text source={source} size={file.size} onFail={fail} />;
  }
}

type Trouble = "viewer.failed" | "viewer.heic" | "viewer.empty" | "viewer.large";

const Loading = () => (
  <p className={styles.note} role="status">
    {t("common.loading")}
  </p>
);

function Paper({ source, file }: { source: string; file: SharedFile }) {
  // Phones show a PDF only on a page of its own.
  return navigator.pdfViewerEnabled && !matchMedia("(pointer: coarse)").matches ? (
    <iframe className={styles.paper} src={source} title={nameOf(file)} />
  ) : (
    <a className={styles.link} href={source} target="_blank" rel="noreferrer">
      {t("viewer.open")}
    </a>
  );
}

/** Loads something out of a file, and stops when nobody looks at it any more. */
function usePiece<T>(source: string, file: SharedFile, onFail: (trouble: Trouble) => void, work: (read: ReturnType<typeof fromAddress>) => Promise<T>): T | undefined {
  const [piece, setPiece] = useState<T>();
  const latest = useRef({ onFail, work });
  useEffect(() => {
    const stop = new AbortController();
    const { onFail, work } = latest.current;
    work(fromAddress(source, file.size, stop.signal)).then(
      (found) => stop.signal.aborted || setPiece(() => found),
      (error) => stop.signal.aborted || onFail(!(error instanceof NoPicture) ? "viewer.failed" : error.why === "large" ? "viewer.large" : "viewer.empty"),
    );
    return () => stop.abort();
  }, [source, file.size]);
  return piece;
}

/** The finished picture that cameras and Photoshop put into their files */
function Inside({ source, file, onFail }: { source: string; file: SharedFile; onFail: (trouble: Trouble) => void }) {
  const address = usePiece(source, file, onFail, async (read) => URL.createObjectURL(await pictureInside(file.view!, read, file.size)));
  useEffect(() => () => void (address && URL.revokeObjectURL(address)), [address]);
  return address ? <img className={styles.media} src={address} alt={nameOf(file)} onError={() => onFail("viewer.failed")} /> : <Loading />;
}

/** Illustrator puts a PDF into its files, unless somebody switched that off. */
function Illustrator({ source, file, onFail }: { source: string; file: SharedFile; onFail: (trouble: Trouble) => void }) {
  const fine = usePiece(source, file, onFail, async (read) => {
    if (!new TextDecoder("latin1").decode(await read(0, 1024)).includes("%PDF-")) throw new NoPicture();
    return true;
  });
  return fine ? <Paper source={source} file={file} /> : <Loading />;
}

const START = 200_000;

function Text({ source, size, onFail }: { source: string; size: number; onFail: () => void }) {
  const [text, setText] = useState<string>();
  const fail = useRef(onFail);
  useEffect(() => {
    const stop = new AbortController();
    fetch(source, { signal: stop.signal, headers: size > START ? { range: `bytes=0-${START - 1}` } : {} })
      .then((answer) => (answer.ok ? answer.text() : Promise.reject(new Error())))
      .then(setText)
      .catch(() => stop.signal.aborted || fail.current());
    return () => stop.abort();
  }, [source, size]);
  return (
    // Scrolling with the keyboard needs the focus.
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex
    <div className={styles.text} tabIndex={0}>
      <pre>{text}</pre>
      {size > START && text !== undefined && <p className="quiet small">{t("viewer.cut")}</p>}
    </div>
  );
}
