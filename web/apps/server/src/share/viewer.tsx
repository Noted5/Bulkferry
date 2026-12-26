import { ArrowLeft01Icon, ArrowRight01Icon, Cancel01Icon, Download04Icon } from "@hugeicons/core-free-icons";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import type { SharedFile } from "@/api";
import { Icon } from "@/components/arc/lib/icons";
import { motionTokensV2 as motionTokens } from "@/components/arc/lib/motion-tokens";
import { bytes, t } from "@/lang";
import styles from "./viewer.module.css";

const nameOf = (file: SharedFile) => file.path.slice(file.path.lastIndexOf("/") + 1);

/** Looks at one file after the other. The next one comes from the side it lies on. */
export default function Viewer({ slug, files, start, onClose }: { slug: string; files: SharedFile[]; start: string; onClose: () => void }) {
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
              <a className={styles.button} href={`/s/${slug}/file/${file.id}`} download aria-label={t("share.downloadFile", { name: nameOf(file) })}>
                <Icon icon={Download04Icon} size={20} />
              </a>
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
                <Preview slug={slug} file={file} />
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

function Preview({ slug, file }: { slug: string; file: SharedFile }) {
  const [failed, setFailed] = useState(false);
  const source = `/s/${slug}/view/${file.id}`;
  const fail = () => setFailed(true);
  if (failed) return <p className={styles.note}>{t("viewer.failed")}</p>;
  switch (file.view) {
    case "image":
      return <img className={styles.media} src={source} alt={nameOf(file)} onError={fail} />;
    case "video":
      // Subtitles, if there are any, are inside the file.
      // oxlint-disable-next-line jsx-a11y/media-has-caption
      return <video className={styles.media} src={source} controls playsInline preload="metadata" onError={fail} />;
    case "audio":
      // oxlint-disable-next-line jsx-a11y/media-has-caption
      return <audio className={styles.audio} src={source} controls preload="metadata" onError={fail} />;
    case "pdf":
      // Phones show a PDF only on a page of its own.
      return navigator.pdfViewerEnabled && !matchMedia("(pointer: coarse)").matches ? (
        <iframe className={styles.paper} src={source} title={nameOf(file)} />
      ) : (
        <a className={styles.link} href={source} target="_blank" rel="noreferrer">
          {t("viewer.open")}
        </a>
      );
    default:
      return <Text source={source} size={file.size} onFail={fail} />;
  }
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
