// Everything about sending and receiving

import {
  Cancel01Icon, Clock01Icon, Download01Icon, Folder01Icon, Link01Icon, QrCodeIcon, RefreshIcon, Settings01Icon, TextSquareIcon,
  Upload01Icon, Wifi01Icon,
} from "@hugeicons/core-free-icons";
import type { IconSvgElement } from "@hugeicons/react";
import type { CSSProperties } from "react";
import { Button } from "@/components/arc/button/button";
import { Input } from "@/components/arc/input/input";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Textarea } from "@/components/arc/textarea/textarea";
import { Qr } from "@/parts/qr";
import type { Past as Entry, File, Item, Person, Transfer as Running } from "./agent";
import {
  aboutToStart, accept, act, again, canZip, choosePerson, copy, decline, edit, enter, go, invite, now, offerOf, paste, pickFiles, pickTarget,
  removeItem, say, sendAgain, sendTo, sendWords, toggleSeveral, transferOf, type, useModel,
} from "./model";
import { Address as LinkAddress, Avatar, Bar, Check, Fact, Group, Half, Icon, KIND_ICONS, Label, Link, List, Main, Mark, Next, Note, Other, Page, styles, Tree, Words } from "./parts";
import { about, count, failure, files, isOver, KIND, last, lost, size, stateWords, system, timeLeft, transferTitle, until, when } from "./words";

const onEnter = (event: React.KeyboardEvent) => {
  if (event.key === "Enter") enter();
};

export function Welcome() {
  const { field, agent, busy } = useModel();
  return (
    <Page
      title="Welcome"
      note="Send files straight to people nearby"
      buttons={<Main loading={busy} onClick={enter}>{field.trim() ? "Start" : "Stay anonymous"}</Main>}
    >
      <Input label="Your name" autoFocus value={field} maxLength={64} onChange={(event) => type(event.target.value)} onKeyDown={onEnter} />
      <Note>People nearby see this name when you send them something. You can change it at any time.</Note>
      <Note>
        If this computer has a firewall, let the port {agent.settings.port} through, so that others can send you files. They always need your
        permission first.
      </Note>
    </Page>
  );
}

export function Home() {
  const { agent, hover } = useModel();
  const { offers, guest, update, transfers, texts, nearby, servers, online, problem, settings } = agent;
  // What waits or runs comes first, then people, then what is over.
  const over = (transfer: Running) => isOver(transfer.stage);
  const newest = [...transfers].reverse();
  const row = (transfer: Running) => ({ key: transfer.id, row: <TransferRow transfer={transfer} /> });
  const waiting = [
    ...offers.map(({ id, from, count }) => ({
      key: id,
      row: <Next icon={Download01Icon} title={`${from.name} wants to send you files`} detail={files(count)} onClick={() => go({ at: "offer", id })} />,
    })),
    ...(guest
      ? [{ key: "guest", row: <Next icon={QrCodeIcon} title="The page for phones is open" detail={guest.browser ? `${guest.browser} is connected` : "Waiting for a phone"} onClick={() => go({ at: "guest" })} /> }]
      : []),
    ...(typeof update === "object" && "Found" in update
      ? [{ key: "update", row: <Next icon={RefreshIcon} title={`BulkShare ${update.Found} is available`} detail="Installed in a few seconds" onClick={() => go({ at: "general" })} /> }]
      : []),
    ...newest.filter((transfer) => !over(transfer)).map(row),
  ];
  const before = [
    ...newest.filter(over).slice(0, 3).map(row),
    ...[...texts].reverse().slice(0, 3).map(({ id, from, body }) => ({
      key: id,
      row: <Next icon={TextSquareIcon} title={`Text from ${from.name}`} detail={body.split("\n")[0]} onClick={() => go({ at: "text", id })} />,
    })),
  ];
  const height = !waiting.length && !before.length && !nearby.length ? 168 : servers.length ? 96 : 132;
  const gone = servers.find((server) => lost(server.way) !== undefined);
  const state = problem ?? (online ? `Online as ${settings.anonymous || !settings.name.trim() ? "Anonymous" : settings.name}` : "Offline. Others cannot send you files");
  const connected = gone ? `${gone.name} is not reachable` : servers.length > 1 ? `Connected to ${servers.length} servers` : servers[0] && `Connected to ${servers[0].name}`;
  const tile = (icon: IconSvgElement, label: string, click: () => void) => (
    <button type="button" className={styles.tile} onClick={click}>
      <Icon icon={icon} size={20} />
      {label}
    </button>
  );
  return (
    <Page
      title="Share files"
      note={[state, connected].filter(Boolean).join("\n")}
      corner={
        <Button variant="ghost" iconOnly aria-label="Settings" onClick={() => go({ at: "settings" })}>
          <Icon icon={Settings01Icon} size={20} />
        </Button>
      }
      buttons={
        <Half>
          <Main onClick={() => void pickFiles("files")}>Choose files</Main>
          <Other onClick={() => void pickFiles("folders")}>Choose folder</Other>
        </Half>
      }
    >
      <div className={styles.drop} data-over={hover || undefined} style={{ "--height": `${height}px` } as CSSProperties}>
        <Icon icon={Upload01Icon} size={20} />
        <span className={styles.strong}>{hover ? "Drop to add" : "Drop files or folders"}</span>
        <Note>Anywhere in this window</Note>
      </div>
      {waiting.length > 0 && <List>{waiting}</List>}
      {nearby.length > 0 ? (
        <section className={styles.stack}>
          <Label>Nearby</Label>
          <List className={styles.people}>
            {nearby.slice(0, 5).map((person) => ({
              key: person.id,
              row: (
                <button type="button" className={styles.person} title={about(person)} onClick={() => void pickFiles("files", person.id)}>
                  <span className="hidden">Send files to </span>
                  <Avatar person={person} side={44} />
                  <span>{person.name}</span>
                </button>
              ),
            }))}
          </List>
        </section>
      ) : (
        online && <Note centred>Nobody nearby yet. Open BulkShare on the other device</Note>
      )}
      <div className={styles.stack}>
        <div className={styles.tiles}>
          {tile(TextSquareIcon, "Text", () => go({ at: "write" }))}
          {tile(QrCodeIcon, "QR code", () => invite())}
          {tile(Clock01Icon, "History", () => go({ at: "history" }))}
        </div>
        {servers.length > 0 && (
          <div className={styles.tiles}>
            {tile(Link01Icon, "My links", () => go({ at: "links" }))}
            {tile(Download01Icon, "Receive files", () => go({ at: "inboxes" }))}
          </div>
        )}
      </div>
      {before.length > 0 && <List>{before}</List>}
    </Page>
  );
}

const share = ({ bytes, total }: Running) => (total ? Math.min(1, bytes / total) : 0);

function TransferRow({ transfer }: { transfer: Running }) {
  const { id, stage, failed, receiving, bytes, total } = transfer;
  const title = transferTitle(transfer);
  const icon = receiving ? Download01Icon : Upload01Icon;
  const click = () => go({ at: "transfer", id });
  if (stage === "Running") {
    return (
      <Next icon={icon} title={title} name={`${title}, ${size(bytes)} of ${size(total)}`} onClick={click}>
        <span className={styles.stack} style={{ flex: "1 1 auto" }}>
          <span className={`${styles.strong} ${styles.cut}`}>{title}</span>
          <Bar done={share(transfer)} label={title} />
        </span>
      </Next>
    );
  }
  const detail = stage !== "Done" ? stateWords(transfer) : failed.length ? `${files(failed.length)} missing` : `${files(transfer.count)}, ${size(total)}`;
  return <Next icon={icon} title={title} detail={detail} onClick={click} />;
}

function detail({ kind, size: bytes, files: number }: Item): string {
  if (bytes === null) return "Folder, counting";
  return kind === "folder" ? `${files(number)}, ${size(bytes)}` : `${KIND[kind]}, ${size(bytes)}`;
}

export function Send() {
  const model = useModel();
  const { items, zip, to, agent, busy } = model;
  const total = items.reduce((sum, item) => sum + (item.size ?? 0), 0);
  const person = agent.nearby.find((person) => person.id === to);
  const connected = agent.servers.length > 0;
  return (
    <Page
      title={`Share ${count(items.length, "item", "items")}`}
      note={items.some((item) => item.size === null) ? `${size(total)} so far, still counting` : `${size(total)} in total`}
      buttons={
        <>
          {person ? (
            <Main loading={busy} onClick={() => sendTo([person.id])}>Send to {person.name}</Main>
          ) : (
            <Main onClick={() => go({ at: "nearby" })}>Send to someone nearby</Main>
          )}
          <Half>
            <Other disabled={busy} onClick={() => go(connected ? { at: "link" } : { at: "connect", instead: null })}>
              {connected ? "Get a link" : "Connect a server"}
            </Other>
            <Other onClick={() => void pickFiles("files")}>Add files</Other>
          </Half>
        </>
      }
    >
      <List>
        {items.map((item) => ({
          key: item.path,
          row: (
            <Fact
              icon={KIND_ICONS[item.kind]}
              title={item.name}
              detail={detail(item)}
              end={
                <Button variant="ghost" size="sm" iconOnly aria-label={`Remove ${item.name}`} onClick={() => removeItem(item.path)}>
                  <Icon icon={Cancel01Icon} />
                </Button>
              }
            />
          ),
        }))}
      </List>
      {canZip(model) && (
        <div className={styles.stack}>
          <SegmentedControl
            label="How the files are sent"
            fullWidth
            options={[{ value: "as", label: "As is" }, { value: "zip", label: "Zip" }]}
            value={zip ? "zip" : "as"}
            onValueChange={(value) => edit({ zip: value === "zip" })}
          />
          <Note centred>{zip ? "Everything arrives as one zip file" : "Files and folders arrive just as they are"}</Note>
        </div>
      )}
    </Page>
  );
}

export function Nearby() {
  const { agent, words, several, busy } = useModel();
  const nobody = { name: "", os: "", known: true, trusted: false, name_taken: false, picture: null, guest: false, server: null };
  // Files can wait for a device. A text would be old news by then.
  const away = words === null ? agent.devices.filter((known) => !known.near && known.trust !== "blocked").slice(0, 20) : [];
  const entry = (person: Person, detail: string) => {
    const face = <Avatar person={person} side={36} />;
    return {
      key: person.id,
      row: several ? (
        <Check title={person.name} detail={detail} face={face} on={several.includes(person.id)} onChange={() => choosePerson(person.id)} />
      ) : (
        <Next title={person.name} detail={detail} face={face} does="Send to" onClick={() => sendTo([person.id])} />
      ),
    };
  };
  return (
    <Page
      title="Who gets it?"
      note="People with BulkShare on this network"
      gap="tight"
      buttons={
        <>
          {several && (
            <Main disabled={!several.length} loading={busy} onClick={() => sendTo(several)}>
              {several.length ? `Send to ${count(several.length, "person", "people")}` : "Choose who gets it"}
            </Main>
          )}
          <Half>
            <Other onClick={() => go({ at: "address" })}>Enter an address</Other>
            {words === null && <Other disabled={busy} onClick={() => invite()}>QR code for a phone</Other>}
          </Half>
        </>
      }
    >
      {agent.nearby.length > 0 ? (
        <List>{agent.nearby.map((person) => entry(person, about(person)))}</List>
      ) : (
        <div className={styles.stack} style={{ paddingBlock: away.length ? 12 : 56 }}>
          <span className={styles.breathes}><Icon icon={Wifi01Icon} size={20} /></span>
          <p className={`${styles.strong} ${styles.centred}`}>Looking for devices</p>
          <Note centred>Open BulkShare on the other computer and check that it is online. Both have to be in the same network.</Note>
        </div>
      )}
      {away.length > 0 && (
        <>
          <Label>Not here right now</Label>
          <List>
            {away.map(({ id, name, wakes }) =>
              entry({ ...nobody, id, name }, wakes ? "Is woken up. The files wait until then" : "The files wait until it is there"),
            )}
          </List>
        </>
      )}
      {agent.nearby.length + away.length > 1 && <Link middle onClick={toggleSeveral}>{several ? "Send to one person" : "Send to several people"}</Link>}
    </Page>
  );
}

export function Address() {
  const { field, busy, agent } = useModel();
  const own = agent.addresses.length ? ` Yours is ${agent.addresses.join(" or ")}` : "";
  return (
    <Page
      title="Enter an address"
      note="For devices that do not show up"
      buttons={<Main loading={busy} disabled={!field.trim()} onClick={enter}>Find device</Main>}
    >
      <Input label="IP address or computer name" placeholder="192.0.2.10" autoFocus value={field} onChange={(event) => type(event.target.value)} onKeyDown={onEnter} />
      <Note>The other computer shows its address under Settings, General.{own}</Note>
    </Page>
  );
}

export function Write() {
  const { field } = useModel();
  return (
    <Page
      title="Send a text"
      note="To people with BulkShare nearby"
      buttons={
        <>
          <Main disabled={!field.trim()} onClick={sendWords}>Choose who gets it</Main>
          <Other onClick={() => void paste()}>Paste</Other>
        </>
      }
    >
      <Textarea label="Text" placeholder="A link, a note, or anything else" autoFocus rows={9} value={field} onChange={(event) => type(event.target.value)} />
      <Note>The other person can read and copy it. It is not opened by itself and not kept in the history.</Note>
    </Page>
  );
}

/** Only the first phone gets in, so a used code is not shown any more. */
export function Guest() {
  const { agent: { guest }, busy } = useModel();
  if (!guest) return <Page title="Scan with a phone"><Note>The page is closed.</Note></Page>;
  const state = !guest.files
    ? "The phone can send you files. You accept them here first."
    : guest.downloaded
      ? `${guest.downloaded} of ${files(guest.files)} loaded.`
      : `${files(guest.files)} can be loaded there, and files can be sent back.`;
  if (guest.browser) {
    return (
      <Page title={`${guest.browser} is connected`} gap="tight" buttons={<Other disabled={guest.busy || busy} onClick={() => invite()}>New code for another phone</Other>}>
        <Mark end="good" />
        <Note centred>{state}</Note>
        <Note centred>Keep this open until everything is done there.</Note>
      </Page>
    );
  }
  return (
    <Page title="Scan with a phone" gap="tight" buttons={<Other disabled={busy} onClick={() => void pickFiles("files")}>Choose files for the phone</Other>}>
      <Qr text={guest.address} />
      <Note centred>{state}</Note>
      <Note small centred>For one phone in this network. The connection is not encrypted, so use it only in a network that you trust.</Note>
      <Link middle onClick={() => void copy(guest.address)}>Copy the link</Link>
    </Page>
  );
}

const CANCELLED = "Cancelled";

export function History() {
  const { past, expanded } = useModel();
  if (!past.length) return <Page title="History"><Note>What you send and receive appears here.</Note></Page>;
  return (
    <Page
      title="History"
      note="Kept only on this computer"
      buttons={
        expanded ? (
          <Other onClick={() => { now("ClearHistory"); edit({ past: [] }); }}>Yes, delete the list</Other>
        ) : (
          <Other onClick={() => edit({ expanded: true })}>Delete the history</Other>
        )
      }
    >
      <Group>
        {past.slice(0, 100).map((entry, index) => {
          const tops = new Set(entry.names.map((name) => name.split("/")[0]));
          const [first = "Nothing"] = tops;
          return (
            <Next
              key={`${entry.time} ${first}`}
              icon={entry.direction === "sent" ? Upload01Icon : Download01Icon}
              alarm={entry.problem !== null && entry.problem !== CANCELLED}
              title={tops.size > 1 ? `${first} and more` : first}
              detail={`${entry.direction === "sent" ? "To" : "From"} ${entry.device_name}, ${files(entry.files)}, ${when(entry.time)}`}
              onClick={() => go({ at: "past", index })}
            />
          );
        })}
      </Group>
    </Page>
  );
}

function pastTitle({ direction, problem, link, device_name: name }: Entry): string {
  // Some of it may have arrived. The reason stands below.
  if (problem !== null) return `${direction === "sent" ? "To" : "From"} ${name}`;
  if (direction === "received") return `Received from ${name}`;
  return link ? `Link on ${name}` : `Sent to ${name}`;
}

export function Past() {
  const { past, screen, agent, busy } = useModel();
  const entry = screen.at === "past" ? past[screen.index] : undefined;
  if (!entry) return <Page title="History"><Note>This entry is gone.</Note></Page>;
  const { link, sources, folder, problem } = entry;
  const device = entry.device.slice(0, 16);
  const list: File[] = entry.names.map((path, id) => ({ id, path, size: null, dir: false }));
  return (
    <Page
      title={pastTitle(entry)}
      note={`${when(entry.time)}, ${files(entry.files)}, ${size(entry.bytes)}`}
      buttons={
        <>
          {link && <Main onClick={() => void copy(link)}>Copy link</Main>}
          {sources.length > 0 && agent.devices.some((known) => known.id === device) && (
            <Main loading={busy} onClick={() => sendAgain(entry, device)}>Send again to {entry.device_name}</Main>
          )}
          {sources.length > 0 && <Other onClick={() => void again(entry)}>Send to somebody else</Other>}
          {!sources.length && folder && <Main onClick={() => now({ Locate: folder })}>Open folder</Main>}
        </>
      }
    >
      {problem && <Note bad>{problem}</Note>}
      {link && <LinkAddress url={link} />}
      <Tree files={list} total={entry.files} />
    </Page>
  );
}

function origin({ server, guest, os }: Person): string {
  if (server !== null) return `From the server, ${server ? "local" : "remote"} user`;
  return guest ? `From the ${system(os)} that used your code` : `From a ${system(os)} on your network`;
}
function advice({ name_taken, server, guest, known }: Person): string {
  if (name_taken) return "Not the device you know by this name";
  if (server !== null) return "Sent on the website. Accept only if you expect this";
  if (guest) return "A browser. Accept only if you expect this";
  return known ? "You have shared with this device before" : "New device. Accept only if you expect this";
}

export function Offer() {
  const model = useModel();
  const { without, replace, busy, unasked, agent: { settings } } = model;
  const offer = offerOf(model);
  if (!offer) return <Page title="One moment" />;
  const { from, count: number, taken, elsewhere, free } = offer;
  const choice = number > 1 && number === offer.files.length;
  const left = offer.files.filter((file) => without.includes(file.id)).reduce((sum, file) => sum + (file.size ?? 0), 0);
  const total = Math.max(0, offer.total - left);
  const space = free === null || free > total;
  const room = free === null ? "" : `, ${size(free)} free`;
  const same = `${count(taken, "item is there already", "items are there already")} with the same name`;
  return (
    <Page
      title={`${from.name} sends you ${files(number)}`}
      rows="auto minmax(90px, 1fr) auto"
      buttons={
        <>
          <Main autoFocus={!unasked} disabled={!space || (choice && without.length >= offer.files.length)} loading={busy} onClick={accept}>Accept</Main>
          <Other disabled={busy} onClick={() => decline(offer.id)}>Decline</Other>
        </>
      }
    >
      <div className={styles.row} style={{ minHeight: 44, padding: 0 }}>
        <Avatar person={from} side={44} />
        <Words title={origin(from)} detail={advice(from)} bad={from.name_taken} wrap />
      </div>
      <Tree files={offer.files} total={number} choice={choice} />
      <div className={styles.stack}>
        <Group>
          <Fact
            icon={Folder01Icon}
            title={`Save in ${last(offer.folder)}`}
            detail={space ? `${size(total)}${room}` : `Not enough space${room}`}
            bad={!space}
            end={<Link name="Change folder" onClick={pickTarget}>Change</Link>}
          />
        </Group>
        {elsewhere > 0 && <Note centred>{count(elsewhere, "file goes into its own folder", "files go into their own folders")}, because of the type</Note>}
        {taken > 0 && <Note centred>{settings.existing === "replace" ? `${same} and will be replaced` : settings.existing === "ask" ? same : `${same}. Both are kept`}</Note>}
        {taken > 0 && settings.existing === "ask" && (
          <SegmentedControl
            label="If a file is there already"
            fullWidth
            options={[{ value: "both", label: "Keep both" }, { value: "replace", label: "Replace" }]}
            value={replace ? "replace" : "both"}
            onValueChange={(value) => edit({ replace: value === "replace" })}
          />
        )}
      </div>
    </Page>
  );
}

const Gone = () => <Page title="Transfer"><Note>This transfer is not in the list any more.</Note></Page>;

export function Transfer() {
  const model = useModel();
  const transfer = transferOf(model);
  if (!transfer) return aboutToStart(model) ? <Page title="Getting ready"><Bar done={0} label="Getting ready" /></Page> : <Gone />;
  const title = transferTitle(transfer);
  const show = transfer.count > 0 && <Link middle onClick={() => go({ at: "files", id: transfer.id })}>Show files</Link>;
  const missing = transfer.failed.length > 0 && (
    <>
      <Label>{files(transfer.failed.length)} missing</Label>
      <Group>
        {transfer.failed.slice(0, 100).map(([path, reason]) => <Fact key={path} alarm title={last(path)} detail={reason} wrap />)}
      </Group>
    </>
  );
  if (isOver(transfer.stage)) return <Ended title={title} transfer={transfer}>{missing}{show}</Ended>;
  if (transfer.stage === "Waiting") {
    return (
      <Page title={title} gap="tight" buttons={<Other onClick={() => now({ Cancel: transfer.id })}>Do not send</Other>}>
        <span className={styles.waits}><Icon icon={Clock01Icon} size={20} /></span>
        <Note centred>
          The files go out as soon as {transfer.other.name} is on the network and BulkShare runs on both computers. Leave them where they are until then.
        </Note>
        {show}
      </Page>
    );
  }
  return <UnderWay title={title} transfer={transfer}>{missing}{show}</UnderWay>;
}

type PartProps = { title: string; transfer: Running; children: React.ReactNode };

function Ended({ title, transfer, children }: PartProps) {
  const { agent } = useModel();
  const { id, stage, link, receiving, other } = transfer;
  const done = stage === "Done";
  const copyIt = () => void act({ CopyLink: id }, () => say("Copied"));
  let words = `${files(transfer.count)}, ${size(transfer.total)}`;
  if (done && link) words += link.expires === null ? ". It works until you withdraw it" : `. It works until ${until(link.expires)}`;
  if (stage === "Cancelled") words = receiving ? "Unfinished files were removed" : "Nothing more is sent";
  const away = failure(stage) !== undefined && !link && !agent.nearby.some((person) => person.id === other.id);
  return (
    <Page
      title={title}
      gap="tight"
      buttons={
        <>
          {done && link && <Main onClick={copyIt}>Copy link</Main>}
          {done && !link && receiving && <Main autoFocus onClick={() => now({ Reveal: id })}>Open folder</Main>}
          {!done && !receiving && <Main onClick={() => now({ Retry: id })}>Try again</Main>}
          {!done && !receiving && away && <Other onClick={() => now({ Wait: id })}>Send when {other.name} is there</Other>}
          <Other onClick={() => go({ at: "home" })}>Done</Other>
        </>
      }
    >
      <Mark end={done && !transfer.failed.length ? "good" : stage === "Cancelled" ? "stopped" : "bad"} />
      <Note centred>{failure(stage) ?? words}</Note>
      {done && link && <LinkAddress url={link.url} onCopy={copyIt} />}
      {children}
    </Page>
  );
}

function UnderWay({ title, transfer, children }: PartProps) {
  const { agent } = useModel();
  const { id, stage, link, receiving, left, current } = transfer;
  const copyIt = () => void act({ CopyLink: id }, () => say("Copied. It works already, and shows the progress"));
  const waits = stage === "Held" || stage === "Queued";
  const others = agent.transfers.some((one) => one.id !== id && !one.receiving && (one.stage === "Running" || one.stage === "Paused" || one.stage === "Connecting"));
  // Only the side that sends can pause, and only when it has begun.
  const pauses = !receiving && (waits || stage === "Running" || stage === "Paused");
  const done = share(transfer);
  const cancel = <Other onClick={() => now({ Cancel: id })}>Cancel</Other>;
  return (
    <Page
      title={title}
      note={stage !== "Running" ? stateWords(transfer) : left === null ? "Just started" : `${size(transfer.speed)} per second, ${timeLeft(left)}`}
      gap="tight"
      buttons={
        <>
          {link?.url && <Main onClick={copyIt}>Copy link now</Main>}
          {pauses ? (
            <Half>
              <Other onClick={() => now(waits ? { Resume: id } : { Pause: id })}>{waits ? "Go on" : "Pause"}</Other>
              {cancel}
            </Half>
          ) : (
            cancel
          )}
        </>
      }
    >
      {link?.url && <LinkAddress url={link.url} onCopy={copyIt} />}
      <Bar done={done} label={title} />
      <p className={styles.numbers}>
        <span>{size(transfer.bytes)} of {size(transfer.total)}</span>
        <span>{Math.floor(done * 100)}%</span>
      </p>
      <p className={`${styles.small} ${styles.cut}`}>{current ? last(current) : ""}</p>
      {pauses && others && <Link middle onClick={() => void act({ First: id }, () => say("The others wait until this one is through"))}>Send this one first</Link>}
      {children}
    </Page>
  );
}

export function Files() {
  const transfer = transferOf(useModel());
  if (!transfer) return <Gone />;
  return (
    <Page title="Files" note={`${files(transfer.count)}, ${size(transfer.total)}`} rows="minmax(0, 1fr)">
      <Tree files={transfer.files} total={transfer.count} />
    </Page>
  );
}

export function Text() {
  const { screen, agent } = useModel();
  const text = screen.at === "text" ? agent.texts.find((text) => text.id === screen.id) : undefined;
  if (!text) return <Page title="Text"><Note>This text was removed</Note></Page>;
  return (
    <Page
      title={`Text from ${text.from.name}`}
      buttons={
        <>
          <Main onClick={() => void copy(text.body)}>Copy</Main>
          <Other onClick={() => void act({ Dismiss: text.id }, () => go({ at: "home" }))}>Delete</Other>
        </>
      }
    >
      {/* Links are not opened and nothing is run. The person decides what to do with the text. */}
      <Group><p className={styles.text}>{text.body}</p></Group>
    </Page>
  );
}
