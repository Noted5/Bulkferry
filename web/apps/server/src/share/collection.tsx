import { Clock01Icon, Folder01Icon, LockPasswordIcon, UserMultipleIcon } from "@hugeicons/core-free-icons";
import { ApiError } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { EmptyState } from "@/components/arc/empty-state/empty-state";
import { Icon } from "@/components/arc/lib/icons";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { bytes, count, date, t } from "@/lang";
import { Backdrop, Brand, Panel, Swap } from "@/parts/panel";
import { useAgain, useLoad } from "@/use";
import { Over, useLook } from "./page";
import styles from "./page.module.css";

type Entry = {
  url: string;
  title: string;
  /** Why nothing more is said about it */
  closed?: "locked" | "users_only" | "not_open";
  opens?: number;
  files?: number;
  size?: number;
  uploading?: boolean;
  expires?: number | null;
  thumb?: string | null;
};
type Collection = { title: string; message: string; links: Entry[] };

const REASONS = { locked: LockPasswordIcon, users_only: UserMultipleIcon, not_open: Clock01Icon };

function about(entry: Entry): string {
  if (entry.closed === "not_open") return t("share.opens", { date: date(entry.opens ?? 0) });
  if (entry.closed) return t(`collection.${entry.closed}`);
  const facts = t("share.summary", { files: count("files", entry.files ?? 0), size: bytes(entry.size ?? 0) });
  return entry.uploading ? `${facts}. ${t("links.status.uploading")}` : facts;
}

export default function CollectionPage({ slug }: { slug: string }) {
  const look = useLook();
  const { data, error, reload } = useLoad<Collection>(`/collections/${slug}`);
  useAgain(reload, !!data?.links.some((one) => one.uploading), 5000);
  const gone = error instanceof ApiError && error.status >= 400 && error.status < 500;
  return (
    <Backdrop look={look}>
      <Brand look={look} />
      <main className="place">
        <Panel wide sheets={Math.min(3, data?.links.length ?? 0)}>
          <Swap id={data ? "links" : gone ? "gone" : "loading"}>
            {!data && !error && <Skeleton label={t("common.loading")} lines={6} />}
            {!data && !!error && (gone ? <Over code="unknown_link" /> : <Alert tone="warning" title={t("error.offline")} />)}
            {data && (
              <>
                <header className="lines">
                  <h1>{data.title}</h1>
                  <p className="quiet">{count("links", data.links.length)}</p>
                </header>
                {data.message && <p className={styles.message}>{data.message}</p>}
                {data.links.length === 0 && <EmptyState title={t("collection.empty")} description={t("collection.emptyHint")} />}
                <ul className={styles.links}>
                  {data.links.map((one) => (
                    <li key={one.url}>
                      <a className={styles.album} href={one.url}>
                        <span className={styles.cover}>
                          {one.thumb ? <img src={one.thumb} alt="" loading="lazy" decoding="async" /> : <Icon icon={one.closed ? REASONS[one.closed] : Folder01Icon} size={20} />}
                        </span>
                        <span className={styles.about}>
                          <strong className="wrap">{one.title || t("collection.nameless")}</strong>
                          <span className="quiet small">{about(one)}</span>
                        </span>
                      </a>
                    </li>
                  ))}
                </ul>
              </>
            )}
          </Swap>
        </Panel>
      </main>
    </Backdrop>
  );
}
