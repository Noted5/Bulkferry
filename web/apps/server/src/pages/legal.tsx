import { Fragment } from "react";
import { explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { t } from "@/lang";
import { useLoad } from "@/use";
import styles from "./legal.module.css";

const LINK = /(https?:\/\/[^\s<>"]+[^\s<>".,;:!?)]|[\w.+-]+@[\w-]+(?:\.[\w-]+)+)/;

/** What the admin wrote, as plain text. Only web and mail addresses become links. */
export function LegalPage({ which }: { which: "imprint" | "privacy" }) {
  const legal = useLoad<{ imprint: string; privacy: string }>("/legal");
  const text = legal.data?.[which];
  return (
    <>
      <h1>{t(`legal.${which}`)}</h1>
      {!!legal.error && <Alert tone="danger" title={explain(legal.error)} />}
      {legal.loading && <Skeleton label={t("common.loading")} lines={8} />}
      {text === "" && <p className="quiet">{t("legal.empty")}</p>}
      {text && (
        <p className={styles.text}>
          {text.split(LINK).map((part, i) => (
            <Fragment key={i}>{i % 2 ? <a href={part.startsWith("http") ? part : `mailto:${part}`}>{part}</a> : part}</Fragment>
          ))}
        </p>
      )}
    </>
  );
}
