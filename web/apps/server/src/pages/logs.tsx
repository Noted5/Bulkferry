import { useEffect, useState } from "react";
import { explain, get } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Badge } from "@/components/arc/badge/badge";
import { Button } from "@/components/arc/button/button";
import { EmptyState } from "@/components/arc/empty-state/empty-state";
import { SearchField } from "@/components/arc/search-field/search-field";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Select } from "@/components/arc/select/select";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { date, t } from "@/lang";
import { useAction, useDelayed, useLoad } from "@/use";
import styles from "./logs.module.css";

const CATEGORIES = ["auth", "share", "upload", "download", "settings", "system"] as const;
const LEVELS = ["info", "warning", "error"] as const;

type Entry = { id: number; time: number; level: (typeof LEVELS)[number]; category: (typeof CATEGORIES)[number]; message: string; share_id: string | null; ip: string | null };
type Change = { id: number; time: number; user_name: string; action: string; target: string; detail: string; ip: string | null };

export function LogSection() {
  const [view, setView] = useState("events");
  return (
    <>
      <SegmentedControl
        fullWidth
        label={t("logs.view")}
        value={view}
        onValueChange={setView}
        options={[
          { value: "events", label: t("logs.events") },
          { value: "changes", label: t("logs.changes") },
        ]}
      />
      {view === "events" ? <Events /> : <Changes />}
    </>
  );
}

function Events() {
  const [level, setLevel] = useState("all");
  const [category, setCategory] = useState("all");
  const [text, setText] = useState("");
  const [live, setLive] = useState(true);
  const search = useDelayed(text.trim().toLowerCase(), 250);
  const filter = new URLSearchParams({ ...(level !== "all" && { level }), ...(category !== "all" && { category }), search }).toString();
  const log = useLoad<{ entries: Entry[] }>(`/admin/logs?${filter}`);
  const [news, setNews] = useState<{ filter: string; entries: Entry[] }>({ filter, entries: [] });

  useEffect(() => {
    if (!live) return;
    const events = new EventSource("/api/v1/admin/logs/live");
    events.addEventListener("entry", (event) => {
      const entry: Entry = JSON.parse(event.data);
      const fits =
        (level === "all" || entry.level === level) &&
        (category === "all" || entry.category === category) &&
        (entry.message.toLowerCase().includes(search) || entry.ip?.includes(search));
      // Entries for another filter do not count any more.
      if (fits) setNews((before) => ({ filter, entries: [entry, ...(before.filter === filter ? before.entries : [])].slice(0, 500) }));
    });
    return () => events.close();
  }, [live, level, category, search, filter]);

  const fresh = news.filter === filter ? news.entries : [];
  const old = log.data?.entries ?? [];
  const known = new Set(old.map((entry) => entry.id));
  const entries = [...fresh.filter((entry) => !known.has(entry.id)), ...old];
  const more = useAction(async () => {
    const next = await get<{ entries: Entry[] }>(`/admin/logs?${filter}&before=${old[old.length - 1].id}`);
    log.set({ entries: [...old, ...next.entries] });
  });
  return (
    <>
      <div className={styles.filter}>
        <Select
          label={t("logs.level")}
          value={level}
          onValueChange={setLevel}
          options={(["all", ...LEVELS] as const).map((one) => ({ value: one, label: t(`logs.level.${one}`) }))}
        />
        <Select
          label={t("logs.category")}
          value={category}
          onValueChange={setCategory}
          options={(["all", ...CATEGORIES] as const).map((one) => ({ value: one, label: t(`logs.category.${one}`) }))}
        />
      </div>
      <SearchField label={t("logs.search")} value={text} onValueChange={setText} />
      <div className="head">
        <Switch label={t("logs.live")} checked={live} onCheckedChange={setLive} />
        <Button variant="ghost" size="sm" onClick={() => location.assign(`/api/v1/admin/logs/export?${filter}`)}>
          {t("logs.export")}
        </Button>
      </div>
      {!!log.error && <Alert tone="danger" title={explain(log.error)} />}
      {!log.data && !log.error && <Skeleton label={t("common.loading")} lines={8} />}
      {log.data && entries.length === 0 && <EmptyState title={t("logs.empty")} description={t("logs.emptyHint")} />}
      {entries.length > 0 && (
        <ul className="group">
          {entries.map((entry) => (
            <li key={entry.id} className={styles.entry}>
              <span className="wrap">{entry.message}</span>
              {entry.level !== "info" && <Badge tone={entry.level === "error" ? "danger" : "warning"}>{t(`logs.level.${entry.level}`)}</Badge>}
              <span className={`quiet small numbers ${styles.facts}`}>
                <span>{date(entry.time)}</span>
                <span>{t(`logs.category.${entry.category}`)}</span>
                {entry.ip && <span>{entry.ip}</span>}
              </span>
            </li>
          ))}
        </ul>
      )}
      {old.length > 0 && old.length % 200 === 0 && (
        <Button variant="secondary" loading={more.busy} onClick={more.run}>
          {t("logs.more")}
        </Button>
      )}
    </>
  );
}

function Changes() {
  const log = useLoad<{ entries: Change[] }>("/admin/audit");
  if (log.error) return <Alert tone="danger" title={explain(log.error)} />;
  if (!log.data) return <Skeleton label={t("common.loading")} lines={8} />;
  if (log.data.entries.length === 0) return <EmptyState title={t("logs.empty")} description={t("logs.changesHint")} />;
  return (
    <ul className="group">
      {log.data.entries.map((entry) => (
        <li key={entry.id} className={styles.entry}>
          <span className="wrap">
            {entry.user_name}: {entry.action.replace(".", ", ").replaceAll("_", " ")} {entry.target}
          </span>
          {entry.detail && <span className={`small wrap ${styles.facts}`}>{entry.detail}</span>}
          <span className={`quiet small numbers ${styles.facts}`}>
            <span>{date(entry.time)}</span>
            {entry.ip && <span>{entry.ip}</span>}
          </span>
        </li>
      ))}
    </ul>
  );
}
