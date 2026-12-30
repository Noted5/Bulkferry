import { useId, useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { bytes, count, date, t } from "@/lang";
import { useAction, useAgain, useLoad } from "@/use";
import { Row } from "~/parts";
import type { Settings } from "./settings";
import styles from "./settings.module.css";

type Scanner = {
  state: "missing" | "off" | "loading" | "starting" | "ready" | "error";
  problem: string | null;
  /** When they were made */
  definitions: number | null;
  /** Its container runs only a few lines of shell while the switch is off. */
  sleeps: boolean;
  waiting: number;
  queued: number;
  infected: number;
  /** Files from before the switch was on */
  unchecked: number;
  needs: number;
  memory: { free: number; total: number } | null;
  largest: number;
};

const GUIDE = "https://github.com/Noted5/Bulkferry/blob/main/docs/setup-server.md#virus-scan";

/** The switch works at once, because the state below shows what it does. */
export function ScannerSection() {
  const id = useId();
  const scanner = useLoad<Scanner>("/admin/scanner");
  const settings = useLoad<{ settings: Settings }>("/admin/settings", true);
  const [asks, setAsks] = useState(false);
  const { data, reload } = scanner;
  const value = settings.data?.settings;
  const moves = !!data && (data.state === "loading" || data.state === "starting" || data.waiting + data.queued > 0);
  useAgain(reload, true, moves ? 2000 : 8000);
  const save = useAction(async (change: Partial<Settings>) => {
    settings.set(await api("PUT", "/admin/settings", { ...value, ...change }));
    setAsks(false);
    reload();
  });
  const old = useAction(async () => {
    await api("POST", "/admin/scanner/old");
    reload();
  });
  const problem = scanner.error ?? settings.error;
  if (problem) return <Alert tone="danger" title={explain(problem)} />;
  if (!data || !value) return <Skeleton label={t("common.loading")} lines={4} />;
  const missing = data.state === "missing";
  const tight = !!data.memory && data.memory.free < data.needs;
  // Turning it off needs an answer only if somebody still waits for a result.
  const turn = (on: boolean) => (on || data.waiting > 0 ? setAsks(true) : save.run({ scan: false }));
  return (
    <section className="section" aria-labelledby="scanner">
      <div className="lines">
        <h2 id="scanner">{t("scan.title")}</h2>
        <p className="quiet">{t("scan.intro")}</p>
      </div>
      <div className="group">
        <Row title={t("scan.switch")} id={id} hint={<span role="status">{!value.scan && !missing ? t("scan.state.off") : t(`scan.state.${data.state}`, { date: data.definitions ? date(data.definitions) : "" })}</span>}>
          <Switch aria-labelledby={id} checked={value.scan} disabled={save.busy || asks || (missing && !value.scan)} onCheckedChange={turn} />
        </Row>
      </div>
      {missing && (
        <Alert tone={value.scan ? "warning" : "info"} title={t(value.scan ? "scan.gone" : "scan.missing")}>
          <a className={styles.link} href={GUIDE} target="_blank" rel="noreferrer">
            {t("scan.guide")}
          </a>
        </Alert>
      )}
      {asks && (
        <Alert tone={!value.scan && tight ? "warning" : "info"} title={value.scan ? t("scan.offAsk", { files: count("files", data.waiting) }) : t("scan.onAsk", { needs: bytes(data.needs) })}>
          <div className="lines">
            {!value.scan && (
              <p>
                {data.memory && t(tight ? "scan.tight" : "scan.fits", { free: bytes(data.memory.free), total: bytes(data.memory.total) })} {data.sleeps && t("scan.first")}
              </p>
            )}
            <div className="actions">
              <Button size="sm" loading={save.busy} onClick={() => save.run({ scan: !value.scan })}>
                {t(value.scan ? "scan.turnOff" : tight ? "scan.turnOnAnyway" : "scan.turnOn")}
              </Button>
              <Button size="sm" variant="secondary" disabled={save.busy} onClick={() => setAsks(false)}>
                {t("common.back")}
              </Button>
            </div>
          </div>
        </Alert>
      )}
      {!!(save.error || old.error) && <Alert tone="danger" title={explain(save.error ?? old.error)} />}
      {value.scan && (
        <>
          {data.problem && <Alert tone="warning" title={data.problem} />}
          {(data.waiting > 0 || data.queued > 0 || data.infected > 0) && (
            <p className="quiet small numbers" role="status">
              {[
                data.waiting > 0 && t("scan.waiting", { files: count("files", data.waiting) }),
                data.queued > 0 && t("scan.queued", { files: count("files", data.queued) }),
                data.infected > 0 && t("scan.infected", { files: count("files", data.infected) }),
              ]
                .filter(Boolean)
                .join(" ")}
            </p>
          )}
          <div className="lines">
            <span className={styles.name}>{t("scan.trouble")}</span>
            <SegmentedControl
              fullWidth
              label={t("scan.trouble")}
              value={value.scan_trouble}
              onValueChange={(trouble) => save.run({ scan_trouble: trouble as Settings["scan_trouble"] })}
              options={(["hold", "let_through"] as const).map((trouble) => ({ value: trouble, label: t(`scan.trouble.${trouble}`) }))}
            />
            <p className="quiet small">{t(`scan.trouble.${value.scan_trouble}Hint`)}</p>
          </div>
          {data.unchecked > 0 && (
            <div className="group">
              <Row title={t("scan.old", { files: count("files", data.unchecked) })} hint={t("scan.oldHint")}>
                <Button size="sm" variant="secondary" loading={old.busy} onClick={old.run}>
                  {t("scan.oldCheck")}
                </Button>
              </Row>
            </div>
          )}
        </>
      )}
      {!missing && <p className="quiet small">{t("scan.limits", { size: bytes(data.largest) })}</p>}
    </section>
  );
}
