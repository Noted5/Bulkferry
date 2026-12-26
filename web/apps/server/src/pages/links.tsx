import { LockPasswordIcon } from "@hugeicons/core-free-icons";
import { useState } from "react";
import { api, explain, get, type Status } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Badge, type BadgeTone } from "@/components/arc/badge/badge";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { EmptyState } from "@/components/arc/empty-state/empty-state";
import { Icon } from "@/components/arc/lib/icons";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { SearchField } from "@/components/arc/search-field/search-field";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Select } from "@/components/arc/select/select";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { bytes, count, date, span, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useDelayed, useLoad } from "@/use";
import { DAY, HOUR, smallest } from "~/parts";
import { go } from "~/router";
import { useServer } from "~/state";
import styles from "./links.module.css";

type Listed = {
  id: string;
  url: string;
  status: Status;
  title: string;
  first: string | null;
  owner: string | null;
  files: number;
  size: number;
  password: boolean;
  created: number;
  expires: number | null;
  downloads: number;
};

const TONES: Record<string, BadgeTone> = { ready: "success", uploading: "info", expired: "neutral", revoked: "neutral", failed: "warning" };
const PAGE = 100;

function nameOf(link: Listed): string {
  if (link.title) return link.title;
  const first = link.first?.split("/")[0] ?? count("files", link.files);
  return link.files > 1 && !link.first?.includes("/") ? t("links.andMore", { name: first, n: link.files - 1 }) : first;
}

export function LinksPage() {
  const { state } = useServer();
  const [search, setSearch] = useState("");
  const [all, setAll] = useState(false);
  const query = useDelayed(search.trim(), 250);
  const path = `/shares?search=${encodeURIComponent(query)}&all=${all}`;
  const links = useLoad<{ shares: Listed[] }>(path);
  const [open, setOpen] = useState<Listed>();
  const list = links.data?.shares ?? [];
  const more = useAction(async () => {
    const next = await get<{ shares: Listed[] }>(`${path}&before=${list[list.length - 1].created}`);
    links.set({ shares: [...list, ...next.shares] });
  });
  return (
    <>
      <div className="head">
        <h1>{t("links.title")}</h1>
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
      <SearchField label={t("links.search")} value={search} onValueChange={setSearch} />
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
            {list.map((link) => (
              <li key={link.id} className={styles.row}>
                <button type="button" className={styles.open} onClick={() => setOpen(link)}>
                  <span className={`cut ${styles.name}`}>{nameOf(link)}</span>
                  <span className={`quiet small numbers ${styles.facts}`}>
                    <span>{t("users.uses", { links: count("files", link.files), size: bytes(link.size) })}</span>
                    <span>{count("downloads", link.downloads)}</span>
                    {link.status === "ready" && <span>{link.expires ? t("links.until", { date: date(link.expires) }) : t("links.forever")}</span>}
                    {all && link.owner && <span>{t("links.by", { name: link.owner })}</span>}
                  </span>
                </button>
                {link.password && (
                  <span className="quiet" title={t("links.locked")}>
                    <Icon icon={LockPasswordIcon} />
                    <span className="hidden">{t("links.locked")}</span>
                  </span>
                )}
                {link.status !== "ready" && <Badge tone={TONES[link.status]}>{t(`links.status.${link.status as "uploading"}`)}</Badge>}
                <CopyButton iconOnly variant="plain" value={link.url} label={t("links.copy")} />
              </li>
            ))}
          </ul>
        ))}
      {list.length > 0 && list.length % PAGE === 0 && (
        <Button variant="secondary" loading={more.busy} onClick={more.run}>
          {t("links.more")}
        </Button>
      )}
      <Sheet open={!!open} onClose={() => setOpen(undefined)} title={open ? nameOf(open) : ""}>
        {open && (
          <Change
            link={open}
            onDone={() => {
              setOpen(undefined);
              links.reload();
            }}
          />
        )}
      </Sheet>
    </>
  );
}

function Change({ link, onDone }: { link: Listed; onDone: () => void }) {
  const { state } = useServer();
  const [lifetime, setLifetime] = useState("keep");
  const [lock, setLock] = useState("keep");
  const [password, setPassword] = useState("");
  const most = smallest(state.max_lifetime, state.user?.limits.lifetime_limit);
  const live = link.status === "ready" || link.status === "uploading";
  const times = [HOUR, DAY, 7 * DAY, 30 * DAY].filter((time) => most === null || time <= most);
  const save = useAction(async () => {
    await api("PATCH", `/shares/${link.id}`, {
      ...(lifetime !== "keep" && { lifetime: lifetime === "forever" ? null : Number(lifetime) }),
      ...(lock !== "keep" && { password: lock === "none" ? null : password }),
    });
    onDone();
  });
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        save.run();
      }}
    >
      <div className={styles.link}>
        <a className="cut" href={link.url} target="_blank" rel="noreferrer">
          {link.url.replace(/^https?:\/\//, "")}
        </a>
        <CopyButton value={link.url} label={t("links.copy")} />
      </div>
      {live && (
        <>
          <Select
            label={t("links.changeLifetime")}
            value={lifetime}
            onValueChange={setLifetime}
            options={[
              { value: "keep", label: link.expires ? t("links.lifetimeKeep", { date: date(link.expires) }) : t("links.lifetimeKeepForever") },
              ...times.map((time) => ({ value: String(time), label: span(time) })),
              ...(most === null ? [{ value: "forever", label: t("upload.lifetimeForever") }] : []),
            ]}
          />
          <div className="lines">
            <span className={styles.label}>{t("links.changePassword")}</span>
            <SegmentedControl
              fullWidth
              label={t("links.changePassword")}
              value={lock}
              onValueChange={setLock}
              options={[
                { value: "keep", label: link.password ? t("links.passwordKeep") : t("links.passwordNone") },
                { value: "new", label: t("links.passwordNew") },
                ...(link.password ? [{ value: "none", label: t("links.passwordNone") }] : []),
              ]}
            />
          </div>
          {lock === "new" && (
            <PasswordField label={t("password.new")} autoComplete="new-password" value={password} onChange={(event) => setPassword(event.target.value)} />
          )}
          {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
          <div className="head">
            <ConfirmMorph
              label={t("links.withdrawButton")}
              prompt={t("upload.cancelAsk")}
              confirmLabel={t("links.withdraw")}
              cancelLabel={t("common.back")}
              errorLabel={t("error.title")}
              retryLabel={t("common.retry")}
              onConfirm={async () => {
                await api("DELETE", `/shares/${link.id}`);
                onDone();
              }}
            />
            <Button type="submit" loading={save.busy} disabled={(lifetime === "keep" && lock === "keep") || (lock === "new" && !password)}>
              {t("common.save")}
            </Button>
          </div>
        </>
      )}
    </form>
  );
}
