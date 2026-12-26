import { en } from "./en";

export type Key = keyof typeof en;
type Counted = Key extends infer K ? (K extends `count.${infer Name}.other` ? Name : never) : never;

const language = "en";
const texts: Record<Key, string> = en;
const plural = new Intl.PluralRules(language);

export function t(key: Key, values: Record<string, string | number> = {}): string {
  return texts[key].replace(/\{(\w+)\}/g, (whole, name: string) => String(values[name] ?? whole));
}

export const has = (key: string): key is Key => key in texts;

/** "1 file", "12 files" */
export function count(what: Counted, n: number): string {
  return t(`count.${what}.${plural.select(n) === "one" ? "one" : "other"}`, { n: number(n) });
}

const time = (unit: "seconds" | "minutes" | "hours" | "days", n: number) =>
  t(`time.${unit}.${plural.select(n) === "one" ? "one" : "other"}`, { n: number(n) });

export const number = (n: number, digits = 0) =>
  n.toLocaleString(language, { maximumFractionDigits: digits, minimumFractionDigits: digits });

/** Decimal units, like the systems of phones and the labels of disks. */
export function bytes(size: number): string {
  let value = size;
  for (const unit of ["bytes", "KB", "MB", "GB"]) {
    if (value < 1000) return `${number(value, unit === "bytes" || value >= 100 ? 0 : 1)} ${unit}`;
    value /= 1000;
  }
  return `${number(value, 1)} TB`;
}

/** Rounded, because an exact number would be a false promise. */
export function duration(ms: number): string {
  const seconds = Math.max(1, Math.round(ms / 1000));
  if (seconds < 55) return time("seconds", seconds < 10 ? seconds : Math.ceil(seconds / 5) * 5);
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return time("minutes", Math.max(1, minutes));
  const hours = Math.round(minutes / 60);
  return hours < 48 ? time("hours", hours) : time("days", Math.round(hours / 24));
}

/** For a choice, so exact: "1 day", not "24 hours" */
export function span(ms: number): string {
  const day = 86_400_000;
  return ms % day === 0 ? time("days", ms / day) : duration(ms);
}

export function date(ms: number, withTime = true): string {
  const at = new Date(ms);
  return at.toLocaleString(language, {
    day: "numeric",
    month: "short",
    year: at.getFullYear() === new Date().getFullYear() ? undefined : "numeric",
    ...(withTime && { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }),
  });
}
