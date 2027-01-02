import { useState } from "react";
import { Button } from "@/components/arc/button/button";
import { t } from "@/lang";
import { useInstall } from "~/incoming/incoming";
import { Row } from "~/parts";
import { useServer } from "~/state";
import styles from "./upload.module.css";

const KEY = "bulkferry.install";
function dismissed() {
  try {
    return localStorage.getItem(KEY) !== null;
  } catch {
    return false;
  }
}

/** Phones with Android can have the website in their share menu. Who does not want that, is asked only once. */
export function InstallHint() {
  const install = useInstall();
  const { state } = useServer();
  const [gone, setGone] = useState(dismissed);
  if (!install || gone) return null;
  const refuse = () => {
    setGone(true);
    try {
      localStorage.setItem(KEY, "no");
    } catch {
      // Then it comes again.
    }
  };
  return (
    <section className={styles.unfinished}>
      <div className="lines">
        <h2>{t("install.title", { name: state.name })}</h2>
        <p className="quiet small">{t("install.hint")}</p>
      </div>
      <div className="actions">
        <Button variant="secondary" size="sm" onClick={install}>
          {t("install.action")}
        </Button>
        <Button variant="ghost" size="sm" onClick={refuse}>
          {t("install.no")}
        </Button>
      </div>
    </section>
  );
}

/** Stays in the account, also after a no */
export function InstallRow() {
  const install = useInstall();
  const { state } = useServer();
  return (
    install && (
      <Row title={t("install.title", { name: state.name })} hint={t("install.hint")}>
        <Button variant="secondary" size="sm" onClick={install}>
          {t("install.action")}
        </Button>
      </Row>
    )
  );
}
