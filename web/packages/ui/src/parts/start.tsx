import "@fontsource-variable/geist";
import "@fontsource-variable/inter";
import "@/components/arc/foundation.css";
import "@/base.css";
import { setNonce } from "get-nonce";
import { MotionConfig } from "motion/react";
import { type ReactNode, StrictMode } from "react";
import { createRoot } from "react-dom/client";

/** The server allows only style elements with this number. The animations and the dialogs add some. */
const nonce = document.querySelector<HTMLMetaElement>("meta[name=nonce]")?.content;

export function start(page: ReactNode) {
  if (nonce) setNonce(nonce);
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <MotionConfig reducedMotion="user" nonce={nonce}>{page}</MotionConfig>
    </StrictMode>,
  );
}
