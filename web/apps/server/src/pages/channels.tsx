import { useId, useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Badge } from "@/components/arc/badge/badge";
import { Button } from "@/components/arc/button/button";
import { Checkbox } from "@/components/arc/checkbox/checkbox";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { Input } from "@/components/arc/input/input";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { RadioCards } from "@/components/arc/radio-cards/radio-cards";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { date, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useLoad } from "@/use";
import { Row } from "~/parts";
import { useServer } from "~/state";
import { MailServer } from "./mail";

const KINDS = ["email", "discord", "telegram", "slack", "ntfy", "gotify", "webhook"] as const;
const EVENTS = ["health", "update", "received", "link"] as const;
type Kind = (typeof KINDS)[number];
type Event = (typeof EVENTS)[number];

type Channel = {
  id: string;
  kind: Kind;
  name: string;
  /** Without the secret part of the address */
  host: string;
  near: boolean;
  events: Event[];
  sent: number | null;
  problem: string | null;
  waiting: number;
};

export function ChannelsSection() {
  const list = useLoad<{ channels: Channel[] }>("/admin/channels");
  const [open, setOpen] = useState<Channel | "new">();
  const close = () => {
    setOpen(undefined);
    list.reload();
  };
  const channels = list.data?.channels ?? [];
  const changed = typeof open === "object" ? open : undefined;
  return (
    <section className="section">
      <MailServer />
      <p className="quiet">{t("channels.hint")}</p>
      {!!list.error && <Alert tone="danger" title={explain(list.error)} />}
      {!list.data && !list.error && <Skeleton label={t("common.loading")} lines={3} />}
      {channels.length > 0 && (
        <div className="group">
          {channels.map((one) => (
            <Row key={one.id} title={one.name} hint={`${t(`channels.kind.${one.kind}`)}. ${one.problem ?? (one.sent ? t("channels.sent", { date: date(one.sent) }) : t("channels.unused"))}`}>
              <div className="actions">
                {one.problem && <Badge tone="warning">{t("channels.problem")}</Badge>}
                <Button variant="secondary" size="sm" aria-label={t("users.change", { name: one.name })} onClick={() => setOpen(one)}>
                  {t("users.edit")}
                </Button>
              </div>
            </Row>
          ))}
        </div>
      )}
      {list.data && (
        <div className="actions" data-end>
          <Button onClick={() => setOpen("new")}>{t("channels.add")}</Button>
        </div>
      )}
      <Sheet open={open === "new"} onClose={close} title={t("channels.add")} description={t("channels.addHint")}>
        <Add onDone={close} />
      </Sheet>
      <Sheet open={!!changed} onClose={close} title={t("users.changeTitle", { name: changed?.name ?? "" })} description={changed?.host}>
        {changed && <Change channel={changed} onDone={close} />}
      </Sheet>
    </section>
  );
}

function Events({ value, onChange }: { value: Event[]; onChange: (events: Event[]) => void }) {
  const label = useId();
  return (
    <div className="lines" role="group" aria-labelledby={label}>
      <span id={label}>{t("channels.events")}</span>
      {EVENTS.map((event) => (
        <Checkbox
          key={event}
          label={t(`channels.event.${event}`)}
          description={t(`channels.event.${event}Hint`)}
          checked={value.includes(event)}
          onCheckedChange={(on) => onChange(on ? [...value, event] : value.filter((one) => one !== event))}
        />
      ))}
    </div>
  );
}

function Add({ onDone }: { onDone: () => void }) {
  const { state } = useServer();
  const [kind, setKind] = useState<Kind>("discord");
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [near, setNear] = useState(false);
  const [events, setEvents] = useState<Event[]>(["health", "update", "received"]);
  const home = useId();
  const telegram = kind === "telegram";
  const email = kind === "email";
  const missing = email && !state.mail;
  const hasToken = kind !== "discord" && kind !== "slack" && !email;
  const canBeNear = hasToken && !telegram;
  const add = useAction(async () => {
    const body = { kind, name: name.trim() || t(`channels.kind.${kind}`), url, token: hasToken ? token : null, near: canBeNear && near, events };
    const { id } = await api<{ id: string }>("POST", "/admin/channels", body);
    try {
      await api("POST", `/admin/channels/${id}/test`);
    } catch (error) {
      // What does not work now would not work later either, so the fields stay as they are.
      await api("DELETE", `/admin/channels/${id}`);
      throw error;
    }
    onDone();
  });
  const tokenField = hasToken && (
    <PasswordField
      label={t("channels.token")}
      description={t(`channels.token.${kind as "ntfy" | "gotify" | "telegram" | "webhook"}`)}
      autoComplete="off"
      required={kind === "gotify" || telegram}
      value={token}
      onChange={(event) => setToken(event.target.value)}
    />
  );
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        add.run();
      }}
    >
      <RadioCards
        aria-label={t("channels.kind")}
        minColumnWidth={130}
        value={kind}
        onValueChange={(next) => {
          setKind(next as Kind);
          add.clear();
        }}
        options={KINDS.map((one) => ({ value: one, label: t(`channels.kind.${one}`) }))}
      />
      {telegram && tokenField}
      <Input
        label={t(`channels.url.${kind}`)}
        description={t(`channels.url.${kind}Hint`)}
        type={email ? "email" : telegram ? "text" : "url"}
        required={!telegram}
        autoComplete="off"
        spellCheck={false}
        placeholder={t(`channels.url.${kind}Example`)}
        value={url}
        onChange={(event) => setUrl(event.target.value)}
      />
      {!telegram && tokenField}
      <Input label={t("common.name")} description={t("common.optional")} maxLength={40} autoComplete="off" placeholder={t(`channels.kind.${kind}`)} value={name} onChange={(event) => setName(event.target.value)} />
      {canBeNear && (
        <div className="group">
          <Row title={t("channels.near")} hint={t("channels.nearHint")} id={home}>
            <Switch aria-labelledby={home} checked={near} onCheckedChange={setNear} />
          </Row>
        </div>
      )}
      <Events value={events} onChange={setEvents} />
      {missing && <Alert tone="info" title={t("mail.first")} />}
      {!!add.error && <Alert tone="danger" title={explain(add.error)} />}
      <Button type="submit" loading={add.busy} disabled={(telegram ? !token.trim() : !url.trim()) || missing || events.length === 0}>
        {t("channels.save")}
      </Button>
    </form>
  );
}

function Change({ channel, onDone }: { channel: Channel; onDone: () => void }) {
  const [name, setName] = useState(channel.name);
  const [events, setEvents] = useState(channel.events);
  const path = `/admin/channels/${channel.id}`;
  const save = useAction(async () => {
    await api("PATCH", path, { name, events });
    onDone();
  });
  const test = useAction(() => api("POST", `${path}/test`));
  const error = save.error ?? test.error;
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        save.run();
      }}
    >
      {channel.waiting > 0 && <p className="quiet">{t("channels.waiting", { n: channel.waiting })}</p>}
      <Input label={t("common.name")} maxLength={40} autoComplete="off" value={name} onChange={(event) => setName(event.target.value)} />
      <Events value={events} onChange={setEvents} />
      {!!error && <Alert tone="danger" title={explain(error)} />}
      <div className="head">
        <ConfirmMorph
          label={t("account.remove")}
          prompt={t("account.removeAsk")}
          confirmLabel={t("account.remove")}
          cancelLabel={t("common.back")}
          errorLabel={t("error.title")}
          retryLabel={t("common.retry")}
          onConfirm={() => api("DELETE", path).then(onDone)}
        />
        <div className="actions">
          <Button variant="secondary" loading={test.busy} onClick={test.run}>
            {t(test.done ? "channels.tested" : "channels.test")}
          </Button>
          <Button type="submit" loading={save.busy} disabled={!name.trim() || events.length === 0}>
            {t("common.save")}
          </Button>
        </div>
      </div>
    </form>
  );
}
