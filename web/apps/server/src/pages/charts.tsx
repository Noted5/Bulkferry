import { BarChart } from "@/components/arc/bar-chart/bar-chart";
import { LineChart } from "@/components/arc/line-chart/line-chart";
import { MetricCard } from "@/components/arc/metric-card/metric-card";
import { bytes, t } from "@/lang";
import { GB } from "~/parts";
import styles from "./charts.module.css";

type Day = { key: string; label: string; uploads: number; received: number; downloads: number; stored: number };

/** Weeks as one bar if there are too many days to tell apart */
function grouped(days: Day[], value: (day: Day) => number) {
  const size = days.length > 100 ? 14 : days.length > 40 ? 7 : 1;
  const bars = [];
  for (let end = days.length; end > 0; end -= size) {
    const some = days.slice(Math.max(0, end - size), end);
    const label = some.length > 1 ? `${some[0].label} to ${some[some.length - 1].label}` : some[0].label;
    bars.unshift({ key: some[some.length - 1].key, label, value: some.reduce((sum, day) => sum + value(day), 0) });
  }
  return bars;
}

export default function Charts({ days }: { days: Day[] }) {
  const sum = (value: (day: Day) => number) => days.reduce((all, day) => all + value(day), 0);
  const period = `${days[0].label} to ${days[days.length - 1].label}`;
  const context = t("stats.context", { n: days.length });
  const sizes = { received: sum((day) => day.received), stored: days[days.length - 1].stored };
  const split = (size: number) => {
    const [value, unit] = bytes(size).split(" ");
    return { value: Number(value.replaceAll(",", "")), suffix: `\u00a0${unit}` };
  };
  const mark = (i: number) => (i % Math.ceil(days.length / 5) === 0 ? days[i].label : undefined);
  return (
    <>
      <div className={styles.numbers}>
        <MetricCard label={t("stats.uploads")} value={sum((day) => day.uploads)} context={context} />
        <MetricCard label={t("stats.received")} {...split(sizes.received)} context={context} />
        <MetricCard label={t("stats.downloads")} value={sum((day) => day.downloads)} context={context} />
        <MetricCard label={t("stats.stored")} {...split(sizes.stored)} context={t("stats.now")} />
      </div>
      <div className={styles.chart}>
        <h2>{t("stats.stored")}</h2>
        <LineChart
          label={t("stats.stored")}
          series={[{ key: "stored", label: t("stats.stored") }]}
          data={days.map((day, i) => ({ key: day.key, label: day.label, axisLabel: mark(i), values: { stored: day.stored / GB } }))}
          formatValue={(value) => bytes(value * GB)}
          formatTick={(value) => bytes(value * GB)}
          categoryLabel={t("stats.day")}
          curve="linear"
        />
      </div>
      {(["uploads", "downloads"] as const).map((what) => (
        <div key={what} className={styles.chart}>
          <h2>{t(`stats.${what}`)}</h2>
          <BarChart
            label={t(`stats.${what}`)}
            period={period}
            data={grouped(days, (day) => day[what])}
            averageLabel={t(days.length > 40 ? "stats.averageBar" : "stats.average")}
            valueLabel={t(`stats.${what}`)}
            categoryLabel={t("stats.day")}
            height={140}
          />
        </div>
      ))}
    </>
  );
}
