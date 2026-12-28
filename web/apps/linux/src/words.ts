// Numbers and times in words, the same as in crates/bf-core/src/text.rs

import type { End, Kind, Life, Person, Server, Speed, Stage, Transfer, Way } from "./agent";

export function size(bytes: number): string {
  let value = bytes;
  for (const unit of ["B", "KB", "MB", "GB"]) {
    if (value < 999.5) return unit === "B" ? `${bytes} B` : `${value.toFixed(1)} ${unit}`;
    value /= 1000;
  }
  return `${value.toFixed(2)} TB`;
}

export const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
export const files = (n: number) => count(n, "file", "files");

export function timeLeft(seconds: number): string {
  if (seconds < 5) return "a few seconds left";
  if (seconds < 55) return `${Math.ceil(seconds / 5) * 5} seconds left`;
  if (seconds < 3300) return `${count(Math.ceil(seconds / 60), "minute", "minutes")} left`;
  if (seconds < 86400) return `${count(Math.ceil(seconds / 3600), "hour", "hours")} left`;
  return "more than a day left";
}

const clock = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
const day = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long" });
const longDay = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", year: "numeric" });

/** How many midnights lie between now and then */
function days(time: Date): number {
  const start = (date: Date) => Date.UTC(date.getFullYear(), date.getMonth(), date.getDate());
  return (start(time) - start(new Date())) / 86_400_000;
}

export function when(ms: number): string {
  const time = new Date(ms);
  if (days(time) === 0) return `Today, ${clock.format(time)}`;
  if (days(time) === -1) return `Yesterday, ${clock.format(time)}`;
  return time.getFullYear() === new Date().getFullYear() ? `${day.format(time)}, ${clock.format(time)}` : longDay.format(time);
}

export function until(ms: number): string {
  const time = new Date(ms);
  if (days(time) === 0) return `today, ${clock.format(time)}`;
  if (days(time) === 1) return `tomorrow, ${clock.format(time)}`;
  return longDay.format(time);
}

/** The last part of a path */
export const last = (path: string) => path.replace(/\/+$/, "").split("/").pop() || path;

export const system = (os: string) => ({ windows: "Windows PC", macos: "Mac", linux: "Linux PC", "": "Computer" })[os] ?? os;

export function about(person: Person): string {
  const device = system(person.os);
  if (person.guest) return `${device}, in a browser`;
  if (person.name_taken) return `${device}, not the one you know by this name`;
  return person.known ? device : `${device}, new`;
}

export const KINDS: [Kind, string][] = [
  ["picture", "Pictures"],
  ["video", "Videos"],
  ["audio", "Music"],
  ["document", "Documents"],
  ["archive", "Archives"],
  ["program", "Programs"],
];
export const KIND: Record<Kind, string> = {
  folder: "Folder",
  picture: "Picture",
  video: "Video",
  audio: "Audio",
  document: "Document",
  archive: "Archive",
  program: "Program",
  other: "File",
};

export const isOver = (stage: Stage) => stage === "Done" || stage === "Cancelled" || failure(stage) !== undefined;
export const failure = (stage: Stage) => (typeof stage === "object" ? stage.Failed : undefined);
export const lost = (way: Way) => (typeof way === "object" ? way.Lost : undefined);

export function transferTitle({ link, stage, failed, receiving, other: { name } }: Transfer): string {
  if (link) {
    if (stage === "Done") return failed.length ? "Not everything is in the link" : "Your link is ready";
    if (stage === "Cancelled") return "Cancelled";
    return failure(stage) === undefined ? `Uploading to ${name}` : "There is no link";
  }
  if (stage === "Waiting") return `Waiting for ${name}`;
  if (stage === "Cancelled") return "Cancelled";
  if (stage === "Done" && failed.length) return "Not everything arrived";
  if (stage === "Done") return receiving ? `Received from ${name}` : `Sent to ${name}`;
  if (failure(stage) !== undefined) return receiving ? `Not received from ${name}` : `Not sent to ${name}`;
  return receiving ? `Receiving from ${name}` : `Sending to ${name}`;
}

const STAGES = {
  Waiting: "Starts when the device is there",
  Connecting: "Connecting",
  Asking: "Waiting for the other person to accept",
  Running: "Running",
  Paused: "The connection broke. It goes on by itself",
  Held: "Paused",
  Queued: "Waits until another one is through",
  Done: "Done",
  Cancelled: "Cancelled",
};

export function stateWords({ stage, link, other }: Transfer): string {
  if (typeof stage === "object") return stage.Failed;
  if (stage === "Paused" && link) return "The server does not answer. It goes on by itself";
  if (stage === "Connecting" && link) return "Making the link";
  if (stage === "Connecting" && other.server !== null) return "The files are on their way to the server";
  return STAGES[stage];
}

export function way(server: Server): string {
  const words = { Looking: "Connecting", Home: "Connected through your home network", Internet: "Connected through the internet" };
  return typeof server.way === "object" ? server.way.Lost : words[server.way];
}

/** An address without what every address has */
export const short = (address: string) => address.replace(/^\w+:\/\//, "").replace(/\/+$/, "");

export function lifeWords(life: Life, expires: number | null): string {
  if (life === "Over") return "It has ended";
  if (life === "Ready") return expires === null ? "Without an end" : `Until ${until(expires)}`;
  if ("Uploading" in life) return `Uploading, ${life.Uploading} %`;
  return life.Withdrawn === null ? "Withdrawn" : `Withdrawn. It can come back until ${until(life.Withdrawn)}`;
}

export const times = (n: number) => (n ? `Downloaded ${count(n, "time", "times")}` : "Not downloaded yet");

function over({ medium, speed }: End): string {
  if (medium === "Other") return "an unknown or virtual network";
  const name = medium === "Cable" ? "cable" : "Wi-Fi";
  if (!speed) return name;
  // The number that is printed on routers and cables
  return speed >= 1e9 ? `${name}, ${Math.round(speed / 1e8) / 10} Gbit/s` : `${name}, ${Math.floor(speed / 1e6)} Mbit/s`;
}

/** What the numbers mean, and what would help */
export function explain({ there, back, here, other }: Speed, name: string): string {
  const ends = `This computer uses ${over(here)}. ${name} uses ${over(other)}.`;
  const limits = [here.speed, other.speed].filter((speed) => speed > 0);
  if (here.medium === "Wifi" || other.medium === "Wifi") return `${ends} Wi-Fi is usually the limit here. A cable is faster.`;
  if (limits.length && Math.min(there, back) * 8 > Math.min(...limits) * 0.7) return `${ends} That is about as fast as this cable can be.`;
  return ends;
}

/** Easy to read aloud: no letters that look like others */
export function password(): string {
  const letters = "abcdefghijkmnpqrstuvwxyz23456789";
  const all = Array.from(crypto.getRandomValues(new Uint8Array(15)), (byte) => letters[byte % 32]).join("");
  return `${all.slice(0, 5)}-${all.slice(5, 10)}-${all.slice(10)}`;
}

/** Megabytes per second that somebody typed, in bytes. Slower would look broken, and faster is no limit. */
export function parseLimit(text: string): number | null {
  const value = text.trim() === "" ? Number.NaN : Number(text.trim().replace(",", "."));
  return value >= 0.1 && value <= 10_000 ? Math.round(value * 1e6) : null;
}
export const showLimit = (limit: number) => String(Math.round(limit / 1e4) / 100);

/** The website shows address and code next to each other, so both can be pasted at once. */
export function split(text: string): [string, string] | null {
  const [, address, code] = /^(\S+)\s+(\S+)$/.exec(text.trim()) ?? [];
  return address && code?.length === 11 && code.includes("-") ? [address, code] : null;
}
