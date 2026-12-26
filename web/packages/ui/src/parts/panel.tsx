import { AnimatePresence, motion, useIsPresent, useReducedMotion } from "motion/react";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";
import type { State } from "@/api";
import { motionTokensV2 as motionTokens } from "@/components/arc/lib/motion-tokens";
import styles from "./panel.module.css";

type Look = Pick<State, "name" | "logo" | "background">;

/** The picture of the admin, or quiet sheets in the colours of the theme. */
export function Backdrop({ look, children }: { look?: Look; children: ReactNode }) {
  return (
    <div className={styles.backdrop}>
      {look?.background ? (
        <img className={styles.picture} src={`/api/v1/look/background?v=${look.background}`} alt="" />
      ) : (
        <svg className={styles.picture} viewBox="0 0 1440 900" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
          <g transform="rotate(-14 720 450)">
            <rect className={styles.far} x="-240" y="560" width="1500" height="150" rx="58" />
            <rect className={styles.middle} x="250" y="372" width="1500" height="150" rx="58" />
            <rect className={styles.far} x="-240" y="184" width="1500" height="150" rx="58" />
          </g>
        </svg>
      )}
      {children}
    </div>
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

/** One panel for the whole job. The sheets below it show how much is in it: none, or up to three. */
export function Panel({ children, sheets = 0, wide = false }: { children: ReactNode; sheets?: number; wide?: boolean }) {
  const reduce = useReducedMotion();
  return (
    <div className={styles.stack} data-wide={wide || undefined}>
      {[3, 2, 1].map((n) => (
        <motion.span
          key={n}
          className={styles.sheet}
          aria-hidden="true"
          initial={false}
          animate={{ y: n <= sheets ? n * 9 : 0, scaleX: n <= sheets ? 1 - n * 0.035 : 0.96, opacity: n <= sheets ? 1 : 0 }}
          transition={reduce ? { duration: 0 } : motionTokens.spring.smooth}
        />
      ))}
      <div className={styles.panel}>{children}</div>
    </div>
  );
}

/** What fades out takes no clicks and is silent for screen readers. */
function Leaving({ children }: { children: ReactNode }) {
  const present = useIsPresent();
  return (
    <div className={styles.content} inert={!present}>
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
  const inner = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState<number | "auto">("auto");
  useLayoutEffect(() => {
    const element = inner.current;
    if (!element) return;
    const measure = new ResizeObserver(() => setHeight(element.offsetHeight));
    measure.observe(element);
    return () => measure.disconnect();
  }, [id]);
  const far = reduce ? 0 : 18;
  return (
    <motion.div
      className={styles.swap}
      initial={false}
      animate={{ height }}
      transition={reduce ? { duration: 0 } : motionTokens.spring.smooth}
    >
      <AnimatePresence initial={false} custom={way}>
        <motion.div
          key={id}
          ref={inner}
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
          <Leaving>{children}</Leaving>
        </motion.div>
      </AnimatePresence>
    </motion.div>
  );
}
