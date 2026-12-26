import { lazy, Suspense, useState } from "react";
import { explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { bytes, count, date, t } from "@/lang";
import { useLoad } from "@/use";

type Day = { day: number; uploads: number; received: number; downloads: number; stored: number };
type Statistics = { today: number; days: Day[]; doubles: { path: string; size: number; copies: number; links: number }[] };

const RANGES = [7, 30, 90, 365];
const MS = 86_400_000;

// Charts are large, and most visits to the settings do not need them.
const Charts = lazy(() => import("./charts"));

/** Every day of the range, also those without any news. What is stored stays the same until it changes. */
function fill({ today, days }: Statistics, range: number): Day[] {
  const known = new Map(days.map((day) => [day.day, day]));
  const first = today - range + 1;
  let stored = days.findLast((day) => day.day < first)?.stored ?? 0;
  return Array.from({ length: range }, (_, i) => {
    const day = known.get(first + i) ?? { day: first + i, uploads: 0, received: 0, downloads: 0, stored };
    stored = day.stored;
    return day;
  });
}

export function StatisticsSection() {
  const [range, setRange] = useState(30);
  const statistics = useLoad<Statistics>("/admin/statistics");
  if (statistics.error) return <Alert tone="danger" title={explain(statistics.error)} />;
  if (!statistics.data) return <Skeleton label={t("common.loading")} lines={10} />;
  const days = fill(statistics.data, range).map((day) => ({ ...day, key: String(day.day), label: date(day.day * MS, false) }));
  const { doubles } = statistics.data;
  return (
    <div className="sections">
      <div className="section">
        <SegmentedControl
          fullWidth
          label={t("stats.range")}
          value={String(range)}
          onValueChange={(value) => setRange(Number(value))}
          options={RANGES.map((n) => ({ value: String(n), label: t("stats.days", { n }) }))}
        />
        <Suspense fallback={<Skeleton label={t("common.loading")} lines={10} />}>
          <Charts days={days} />
        </Suspense>
      </div>
      <section className="section" aria-labelledby="doubles">
        <div className="lines">
          <h2 id="doubles">{t("stats.doubles")}</h2>
          <p className="quiet">{doubles.length ? t("stats.doublesHint") : t("stats.doublesNone")}</p>
        </div>
        {doubles.length > 0 && (
          <ul className="group">
            {doubles.map((file) => (
              <li key={`${file.path} ${file.size}`} className="row">
                <span className="cut">{file.path}</span>
                <span className="quiet numbers">
                  {t("stats.double", { n: file.copies, size: bytes(file.size) })}, {count("links", file.links)}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
