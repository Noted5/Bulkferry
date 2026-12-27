import { ArrowLeft01Icon } from "@hugeicons/core-free-icons";
import { useId, useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Checkbox } from "@/components/arc/checkbox/checkbox";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { EmptyState } from "@/components/arc/empty-state/empty-state";
import { Icon } from "@/components/arc/lib/icons";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { bytes, count, date, t } from "@/lang";
import { useLoad } from "@/use";
import { Row } from "~/parts";
import { link } from "~/router";
import { useServer } from "~/state";
import { Facts, type Listed, nameOf } from "./links";
import styles from "./links.module.css";

const SORTS = ["largest", "oldest", "unused"] as const;

/** Finds the links that nobody needs any more, and removes many of them in one go */
export function CleanUp() {
  const { state } = useServer();
  const [sort, setSort] = useState<(typeof SORTS)[number]>("largest");
  const [all, setAll] = useState(false);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [now, setNow] = useState(false);
  const nowId = useId();
  const links = useLoad<{ shares: Listed[] }>(`/shares?sort=${sort}&all=${all}`);
  const list = links.data?.shares ?? [];
  // Another order can show other links. Nothing goes that is not in sight.
  const marked = list.filter((one) => chosen.has(one.id));
  const choose = (ids: string[], on: boolean) =>
    setChosen((before) => {
      const next = new Set(before);
      for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  const remove = async () => {
    await api("POST", "/shares/withdraw", { ids: marked.map((one) => one.id), now });
    setChosen(new Set());
    links.reload();
  };
  return (
    <>
      <header className={styles.title}>
        <a className={styles.back} aria-label={t("links.back")} {...link("/links")}>
          <Icon icon={ArrowLeft01Icon} size={20} />
        </a>
        <h1>{t("cleanup.title")}</h1>
      </header>
      <div className={styles.filter}>
        <SegmentedControl
          label={t("cleanup.sort")}
          value={sort}
          onValueChange={(value) => setSort(value as typeof sort)}
          options={SORTS.map((value) => ({ value, label: t(`cleanup.${value}`) }))}
        />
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
      {!links.data && !links.error && <Skeleton label={t("common.loading")} lines={6} />}
      {links.data && list.length === 0 && <EmptyState title={t(sort === "unused" ? "cleanup.unusedNone" : "links.empty")} description={t("cleanup.nothingHint")} />}
      {list.length > 0 && (
        <>
          <ul className="group" aria-busy={links.loading}>
            <li className={styles.mark}>
              <Checkbox
                label={t("cleanup.all")}
                checked={marked.length === list.length ? true : marked.length ? "indeterminate" : false}
                onCheckedChange={(on) => choose(list.map((one) => one.id), on !== false)}
              />
            </li>
            {list.map((one) => (
              <li key={one.id} className={styles.mark}>
                <Checkbox label={nameOf(one)} checked={chosen.has(one.id)} onCheckedChange={(on) => choose([one.id], on === true)} />
                <span className={`quiet small numbers ${styles.facts}`}>
                  <Facts link={one} owner={all} sender />
                  <span>{t("cleanup.since", { date: date(one.created, false) })}</span>
                </span>
              </li>
            ))}
          </ul>
          <div className="group">
            <Row title={t("cleanup.now")} hint={t(now ? "cleanup.nowOn" : "cleanup.nowOff")} id={nowId}>
              <Switch aria-labelledby={nowId} checked={now} onCheckedChange={setNow} />
            </Row>
          </div>
          <div className="head">
            <p className="quiet numbers" role="status">
              {t("users.uses", { links: count("links", marked.length), size: bytes(marked.reduce((sum, one) => sum + one.size, 0)) })}
            </p>
            <ConfirmMorph
              label={t("cleanup.remove")}
              prompt={t(now ? "links.deleteNowAsk" : "cleanup.ask")}
              confirmLabel={t(now ? "links.deleteNow" : "links.withdraw")}
              cancelLabel={t("common.back")}
              errorLabel={t("error.title")}
              retryLabel={t("common.retry")}
              disabled={marked.length === 0}
              onConfirm={remove}
            />
          </div>
        </>
      )}
    </>
  );
}
