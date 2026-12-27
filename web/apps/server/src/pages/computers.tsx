import { ComputerIcon } from "@hugeicons/core-free-icons";
import { useEffect, useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { Icon } from "@/components/arc/lib/icons";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { date, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useLoad } from "@/use";
import { Row } from "~/parts";
import styles from "./computers.module.css";

export type Computer = { id: string; name: string; os: string; owner?: string };
type Own = Computer & { created: number; used: number; connected: boolean; receiving: boolean };
type Computers = { own: Own[]; others: Computer[] };

/** The list, asked again and again while somebody looks at it. `every` in milliseconds, 0 for once */
export function useComputers(every: number, active = true) {
  const list = useLoad<Computers>(active ? "/devices" : null);
  const { reload } = list;
  useEffect(() => {
    if (!active || !every) return;
    const timer = setInterval(() => document.visibilityState === "visible" && reload(), every);
    return () => clearInterval(timer);
  }, [active, every, reload]);
  return list;
}

const systems: Record<string, string> = { windows: "Windows", macos: "macOS", linux: "Linux" };
export const system = (os: string) => systems[os] ?? t("computers.computer");

/** Everything that takes files right now */
export const takers = (list: Computers | undefined): Computer[] => [...(list?.own.filter((one) => one.receiving) ?? []), ...(list?.others ?? [])];

/** The part of the account page about the own computers */
export function ComputersSection() {
  const [open, setOpen] = useState(false);
  const list = useComputers(5000);
  const own = list.data?.own ?? [];
  const state = (one: Own) => {
    if (!one.connected) return t("computers.away", { date: date(one.used, false) });
    return t(one.receiving ? "computers.connected" : "computers.offline");
  };
  return (
    <section className="section" aria-labelledby="computers">
      <div className="head">
        <div className="lines">
          <h2 id="computers">{t("computers.title")}</h2>
          <p className="quiet small">{t("computers.hint")}</p>
        </div>
        <Button variant="secondary" size="sm" onClick={() => setOpen(true)}>
          {t("computers.add")}
        </Button>
      </div>
      {own.length > 0 && (
        <div className="group">
          {own.map((one) => (
            <Row key={one.id} title={one.name} hint={`${system(one.os)}. ${state(one)}`}>
              <ConfirmMorph
                label={
                  <>
                    {t("account.remove")}
                    <span className="hidden"> {one.name}</span>
                  </>
                }
                prompt={t("account.removeAsk")}
                confirmLabel={t("account.remove")}
                cancelLabel={t("common.back")}
                errorLabel={t("error.title")}
                retryLabel={t("common.retry")}
                onConfirm={() => api("DELETE", `/devices/${one.id}`).then(list.reload)}
              />
            </Row>
          ))}
        </div>
      )}
      <Sheet open={open} onClose={() => setOpen(false)} title={t("computers.add")} description={t("computers.addHint")}>
        {open && (
          <Connect
            onDone={() => {
              setOpen(false);
              list.reload();
            }}
          />
        )}
      </Sheet>
    </section>
  );
}

/** Shows a code until a new computer has used it. */
export function Connect({ onDone }: { onDone: () => void }) {
  const [code, setCode] = useState<{ code: string; expires: number }>();
  const [problem, setProblem] = useState<unknown>();
  const [round, setRound] = useState(0);
  const [known, setKnown] = useState<string[]>();
  const [connected, setConnected] = useState<Own>();
  const list = useComputers(2000, !connected);
  useEffect(() => {
    let gone = false;
    api<{ code: string; expires: number }>("POST", "/devices/codes", {}).then(
      (next) => gone || setCode(next),
      (error) => gone || setProblem(error),
    );
    // An old code is of no use, so a new one takes its place.
    const timer = setTimeout(() => setRound((n) => n + 1), 9.5 * 60_000);
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  }, [round]);
  const own = list.data?.own;
  if (own && !known) setKnown(own.map((one) => one.id));
  const fresh = known && own?.find((one) => !known.includes(one.id));
  if (fresh && !connected) setConnected(fresh);

  if (connected) {
    return (
      <div className="fields">
        <Alert tone="success" title={t("computers.done", { name: connected.name })}>
          {t("computers.doneHint")}
        </Alert>
        <Button onClick={onDone}>{t("computers.close")}</Button>
      </div>
    );
  }
  if (problem) return <Alert tone="danger" title={explain(problem)} />;
  if (!code) return <Skeleton label={t("common.loading")} lines={3} />;
  return (
    <div className="fields">
      <dl className={styles.pair}>
        <div>
          <dt className="quiet small">{t("computers.address")}</dt>
          <dd className="wrap">{location.origin}</dd>
        </div>
        <div>
          <dt className="quiet small">{t("computers.code")}</dt>
          <dd className={styles.code}>{code.code}</dd>
        </div>
      </dl>
      <CopyButton value={`${location.origin} ${code.code}`} label={t("computers.copy")} />
      <p className="quiet small" role="status">
        {t("computers.waiting")}
      </p>
    </div>
  );
}

/** One of the computers that take files, as a choice */
export const option = (one: Computer) => ({
  value: one.id,
  label: one.name,
  description: one.owner ? t("computers.of", { name: one.owner }) : t("computers.own", { system: system(one.os) }),
  icon: <Icon icon={ComputerIcon} size={18} />,
});
