// Settings, one screen per topic

import {
  CloudServerIcon, ComputerIcon, DashboardSpeed01Icon, Download01Icon, Folder01Icon, KeyboardIcon, Notification01Icon, PlayIcon, RefreshIcon,
  Settings01Icon, Upload01Icon, UserIcon, VolumeHighIcon,
} from "@hugeicons/core-free-icons";
import { useState } from "react";
import { Button } from "@/components/arc/button/button";
import { Input } from "@/components/arc/input/input";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { type Happening, type Known, type Trust, type Update, system } from "./agent";
import {
  act, change, chooseLimit, choosePicture, copy, edit, enter, go, LIMITS, now, ownFolder, pickFolder, pickTarget, removePicture, saveLimit, setVolume,
  type Screen, type, typeLimit, useModel,
} from "./model";
import { Choice, Face, Fact, Group, Icon, KIND_ICONS, Label, Link, Main, Next, Note, Other, Page, styles, Toggle } from "./parts";
import { count, explain, isOver, KINDS, last, lost, size } from "./words";

const EVENTS: [Happening, string][] = [
  ["incoming", "Somebody sends you files"],
  ["received", "Files have arrived"],
  ["sent", "Your files were sent"],
  ["link_ready", "Your link is ready"],
  ["failed", "Something went wrong"],
];
const SOURCE = "https://github.com/Noted5/Bulkferry";

export function Settings() {
  const { agent } = useModel();
  const { settings, servers, devices, online, problem } = agent;
  const off = Object.values(settings.notifications).filter((on) => !on).length;
  const [one] = servers;
  const server = !one ? "None, local network only" : servers.length > 1 ? servers.map(({ name }) => name).join(", ") : one.name + (lost(one.way) === undefined ? "" : ", not reachable");
  const to: Screen = !one ? { at: "connect", instead: null } : servers.length > 1 ? { at: "servers" } : { at: "server", id: one.id };
  const folder = settings.download_dir === null ? "Downloads" : last(settings.download_dir);
  return (
    <Page title="Settings">
      <Group>
        <Toggle
          title="Online"
          detail={problem ?? (online ? "People nearby can send you files" : "You can still send files")}
          on={settings.online}
          onChange={(online) => now({ Online: online })}
        />
      </Group>
      <Group>
        <Next icon={UserIcon} title="Profile" detail={settings.anonymous || !settings.name.trim() ? "Anonymous" : settings.name} onClick={() => go({ at: "profile" })} />
        <Next icon={Download01Icon} title="Receiving" detail={`Into ${folder}`} onClick={() => go({ at: "receiving" })} />
        <Next icon={Upload01Icon} title="Sending" detail={settings.speed_limit === null ? "Full speed" : `At most ${size(settings.speed_limit)} per second`} onClick={() => go({ at: "sending" })} />
        <Next icon={CloudServerIcon} title={servers.length > 1 ? "Servers" : "Server"} detail={server} onClick={() => go(to)} />
        <Next icon={VolumeHighIcon} title="Sounds" detail={settings.sound ? `On, volume ${settings.volume}` : "Off"} onClick={() => go({ at: "sounds" })} />
        <Next icon={Notification01Icon} title="Notifications" detail={off === 0 ? "All on" : off === 6 ? "All off" : `${off} off`} onClick={() => go({ at: "notifications" })} />
        <Next icon={ComputerIcon} title="Known devices" detail={count(devices.length, "device", "devices")} onClick={() => go({ at: "devices" })} />
        <Next icon={Settings01Icon} title="General" detail="Start, right-click menu, theme" onClick={() => go({ at: "general" })} />
      </Group>
    </Page>
  );
}

export function Profile() {
  const { field, busy, pictures, agent: { settings } } = useModel();
  const [picture, setPicture] = useState(false);
  return (
    <Page title="Profile" note="What people nearby see" buttons={<Main disabled={field.trim() === settings.name} loading={busy} onClick={enter}>Save name</Main>}>
      <div className={styles.stack} style={{ justifyItems: "center" }}>
        <Face name={settings.name} picture={null} side={84} version={pictures} onLook={setPicture} />
        <div>
          <Link onClick={() => void choosePicture()}>Choose picture</Link>
          {picture && <Link name="Remove the picture" onClick={() => void removePicture()}>Remove</Link>}
        </div>
      </div>
      <Input label="Name" autoFocus maxLength={64} value={field} onChange={(event) => type(event.target.value)} onKeyDown={(event) => event.key === "Enter" && enter()} />
      <Group>
        <Toggle title="Use Bulkferry anonymously" detail="Hides your name and picture" on={settings.anonymous} onChange={(anonymous) => change({ anonymous })} />
      </Group>
    </Page>
  );
}

const SORTS = [["off", "Off"], ["type", "By type"], ["date", "By date"]] as const;
const SORT_WORDS = {
  off: "Everything goes straight into the folder",
  type: "Single files go into Pictures, Videos, Documents and so on",
  date: "Every day gets its own folder, such as 2026-12-24",
};
const EXISTING = [["keep_both", "Keep both"], ["replace", "Replace"], ["ask", "Ask"]] as const;

export function Receiving() {
  const { agent: { settings } } = useModel();
  const own = Object.keys(settings.kind_folders).length;
  return (
    <Page title="Receiving">
      <Group>
        <Fact icon={Folder01Icon} title="Folder" detail={settings.download_dir ?? "Downloads"} end={<Link name="Change folder" onClick={pickTarget}>Change</Link>} />
        <Next icon={KIND_ICONS.picture} title="Folders by type" detail={own ? count(own, "type has its own", "types have their own") : "None"} onClick={() => go({ at: "kinds" })} />
      </Group>
      <Choice label="Sort into folders" options={SORTS} value={settings.sort} onChange={(sort) => change({ sort })} />
      <Note>{SORT_WORDS[settings.sort]}</Note>
      <Choice label="If a file is there already" options={EXISTING} value={settings.existing} onChange={(existing) => change({ existing })} />
    </Page>
  );
}

/** Pictures here, documents there */
export function Kinds() {
  const { agent: { settings } } = useModel();
  return (
    <Page title="Folders by type">
      <Group>
        {KINDS.map(([kind, name]) => {
          const own = settings.kind_folders[kind];
          return (
            <Fact
              key={kind}
              icon={KIND_ICONS[kind]}
              title={name}
              detail={own ?? "Like everything else"}
              end={
                own ? (
                  <Link name={`No own folder for ${name}`} onClick={() => ownFolder(kind)}>Reset</Link>
                ) : (
                  <Link name={`Choose a folder for ${name}`} onClick={() => void pickFolder((folder) => ownFolder(kind, folder))}>Choose</Link>
                )
              }
            />
          );
        })}
      </Group>
      <Note>
        This is for single files. A folder that somebody sends stays together. A device can have its own folder too, under Known devices, and that one
        counts more.
      </Note>
    </Page>
  );
}

export function Sending() {
  const { agent: { settings }, ownLimit, field, program } = useModel();
  const limit = settings.speed_limit;
  const value = ownLimit || (limit !== null && !LIMITS.includes(limit)) ? "own" : String(limit ?? "none");
  const options = [["none", "None"], ...LIMITS.map((limit) => [String(limit), String(limit / 1e6)] as const), ["own", "Custom"]] as const;
  const command = `${/[^\w./-]/.test(program) ? `"${program}"` : program} --copied`;
  return (
    <Page title="Sending">
      <div className={styles.stack}>
        <Choice
          label="Speed limit, in MB per second"
          options={options}
          value={value}
          onChange={(value) => chooseLimit(value === "none" ? null : value === "own" ? "own" : Number(value))}
        />
        {value === "own" && (
          <Input
            label="Own limit in megabytes per second"
            placeholder="Such as 7.5"
            inputMode="decimal"
            autoFocus
            value={field}
            onChange={(event) => typeLimit(event.target.value)}
            onKeyDown={(event) => event.key === "Enter" && saveLimit()}
          />
        )}
      </div>
      <Note>Slower sending leaves room for calls and games. It counts for all transfers together.</Note>
      <Group>
        <Fact icon={KeyboardIcon} title="Keys for copied files" detail={command} end={<Link name="Copy the command" onClick={() => void copy(command)}>Copy</Link>} />
      </Group>
      <Note>
        In the keyboard settings of your system, give this command keys of your choice. Then copy files and press the keys, and Bulkferry opens with them.
        It also works with a copied text or link.
      </Note>
    </Page>
  );
}

export function Sounds() {
  const { agent: { settings } } = useModel();
  return (
    <Page title="Sounds">
      <Group>
        <Toggle title="Play sounds" on={settings.sound} onChange={(sound) => change({ sound })} />
      </Group>
      {settings.sound && (
        <>
          <div className={styles.stack}>
            <Label>Volume</Label>
            <input className={styles.slider} type="range" min={0} max={100} step={5} value={settings.volume} aria-label="Volume" style={{ "--at": `${settings.volume}%` } as React.CSSProperties} onChange={(event) => setVolume(Number(event.target.value))} />
          </div>
          <Group>
            {EVENTS.map(([what, name]) => (
              <div key={what} style={{ display: "flex", alignItems: "center", paddingLeft: 8 }}>
                <Button variant="ghost" size="sm" iconOnly aria-label={`Play the sound for: ${name}`} onClick={() => now({ Play: what })}>
                  <Icon icon={PlayIcon} />
                </Button>
                <Toggle title={name} on={settings.sounds[what]} onChange={(on) => change({ sounds: { ...settings.sounds, [what]: on } })} />
              </div>
            ))}
          </Group>
        </>
      )}
    </Page>
  );
}

export function Notifications() {
  const { agent: { settings } } = useModel();
  const set = (what: Happening) => (on: boolean) => change({ notifications: { ...settings.notifications, [what]: on } });
  return (
    <Page title="Notifications">
      <Group>
        {EVENTS.map(([what, name]) => <Toggle key={what} title={name} on={settings.notifications[what]} onChange={set(what)} />)}
        <Toggle title="Somebody downloads from your links" detail="Once in ten minutes for each link" on={settings.notifications.downloaded} onChange={set("downloaded")} />
      </Group>
      <Group>
        <Toggle title="Quiet mode" detail={'As long as your desktop is set to "Do not disturb"'} on={settings.quiet} onChange={(quiet) => change({ quiet })} />
      </Group>
      <Note>Offers from others also open this window. In quiet mode they wait, and the icon in the panel shows them all the time.</Note>
    </Page>
  );
}

const TRUST: Record<Trust, string> = { ask: "Asks every time", trusted: "Trusted, may send without asking", blocked: "Blocked" };

export function Devices() {
  const { agent: { devices } } = useModel();
  return (
    <Page title="Known devices">
      {devices.length ? (
        <Group>
          {devices.map(({ id, name, trust }) => <Next key={id} icon={ComputerIcon} title={name} detail={TRUST[trust]} onClick={() => go({ at: "device", id })} />)}
        </Group>
      ) : (
        <Note>Devices appear here after the first transfer with them.</Note>
      )}
    </Page>
  );
}

const TRUSTS = [["ask", "Ask"], ["trusted", "Trust"], ["blocked", "Block"]] as const;
const TRUST_WORDS = {
  ask: "You decide about every transfer",
  trusted: "Its files are saved without asking you",
  blocked: "Its transfers are refused without telling you",
};

export function Device() {
  const { screen, agent, field, busy } = useModel();
  const known = screen.at === "device" ? agent.devices.find((known) => known.id === screen.id) : undefined;
  if (!known) return <Page title="Device"><Note>This device was forgotten.</Note></Page>;
  const { id: device, folder, trust } = known;
  return (
    <Page
      title={known.name}
      buttons={
        <>
          <Main disabled={field.trim() === known.name} loading={busy} onClick={enter}>Save name</Main>
          <Other onClick={() => void act({ Forget: device }, () => go({ at: "devices" }))}>Forget this device</Other>
        </>
      }
    >
      <Input label="Name on this computer" placeholder="The name it uses itself" value={field} onChange={(event) => type(event.target.value)} onKeyDown={(event) => event.key === "Enter" && enter()} />
      <Group>
        <Fact
          icon={Folder01Icon}
          title="Own folder"
          detail={folder ?? "None, its files go to the normal one"}
          end={
            folder ? (
              <Link name="No own folder" onClick={() => now({ Keep: { device, folder: null } })}>Reset</Link>
            ) : (
              <Link name="Choose a folder" onClick={() => void pickFolder((folder) => now({ Keep: { device, folder } }))}>Choose</Link>
            )
          }
        />
        <Connection known={known} />
      </Group>
      <div className={styles.stack}>
        <Label>When it wants to send you files</Label>
        <SegmentedControl
          label="When it wants to send you files"
          fullWidth
          options={TRUSTS.map(([value, label]) => ({ value, label }))}
          value={trust}
          onValueChange={(trust) => now({ Trust: { device, trust: trust as Trust } })}
        />
        <Note>{TRUST_WORDS[trust]}</Note>
      </div>
      <Note small>Device ID {device}</Note>
    </Page>
  );
}

/** How fast the way to a device really is */
function Connection({ known }: { known: Known }) {
  const { agent } = useModel();
  const check = agent.check?.device === known.id ? agent.check : null;
  const running = check !== null && check.result === null;
  const speed = check?.result && "Ok" in check.result ? check.result.Ok : null;
  let detail = "Shows the real speed";
  if (!known.near && !running) detail = "Only while it is on the network";
  else if (running) detail = "Measuring, a few seconds";
  else if (check?.result && "Err" in check.result) detail = check.result.Err;
  else if (speed) detail = `${size(speed.there)} per second there, ${size(speed.back)} back. ${explain(speed, known.name)}`;
  return (
    <Fact
      icon={DashboardSpeed01Icon}
      title="Connection"
      detail={detail}
      wrap
      end={<Link name="Measure the connection" disabled={!known.near || running} onClick={() => now({ Check: known.id })}>Measure</Link>}
    />
  );
}

function updateWords(update: Update): string {
  if (update === "None") return "This copy cannot update itself. New versions are on GitHub";
  if (update === "Unknown") return "Not checked yet";
  if (update === "Looking") return "Looking for a new version";
  if (update === "Newest") return "This is the newest version";
  if ("Found" in update) return `Version ${update.Found} is available`;
  if ("Loading" in update) return `Loading version ${update.Loading[0]}, ${update.Loading[1]} %`;
  if ("Ready" in update) return `Installing version ${update.Ready}`;
  return update.Failed;
}

const THEMES = [["system", "System"], ["light", "Light"], ["dark", "Dark"]] as const;

export function General() {
  const { agent, expanded } = useModel();
  const { autostart, menu, settings, version, update, addresses, transfers, localsend_problem } = agent;
  const running = transfers.some((transfer) => !isOver(transfer.stage) && transfer.stage !== "Waiting");
  return (
    <Page
      title="General"
      buttons={
        running && !expanded ? (
          <Other onClick={() => edit({ expanded: true, notice: "Files are still on their way" })}>Quit Bulkferry</Other>
        ) : (
          <Other onClick={() => now("Quit")}>{running ? "Quit anyway" : "Quit Bulkferry"}</Other>
        )
      }
    >
      <Group>
        <Toggle title="Start with the system" detail="So that others can always reach you" on={autostart} onChange={(on) => now({ Autostart: on })} />
        <Toggle title="Right-click menu" detail="In Files, Dolphin, Nemo and Thunar. Files shows it after you sign in again" on={menu} onChange={(on) => now({ Menu: on })} />
        <Toggle title="Phones with LocalSend" detail={localsend_problem ?? "They can send files here. Switch it off to use the LocalSend app on this computer"} on={settings.localsend} onChange={(localsend) => change({ localsend })} />
      </Group>
      <Group>
        <Fact
          icon={RefreshIcon}
          title={`Bulkferry ${version}`}
          detail={updateWords(update)}
          wrap
          end={
            typeof update === "object" && "Found" in update ? (
              <Link name="Install the new version" onClick={() => now("InstallUpdate")}>Update</Link>
            ) : (
              update === "None" && <Link name="Look for new versions on GitHub" onClick={() => void system.browse(`${SOURCE}/releases`)}>Look</Link>
            )
          }
        />
      </Group>
      <Choice label="Theme" options={THEMES} value={settings.theme} onChange={(theme) => change({ theme })} />
      <div className={styles.stack}>
        <Label>Address of this computer</Label>
        <Note>{addresses.length ? addresses.join(", ") : "None while offline"}</Note>
      </div>
      <div className={styles.stack}>
        <Label>About</Label>
        <Note>{`Bulkferry ${version}\nCreated by Noted5 with Claude\nMIT licence`}</Note>
        <div style={{ marginLeft: -10 }}><Link onClick={() => void system.browse(SOURCE)}>Source code on GitHub</Link></div>
      </div>
    </Page>
  );
}
