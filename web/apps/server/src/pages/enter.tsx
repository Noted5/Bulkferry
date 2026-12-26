import { type FormEvent, type ReactNode, useState } from "react";
import { ApiError, api, explain } from "@/api";
import { Alert } from "@/components/arc/alert/alert";
import { Button } from "@/components/arc/button/button";
import { Input } from "@/components/arc/input/input";
import { PasswordField } from "@/components/arc/password-field/password-field";
import { PasswordStrength, type PasswordRule } from "@/components/arc/password-strength/password-strength";
import { t } from "@/lang";
import { useAction } from "@/use";
import { signInWithPasskey } from "~/passkey";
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

export function SignIn() {
  const { state, reload } = useServer();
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
    if (!name.trim()) throw new ApiError(400, "", t("signin.passkeyName"));
    await signInWithPasskey(name.trim());
    await reload();
  });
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
      <Input label={t("common.name")} autoComplete="username webauthn" autoCapitalize="none" value={name} onChange={(event) => setName(event.target.value)} />
      <PasswordField label={t("common.password")} autoComplete="current-password" value={password} onChange={(event) => setPassword(event.target.value)} />
      <Button type="submit" size="lg" loading={enter.busy} disabled={!name.trim() || !password}>
        {t("signin.button")}
      </Button>
      {state.passkeys && (
        <Button variant="secondary" loading={passkey.busy} onClick={passkey.run}>
          {t("signin.passkey")}
        </Button>
      )}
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
