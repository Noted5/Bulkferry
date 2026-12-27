import { useEffect, useState } from "react";
import { t } from "@/lang";
import styles from "./qr.module.css";

export type Code = { size: number; path: string };

export function QrPicture({ code, label }: { code: Code; label: string }) {
  return (
    <svg className={styles.code} viewBox={`-4 -4 ${code.size + 8} ${code.size + 8}`} role="img" aria-label={label}>
      <path d={code.path} />
    </svg>
  );
}

/** Drawn here and not by the server, because the key of an encrypted link must not leave the browser. */
export function Qr({ text }: { text: string }) {
  const [code, setCode] = useState<Code>();
  useEffect(() => {
    let old = false;
    import("uqr").then(({ encode }) => {
      const { size, data } = encode(text, { ecc: "M", border: 0 });
      const path = data.flatMap((row, y) => row.flatMap((dark, x) => (dark ? [`M${x} ${y}h1v1h-1z`] : []))).join("");
      if (!old) setCode({ size, path });
    });
    return () => {
      old = true;
    };
  }, [text]);
  return code ? <QrPicture code={code} label={t("qr.show")} /> : <div className={styles.code} />;
}
