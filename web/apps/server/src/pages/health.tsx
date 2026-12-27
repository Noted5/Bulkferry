import { useEffect } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { bytes, date, t } from "@/lang";
import { useAction, useLoad } from "@/use";
import { Row } from "~/parts";
import { link } from "~/router";
import { useServer } from "~/state";
import styles from "./settings.module.css";

type Release = { version: string; notes: string; url: string; published: string | null };
type Health = {
  /** The server writes these texts, because it sends the same ones to Discord and others. */
  problems: { kind: string; title: string; text: string; hints: string[]; since: number }[];
  public_url: string | null;
  reach: "unknown" | "works" | "unsure" | "broken";
  checked: number | null;
  certificate: number | null;
  speed: { bytes: number; day: number } | null;
  update: Release | null;
  update_checked: { at: number; ok: boolean } | null;
};

export function HealthSection() {
  const { state, reload } = useServer();
  const health = useLoad<Health>("/admin/health");
  const { data } = health;
  const news = data ? data.problems.length + (data.update ? 1 : 0) : state.news;
  // The dot in the dock should say the same as this page.
  useEffect(() => {
    if (news !== state.news) reload();
  }, [news, state.news, reload]);
  if (health.error) return <Alert tone="danger" title={explain(health.error)} />;
  if (!data) return <Skeleton label={t("common.loading")} lines={6} />;
  const reach = data.public_url ? data.reach : "home";
  return (
    <div className="sections">
      <section className="section">
        {data.problems.length === 0 && <p>{t(data.checked ? "health.fine" : "health.soon")}</p>}
        {data.problems.map((problem) => (
          <Alert key={problem.kind} tone="warning" title={problem.title}>
            <div className="lines">
              <p>
                {problem.text} {t("health.since", { date: date(problem.since) })}
              </p>
              <ul className={styles.hints}>
                {problem.hints.map((hint) => (
                  <li key={hint}>{hint}</li>
                ))}
              </ul>
            </div>
          </Alert>
        ))}
        <div className="group">
          <Row title={t("health.reach")} hint={t(`health.reach.${reach}`, { url: data.public_url ?? "" })} />
          {data.certificate && <Row title={t("health.certificate")} hint={t("health.certificateUntil", { date: date(data.certificate, false) })} />}
          <Row
            title={t("health.speed")}
            hint={data.speed ? t("health.speedHint", { date: date(data.speed.day, false) }) : t("health.speedNone")}
          >
            {data.speed && <span className="numbers">{t("share.speed", { speed: bytes(data.speed.bytes) })}</span>}
          </Row>
        </div>
        <p className="quiet small">
          {t("health.messages")}{" "}
          <a className={styles.link} {...link("/settings/channels")}>
            {t("health.messagesLink")}
          </a>
        </p>
      </section>
      {data.update && <Update release={data.update} />}
    </div>
  );
}

function Update({ release }: { release: Release }) {
  return (
    <section className="section" aria-labelledby="update">
      <div className="lines">
        <h2 id="update">{t("update.title", { version: release.version })}</h2>
        <p className="quiet">{t("update.hint")}</p>
      </div>
      {release.notes && (
        <div className={styles.notes}>
          {release.notes.split(/\r?\n/).map((line, i) => (
            <Line key={i} text={line} />
          ))}
        </div>
      )}
      {release.url && (
        <p>
          <a className={styles.link} href={release.url} target="_blank" rel="noreferrer">
            {t("update.open")}
          </a>
        </p>
      )}
    </section>
  );
}

/** Only headings and lists. Everything else stays as it was written, and nothing in it can become a part of this page. */
function Line({ text }: { text: string }) {
  const heading = /^#+\s+(.*)/.exec(text);
  return heading ? <p className={styles.name}>{heading[1]}</p> : <p>{text.replace(/^(\s*)[-*]\s+/, "$1• ").replaceAll("**", "")}</p>;
}

/** For the page "About" */
export function CheckNow() {
  const { reload } = useServer();
  const health = useLoad<Health>("/admin/health");
  const check = useAction(async () => {
    const news = await api<Pick<Health, "update" | "update_checked">>("POST", "/admin/updates");
    if (health.data) health.set({ ...health.data, ...news });
    await reload();
  });
  if (!health.data) return null;
  const { update, update_checked } = health.data;
  const newest = update_checked?.ok ? t("update.none", { date: date(update_checked.at) }) : t("update.noAnswer");
  return (
    <div className="actions">
      <Button variant="secondary" size="sm" loading={check.busy} onClick={check.run}>
        {t("update.check")}
      </Button>
      <span className="quiet small" role="status">
        {update ? (
          <a className={styles.link} {...link("/settings/health")}>
            {t("update.title", { version: update.version })}
          </a>
        ) : (
          update_checked && newest
        )}
      </span>
      {!!check.error && <Alert tone="danger" title={explain(check.error)} />}
    </div>
  );
}
