import { type ReactNode, useState } from "react";
import { Input } from "@/components/arc/input/input";
import { NumberField } from "@/components/arc/number-field/number-field";
import { Select } from "@/components/arc/select/select";
import { span, t } from "@/lang";

export const HOUR = 3_600_000;
export const DAY = 24 * HOUR;
export const GB = 1_000_000_000;

const smallest = (...limits: (number | null | undefined)[]) => {
  const real = limits.filter((limit) => limit != null);
  return real.length ? Math.min(...real) : null;
};
export { smallest };

type LifetimeProps = {
  label: string;
  value: number | null;
  onChange: (value: number | null) => void;
  max?: number | null;
  /** Always offered, for example what is set now */
  usual?: number | null;
  foreverLabel?: string;
};

/** How long a link works. `null` means without an end. */
export function Lifetime({ label, value, onChange, max = null, usual, foreverLabel = t("upload.lifetimeForever") }: LifetimeProps) {
  const [custom, setCustom] = useState(false);
  const times = [...new Set([HOUR, DAY, 7 * DAY, 30 * DAY, ...(usual ? [usual] : []), ...(max ? [max] : []), ...(value ? [value] : [])])]
    .filter((time) => max === null || time <= max)
    .sort((a, b) => a - b);
  const options = [
    ...times.map((time) => ({ value: String(time), label: span(time) })),
    ...(max === null ? [{ value: "forever", label: foreverLabel }] : []),
    { value: "custom", label: t("upload.lifetimeCustom") },
  ];
  return (
    <>
      <Select
        label={label}
        value={custom ? "custom" : value === null ? "forever" : String(value)}
        options={options}
        onValueChange={(chosen) => {
          setCustom(chosen === "custom");
          if (chosen === "custom") onChange(Math.max(DAY, Math.round((value ?? 7 * DAY) / DAY) * DAY));
          else onChange(chosen === "forever" ? null : Number(chosen));
        }}
      />
      {custom && (
        <NumberField
          label={t("upload.lifetimeDays")}
          min={1}
          max={max === null ? 3650 : Math.max(1, Math.floor(max / DAY))}
          value={Math.round((value ?? DAY) / DAY)}
          onValueChange={(days) => onChange(days * DAY)}
        />
      )}
    </>
  );
}

/** A size in GB. Empty means no limit. */
export function SizeField({ label, description, value, onChange }: { label: string; description?: string; value: number | null; onChange: (value: number | null) => void }) {
  const [text, setText] = useState(value === null ? "" : String(value / GB));
  return (
    <Input
      label={label}
      description={description}
      inputMode="decimal"
      placeholder={t("settings.noLimit")}
      value={text}
      onChange={(event) => {
        const next = event.target.value.replace(",", ".").replace(/[^\d.]/g, "");
        setText(next);
        const size = Number.parseFloat(next);
        onChange(size > 0 ? Math.round(size * GB) : null);
      }}
    />
  );
}

/** A name with an explanation on the left, and its control on the right */
export function Row({ title, hint, stack, id, children }: { title: ReactNode; hint?: ReactNode; stack?: boolean; id?: string; children?: ReactNode }) {
  return (
    <div className="row" data-stack={stack || undefined}>
      <div className="lines">
        <span id={id}>{title}</span>
        {hint && <span className="quiet small wrap">{hint}</span>}
      </div>
      {children}
    </div>
  );
}
