import { ArrowRight01Icon, LockPasswordIcon } from "@hugeicons/core-free-icons";
import { type ReactNode, useState } from "react";
import { explain, get, type Status } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Badge, type BadgeTone } from "@/components/arc/badge/badge";
import { Button } from "@/components/arc/button/button";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { EmptyState } from "@/components/arc/empty-state/empty-state";
import { Icon } from "@/components/arc/lib/icons";
import { SearchField } from "@/components/arc/search-field/search-field";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { bytes, count, date, t } from "@/lang";
import { Swap } from "@/parts/panel";
import { useAction, useDelayed, useLoad } from "@/use";
import { go, link } from "~/router";
import { useServer } from "~/state";
import { LinkPage } from "./link";
import styles from "./links.module.css";
import { Requests } from "./requests";

type Listed = {
  id: string;
  url: string;
  status: Status;
  title: string;
  first: string | null;
  sender: string;
  owner: string | null;
  files: number;
  size: number;
  password: boolean;
  created: number;
  expires: number | null;
  downloads: number;
  purge: number | null;
  received_files: boolean;
};

const TONES: Record<string, BadgeTone> = { uploading: "info", expired: "neutral", revoked: "neutral", failed: "warning" };
const PAGE = 100;

function nameOf(link: Listed): string {
  if (link.title) return link.title;
  const first = link.first?.split("/")[0] ?? count("files", link.files);
  return link.files > 1 && !link.first?.includes("/") ? t("links.andMore", { name: first, n: link.files - 1 }) : first;
}

/** The list, one link, or the links for receiving */
export function LinksPage({ path }: { path: string }) {
  const id = path.split("/")[2];
  const requests = id === "requests";
  return (
    <div className={styles.flush}>
      <Swap id={id && !requests ? id : "lists"} way={id && !requests ? 1 : -1}>
        {id && !requests ? (
          <LinkPage id={id} />
        ) : (
          <>
            <div className="head">
              <h1>{t("links.title")}</h1>
              <SegmentedControl
                label={t("links.views")}
                value={requests ? "requests" : "links"}
                onValueChange={(view) => go(view === "requests" ? "/links/requests" : "/links")}
                options={(["links", "requests"] as const).map((view) => ({ value: view, label: t(`links.view.${view}`) }))}
              />
            </div>
            {requests ? <Requests /> : <List />}
          </>
        )}
      </Swap>
    </div>
  );
}

function List() {
  const { state } = useServer();
  const [search, setSearch] = useState("");
  const [all, setAll] = useState(false);
  const query = useDelayed(search.trim(), 250);
  const path = `/shares?search=${encodeURIComponent(query)}&all=${all}`;
  const links = useLoad<{ shares: Listed[] }>(path);
  const list = links.data?.shares ?? [];
  const more = useAction(async () => {
    const next = await get<{ shares: Listed[] }>(`${path}&before=${list[list.length - 1].created}`);
    links.set({ shares: [...list, ...next.shares] });
  });
  return (
    <>
      <div className={styles.filter}>
        <SearchField label={t("links.search")} value={search} onValueChange={setSearch} />
        {state.user?.role === "admin" && (
          <SegmentedControl
            label={t("links.whose")}
            value={all ? "all" : "mine"}
            onValueChange={(value) => setAll(value === "all")}
            options={[
              { value: "mine", label: t("links.mine") },
              { value: "all", label: t("links.everyone") },
            ]}
          />
        )}
      </div>
      {!!links.error && <Alert tone="danger" title={explain(links.error)} />}
      {!links.data && links.loading && <Skeleton label={t("common.loading")} lines={6} />}
      {links.data &&
        (list.length === 0 ? (
          query ? (
            <EmptyState title={t("links.nothing")} description={t("links.nothingHint")} />
          ) : (
            <EmptyState title={t("links.empty")} description={t("links.emptyHint")} action={<Button onClick={() => go("/")}>{t("upload.title")}</Button>} />
          )
        ) : (
          <ul className="group" aria-busy={links.loading}>
            {list.map((one) => (
              <li key={one.id} className={styles.row}>
                <a className={styles.open} {...link(`/links/${one.id}`)}>
                  <span className={`cut ${styles.name}`}>{nameOf(one)}</span>
                  <span className={`quiet small numbers ${styles.facts}`}>
                    <Facts link={one} owner={all} />
                  </span>
                </a>
                {one.password && (
                  <span className="quiet" title={t("links.locked")}>
                    <Icon icon={LockPasswordIcon} />
                    <span className="hidden">{t("links.locked")}</span>
                  </span>
                )}
                {one.received_files && one.status === "ready" && <Badge tone="info">{t("links.received")}</Badge>}
                {one.status !== "ready" && <Badge tone={TONES[one.status]}>{t(`links.status.${one.status as "uploading"}`)}</Badge>}
                {one.status === "revoked" ? (
                  <span className={styles.arrow}>
                    <Icon icon={ArrowRight01Icon} />
                  </span>
                ) : (
                  <CopyButton iconOnly variant="plain" value={one.url} label={t("links.copy")} />
                )}
              </li>
            ))}
          </ul>
        ))}
      {list.length > 0 && list.length % PAGE === 0 && (
        <Button variant="secondary" loading={more.busy} onClick={more.run}>
          {t("links.more")}
        </Button>
      )}
    </>
  );
}

function Facts({ link: one, owner }: { link: Listed; owner: boolean }) {
  const facts: ReactNode[] = [t("users.uses", { links: count("files", one.files), size: bytes(one.size) })];
  if (one.received_files) facts.push(t("share.from", { name: one.sender }));
  else facts.push(count("downloads", one.downloads));
  if (one.status === "ready") facts.push(one.expires ? t("links.until", { date: date(one.expires) }) : t("links.forever"));
  if (owner && one.owner) facts.push(t("links.by", { name: one.owner }));
  return facts.map((fact, i) => <span key={i}>{fact}</span>);
}
