// The own links on the servers, and links where others send files to this computer

import { Calendar01Icon, Clock01Icon, CloudServerIcon, Download01Icon, Link01Icon, LockKeyIcon, SecurityLockIcon, UserIcon } from "@hugeicons/core-free-icons";
import { Input } from "@/components/arc/input/input";
import { Qr } from "@/parts/qr";
import { type Command, type State, system } from "./agent";
import { lifetime } from "./form";
import { act, copy, edit, enter, go, limits, type Model, say, type, useModel } from "./model";
import { Lifetime, WhichServer } from "./online";
import { Address, Fact, Group, Half, Link, List, Main, Next, Note, Other, Page, styles } from "./parts";
import { count, files, lifeWords, size, times, until } from "./words";

/** Only worth a word if there are several */
const onServer = ({ servers }: State, id: string) => (servers.length > 1 ? servers.find((server) => server.id === id)?.name : undefined);

const Silent = ({ agent }: { agent: State }) => agent.links?.problems.map(([name, problem]) => <Note key={name} bad>{name}: {problem}</Note>);

export function Links() {
  const { agent } = useModel();
  const all = agent.links?.links;
  if (!all) return <Page title="My links" note="One moment" />;
  const working = all.filter(({ life }) => life === "Ready" || (typeof life === "object" && "Uploading" in life)).length;
  const shown = all.filter(({ life }) => life !== "Over");
  return (
    <Page title="My links" note={all.length > 0 && count(working, "link works", "links work")} gap="tight">
      <Silent agent={agent} />
      {shown.length ? (
        <List>
          {shown.map((link) => {
            const { server, id, life } = link;
            const more = life === "Ready" ? `, ${onServer(agent, server) ?? times(link.downloads).toLowerCase()}` : "";
            return {
              key: `${server} ${id}`,
              row: <Next icon={link.from ? Download01Icon : Link01Icon} title={link.name} detail={lifeWords(life, link.expires) + more} onClick={() => go({ at: "myLink", server, id })} />,
            };
          })}
        </List>
      ) : (
        <Note>Choose files and "Get a link". The links that work appear here.</Note>
      )}
    </Page>
  );
}

const linkOf = ({ screen, agent }: Model) =>
  screen.at === "myLink" || screen.at === "extend" ? agent.links?.links.find((link) => link.server === screen.server && link.id === screen.id) : undefined;

export function MyLink() {
  const model = useModel();
  const { agent, busy } = model;
  const link = linkOf(model);
  if (!link) return <Page title="Link"><Note>{agent.links ? "This link is not in the list any more." : "One moment"}</Note></Page>;
  const { server: serverId, id, life, url } = link;
  const server = agent.servers.find((server) => server.id === serverId);
  const change = (what: Extract<Command, { Change: unknown }>["Change"]["what"]) => () =>
    void act({ Change: { server: serverId, link: id, what } }, () => say("Done"));
  const works = life === "Ready" || (typeof life === "object" && "Uploading" in life);
  const returns = typeof life === "object" && "Withdrawn" in life && life.Withdrawn !== null;
  const whole = !link.encrypted || url.includes("#");
  const name = onServer(agent, serverId);
  return (
    <Page
      title={link.name}
      note={`${files(link.files)}, ${size(link.bytes)}`}
      gap="tight"
      buttons={
        works ? (
          <>
            {whole && <Main onClick={() => void copy(url)}>Copy link</Main>}
            <Half>
              <Other disabled={life !== "Ready"} onClick={() => go({ at: "extend", server: serverId, id })}>Change the end</Other>
              <Other disabled={busy} onClick={change("Withdraw")}>Withdraw</Other>
            </Half>
          </>
        ) : (
          returns && <Main loading={busy} onClick={change("Restore")}>Bring it back</Main>
        )
      }
    >
      {works && (whole ? <Address url={url} /> : <Note>The whole link is only where it was made, because the server does not know its key.</Note>)}
      <Group>
        <Fact icon={Clock01Icon} title={life === "Ready" ? "Works" : "State"} detail={lifeWords(life, link.expires)} />
        {link.opens !== null && <Fact icon={Calendar01Icon} title="Opens" detail={until(link.opens)} />}
        <Fact icon={Download01Icon} title="Downloads" detail={times(link.downloads)} />
        {link.encrypted && <Fact icon={SecurityLockIcon} title="End-to-end encrypted" detail="Only the link has the key" />}
        {link.password && <Fact icon={LockKeyIcon} title="Password" detail="Visitors have to enter it" />}
        {link.from && <Fact icon={UserIcon} title="Received from" detail={link.from} />}
        {name && <Fact icon={CloudServerIcon} title="Server" detail={name} />}
      </Group>
      {server && <Link middle onClick={() => void system.browse(`${server.address.replace(/\/+$/, "")}/links/${id}`)}>More on the website</Link>}
    </Page>
  );
}

export function Extend() {
  const model = useModel();
  const link = linkOf(model);
  const fine = lifetime(model.form, limits(model)).problem === undefined;
  return (
    <Page title="Change the end" note={link && lifeWords(link.life, link.expires)} buttons={<Main disabled={!fine} loading={model.busy} onClick={enter}>Save</Main>}>
      <Lifetime label="From now on it works for" note="The files stay as long as the link." />
    </Page>
  );
}

export function Inboxes() {
  const { agent } = useModel();
  const all = agent.links?.inboxes;
  return (
    <Page
      title="Receive files"
      note="From phones and from people without BulkShare"
      gap="tight"
      buttons={<Main onClick={() => go({ at: "newInbox" })}>New link</Main>}
    >
      <Silent agent={agent} />
      {!!all?.length && (
        <List>
          {all.map(({ server, id, title, uploads, expires }) => {
            const used = count(uploads, "delivery", "deliveries");
            const name = onServer(agent, server);
            const detail = name ? `${used}, ${name}` : expires === null ? used : `${used}, open until ${until(expires)}`;
            return { key: `${server} ${id}`, row: <Next icon={Download01Icon} title={title} detail={detail} onClick={() => go({ at: "inbox", server, id })} /> };
          })}
        </List>
      )}
      {all && (
        <Note>
          Whoever has such a link can send you files, also through the internet. They arrive on this computer by themselves. If it is off, they wait on
          the server.
        </Note>
      )}
    </Page>
  );
}

export function NewInbox() {
  const { field, form, busy } = useModel();
  const fine = lifetime(form).problem === undefined && !!field.trim();
  return (
    <Page title="New link" gap="wide" buttons={<Main disabled={!fine} loading={busy} onClick={enter}>Create link</Main>}>
      <Input
        label="What is it for?"
        placeholder="Photos from the trip"
        description="Visitors see it, and the files go into a folder with this name."
        autoFocus
        value={field}
        onChange={(event) => type(event.target.value)}
        onKeyDown={(event) => event.key === "Enter" && enter()}
      />
      <WhichServer />
      <Lifetime label="Takes files for" note="You can close it at any time." />
    </Page>
  );
}

export function Inbox() {
  const { screen, agent, settled, expanded, busy } = useModel();
  const inbox = screen.at === "inbox" ? agent.links?.inboxes.find(({ server, id }) => server === screen.server && id === screen.id) : undefined;
  // A new one appears in the list a moment later.
  if (!inbox) return <Page title="Link"><Note>{settled && agent.links ? "This link is closed." : "One moment"}</Note></Page>;
  const { server, id, url, uploads, expires } = inbox;
  const state = uploads ? `Used ${count(uploads, "time", "times")}` : "Nothing has come yet";
  return (
    <Page
      title={inbox.title}
      gap="tight"
      buttons={
        <>
          <Main onClick={() => void copy(url)}>Copy link</Main>
          {expanded ? (
            <Other loading={busy} onClick={() => void act({ CloseInbox: { server, inbox: id } }, () => go({ at: "inboxes" }))}>Yes, close it</Other>
          ) : (
            <Other onClick={() => edit({ expanded: true })}>Close this link</Other>
          )}
        </>
      }
    >
      <div className={styles.scan} style={{ "--side": "190px" } as React.CSSProperties}><Qr text={url} /></div>
      <Note centred>Scan it with a phone, or send the link to somebody. The files come here by themselves.</Note>
      <Address url={url} />
      <Note small centred>{state}. {expires === null ? "Open until you close it" : `Open until ${until(expires)}`}</Note>
    </Page>
  );
}
