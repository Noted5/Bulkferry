import { useEffect, useState } from "react";
import { api } from "@/api";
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

/** The server draws it, so the page needs no library for that. */
export function Qr({ text }: { text: string }) {
  const [code, setCode] = useState<Code>();
  useEffect(() => {
    let old = false;
    api<Code>("POST", "/qr", { text }).then(
      (next) => old || setCode(next),
      () => {},
    );
    return () => {
      old = true;
    };
  }, [text]);
  return code ? <QrPicture code={code} label={t("qr.show")} /> : <div className={styles.code} />;
}
