import { DiscordIcon, GoogleIcon, Login01Icon, MicrosoftIcon } from "@hugeicons/core-free-icons";
import { type FormEvent, type ReactNode, useEffect, useState } from "react";
import { ApiError, api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { Input } from "@/components/arc/input/input";
import { Icon } from "@/components/arc/lib/icons";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { PasswordStrength, type PasswordRule } from "@/components/arc/password-strength/password-strength";
import { t } from "@/lang";
import { useAction } from "@/use";
import { offersByItself, signInWithPasskey, stopWaiting } from "~/passkey";
import { go } from "~/router";
import { useServer } from "~/state";

const SHORTEST = 10;
const LENGTH: PasswordRule[] = [{ id: "length", label: t("password.length", { n: SHORTEST }), test: (p) => [...p].length >= SHORTEST }];

/** For a password that somebody makes up now. Long counts, not complicated. */
export function NewPassword({ label, value, onChange }: { label: string; value: string; onChange: (value: string) => void }) {
  return <PasswordStrength label={label} autoComplete="new-password" value={value} onValueChange={onChange} rules={LENGTH} shortLength={SHORTEST} />;
}
export const longEnough = (password: string) => [...password].length >= SHORTEST;

export function PlainWarning() {
  const { state } = useServer();
  if (state.https) return null;
  return (
    <Alert tone="warning" title={t("warning.plain")}>
      {t("warning.plainHint")}
    </Alert>
  );
}

export function Form({ title, hint, children, error, onSubmit }: { title: string; hint?: string; children: ReactNode; error?: unknown; onSubmit: () => void }) {
  const submit = (event: FormEvent) => {
    event.preventDefault();
    onSubmit();
  };
  return (
    <form className="fields" onSubmit={submit}>
      <header className="lines">
        <h1>{title}</h1>
        {hint && <p className="quiet">{hint}</p>}
      </header>
      {children}
      {!!error && <Alert tone="danger" title={explain(error)} />}
    </form>
  );
}

const LOGOS: [RegExp, typeof Login01Icon][] = [
  [/google\.com/, GoogleIcon],
  [/discord\.com/, DiscordIcon],
  [/microsoftonline\.com|live\.com/, MicrosoftIcon],
];
export const logoOf = (issuer: string) => LOGOS.find(([address]) => address.test(issuer))?.[1] ?? Login01Icon;

export function SignIn() {
  const { state, reload } = useServer();
  const [problem] = useState(state.problem);
  const [forgot, setForgot] = useState(false);
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [second, setSecond] = useState<{ authenticator: boolean; passkey: boolean }>();
  const enter = useAction(async () => {
    try {
      await api("POST", "/session", { name, password, code: second ? code : undefined });
    } catch (error) {
      if (error instanceof ApiError && error.code === "second_step") {
        setSecond({ authenticator: !!error.more.authenticator, passkey: !!error.more.passkey });
        return;
      }
      throw error;
    }
    await reload();
  });
  const passkey = useAction(async () => {
    await signInWithPasskey(name.trim());
    await reload();
  });
  // The browser may offer passkeys right in the field for the name.
  const can = state.passkeys;
  useEffect(() => {
    if (!can) return;
    offersByItself()
      .then((yes) => (yes ? signInWithPasskey("", true).then(reload) : undefined))
      .catch(() => {});
    return stopWaiting;
  }, [can, reload]);
  if (forgot) return <Forgot onBack={() => setForgot(false)} />;
  if (second) {
    return (
      <Form title={t("signin.second")} hint={t(second.authenticator ? "signin.secondHint" : "signin.secondPasskey")} error={enter.error ?? passkey.error} onSubmit={enter.run}>
        <Input label={t("signin.code")} autoComplete="one-time-code" autoFocus value={code} onChange={(event) => setCode(event.target.value)} />
        <Button type="submit" size="lg" loading={enter.busy} disabled={!code.trim()}>
          {t("signin.button")}
        </Button>
        {second.passkey && state.passkeys && (
          <Button variant="secondary" loading={passkey.busy} onClick={passkey.run}>
            {t("signin.passkey")}
          </Button>
        )}
      </Form>
    );
  }
  return (
    <Form title={t("signin.title")} error={enter.error ?? passkey.error} onSubmit={enter.run}>
      <PlainWarning />
      {problem && !enter.error && !passkey.error && <Alert tone="warning" title={problem} />}
      <Input label={t("common.name")} autoComplete="username webauthn" autoCapitalize="none" value={name} onChange={(event) => setName(event.target.value)} />
      <PasswordField label={t("common.password")} autoComplete="current-password" value={password} onChange={(event) => setPassword(event.target.value)} />
      <Button type="submit" size="lg" loading={enter.busy} disabled={!name.trim() || !password}>
        {t("signin.button")}
      </Button>
      {(state.passkeys || state.services.length > 0) && (
        <div className="lines">
          {state.passkeys && (
            <Button variant="secondary" loading={passkey.busy} onClick={passkey.run}>
              {t("signin.passkey")}
            </Button>
          )}
          {state.services.map((one) => (
            <Button key={one.id} variant="secondary" onClick={() => location.assign(`/api/v1/session/with/${one.id}`)}>
              <Icon icon={logoOf(one.issuer)} size={18} />
              {t("signin.with", { name: one.name })}
            </Button>
          ))}
        </div>
      )}
      <Button variant="ghost" size="sm" onClick={() => setForgot(true)}>
        {t("signin.forgot")}
      </Button>
    </Form>
  );
}

/** Members ask an admin. An admin proves with the log that the server is theirs, as with the first setup. */
function Forgot({ onBack }: { onBack: () => void }) {
  const { reload } = useServer();
  const [admin, setAdmin] = useState(false);
  const [code, setCode] = useState("");
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const begin = useAction(async () => {
    await api("POST", "/session/forgot");
    setAdmin(true);
  });
  const finish = useAction(async () => {
    await api("PUT", "/session/forgot", { code, name, password });
    await reload();
  });
  const back = (
    <Button variant="ghost" size="sm" onClick={onBack}>
      {t("common.back")}
    </Button>
  );
  if (!admin) {
    return (
      <Form title={t("signin.forgot")} hint={t("forgot.member")} error={begin.error} onSubmit={begin.run}>
        <p>{t("forgot.admin")}</p>
        <Button type="submit" size="lg" loading={begin.busy}>
          {t("forgot.begin")}
        </Button>
        {back}
      </Form>
    );
  }
  return (
    <Form title={t("forgot.title")} hint={t("forgot.hint")} error={finish.error} onSubmit={finish.run}>
      <PlainWarning />
      <Input label={t("forgot.code")} description={t("forgot.codeHint")} autoComplete="one-time-code" autoCapitalize="none" spellCheck={false} value={code} onChange={(event) => setCode(event.target.value)} />
      <Input label={t("common.name")} description={t("forgot.nameHint")} autoComplete="username" autoCapitalize="none" value={name} onChange={(event) => setName(event.target.value)} />
      <NewPassword label={t("password.new")} value={password} onChange={setPassword} />
      <Button type="submit" size="lg" loading={finish.busy} disabled={!code.trim() || !name.trim() || !longEnough(password)}>
        {t("forgot.finish")}
      </Button>
      {back}
    </Form>
  );
}

/** With a link from an admin */
export function Reset() {
  const { reload } = useServer();
  const [token] = useState(() => location.hash.slice(1));
  const [password, setPassword] = useState("");
  const save = useAction(async () => {
    await api("PUT", "/session/reset", { token, password });
    await reload();
    go("/");
  });
  if (!token) return <Alert tone="warning" title={t("reset.missing")} />;
  return (
    <Form title={t("reset.title")} hint={t("reset.hint")} error={save.error} onSubmit={save.run}>
      <PlainWarning />
      <NewPassword label={t("password.new")} value={password} onChange={setPassword} />
      <Button type="submit" size="lg" loading={save.busy} disabled={!longEnough(password)}>
        {t("forgot.finish")}
      </Button>
    </Form>
  );
}

export function Invite() {
  const { reload } = useServer();
  const [token] = useState(() => location.hash.slice(1));
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const accept = useAction(async () => {
    await api("POST", "/invites/accept", { token, name, password });
    await reload();
    go("/");
  });
  if (!token) return <Alert tone="warning" title={t("invite.missing")} />;
  return (
    <Form title={t("invite.title")} hint={t("invite.hint")} error={accept.error} onSubmit={accept.run}>
      <PlainWarning />
      <Input label={t("common.name")} autoComplete="username" autoCapitalize="none" maxLength={40} value={name} onChange={(event) => setName(event.target.value)} />
      <NewPassword label={t("common.password")} value={password} onChange={setPassword} />
      <Button type="submit" size="lg" loading={accept.busy} disabled={!name.trim() || !longEnough(password)}>
        {t("invite.button")}
      </Button>
    </Form>
  );
}
