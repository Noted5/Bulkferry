import { PauseIcon, PlayIcon } from "@hugeicons/core-free-icons";
import { AnimatePresence, motion, useIsPresent, useReducedMotion } from "motion/react";
import { createContext, type ReactNode, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { State } from "@/api";
import { Icon } from "@/components/arc/lib/icons";
import { motionTokensV2 as motionTokens } from "@/components/arc/lib/motion-tokens";
import { t } from "@/lang";
import styles from "./panel.module.css";
import { smoothRect } from "./smooth";

type Look = Pick<State, "name" | "logo" | "backgrounds" | "slideshow" | "imprint" | "privacy" | "note">;

/** The pictures of the admin, or quiet sheets in the colours of the theme. */
export function Backdrop({ look, children }: { look?: Look; children: ReactNode }) {
  return (
    <div className={styles.backdrop}>
      {look?.backgrounds.length ? (
        <Pictures names={look.backgrounds} seconds={look.slideshow} />
      ) : (
        <svg className={styles.picture} viewBox="0 0 1440 900" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
          <g transform="rotate(-14 720 450)">
            <path className={styles.far} d={smoothRect(-240, 560, 1500, 150, 58)} />
            <path className={styles.middle} d={smoothRect(250, 372, 1500, 150, 58)} />
            <path className={styles.far} d={smoothRect(-240, 184, 1500, 150, 58)} />
          </g>
        </svg>
      )}
      {children}
      {(look?.note || look?.imprint || look?.privacy) && (
        <footer className={styles.foot}>
          {look.note && <p className={styles.note}>{look.note}</p>}
          {(look.imprint || look.privacy) && (
            <div className={styles.legal}>
              {look.imprint && <a href="/legal/imprint">{t("legal.imprint")}</a>}
              {look.privacy && <a href="/legal/privacy">{t("legal.privacy")}</a>}
            </div>
          )}
        </footer>
      )}
    </div>
  );
}

/** One picture per visit, or one after the other. Whoever wants less movement gets one, and everybody can stop it. */
function Pictures({ names, seconds }: { names: string[]; seconds: number }) {
  const reduce = useReducedMotion();
  const [at, setAt] = useState(() => Math.floor(Math.random() * names.length));
  const [stopped, setStopped] = useState(false);
  const moves = seconds > 0 && names.length > 1 && !reduce;
  useEffect(() => {
    if (!moves || stopped) return;
    const timer = setInterval(() => setAt((n) => n + 1), seconds * 1000);
    return () => clearInterval(timer);
  }, [moves, stopped, seconds]);
  const address = (n: number) => `/api/v1/look/backgrounds/${names[n % names.length]}`;
  return (
    <>
      {/* The next one lies on top of the last, so there is never a gap between them. */}
      <AnimatePresence>
        <motion.img
          key={address(at)}
          className={styles.picture}
          src={address(at)}
          alt=""
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0.99 }}
          transition={{ duration: reduce ? 0 : 1.4, ease: "easeInOut" }}
        />
      </AnimatePresence>
      {moves && (
        <button type="button" className={styles.stop} aria-label={t(stopped ? "look.play" : "look.stop")} onClick={() => setStopped(!stopped)}>
          <Icon icon={stopped ? PlayIcon : PauseIcon} />
        </button>
      )}
    </>
  );
}

export function Brand({ look, href }: { look?: Look; href?: string }) {
  if (!look) return null;
  const content = (
    <>
      <img src={look.logo ? `/api/v1/look/logo?v=${look.logo}` : "/icon.svg"} alt="" width="24" height="24" />
      <span>{look.name}</span>
    </>
  );
  return href ? (
    <a className={styles.brand} href={href}>
      {content}
    </a>
  ) : (
    <div className={styles.brand}>{content}</div>
  );
}

/** Pages lie inside of pages, but only the outermost glides to a new height. Two at once get in each other's way. */
const Inside = createContext(0);

const NARROW = 460;
const WIDE = 760;
/** How wide the page in the panel is. A page keeps its width while the panel around it changes, so no line breaks anew. */
const Width = createContext(NARROW);

/** The free room above and below the panel. With `full`, pages with one job stand in the middle, long ones at the top. */
export function Room({ full }: { full: boolean }) {
  const reduce = useReducedMotion();
  return <motion.div aria-hidden="true" initial={false} style={{ flexBasis: 0 }} animate={{ flexGrow: full ? 1 : 0 }} transition={reduce ? { duration: 0 } : motionTokens.spring.smooth} />;
}

/** One panel for the whole job. The sheets below it show how much is in it: none, or up to three. */
export function Panel({ children, sheets = 0, wide = false }: { children: ReactNode; sheets?: number; wide?: boolean }) {
  const reduce = useReducedMotion();
  const width = wide ? WIDE : NARROW;
  const glide = reduce ? { duration: 0 } : motionTokens.spring.smooth;
  return (
    <div className={styles.measure}>
      <motion.div className={styles.stack} initial={false} animate={{ maxWidth: width }} transition={glide}>
        {[3, 2, 1].map((n) => (
          <motion.span
            key={n}
            className={styles.sheet}
            aria-hidden="true"
            initial={false}
            animate={{ y: n <= sheets ? n * 9 : 0, scaleX: n <= sheets ? 1 - n * 0.035 : 0.96, opacity: n <= sheets ? 1 : 0 }}
            transition={glide}
          />
        ))}
        <div className={styles.panel}>
          <Width value={width}>{children}</Width>
        </div>
      </motion.div>
    </div>
  );
}

/**
 * What fades out takes no clicks and is silent for screen readers. Only what stays decides how high the panel is,
 * also when somebody goes back before the last change has ended.
 */
function Face({ children, onHeight }: { children: ReactNode; onHeight: (height: number) => void }) {
  const present = useIsPresent();
  const inside = useContext(Inside);
  const [width] = useState(useContext(Width));
  const element = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const face = element.current;
    if (!face || !present) return;
    const measure = new ResizeObserver(() => onHeight(face.offsetHeight));
    measure.observe(face);
    return () => measure.disconnect();
  }, [present, onHeight]);
  return (
    <div ref={element} className={styles.content} style={inside === 1 ? { width: `min(${width - 2}px, 100cqw - 2px)` } : undefined} inert={!present}>
      {children}
    </div>
  );
}

/**
 * Changes what a panel shows. Old and new lie on top of each other while they fade, so there is no empty moment,
 * and the panel glides to its new height. `way` is -1 for back, 1 for deeper, 0 for a change of state.
 */
export function Swap({ id, way = 0, children }: { id: string; way?: number; children: ReactNode }) {
  const reduce = useReducedMotion();
  const [height, setHeight] = useState<number | "auto">("auto");
  const inside = useContext(Inside);
  const far = reduce ? 0 : 18;
  return (
    <motion.div
      className={styles.swap}
      initial={false}
      animate={inside ? undefined : { height }}
      transition={reduce ? { duration: 0 } : motionTokens.spring.smooth}
    >
      <AnimatePresence initial={false} custom={way}>
        <motion.div
          key={id}
          className={styles.face}
          custom={way}
          variants={{
            enter: (w: number) => ({ opacity: 0, x: w * far }),
            here: { opacity: 1, x: 0 },
            leave: (w: number) => ({ opacity: 0, x: w * -far, transition: { duration: reduce ? 0 : motionTokens.duration.exit } }),
          }}
          initial="enter"
          animate="here"
          exit="leave"
          transition={reduce ? { duration: 0 } : motionTokens.spring.smooth}
        >
          <Inside value={inside + 1}>
            <Face onHeight={setHeight}>{children}</Face>
          </Inside>
        </motion.div>
      </AnimatePresence>
    </motion.div>
  );
}
