// Links and the servers they need

import { CloudServerIcon, HardDriveIcon, InformationCircleIcon, UserIcon } from "@hugeicons/core-free-icons";
import { Input } from "@/components/arc/input/input";
import { system } from "./agent";
import { choose, chosen, lifetime, usual } from "./form";
import { act, chooseServer, copy, edit, editForm, enter, go, limits, lock, type, useModel } from "./model";
import { Check, Choice, Fact, Group, Label, Link, Main, Next, Note, Other, Page, Sign, styles, Toggle } from "./parts";
import { lost, password, short, size, way } from "./words";

/** How long a link works */
export function Lifetime({ label, note }: { label: string; note: string }) {
  const model = useModel();
  const { form } = model;
  const server = limits(model);
  const options = [...usual(server).map(({ label }) => [label, label] as const), ["Other", "Other"] as const];
  return (
    <div className={styles.stack}>
      <Choice label={label} options={options} value={chosen(form, server)} onChange={(value) => editForm(choose(form, value, server))} />
      {form.days !== null && (
        <Input label="Days" description="Empty for no end" inputMode="decimal" value={form.days} onChange={(event) => editForm({ ...form, days: event.target.value })} />
      )}
      <Note>{lifetime(form, server).problem ?? note}</Note>
    </div>
  );
}

/** Only a question if there is more than one */
export function WhichServer() {
  const { agent, linkServer } = useModel();
  if (agent.servers.length < 2) return null;
  return (
    <div className={styles.stack}>
      <Label>On which server</Label>
      <Group>
        {agent.servers.map((server) => (
          <Check
            key={server.id}
            title={server.name}
            detail={lost(server.way) === undefined ? short(server.address) : "Not reachable"}
            face={<Sign icon={CloudServerIcon} />}
            on={server.id === linkServer}
            onChange={() => chooseServer(server.id)}
          />
        ))}
      </Group>
    </div>
  );
}

export function NewLink() {
  const model = useModel();
  const { form, field, items, busy, agent: { settings } } = model;
  const server = limits(model);
  const total = items.reduce((sum, item) => sum + (item.size ?? 0), 0);
  const most = Math.min(server?.max_size ?? Number.POSITIVE_INFINITY, server?.room ?? 0);
  const anonymous = settings.anonymous || !settings.name.trim();
  let problem: string | undefined;
  if (server && !server.uploads) problem = `Only admins can upload to ${server.name}.`;
  else if (server && anonymous && !server.anonymous) {
    problem = `${server.name} does not accept anonymous links. Enter a name under Settings, Profile, and turn off "Use BulkShare anonymously".`;
  } else if (server?.version && total > most) problem = `This is too large. ${server.name} takes ${size(most)} more in one link.`;
  const fine = lifetime(form, server).problem === undefined && !problem && !(form.locked && !field.trim());
  return (
    <Page
      title="Get a link"
      note={server && `${size(total)} on ${server.name}`}
      gap="wide"
      buttons={<Main disabled={!fine} loading={busy} onClick={enter}>Create link</Main>}
    >
      <WhichServer />
      <div className={styles.stack}>
        <Group>
          <Toggle title="Password" detail="Visitors have to enter it" on={form.locked} onChange={lock} />
          {server?.encrypted && (
            <Toggle
              title="End-to-end encryption"
              detail={form.encrypted ? "Without the whole link, nobody can bring them back" : "Not even the server can read the files"}
              on={form.encrypted}
              onChange={(encrypted) => editForm({ ...form, encrypted })}
            />
          )}
        </Group>
        {form.locked && (
          <>
            <Input label="Password for the link" autoComplete="off" value={field} onChange={(event) => type(event.target.value)} />
            <div style={{ marginLeft: -10 }}>
              <Link name="Suggest another password" onClick={() => type(password())}>Suggest another</Link>
              <Link name="Copy the password" onClick={() => void copy(field)}>Copy</Link>
            </div>
          </>
        )}
      </div>
      <Lifetime label="Works for" note="The time starts when the upload is finished." />
      {problem && <Note bad>{problem}</Note>}
    </Page>
  );
}

export function Servers() {
  const { agent } = useModel();
  return (
    <Page title="Servers" note="You choose one of them for every link" buttons={<Other onClick={() => go({ at: "connect", instead: null })}>Connect another server</Other>}>
      <Group>
        {agent.servers.map((server) => (
          <Next key={server.id} icon={CloudServerIcon} alarm={lost(server.way) !== undefined} title={server.name} detail={way(server)} onClick={() => go({ at: "server", id: server.id })} />
        ))}
      </Group>
    </Page>
  );
}

export function Connect() {
  const { field, code, busy } = useModel();
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === "Enter") enter();
  };
  return (
    <Page
      title="Connect a server"
      note="For links that work everywhere, also when this computer is off"
      buttons={<Main disabled={!field.trim() || !code.trim()} loading={busy} onClick={enter}>Connect</Main>}
    >
      <Input label="Address of the server" placeholder="share.example.com" autoFocus value={field} onChange={(event) => type(event.target.value)} onKeyDown={onKeyDown} />
      <Input label="Code from the website" placeholder="abcde-fghij" autoComplete="off" value={code} onChange={(event) => edit({ code: event.target.value })} onKeyDown={onKeyDown} />
      <Note>Open the website of the server, sign in, and go to Account. "Connect a computer" shows a code that works for 10 minutes.</Note>
    </Page>
  );
}

export function Server() {
  const { screen, agent, expanded, busy } = useModel();
  const server = screen.at === "server" ? agent.servers.find((server) => server.id === screen.id) : undefined;
  if (!server) return <Page title="Server"><Note>This server is not connected any more.</Note></Page>;
  const gone = lost(server.way) !== undefined;
  return (
    <Page
      title={server.name}
      gap="tight"
      buttons={
        <>
          {gone && <Other onClick={() => go({ at: "connect", instead: server.id })}>Connect with a new code</Other>}
          {expanded ? (
            <Other loading={busy} onClick={() => void act({ Disconnect: server.id }, () => go({ at: "settings" }))}>Yes, disconnect</Other>
          ) : (
            <Other onClick={() => edit({ expanded: true })}>Disconnect</Other>
          )}
        </>
      }
    >
      <Group>
        <Fact icon={CloudServerIcon} alarm={gone} title="Connection" detail={way(server)} wrap />
        {server.version && (
          <>
            <Fact icon={UserIcon} title="Account" detail={server.user} />
            <Fact icon={HardDriveIcon} title="Room for files" detail={`${size(server.room)} left`} />
            <Fact icon={InformationCircleIcon} title="Version" detail={`BulkShare Server ${server.version}`} />
          </>
        )}
      </Group>
      {server.address && <Link middle onClick={() => void system.browse(server.address)}>Open the website</Link>}
      {agent.servers.length === 1 && <Link middle onClick={() => go({ at: "connect", instead: null })}>Connect another server</Link>}
    </Page>
  );
}
