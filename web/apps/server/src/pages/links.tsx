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
import { useAction, useAgain, useDelayed, useLoad } from "@/use";
import { go, link } from "~/router";
import { useServer } from "~/state";
import { LinkPage } from "./link";
import styles from "./links.module.css";
import { RequestedPage, Requests } from "./requests";

export type Listed = {
  id: string;
  url: string;
  status: Status;
  title: string;
  first: string | null;
  sender: string;
  owner: string | null;
  files: number;
  size: number;
  /** Of an upload that is still running */
  received: number;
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
  const request = requests ? path.split("/")[3] : undefined;
  const page = request ?? (requests ? undefined : id);
  return (
    <div className={styles.flush}>
      <Swap id={page ?? "lists"} way={page ? 1 : -1}>
        {request ? (
          <RequestedPage id={request} />
        ) : page ? (
          <LinkPage id={page} />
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
  const links = useLoad<{ shares: Listed[] }>(path, true);
  useAgain(links.reload, !!links.data?.shares.some((one) => one.status === "uploading"));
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
              <Entry key={one.id} one={one} owner={all} />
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

/** One link, or one upload that somebody sent. A click opens what is in it. */
export function Entry({ one, owner = false, title }: { one: Listed; owner?: boolean; title?: string }) {
  return (
    <li className={styles.row}>
      <a className={styles.open} {...link(`/links/${one.id}`)}>
        <span className={`cut ${styles.name}`}>{title ?? nameOf(one)}</span>
        <span className={`quiet small numbers ${styles.facts}`}>
          <Facts link={one} owner={owner} sender={!title} />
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
  );
}

function Facts({ link: one, owner, sender }: { link: Listed; owner: boolean; sender: boolean }) {
  const facts: ReactNode[] = [t("users.uses", { links: count("files", one.files), size: bytes(one.size) })];
  if (one.status === "uploading") facts.push(t("links.arrived", { percent: one.size ? Math.floor((one.received / one.size) * 100) : 0 }));
  if (one.received_files && sender) facts.push(t("share.from", { name: one.sender }));
  else if (!one.received_files || one.status === "ready") facts.push(count("downloads", one.downloads));
  if (one.status === "ready") facts.push(one.expires ? t("links.until", { date: date(one.expires) }) : t("links.forever"));
  if (owner && one.owner) facts.push(t("links.by", { name: one.owner }));
  return facts.map((fact, i) => <span key={i}>{fact}</span>);
}
