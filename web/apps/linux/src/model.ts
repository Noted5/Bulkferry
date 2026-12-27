// What the window knows, and what happens when somebody does something. The same as window.rs of the Windows app.

import { useSyncExternalStore } from "react";
import { flushSync } from "react-dom";
import { type Command, type Item, type Kind, type Past, type Place, type Push, type Settings, type Show, type Start, type State, system } from "./agent";
import { type LinkForm, lifetime, newForm, week } from "./form";
import { isOver, lost, parseLimit, password, showLimit, split } from "./words";

export type Screen =
  | { at: "welcome" | "home" | "send" | "nearby" | "address" | "link" | "servers" | "links" | "inboxes" | "newInbox" | "write" | "guest" | "history" }
  | { at: "settings" | "profile" | "receiving" | "kinds" | "sending" | "sounds" | "notifications" | "devices" | "general" }
  | { at: "server" | "offer" | "transfer" | "files" | "text" | "device"; id: string }
  /** `instead`: the server that the new one takes the place of */
  | { at: "connect"; instead: string | null }
  | { at: "myLink" | "extend" | "inbox"; server: string; id: string }
  | { at: "past"; index: number };
type At = Screen["at"];

/** How many steps a screen lies behind the first one */
const DEPTH: Partial<Record<At, number>> = {
  welcome: 0, home: 1, nearby: 3, link: 3, servers: 3, myLink: 3, newInbox: 3, inbox: 3, past: 3, files: 3, profile: 3,
  receiving: 3, sending: 3, sounds: 3, notifications: 3, devices: 3, general: 3, address: 4, kinds: 4, device: 4,
  server: 4, extend: 4, connect: 5,
};
const depth = (screen: Screen) => DEPTH[screen.at] ?? 2;
/** Opens from the main screen like something that pops up. The settings are a place of their own, beside it. */
const popsUp = (screen: Screen) => depth(screen) === 2 && screen.at !== "settings";
/** Shows something that only the servers know */
const needsLinks = (screen: Screen) => ["links", "myLink", "extend", "inboxes", "newInbox", "inbox"].includes(screen.at);
export const keyOf = (screen: Screen) => JSON.stringify(screen);
const same = (a: Screen, b: Screen) => keyOf(a) === keyOf(b);

/** Speed limits to choose from, in bytes per second */
export const LIMITS = [2_000_000, 10_000_000, 50_000_000];

export type Model = {
  agent: State;
  /** How others start BulkShare on this computer */
  program: string;
  screen: Screen;
  items: Item[];
  zip: boolean;
  /** Somebody from the first screen gets the next files. */
  to: string | null;
  /** The text to send, instead of files */
  words: string | null;
  /** People who all get it. Null while a click on one is enough */
  several: string[] | null;
  /** Newest first */
  past: Past[];
  /** The field for an own speed limit is open. */
  ownLimit: boolean;
  /** Files are held over the window. */
  hover: boolean;
  field: string;
  code: string;
  form: LinkForm;
  /** The ID of the server that gets the new link */
  linkServer: string;
  /** What went wrong or worked last, in words */
  notice: string | null;
  /** The agent is working on the last request. */
  busy: boolean;
  /** Files of the current offer that are not wanted */
  without: number[];
  replace: boolean;
  /** The offer that this window has answered itself */
  answered: string | null;
  /** Nobody here asked for this page. Then no key may press its main button by accident. */
  unasked: boolean;
  /** The second question before something is deleted */
  expanded: boolean;
  /** The page has been there for a moment. */
  settled: boolean;
  /** Counts changes of the own picture */
  pictures: number;
};

let model: Model;
const listeners = new Set<() => void>();
/** The old page is about to be kept as a picture, so it must not change any more. */
let turning = false;
/** The window itself just opens, which is enough movement. */
let opening = true;

const emit = () => listeners.forEach((listener) => listener());
function set(change: Partial<Model>) {
  model = { ...model, ...change };
  if (!turning) emit();
}

export const useModel = () =>
  useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => model,
  );

const still = matchMedia("(prefers-reduced-motion: reduce)");
const dark = matchMedia("(prefers-color-scheme: dark)");

/** Moves to another page. The browser keeps the old one visible until the new one covers it, so the window is never empty. */
function turn(from: Screen, to: Screen) {
  if (opening || !document.startViewTransition || still.matches || document.hidden) return emit();
  const way = from.at === "home" && popsUp(to) ? "pop" : to.at === "home" && popsUp(from) ? "close" : depth(to) >= depth(from) ? "deeper" : "back";
  turning = true;
  const update = () => {
    turning = false;
    flushSync(emit);
  };
  // Older versions of WebKit do not know the kinds of movement. Then a page only fades in.
  const root = document.documentElement;
  root.dataset.way = way;
  const done = document.startViewTransition(update).finished;
  done.catch(() => {}).finally(() => {
    if (root.dataset.way === way) delete root.dataset.way;
  });
}

/** The theme that the title bar has */
let painted: Settings["theme"] = "system";
function paint() {
  const { theme } = model.agent.settings;
  document.documentElement.dataset.theme = theme === "system" ? (dark.matches ? "dark" : "light") : theme;
  if (theme !== painted) void system.theme(theme === "system" ? null : theme === "dark");
  painted = theme;
}

export const serverBy = (id: string) => model.agent.servers.find((server) => server.id === id);
export const offerOf = ({ agent, screen }: Model) => (screen.at === "offer" ? agent.offers.find((offer) => offer.id === screen.id) : undefined);
export const transferOf = ({ agent, screen }: Model) =>
  screen.at === "transfer" || screen.at === "files" ? agent.transfers.find((transfer) => transfer.id === screen.id) : undefined;
export const canZip = ({ items }: Model) => items.length > 1 || items.some((item) => item.kind === "folder");

/** The server whose rules count for the time on this screen. A link for receiving may stay open for ever. */
export function limits({ screen, linkServer, agent }: Model) {
  if (screen.at === "newInbox") return undefined;
  const id = screen.at === "extend" ? screen.server : linkServer;
  return agent.servers.find((server) => server.id === id);
}

/** The one from the last time, otherwise one that answers */
function usualServer(): string {
  const { servers, settings } = model.agent;
  const found = serverBy(settings.link_server) ?? servers.find((server) => lost(server.way) === undefined) ?? servers[0];
  return found?.id ?? "";
}

/** Asks the agent, and says what went wrong. Returns false then. */
async function ask(command: Command): Promise<string | null | false> {
  try {
    return await system.ask(command);
  } catch (problem) {
    set({ notice: String(problem) });
    return false;
  }
}
const tell = (command: Command) => void ask(command);

/** Does something that changes this page. If the person is somewhere else by then, they stay there. */
export async function act(command: Command, after?: (id: string | null) => void, elsewhere?: (id: string | null) => void) {
  const from = model.screen;
  set({ busy: true, notice: null });
  try {
    const id = await system.ask(command);
    if (!same(from, model.screen)) return elsewhere?.(id);
    set({ busy: false });
    after?.(id);
  } catch (problem) {
    set({ answered: null });
    if (same(from, model.screen)) set({ busy: false });
    if (model.screen.at === "offer" && !offerOf(model)) next();
    set({ notice: String(problem) });
  }
}

/** The same without waiting: the news of the agent show what has changed. */
export function now(command: Command) {
  set({ notice: null });
  tell(command);
}
export const say = (notice: string) => set({ notice });

/**
 * The agent does not have to announce what is on screen. A window without the keyboard may lie behind others, and the
 * desktop does not tell. Then the notification has to stay.
 */
function tellViewing(screen: Screen) {
  const about = "id" in screen && ["offer", "transfer", "files", "text"].includes(screen.at);
  tell({ Viewing: about && document.hasFocus() ? screen.id : null });
}

let settling: ReturnType<typeof setTimeout>;

export function go(screen: Screen, unasked = false) {
  const { settings, devices } = model.agent;
  const change: Partial<Model> = { unasked, code: "", notice: null, expanded: false, ownLimit: false };
  // Somebody else interrupts. What was written so far comes back afterwards.
  if (model.screen.at === "write" && screen.at === "offer") change.words = model.field;
  change.field = "";
  if (screen.at === "profile") change.field = settings.name;
  if (screen.at === "device") change.field = devices.find((known) => known.id === screen.id)?.name ?? "";
  // Back from the list of people, the text is still there.
  if (screen.at === "write") [change.field, change.words] = [model.words ?? "", null];
  if (screen.at === "connect" && screen.instead) change.field = serverBy(screen.instead)?.address ?? "";
  if (screen.at === "sending" && settings.speed_limit !== null) {
    change.ownLimit = !LIMITS.includes(settings.speed_limit);
    change.field = showLimit(settings.speed_limit);
  }
  if (screen.at === "offer") Object.assign(change, { replace: false, answered: null, without: [] });
  if (screen.at === "link" || screen.at === "newInbox" || screen.at === "extend") {
    change.linkServer = usualServer();
    const server = screen.at === "extend" ? screen.server : change.linkServer;
    change.form = screen.at === "newInbox" ? week() : newForm(serverBy(server));
  }
  if (screen.at === "history") {
    system.past().then((past) => set({ past: past.reverse() }), () => {});
  }
  tellViewing(screen);
  if (needsLinks(screen) !== needsLinks(model.screen)) tell({ Links: needsLinks(screen) });
  const from = model.screen;
  if (same(from, screen)) return set(change);
  clearTimeout(settling);
  settling = setTimeout(() => set({ settled: true }), 450);
  model = { ...model, ...change, screen, busy: false, settled: false };
  turn(from, screen);
}

/** Where "Back" leads */
export function backFrom({ screen, words, items, agent }: Model): Screen | null {
  switch (screen.at) {
    case "welcome": case "home": case "offer": return null;
    case "past": return { at: "history" };
    case "files": return { at: "transfer", id: screen.id };
    case "nearby": return { at: words === null ? "send" : "write" };
    case "link": return { at: "send" };
    case "connect": case "server": {
      if (screen.at === "connect" && items.length) return { at: "send" };
      if (screen.at === "connect" && screen.instead) return { at: "server", id: screen.instead };
      if (agent.servers.length > 1) return { at: "servers" };
      return screen.at === "connect" && agent.servers[0] ? { at: "server", id: agent.servers[0].id } : { at: "settings" };
    }
    case "myLink": return { at: "links" };
    case "extend": return { ...screen, at: "myLink" };
    case "newInbox": case "inbox": return { at: "inboxes" };
    case "kinds": return { at: "receiving" };
    case "address": return { at: "nearby" };
    case "device": return { at: "devices" };
    case "servers": case "profile": case "receiving": case "sending": case "sounds": case "notifications": case "devices": case "general":
      return { at: "settings" };
    default: return { at: "home" };
  }
}

/** Forgets the selection. */
const clear = () => set({ items: [], zip: false, to: null, words: null, several: null });

export function back() {
  const screen = backFrom(model);
  if (!screen) return;
  // The page is only there while somebody can see its code.
  if (model.screen.at === "guest") tell({ Invite: null });
  if (screen.at === "home") clear();
  set({ several: null });
  go(screen);
}

/** After an offer: the next one, then what the person did before */
function next() {
  const offer = model.agent.offers.find((offer) => offer.id !== model.answered);
  go(offer ? { at: "offer", id: offer.id } : { at: model.items.length ? "send" : model.words === null ? "home" : "write" }, true);
}

/** The transfer on screen has just been asked for. Otherwise it is one from long ago. */
export const aboutToStart = ({ screen, answered, settled }: Model) => (screen.at === "transfer" && answered === screen.id) || !settled;

function news(agent: State) {
  const running = () => {
    const transfer = transferOf(model);
    return transfer !== undefined && !isOver(transfer.stage);
  };
  const before = running();
  set({ agent });
  paint();
  const transfer = transferOf(model);
  if (before && !running()) {
    const ready = transfer?.link && transfer.stage === "Done";
    set({ notice: ready ? "The link is copied. Paste it wherever you want" : null });
  }
  const { screen } = model;
  // Otherwise the answer of the agent says how it goes on.
  if (screen.at === "offer" && !offerOf(model) && model.answered !== screen.id) {
    void system.onTop(false);
    next();
    set({ notice: "The offer is gone. The sender took it back, or it was open for too long" });
  }
}

/** Does what the agent wants to see. */
async function show(what: Show, place: Place) {
  void system.onTop(place === "Quiet");
  tell("Shown");
  if (model.screen.at === "welcome") {
    if (typeof what === "object" && "Send" in what) await collect(what.Send);
    return;
  }
  if (what === "Settings") return go({ at: "settings" });
  if (what === "Links") return go({ at: "links" });
  if (what === "Update") return go({ at: "general" });
  // Whatever is open stays, it only comes to the front.
  if (what === "Home") return;
  if ("Send" in what) {
    if (!["send", "nearby", "address", "link", "connect"].includes(model.screen.at)) clear();
    await add(what.Send);
  } else if ("Text" in what) {
    clear();
    set({ words: what.Text });
    go({ at: "write" });
  } else if ("Offer" in what) {
    // A click meant for one offer must not answer another. The new one waits as a notification.
    if (place !== "Quiet" || !offerOf(model)) go({ at: "offer", id: what.Offer }, place === "Quiet");
  } else if (what.Transfer === null) go({ at: "home" });
  else go({ at: what.Transfer.startsWith("text-") ? "text" : "transfer", id: what.Transfer });
}

/** Files chosen while the code is on screen are for the phone. A new page would throw out one that is connected. */
export function addHere(paths: string[]) {
  if (!paths.length || model.screen.at === "welcome") return;
  if (model.screen.at === "guest" && model.agent.guest?.browser === null) invite(paths);
  else void add(paths);
}

/** Adds files and goes to the list. */
async function add(paths: string[]) {
  if (model.words !== null || model.screen.at === "write") clear();
  set({ notice: null });
  await collect(paths);
  if (offerOf(model)) set({ notice: "Answer this first. Your files are kept until then" });
  else if (model.items.length && model.screen.at !== "send") {
    const { notice } = model;
    go({ at: "send" });
    set({ notice });
  }
}

async function collect(paths: string[]) {
  const known = new Set(model.items.map((item) => item.path));
  const { items, problems } = await system.look([...new Set(paths)].filter((path) => !known.has(path)));
  set({ items: [...model.items, ...items], ...(problems[0] ? { notice: problems[0] } : {}) });
  for (const { path, kind } of items) {
    if (kind !== "folder") continue;
    // Counting a large folder takes a while.
    void system.measure(path).then(([size, files]) => {
      set({ items: model.items.map((item) => (item.path === path ? { ...item, size, files } : item)) });
    });
  }
}

export function removeItem(path: string) {
  set({ items: model.items.filter((item) => item.path !== path) });
  if (!model.items.length) {
    clear();
    go({ at: "home" });
  }
}

export function invite(paths = model.items.map((item) => item.path)) {
  void act({ Invite: paths }, () => go({ at: "guest" }));
}

export async function pickFiles(what: "files" | "folders", to?: string) {
  if (to) set({ to });
  const paths = await system.pick(what);
  if (paths.length) addHere(paths);
  else if (!model.items.length) set({ to: null });
}

export async function pickFolder(then: (folder: string) => void) {
  const [folder] = await system.pick("folder");
  if (folder) then(folder);
}

/** The folder for one offer, or for everything */
export function pickTarget() {
  const offer = offerOf(model);
  void pickFolder((folder) => {
    // If the offer is gone meanwhile, the agent says so, and nothing else changes.
    if (offer) now({ Folder: { offer: offer.id, folder } });
    else change({ download_dir: folder });
  });
}

/** Changes settings. They show at once, and the agent confirms them. */
export function change(some: Partial<Settings>) {
  const settings = { ...model.agent.settings, ...some };
  set({ agent: { ...model.agent, settings } });
  paint();
  now({ Save: settings });
}
export const ownFolder = (kind: Kind, folder?: string) => {
  const { [kind]: _, ...others } = model.agent.settings.kind_folders;
  change({ kind_folders: folder ? { ...others, [kind]: folder } : others });
};

let typing: ReturnType<typeof setTimeout>;

/** An own speed limit counts when somebody stops typing. */
export function typeLimit(field: string) {
  set({ field });
  clearTimeout(typing);
  typing = setTimeout(saveLimit, 900);
}
export function saveLimit() {
  clearTimeout(typing);
  if (model.screen.at !== "sending" || !model.ownLimit || !model.field.trim()) return;
  const speed_limit = parseLimit(model.field);
  if (speed_limit === null) set({ notice: "Enter a number between 0.1 and 10,000" });
  else if (speed_limit === model.agent.settings.speed_limit) set({ notice: null });
  else change({ speed_limit });
}
export function chooseLimit(speed_limit: number | null | "own") {
  clearTimeout(typing);
  if (speed_limit === "own") {
    const { speed_limit: old } = model.agent.settings;
    return set({ ownLimit: true, field: old === null ? "" : showLimit(old) });
  }
  set({ ownLimit: false });
  change({ speed_limit });
}

/** The sound comes with the new volume, as soon as the slider rests. */
export function setVolume(volume: number) {
  const settings = { ...model.agent.settings, volume };
  set({ agent: { ...model.agent, settings } });
  clearTimeout(typing);
  typing = setTimeout(async () => {
    if ((await ask({ Save: model.agent.settings })) !== false) tell({ Play: "received" });
  }, 300);
}

export function type(field: string) {
  const both = model.screen.at === "connect" ? split(field) : null;
  set(both ? { field: both[0], code: both[1] } : { field });
}
export const edit = (some: Partial<Model>) => set(some);
export const editForm = (form: LinkForm) => set({ form });
export const lock = (on: boolean) => set({ form: { ...model.form, locked: on }, field: on && !model.field ? password() : model.field });
export function chooseServer(linkServer: string) {
  // Every server has its own usual time.
  const { locked, encrypted } = model.form;
  set({ linkServer, form: { ...newForm(serverBy(linkServer)), locked, encrypted } });
}

export function toggleSeveral() {
  set({ several: model.several ? null : [] });
}
export function choosePerson(id: string) {
  const several = model.several ?? [];
  set({ several: several.includes(id) ? several.filter((other) => other !== id) : [...several, id] });
}

/** Go on with the text that was written. */
export function sendWords() {
  const words = model.field.trimEnd();
  go({ at: "nearby" });
  set({ words });
}
export async function paste() {
  const text = await system.pasted();
  if (text) set({ field: model.field + text });
}
export async function copy(text: string) {
  set({ notice: (await ask({ Copy: text })) === false ? "This cannot be copied right now" : "Copied" });
}

/** The files or the text, to everybody in the list */
export function sendTo(to: string[]) {
  if (model.busy) return;
  if (model.words !== null) {
    const told = () => {
      clear();
      go({ at: "home" });
      set({ notice: "The text was sent" });
    };
    const elsewhere = () => {
      if (model.words !== null) clear();
      set({ notice: "The text was sent" });
    };
    return void act({ Text: { to, body: model.words } }, told, elsewhere);
  }
  void act({ Send: { to, paths: model.items.map((item) => item.path), zip: model.zip && canZip(model) } }, sent, clear);
}
function sent(id: string | null) {
  const one = (model.several?.length ?? 1) === 1;
  clear();
  go(id && one ? { at: "transfer", id } : { at: "home" });
}
export function sendAgain(entry: Past, to: string) {
  void act({ Send: { to: [to], paths: entry.sources, zip: entry.zip } }, sent, clear);
}
/** Puts the files of an old transfer into the list. */
export async function again(entry: Past) {
  clear();
  await add(entry.sources);
  set({ zip: entry.zip });
}

export function want(ids: number[], wanted: boolean) {
  const others = model.without.filter((id) => !ids.includes(id));
  set({ without: wanted ? others : [...others, ...ids] });
}
export function accept() {
  const offer = offerOf(model);
  if (!offer) return;
  const files = model.without.length ? offer.files.map((file) => file.id).filter((id) => !model.without.includes(id)) : null;
  const replace = model.agent.settings.existing === "ask" ? model.replace : null;
  set({ answered: offer.id });
  void system.onTop(false);
  void act({ Accept: { offer: offer.id, files, replace } }, () => go({ at: "transfer", id: offer.id }));
}
export function decline(id: string) {
  set({ answered: id });
  void system.onTop(false);
  void act({ Decline: id }, next);
}

/** The main action of a screen with a text field */
export function enter() {
  const { screen, field, busy, agent, form } = model;
  const text = field.trim();
  if (busy) return;
  switch (screen.at) {
    case "welcome": {
      const settings = { ...agent.settings, welcomed: true, anonymous: !text, name: text || agent.settings.name };
      return void act({ Save: settings }, () => go({ at: model.items.length ? "send" : "home" }));
    }
    case "profile":
      return void act({ Save: { ...agent.settings, name: text } }, () => say("Saved"));
    case "device":
      return void act({ Rename: { device: screen.id, name: text } }, () => say("Saved"));
    case "address":
      return void (text && act({ Find: text }, () => go({ at: "nearby" })));
    case "link": {
      const { time, problem } = lifetime(form, limits(model));
      if (problem !== undefined) return;
      const share = {
        server: model.linkServer,
        paths: model.items.map((item) => item.path),
        zip: model.zip && canZip(model),
        encrypt: form.encrypted && !!limits(model)?.encrypted,
        password: form.locked ? text : null,
        lifetime: time,
      };
      return void act({ Share: share }, sent, clear);
    }
    case "connect": {
      const code = model.code.trim();
      if (!text || !code) return;
      return void act({ Connect: { address: text, code, instead: screen.instead } }, (id) => {
        if (model.items.length) return go({ at: "link" });
        go(id ? { at: "server", id } : { at: "settings" });
        say("Connected. You can make links now");
      });
    }
    case "newInbox": {
      const { time, problem } = lifetime(form);
      if (!text || problem !== undefined) return;
      const server = model.linkServer;
      return void act({ OpenInbox: { server, title: text, lifetime: time } }, (id) => go(id ? { at: "inbox", server, id } : { at: "inboxes" }));
    }
    case "extend": {
      const { time, problem } = lifetime(form, limits(model));
      if (problem !== undefined) return;
      const { server, id } = screen;
      return void act({ Change: { server, link: id, what: { Extend: time } } }, () => go({ at: "myLink", server, id }));
    }
  }
}

/** A square of at most 256 pixels and 64 KB, which is all that others get */
export async function choosePicture() {
  const bytes = await system.pickPicture().catch(() => new ArrayBuffer(0));
  if (!bytes.byteLength) return;
  try {
    const picture = await createImageBitmap(new Blob([bytes]));
    const side = Math.min(picture.width, picture.height);
    for (const size of [256, 192, 128, 96]) {
      const canvas = Object.assign(document.createElement("canvas"), { width: size, height: size });
      const paper = canvas.getContext("2d")!;
      paper.fillStyle = "white";
      paper.fillRect(0, 0, size, size);
      paper.imageSmoothingQuality = "high";
      paper.drawImage(picture, (picture.width - side) / 2, (picture.height - side) / 2, side, side, 0, 0, size, size);
      const jpeg = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/jpeg", 0.88));
      if (!jpeg || jpeg.size > 64 << 10) continue;
      await system.savePicture(new Uint8Array(await jpeg.arrayBuffer()));
      if ((await ask("Picture")) !== false) set({ pictures: model.pictures + 1, notice: null });
      return;
    }
    throw new Error("too large");
  } catch {
    set({ notice: "This picture cannot be used. Choose another one" });
  }
}
export async function removePicture() {
  await system.removePicture();
  await ask("Picture");
  set({ pictures: model.pictures + 1 });
}

function hear(push: Push | null) {
  // The agent has ended, and the program closes this window.
  if (!push) return;
  if ("State" in push) news(push.State);
  else void show(...push.Show);
}

/** Begins with what the agent has said already, so the first page is the right one. */
export async function begin() {
  const waiting: (Push | null)[] = [];
  let ready = false;
  const { state, show: first, place, program }: Start = await system.start((push) => (ready ? hear(push) : waiting.push(push)));
  model = {
    agent: state, program, screen: { at: state.settings.welcomed ? "home" : "welcome" }, items: [], zip: false, to: null, words: null,
    several: null, past: [], ownLimit: false, hover: false, field: "", code: "", form: newForm(), linkServer: "", notice: null, busy: false,
    without: [], replace: false, answered: null, unasked: false, expanded: false, settled: true, pictures: 0,
  };
  paint();
  dark.addEventListener("change", paint);
  for (const event of ["focus", "blur"]) addEventListener(event, () => tellViewing(model.screen));
  await show(first, place);
  [ready, opening] = [true, false];
  waiting.forEach(hear);
}

/** Files that are held over the window, and dropped on it. The program tells about them, because a page gets no paths. */
export function dragged(event: { over: boolean } | { paths: string[] }) {
  if ("over" in event) return set({ hover: event.over });
  set({ hover: false });
  addHere(event.paths);
}
