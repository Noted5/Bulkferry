import { useId, useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Badge } from "@/components/arc/badge/badge";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { Input } from "@/components/arc/input/input";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { Switch } from "@/components/arc/switch/switch";
import { Textarea } from "@/components/arc/textarea/textarea";
import { date, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useAgain, useLoad } from "@/use";
import { Row } from "~/parts";
import { useServer } from "~/state";

type Sent = { to: string; time: number; sent: number | null; waiting: boolean; problem: string | null };

/** Sends a link to people, and shows who got it. */
export function MailLink({ id, url }: { id: string; url: string }) {
  const path = `/shares/${id}/mail`;
  const list = useLoad<{ mails: Sent[] }>(path);
  const [to, setTo] = useState("");
  const [message, setMessage] = useState("");
  const send = useAction(async () => {
    // Browsers separate addresses with a comma. People also take a semicolon or a space.
    const people = to.split(/[\s,;]+/).filter(Boolean);
    list.set(await api<{ mails: Sent[] }>("POST", path, { to: people, message }));
    setTo("");
  });
  const mails = list.data?.mails ?? [];
  useAgain(
    list.reload,
    mails.some((one) => one.waiting),
  );
  const state = (one: Sent) => {
    if (one.sent) return t("mail.sent", { date: date(one.sent) });
    if (one.waiting) return one.problem ? t("mail.later", { problem: one.problem }) : t("mail.sending");
    return one.problem ?? "";
  };
  return (
    <div className="fields">
      <form
        className="fields"
        onSubmit={(event) => {
          event.preventDefault();
          send.run();
        }}
      >
        {url.startsWith("http://") && <Alert tone="warning" title={t("mail.homeOnly")} />}
        <Input
          label={t("mail.to")}
          description={t("mail.toHint")}
          type="text"
          inputMode="email"
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          required
          placeholder="kim@example.com"
          value={to}
          onChange={(event) => setTo(event.target.value)}
        />
        <Textarea label={t("mail.message")} description={t("mail.messageHint")} maxLength={2000} rows={3} value={message} onChange={(event) => setMessage(event.target.value)} />
        {!!send.error && <Alert tone="danger" title={explain(send.error)} />}
        <Button type="submit" loading={send.busy} disabled={!to.trim()}>
          {t("mail.send")}
        </Button>
      </form>
      {mails.length > 0 && (
        <section className="section" aria-label={t("mail.list")}>
          <div className="group" role="status">
            {mails.map((one) => (
              <Row key={`${one.to} ${one.time}`} title={<span className="wrap">{one.to}</span>} hint={state(one)}>
                {!one.sent && !one.waiting && <Badge tone="warning">{t("mail.failed")}</Badge>}
              </Row>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}

type Server = { host: string; port: number; user: string; from: string; near: boolean };
type Settings = { mail: Server | null; waiting: number; problem: string | null };

/** The mail server, for admins */
export function MailServer() {
  const { reload } = useServer();
  const mail = useLoad<Settings>("/admin/mail", true);
  const [open, setOpen] = useState(false);
  const done = () => {
    setOpen(false);
    mail.reload();
    reload();
  };
  const now = mail.data?.mail;
  const waiting = mail.data?.problem ? t("mail.waiting", { n: mail.data.waiting, problem: mail.data.problem }) : "";
  return (
    <>
      {!!mail.error && <Alert tone="danger" title={explain(mail.error)} />}
      {mail.data && (
        <div className="group">
          <Row title={t("mail.title")} hint={waiting || (now ? t("mail.as", { from: now.from, host: now.host }) : t("mail.none"))}>
            <div className="actions">
              {waiting && <Badge tone="warning">{t("channels.problem")}</Badge>}
              <Button variant="secondary" size="sm" onClick={() => setOpen(true)}>
                {t(now ? "mail.change" : "mail.setUp")}
              </Button>
            </div>
          </Row>
        </div>
      )}
      <Sheet open={open} onClose={() => setOpen(false)} title={t("mail.serverTitle")} description={t("mail.serverHint")}>
        <SetUp now={now ?? null} onDone={done} />
      </Sheet>
    </>
  );
}

function SetUp({ now, onDone }: { now: Server | null; onDone: () => void }) {
  const [host, setHost] = useState(now?.host ?? "");
  const [port, setPort] = useState(String(now?.port ?? 465));
  const [user, setUser] = useState(now?.user ?? "");
  const [password, setPassword] = useState("");
  const [from, setFrom] = useState(now?.from ?? "");
  const [to, setTo] = useState("");
  const [near, setNear] = useState(now?.near ?? false);
  const home = useId();
  // Most services take the address as the name.
  const sender = from || (user.includes("@") ? user : "");
  const save = useAction(async () => {
    const body = { host, port: Number(port), user, ...(password && { password }), from: sender, near, to: to || sender };
    await api("PUT", "/admin/mail", body);
    onDone();
  });
  const kept = !!now?.user && now.host === host && now.user === user;
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        save.run();
      }}
    >
      <Input label={t("mail.host")} description={t("mail.hostHint")} required autoComplete="off" autoCapitalize="none" autoCorrect="off" spellCheck={false} placeholder="smtp.example.com" value={host} onChange={(event) => setHost(event.target.value.trim())} />
      <Input label={t("mail.port")} description={t("mail.portHint")} required inputMode="numeric" pattern="[0-9]{1,5}" autoComplete="off" value={port} onChange={(event) => setPort(event.target.value)} />
      <Input label={t("mail.user")} description={t("mail.userHint")} autoComplete="off" autoCapitalize="none" autoCorrect="off" spellCheck={false} placeholder="you@example.com" value={user} onChange={(event) => setUser(event.target.value)} />
      <PasswordField label={t("common.password")} description={t(kept ? "mail.passwordKept" : "mail.passwordHint")} autoComplete="off" required={!!user && !kept} value={password} onChange={(event) => setPassword(event.target.value)} />
      <Input label={t("mail.from")} type="email" autoComplete="off" required={!sender} placeholder={sender || "you@example.com"} value={from} onChange={(event) => setFrom(event.target.value)} />
      <Input label={t("mail.test")} description={t("mail.testHint")} type="email" autoComplete="email" placeholder={sender || "you@example.com"} value={to} onChange={(event) => setTo(event.target.value)} />
      <div className="group">
        <Row title={t("channels.near")} hint={t("mail.nearHint")} id={home}>
          <Switch aria-labelledby={home} checked={near} onCheckedChange={setNear} />
        </Row>
      </div>
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
      <div className="head">
        {now && (
          <ConfirmMorph
            label={t("account.remove")}
            prompt={t("account.removeAsk")}
            confirmLabel={t("account.remove")}
            cancelLabel={t("common.back")}
            errorLabel={t("error.title")}
            retryLabel={t("common.retry")}
            onConfirm={() => api("DELETE", "/admin/mail").then(onDone)}
          />
        )}
        <Button type="submit" loading={save.busy}>
          {t("mail.save")}
        </Button>
      </div>
    </form>
  );
}

/** The own address, for warnings */
export function OwnMail({ address, onChange }: { address: string | null; onChange: () => void }) {
  const [open, setOpen] = useState(false);
  const done = () => {
    setOpen(false);
    onChange();
  };
  return (
    <Row title={t("mail.title")} hint={address ? t("mail.own", { address }) : t("mail.ownNone")}>
      {address ? (
        <ConfirmMorph
          label={
            <>
              {t("account.remove")}
              <span className="hidden"> {address}</span>
            </>
          }
          prompt={t("account.removeAsk")}
          confirmLabel={t("account.remove")}
          cancelLabel={t("common.back")}
          errorLabel={t("error.title")}
          retryLabel={t("common.retry")}
          onConfirm={() => api("DELETE", "/account/mail").then(onChange)}
        />
      ) : (
        <Button variant="secondary" size="sm" onClick={() => setOpen(true)}>
          {t("mail.ownAdd")}
        </Button>
      )}
      <Sheet open={open} onClose={() => setOpen(false)} title={t("mail.ownAdd")} description={t("mail.ownHint")}>
        <Confirm onDone={done} />
      </Sheet>
    </Row>
  );
}

function Confirm({ onDone }: { onDone: () => void }) {
  const [address, setAddress] = useState("");
  const [asked, setAsked] = useState(false);
  const [code, setCode] = useState("");
  const next = useAction(async () => {
    await api("POST", "/account/mail", asked ? { address, code } : { address });
    if (asked) onDone();
    setAsked(true);
  });
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        next.run();
      }}
    >
      <Input
        label={t("mail.address")}
        type="email"
        autoComplete="email"
        required
        value={address}
        onChange={(event) => {
          setAddress(event.target.value);
          // A code belongs to one address.
          setAsked(false);
          setCode("");
        }}
      />
      {asked && (
        <Input label={t("mail.code")} description={t("mail.codeHint")} required autoFocus autoComplete="one-time-code" autoCapitalize="none" autoCorrect="off" spellCheck={false} value={code} onChange={(event) => setCode(event.target.value)} />
      )}
      {!!next.error && <Alert tone="danger" title={explain(next.error)} />}
      <Button type="submit" loading={next.busy} disabled={!address.trim() || (asked && !code.trim())}>
        {t(asked ? "mail.confirm" : "mail.sendCode")}
      </Button>
    </form>
  );
}
