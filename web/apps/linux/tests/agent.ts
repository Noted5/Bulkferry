// A stand-in for the program around the page and for the agent behind it

import type { Page } from "@playwright/test";
import type { Command, Item, MyLink, Offer, Past, Person, Push, Server, Settings, Show, State, Transfer } from "../src/agent";

const all = (on: boolean) => ({ incoming: on, received: on, sent: on, link_ready: on, failed: on, downloaded: on });
export const settings: Settings = {
  name: "Alex", anonymous: false, welcomed: true, online: true, port: 16979, download_dir: null, sort: "off", kind_folders: {}, existing: "keep_both",
  speed_limit: null, theme: "light", sound: true, volume: 70, sounds: all(true), notifications: all(true), quiet: true, localsend: true, link_server: "",
};
export const person = (id: string, name: string, more: Partial<Person> = {}): Person => ({
  id, name, os: "windows", known: true, trusted: false, name_taken: false, picture: null, guest: false, server: null, ...more,
});
export const sam = person("5a5a5a5a5a5a5a5a", "Sam");
const file = (id: number, path: string, size: number) => ({ id, path, size, dir: false });
export const trip = [file(1, "Trip/Day 2/film.mp4", 912_000_000), file(2, "Trip/Day 1/beach.jpg", 4_200_000), file(3, "Trip/notes.txt", 1_200)];
export const offer: Offer = { id: "offer-1", from: sam, files: trip, count: 3, total: 916_201_200, folder: "/home/alex/Downloads", free: 84e9, taken: 0, elsewhere: 0 };
export const transfer: Transfer = {
  id: "1", receiving: false, other: sam, files: trip, count: 3, bytes: 412_000_000, total: 916_201_200, speed: 96_000_000, left: 6, current: "Trip/Day 2/film.mp4",
  stage: "Running", failed: [], link: null,
};
export const server: Server = {
  id: "server-1", name: "Home", address: "https://share.example.com", way: "Home", version: "0.1.0", user: "alex", room: 420e9, uploads: true, anonymous: true,
  encrypted: true, default_lifetime: 604_800_000, max_lifetime: null, max_size: null,
};
export const link: MyLink = {
  server: "server-1", id: "abc", url: "https://share.example.com/s/abc", name: "Trip", life: "Ready", files: 3, bytes: 916_201_200, encrypted: false, password: true,
  from: null, downloads: 2, created: 0, expires: null, opens: null,
};

export type Setup = { state?: Partial<State>; settings?: Partial<Settings>; show?: Show; picked?: string[]; past?: Past[]; answers?: Record<string, string | null>; problems?: Record<string, string> };

/** What the page asked the agent for */
export type Desk = { commands: () => Promise<Command[]>; push: (push: Push) => Promise<void>; news: (change: Partial<State>) => Promise<void> };

export async function open(page: Page, { state, settings: some, show = "Home", picked = [], past = [], answers = {}, problems = {} }: Setup = {}): Promise<Desk> {
  const now: State = {
    version: "0.1.0", settings: { ...settings, ...some }, online: true, problem: null, addresses: ["192.0.2.7"], nearby: [], offers: [], transfers: [], texts: [],
    devices: [], autostart: true, menu: true, localsend_problem: null, guest: null, check: null, update: "None", servers: [], links: null, ...state,
  };
  await page.addInitScript(
    ({ now, show, picked, past, answers, problems }) => {
      const commands: unknown[] = [];
      const calls = new Map<number, (message: unknown) => void>();
      const kind = (name: string) => (!name.includes(".") ? "folder" : /jpg|png/.test(name) ? "picture" : /mp4/.test(name) ? "video" : "document");
      const look = (path: string): Item => {
        const name = path.split("/").pop()!;
        const folder = kind(name) === "folder";
        return { path, name, kind: kind(name) as Item["kind"], size: folder ? null : 2_500_000, files: 1 };
      };
      let [hear, index, count] = [0, 0, 0];
      const replies: Record<string, (args: never) => unknown> = {
        start: ({ channel }: { channel: { id: number } }) => {
          hear = channel.id;
          return { state: now, show, place: "Centre", program: "bulkferry" };
        },
        ask: ({ command }: { command: Command }) => {
          const name = typeof command === "string" ? command : Object.keys(command)[0];
          commands.push(command);
          if (problems[name]) throw problems[name];
          return answers[name] ?? null;
        },
        look: ({ paths }: { paths: string[] }) => ({ items: paths.map(look), problems: [] }),
        measure: () => [7_500_000, 3],
        pick: () => picked,
        past: () => past,
        face: () => new ArrayBuffer(0),
        pasted: () => "https://example.com/pasted",
      };
      Object.assign(window, {
        __TAURI_INTERNALS__: {
          metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
          transformCallback: (call: (message: unknown) => void) => {
            calls.set(++count, call);
            return count;
          },
          unregisterCallback: (id: number) => calls.delete(id),
          invoke: async (name: string, args: { event?: string; handler?: number }) => {
            if (name === "plugin:event|listen") {
              Object.assign(window, { [args.event!]: (payload: unknown) => calls.get(args.handler!)!({ event: args.event, id: 1, payload }) });
              return 1;
            }
            return replies[name]?.(args as never) ?? null;
          },
        },
        agentSays: (message: unknown) => calls.get(hear)!({ index: index++, message }),
        commands,
      });
    },
    { now, show, picked, past, answers, problems },
  );
  await page.goto("/");
  await page.locator("h1").waitFor();
  const push = (message: Push) => page.evaluate((message) => (window as unknown as { agentSays: (m: unknown) => void }).agentSays(message), message);
  return {
    commands: () => page.evaluate(() => (window as unknown as { commands: Command[] }).commands),
    push,
    news: (change) => push({ State: Object.assign(now, change) }),
  };
}

/** The commands with this name */
export const asked = (commands: Command[], name: string) =>
  commands.filter((command) => (typeof command === "string" ? command === name : name in command)).map((command) => (typeof command === "string" ? true : (command as Record<string, unknown>)[name]));
