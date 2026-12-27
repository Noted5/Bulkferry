// How a new link should be. The password stands in the text field of the screen.

import type { Server } from "./agent";
import { count } from "./words";

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const LIFETIMES = [
  { label: "1 hour", time: HOUR },
  { label: "1 day", time: DAY },
  { label: "7 days", time: 7 * DAY },
  { label: "30 days", time: 30 * DAY },
];

export type LinkForm = {
  locked: boolean;
  /** Only counts if the server takes such links */
  encrypted: boolean;
  /** Milliseconds. Null for a link without an end */
  lifetime: number | null;
  /** Typed days, if none of the usual times fits */
  days: string | null;
};

const showDays = (time: number) => String(Math.round((time / DAY) * 100) / 100);

export const usual = (server?: Server) => LIFETIMES.filter(({ time }) => time <= (server?.max_lifetime ?? Number.POSITIVE_INFINITY));

/** What the server usually does */
export function newForm(server?: Server): LinkForm {
  const lifetime = server?.default_lifetime ?? null;
  const known = LIFETIMES.some(({ time }) => time === lifetime);
  return { locked: false, encrypted: false, lifetime, days: known ? null : lifetime === null ? "" : showDays(lifetime) };
}

export const week = (): LinkForm => ({ locked: false, encrypted: false, lifetime: 7 * DAY, days: null });

export function choose(form: LinkForm, chosen: string, server?: Server): LinkForm {
  const found = usual(server).find(({ label }) => label === chosen);
  return found ? { ...form, lifetime: found.time, days: null } : { ...form, days: form.lifetime === null ? "" : showDays(form.lifetime) };
}

export const chosen = (form: LinkForm, server?: Server) =>
  (form.days === null && usual(server).find(({ time }) => time === form.lifetime)?.label) || "Other";

function words(time: number): string {
  if (time < HOUR) return count(Math.floor(time / 60_000), "minute", "minutes");
  if (time < DAY) return count(Math.floor(time / HOUR), "hour", "hours");
  return time % DAY === 0 ? count(time / DAY, "day", "days") : `${showDays(time)} days`;
}

/** The time in milliseconds, or what is wrong with it */
export function lifetime(form: LinkForm, server?: Server): { time: number | null; problem?: undefined } | { problem: string; time?: undefined } {
  let time = form.lifetime;
  if (form.days !== null) {
    const typed = form.days.trim().replace(",", ".");
    const days = Number(typed);
    if (typed !== "" && !(days >= 0.001 && days <= 36_500)) return { problem: "Enter a number of days, such as 14" };
    time = typed === "" ? null : Math.floor(days * DAY);
  }
  const most = server?.max_lifetime ?? null;
  if (most !== null && (time === null || time > most)) return { problem: `Links on this server work for at most ${words(most)}` };
  return { time };
}
