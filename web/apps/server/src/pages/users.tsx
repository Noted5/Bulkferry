import { ArrowRight01Icon } from "@hugeicons/core-free-icons";
import { useId, useState } from "react";
import { api, explain, type Role } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Badge } from "@/components/arc/badge/badge";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { Progress } from "@/components/arc/progress/progress";
import { SearchField } from "@/components/arc/search-field/search-field";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { bytes, count, date, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useLoad } from "@/use";
import { Row, SizeField } from "~/parts";
import { go, link } from "~/router";
import { useServer } from "~/state";
import styles from "./account.module.css";
import { longEnough, NewPassword } from "./enter";
import { Entry, type Listed } from "./links";
import list from "./links.module.css";

type Person = {
  id: string;
  name: string;
  role: Role;
  active: boolean;
  storage_limit: number | null;
  share_limit: number | null;
  created: number;
  used: number;
  shares: number;
  authenticator: boolean;
  passkeys: number;
  password: boolean;
  services: number;
  computers: number;
  sessions: number;
  seen: number | null;
};

/** Everybody, or one of them */
export function UsersSection({ path }: { path: string }) {
  const people = useLoad<{ users: Person[] }>("/admin/users", true);
  const id = path.split("/")[3];
  const person = people.data?.users.find((one) => one.id === id);
  if (people.error) return <Alert tone="danger" title={explain(people.error)} />;
  if (!people.data) return <Skeleton label={t("common.loading")} lines={6} />;
  return person ? <One key={person.id} person={person} reload={people.reload} /> : <All users={people.data.users} reload={people.reload} />;
}

function All({ users, reload }: { users: Person[]; reload: () => void }) {
  const invites = useLoad<{ invites: { id: string; role: Role; expires: number }[] }>("/admin/invites");
  const [open, setOpen] = useState<"invite" | "add">();
  const [search, setSearch] = useState("");
  const close = () => setOpen(undefined);
  const shown = users.filter((one) => one.name.toLowerCase().includes(search.trim().toLowerCase()));
  return (
    <div className="sections">
      <section className="section">
        <div className="head">
          <p className="quiet">{t("users.count", { n: users.length, admins: users.filter((one) => one.role === "admin").length })}</p>
          <div className="actions">
            <Button variant="secondary" size="sm" onClick={() => setOpen("add")}>
              {t("users.add")}
            </Button>
            <Button size="sm" onClick={() => setOpen("invite")}>
              {t("users.invite")}
            </Button>
          </div>
        </div>
        {users.length > 8 && <SearchField label={t("users.search")} value={search} onValueChange={setSearch} />}
        <ul className="group">
          {shown.map((one) => (
            <li key={one.id} className={list.row}>
              <a className={list.open} aria-label={t("users.open", { name: one.name })} {...link(`/settings/users/${one.id}`)}>
                <span className={`cut ${list.name}`}>{one.name}</span>
                <span className={`quiet small numbers ${list.facts}`}>
                  <span>{t("users.uses", { links: count("links", one.shares), size: bytes(one.used) })}</span>
                  <span>{one.seen ? t("users.seen", { date: date(one.seen) }) : t("users.neverSeen")}</span>
                </span>
              </a>
              {one.role === "admin" && <Badge>{t("users.admin")}</Badge>}
              {!one.active && <Badge tone="warning">{t("users.inactive")}</Badge>}
              <span className={list.arrow}>
                <Icon icon={ArrowRight01Icon} />
              </span>
            </li>
          ))}
        </ul>
      </section>
      {!!invites.data?.invites.length && (
        <section className="section" aria-labelledby="invites">
          <h2 id="invites">{t("users.invites")}</h2>
          <div className="group">
            {invites.data.invites.map((one) => (
              <Row key={one.id} title={t(`users.role.${one.role}`)} hint={t("users.inviteOpen", { date: date(one.expires) })}>
                <ConfirmMorph
                  label={t("users.inviteWithdraw")}
                  prompt={t("links.withdrawTitle")}
                  confirmLabel={t("links.withdraw")}
                  cancelLabel={t("common.back")}
                  errorLabel={t("error.title")}
                  retryLabel={t("common.retry")}
                  onConfirm={() => api("DELETE", `/admin/invites/${one.id}`).then(invites.reload)}
                />
              </Row>
            ))}
          </div>
        </section>
      )}
      <Sheet open={open === "invite"} onClose={close} title={t("users.inviteTitle")} description={t("users.inviteHint")}>
        <Invite onDone={invites.reload} />
      </Sheet>
      <Sheet open={open === "add"} onClose={close} title={t("users.add")} description={t("users.addHint")}>
        <Add
          onDone={() => {
            close();
            reload();
          }}
        />
      </Sheet>
    </div>
  );
}

function Add({ onDone }: { onDone: () => void }) {
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [role, setRole] = useState<Role>("user");
  const [storage, setStorage] = useState<number | null>(null);
  const add = useAction(async () => {
    await api("POST", "/admin/users", { name, password, role, limits: { storage_limit: storage } });
    onDone();
  });
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        add.run();
      }}
    >
      <Input label={t("common.name")} maxLength={40} autoComplete="off" autoCapitalize="none" value={name} onChange={(event) => setName(event.target.value)} />
      <NewPassword label={t("common.password")} value={password} onChange={setPassword} />
      <RoleChoice value={role} onChange={setRole} />
      <SizeField label={t("users.storageLimit")} description={t("users.limitHint")} value={storage} onChange={setStorage} />
      {!!add.error && <Alert tone="danger" title={explain(add.error)} />}
      <Button type="submit" loading={add.busy} disabled={!name.trim() || !longEnough(password)}>
        {t("users.add")}
      </Button>
    </form>
  );
}

/** One person: what they use, how they sign in, and what an admin can do */
function One({ person, reload }: { person: Person; reload: () => void }) {
  const { state } = useServer();
  const links = useLoad<{ shares: Listed[] }>(`/shares?all=true&owner=${person.id}`);
  const self = person.id === state.user?.id;
  const ways = [
    person.password && t("common.password"),
    person.passkeys > 0 && t("account.passkeys"),
    person.authenticator && t("account.authenticator"),
    person.services > 0 && t("settings.services"),
  ].filter(Boolean);
  return (
    <div className="sections">
      <section className="section">
        <div className="head">
          <h2 className={`cut ${styles.grow}`}>{person.name}</h2>
          {person.role === "admin" && <Badge>{t("users.admin")}</Badge>}
          {!person.active && <Badge tone="warning">{t("users.inactive")}</Badge>}
        </div>
        <div className="group">
          <Row title={t("account.used")} hint={person.storage_limit ? t("account.usedOf", { used: bytes(person.used), limit: bytes(person.storage_limit) }) : t("account.usedOnly", { used: bytes(person.used) })}>
            {person.storage_limit && <Progress className={styles.meter} aria-label={t("account.used")} value={person.used} max={person.storage_limit} />}
          </Row>
          <Row title={t("users.activity")} hint={`${person.seen ? t("users.seen", { date: date(person.seen) }) : t("users.neverSeen")}. ${t("users.since", { date: date(person.created, false) })}`} />
          <Row title={t("account.security")} hint={`${ways.join(", ") || t("common.none")}. ${count("computers", person.computers)}`} />
          <Row title={t("users.sessions")} hint={count("sessions", person.sessions)}>
            {person.sessions > 0 && !self && (
              <ConfirmMorph
                label={t("users.signOut")}
                prompt={t("users.signOutAsk")}
                confirmLabel={t("users.signOut")}
                cancelLabel={t("common.back")}
                errorLabel={t("error.title")}
                retryLabel={t("common.retry")}
                onConfirm={() => api("DELETE", `/admin/users/${person.id}/sessions`).then(reload)}
              />
            )}
          </Row>
        </div>
      </section>
      {!self && (
        <Change
          person={person}
          onDone={reload}
          onGone={() => {
            go("/settings/users");
            reload();
          }}
        />
      )}
      <section className="section" aria-labelledby="links">
        <h2 id="links">{t("links.title")}</h2>
        {!!links.error && <Alert tone="danger" title={explain(links.error)} />}
        {links.data &&
          (links.data.shares.length ? (
            <ul className="group">
              {links.data.shares.map((one) => (
                <Entry key={one.id} one={one} />
              ))}
            </ul>
          ) : (
            <p className="quiet">{t("links.empty")}</p>
          ))}
      </section>
    </div>
  );
}

function RoleChoice({ value, onChange }: { value: Role; onChange: (role: Role) => void }) {
  return (
    <SegmentedControl
      fullWidth
      label={t("users.role")}
      value={value}
      onValueChange={(role) => onChange(role as Role)}
      options={(["user", "admin"] as const).map((role) => ({ value: role, label: t(`users.role.${role}`) }))}
    />
  );
}

function Invite({ onDone }: { onDone: () => void }) {
  const [role, setRole] = useState<Role>("user");
  const [storage, setStorage] = useState<number | null>(null);
  const [url, setUrl] = useState("");
  const create = useAction(async () => {
    setUrl((await api<{ url: string }>("POST", "/admin/invites", { role, limits: { storage_limit: storage } })).url);
    onDone();
  });
  if (url) {
    return (
      <div className="fields">
        <Alert tone="info" title={t("users.inviteReady")}>
          {t("users.inviteReadyHint")}
        </Alert>
        <div className={styles.copy}>
          <span className="wrap small">{url}</span>
          <CopyButton value={url} label={t("links.copy")} />
        </div>
      </div>
    );
  }
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        create.run();
      }}
    >
      <RoleChoice value={role} onChange={setRole} />
      <SizeField label={t("users.storageLimit")} description={t("users.limitHint")} value={storage} onChange={setStorage} />
      {!!create.error && <Alert tone="danger" title={explain(create.error)} />}
      <Button type="submit" loading={create.busy}>
        {t("users.inviteCreate")}
      </Button>
    </form>
  );
}

function Change({ person, onDone, onGone }: { person: Person; onDone: () => void; onGone: () => void }) {
  const [name, setName] = useState(person.name);
  const [role, setRole] = useState(person.role);
  const [active, setActive] = useState(person.active);
  const [storage, setStorage] = useState(person.storage_limit);
  const [share, setShare] = useState(person.share_limit);
  const id = useId();
  const path = `/admin/users/${person.id}`;
  const [link, setLink] = useState("");
  const reset = useAction(async () => setLink((await api<{ url: string }>("POST", `${path}/reset`)).url));
  const save = useAction(async () => {
    await api("PATCH", path, { name, role, active, storage_limit: storage, share_limit: share });
    onDone();
  });
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        save.run();
      }}
    >
      <h2>{t("users.manage")}</h2>
      <Input label={t("common.name")} maxLength={40} autoComplete="off" value={name} onChange={(event) => setName(event.target.value)} />
      <RoleChoice value={role} onChange={setRole} />
      <SizeField label={t("users.storageLimit")} value={storage} onChange={setStorage} />
      <SizeField label={t("users.shareLimit")} description={t("users.limitHint")} value={share} onChange={setShare} />
      <div className="group">
        <Row title={t("users.active")} hint={t("users.activeHint")} id={id}>
          <Switch aria-labelledby={id} checked={active} onCheckedChange={setActive} />
        </Row>
      </div>
      {person.active &&
        (link ? (
          <>
            <Alert tone="info" title={t("users.resetReady")}>
              {t("users.resetReadyHint")}
            </Alert>
            <div className={styles.copy}>
              <span className="wrap small">{link}</span>
              <CopyButton value={link} label={t("links.copy")} />
            </div>
          </>
        ) : (
          <div className="group">
            <Row title={t("users.reset")} hint={t("users.resetHint")}>
              <Button variant="secondary" size="sm" loading={reset.busy} onClick={reset.run}>
                {t("users.resetMake")}
              </Button>
            </Row>
          </div>
        ))}
      {!!(save.error || reset.error) && <Alert tone="danger" title={explain(save.error ?? reset.error)} />}
      <div className="head">
        <ConfirmMorph
          label={t("users.remove")}
          prompt={t("users.removeAsk")}
          confirmLabel={t("account.remove")}
          cancelLabel={t("common.back")}
          errorLabel={t("error.title")}
          retryLabel={t("common.retry")}
          onConfirm={() => api("DELETE", path).then(onGone)}
        />
        <Button type="submit" loading={save.busy} disabled={!name.trim()}>
          {t(save.done ? "common.saved" : "common.save")}
        </Button>
      </div>
    </form>
  );
}
