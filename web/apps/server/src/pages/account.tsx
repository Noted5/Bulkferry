import { useId, useState } from "react";
import { api, explain, type Role } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { Checkbox } from "@/components/arc/checkbox/checkbox";
import { ConfirmMorph } from "@/components/arc/confirm-morph/confirm-morph";
import { CopyButton } from "@/components/arc/copy-button/copy-button";
import { Input } from "@/components/arc/input/input";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { Progress } from "@/components/arc/progress/progress";
import SegmentedControl from "@/components/arc/segmented-control/segmented-control";
import { Skeleton } from "@/components/arc/skeleton/skeleton";
import { bytes, date, t } from "@/lang";
import { type Code, QrPicture } from "@/parts/qr";
import { Sheet } from "@/parts/sheet";
import { useAction, useLoad } from "@/use";
import { Row } from "~/parts";
import { addPasskey } from "~/passkey";
import { go } from "~/router";
import { useServer } from "~/state";
import { leave } from "~/upload/store";
import styles from "./account.module.css";
import { ComputersSection } from "./computers";
import { longEnough, NewPassword } from "./enter";
import { InstallRow } from "./install";
import { OwnMail } from "./mail";

type Overview = {
  /** Confirmed, for warnings */
  mail: string | null;
  name: string;
  role: Role;
  used: number;
  storage_limit: number | null;
  authenticator: boolean;
  recovery_codes: number;
  passkeys: { id: string; name: string; created: number; used: number | null }[];
  services: { id: string; name: string; known_as: string | null }[];
  /** Browsers with this account, the one that asks first */
  sessions: { id: string; browser: string; created: number; used: number; here: boolean }[];
  keys: { id: string; name: string; scopes: string[]; created: number; used: number | null; expires: number | null }[];
};

type Open = "password" | "authenticator" | "passkey" | "key" | { codes: string[] } | undefined;

function RemoveButton({ name, path, onDone }: { name?: string; path: string; onDone: () => void }) {
  return (
    <ConfirmMorph
      label={
        <>
          {t("account.remove")}
          {name && <span className="hidden"> {name}</span>}
        </>
      }
      prompt={t("account.removeAsk")}
      confirmLabel={t("account.remove")}
      cancelLabel={t("common.back")}
      errorLabel={t("error.title")}
      retryLabel={t("common.retry")}
      onConfirm={() => api("DELETE", path).then(onDone)}
    />
  );
}

export function AccountPage() {
  const { state, reload } = useServer();
  const account = useLoad<Overview>("/account", true);
  const [problem] = useState(state.problem);
  const connect = useAction(async (id: string) => location.assign((await api<{ go: string }>("POST", `/account/services/${id}`)).go));
  const [open, setOpen] = useState<Open>();
  const close = () => setOpen(undefined);
  const signOut = useAction(async () => {
    await api("DELETE", "/session");
    leave();
    go("/");
    await reload();
  });
  const newCodes = useAction(async () => {
    const { recovery_codes } = await api<{ recovery_codes: string[] }>("POST", "/account/recovery-codes");
    setOpen({ codes: recovery_codes });
    account.reload();
  });
  const added = ({ recovery_codes }: { recovery_codes: string[] | null }) => {
    setOpen(recovery_codes ? { codes: recovery_codes } : undefined);
    account.reload();
  };
  const data = account.data;
  const used = (last: number | null) => (last ? t("account.lastUsed", { date: date(last, false) }) : t("account.unused"));
  return (
    <>
      <div className="head">
        <h1 className="cut">{state.user?.name}</h1>
        <Button variant="secondary" loading={signOut.busy} onClick={signOut.run}>
          {t("account.signOut")}
        </Button>
      </div>
      {!!(account.error || connect.error) && <Alert tone="danger" title={explain(account.error ?? connect.error)} />}
      {problem && <Alert tone="warning" title={problem} />}
      {!data ? (
        <Skeleton label={t("common.loading")} lines={8} />
      ) : (
        <div className="sections">
          <section className="group" aria-label={t("account.title")}>
            <Row title={t("account.used")} hint={data.storage_limit ? t("account.usedOf", { used: bytes(data.used), limit: bytes(data.storage_limit) }) : t("account.usedOnly", { used: bytes(data.used) })}>
              {data.storage_limit && <Progress className={styles.meter} aria-label={t("account.used")} value={data.used} max={data.storage_limit} />}
            </Row>
            {(state.mail || data.mail) && <OwnMail address={data.mail} onChange={account.reload} />}
            <Row title={t("account.theme")} stack>
              <Theme />
            </Row>
            <InstallRow />
          </section>

          <section className="section" aria-labelledby="security">
            <h2 id="security">{t("account.security")}</h2>
            <div className="group">
              <Row title={t("account.password")} hint={t(state.has_password ? "account.passwordHint" : "account.passwordNone")}>
                <Button variant="secondary" size="sm" onClick={() => setOpen("password")}>
                  {t(state.has_password ? "account.passwordChange" : "account.passwordSet")}
                </Button>
              </Row>
              <Row title={t("account.authenticator")} hint={t(data.authenticator ? "account.authenticatorOn" : "account.authenticatorOff")}>
                {data.authenticator ? (
                  <RemoveButton name={t("account.authenticator")} path="/account/authenticator" onDone={account.reload} />
                ) : (
                  <Button variant="secondary" size="sm" onClick={() => setOpen("authenticator")}>
                    {t("account.authenticatorAdd")}
                  </Button>
                )}
              </Row>
              <Row title={t("account.passkeys")} hint={t(state.passkeys ? "account.passkeysHint" : "account.passkeysNo")}>
                {state.passkeys && (
                  <Button variant="secondary" size="sm" onClick={() => setOpen("passkey")}>
                    {t("account.passkeyAdd")}
                  </Button>
                )}
              </Row>
              {data.passkeys.map((key) => (
                <Row key={key.id} title={key.name} hint={key.used ? used(key.used) : t("account.passkeyUnused")}>
                  <RemoveButton name={key.name} path={`/account/passkeys/${key.id}`} onDone={account.reload} />
                </Row>
              ))}
              {data.services.map((one) => (
                <Row key={one.id} title={one.name} hint={one.known_as ? t("account.serviceAs", { name: one.known_as }) : t("account.serviceNot")}>
                  {one.known_as ? (
                    <RemoveButton name={one.name} path={`/account/services/${one.id}`} onDone={account.reload} />
                  ) : (
                    state.services.length > 0 && (
                      <Button variant="secondary" size="sm" loading={connect.busy} onClick={() => connect.run(one.id)}>
                        {t("account.serviceConnect")}
                        <span className="hidden"> {one.name}</span>
                      </Button>
                    )
                  )}
                </Row>
              ))}
              {(data.authenticator || data.passkeys.length > 0) && (
                <Row title={t("account.recovery")} hint={t("account.recoveryLeft", { n: data.recovery_codes })}>
                  <Button variant="secondary" size="sm" loading={newCodes.busy} onClick={newCodes.run}>
                    {t("account.recoveryNew")}
                  </Button>
                </Row>
              )}
            </div>
            {!!newCodes.error && <Alert tone="danger" title={explain(newCodes.error)} />}
          </section>

          <SignedIn sessions={data.sessions} onChange={account.reload} />

          <ComputersSection />

          <section className="section" aria-labelledby="keys">
            <div className="head">
              <div className="lines">
                <h2 id="keys">{t("account.keys")}</h2>
                <p className="quiet small">{t("account.keysHint")}</p>
              </div>
              <Button variant="secondary" size="sm" onClick={() => setOpen("key")}>
                {t("account.keyAdd")}
              </Button>
            </div>
            {data.keys.length > 0 && (
              <div className="group">
                {data.keys.map((key) => (
                  <Row key={key.id} title={key.name} hint={used(key.used)}>
                    <RemoveButton name={key.name} path={`/account/keys/${key.id}`} onDone={account.reload} />
                  </Row>
                ))}
              </div>
            )}
          </section>
        </div>
      )}

      <Sheet open={open === "password"} onClose={close} title={t("account.passwordChange")} description={t("account.passwordHint")}>
        <ChangePassword onDone={close} />
      </Sheet>
      <Sheet open={open === "authenticator"} onClose={close} title={t("account.authenticatorTitle")} description={t("account.authenticatorScan")}>
        <AddAuthenticator onDone={added} />
      </Sheet>
      <Sheet open={open === "passkey"} onClose={close} title={t("account.passkeyAdd")} description={t("account.passkeysHint")}>
        <AddPasskey onDone={added} />
      </Sheet>
      <Sheet open={open === "key"} onClose={close} title={t("account.keyTitle")} description={t("account.keysHint")}>
        <AddKey onDone={account.reload} />
      </Sheet>
      <Sheet open={typeof open === "object"} onClose={close} title={t("account.recoveryTitle")} description={t("account.recoveryHint")}>
        {typeof open === "object" && <Codes codes={open.codes} onDone={close} />}
      </Sheet>
    </>
  );
}

function SignedIn({ sessions, onChange }: { sessions: Overview["sessions"]; onChange: () => void }) {
  const end = useAction(async (id?: string) => {
    await api("DELETE", id ? `/account/sessions/${id}` : "/account/sessions");
    onChange();
  });
  return (
    <section className="section" aria-labelledby="sessions">
      <div className="head">
        <div className="lines">
          <h2 id="sessions">{t("account.sessions")}</h2>
          <p className="quiet small">{t("account.sessionsHint")}</p>
        </div>
        {sessions.length > 1 && (
          <Button variant="secondary" size="sm" loading={end.busy} onClick={() => end.run()}>
            {t("account.sessionsEnd")}
          </Button>
        )}
      </div>
      <div className="group">
        {sessions.map((one) => (
          <Row key={one.id} title={one.browser || t("account.sessionUnknown")} hint={one.here ? t("account.sessionHere") : t("account.sessionSeen", { date: date(one.used) })}>
            {!one.here && (
              <Button variant="secondary" size="sm" disabled={end.busy} onClick={() => end.run(one.id)}>
                {t("account.signOut")}
                <span className="hidden"> {one.browser || t("account.sessionUnknown")}</span>
              </Button>
            )}
          </Row>
        ))}
      </div>
      {!!end.error && <Alert tone="danger" title={explain(end.error)} />}
    </section>
  );
}

function Theme() {
  const { state } = useServer();
  // Without a choice of their own, people see what the admin chose for everybody.
  const [theme, setTheme] = useState(() => localStorage.getItem("bulkferry.theme") ?? state.theme);
  return (
    <SegmentedControl
      label={t("account.theme")}
      value={theme}
      onValueChange={(value) => {
        setTheme(value);
        localStorage.setItem("bulkferry.theme", value);
        dispatchEvent(new Event("bulkferry-theme"));
      }}
      options={(["system", "light", "dark"] as const).map((value) => ({ value, label: t(`account.theme.${value}`) }))}
    />
  );
}

function ChangePassword({ onDone }: { onDone: () => void }) {
  const { state, reload } = useServer();
  const [old, setOld] = useState("");
  const [next, setNext] = useState("");
  const save = useAction(async () => {
    await api("PUT", "/account/password", { old, new: next });
    await reload();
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
      {state.has_password && <PasswordField label={t("account.passwordOld")} autoComplete="current-password" value={old} onChange={(event) => setOld(event.target.value)} />}
      <NewPassword label={t("password.new")} value={next} onChange={setNext} />
      {!!save.error && <Alert tone="danger" title={explain(save.error)} />}
      <Button type="submit" loading={save.busy} disabled={(state.has_password && !old) || !longEnough(next)}>
        {t("account.passwordChange")}
      </Button>
    </form>
  );
}

type Added = { recovery_codes: string[] | null };

function AddAuthenticator({ onDone }: { onDone: (added: Added) => void }) {
  type Secret = { secret: string; proof: string; qr: Code | null };
  const [secret, setSecret] = useState<Secret>();
  const [code, setCode] = useState("");
  const begin = useAction(async () => setSecret(await api<Secret>("POST", "/account/authenticator")));
  const finish = useAction(async () => onDone(await api<Added>("PUT", "/account/authenticator", { proof: secret?.proof, code })));
  if (!secret) {
    return (
      <div className="fields">
        {!!begin.error && <Alert tone="danger" title={explain(begin.error)} />}
        <Button loading={begin.busy} onClick={begin.run}>
          {t("setup.next")}
        </Button>
      </div>
    );
  }
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        finish.run();
      }}
    >
      {secret.qr && <QrPicture code={secret.qr} label={t("account.authenticatorScan")} />}
      <div className={styles.copy}>
        <code className="wrap">{secret.secret.replace(/(.{4})/g, "$1 ").trim()}</code>
        <CopyButton iconOnly variant="plain" value={secret.secret} label={t("common.copy")} />
      </div>
      <Input label={t("account.authenticatorCode")} inputMode="numeric" autoComplete="one-time-code" value={code} onChange={(event) => setCode(event.target.value)} />
      {!!finish.error && <Alert tone="danger" title={explain(finish.error)} />}
      <Button type="submit" loading={finish.busy} disabled={code.replace(/\D/g, "").length !== 6}>
        {t("account.authenticatorConfirm")}
      </Button>
    </form>
  );
}

/** A good guess, so that nobody has to think about it */
function thisDevice(): string {
  const about = navigator.userAgent;
  const known = [
    [/iPhone/, "iPhone"],
    [/iPad/, "iPad"],
    [/Android/, "Android"],
    [/Windows/, "Windows"],
    [/Mac/, "Mac"],
    [/Linux/, "Linux"],
  ] as const;
  return known.find(([sign]) => sign.test(about))?.[1] ?? "";
}

function AddPasskey({ onDone }: { onDone: (added: Added) => void }) {
  const [name, setName] = useState(thisDevice);
  const add = useAction(async () => onDone(await addPasskey(name)));
  return (
    <form
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        add.run();
      }}
    >
      {/* Not a name for signing in. Some password managers would save it as one. */}
      <Input label={t("account.passkeyName")} maxLength={40} autoComplete="off" value={name} onChange={(event) => setName(event.target.value)} />
      {!!add.error && <Alert tone="danger" title={explain(add.error)} />}
      <Button type="submit" loading={add.busy} disabled={!name.trim()}>
        {t("account.passkeyAdd")}
      </Button>
    </form>
  );
}

const SCOPES = [
  ["upload", "account.keyUpload"],
  ["read", "account.keyRead"],
  ["manage", "account.keyManage"],
] as const;

/** Everything ShareX needs to send screenshots here. The file is made in the browser, so the key goes nowhere else. */
function saveForShareX(name: string, key: string) {
  const uploader = {
    Version: "15.0.0",
    Name: name,
    DestinationType: "ImageUploader, TextUploader, FileUploader",
    RequestMethod: "POST",
    RequestURL: `${location.origin}/api/v1/files`,
    Parameters: { name: "{filename}" },
    Headers: { Authorization: `Bearer ${key}` },
    Body: "Binary",
    URL: "{json:url}",
    DeletionURL: "{json:manage}",
    ErrorMessage: "{json:error.message}",
  };
  const file = URL.createObjectURL(new Blob([JSON.stringify(uploader, null, 2)], { type: "application/json" }));
  Object.assign(document.createElement("a"), { href: file, download: "Bulkferry.sxcu" }).click();
  setTimeout(() => URL.revokeObjectURL(file), 10_000);
}

function AddKey({ onDone }: { onDone: () => void }) {
  const { state } = useServer();
  const [name, setName] = useState("");
  const [scopes, setScopes] = useState<string[]>(["upload"]);
  const [key, setKey] = useState("");
  const label = useId();
  const create = useAction(async () => {
    setKey((await api<{ key: string }>("POST", "/account/keys", { name, scopes })).key);
    onDone();
  });
  if (key) {
    return (
      <div className="fields">
        <Alert tone="info" title={t("account.keyShown")}>
          {t("account.keyShownHint")}
        </Alert>
        <div className={styles.copy}>
          <code className="wrap">{key}</code>
          <CopyButton value={key} label={t("common.copy")} />
        </div>
        {scopes.includes("upload") && (
          <div className="section">
            <div className="lines">
              <span>{t("account.sharex")}</span>
              <p className="quiet small">{t("account.sharexHint")}</p>
            </div>
            <Button variant="secondary" onClick={() => saveForShareX(state.name, key)}>
              {t("account.sharexSave")}
            </Button>
          </div>
        )}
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
      <Input label={t("common.name")} maxLength={40} value={name} onChange={(event) => setName(event.target.value)} />
      <div className="lines" role="group" aria-labelledby={label}>
        <span id={label}>{t("account.keyMay")}</span>
        {SCOPES.map(([scope, text]) => (
          <Checkbox
            key={scope}
            label={t(text)}
            checked={scopes.includes(scope)}
            onCheckedChange={(on) => setScopes(on ? [...scopes, scope] : scopes.filter((one) => one !== scope))}
          />
        ))}
      </div>
      {!!create.error && <Alert tone="danger" title={explain(create.error)} />}
      <Button type="submit" loading={create.busy} disabled={!name.trim() || scopes.length === 0}>
        {t("account.keyAdd")}
      </Button>
    </form>
  );
}

function Codes({ codes, onDone }: { codes: string[]; onDone: () => void }) {
  return (
    <div className="fields">
      <ul className={styles.codes}>
        {codes.map((code) => (
          <li key={code}>
            <code>{code}</code>
          </li>
        ))}
      </ul>
      <div className="actions" data-end>
        <CopyButton value={codes.join("\n")} label={t("account.recoveryCopy")} />
        <Button onClick={onDone}>{t("account.recoverySaved")}</Button>
      </div>
    </div>
  );
}
