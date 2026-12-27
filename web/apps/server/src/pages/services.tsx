import { useId, useState } from "react";
import { api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Badge } from "@/components/arc/badge/badge";
import { Button } from "@/components/arc/button/button";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { RadioCards } from "@/components/arc/radio-cards/radio-cards";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { Switch } from "@/components/arc/switch/switch";
import { count, t } from "@/lang";
import { Sheet } from "@/parts/sheet";
import { useAction, useLoad } from "@/use";
import { Row } from "~/parts";
import account from "./account.module.css";
import { logoOf } from "./enter";
import styles from "./settings.module.css";

type Provider = { id: string; name: string; issuer: string; client_id: string; signup: boolean; people: number; back: string | null };
type Loaded = { providers: Provider[]; next: { id: string; back: string | null }; here: boolean };

/** Where people make the client, and the address that belongs to the service */
const KINDS = {
  google: { name: "Google", issuer: "https://accounts.google.com", page: "https://console.developers.google.com/auth/clients" },
  discord: { name: "Discord", issuer: "https://discord.com", page: "https://discord.com/developers/applications" },
  other: { name: "", issuer: "", page: "" },
} as const;
type Kind = keyof typeof KINDS;

/** Google, Discord and others as a way to sign in. Whoever runs the server registers it there. */
export function ServicesSection() {
  const list = useLoad<Loaded>("/admin/providers");
  const [open, setOpen] = useState<Provider | "new">();
  const close = () => {
    setOpen(undefined);
    list.reload();
  };
  const changed = typeof open === "object" ? open : undefined;
  if (list.error) return <Alert tone="danger" title={explain(list.error)} />;
  if (!list.data) return <Skeleton label={t("common.loading")} lines={3} />;
  const { providers, next } = list.data;
  return (
    <section className="section">
      <p className="quiet">{t("services.hint")}</p>
      {!next.back && <Alert tone="info" title={t("services.needsAddress")} />}
      {providers.length > 0 && (
        <div className="group">
          {providers.map((one) => (
            <Row
              key={one.id}
              title={
                <span className="actions">
                  <Icon icon={logoOf(one.issuer)} size={18} />
                  {one.name}
                </span>
              }
              hint={count("people", one.people)}
            >
              <div className="actions">
                {one.signup && <Badge tone="info">{t("services.open")}</Badge>}
                <Button variant="secondary" size="sm" aria-label={t("users.change", { name: one.name })} onClick={() => setOpen(one)}>
                  {t("users.edit")}
                </Button>
              </div>
            </Row>
          ))}
        </div>
      )}
      {next.back && (
        <div className="actions" data-end>
          <Button onClick={() => setOpen("new")}>{t("services.add")}</Button>
        </div>
      )}
      <Sheet open={open === "new"} onClose={close} title={t("services.add")} description={t("services.addHint")}>
        {next.back && <Add id={next.id} back={next.back} onDone={close} />}
      </Sheet>
      <Sheet open={!!changed} onClose={close} title={t("users.changeTitle", { name: changed?.name ?? "" })} description={changed?.issuer}>
        {changed && <Change provider={changed} onDone={close} />}
      </Sheet>
    </section>
  );
}

function Back({ address }: { address: string }) {
  return (
    <div className="lines">
      <span>{t("services.back")}</span>
      <div className={account.copy}>
        <code className="wrap small">{address}</code>
        <CopyButton iconOnly variant="plain" value={address} label={t("services.backCopy")} />
      </div>
      <span className="quiet small">{t("services.backHint")}</span>
    </div>
  );
}

function SignUp({ value, onChange }: { value: boolean; onChange: (on: boolean) => void }) {
  const id = useId();
  return (
    <div className="group">
      <Row title={t("services.signup")} hint={t("services.signupHint")} id={id}>
        <Switch aria-labelledby={id} checked={value} onCheckedChange={onChange} />
      </Row>
    </div>
  );
}

function Add({ id, back, onDone }: { id: string; back: string; onDone: () => void }) {
  const [kind, setKind] = useState<Kind>("google");
  const [name, setName] = useState("");
  const [issuer, setIssuer] = useState("");
  const [client, setClient] = useState("");
  const [secret, setSecret] = useState("");
  const [signup, setSignup] = useState(false);
  const chosen = KINDS[kind];
  const add = useAction(async () => {
    await api("POST", "/admin/providers", { id, name: chosen.name || name, issuer: chosen.issuer || issuer, client_id: client, secret, signup });
    onDone();
  });
  const ready = client.trim() && secret.trim() && (chosen.name || (name.trim() && issuer.trim()));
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
        minColumnWidth={110}
        value={kind}
        onValueChange={(next) => {
          setKind(next as Kind);
          add.clear();
        }}
        options={(Object.keys(KINDS) as Kind[]).map((one) => ({ value: one, label: KINDS[one].name || t("services.other") }))}
      />
      <p className="quiet small">
        {t(`services.how.${kind}`)}{" "}
        {chosen.page && (
          <a className={styles.link} href={chosen.page} target="_blank" rel="noreferrer">
            {t("services.page", { name: chosen.name })}
          </a>
        )}
      </p>
      <Back address={back} />
      {kind === "other" && (
        <>
          <Input label={t("common.name")} description={t("services.nameHint")} maxLength={40} autoComplete="off" value={name} onChange={(event) => setName(event.target.value)} />
          <Input label={t("services.issuer")} description={t("services.issuerHint")} type="url" autoComplete="off" spellCheck={false} placeholder="https://id.example.com" value={issuer} onChange={(event) => setIssuer(event.target.value)} />
        </>
      )}
      <Input label={t("services.client")} autoComplete="off" spellCheck={false} value={client} onChange={(event) => setClient(event.target.value)} />
      <PasswordField label={t("services.secret")} autoComplete="off" value={secret} onChange={(event) => setSecret(event.target.value)} />
      <SignUp value={signup} onChange={setSignup} />
      {!!add.error && <Alert tone="danger" title={explain(add.error)} />}
      <Button type="submit" loading={add.busy} disabled={!ready}>
        {t("services.add")}
      </Button>
    </form>
  );
}

function Change({ provider, onDone }: { provider: Provider; onDone: () => void }) {
  const [name, setName] = useState(provider.name);
  const [signup, setSignup] = useState(provider.signup);
  const [secret, setSecret] = useState("");
  const path = `/admin/providers/${provider.id}`;
  const save = useAction(async () => {
    await api("PATCH", path, { name, signup, secret: secret || undefined });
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
      {provider.back && <Back address={provider.back} />}
      <Input label={t("common.name")} maxLength={40} autoComplete="off" value={name} onChange={(event) => setName(event.target.value)} />
      <PasswordField label={t("services.secretNew")} description={t("services.secretKeep")} autoComplete="off" value={secret} onChange={(event) => setSecret(event.target.value)} />
      <SignUp value={signup} onChange={setSignup} />
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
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
        <Button type="submit" loading={save.busy} disabled={!name.trim()}>
          {t("common.save")}
        </Button>
      </div>
    </form>
  );
}
