import { PauseIcon, PlayIcon } from "@hugeicons/core-free-icons";
import { AnimatePresence, motion, useIsPresent, useReducedMotion } from "motion/react";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { State } from "@/api";
import { Icon } from "@/components/arc/lib/icons";
import { motionTokensV2 as motionTokens } from "@/components/arc/lib/motion-tokens";
import { t } from "@/lang";
import styles from "./panel.module.css";
import { smoothRect } from "./smooth";

export type Look = Pick<State, "name" | "logo" | "backgrounds" | "background" | "shuffle" | "slideshow" | "imprint" | "privacy" | "note">;

/** The pictures of the admin, or quiet sheets in the colours of the theme. */
export function Backdrop({ look, page = "", children }: { look?: Look; page?: string; children: ReactNode }) {
  return (
    <div className={styles.backdrop}>
      {look?.backgrounds.length ? (
        <Pictures names={look.backgrounds} look={look} page={page} />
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

const LAST = "bulkshare.background";

/** The picture for this visit. The browser remembers the last one, so that the next visit shows another. */
function first(names: string[], look: Look): number {
  if (look.background === "never") return 0;
  let last = -1;
  try {
    last = names.indexOf(localStorage.getItem(LAST) ?? "");
  } catch {
    // Without storage, it starts anew every time.
  }
  return after(last, names.length, look.shuffle);
}

function after(last: number, count: number, shuffle: boolean): number {
  if (count < 2) return 0;
  if (!shuffle) return (last + 1) % count;
  // Any other than the last one
  const step = last < 0 ? Math.floor(Math.random() * count) : 1 + Math.floor(Math.random() * (count - 1));
  return (Math.max(last, 0) + step) % count;
}

/** The pictures of the admin. Whoever wants less movement gets one per visit, and everybody can stop a slideshow. */
function Pictures({ names, look, page }: { names: string[]; look: Look; page: string }) {
  const reduce = useReducedMotion();
  const [name, setName] = useState(() => names[first(names, look)]);
  const [stopped, setStopped] = useState(false);
  const shown = names.includes(name) ? name : names[0];
  const moves = look.background === "time" && names.length > 1 && !reduce;
  const latest = useRef({ names, shown, shuffle: look.shuffle });
  useEffect(() => {
    latest.current = { names, shown, shuffle: look.shuffle };
    try {
      localStorage.setItem(LAST, shown);
    } catch {
      // As above
    }
  });
  const next = useCallback(() => {
    const { names, shown, shuffle } = latest.current;
    const wanted = names[after(names.indexOf(shown), names.length, shuffle)];
    // Loaded before it is shown. Otherwise the change would begin with an empty picture.
    const picture = new Image();
    picture.src = address(wanted);
    picture.decode().then(
      () => setName(wanted),
      () => {},
    );
  }, []);
  useEffect(() => {
    if (!moves || stopped) return;
    const timer = setInterval(() => document.visibilityState === "visible" && next(), look.slideshow * 1000);
    return () => clearInterval(timer);
  }, [moves, stopped, look.slideshow, next]);
  const turns = look.background === "page" && !reduce;
  const before = useRef(page);
  useEffect(() => {
    if (before.current === page) return;
    before.current = page;
    if (turns) next();
  }, [page, turns, next]);
  return (
    <>
      {/* The next one lies on top of the last, so there is never a gap between them. */}
      <AnimatePresence>
        <motion.img
          key={shown}
          className={styles.picture}
          src={address(shown)}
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

/** Pictures of the admin have a name, the one of a single link has a whole address. */
const address = (name: string) => (name.startsWith("/") ? name : `/api/v1/look/backgrounds/${name}`);

/**
 * Stays where it is while a long page scrolls. Where the page would run into it, it fades away and takes no clicks.
 * The browser tells when they meet, so nothing has to be calculated while scrolling.
 */
export function Brand({ look, href }: { look?: Look; href?: string }) {
  const place = useRef<HTMLDivElement>(null);
  const [covered, setCovered] = useState(false);
  useEffect(() => {
    const panel = document.querySelector("main .measure-panel");
    if (!look || !place.current || !panel) return;
    let observer: IntersectionObserver | undefined;
    const watch = () => {
      const own = place.current?.getBoundingClientRect();
      if (!own) return;
      const { clientWidth, clientHeight } = document.documentElement;
      const edges = [own.top, clientWidth - own.right, clientHeight - own.bottom, own.left].map((room) => `${-Math.max(0, Math.floor(room - 6))}px`);
      observer?.disconnect();
      observer = new IntersectionObserver(([entry]) => entry && setCovered(entry.isIntersecting), { rootMargin: edges.join(" ") });
      observer.observe(panel);
    };
    watch();
    addEventListener("resize", watch);
    return () => {
      observer?.disconnect();
      removeEventListener("resize", watch);
    };
  }, [look]);
  // The place of the logo in the page, so that nothing begins below it.
  if (!look) return <div className={styles.head} />;
  const content = (
    <>
      <img src={look.logo ? `/api/v1/look/logo?v=${look.logo}` : "/icon.svg"} alt="" width="24" height="24" />
      <span>{look.name}</span>
    </>
  );
  return (
    <div className={styles.head}>
      <div ref={place} className={styles.brand} data-covered={covered || undefined} inert={covered}>
        {href ? <a href={href}>{content}</a> : <span>{content}</span>}
      </div>
    </div>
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
        <div className={`${styles.panel} measure-panel`}>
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
