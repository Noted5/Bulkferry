import { useId, useState } from "react";
import { api, explain, type Role } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Badge } from "@/components/arc/badge/badge";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { bytes, count, date, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useLoad } from "@/use";
import { Row, SizeField } from "~/parts";
import { useServer } from "~/state";
import styles from "./account.module.css";

type Person = {
  id: string;
  name: string;
  role: Role;
  active: boolean;
  storage_limit: number | null;
  share_limit: number | null;
  used: number;
  shares: number;
  authenticator: boolean;
  passkeys: number;
};

export function UsersSection() {
  const { state } = useServer();
  const people = useLoad<{ users: Person[] }>("/admin/users");
  const invites = useLoad<{ invites: { id: string; role: Role; expires: number }[] }>("/admin/invites");
  const [open, setOpen] = useState<Person | "invite">();
  const close = () => setOpen(undefined);
  const person = typeof open === "object" ? open : undefined;
  return (
    <div className="sections">
      <section className="section">
        {!!people.error && <Alert tone="danger" title={explain(people.error)} />}
        {!people.data ? (
          <Skeleton label={t("common.loading")} lines={4} />
        ) : (
          <div className="group">
            {people.data.users.map((one) => (
              <Row
                key={one.id}
                title={one.name}
                hint={
                  <>
                    {t("users.uses", { links: count("links", one.shares), size: bytes(one.used) })}
                    {(one.authenticator || one.passkeys > 0) && `, ${t("users.protected").toLowerCase()}`}
                  </>
                }
              >
                <div className="actions">
                  {one.role === "admin" && <Badge>{t("users.admin")}</Badge>}
                  {!one.active && <Badge tone="warning">{t("users.inactive")}</Badge>}
                  {one.id !== state.user?.id && (
                    <Button variant="secondary" size="sm" aria-label={t("users.change", { name: one.name })} onClick={() => setOpen(one)}>
                      {t("users.edit")}
                    </Button>
                  )}
                </div>
              </Row>
            ))}
          </div>
        )}
        <div className="actions" data-end>
          <Button onClick={() => setOpen("invite")}>{t("users.invite")}</Button>
        </div>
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
      <Sheet open={!!person} onClose={close} title={t("users.changeTitle", { name: person?.name ?? "" })}>
        {person && (
          <Change
            person={person}
            onDone={() => {
              close();
              people.reload();
            }}
          />
        )}
      </Sheet>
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

function Change({ person, onDone }: { person: Person; onDone: () => void }) {
  const [role, setRole] = useState(person.role);
  const [active, setActive] = useState(person.active);
  const [storage, setStorage] = useState(person.storage_limit);
  const [share, setShare] = useState(person.share_limit);
  const id = useId();
  const path = `/admin/users/${person.id}`;
  const [link, setLink] = useState("");
  const reset = useAction(async () => setLink((await api<{ url: string }>("POST", `${path}/reset`)).url));
  const save = useAction(async () => {
    await api("PATCH", path, { role, active, storage_limit: storage, share_limit: share });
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
          onConfirm={() => api("DELETE", path).then(onDone)}
        />
        <Button type="submit" loading={save.busy}>
          {t("common.save")}
        </Button>
      </div>
    </form>
  );
}
